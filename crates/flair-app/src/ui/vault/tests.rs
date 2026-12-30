use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, Modifiers};

use flair_core::ProviderKind;
use flair_core::i18n::{I18n, Lang};
use flair_providers::Providers;
use flair_providers::vault::{Texts, VaultProvider};
use flair_vault::{Change, Draft, SecretText, Session};

use super::super::tests::{app, ctrl, named, press, type_text};
use super::super::{Flair, Message, Which};
use super::{Failure, Msg};

const MASTER: &str = "correct horse battery staple";

/// The interface on an empty folder of its own.
pub struct Trial {
    pub app: Flair,
    folder: PathBuf,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Trial {
    /// No vault yet.
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("flair-ui-vault-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let mut app = app();
        app.vault.vault.set_file(&folder.join("flair.kdbx"));
        let texts = Texts::new(&I18n::new(Lang::Fr));
        app.provider = Arc::new(Providers::new(
            vec![Arc::new(VaultProvider::new(
                app.vault.vault.clone(),
                texts,
                false,
            ))],
            8,
            None,
        ));
        Self { app, folder }
    }

    /// A vault with three accounts, closed.
    pub fn with_vault() -> Self {
        let trial = Self::new();
        let session = Session::create_for_tests(&trial.app.vault.vault.file(), &MASTER.into())
            .expect("created");
        for (name, user, url, password) in [
            ("Banque", "tomu", "", "PASS-banque"),
            (
                "Google",
                "moi@gmail.com",
                "https://google.com",
                "PASS-google",
            ),
            ("Vide", "", "", ""),
        ] {
            let draft = Draft {
                name: name.into(),
                user: user.into(),
                url: url.into(),
                password: password.into(),
                ..Draft::default()
            };
            session.save(&Change::Add(draft)).expect("saved");
        }
        trial
    }

    /// The same, open.
    pub fn open() -> Self {
        let trial = Self::with_vault();
        let file = trial.app.vault.vault.file();
        let session = Session::open(&file, &MASTER.into()).expect("opened");
        trial.app.vault.vault.open(session);
        trial
    }

    pub fn titles(&self) -> Vec<&str> {
        self.app.results.iter().map(|r| r.title.as_str()).collect()
    }

    pub fn enter(&mut self) {
        named(&mut self.app, Named::Enter, Code::Enter);
    }

    fn fill(&mut self, index: usize, text: &str) {
        let _ = self
            .app
            .update(Message::Vault(Msg::Input(index, text.into())));
    }

    fn notes(&self) -> Vec<String> {
        let gate = self.app.vault.gate.as_deref().expect("gate");
        self.app.gate_lines_text(gate)
    }

    fn says(&self, id: &str) -> bool {
        let text = self.app.i18n.t(id);
        self.notes().contains(&text)
    }
}

#[test]
fn a_closed_vault_asks_for_its_password_then_lists() {
    let mut t = Trial::with_vault();
    type_text(&mut t.app, "* google");
    assert_eq!(t.titles(), ["Coffre fermé"]);
    t.enter();
    assert!(t.app.vault.gate.is_some());
    // Empty: nothing to try.
    t.enter();
    assert!(!t.says("vault-opening"));
    t.fill(0, "wrong");
    t.enter();
    assert!(t.says("vault-opening"));
    // One attempt at a time: the field is ignored meanwhile.
    t.fill(0, "other");
    assert!(t.says("vault-opening"));
    let wrong = Msg::Opened(Err(Failure("vault-wrong-password")));
    let _ = t.app.update(Message::Vault(wrong));
    assert!(t.says("vault-wrong-password"));
    assert!(!t.app.vault.vault.is_open());
    t.fill(0, MASTER);
    assert!(t.notes().is_empty(), "typing again clears the error");
    t.enter();
    let session = Session::open(&t.app.vault.vault.file(), &MASTER.into()).expect("opened");
    let _ = t.app.update(Message::Vault(Msg::Opened(Ok(session))));
    assert!(t.app.vault.gate.is_none() && t.app.vault.vault.is_open());
    // Back on the same search.
    assert_eq!(t.app.input, "* google");
    type_text(&mut t.app, "* google");
    assert_eq!(t.titles(), ["Google"]);
}

#[test]
fn a_damaged_vault_offers_its_backups() {
    let mut t = Trial::with_vault();
    type_text(&mut t.app, "*");
    t.enter();
    t.fill(0, "x");
    let damaged = Msg::Opened(Err(Failure("vault-damaged")));
    let _ = t.app.update(Message::Vault(damaged));
    assert!(t.says("vault-damaged"));
    assert!(t.notes()[1].contains(&t.app.i18n.t("vault-see-backups")));
}

#[test]
fn a_new_vault_is_confirmed_twice() {
    let mut t = Trial::new();
    type_text(&mut t.app, "*");
    assert_eq!(
        t.titles(),
        ["Créer un coffre", "Ouvrir un coffre KeePass existant"]
    );
    t.enter();
    t.fill(0, "too short");
    press(
        &mut t.app,
        Key::Named(Named::Enter),
        Code::Enter,
        Modifiers::CTRL,
    );
    assert_eq!(t.notes()[0], "12 caractères au moins");
    t.fill(0, MASTER);
    t.fill(1, "something else");
    t.enter();
    assert!(t.says("vault-mismatch"));
    t.fill(1, MASTER);
    t.enter();
    assert!(t.says("vault-create-warning"), "{:?}", t.notes());
    // Changing something asks again.
    t.fill(1, MASTER);
    assert!(!t.says("vault-create-warning"));
    t.enter();
    t.enter();
    assert!(t.says("vault-creating"));
    // Written by a thread.
    let file = t.app.vault.vault.file();
    let session = (0..200)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            Session::open(&file, &MASTER.into()).ok()
        })
        .expect("created");
    let _ = t.app.update(Message::Vault(Msg::Opened(Ok(session))));
    type_text(&mut t.app, "*");
    assert_eq!(t.titles(), ["Ajouter un compte"]);
}

#[test]
fn a_short_password_is_warned_about_but_a_phrase_is_not() {
    let mut t = Trial::new();
    type_text(&mut t.app, "*");
    t.enter();
    t.fill(0, "fourteen chars");
    assert!(t.says("vault-short-warning"));
    t.fill(0, "twenty characters and");
    assert!(!t.says("vault-short-warning"));
    ctrl(&mut t.app, "g", Code::KeyG);
    let phrase = t.notes()[0].clone();
    assert_eq!(phrase.split('-').filter(|w| !w.is_empty()).count(), 6);
    let gate = t.app.vault.gate.as_deref().expect("gate");
    assert_eq!(gate.values_len(), [0, 0], "to be typed again");
    ctrl(&mut t.app, "g", Code::KeyG);
    assert_ne!(t.notes()[0], phrase);
}

#[test]
fn leaving_forgets_what_was_typed() {
    let mut t = Trial::with_vault();
    type_text(&mut t.app, "* google");
    t.enter();
    t.fill(0, "secret");
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(t.app.vault.gate.is_none());
    assert_eq!(t.app.input, "* google");
    t.app.config.keep_last_query = true;
    t.enter();
    let _ = t.app.hide();
    assert!(t.app.vault.gate.is_none());
    // Not shown again to whoever is there next.
    assert!(t.app.input.is_empty() && t.app.results.is_empty());
}

#[test]
fn enter_copies_the_password_and_hides() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    t.enter();
    assert_eq!(t.app.vault.copied, ["PASS-google"]);
    assert!(!t.app.visible);
}

#[test]
fn ctrl_c_copies_without_hiding() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "c", Code::KeyC);
    assert_eq!(t.app.vault.copied, ["PASS-google"]);
    assert!(t.app.visible);
    let flash = t.app.favorite_flash.clone().expect("said");
    assert!(flash.message.expect("text").contains("30 s"));
}

#[test]
fn the_identifier_is_copied_apart() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    let _ = t.app.activate(0, Which::Secondary);
    assert!(!t.app.visible && t.app.vault.copied.is_empty());
    let _ = t.app.show();
    // Neither an identifier nor a site: said, and nothing else is done.
    type_text(&mut t.app, "* vide");
    let _ = t.app.activate(0, Which::Secondary);
    assert!(t.app.visible);
    let _ = t.app.activate(0, Which::Raw);
    assert!(t.app.visible && t.app.vault.copied.is_empty());
}

#[test]
fn ctrl_f_and_tab_do_nothing_wrong() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* goo");
    ctrl(&mut t.app, "f", Code::KeyF);
    assert!(t.app.favorites.ids().is_empty());
    named(&mut t.app, Named::Tab, Code::Tab);
    assert_eq!(t.app.input, "* Google", "the prefix stays");
}

#[test]
fn without_the_setting_a_star_is_a_character() {
    let mut t = Trial::open();
    t.app.config.providers.vault = false;
    let query = t.app.query("* google");
    assert_eq!((query.filter, query.text.as_str()), (None, "* google"));
}

#[test]
fn a_change_made_elsewhere_is_read_once_per_show() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* github");
    assert_eq!(t.titles(), ["Ajouter un compte « github »"]);
    let file = t.app.vault.vault.file();
    let other = Session::open(&file, &MASTER.into()).expect("opened");
    let draft = Draft {
        name: "GitHub".into(),
        ..Draft::default()
    };
    other.save(&Change::Add(draft)).expect("saved");
    let session = t.app.vault.vault.session().expect("open");
    assert!(session.changed_elsewhere());
    let _ = t.app.hide();
    let _ = t.app.show();
    // The search starts the reading.
    type_text(&mut t.app, "* github");
    for _ in 0..200 {
        if !session.changed_elsewhere() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = t.app.update(Message::Vault(Msg::Reread(Ok(true))));
    type_text(&mut t.app, "* github");
    assert_eq!(t.titles(), ["GitHub"]);
    assert!(
        t.app
            .results
            .iter()
            .all(|r| r.provider == ProviderKind::Vault)
    );
}

#[test]
fn messages_never_show_a_secret() {
    let message = Message::Vault(Msg::Input(0, SecretText::from("MARKER-secret")));
    assert!(!format!("{message:?}").contains("MARKER"));
    let t = Trial::open();
    let session = t.app.vault.vault.session().expect("open");
    let message = format!("{:?}", Message::Vault(Msg::Opened(Ok(session))));
    assert!(!message.contains("Google") && !message.contains("kdbx"));
}
