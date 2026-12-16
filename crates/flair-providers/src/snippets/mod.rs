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
use flair_core::rank::{Match, PENALTY_ALTERNATIVE, Prepared, Ranker, fold_text};
use flair_core::result::{BuiltinIcon, SnippetMode};
use flair_core::snippets::store::SnippetStore;
use flair_core::snippets::{Snippet, markup};
use flair_core::{
    Action, CancellationToken, IconSource, Provider, ProviderKind, Query, ResultItem,
};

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

#[derive(Debug)]
struct Folded {
    /// Name, then keyword and tags: a query char missing from one of them
    /// cannot match it.
    names: Vec<String>,
    /// The whole text, its spaces and line breaks made single spaces.
    text: String,
}

impl Folded {
    fn new(s: &Snippet) -> Self {
        let names = std::iter::once(&s.name)
            .chain(&s.keyword)
            .chain(&s.tags)
            .map(|n| fold_text(n))
            .collect();
        // What is pasted is searched, without the formatting markers.
        let plain = markup::plain(&markup::parse(&s.text), &markup::keep);
        let text = fold_text(&plain)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        Self { names, text }
    }
}

/// Prefix of result ids (`snippet:<uuid>`), also used by the frecency.
pub const ID_PREFIX: &str = "snippet:";

/// Score of a snippet found by its text (every query word is in it): below
/// any match of a name, so a word of the text never puts a snippet before an
/// application whose name matches.
const TEXT_SCORE: f32 = 0.5;
/// Rows built for one query: the merged list keeps far fewer.
const MAX_ROWS: usize = 50;
/// Rows of `> snippets` (scrolled list).
const MAX_LIST_ROWS: usize = 500;
/// A keyword typed exactly puts its snippet first.
const EXACT_KEYWORD_SCORE: f32 = 100.0;
/// Characters of the text shown under the name.
const SUBTITLE_CHARS: usize = 80;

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

/// A query split into its `#tags` and its text, prepared once.
struct Parsed {
    tags: Vec<String>,
    text: String,
    prepared: Prepared,
    /// Folded words, searched in the text.
    words: Vec<String>,
    /// Folded chars of the text, all needed for a name to match.
    chars: Vec<char>,
}

fn parse(text: &str) -> Parsed {
    let mut tags = Vec::new();
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        match word.strip_prefix('#') {
            Some(tag) if !tag.is_empty() => tags.push(tag.to_lowercase()),
            _ => words.push(word),
        }
    }
    let text = words.join(" ");
    let words: Vec<String> = words.iter().map(|w| fold_text(w)).collect();
    let mut chars: Vec<char> = words.iter().flat_map(|w| w.chars()).collect();
    chars.sort_unstable();
    chars.dedup();
    Parsed {
        tags,
        prepared: Prepared::new(&text),
        text,
        words,
        chars,
    }
}

impl Parsed {
    /// Best match of a snippet: its name (highlighted), keyword and tags
    /// (small penalty), or else its text, where every word must appear (low
    /// score). A keyword typed exactly wins over everything.
    fn best_match(&self, ranker: &mut Ranker, snippet: &Snippet, folded: &Folded) -> Option<Match> {
        if snippet
            .keyword
            .as_deref()
            .is_some_and(|k| k.to_lowercase() == self.text.to_lowercase())
        {
            return Some(Match {
                score: EXACT_KEYWORD_SCORE,
                indices: Vec::new(),
            });
        }
        // The name (highlighted), then the keyword and tags (small penalty),
        // as `Ranker::match_names`. Cheap test first: the fuzzy matcher only
        // runs on a field holding every char of the query.
        let mut best: Option<Match> = None;
        let fields = std::iter::once(&snippet.name)
            .chain(&snippet.keyword)
            .chain(&snippet.tags);
        for (i, (field, folded)) in fields.zip(&folded.names).enumerate() {
            if !self.chars.iter().all(|c| folded.contains(*c)) {
                continue;
            }
            let Some(mut m) = ranker.match_text(&self.prepared, field) else {
                continue;
            };
            if i > 0 {
                m = Match {
                    score: m.score - PENALTY_ALTERNATIVE,
                    indices: Vec::new(),
                };
            }
            if best.as_ref().is_none_or(|b| m.score > b.score) {
                best = Some(m);
            }
        }
        if best.is_some() {
            return best;
        }
        self.words
            .iter()
            .all(|w| folded.text.contains(w.as_str()))
            .then(|| Match {
                score: TEXT_SCORE,
                indices: Vec::new(),
            })
    }
}

/// Every `#tag` of the query begins a tag of the snippet (`#trav` keeps
/// `travail`).
fn has_tags(snippet: &Snippet, tags: &[String]) -> bool {
    tags.iter().all(|wanted| {
        snippet
            .tags
            .iter()
            .any(|t| t.to_lowercase().starts_with(wanted.as_str()))
    })
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The first non-empty line of the text, formatting markers removed,
/// placeholders as typed, cut at a word end.
fn preview(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let line = markup::plain(&markup::parse(line), &markup::keep);
    let line = line.trim();
    if line.chars().count() <= SUBTITLE_CHARS {
        return line.to_owned();
    }
    let cut: String = line.chars().take(SUBTITLE_CHARS).collect();
    let cut = match cut.rfind(char::is_whitespace) {
        Some(space) if space > SUBTITLE_CHARS / 2 => &cut[..space],
        _ => cut.as_str(),
    };
    format!("{}…", cut.trim_end())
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

    /// Scores the snippets kept by `keep` (with their store index), best
    /// first, at most `max`, then builds their rows. Locks the store, then
    /// the index.
    fn search(
        &self,
        parsed: &Parsed,
        max: usize,
        cancel: Option<&CancellationToken>,
        score: impl Fn(&Snippet, Option<Match>, f32) -> Option<(f32, Vec<u32>)>,
    ) -> Option<Vec<ResultItem>> {
        let mut store = self.snippets.store.lock().ok()?;
        let generation = store.generation();
        let snippets = store.snippets();
        let mut index = self.snippets.index.lock().ok()?;
        if index.generation != Some(generation) {
            index.entries = snippets.iter().map(Folded::new).collect();
            index.generation = Some(generation);
        }
        let frecency = self.frecency.lock().ok();
        let now = now();
        let mut ranker = Ranker::new();
        let mut id = String::new();
        let mut scored: Vec<(f32, usize, Vec<u32>)> = Vec::new();
        for (i, (snippet, folded)) in snippets.iter().zip(&index.entries).enumerate() {
            if i % 256 == 0 && cancel.is_some_and(CancellationToken::is_cancelled) {
                return None;
            }
            if !has_tags(snippet, &parsed.tags) {
                continue;
            }
            let m = if parsed.prepared.is_empty() {
                None
            } else {
                match parsed.best_match(&mut ranker, snippet, folded) {
                    Some(m) => Some(m),
                    None => continue,
                }
            };
            id.clear();
            id.push_str(ID_PREFIX);
            id.push_str(&snippet.id);
            let used = frecency.as_ref().map_or(0.0, |f| f.bonus(&id, now));
            if let Some((s, indices)) = score(snippet, m, used) {
                scored.push((s, i, indices));
            }
        }
        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0).then_with(|| {
                let (x, y) = (&snippets[a.1].name, &snippets[b.1].name);
                x.to_lowercase().cmp(&y.to_lowercase())
            })
        });
        scored.truncate(max);
        Some(
            scored
                .into_iter()
                .map(|(s, i, indices)| {
                    let mut item = self.row(&snippets[i]);
                    item.score = s;
                    item.match_indices = indices;
                    item
                })
                .collect(),
        )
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
        // Pinned snippets are lifted above any score.
        const PINNED: f32 = 1000.0;
        let parsed = parse(filter);
        self.search(&parsed, MAX_LIST_ROWS, None, |s, m, used| {
            let pinned = if s.pinned { PINNED } else { 0.0 };
            let (score, indices) = m.map_or((0.0, Vec::new()), |m| (m.score, m.indices));
            Some((pinned + score + used, indices))
        })
        .unwrap_or_default()
    }

    /// Every tag in use, in the order of the snippets (no duplicates, case
    /// ignored).
    pub fn tags(&self) -> Vec<String> {
        let Some(mut store) = self.snippets.store() else {
            return Vec::new();
        };
        let mut tags: Vec<String> = Vec::new();
        for tag in store.snippets().iter().flat_map(|s| &s.tags) {
            if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                tags.push(tag.clone());
            }
        }
        tags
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
        self.search(&parsed, MAX_ROWS, Some(cancel), |_, m, used| {
            // `#travail` alone: every snippet with the tag.
            let (score, indices) = m.map_or((0.0, Vec::new()), |m| (m.score, m.indices));
            Some((score + ProviderKind::Snippet.rank_bonus() + used, indices))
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
