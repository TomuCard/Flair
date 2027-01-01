//! The password vault as a result source: only with the `*` prefix, never
//! mixed with the other results. A row shows the name, the identifier and
//! the site of an account, never its password nor whether it is long.
//! Nothing about the accounts is written anywhere, their use neither.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use flair_core::i18n::I18n;
use flair_core::rank::{Prepared, Ranker, fold_text};
use flair_core::result::{BuiltinIcon, VaultScreen, VaultUse};
use flair_core::{
    Action, CancellationToken, IconSource, Provider, ProviderKind, Query, ResultItem,
};
use flair_vault::{AccountInfo, Session};

use crate::saved::MAX_LIST_ROWS;

/// Result ids are this prefix, then the identifier of the account.
pub const ID_PREFIX: &str = "vault:";

/// The vault of Flair: where it is, and its session while it is open.
#[derive(Clone)]
pub struct Vault(Arc<RwLock<State>>);

struct State {
    file: PathBuf,
    open: Option<Open>,
    /// Backup copies older than a change of the master password or of the
    /// encryption, until they are removed.
    old_copies: bool,
}

#[derive(Clone)]
struct Open {
    session: Session,
    index: Index,
}

/// The accounts, and the lowercase accent-free forms of what is searched.
#[derive(Clone)]
struct Index {
    accounts: Arc<[AccountInfo]>,
    folded: Arc<[Vec<String>]>,
}

impl Index {
    fn new(accounts: Arc<[AccountInfo]>) -> Self {
        let folded = accounts
            .iter()
            .map(|a| fields(a).map(fold_text).collect())
            .collect();
        Self { accounts, folded }
    }
}

/// What is searched, the name first. Neither the password nor the notes.
fn fields(account: &AccountInfo) -> impl Iterator<Item = &str> {
    [
        account.name.as_str(),
        account.user.as_str(),
        account.host.as_str(),
    ]
    .into_iter()
    .chain(account.tags.iter().map(String::as_str))
}

impl Vault {
    pub fn new(file: PathBuf) -> Self {
        Self(Arc::new(RwLock::new(State {
            file,
            open: None,
            old_copies: false,
        })))
    }

    pub fn file(&self) -> PathBuf {
        self.0.read().map(|s| s.file.clone()).unwrap_or_default()
    }

    /// Another file (setting changed): the open vault is closed. True if it
    /// was open.
    pub fn set_file(&self, file: &Path) -> bool {
        match self.0.write() {
            Ok(mut state) if state.file != file => {
                file.clone_into(&mut state.file);
                state.old_copies = false;
                state.open.take().is_some()
            }
            _ => false,
        }
    }

    pub fn has_old_copies(&self) -> bool {
        self.0.read().is_ok_and(|s| s.old_copies)
    }

    pub fn set_old_copies(&self, old: bool) {
        if let Ok(mut state) = self.0.write() {
            state.old_copies = old;
        }
    }

    pub fn session(&self) -> Option<Session> {
        let state = self.0.read().ok()?;
        state.open.as_ref().map(|o| o.session.clone())
    }

    pub fn is_open(&self) -> bool {
        self.0.read().is_ok_and(|s| s.open.is_some())
    }

    /// Keeps the session until [`Self::close`]. Dropped when the file has
    /// changed since: it is no longer the vault of Flair.
    pub fn open(&self, session: Session) {
        let index = Index::new(session.accounts());
        if let Ok(mut state) = self.0.write()
            && state.file == session.path()
        {
            state.open = Some(Open { session, index });
        }
    }

    /// Forgets the session, its key and its accounts. True if it was open.
    pub fn close(&self) -> bool {
        self.0.write().is_ok_and(|mut s| s.open.take().is_some())
    }

    /// The session, with the accounts of now.
    fn current(&self) -> Option<Index> {
        let open = self.0.read().ok()?.open.clone()?;
        let accounts = open.session.accounts();
        if Arc::ptr_eq(&accounts, &open.index.accounts) {
            return Some(open.index);
        }
        // Accounts saved, or the file read again.
        let index = Index::new(accounts);
        if let Ok(mut state) = self.0.write()
            && let Some(open) = &mut state.open
        {
            open.index = index.clone();
        }
        Some(index)
    }
}

/// Texts of the rows, in the language of the interface.
#[derive(Debug, Clone)]
pub struct Texts {
    add: String,
    /// `Ajouter un compte « %n »`
    add_named: String,
    add_hint: String,
    closed: String,
    closed_hint: String,
    create: String,
    create_hint: String,
    choose: String,
    choose_hint: String,
    missing: String,
}

impl Texts {
    pub fn new(i18n: &I18n) -> Self {
        Self {
            add: i18n.t("vault-add"),
            add_named: i18n.t_args("vault-add-named", &[("name", "%n")]),
            add_hint: i18n.t("vault-add-desc"),
            closed: i18n.t("vault-closed"),
            closed_hint: i18n.t("vault-closed-desc"),
            create: i18n.t("vault-create"),
            create_hint: i18n.t("vault-create-desc"),
            choose: i18n.t("vault-choose-file"),
            choose_hint: i18n.t("vault-choose-file-desc"),
            missing: i18n.t("vault-file-missing"),
        }
    }
}

pub struct VaultProvider {
    vault: Vault,
    texts: Texts,
    /// The file was chosen by the user: missing, it is said.
    chosen: bool,
}

impl VaultProvider {
    pub fn new(vault: Vault, texts: Texts, chosen: bool) -> Self {
        Self {
            vault,
            texts,
            chosen,
        }
    }

    fn screen(&self, screen: VaultScreen, title: &str, subtitle: &str) -> ResultItem {
        ResultItem {
            // The same for every query: never a name in an id.
            id: format!("{ID_PREFIX}screen:{screen:?}"),
            title: title.to_owned(),
            subtitle: Some(subtitle.to_owned()),
            icon: IconSource::Builtin(BuiltinIcon::Key),
            score: 0.0,
            match_indices: Vec::new(),
            actions: vec![Action::VaultScreen(screen)],
            provider: ProviderKind::Vault,
        }
    }

    fn closed(&self) -> Vec<ResultItem> {
        let t = &self.texts;
        if self.vault.file().exists() {
            // Neither names nor how many: the vault is closed.
            return vec![self.screen(VaultScreen::Unlock, &t.closed, &t.closed_hint)];
        }
        let hint = if self.chosen {
            &t.missing
        } else {
            &t.choose_hint
        };
        vec![
            self.screen(VaultScreen::Create, &t.create, &t.create_hint),
            self.screen(VaultScreen::ChooseFile, &t.choose, hint),
        ]
    }

    fn found(&self, index: &Index, text: &str, cancel: &CancellationToken) -> Vec<ResultItem> {
        let query = Prepared::new(text);
        let typed = fold_text(text.trim());
        let mut chars: Vec<char> = fold_text(text)
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        chars.sort_unstable();
        chars.dedup();
        let mut ranker = Ranker::new();
        let mut scored = Vec::new();
        for (i, (account, folded)) in index.accounts.iter().zip(&*index.folded).enumerate() {
            if i % 256 == 0 && cancel.is_cancelled() {
                return Vec::new();
            }
            // Most of the time, a part of the name is typed.
            if let Some((score, indices)) = folded.first().and_then(|n| contains(n, &typed)) {
                scored.push((score, i, indices));
                continue;
            }
            // Cheap test first: the fuzzy matcher only runs on the fields
            // with every character of the query.
            let mut candidates = fields(account)
                .zip(folded)
                .map(|(field, folded)| (field, chars.iter().all(|c| folded.contains(*c))));
            let name = candidates
                .next()
                .and_then(|(name, possible)| possible.then_some(name))
                .unwrap_or_default();
            let others = candidates.filter(|(_, possible)| *possible).map(|(f, _)| f);
            if let Some(m) = ranker.match_names(&query, name, others) {
                scored.push((m.score, i, m.indices));
            }
        }
        // The accounts are in alphabetical order, and the sort is stable.
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(MAX_LIST_ROWS);
        scored
            .into_iter()
            .map(|(score, i, match_indices)| ResultItem {
                score,
                match_indices,
                ..row(&index.accounts[i])
            })
            .collect()
    }
}

/// Score of a name holding the text typed as it is, above any other match:
/// at its beginning first, then at the beginning of a word. With the
/// characters to highlight. Both are lowercase and without accents.
fn contains(name: &str, typed: &str) -> Option<(f32, Vec<u32>)> {
    const CONTAINED: f32 = 100.0;
    let (rank, at) = name
        .match_indices(typed)
        .map(|(at, _)| match name[..at].chars().next_back() {
            None => (2.0, at),
            Some(before) if !before.is_alphanumeric() => (1.0, at),
            Some(_) => (0.0, at),
        })
        .reduce(|best, m| if m.0 > best.0 { m } else { best })?;
    let start = u32::try_from(name[..at].chars().count()).ok()?;
    let len = u32::try_from(typed.chars().count()).ok()?;
    Some((CONTAINED + rank, (start..start + len).collect()))
}

/// The row of an account.
fn row(account: &AccountInfo) -> ResultItem {
    let act = |what| Action::Vault {
        id: account.id.to_string(),
        what,
    };
    let mut actions = Vec::new();
    // Nothing to copy: Enter goes and adds the password.
    actions.push(act(if account.has_password {
        VaultUse::CopyPassword
    } else {
        VaultUse::Edit
    }));
    if !account.user.is_empty() {
        actions.push(act(VaultUse::CopyUser));
    }
    if is_web(&account.url) {
        actions.push(act(VaultUse::OpenSite));
    }
    if account.has_password {
        actions.push(act(VaultUse::Type));
        actions.push(act(VaultUse::TypePassword));
    }
    let subtitle = [account.user.as_str(), account.host.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    ResultItem {
        id: format!("{ID_PREFIX}{}", account.id),
        title: account.name.clone(),
        subtitle: (!subtitle.is_empty()).then_some(subtitle),
        icon: IconSource::Builtin(BuiltinIcon::Key),
        score: 0.0,
        match_indices: Vec::new(),
        actions,
        provider: ProviderKind::Vault,
    }
}

/// Only these addresses are opened: a `file:` or `cmd:` address in a vault
/// must not start anything.
pub fn is_web(url: &str) -> bool {
    let url = url.trim_start().to_ascii_lowercase();
    ["https://", "http://"]
        .iter()
        .any(|scheme| url.len() > scheme.len() && url.starts_with(scheme))
}

impl Provider for VaultProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Vault
    }

    fn query(&self, q: &Query, cancel: &CancellationToken) -> Vec<ResultItem> {
        if q.filter != Some(ProviderKind::Vault) {
            return Vec::new();
        }
        let Some(index) = self.vault.current() else {
            return self.closed();
        };
        let t = &self.texts;
        if q.is_empty() {
            let mut rows = vec![self.screen(VaultScreen::NewAccount, &t.add, &t.add_hint)];
            rows.extend(index.accounts.iter().take(MAX_LIST_ROWS).map(row));
            return rows;
        }
        let found = self.found(&index, &q.text, cancel);
        if found.is_empty() && !cancel.is_cancelled() {
            let title = t.add_named.replace("%n", &q.text);
            return vec![self.screen(VaultScreen::NewAccount, &title, &t.add_hint)];
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Providers;
    use flair_core::i18n::Lang;
    use flair_vault::{Change, Draft, SecretText};

    struct Dir(PathBuf);

    impl Dir {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("flair-vault-rows-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&path).expect("dir");
            Self(path)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn draft(name: &str, user: &str, url: &str, password: &str) -> Draft {
        Draft {
            name: name.into(),
            user: user.into(),
            url: url.into(),
            password: SecretText::new(password.into()),
            notes: SecretText::new("NOTES-zebre".into()),
            ..Draft::default()
        }
    }

    fn providers(vault: &Vault) -> Providers {
        let texts = Texts::new(&I18n::new(Lang::Fr));
        Providers::new(
            vec![Arc::new(VaultProvider::new(vault.clone(), texts, false))],
            2,
            Some(Arc::new(crate::web::WebProvider::new(
                vec![],
                crate::web::Texts {
                    search_with: "%q %e".into(),
                    search_web: "%q".into(),
                },
            ))),
        )
    }

    fn sample(dir: &Path) -> Vault {
        let path = dir.join("flair.kdbx");
        let master = SecretText::new("correct horse battery".into());
        let session = Session::create_for_tests(&path, &master).expect("created");
        for d in [
            draft(
                "Google pro",
                "",
                "https://accounts.google.com/x",
                "PASS-girafe",
            ),
            draft("Banque", "tomu", "file:///etc/passwd", "PASS-2"),
            draft(
                "Google perso",
                "moi@gmail.com",
                "https://accounts.google.com",
                "PASS-3",
            ),
            draft("École", "eleve", "", ""),
        ] {
            session.save(&Change::Add(d)).expect("saved");
        }
        let vault = Vault::new(path);
        vault.open(session);
        vault
    }

    fn rows(p: &Providers, raw: &str) -> Vec<ResultItem> {
        p.query(&Query::parse(raw), &CancellationToken::new())
    }

    fn titles(p: &Providers, raw: &str) -> Vec<String> {
        rows(p, raw).into_iter().map(|r| r.title).collect()
    }

    fn uses(row: &ResultItem) -> Vec<VaultUse> {
        row.actions
            .iter()
            .filter_map(|a| match a {
                Action::Vault { what, .. } => Some(*what),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_open_vault_lists_its_accounts() {
        let dir = Dir::new();
        let vault = sample(&dir.0);
        let p = providers(&vault);
        // More than `max_results`, by name, the new account first.
        assert_eq!(
            titles(&p, "*"),
            [
                "Ajouter un compte",
                "Banque",
                "École",
                "Google perso",
                "Google pro"
            ]
        );
        assert_eq!(titles(&p, "* google"), ["Google perso", "Google pro"]);
        assert_eq!(titles(&p, "*ecole"), ["École"]);
        // The identifier and the site too, after the names.
        assert_eq!(titles(&p, "* gmail"), ["Google perso"]);
        assert_eq!(titles(&p, "* tomu"), ["Banque"]);
        assert_eq!(titles(&p, "* xyz"), ["Ajouter un compte « xyz »"]);
        // Neither the passwords nor the notes, and nothing without `*`.
        assert_eq!(titles(&p, "* girafe"), ["Ajouter un compte « girafe »"]);
        assert_eq!(titles(&p, "* zebre"), ["Ajouter un compte « zebre »"]);
        assert!(titles(&p, "google").iter().all(|t| t == "google"));
        assert!(vault.close());
        assert_eq!(titles(&p, "* google"), ["Coffre fermé"]);
    }

    #[test]
    fn a_part_of_the_name_is_found_where_it_begins_a_word() {
        assert_eq!(contains("ecole", "ec"), Some((102.0, vec![0, 1])));
        assert_eq!(
            contains("nouvelle ecole", "e"),
            Some((101.0, vec![9])),
            "the word, not the first letter found"
        );
        assert_eq!(contains("google", "gle"), Some((100.0, vec![3, 4, 5])));
        assert_eq!(contains("google", "xyz"), None);
    }

    #[test]
    fn a_row_only_offers_what_it_can_do() {
        let dir = Dir::new();
        let p = providers(&sample(&dir.0));
        use VaultUse::*;
        let perso = &rows(&p, "* google perso")[0];
        assert_eq!(
            uses(perso),
            [CopyPassword, CopyUser, OpenSite, Type, TypePassword]
        );
        assert_eq!(
            perso.subtitle.as_deref(),
            Some("moi@gmail.com · accounts.google.com")
        );
        assert_eq!(perso.copy_text(), "");
        // Neither an identifier here, nor an address of the web there.
        let pro = &rows(&p, "* google pro")[0];
        assert_eq!(uses(pro), [CopyPassword, OpenSite, Type, TypePassword]);
        let bank = &rows(&p, "* banque")[0];
        assert_eq!(uses(bank), [CopyPassword, CopyUser, Type, TypePassword]);
        assert_eq!(uses(&rows(&p, "* ecole")[0]), [Edit, CopyUser]);
        for r in rows(&p, "*") {
            assert!(!format!("{r:?}").contains("PASS"));
        }
    }

    #[test]
    fn without_a_file_one_is_created_or_chosen() {
        let dir = Dir::new();
        let vault = Vault::new(dir.0.join("none.kdbx"));
        let p = providers(&vault);
        assert_eq!(
            titles(&p, "* google"),
            ["Créer un coffre", "Ouvrir un coffre KeePass existant"]
        );
        // The session of another file is not taken.
        let other = sample(&dir.0);
        vault.open(other.session().expect("open"));
        assert!(!vault.is_open());
        assert!(other.set_file(Path::new("/elsewhere.kdbx")));
        assert!(!other.is_open());
    }

    #[test]
    fn accounts_saved_since_are_found() {
        let dir = Dir::new();
        let vault = sample(&dir.0);
        let p = providers(&vault);
        assert_eq!(rows(&p, "* github").len(), 1);
        let session = vault.session().expect("open");
        session
            .save(&Change::Add(draft("GitHub", "", "", "x")))
            .expect("saved");
        assert_eq!(titles(&p, "* github"), ["GitHub"]);
    }

    #[test]
    fn only_web_addresses_are_opened() {
        assert!(is_web("https://a.fr") && is_web("HTTP://a.fr"));
        for url in ["", "https://", "file:///a", "cmd://calc.exe", "a.fr"] {
            assert!(!is_web(url), "{url}");
        }
    }
}
