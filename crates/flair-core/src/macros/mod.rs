//! Macros: small scripts written once in Flair, then replayed from its list
//! or by a global shortcut. See `PROMPT-MACRO.md`.
//!
//! - [`Macro`] and its [validation](validate), shared by the editor, the
//!   imports and `macros.json`;
//! - [`store`]: `macros.json` in the data folder;
//! - [`keys`]: the combinations of `key("ctrl+t")`;
//! - [`catalog`]: Flair's functions, described once;
//! - [`engine`]: the Rhai engine, its language and limits;
//! - [`check`]: what is wrong in a script, without running it.
//!
//! Privacy: a script may type personal data. Scripts, names, keywords and
//! shortcuts are never logged: only ids, lines, counts and sizes.

pub mod catalog;
pub mod check;
pub mod code;
pub mod complete;
pub mod engine;
pub mod guide;
pub mod keys;
pub mod lexer;
pub mod store;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::json_store::{Saved, saved_fields};
use crate::settings::hotkey::Hotkey;
use crate::snippets::{
    self, Snippet, SnippetIcon, check_keyword, check_name, check_star, check_tags, new_id,
    normalize_fields, now, same_keyword, same_name,
};

/// Longest script, in characters (as the text of a snippet).
pub const MAX_SCRIPT_CHARS: usize = snippets::MAX_TEXT_CHARS;

/// A saved script. See `PROMPT-MACRO.md` section 5.1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    /// UUID v4, stable (frecency, imports).
    pub id: String,
    /// Unique among the macros, case and accents ignored.
    pub name: String,
    /// Rhai source, kept as typed, even when it does not compile.
    pub script: String,
    /// Unique among the macros and the snippets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    /// Global shortcut running it, in its canonical form in the file.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "write_hotkey",
        deserialize_with = "read_hotkey"
    )]
    pub hotkey: Option<Hotkey>,
    /// No duplicates (case ignored), in the order they were typed.
    pub tags: Vec<String>,
    #[serde(deserialize_with = "read_icon")]
    pub icon: SnippetIcon,
    pub pinned: bool,
    /// Unix seconds.
    pub created: i64,
    pub updated: i64,
}

/// The icon of a new macro.
pub const DEFAULT_ICON: SnippetIcon = SnippetIcon::Zap;

impl Default for Macro {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            script: String::new(),
            keyword: None,
            hotkey: None,
            tags: Vec::new(),
            icon: DEFAULT_ICON,
            pinned: false,
            created: 0,
            updated: 0,
        }
    }
}

// `&Option` is what serde gives.
#[allow(clippy::ref_option)]
fn write_hotkey<S: Serializer>(hotkey: &Option<Hotkey>, s: S) -> Result<S::Ok, S::Error> {
    match hotkey {
        Some(hotkey) => s.collect_str(hotkey),
        None => s.serialize_none(),
    }
}

fn read_hotkey<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Hotkey>, D::Error> {
    let text = Option::<String>::deserialize(d)?.unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(None);
    }
    Hotkey::parse(&text)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

fn read_icon<'de, D: Deserializer<'de>>(d: D) -> Result<SnippetIcon, D::Error> {
    // Lenient: a name from another version reads as the default icon.
    let name = String::deserialize(d)?;
    Ok(SnippetIcon::from_name(&name).unwrap_or(DEFAULT_ICON))
}

impl Macro {
    /// A new macro with a fresh id, created now.
    pub fn new(name: &str, script: &str) -> Self {
        let now = now();
        Self {
            id: new_id(),
            name: name.to_owned(),
            script: script.to_owned(),
            created: now,
            updated: now,
            ..Self::default()
        }
    }

    /// What the script does: its first comment line, or else its first line
    /// of code. Empty for an empty script.
    pub fn description(&self) -> &str {
        let lines = || self.script.lines().map(str::trim).filter(|l| !l.is_empty());
        lines()
            .filter_map(|l| l.strip_prefix("//"))
            .map(|l| l.trim_start_matches(['/', '!']).trim())
            .find(|l| !l.is_empty())
            .or_else(|| lines().find(|l| !l.starts_with("//")))
            .unwrap_or_default()
    }
}

impl Saved for Macro {
    type Invalid = Invalid;
    const LIST: &'static str = "macros";

    saved_fields!(script);

    fn normalize(&mut self) {
        normalize_fields(&mut self.name, &mut self.keyword, &mut self.tags);
    }

    fn check(&self, others: &[Self]) -> Result<(), Invalid> {
        validate(self, others, &Taken::default())
    }

    fn check_alone(&self) -> Result<(), Invalid> {
        validate_alone(self)
    }
}

/// Which field a validation error is about (the editor focuses it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Script,
    Keyword,
    Hotkey,
    Tags,
}

/// Why a macro cannot be saved. The interface shows [`Invalid::message_id`]
/// with [`Invalid::args`]; the `Display` text is for logs and never holds
/// the user's texts. What is wrong inside the script is in
/// [`check::Report`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Invalid {
    /// A field with the rules of the snippets: name, keyword, tags.
    #[error(transparent)]
    Common(#[from] snippets::Invalid),
    #[error("empty script")]
    Empty,
    #[error("script too long ({len} characters)")]
    TooLong { len: usize },
    #[error("keyword already used by a snippet")]
    KeywordOfSnippet { name: String },
    #[error("shortcut already used by another macro")]
    HotkeyTaken { hotkey: String, name: String },
    #[error("global shortcut of Flair")]
    HotkeyOfFlair,
    #[error("key that stops the macros")]
    HotkeyStops,
}

impl Invalid {
    pub fn field(&self) -> Field {
        match self {
            Self::Common(common) => match common.field() {
                snippets::Field::Name => Field::Name,
                snippets::Field::Text => Field::Script,
                snippets::Field::Keyword => Field::Keyword,
                snippets::Field::Tags => Field::Tags,
            },
            Self::Empty | Self::TooLong { .. } => Field::Script,
            Self::KeywordOfSnippet { .. } => Field::Keyword,
            Self::HotkeyTaken { .. } | Self::HotkeyOfFlair | Self::HotkeyStops => Field::Hotkey,
        }
    }

    /// Translation id of the message.
    pub fn message_id(&self) -> &'static str {
        match self {
            Self::Common(snippets::Invalid::NoName) => "macro-invalid-no-name",
            Self::Common(snippets::Invalid::NameTaken { .. }) => "macro-invalid-name-taken",
            Self::Common(common) => common.message_id(),
            Self::Empty => "macro-invalid-empty",
            Self::TooLong { .. } => "macro-invalid-long",
            Self::KeywordOfSnippet { .. } => "macro-invalid-keyword-snippet",
            Self::HotkeyTaken { .. } => "macro-invalid-hotkey-taken",
            Self::HotkeyOfFlair => "macro-invalid-hotkey-flair",
            Self::HotkeyStops => "macro-invalid-hotkey-stop",
        }
    }

    /// Arguments of the message.
    pub fn args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Common(common) => common.args(),
            Self::TooLong { len } => vec![
                ("len", len.to_string()),
                ("max", MAX_SCRIPT_CHARS.to_string()),
            ],
            Self::KeywordOfSnippet { name } => vec![("name", name.clone())],
            Self::HotkeyTaken { hotkey, name } => {
                vec![("hotkey", hotkey.clone()), ("name", name.clone())]
            }
            Self::Empty | Self::HotkeyOfFlair | Self::HotkeyStops => Vec::new(),
        }
    }
}

/// What is used outside of the macros.
#[derive(Debug, Clone, Default)]
pub struct Taken<'a> {
    pub snippets: &'a [Snippet],
    /// Global shortcut of Flair.
    pub flair: Option<Hotkey>,
    /// `macros.stop_key`.
    pub stop: Option<Hotkey>,
}

impl<'a> Taken<'a> {
    pub fn new(config: &crate::settings::Config, snippets: &'a [Snippet]) -> Self {
        Self {
            snippets,
            flair: Hotkey::parse(&config.hotkey).ok(),
            stop: Hotkey::parse_single(&config.macros.stop_key).ok(),
        }
    }

    /// The first snippet with this keyword (case ignored).
    fn snippet_with(&self, keyword: &str) -> Option<&Snippet> {
        self.snippets.iter().find(|s| {
            s.keyword
                .as_deref()
                .is_some_and(|k| same_keyword(k, keyword))
        })
    }
}

/// The macro with this keyword, for a snippet that wants it.
pub fn with_keyword<'a>(macros: &'a [Macro], keyword: &str) -> Option<&'a Macro> {
    macros.iter().find(|m| {
        m.keyword
            .as_deref()
            .is_some_and(|k| same_keyword(k, keyword))
    })
}

/// Checks a normalized macro against the others (itself, same id, is
/// skipped among them) and what is taken elsewhere. The first problem, in
/// the order of the fields, is returned.
pub fn validate(item: &Macro, others: &[Macro], taken: &Taken<'_>) -> Result<(), Invalid> {
    let before = others.iter().find(|o| o.id == item.id);
    let others = || others.iter().filter(|o| o.id != item.id);
    validate_alone(item)?;
    check_star(
        item.keyword.as_deref(),
        before.and_then(|o| o.keyword.as_deref()),
    )?;
    if let Some(other) = others().find(|o| same_name(&o.name, &item.name)) {
        return Err(snippets::Invalid::NameTaken {
            name: other.name.clone(),
        }
        .into());
    }
    if let Some(keyword) = &item.keyword {
        // One keyword may begin another: macros are not expanded.
        let same = |o: &&Macro| {
            o.keyword
                .as_deref()
                .is_some_and(|k| same_keyword(k, keyword))
        };
        if let Some(other) = others().find(same) {
            return Err(snippets::Invalid::KeywordTaken {
                name: other.name.clone(),
            }
            .into());
        }
        if let Some(snippet) = taken.snippet_with(keyword) {
            return Err(Invalid::KeywordOfSnippet {
                name: snippet.name.clone(),
            });
        }
    }
    if let Some(hotkey) = &item.hotkey {
        if taken.flair.as_ref() == Some(hotkey) {
            return Err(Invalid::HotkeyOfFlair);
        }
        if taken.stop.as_ref() == Some(hotkey) {
            return Err(Invalid::HotkeyStops);
        }
        if let Some(other) = others().find(|o| o.hotkey.as_ref() == Some(hotkey)) {
            return Err(Invalid::HotkeyTaken {
                hotkey: hotkey.to_string(),
                name: other.name.clone(),
            });
        }
    }
    Ok(())
}

/// The checks that do not depend on anything else.
pub fn validate_alone(item: &Macro) -> Result<(), Invalid> {
    check_name(&item.name)?;
    if item.script.trim().is_empty() {
        return Err(Invalid::Empty);
    }
    let len = item.script.chars().count();
    if len > MAX_SCRIPT_CHARS {
        return Err(Invalid::TooLong { len });
    }
    if let Some(keyword) = &item.keyword {
        check_keyword(keyword)?;
    }
    check_tags(&item.tags)?;
    Ok(())
}

/// The candidate closest to a mistyped word: at most two letters added,
/// removed, replaced or swapped (one in a word of four letters or fewer).
pub(crate) fn closest<'a>(
    typed: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let typed: Vec<char> = typed.to_lowercase().chars().collect();
    if !(3..=32).contains(&typed.len()) {
        return None;
    }
    let most = if typed.len() <= 4 { 1 } else { 2 };
    candidates
        .into_iter()
        .map(|c| (distance(&typed, &c.chars().collect::<Vec<_>>()), c))
        .filter(|(d, _)| *d <= most)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

/// Edit distance, a swap of two neighbors counting for one.
fn distance(a: &[char], b: &[char]) -> usize {
    if a.len().abs_diff(b.len()) > 2 {
        return usize::MAX;
    }
    let mut rows = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in rows.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in rows[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let replaced = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut best = replaced.min(rows[i - 1][j] + 1).min(rows[i][j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(rows[i - 2][j - 2] + 1);
            }
            rows[i][j] = best;
        }
    }
    rows[a.len()][b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{I18n, Lang};

    fn with(name: &str, keyword: Option<&str>, hotkey: Option<&str>) -> Macro {
        Macro {
            keyword: keyword.map(str::to_owned),
            hotkey: hotkey.map(|h| Hotkey::parse(h).expect("valid")),
            ..Macro::new(name, "key(\"tab\");")
        }
    }

    #[test]
    fn names_keywords_and_shortcuts_are_unique() {
        let existing = [with("Nouveau ticket", Some("!ticket"), Some("Ctrl+Alt+T"))];
        let snippets = [Snippet {
            keyword: Some(";sig".into()),
            ..Snippet::new("Signature", "Jeanne")
        }];
        let taken = Taken::new(&crate::settings::Config::default(), &snippets);
        let check = |m: &Macro| validate(m, &existing, &taken);
        assert_eq!(check(&existing[0]), Ok(()));
        assert_eq!(
            check(&with("nouveau TICKET", None, None)),
            Err(Invalid::Common(snippets::Invalid::NameTaken {
                name: "Nouveau ticket".into()
            }))
        );
        assert_eq!(
            check(&with("A", Some("!TICKET"), None)).map_err(|e| e.field()),
            Err(Field::Keyword)
        );
        // Only equal keywords conflict.
        assert_eq!(check(&with("A", Some("!tick"), None)), Ok(()));
        assert_eq!(check(&with("A", Some(";s"), None)), Ok(()));
        assert_eq!(
            check(&with("A", Some(";SIG"), None)),
            Err(Invalid::KeywordOfSnippet {
                name: "Signature".into()
            })
        );
        assert_eq!(
            check(&with("A", None, Some("ctrl+alt+t"))),
            Err(Invalid::HotkeyTaken {
                hotkey: "Ctrl+Alt+T".into(),
                name: "Nouveau ticket".into()
            })
        );
        assert_eq!(
            check(&with("A", None, Some("Alt+Space"))),
            Err(Invalid::HotkeyOfFlair)
        );
        let stop = Taken {
            stop: Hotkey::parse_single("F9").ok(),
            ..Taken::default()
        };
        assert_eq!(
            validate(&with("A", None, Some("F9")), &[], &stop),
            Err(Invalid::HotkeyStops)
        );
        assert!(with_keyword(&existing, "!Ticket").is_some());
    }

    #[test]
    fn scripts_are_required_and_bounded() {
        let script = |s: &str| validate_alone(&Macro::new("A", s));
        assert_eq!(script(" \n"), Err(Invalid::Empty));
        assert_eq!(
            script(&"é".repeat(MAX_SCRIPT_CHARS + 1)),
            Err(Invalid::TooLong { len: 65_536 })
        );
        // What is wrong inside is said by the check, not refused here.
        assert_eq!(script("key("), Ok(()));
    }

    #[test]
    fn the_description_is_the_first_comment_then_the_first_line() {
        let description = |s: &str| Macro::new("A", s).description().to_owned();
        assert_eq!(
            description("\n//\n/// Ouvre un ticket\nkey(\"a\");"),
            "Ouvre un ticket"
        );
        assert_eq!(description("key(\"a\");\n// suite"), "suite");
        assert_eq!(description("  key(\"a\");\nwait(10);"), "key(\"a\");");
        assert_eq!(description("//\n"), "");
    }

    #[test]
    fn every_error_has_a_message_in_both_languages() {
        let name = || "A".to_owned();
        let all = [
            Invalid::Common(snippets::Invalid::NoName),
            Invalid::Common(snippets::Invalid::NameTaken { name: name() }),
            Invalid::Common(snippets::Invalid::KeywordTaken { name: name() }),
            Invalid::Empty,
            Invalid::TooLong { len: 1 },
            Invalid::KeywordOfSnippet { name: name() },
            Invalid::HotkeyTaken {
                hotkey: "Ctrl+Alt+T".into(),
                name: name(),
            },
            Invalid::HotkeyOfFlair,
            Invalid::HotkeyStops,
        ];
        for lang in [Lang::Fr, Lang::En] {
            let i18n = I18n::new(lang);
            for invalid in &all {
                let args = invalid.args();
                let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let text = i18n.t_args(invalid.message_id(), &args);
                assert!(
                    i18n.has(invalid.message_id()) && !text.contains('{'),
                    "{lang:?}: {text}"
                );
            }
        }
        // The log text never holds the user's texts.
        assert!(!all[6].to_string().contains("Ctrl"));
    }

    #[test]
    fn mistyped_words_have_a_suggestion() {
        let names = ["key", "paste", "wait", "wait_window"];
        assert_eq!(closest("keys", names), Some("key"));
        assert_eq!(closest("psate", names), Some("paste"));
        assert_eq!(closest("Wait", names), Some("wait"));
        assert_eq!(closest("wiat_windo", names), Some("wait_window"));
        assert_eq!(closest("zorglub", names), None);
        assert_eq!(closest("ke", names), None);
    }
}
