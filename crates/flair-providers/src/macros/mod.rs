//! Macros in the results: found by name, keyword, tag or description,
//! without prefix, ranked with the other results (`#tag` keeps the snippets
//! and the macros with that tag).
//!
//! Scripts are checked once after each change, not at each key: the row of
//! a macro that cannot run says the line of its error.

pub mod runtime;

use std::sync::{Arc, Mutex, MutexGuard};

use flair_core::frecency::Frecency;
use flair_core::macros::Macro;
use flair_core::macros::check::{Checker, Context, Report};
use flair_core::macros::keys::KeyCombo;
use flair_core::macros::store::MacroStore;
use flair_core::result::BuiltinIcon;
use flair_core::snippets::same_name;
use flair_core::{
    Action, CancellationToken, IconSource, Provider, ProviderKind, Query, ResultItem,
};

use crate::saved::{self, Folded, MAX_LIST_ROWS, MAX_ROWS, Parsed, Search, cut, list_score, parse};
use crate::snippets::{SharedSnippets, expand};

/// The macros, shared by the search and the interface (pin, delete…), with
/// what the search needs, made again after each change.
#[derive(Debug, Default)]
pub struct Macros {
    store: Mutex<MacroStore>,
    index: Mutex<Index>,
    /// Ids of the macros whose shortcut the system refused.
    unavailable: Mutex<Vec<String>>,
}

pub type SharedMacros = Arc<Macros>;

impl Macros {
    pub fn new(store: MacroStore) -> Arc<Self> {
        Arc::new(Self {
            store: Mutex::new(store),
            index: Mutex::default(),
            unavailable: Mutex::default(),
        })
    }

    /// The macros whose shortcut the system refused: their row says it.
    pub fn set_unavailable_hotkeys(&self, ids: Vec<String>) {
        if let Ok(mut unavailable) = self.unavailable.lock() {
            *unavailable = ids;
        }
    }

    fn hotkey_unavailable(&self, id: &str) -> bool {
        self.unavailable
            .lock()
            .is_ok_and(|u| u.iter().any(|i| i == id))
    }

    /// The store, to change macros. `None` only if a thread panicked while
    /// holding it.
    pub fn store(&self) -> Option<MutexGuard<'_, MacroStore>> {
        self.store.lock().ok()
    }
}

#[derive(Debug, Default)]
struct Index {
    made_for: Option<MadeFor>,
    folded: Vec<Folded>,
    /// Line of the first error of each script.
    errors: Vec<Option<usize>>,
}

/// What the index depends on: the macros, the snippets they paste (their
/// arguments count) and Flair's shortcut (forbidden).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MadeFor {
    macros: u64,
    snippets: u64,
    hotkey: Option<KeyCombo>,
}

/// Prefix of result ids (`macro:<uuid>`), also used by the frecency.
pub const ID_PREFIX: &str = "macro:";

/// The macro id behind a result id.
pub fn macro_id(result_id: &str) -> Option<&str> {
    result_id.strip_prefix(ID_PREFIX)
}

/// Translated texts of the rows.
#[derive(Debug, Clone, Default)]
pub struct Texts {
    /// « Erreur ligne %l ».
    pub error_line: String,
    /// « Raccourci indisponible ».
    pub hotkey_unavailable: String,
}

impl Texts {
    pub fn new(i18n: &flair_core::i18n::I18n) -> Self {
        Self {
            error_line: i18n.t_args("macro-error-line", &[("line", "%l")]),
            hotkey_unavailable: i18n.t("macro-hotkey-unavailable-row"),
        }
    }
}

/// Checks a script with the user's snippets: their names, and the arguments
/// of the pasted ones. `app`: whether an application is on this computer.
pub fn check(
    checker: &Checker,
    script: &str,
    snippets: &SharedSnippets,
    hotkey: Option<&KeyCombo>,
    app: Option<&dyn Fn(&str) -> bool>,
) -> Report {
    let source = |name: &str| {
        let mut store = snippets.store()?;
        let all = store.snippets();
        let text = |name: &str| {
            all.iter()
                .find(|s| same_name(&s.name, name))
                .map(|s| s.text.clone())
        };
        text(name).map(|source| expand::inline(&source, &text))
    };
    checker.check(
        script,
        &Context {
            hotkey,
            app,
            snippet: Some(&source),
        },
    )
}

pub struct MacrosProvider {
    macros: SharedMacros,
    snippets: SharedSnippets,
    frecency: Arc<Mutex<Frecency>>,
    /// Flair's global shortcut, refused in the scripts.
    hotkey: Option<KeyCombo>,
    texts: Texts,
}

impl MacrosProvider {
    pub fn new(
        macros: SharedMacros,
        snippets: SharedSnippets,
        frecency: Arc<Mutex<Frecency>>,
        hotkey: Option<KeyCombo>,
        texts: Texts,
    ) -> Self {
        Self {
            macros,
            snippets,
            frecency,
            hotkey,
            texts,
        }
    }

    /// The rows of the matching macros, best first, at most `max`. Locks the
    /// store of the macros, then the index, then the snippets.
    fn search(
        &self,
        parsed: &Parsed,
        max: usize,
        cancel: Option<&CancellationToken>,
        score: impl Fn(&Macro, f32, f32) -> f32,
    ) -> Option<Vec<ResultItem>> {
        let mut store = self.macros.store.lock().ok()?;
        let generation = store.generation();
        let macros = store.items();
        if macros.is_empty() {
            return Some(Vec::new());
        }
        let mut index = self.macros.index.lock().ok()?;
        let made_for = MadeFor {
            macros: generation,
            snippets: self.snippets.store()?.generation(),
            hotkey: self.hotkey,
        };
        if index.made_for != Some(made_for) {
            // The engine only lives for these checks.
            let checker = Checker::new();
            let error = |m: &Macro| {
                check(
                    &checker,
                    &m.script,
                    &self.snippets,
                    self.hotkey.as_ref(),
                    None,
                )
                .errors
                .first()
                .map(|p| p.place.line)
            };
            index.errors = macros.iter().map(error).collect();
            index.folded = macros
                .iter()
                .map(|m| Folded::new(m, m.description()))
                .collect();
            index.made_for = Some(made_for);
        }
        let search = Search {
            items: macros,
            folded: &index.folded,
            prefix: ID_PREFIX,
            frecency: &self.frecency,
        };
        search.run(parsed, max, cancel, score, |i| {
            self.row(&macros[i], index.errors[i])
        })
    }

    /// The row of a macro (no score, nothing highlighted).
    fn row(&self, item: &Macro, error: Option<usize>) -> ResultItem {
        let error = error.map(|line| self.texts.error_line.replace("%l", &line.to_string()));
        let unavailable = self
            .macros
            .hotkey_unavailable(&item.id)
            .then(|| self.texts.hotkey_unavailable.clone());
        let subtitle: Vec<String> = error
            .into_iter()
            .chain(unavailable)
            .chain(item.keyword.clone())
            .chain(Some(cut(item.description())).filter(|d| !d.is_empty()))
            .collect();
        ResultItem {
            id: format!("{ID_PREFIX}{}", item.id),
            title: item.name.clone(),
            subtitle: Some(subtitle.join(" · ")),
            icon: IconSource::Builtin(BuiltinIcon::Snippet(item.icon)),
            score: 0.0,
            match_indices: vec![],
            actions: vec![Action::Macro {
                id: item.id.clone(),
            }],
            provider: ProviderKind::Macro,
        }
    }

    /// `> macros`: every macro, pinned ones first, then by frecency, then by
    /// name; with a filter (`ticket`, `#travail`), the matching ones, best
    /// first (pinned ones still first).
    pub fn list(&self, filter: &str) -> Vec<ResultItem> {
        self.search(&parse(filter), MAX_LIST_ROWS, None, list_score)
            .unwrap_or_default()
    }

    /// Every tag of the macros, once.
    pub fn tags(&self) -> Vec<String> {
        self.macros
            .store()
            .map(|mut store| saved::tags(store.items()))
            .unwrap_or_default()
    }
}

impl Provider for MacrosProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Macro
    }

    fn query(&self, q: &Query, cancel: &CancellationToken) -> Vec<ResultItem> {
        if q.is_empty() || !q.accepts(ProviderKind::Macro) {
            return Vec::new();
        }
        self.search(
            &parse(&q.text),
            MAX_ROWS,
            Some(cancel),
            |_, matched, used| matched + ProviderKind::Macro.rank_bonus() + used,
        )
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snippets::Snippets;
    use flair_core::i18n::{I18n, Lang};
    use flair_core::snippets::Snippet;
    use flair_core::snippets::store::SnippetStore;

    fn item(name: &str, script: &str, keyword: Option<&str>, tags: &[&str]) -> Macro {
        Macro {
            keyword: keyword.map(str::to_owned),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            ..Macro::new(name, script)
        }
    }

    fn provider(macros: Vec<Macro>) -> MacrosProvider {
        let hotkey = flair_core::settings::hotkey::Hotkey::parse("Alt+Space").expect("valid");
        MacrosProvider::new(
            Macros::new(MacroStore::in_memory(macros)),
            Snippets::new(SnippetStore::in_memory(vec![])),
            Arc::new(Mutex::new(Frecency::in_memory())),
            KeyCombo::from_hotkey(&hotkey),
            Texts::new(&I18n::new(Lang::Fr)),
        )
    }

    fn sample() -> MacrosProvider {
        provider(vec![
            item(
                "Nouveau ticket",
                "// Ouvre un ticket dans Firefox\nkey(\"ctrl+t\");",
                Some("!ticket"),
                &["travail"],
            ),
            item("Musique", "key(\"media_play_pause\");", Some("!tic"), &[]),
            item("Cassée", "key(\"a\");\nkey(\"b\";", None, &["travail"]),
        ])
    }

    fn rows(p: &MacrosProvider, text: &str) -> Vec<ResultItem> {
        let mut r = p.query(&Query::parse(text), &CancellationToken::new());
        r.sort_by(|a, b| b.score.total_cmp(&a.score));
        r
    }

    fn titles(p: &MacrosProvider, text: &str) -> Vec<String> {
        rows(p, text).into_iter().map(|i| i.title).collect()
    }

    #[test]
    fn found_by_name_keyword_tag_and_description() {
        let p = sample();
        assert_eq!(titles(&p, "ticket")[0], "Nouveau ticket");
        assert_eq!(titles(&p, "!tic")[0], "Musique");
        assert_eq!(titles(&p, "!TICKET")[0], "Nouveau ticket");
        assert_eq!(titles(&p, "#travail").len(), 2);
        assert_eq!(titles(&p, "#trav nouveau"), ["Nouveau ticket"]);
        assert!(titles(&p, "").is_empty());
        assert!(titles(&p, "= ticket").is_empty());
        // The description counts little: an application named so is first.
        let found = rows(&p, "firefox");
        assert_eq!(found[0].title, "Nouveau ticket");
        assert!(found[0].score < ProviderKind::App.rank_bonus() + 1.0);
    }

    #[test]
    fn rows_show_the_error_the_keyword_and_the_description() {
        let p = sample();
        let subtitle = |text: &str| rows(&p, text)[0].subtitle.clone().unwrap_or_default();
        assert_eq!(
            subtitle("nouveau ticket"),
            "!ticket · Ouvre un ticket dans Firefox"
        );
        assert_eq!(subtitle("cassee"), "Erreur ligne 2 · key(\"a\");");
        let row = &rows(&p, "musique")[0];
        assert_eq!(row.actions[0].label_id(), "action-play");
        assert_eq!(macro_id(&row.id).map(str::len), Some(36));
        assert_eq!(row.provider, ProviderKind::Macro);
    }

    #[test]
    fn a_change_of_a_macro_or_a_snippet_checks_again() {
        let p = provider(vec![item(
            "Relance",
            "paste_snippet(\"Mail\");\narg(\"a\", \"x\");",
            None,
            &[],
        )]);
        let subtitle = || p.list("")[0].subtitle.clone().unwrap_or_default();
        assert!(!subtitle().starts_with("Erreur"), "{}", subtitle());
        // Its argument `a` has another default.
        let id = p
            .snippets
            .store()
            .expect("store")
            .add(Snippet::new("Mail", "{argument name=\"a\" default=\"y\"}"))
            .expect("valid");
        assert!(subtitle().starts_with("Erreur ligne 2"), "{}", subtitle());
        p.snippets.store().expect("store").remove(&id);
        assert!(!subtitle().starts_with("Erreur"));
        let mut store = p.macros.store().expect("store");
        let mut changed = store.items()[0].clone();
        changed.script = "key(\"alt+space\");".into();
        store.update(changed, |_, _, _| 0).expect("valid");
        drop(store);
        assert!(subtitle().starts_with("Erreur ligne 1"));
    }

    #[test]
    fn the_list_puts_pinned_then_used_then_names() {
        let mut macros = vec![
            item("Zèbre", "key(\"a\");", None, &[]),
            item("abeille", "key(\"a\");", None, &[]),
            item("Merle", "key(\"a\");", None, &[]),
        ];
        macros[2].pinned = true;
        let used = format!("{ID_PREFIX}{}", macros[0].id);
        let p = provider(macros);
        if let Ok(mut f) = p.frecency.lock() {
            f.record(&used, saved::now());
        }
        let list: Vec<String> = p.list("").into_iter().map(|i| i.title).collect();
        assert_eq!(list, ["Merle", "Zèbre", "abeille"]);
        assert_eq!(p.list("abei").len(), 1);
        assert_eq!(sample().tags(), ["travail"]);
    }
}
