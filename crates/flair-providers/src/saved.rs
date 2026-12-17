//! The search shared by what the user saves (snippets, macros): by name,
//! keyword, tag or text, `#tag` filters, a keyword typed exactly first.

use std::sync::Mutex;

use flair_core::frecency::Frecency;
use flair_core::json_store::Saved;
use flair_core::rank::{Match, PENALTY_ALTERNATIVE, Prepared, Ranker, fold_text};
use flair_core::{CancellationToken, ResultItem};

/// Score of an item found by its text (every query word is in it): below
/// any match of a name, so a word of the text never puts it before an
/// application whose name matches.
const TEXT_SCORE: f32 = 0.5;
/// Rows built for one query: the merged list keeps far fewer.
pub(crate) const MAX_ROWS: usize = 50;
/// Rows of `> snippets` and `> macros` (scrolled list).
pub(crate) const MAX_LIST_ROWS: usize = 500;
/// A keyword typed exactly puts its item first.
pub(crate) const EXACT_KEYWORD_SCORE: f32 = 100.0;
/// Characters of the text shown under the name.
pub(crate) const SUBTITLE_CHARS: usize = 80;

/// Lowercase and accent-free forms of an item.
#[derive(Debug)]
pub(crate) struct Folded {
    /// Name, then keyword and tags: a query char missing from one of them
    /// cannot match it.
    names: Vec<String>,
    /// The whole text, its spaces and line breaks made single spaces.
    text: String,
}

impl Folded {
    /// `text`: what is searched besides the names.
    pub(crate) fn new<T: Saved>(item: &T, text: &str) -> Self {
        let names = std::iter::once(item.name())
            .chain(item.keyword())
            .chain(item.tags().iter().map(String::as_str))
            .map(fold_text)
            .collect();
        let text = fold_text(text)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        Self { names, text }
    }
}

/// A query split into its `#tags` and its text, prepared once.
pub(crate) struct Parsed {
    tags: Vec<String>,
    text: String,
    prepared: Prepared,
    /// Folded words, searched in the text.
    words: Vec<String>,
    /// Folded chars of the text, all needed for a name to match.
    chars: Vec<char>,
}

pub(crate) fn parse(text: &str) -> Parsed {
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
    /// Best match of an item: its name (highlighted), keyword and tags
    /// (small penalty), or else its text, where every word must appear (low
    /// score). A keyword typed exactly wins over everything.
    fn best_match<T: Saved>(
        &self,
        ranker: &mut Ranker,
        item: &T,
        folded: &Folded,
    ) -> Option<Match> {
        if item
            .keyword()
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
        let fields = std::iter::once(item.name())
            .chain(item.keyword())
            .chain(item.tags().iter().map(String::as_str));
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

/// Every `#tag` of the query begins a tag of the item (`#trav` keeps
/// `travail`).
fn has_tags<T: Saved>(item: &T, tags: &[String]) -> bool {
    tags.iter().all(|wanted| {
        item.tags()
            .iter()
            .any(|t| t.to_lowercase().starts_with(wanted.as_str()))
    })
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Where the items are and how their rows are made.
pub(crate) struct Search<'a, T> {
    pub items: &'a [T],
    /// In the same order.
    pub folded: &'a [Folded],
    /// `snippet:`, `macro:`: prefix of the result ids.
    pub prefix: &'a str,
    pub frecency: &'a Mutex<Frecency>,
}

impl<T: Saved> Search<'_, T> {
    /// Scores the items (item, match, use bonus), best first then by name,
    /// at most `max`, and makes their rows from their index. `None` when
    /// cancelled.
    pub(crate) fn run(
        &self,
        parsed: &Parsed,
        max: usize,
        cancel: Option<&CancellationToken>,
        score: impl Fn(&T, f32, f32) -> f32,
        row: impl Fn(usize) -> ResultItem,
    ) -> Option<Vec<ResultItem>> {
        let frecency = self.frecency.lock().ok();
        let now = now();
        let mut ranker = Ranker::new();
        let mut id = String::new();
        let mut scored: Vec<(f32, usize, Vec<u32>)> = Vec::new();
        for (i, (item, folded)) in self.items.iter().zip(self.folded).enumerate() {
            if i % 256 == 0 && cancel.is_some_and(CancellationToken::is_cancelled) {
                return None;
            }
            if !has_tags(item, &parsed.tags) {
                continue;
            }
            // `#travail` alone: every item with the tag.
            let (matched, indices) = if parsed.prepared.is_empty() {
                (0.0, Vec::new())
            } else {
                match parsed.best_match(&mut ranker, item, folded) {
                    Some(m) => (m.score, m.indices),
                    None => continue,
                }
            };
            id.clear();
            id.push_str(self.prefix);
            id.push_str(item.id());
            let used = frecency.as_ref().map_or(0.0, |f| f.bonus(&id, now));
            scored.push((score(item, matched, used), i, indices));
        }
        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0).then_with(|| {
                let (x, y) = (self.items[a.1].name(), self.items[b.1].name());
                x.to_lowercase().cmp(&y.to_lowercase())
            })
        });
        scored.truncate(max);
        Some(
            scored
                .into_iter()
                .map(|(score, i, match_indices)| ResultItem {
                    score,
                    match_indices,
                    ..row(i)
                })
                .collect(),
        )
    }
}

/// Score in `> snippets` and `> macros`: the pinned ones above any other.
pub(crate) fn list_score<T: Saved>(item: &T, matched: f32, used: f32) -> f32 {
    const PINNED: f32 = 1000.0;
    matched + used + if item.pinned() { PINNED } else { 0.0 }
}

/// Every tag in use, in the order of the items (no duplicates, case
/// ignored).
pub(crate) fn tags<T: Saved>(items: &[T]) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in items.iter().flat_map(Saved::tags) {
        if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
            tags.push(tag.clone());
        }
    }
    tags
}

/// A line cut at a word end to fit under the name.
pub(crate) fn cut(line: &str) -> String {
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
