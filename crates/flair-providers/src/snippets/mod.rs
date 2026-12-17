//! Snippets in the results: found by name, keyword, tag or a piece of their
//! text, without prefix, ranked with the other results. `#tag` in the query
//! keeps the snippets with that tag; a keyword typed exactly comes first.
//!
//! Placeholders are not evaluated while typing (no clipboard read at each
//! key): rows show the source text, and the action carries the snippet id.

pub mod expand;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use flair_core::frecency::Frecency;
use flair_core::result::{BuiltinIcon, SnippetMode};
use flair_core::snippets::store::SnippetStore;
use flair_core::snippets::{Snippet, markup};
use flair_core::{
    Action, CancellationToken, IconSource, Provider, ProviderKind, Query, ResultItem,
};

use crate::saved::{self, Folded, MAX_LIST_ROWS, MAX_ROWS, Parsed, Search, cut, list_score, parse};
#[cfg(test)]
use crate::saved::{EXACT_KEYWORD_SCORE, SUBTITLE_CHARS, now};

/// The snippets, shared by the search and the interface (pin, delete…),
/// with the folded forms the search compares, rebuilt after each change.
#[derive(Debug, Default)]
pub struct Snippets {
    store: Mutex<SnippetStore>,
    index: Mutex<Index>,
}

pub type SharedSnippets = Arc<Snippets>;

impl Snippets {
    pub fn new(store: SnippetStore) -> Arc<Self> {
        Arc::new(Self {
            store: Mutex::new(store),
            index: Mutex::default(),
        })
    }

    /// The store, to change snippets. `None` only if a thread panicked
    /// while holding it.
    pub fn store(&self) -> Option<MutexGuard<'_, SnippetStore>> {
        self.store.lock().ok()
    }
}

/// Lowercase and accent-free forms of the snippets, in the store order.
#[derive(Debug, Default)]
struct Index {
    generation: Option<u64>,
    entries: Vec<Folded>,
}

fn folded(snippet: &Snippet) -> Folded {
    // What is pasted is searched, without the formatting markers.
    Folded::new(
        snippet,
        &markup::plain(&markup::parse(&snippet.text), &markup::keep),
    )
}

/// Prefix of result ids (`snippet:<uuid>`), also used by the frecency.
pub const ID_PREFIX: &str = "snippet:";

/// The snippet id behind a result id.
pub fn snippet_id(result_id: &str) -> Option<&str> {
    result_id.strip_prefix(ID_PREFIX)
}

/// What the rows offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Action of `Enter` (`snippets.primary_action`).
    pub primary: SnippetMode,
    /// Pasting into the active application works here; otherwise every
    /// action copies, so that the label tells the truth.
    pub can_paste: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            primary: SnippetMode::Paste,
            can_paste: false,
        }
    }
}

impl Settings {
    /// `Enter` (primary), `Ctrl+Enter` (the other one), `Alt+Enter` (paste
    /// without formatting).
    fn actions(self, id: &str) -> Vec<Action> {
        let action = |mode| Action::Snippet {
            id: id.to_owned(),
            mode,
        };
        if !self.can_paste {
            // `Ctrl+Enter` copies too, `Alt+Enter` without formatting.
            return vec![
                action(SnippetMode::Copy),
                action(SnippetMode::Copy),
                action(SnippetMode::PastePlain),
            ];
        }
        let secondary = match self.primary {
            SnippetMode::Copy => SnippetMode::Paste,
            _ => SnippetMode::Copy,
        };
        vec![
            action(self.primary),
            action(secondary),
            action(SnippetMode::PastePlain),
        ]
    }
}

pub struct SnippetsProvider {
    snippets: SharedSnippets,
    frecency: Arc<Mutex<Frecency>>,
    primary: SnippetMode,
    /// Read at each query: depends on the window used before Flair.
    can_paste: Arc<AtomicBool>,
}

/// The first non-empty line of the text, formatting markers removed,
/// placeholders as typed, cut at a word end.
fn preview(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    cut(&markup::plain(&markup::parse(line), &markup::keep))
}

impl SnippetsProvider {
    pub fn new(
        snippets: SharedSnippets,
        frecency: Arc<Mutex<Frecency>>,
        primary: SnippetMode,
        can_paste: Arc<AtomicBool>,
    ) -> Self {
        Self {
            snippets,
            frecency,
            primary,
            can_paste,
        }
    }

    fn settings(&self) -> Settings {
        Settings {
            primary: self.primary,
            can_paste: self.can_paste.load(Ordering::Relaxed),
        }
    }

    /// The rows of the matching snippets, best first, at most `max`. Locks
    /// the store, then the index.
    fn search(
        &self,
        parsed: &Parsed,
        max: usize,
        cancel: Option<&CancellationToken>,
        score: impl Fn(&Snippet, f32, f32) -> f32,
    ) -> Option<Vec<ResultItem>> {
        let mut store = self.snippets.store.lock().ok()?;
        let generation = store.generation();
        let snippets = store.snippets();
        let mut index = self.snippets.index.lock().ok()?;
        if index.generation != Some(generation) {
            index.entries = snippets.iter().map(folded).collect();
            index.generation = Some(generation);
        }
        let search = Search {
            items: snippets,
            folded: &index.entries,
            prefix: ID_PREFIX,
            frecency: &self.frecency,
        };
        search.run(parsed, max, cancel, score, |i| self.row(&snippets[i]))
    }

    /// The row of a snippet (no score, nothing highlighted).
    pub fn row(&self, snippet: &Snippet) -> ResultItem {
        let preview = preview(&snippet.text);
        let subtitle = match &snippet.keyword {
            Some(keyword) if preview.is_empty() => keyword.clone(),
            Some(keyword) => format!("{keyword} · {preview}"),
            None => preview,
        };
        ResultItem {
            id: format!("{ID_PREFIX}{}", snippet.id),
            title: snippet.name.clone(),
            subtitle: Some(subtitle),
            icon: IconSource::Builtin(BuiltinIcon::Snippet(snippet.icon)),
            score: 0.0,
            match_indices: vec![],
            actions: self.settings().actions(&snippet.id),
            provider: ProviderKind::Snippet,
        }
    }

    /// `> snippets`: every snippet, pinned ones first, then by frecency, then
    /// by name; with a filter (`adr`, `#travail`), the matching ones, best
    /// first (pinned ones still first).
    pub fn list(&self, filter: &str) -> Vec<ResultItem> {
        self.search(&parse(filter), MAX_LIST_ROWS, None, list_score)
            .unwrap_or_default()
    }

    /// Every tag in use, in the order of the snippets (no duplicates, case
    /// ignored).
    pub fn tags(&self) -> Vec<String> {
        self.snippets
            .store()
            .map(|mut store| saved::tags(store.snippets()))
            .unwrap_or_default()
    }
}

impl Provider for SnippetsProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Snippet
    }

    fn query(&self, q: &Query, cancel: &CancellationToken) -> Vec<ResultItem> {
        if q.is_empty() || !q.accepts(ProviderKind::Snippet) {
            return Vec::new();
        }
        let parsed = parse(&q.text);
        self.search(&parsed, MAX_ROWS, Some(cancel), |_, matched, used| {
            matched + ProviderKind::Snippet.rank_bonus() + used
        })
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(name: &str, text: &str, keyword: Option<&str>, tags: &[&str]) -> Snippet {
        Snippet {
            keyword: keyword.map(str::to_owned),
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            ..Snippet::new(name, text)
        }
    }

    fn provider(snippets: Vec<Snippet>) -> SnippetsProvider {
        SnippetsProvider::new(
            Snippets::new(SnippetStore::in_memory(snippets)),
            Arc::new(Mutex::new(Frecency::in_memory())),
            SnippetMode::Paste,
            Arc::default(),
        )
    }

    fn sample() -> SnippetsProvider {
        provider(vec![
            snippet(
                "Adresse pro",
                "**Jeanne Martin**\n12 rue des Lilas\n69003 Lyon",
                Some(";adr"),
                &["travail"],
            ),
            snippet(
                "Signature",
                "Cordialement,\nJeanne",
                Some("!sig"),
                &["travail", "mail"],
            ),
            snippet(
                "Adresse perso",
                "3 place Bellecour",
                Some(";adrp"),
                &["perso"],
            ),
            snippet("Merci", "Merci pour votre retour sur l'adresse", None, &[]),
        ])
    }

    fn titles(p: &SnippetsProvider, text: &str) -> Vec<String> {
        let mut r = p.query(&Query::parse(text), &CancellationToken::new());
        r.sort_by(|a, b| b.score.total_cmp(&a.score));
        r.into_iter().map(|i| i.title).collect()
    }

    #[test]
    fn found_by_name_keyword_tag_and_text() {
        let p = sample();
        // Same score: by name.
        assert_eq!(titles(&p, "adr")[..2], ["Adresse perso", "Adresse pro"]);
        assert_eq!(titles(&p, "sig"), ["Signature"]);
        assert_eq!(titles(&p, "lilas"), ["Adresse pro"]);
        assert!(titles(&p, "zzz").is_empty());
        assert!(titles(&p, "").is_empty());
        // Other prefixes exclude snippets.
        assert!(titles(&p, "= adr").is_empty());
    }

    #[test]
    fn an_exact_keyword_comes_first() {
        let p = sample();
        assert_eq!(titles(&p, ";adrp")[0], "Adresse perso");
        assert_eq!(titles(&p, ";ADR")[0], "Adresse pro");
        let r = p.query(&Query::parse(";adr"), &CancellationToken::new());
        let best = r.iter().map(|i| i.score).fold(0.0, f32::max);
        assert!(best >= EXACT_KEYWORD_SCORE);
    }

    #[test]
    fn hash_tags_filter() {
        let p = sample();
        let mut work = titles(&p, "#travail");
        work.sort();
        assert_eq!(work, ["Adresse pro", "Signature"]);
        assert_eq!(titles(&p, "#travail adr"), ["Adresse pro"]);
        assert_eq!(titles(&p, "#perso adr"), ["Adresse perso"]);
        assert_eq!(titles(&p, "#trav sig"), ["Signature"]);
        assert!(titles(&p, "#inconnu").is_empty());
    }

    #[test]
    fn text_matches_rank_below_names() {
        let p = sample();
        let r = p.query(&Query::parse("adresse"), &CancellationToken::new());
        let score = |t: &str| r.iter().find(|i| i.title == t).map(|i| i.score);
        let by_text = score("Merci").expect("found by its text");
        let by_name = score("Adresse perso").expect("found by its name");
        assert!(by_name > by_text + 1.0, "{by_name} vs {by_text}");
        // Below an application whose name matches exactly.
        let app = 2.0 + 2.0 + ProviderKind::App.rank_bonus();
        assert!(by_text < app, "{by_text}");
    }

    #[test]
    fn rows_show_the_keyword_and_the_first_line() {
        let p = sample();
        let r = p.query(&Query::parse("adresse pro"), &CancellationToken::new());
        let row = r.iter().find(|i| i.title == "Adresse pro").expect("row");
        assert_eq!(row.subtitle.as_deref(), Some(";adr · Jeanne Martin"));
        assert_eq!(snippet_id(&row.id).map(str::len), Some(36));
        assert_eq!(row.provider, ProviderKind::Snippet);
        let long = "mot ".repeat(40);
        let shown = preview(&format!("\n\n  {long}"));
        assert!(shown.ends_with("mot…"), "{shown}");
        assert!(shown.chars().count() <= SUBTITLE_CHARS + 1);
    }

    #[test]
    fn actions_tell_the_truth() {
        let id = "x";
        let modes = |s: Settings| -> Vec<SnippetMode> {
            s.actions(id)
                .into_iter()
                .filter_map(|a| match a {
                    Action::Snippet { mode, .. } => Some(mode),
                    _ => None,
                })
                .collect()
        };
        // Pasting not possible here: copy, labeled as such (plain text with
        // Alt+Enter).
        assert_eq!(
            modes(Settings::default()),
            [
                SnippetMode::Copy,
                SnippetMode::Copy,
                SnippetMode::PastePlain
            ]
        );
        let paste = Settings {
            primary: SnippetMode::Paste,
            can_paste: true,
        };
        assert_eq!(
            modes(paste),
            [
                SnippetMode::Paste,
                SnippetMode::Copy,
                SnippetMode::PastePlain
            ]
        );
        let copy = Settings {
            primary: SnippetMode::Copy,
            ..paste
        };
        assert_eq!(
            modes(copy),
            [
                SnippetMode::Copy,
                SnippetMode::Paste,
                SnippetMode::PastePlain
            ]
        );
    }

    #[test]
    fn rows_follow_the_window_used_before_flair() {
        let provider = sample();
        let label = || provider.list("")[0].actions[0].label_id();
        assert_eq!(label(), "action-copy");
        provider.can_paste.store(true, Ordering::Relaxed);
        assert_eq!(label(), "action-paste");
    }

    #[test]
    fn the_list_puts_pinned_then_used_then_names() {
        let mut snippets = vec![
            snippet("Zèbre", "z", None, &[]),
            snippet("abeille", "a", None, &[]),
            snippet("Merle", "m", None, &[]),
            snippet("Chat", "c", None, &["perso"]),
        ];
        snippets[2].pinned = true;
        let used = format!("{ID_PREFIX}{}", snippets[0].id);
        let p = provider(snippets);
        if let Ok(mut f) = p.frecency.lock() {
            f.record(&used, now());
        }
        let list: Vec<String> = p.list("").into_iter().map(|i| i.title).collect();
        assert_eq!(list, ["Merle", "Zèbre", "abeille", "Chat"]);
        let filtered: Vec<String> = p.list("#perso").into_iter().map(|i| i.title).collect();
        assert_eq!(filtered, ["Chat"]);
        let found: Vec<String> = p.list("abei").into_iter().map(|i| i.title).collect();
        assert_eq!(found, ["abeille"]);
    }

    #[test]
    fn tags_are_listed_once() {
        assert_eq!(sample().tags(), ["travail", "mail", "perso"]);
    }

    #[test]
    fn five_thousand_snippets_answer_quickly() {
        let snippets: Vec<Snippet> = (0..5000)
            .map(|i| {
                snippet(
                    &format!("Snippet numéro {i}"),
                    &format!("Bonjour,\nvoici le texte {i} du modèle de réponse"),
                    Some(&format!(";s{i}x")),
                    &["travail"],
                )
            })
            .collect();
        let p = provider(snippets);
        let start = std::time::Instant::now();
        let r = p.query(&Query::parse("réponse"), &CancellationToken::new());
        assert_eq!(r.len(), MAX_ROWS);
        // Loose bound for slow debug builds; the benchmark checks 2 ms in release.
        assert!(start.elapsed().as_millis() < 2000);
    }
}
