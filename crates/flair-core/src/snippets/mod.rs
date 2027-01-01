//! Snippets: texts saved once, then pasted anywhere in a few keys.
//!
//! - [`Snippet`] and its [`SnippetIcon`];
//! - [validation](validate), shared by the editor, the imports and `.flair`
//!   files;
//! - [`store`]: `snippets.json` in the data folder.
//!
//! Privacy: snippets often hold personal data. Their texts, names and
//! keywords are never logged: only ids, counts and sizes.

pub mod catalog;
pub mod datefmt;
pub mod editing;
pub mod keywords;
pub mod markup;
pub mod placeholder;
pub mod store;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::json_store::{Saved, saved_fields};
use crate::rank::fold_text;

/// Longest name, in characters.
pub const MAX_NAME_CHARS: usize = 100;
/// Longest text, in characters (as Raycast).
pub const MAX_TEXT_CHARS: usize = 65_535;
/// Longest keyword, in characters.
pub const MAX_KEYWORD_CHARS: usize = 32;
/// Longest tag, in characters.
pub const MAX_TAG_CHARS: usize = 32;
/// Most tags on one snippet.
pub const MAX_TAGS: usize = 10;

/// A saved text. See `PROMPT_SNIPPET.md` section 2.1.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    /// UUID v4, stable (frecency, references, imports).
    pub id: String,
    /// Unique, case and accents ignored.
    pub name: String,
    /// Source: light markup and placeholders, kept as typed.
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    /// No duplicates (case ignored), in the order they were typed.
    pub tags: Vec<String>,
    pub icon: SnippetIcon,
    pub pinned: bool,
    /// Unix seconds.
    pub created: i64,
    pub updated: i64,
}

impl Snippet {
    /// A new snippet with a fresh id, created now.
    pub fn new(name: &str, text: &str) -> Self {
        let now = now();
        Self {
            id: new_id(),
            name: name.to_owned(),
            text: text.to_owned(),
            created: now,
            updated: now,
            ..Self::default()
        }
    }

    /// Trims the name, keyword and tags, drops an empty keyword, empty and
    /// duplicate tags. The text is kept as typed.
    pub fn normalize(&mut self) {
        normalize_fields(&mut self.name, &mut self.keyword, &mut self.tags);
    }

    /// Whether `tag` is one of the tags (case ignored).
    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| same_tag(t, tag))
    }
}

impl Saved for Snippet {
    type Invalid = Invalid;
    const LIST: &'static str = "snippets";

    saved_fields!(text);

    fn normalize(&mut self) {
        Self::normalize(self);
    }

    fn check(&self, others: &[Self]) -> Result<(), Invalid> {
        validate(self, others)
    }

    fn check_alone(&self) -> Result<(), Invalid> {
        validate_alone(self)
    }
}

/// Trims the name, keyword and tags, drops an empty keyword, empty and
/// duplicate tags.
pub(crate) fn normalize_fields(
    name: &mut String,
    keyword: &mut Option<String>,
    tags: &mut Vec<String>,
) {
    *name = name.trim().to_owned();
    *keyword = keyword
        .take()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty());
    let mut kept: Vec<String> = Vec::new();
    for tag in tags.drain(..) {
        let tag = tag.trim().to_owned();
        if !tag.is_empty() && !kept.iter().any(|t| same_tag(t, &tag)) {
            kept.push(tag);
        }
    }
    *tags = kept;
}

/// A new UUID v4, lowercase.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Current time, Unix seconds.
pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Two names are the same with case and accents ignored.
pub fn same_name(a: &str, b: &str) -> bool {
    fold_text(a.trim()) == fold_text(b.trim())
}

fn same_tag(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub(crate) fn same_keyword(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Icons a snippet or a macro can have: a small set of Lucide icons embedded in the
/// binary. Stored by their Lucide name; an unknown name reads as the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SnippetIcon {
    #[default]
    FileText,
    Mail,
    AtSign,
    Phone,
    MapPin,
    User,
    Building,
    Calendar,
    Clock,
    Code,
    Terminal,
    Link,
    Globe,
    Message,
    Pen,
    Hash,
    Briefcase,
    House,
    Heart,
    Star,
    Smile,
    Clipboard,
    Braces,
    Sparkles,
    ListChecks,
    Quote,
    Languages,
    Receipt,
    Bug,
    BookOpen,
    Zap,
    Play,
    Rocket,
}

impl SnippetIcon {
    /// Every icon, in the order of the editor's grid.
    pub const ALL: [Self; 33] = [
        Self::FileText,
        Self::Mail,
        Self::AtSign,
        Self::Phone,
        Self::MapPin,
        Self::User,
        Self::Building,
        Self::Calendar,
        Self::Clock,
        Self::Code,
        Self::Terminal,
        Self::Link,
        Self::Globe,
        Self::Message,
        Self::Pen,
        Self::Hash,
        Self::Briefcase,
        Self::House,
        Self::Heart,
        Self::Star,
        Self::Smile,
        Self::Clipboard,
        Self::Braces,
        Self::Sparkles,
        Self::ListChecks,
        Self::Quote,
        Self::Languages,
        Self::Receipt,
        Self::Bug,
        Self::BookOpen,
        Self::Zap,
        Self::Play,
        Self::Rocket,
    ];

    /// Lucide name, also the SVG file name in `assets/ui-icons/`.
    pub fn name(self) -> &'static str {
        match self {
            Self::FileText => "file-text",
            Self::Mail => "mail",
            Self::AtSign => "at-sign",
            Self::Phone => "phone",
            Self::MapPin => "map-pin",
            Self::User => "user",
            Self::Building => "building-2",
            Self::Calendar => "calendar",
            Self::Clock => "clock",
            Self::Code => "code",
            Self::Terminal => "terminal",
            Self::Link => "link",
            Self::Globe => "globe",
            Self::Message => "message-square",
            Self::Pen => "pen-line",
            Self::Hash => "hash",
            Self::Briefcase => "briefcase",
            Self::House => "house",
            Self::Heart => "heart",
            Self::Star => "star",
            Self::Smile => "smile",
            Self::Clipboard => "clipboard",
            Self::Braces => "braces",
            Self::Sparkles => "sparkles",
            Self::ListChecks => "list-checks",
            Self::Quote => "quote",
            Self::Languages => "languages",
            Self::Receipt => "receipt",
            Self::Bug => "bug",
            Self::BookOpen => "book-open",
            Self::Zap => "zap",
            Self::Play => "play",
            Self::Rocket => "rocket",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.name() == name)
    }
}

impl Serialize for SnippetIcon {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for SnippetIcon {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // Lenient: a name from another version reads as the default icon.
        let name = String::deserialize(d)?;
        Ok(Self::from_name(&name).unwrap_or_default())
    }
}

/// Which field a validation error is about (the editor focuses it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Text,
    Keyword,
    Tags,
}

/// Why a snippet cannot be saved. The interface shows [`Invalid::message_id`]
/// with [`Invalid::args`]; the `Display` text is for logs and never holds
/// the user's texts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Invalid {
    #[error("no name")]
    NoName,
    #[error("name too long ({len} characters)")]
    NameTooLong { len: usize },
    #[error("name already used")]
    NameTaken { name: String },
    #[error("empty text")]
    Empty,
    #[error("text too long ({len} characters)")]
    TextTooLong { len: usize },
    #[error("keyword too long ({len} characters)")]
    KeywordTooLong { len: usize },
    #[error("space in the keyword")]
    KeywordSpace,
    #[error("quote or backquote in the keyword")]
    KeywordQuote,
    /// `*` searches the password vault.
    #[error("* at the beginning of the keyword")]
    KeywordStar,
    #[error("keyword already used")]
    KeywordTaken { name: String },
    /// Keywords are unique among the snippets and the macros.
    #[error("keyword already used by a macro")]
    KeywordOfMacro { name: String },
    /// `short` is the beginning of `long`, the keyword of `name`: in
    /// immediate expansion, `short` would always win.
    #[error("keyword is the beginning of another one, or the reverse")]
    KeywordPrefix {
        short: String,
        long: String,
        name: String,
    },
    #[error("tag too long ({len} characters)")]
    TagTooLong { len: usize },
    #[error("# or comma in a tag")]
    TagChar,
    #[error("too many tags")]
    TooManyTags,
}

impl Invalid {
    pub fn field(&self) -> Field {
        match self {
            Self::NoName | Self::NameTooLong { .. } | Self::NameTaken { .. } => Field::Name,
            Self::Empty | Self::TextTooLong { .. } => Field::Text,
            Self::KeywordTooLong { .. }
            | Self::KeywordSpace
            | Self::KeywordQuote
            | Self::KeywordStar
            | Self::KeywordTaken { .. }
            | Self::KeywordOfMacro { .. }
            | Self::KeywordPrefix { .. } => Field::Keyword,
            Self::TagTooLong { .. } | Self::TagChar | Self::TooManyTags => Field::Tags,
        }
    }

    /// Translation id of the message.
    pub fn message_id(&self) -> &'static str {
        match self {
            Self::NoName => "snippet-invalid-no-name",
            Self::NameTooLong { .. } => "snippet-invalid-name-long",
            Self::NameTaken { .. } => "snippet-invalid-name-taken",
            Self::Empty => "snippet-invalid-empty",
            Self::TextTooLong { .. } => "snippet-invalid-text-long",
            Self::KeywordTooLong { .. } => "snippet-invalid-keyword-long",
            Self::KeywordSpace => "snippet-invalid-keyword-space",
            Self::KeywordQuote => "snippet-invalid-keyword-quote",
            Self::KeywordStar => "snippet-invalid-keyword-star",
            Self::KeywordTaken { .. } => "snippet-invalid-keyword-taken",
            Self::KeywordOfMacro { .. } => "snippet-invalid-keyword-macro",
            Self::KeywordPrefix { .. } => "snippet-invalid-keyword-prefix",
            Self::TagTooLong { .. } => "snippet-invalid-tag-long",
            Self::TagChar => "snippet-invalid-tag-char",
            Self::TooManyTags => "snippet-invalid-tags",
        }
    }

    /// Arguments of the message.
    pub fn args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::NameTooLong { len } => vec![
                ("len", len.to_string()),
                ("max", MAX_NAME_CHARS.to_string()),
            ],
            Self::TextTooLong { len } => vec![
                ("len", len.to_string()),
                ("max", MAX_TEXT_CHARS.to_string()),
            ],
            Self::KeywordTooLong { len } => vec![
                ("len", len.to_string()),
                ("max", MAX_KEYWORD_CHARS.to_string()),
            ],
            Self::TagTooLong { len } => {
                vec![("len", len.to_string()), ("max", MAX_TAG_CHARS.to_string())]
            }
            Self::TooManyTags => vec![("max", MAX_TAGS.to_string())],
            Self::NameTaken { name }
            | Self::KeywordTaken { name }
            | Self::KeywordOfMacro { name } => {
                vec![("name", name.clone())]
            }
            Self::KeywordPrefix { short, long, name } => vec![
                ("short", short.clone()),
                ("long", long.clone()),
                ("name", name.clone()),
            ],
            Self::NoName
            | Self::Empty
            | Self::KeywordSpace
            | Self::KeywordQuote
            | Self::KeywordStar
            | Self::TagChar => Vec::new(),
        }
    }
}

/// Checks a [normalized](Snippet::normalize) snippet against the others
/// (the snippet itself, same id, is skipped among them). The first problem,
/// in the order of the fields, is returned.
pub fn validate(snippet: &Snippet, others: &[Snippet]) -> Result<(), Invalid> {
    let before = others.iter().find(|o| o.id == snippet.id);
    let others = || others.iter().filter(|o| o.id != snippet.id);
    validate_alone(snippet)?;
    check_star(
        snippet.keyword.as_deref(),
        before.and_then(|o| o.keyword.as_deref()),
    )?;
    if let Some(other) = others().find(|o| same_name(&o.name, &snippet.name)) {
        return Err(Invalid::NameTaken {
            name: other.name.clone(),
        });
    }
    if let Some(keyword) = &snippet.keyword {
        for other in others() {
            let Some(theirs) = &other.keyword else {
                continue;
            };
            if same_keyword(theirs, keyword) {
                return Err(Invalid::KeywordTaken {
                    name: other.name.clone(),
                });
            }
            let (a, b) = (keyword.to_lowercase(), theirs.to_lowercase());
            let (short, long) = if b.starts_with(&a) {
                (keyword, theirs)
            } else if a.starts_with(&b) {
                (theirs, keyword)
            } else {
                continue;
            };
            return Err(Invalid::KeywordPrefix {
                short: short.clone(),
                long: long.clone(),
                name: other.name.clone(),
            });
        }
    }
    Ok(())
}

/// The checks that do not depend on the other snippets.
pub fn validate_alone(snippet: &Snippet) -> Result<(), Invalid> {
    check_name(&snippet.name)?;
    if snippet.text.trim().is_empty() {
        return Err(Invalid::Empty);
    }
    let len = snippet.text.chars().count();
    if len > MAX_TEXT_CHARS {
        return Err(Invalid::TextTooLong { len });
    }
    if let Some(keyword) = &snippet.keyword {
        check_keyword(keyword)?;
    }
    check_tags(&snippet.tags)
}

/// A keyword beginning with `*` would not be found: `*` searches the vault.
/// One that was there before stays (the name still finds the item).
pub(crate) fn check_star(keyword: Option<&str>, before: Option<&str>) -> Result<(), Invalid> {
    match keyword {
        Some(new) if new.starts_with('*') && before != Some(new) => Err(Invalid::KeywordStar),
        _ => Ok(()),
    }
}

pub(crate) fn check_name(name: &str) -> Result<(), Invalid> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Invalid::NoName);
    }
    let len = name.chars().count();
    if len > MAX_NAME_CHARS {
        return Err(Invalid::NameTooLong { len });
    }
    Ok(())
}

pub(crate) fn check_keyword(keyword: &str) -> Result<(), Invalid> {
    let len = keyword.chars().count();
    if len > MAX_KEYWORD_CHARS {
        return Err(Invalid::KeywordTooLong { len });
    }
    if keyword.chars().any(char::is_whitespace) {
        return Err(Invalid::KeywordSpace);
    }
    if keyword.contains(['"', '\'', '`']) {
        return Err(Invalid::KeywordQuote);
    }
    Ok(())
}

pub(crate) fn check_tags(tags: &[String]) -> Result<(), Invalid> {
    if tags.len() > MAX_TAGS {
        return Err(Invalid::TooManyTags);
    }
    for tag in tags {
        let len = tag.chars().count();
        if len > MAX_TAG_CHARS {
            return Err(Invalid::TagTooLong { len });
        }
        if tag.contains(['#', ',']) {
            return Err(Invalid::TagChar);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(name: &str, keyword: Option<&str>) -> Snippet {
        Snippet {
            keyword: keyword.map(str::to_owned),
            ..Snippet::new(name, "texte")
        }
    }

    #[test]
    fn a_valid_snippet_passes() {
        let s = Snippet {
            tags: vec!["travail".into()],
            ..snippet("Adresse pro", Some(";adr"))
        };
        assert_eq!(validate(&s, &[]), Ok(()));
    }

    #[test]
    fn names_are_required_bounded_and_unique_without_case_or_accents() {
        assert_eq!(validate_alone(&snippet("  ", None)), Err(Invalid::NoName));
        let long = "a".repeat(MAX_NAME_CHARS + 1);
        assert_eq!(
            validate_alone(&snippet(&long, None)),
            Err(Invalid::NameTooLong { len: 101 })
        );
        let existing = [snippet("Adresse pro", None)];
        assert_eq!(
            validate(&snippet("ADRESSE PRÔ", None), &existing),
            Err(Invalid::NameTaken {
                name: "Adresse pro".into()
            })
        );
        // The snippet itself (same id) does not count.
        assert_eq!(validate(&existing[0], &existing), Ok(()));
    }

    #[test]
    fn a_new_keyword_does_not_begin_like_the_vault() {
        let mut old = snippet("Ancien", Some("*adr"));
        assert_eq!(validate(&old, &[]), Err(Invalid::KeywordStar));
        // Already there: it can still be edited.
        let existing = [old.clone()];
        old.text = "autre".into();
        assert_eq!(validate(&old, &existing), Ok(()));
        old.keyword = Some("*autre".into());
        assert_eq!(validate(&old, &existing), Err(Invalid::KeywordStar));
        assert_eq!(validate(&snippet("S", Some("a*")), &existing), Ok(()));
    }

    #[test]
    fn texts_are_required_and_bounded() {
        let empty = Snippet::new("Vide", " \n ");
        assert_eq!(validate_alone(&empty), Err(Invalid::Empty));
        let long = Snippet::new("Long", &"é".repeat(MAX_TEXT_CHARS + 1));
        assert_eq!(
            validate_alone(&long),
            Err(Invalid::TextTooLong { len: 65_536 })
        );
        // Characters are counted, not bytes.
        let limit = Snippet::new("Limite", &"é".repeat(MAX_TEXT_CHARS));
        assert_eq!(validate_alone(&limit), Ok(()));
    }

    #[test]
    fn keyword_rules() {
        let check = |k: &str| validate_alone(&snippet("S", Some(k)));
        assert_eq!(check("; adr"), Err(Invalid::KeywordSpace));
        assert_eq!(check("\"adr"), Err(Invalid::KeywordQuote));
        assert_eq!(check("adr'"), Err(Invalid::KeywordQuote));
        assert_eq!(check("`adr"), Err(Invalid::KeywordQuote));
        assert_eq!(
            check(&"a".repeat(33)),
            Err(Invalid::KeywordTooLong { len: 33 })
        );
        assert_eq!(check("!mail"), Ok(()));

        let existing = [snippet("Signature", Some(";adr"))];
        assert_eq!(
            validate(&snippet("Autre", Some(";ADR")), &existing),
            Err(Invalid::KeywordTaken {
                name: "Signature".into()
            })
        );
        assert_eq!(
            validate(&snippet("Autre", Some(";a")), &existing),
            Err(Invalid::KeywordPrefix {
                short: ";a".into(),
                long: ";adr".into(),
                name: "Signature".into()
            })
        );
        assert_eq!(
            validate(&snippet("Autre", Some(";adresse")), &existing),
            Err(Invalid::KeywordPrefix {
                short: ";adr".into(),
                long: ";adresse".into(),
                name: "Signature".into()
            })
        );
        assert_eq!(
            validate(&snippet("Autre", Some(";mail")), &existing),
            Ok(())
        );
    }

    #[test]
    fn tag_rules() {
        let with_tags = |tags: &[&str]| Snippet {
            tags: tags.iter().map(|t| (*t).to_owned()).collect(),
            ..snippet("S", None)
        };
        assert_eq!(
            validate_alone(&with_tags(&["#perso"])),
            Err(Invalid::TagChar)
        );
        assert_eq!(validate_alone(&with_tags(&["a,b"])), Err(Invalid::TagChar));
        let long = "t".repeat(MAX_TAG_CHARS + 1);
        assert_eq!(
            validate_alone(&with_tags(&[&long])),
            Err(Invalid::TagTooLong { len: 33 })
        );
        let many: Vec<String> = (0..=MAX_TAGS).map(|i| format!("t{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(validate_alone(&with_tags(&many)), Err(Invalid::TooManyTags));
    }

    #[test]
    fn normalize_trims_and_drops_duplicates() {
        let mut s = Snippet {
            keyword: Some("  ".into()),
            tags: vec![
                " Travail ".into(),
                "travail".into(),
                "".into(),
                "perso".into(),
            ],
            ..Snippet::new("  Adresse  ", " texte ")
        };
        s.normalize();
        assert_eq!(s.name, "Adresse");
        assert_eq!(s.text, " texte ");
        assert_eq!(s.keyword, None);
        assert_eq!(s.tags, ["Travail", "perso"]);
        assert!(s.has_tag("TRAVAIL"));
    }

    #[test]
    fn errors_point_to_their_field_and_have_a_message() {
        assert_eq!(Invalid::NoName.field(), Field::Name);
        assert_eq!(Invalid::KeywordSpace.field(), Field::Keyword);
        assert_eq!(Invalid::TooManyTags.field(), Field::Tags);
        let prefix = Invalid::KeywordPrefix {
            short: ";a".into(),
            long: ";adr".into(),
            name: "Signature".into(),
        };
        assert_eq!(prefix.args().len(), 3);
        // The log text never holds the user's texts.
        assert!(!prefix.to_string().contains("Signature"));
    }

    #[test]
    fn every_error_has_a_message_in_both_languages() {
        let all = [
            Invalid::NoName,
            Invalid::NameTooLong { len: 1 },
            Invalid::NameTaken { name: "A".into() },
            Invalid::Empty,
            Invalid::TextTooLong { len: 1 },
            Invalid::KeywordTooLong { len: 1 },
            Invalid::KeywordSpace,
            Invalid::KeywordQuote,
            Invalid::KeywordTaken { name: "A".into() },
            Invalid::KeywordPrefix {
                short: ";a".into(),
                long: ";adr".into(),
                name: "A".into(),
            },
            Invalid::TagTooLong { len: 1 },
            Invalid::TagChar,
            Invalid::TooManyTags,
            Invalid::KeywordOfMacro { name: "A".into() },
            Invalid::KeywordStar,
        ];
        for lang in [crate::i18n::Lang::Fr, crate::i18n::Lang::En] {
            let i18n = crate::i18n::I18n::new(lang);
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
        let fr = crate::i18n::I18n::new(crate::i18n::Lang::Fr);
        let prefix = &all[9];
        let args = prefix.args();
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        assert_eq!(
            fr.t_args(prefix.message_id(), &args),
            ";a est le début de ;adr (A)"
        );
    }

    #[test]
    fn icons_round_trip_by_lucide_name() {
        for icon in SnippetIcon::ALL {
            let json = serde_json::to_string(&icon).expect("json");
            assert_eq!(json, format!("\"{}\"", icon.name()));
            assert_eq!(serde_json::from_str::<SnippetIcon>(&json).ok(), Some(icon));
        }
        assert_eq!(
            serde_json::from_str::<SnippetIcon>("\"unicorn\"").ok(),
            Some(SnippetIcon::FileText)
        );
    }
}
