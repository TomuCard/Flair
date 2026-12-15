//! Placeholders (`{date}`, `{clipboard | trim}`, `{argument name="nom"}`):
//! where they are in a snippet text, what they hold, and what is wrong with
//! them. They are evaluated elsewhere (`flair-providers`).
//!
//! [`span_at`] only finds their extent, so that formatting never looks
//! inside them (a `{clipboard}` holding `**` makes nothing bold) and a
//! placeholder can sit in a link address. [`parse`] reads one, [`analyze`]
//! checks every placeholder of a text against the [catalog](super::catalog):
//! an invalid one is kept as typed.
//!
//! Syntax: `{` and a lowercase name (`[a-z][a-z0-9-]*`), then anything up to
//! the closing `}` on the same line; quoted values (`"…"`, `\"` inside) may
//! hold braces. `\{` is a literal brace. Inside: options `name=value`
//! (value quoted, or unquoted without space), then modifiers after `|`.

use std::collections::HashSet;
use std::ops::Range;

use super::catalog::{self, Value};
use super::datefmt;

/// Length in bytes of the placeholder starting at `text[0]` (which must be
/// `{`), `None` when no placeholder starts there.
pub fn span_at(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    // Name: a lowercase letter, then lowercase letters, digits or dashes.
    let name_len = bytes[1..]
        .iter()
        .take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || **b == b'-')
        .count();
    if name_len == 0 || !bytes[1].is_ascii_lowercase() {
        return None;
    }
    let mut i = 1 + name_len;
    match bytes.get(i) {
        Some(b'}') => return Some(i + 1),
        Some(b' ' | b'|') => {}
        _ => return None,
    }
    let mut quoted = false;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\n' | b'\r' => return None,
            b'\\' if quoted => i += 1,
            b'"' => quoted = !quoted,
            b'{' if !quoted => return None,
            b'}' if !quoted => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether the placeholder source has the `raw` modifier
/// (`{argument name="q" | raw}`): its value is not encoded in a link
/// address.
pub fn is_raw(source: &str) -> bool {
    let inner = source.trim_start_matches('{').trim_end_matches('}');
    let mut quoted = false;
    let mut escaped = false;
    let mut outside = String::new();
    for c in inner.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if !quoted => outside.push(c),
            _ => {}
        }
    }
    outside.split('|').skip(1).any(|m| m.trim() == "raw")
}

/// An option: `format="yyyy"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opt {
    pub name: String,
    /// Unquoted, escapes resolved.
    pub value: String,
}

/// A placeholder read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placeholder {
    pub name: String,
    pub options: Vec<Opt>,
    pub modifiers: Vec<String>,
}

impl Placeholder {
    pub fn option(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|o| o.name == name)
            .map(|o| o.value.as_str())
    }

    pub fn has_modifier(&self, name: &str) -> bool {
        self.modifiers.iter().any(|m| m == name)
    }
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
}

/// Reads the source of one placeholder, braces included (as found by
/// [`span_at`]); `None` when it is not well formed (`{date foo}`).
pub fn parse(source: &str) -> Option<Placeholder> {
    let inner = source.strip_prefix('{')?.strip_suffix('}')?;
    let chars: Vec<char> = inner.chars().collect();
    let mut i = 0;
    let word = |i: &mut usize| {
        let start = *i;
        while chars.get(*i).is_some_and(|&c| is_name_char(c)) {
            *i += 1;
        }
        chars[start..*i].iter().collect::<String>()
    };
    let skip_spaces = |i: &mut usize| {
        while chars.get(*i) == Some(&' ') {
            *i += 1;
        }
    };
    let name = word(&mut i);
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        return None;
    }
    let mut options = Vec::new();
    loop {
        skip_spaces(&mut i);
        match chars.get(i) {
            None | Some('|') => break,
            Some(c) if c.is_ascii_lowercase() => {}
            Some(_) => return None,
        }
        let key = word(&mut i);
        if chars.get(i) != Some(&'=') {
            return None;
        }
        i += 1;
        let mut value = String::new();
        if chars.get(i) == Some(&'"') {
            i += 1;
            loop {
                match chars.get(i) {
                    None => return None,
                    Some('\\') => {
                        value.push(*chars.get(i + 1)?);
                        i += 2;
                    }
                    Some('"') => {
                        i += 1;
                        break;
                    }
                    Some(&c) => {
                        value.push(c);
                        i += 1;
                    }
                }
            }
            // A value ends at a space, a `|` or the end.
            if !matches!(chars.get(i), None | Some(' ' | '|')) {
                return None;
            }
        } else {
            while let Some(&c) = chars.get(i) {
                if c == ' ' || c == '|' {
                    break;
                }
                if c == '"' {
                    return None;
                }
                value.push(c);
                i += 1;
            }
        }
        options.push(Opt { name: key, value });
    }
    let mut modifiers = Vec::new();
    while chars.get(i) == Some(&'|') {
        i += 1;
        skip_spaces(&mut i);
        let m = word(&mut i);
        if m.is_empty() {
            return None;
        }
        modifiers.push(m);
        skip_spaces(&mut i);
    }
    if i != chars.len() {
        return None;
    }
    Some(Placeholder {
        name,
        options,
        modifiers,
    })
}

/// Byte ranges of the placeholders of a text, as the formatting sees them
/// (`\{` is a literal brace).
pub fn find(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let Some(c) = rest.chars().next() else { break };
        if c == '\\' {
            if let Some(n) = rest[1..].chars().next().filter(char::is_ascii_punctuation) {
                i += 1 + n.len_utf8();
                continue;
            }
        } else if c == '{'
            && let Some(len) = span_at(rest)
        {
            found.push(i..i + len);
            i += len;
            continue;
        }
        i += c.len_utf8();
    }
    found
}

/// Why a placeholder is invalid (it is then kept as typed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Not well formed.
    Syntax,
    /// Not in the catalog.
    Unknown,
    UnknownOption,
    DuplicateOption,
    MissingOption,
    InvalidValue,
    UnknownModifier,
    /// `format` and `locale` together.
    FormatAndLocale,
    /// A fourth distinct `{argument}`.
    TooManyArguments,
}

/// Which question an `{argument}` asks: the same name shares one value;
/// each unnamed one is its own (`Argument 1`, `Argument 2`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArgumentKey {
    Named(String),
    Unnamed(usize),
}

/// A placeholder of a text, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Byte range in the text, braces included.
    pub range: Range<usize>,
    /// `None` when not well formed.
    pub placeholder: Option<Placeholder>,
    pub problem: Option<Problem>,
    /// For a valid `{argument}`.
    pub argument: Option<ArgumentKey>,
}

impl Found {
    pub fn is_valid(&self) -> bool {
        self.problem.is_none()
    }
}

/// Signed shifts of the `offset` option: `+2y +5M -3d +3h +30m`.
pub fn parse_offset(value: &str) -> Option<Vec<(i64, char)>> {
    let shifts: Option<Vec<(i64, char)>> = value
        .split_whitespace()
        .map(|part| {
            let (sign, rest) = match part.as_bytes().first()? {
                b'+' => (1, &part[1..]),
                b'-' => (-1, &part[1..]),
                _ => return None,
            };
            let unit = rest.chars().last()?;
            if !matches!(unit, 'm' | 'h' | 'd' | 'M' | 'y') {
                return None;
            }
            let digits = &rest[..rest.len() - 1];
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            // Bounded: 10 000 years is already more than jiff accepts.
            let n: i64 = digits.parse().ok().filter(|n| *n <= 1_000_000)?;
            Some((sign * n, unit))
        })
        .collect();
    shifts.filter(|s| !s.is_empty())
}

/// The `locale` option: `fr` or `en`, maybe a region and the hour cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale {
    pub french: bool,
    /// `US`, `GB`, `CA`… uppercase.
    pub region: Option<String>,
    /// `-u-hc-h12` / `-u-hc-h23`.
    pub hour12: Option<bool>,
}

pub fn parse_locale(value: &str) -> Option<Locale> {
    let (tag, hour12) = if let Some((tag, ext)) = value.split_once("-u-") {
        match ext {
            "hc-h12" => (tag, Some(true)),
            "hc-h23" => (tag, Some(false)),
            _ => return None,
        }
    } else {
        (value, None)
    };
    let mut parts = tag.split(['-', '_']);
    let french = match parts.next()? {
        "fr" => true,
        "en" => false,
        _ => return None,
    };
    let region = match parts.next() {
        None => None,
        Some(r) if r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()) => {
            Some(r.to_ascii_uppercase())
        }
        Some(_) => return None,
    };
    if parts.next().is_some() {
        return None;
    }
    Some(Locale {
        french,
        region,
        hour12,
    })
}

/// The choices of `options="poli, neutre, familier"`.
pub fn choices(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .collect()
}

fn value_ok(kind: Value, value: &str) -> bool {
    match kind {
        Value::Text => true,
        Value::Required => !value.trim().is_empty(),
        Value::Offset => parse_offset(value).is_some(),
        Value::Format => datefmt::parse(value).is_some_and(|f| !f.is_empty()),
        Value::Locale => parse_locale(value).is_some(),
        Value::Choices => !choices(value).is_empty(),
    }
}

/// What is wrong with a placeholder read, its arguments aside.
pub fn check(p: &Placeholder) -> Option<Problem> {
    let Some(entry) = catalog::get(&p.name) else {
        return Some(Problem::Unknown);
    };
    let mut seen = HashSet::new();
    for o in &p.options {
        let Some(spec) = entry.option(&o.name) else {
            return Some(Problem::UnknownOption);
        };
        if !seen.insert(o.name.as_str()) {
            return Some(Problem::DuplicateOption);
        }
        if !value_ok(spec.value, &o.value) {
            return Some(Problem::InvalidValue);
        }
    }
    if entry
        .options
        .iter()
        .any(|o| o.required && !seen.contains(o.name))
    {
        return Some(Problem::MissingOption);
    }
    if p.modifiers
        .iter()
        .any(|m| !catalog::MODIFIERS.contains(&m.as_str()))
    {
        return Some(Problem::UnknownModifier);
    }
    if seen.contains("format") && seen.contains("locale") {
        return Some(Problem::FormatAndLocale);
    }
    None
}

/// Every placeholder of a text, checked; arguments past the third distinct
/// one are invalid.
pub fn analyze(text: &str) -> Vec<Found> {
    let mut arguments: Vec<ArgumentKey> = Vec::new();
    let mut unnamed = 0;
    find(text)
        .into_iter()
        .map(|range| {
            let placeholder = parse(&text[range.clone()]);
            let mut problem = match &placeholder {
                None => Some(Problem::Syntax),
                Some(p) => check(p),
            };
            let mut argument = None;
            if let Some(p) = placeholder.as_ref().filter(|p| p.name == "argument")
                && problem.is_none()
            {
                let key = match p.option("name") {
                    Some(name) => ArgumentKey::Named(name.to_owned()),
                    None => {
                        unnamed += 1;
                        ArgumentKey::Unnamed(unnamed)
                    }
                };
                if !arguments.contains(&key) {
                    if arguments.len() >= catalog::MAX_ARGUMENTS {
                        problem = Some(Problem::TooManyArguments);
                    } else {
                        arguments.push(key.clone());
                    }
                }
                if problem.is_none() {
                    argument = Some(key);
                }
            }
            Found {
                range,
                placeholder,
                problem,
                argument,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> Option<&str> {
        span_at(text).map(|n| &text[..n])
    }

    #[test]
    fn placeholders_are_found_with_their_options() {
        assert_eq!(span("{date} suite"), Some("{date}"));
        assert_eq!(span("{clipboard | trim}x"), Some("{clipboard | trim}"));
        assert_eq!(
            span(r#"{argument name="prénom" default="Camille"}"#),
            Some(r#"{argument name="prénom" default="Camille"}"#)
        );
        assert_eq!(
            span(r#"{calculator expression="{argument name=HT} * 1,2"} TTC"#),
            Some(r#"{calculator expression="{argument name=HT} * 1,2"}"#)
        );
        assert_eq!(
            span(r#"{date format="d 'à' HH\"h\"" }"#),
            Some(r#"{date format="d 'à' HH\"h\"" }"#)
        );
        assert_eq!(span("{browser-tab}"), Some("{browser-tab}"));
    }

    #[test]
    fn other_braces_stay_text() {
        for text in [
            "{}", "{ date}", "{Date}", "{1x}", "{date", "{date\n}", "{a {b}}", "x{date}",
            "{date:x}",
        ] {
            assert_eq!(span(text), None, "{text}");
        }
    }

    #[test]
    fn raw_modifier() {
        assert!(is_raw(r#"{argument name="q" | raw}"#));
        assert!(is_raw("{clipboard | trim | raw}"));
        assert!(!is_raw(r#"{argument name="a | raw"}"#));
        assert!(!is_raw("{clipboard}"));
    }

    fn placeholder(source: &str) -> Placeholder {
        parse(source).unwrap_or_else(|| panic!("{source}"))
    }

    #[test]
    fn placeholders_are_read() {
        let p = placeholder(r#"{argument name="prénom" default=Camille | trim | uppercase}"#);
        assert_eq!(p.name, "argument");
        assert_eq!(p.option("name"), Some("prénom"));
        assert_eq!(p.option("default"), Some("Camille"));
        assert_eq!(p.modifiers, ["trim", "uppercase"]);
        let p = placeholder(r#"{date format="d 'à' HH\"h\""}"#);
        assert_eq!(p.option("format"), Some(r#"d 'à' HH"h""#));
        let p = placeholder(r#"{calculator expression="{argument name=HT} * 1,2"}"#);
        assert_eq!(p.option("expression"), Some("{argument name=HT} * 1,2"));
        assert_eq!(placeholder("{clipboard|trim}").modifiers, ["trim"]);
        for bad in [
            "{date foo}",
            "{date format=}x",
            "{date | }",
            r#"{date format="a"b}"#,
            "{date =x}",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    fn problems(text: &str) -> Vec<Option<Problem>> {
        analyze(text).into_iter().map(|f| f.problem).collect()
    }

    #[test]
    fn placeholders_are_checked_against_the_catalog() {
        use Problem::*;
        assert_eq!(
            problems("{date} {clipboard | trim} {uuid}"),
            [None, None, None]
        );
        assert_eq!(problems("{foo}"), [Some(Unknown)]);
        assert_eq!(problems("{date size=2}"), [Some(UnknownOption)]);
        assert_eq!(problems(r#"{date locale="xx"}"#), [Some(InvalidValue)]);
        assert_eq!(problems(r#"{date format="yyyy G"}"#), [Some(InvalidValue)]);
        assert_eq!(problems("{date offset=+2w}"), [Some(InvalidValue)]);
        assert_eq!(problems("{date | shout}"), [Some(UnknownModifier)]);
        assert_eq!(
            problems(r#"{date format="d" locale=fr}"#),
            [Some(FormatAndLocale)]
        );
        assert_eq!(problems("{snippet}"), [Some(MissingOption)]);
        assert_eq!(
            problems("{date offset=+1d offset=+2d}"),
            [Some(DuplicateOption)]
        );
        assert_eq!(problems("{date foo}"), [Some(Syntax)]);
        assert_eq!(problems(r"\{date} {cursor}"), [None]);
    }

    #[test]
    fn a_fourth_distinct_argument_is_invalid() {
        let found =
            analyze("{argument name=a} {argument} {argument name=a} {argument} {argument name=d}");
        let keys: Vec<_> = found.iter().map(|f| f.argument.clone()).collect();
        assert_eq!(
            keys,
            [
                Some(ArgumentKey::Named("a".into())),
                Some(ArgumentKey::Unnamed(1)),
                Some(ArgumentKey::Named("a".into())),
                Some(ArgumentKey::Unnamed(2)),
                None,
            ]
        );
        assert_eq!(found[4].problem, Some(Problem::TooManyArguments));
    }

    #[test]
    fn offsets_and_locales() {
        assert_eq!(
            parse_offset("+2y +5M -3d"),
            Some(vec![(2, 'y'), (5, 'M'), (-3, 'd')])
        );
        for bad in ["", "2d", "+d", "+ 2d", "+2D", "+1.5h"] {
            assert_eq!(parse_offset(bad), None, "{bad}");
        }
        assert_eq!(
            parse_locale("en-US-u-hc-h23"),
            Some(Locale {
                french: false,
                region: Some("US".into()),
                hour12: Some(false)
            })
        );
        assert!(parse_locale("fr").is_some_and(|l| l.french && l.region.is_none()));
        for bad in ["de", "fr-FRA", "en-US-u-hc-h24", "fr-CA-x"] {
            assert_eq!(parse_locale(bad), None, "{bad}");
        }
        assert_eq!(
            choices(" poli, neutre ,,familier "),
            ["poli", "neutre", "familier"]
        );
    }

    proptest::proptest! {
        #[test]
        fn analysis_never_panics(text in "\\PC*") {
            for f in analyze(&text) {
                proptest::prop_assert!(text.is_char_boundary(f.range.start));
                proptest::prop_assert!(text.is_char_boundary(f.range.end));
            }
        }

        #[test]
        fn analysis_never_panics_on_braces(text in "[{}a-z =\"|\\\\é-]{0,40}") {
            let _ = analyze(&text);
        }
    }
}
