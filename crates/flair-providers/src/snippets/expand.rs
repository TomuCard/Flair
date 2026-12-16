//! Evaluation of the placeholders of a snippet (`PROMPT_SNIPPET.md` section
//! 6): dates with `jiff` and an injected clock, the calculator, the
//! clipboard, other snippets, arguments, modifiers; then the rendering of
//! the formatting (plain text and HTML) and the place of the `{cursor}`.
//!
//! Order: cited snippets are inlined first (their formatting kept), then
//! every placeholder is evaluated in the order of the text, then the text is
//! rendered. A placeholder value is always literal text: it is put in the
//! source as an opaque token, so formatting never reads it.
//!
//! Nothing here runs a command, reads a file or goes on the network; the
//! calculator only uses its cached exchange rates. Values are never logged.

use std::collections::HashMap;

use jiff::{Span, ZonedDateTime};
use unicode_segmentation::UnicodeSegmentation;

use flair_core::lexicon::DateOrder;
use flair_core::snippets::datefmt::{self, Field};
use flair_core::snippets::placeholder::{self, ArgumentKey, Locale, Placeholder};
use flair_core::snippets::{markup, new_id};

/// Longest expanded text, in bytes: a huge `{clipboard}` is cut.
pub const MAX_EXPANDED_BYTES: usize = 1 << 20;

/// Stands for the `{cursor}` while rendering (a private-use char).
const CURSOR_MARK: char = '\u{F8FF}';
/// Name of the tokens standing for the values while rendering.
const TOKEN: &str = "x-flair-value-";

/// What the evaluation needs from outside.
pub struct Env<'a> {
    pub now: ZonedDateTime,
    /// Interface language.
    pub french: bool,
    /// `date_format`, resolved.
    pub order: DateOrder,
    /// The text of the clipboard, when the snippet reads it.
    pub clipboard: Option<&'a str>,
    /// Values typed in the arguments screen.
    pub arguments: &'a HashMap<ArgumentKey, String>,
    /// Source of a snippet by name (case ignored).
    pub snippet: &'a dyn Fn(&str) -> Option<String>,
    /// Main result of the calculator, as shown.
    pub calculate: &'a dyn Fn(&str) -> Option<String>,
}

/// A snippet ready to copy or paste.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Expanded {
    pub plain: String,
    /// When it has formatting (and the plain text alone was not asked).
    pub html: Option<String>,
    /// Where the `{cursor}` is in `plain`, in chars.
    pub cursor: Option<usize>,
}

impl Expanded {
    /// How many `←` go from the end of the pasted text to the `{cursor}`:
    /// one per visible character, as editors move (a family emoji is one
    /// step, and so is a line break).
    pub fn left_presses(&self) -> usize {
        self.cursor.map_or(0, |at| {
            let start = self
                .plain
                .char_indices()
                .nth(at)
                .map_or(self.plain.len(), |(i, _)| i);
            self.plain[start..].graphemes(true).count()
        })
    }
}

/// A question of the arguments screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Argument {
    pub key: ArgumentKey,
    pub name: Option<String>,
    pub default: Option<String>,
    /// `options="a, b"`: a closed list.
    pub choices: Vec<String>,
}

impl Argument {
    /// Without `default`, a value is needed.
    pub fn required(&self) -> bool {
        self.default.is_none()
    }
}

/// The source with the cited snippets inlined (`{snippet name="…"}` without
/// modifiers), their formatting kept. Only one level: a `{snippet}` in a
/// cited snippet is removed, so is its `{cursor}`. An unknown name gives
/// nothing.
pub fn inline(source: &str, snippet: &dyn Fn(&str) -> Option<String>) -> String {
    replace_placeholders(source, |p| match p {
        Some(p) if p.name == "snippet" && p.modifiers.is_empty() => Some(
            p.option("name")
                .and_then(snippet)
                .map(|cited| cleaned(&cited))
                .unwrap_or_default(),
        ),
        _ => None,
    })
}

/// A cited snippet: without its `{snippet}` and `{cursor}`.
fn cleaned(cited: &str) -> String {
    replace_placeholders(cited, |p| match p {
        Some(p) if p.name == "snippet" || p.name == "cursor" => Some(String::new()),
        _ => None,
    })
}

/// Replaces the placeholders for which `with` gives a text.
fn replace_placeholders(
    text: &str,
    mut with: impl FnMut(Option<&Placeholder>) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    for range in placeholder::find(text) {
        let parsed =
            placeholder::parse(&text[range.clone()]).filter(|p| placeholder::check(p).is_none());
        if let Some(value) = with(parsed.as_ref()) {
            out.push_str(&text[last..range.start]);
            out.push_str(&value);
            last = range.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Whether the snippet reads the clipboard (it is read only then).
pub fn reads_clipboard(source: &str, snippet: &dyn Fn(&str) -> Option<String>) -> bool {
    let inlined = inline(source, snippet);
    let mut found = false;
    let empty = HashMap::new();
    let env = Env {
        now: ZonedDateTime::now(),
        french: true,
        order: DateOrder::Dmy,
        clipboard: None,
        arguments: &empty,
        snippet,
        calculate: &|_| None,
    };
    let mut eval = Eval::new(&env, true);
    eval.on_clipboard = Some(&mut found);
    eval.substitute(&inlined, 0);
    found
}

/// The questions of the arguments screen, in the order of the text (at
/// most [`flair_core::snippets::catalog::MAX_ARGUMENTS`]).
pub fn arguments(source: &str, snippet: &dyn Fn(&str) -> Option<String>) -> Vec<Argument> {
    let inlined = inline(source, snippet);
    let empty = HashMap::new();
    let env = Env {
        now: ZonedDateTime::now(),
        french: true,
        order: DateOrder::Dmy,
        clipboard: None,
        arguments: &empty,
        snippet,
        calculate: &|_| None,
    };
    let mut eval = Eval::new(&env, true);
    eval.substitute(&inlined, 0);
    eval.questions
}

/// Evaluates and renders a snippet. `plain_only`: no HTML (`Alt+Enter`).
pub fn expand(source: &str, env: &Env<'_>, plain_only: bool) -> Expanded {
    let inlined = inline(source, env.snippet);
    let mut eval = Eval::new(env, false);
    // Each valid placeholder becomes a token holding its value.
    let mut values: Vec<String> = Vec::new();
    let tokenized = replace_placeholders_sources(&inlined, |src| {
        let value = eval.value(src, 0)?;
        let raw = placeholder::is_raw(src);
        values.push(value);
        Some(format!(
            "{{{TOKEN}{}{}}}",
            values.len() - 1,
            if raw { " | raw" } else { "" }
        ))
    });
    let resolve = |src: &str| {
        let rest = src.strip_prefix('{')?.strip_prefix(TOKEN)?;
        let n: usize = rest
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()?;
        values.get(n).cloned()
    };
    let nodes = markup::parse(&tokenized);
    let mut plain = markup::plain(&nodes, &resolve);
    let mut html =
        (!plain_only && markup::has_formatting(&nodes)).then(|| markup::html(&nodes, &resolve));
    let cursor = plain
        .find(CURSOR_MARK)
        .map(|at| plain[..at].chars().count());
    plain.retain(|c| c != CURSOR_MARK);
    if let Some(h) = &mut html {
        h.retain(|c| c != CURSOR_MARK);
    }
    truncate(&mut plain, MAX_EXPANDED_BYTES);
    if let Some(h) = &mut html
        && h.len() > MAX_EXPANDED_BYTES * 2
    {
        // Cut HTML would be broken: the plain text alone then.
        html = None;
    }
    Expanded {
        plain,
        html,
        cursor,
    }
}

/// Like [`replace_placeholders`], with the source of each placeholder.
fn replace_placeholders_sources(
    text: &str,
    mut with: impl FnMut(&str) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut last = 0;
    for range in placeholder::find(text) {
        if let Some(value) = with(&text[range.clone()]) {
            out.push_str(&text[last..range.start]);
            out.push_str(&value);
            last = range.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

fn truncate(text: &mut String, max: usize) {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
}

/// The value of one placeholder source, alone (the picker and the guide
/// show it): `None` when invalid.
pub fn value_of(source: &str, env: &Env<'_>) -> Option<String> {
    let mut eval = Eval::new(env, false);
    eval.value(source, 0).map(|v| v.replace(CURSOR_MARK, ""))
}

/// The evaluation of one snippet: argument keys are given in the order of
/// the text, one counter for the whole snippet.
struct Eval<'e, 'a> {
    env: &'e Env<'a>,
    /// Only collect the arguments (no calculation).
    dry: bool,
    unnamed: usize,
    keys: Vec<ArgumentKey>,
    questions: Vec<Argument>,
    cursor_seen: bool,
    on_clipboard: Option<&'e mut bool>,
}

impl<'e, 'a> Eval<'e, 'a> {
    fn new(env: &'e Env<'a>, dry: bool) -> Self {
        Self {
            env,
            dry,
            unnamed: 0,
            keys: Vec::new(),
            questions: Vec::new(),
            cursor_seen: false,
            on_clipboard: None,
        }
    }

    /// Placeholders of a text replaced by their values, without rendering
    /// (calculator expressions, cited snippets with modifiers).
    fn substitute(&mut self, text: &str, depth: usize) -> String {
        replace_placeholders_sources(text, |src| self.value(src, depth))
    }

    /// The value of a placeholder, modifiers applied; `None` keeps it as
    /// typed.
    fn value(&mut self, source: &str, depth: usize) -> Option<String> {
        let p = placeholder::parse(source)?;
        if placeholder::check(&p).is_some() {
            return None;
        }
        let env = self.env;
        let value = match p.name.as_str() {
            "argument" => self.argument(&p)?,
            "clipboard" => {
                if let Some(seen) = self.on_clipboard.as_deref_mut() {
                    *seen = true;
                }
                let mut v = env.clipboard.unwrap_or_default().to_owned();
                truncate(&mut v, MAX_EXPANDED_BYTES);
                v
            }
            "cursor" => {
                if self.cursor_seen {
                    String::new()
                } else {
                    self.cursor_seen = true;
                    CURSOR_MARK.to_string()
                }
            }
            "date" | "time" | "datetime" | "day" => date_value(&p, env)?,
            "uuid" => new_id(),
            "snippet" => {
                // With modifiers (the others were inlined): its plain text.
                if depth > 0 {
                    String::new()
                } else {
                    let cited = p
                        .option("name")
                        .and_then(env.snippet)
                        .map(|c| cleaned(&c))
                        .unwrap_or_default();
                    let text = self.substitute(&cited, depth + 1);
                    markup::plain(&markup::parse(&text), &markup::keep)
                }
            }
            "calculator" => {
                let expression = self.substitute(p.option("expression")?, depth + 1);
                if self.dry {
                    String::new()
                } else {
                    (env.calculate)(&expression).unwrap_or_default()
                }
            }
            _ => return None,
        };
        Some(modify(value, &p.modifiers))
    }

    fn argument(&mut self, p: &Placeholder) -> Option<String> {
        let key = match p.option("name") {
            Some(name) => ArgumentKey::Named(name.to_owned()),
            None => {
                self.unnamed += 1;
                ArgumentKey::Unnamed(self.unnamed)
            }
        };
        if !self.keys.contains(&key) {
            if self.keys.len() >= flair_core::snippets::catalog::MAX_ARGUMENTS {
                return None;
            }
            self.keys.push(key.clone());
            self.questions.push(Argument {
                key: key.clone(),
                name: p.option("name").map(str::to_owned),
                default: p.option("default").map(str::to_owned),
                choices: p
                    .option("options")
                    .map(placeholder::choices)
                    .unwrap_or_default(),
            });
        }
        let typed = self
            .env
            .arguments
            .get(&key)
            .filter(|v| !v.is_empty())
            .cloned();
        Some(
            typed
                .or_else(|| p.option("default").map(str::to_owned))
                .unwrap_or_default(),
        )
    }
}

/// Modifiers, left to right.
fn modify(mut value: String, modifiers: &[String]) -> String {
    for m in modifiers {
        value = match m.as_str() {
            "uppercase" => value.to_uppercase(),
            "lowercase" => value.to_lowercase(),
            "trim" => value.trim().to_owned(),
            "percent-encode" => markup::percent_encode(&value),
            "json-stringify" => json_stringify(&value),
            _ => value,
        };
    }
    value
}

/// Safe inside a JSON string, without the outer quotes.
fn json_stringify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------- dates

const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
const MONTHS_FR_SHORT: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS_FR: [&str; 7] = [
    "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche",
];
const WEEKDAYS_FR_SHORT: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];
const WEEKDAYS_EN: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// How a date placeholder is written.
struct Style {
    french: bool,
    order: DateOrder,
    hour12: bool,
}

impl Style {
    fn of(locale: Option<&Locale>, env: &Env<'_>) -> Self {
        let Some(l) = locale else {
            return Self {
                french: env.french,
                order: env.order,
                hour12: false,
            };
        };
        let region = l.region.as_deref();
        let american = !l.french && matches!(region, None | Some("US"));
        let order = match (l.french, region) {
            (true, Some("CA")) => DateOrder::Ymd,
            _ if american => DateOrder::Mdy,
            _ => DateOrder::Dmy,
        };
        Self {
            french: l.french,
            order,
            hour12: l.hour12.unwrap_or(american),
        }
    }
}

fn date_value(p: &Placeholder, env: &Env<'_>) -> Option<String> {
    let mut at = env.now.clone();
    if let Some(offset) = p.option("offset") {
        // One shift at a time, in the order written: a span has one sign
        // (`+3M -5d` is three months later, then five days earlier).
        for (n, unit) in placeholder::parse_offset(offset)? {
            let span = match unit {
                'y' => Span::new().try_years(n),
                'M' => Span::new().try_months(n),
                'd' => Span::new().try_days(n),
                'h' => Span::new().try_hours(n),
                _ => Span::new().try_minutes(n),
            }
            .ok()?;
            at = at.checked_add(span).ok()?;
        }
    }
    let locale = p.option("locale").and_then(placeholder::parse_locale);
    let style = Style::of(locale.as_ref(), env);
    if let Some(format) = p.option("format") {
        return Some(render(&at, &datefmt::parse(format)?, style.french));
    }
    let date = || {
        let pattern = match style.order {
            DateOrder::Dmy => "dd/MM/yyyy",
            DateOrder::Mdy => "MM/dd/yyyy",
            DateOrder::Ymd => "yyyy-MM-dd",
        };
        render(
            &at,
            &datefmt::parse(pattern).unwrap_or_default(),
            style.french,
        )
    };
    let time = || {
        let (h, m) = (i64::from(at.hour()), i64::from(at.minute()));
        if style.hour12 {
            let pm = if h >= 12 { "PM" } else { "AM" };
            let h12 = if h % 12 == 0 { 12 } else { h % 12 };
            format!("{h12}:{m:02} {pm}")
        } else if style.french {
            crate::calc::temporal::clock(h, m, true)
        } else {
            format!("{h:02}:{m:02}")
        }
    };
    Some(match p.name.as_str() {
        "date" => date(),
        "time" => time(),
        "datetime" => format!("{} {}", date(), time()),
        _ => render(&at, &[Field::Weekday(4)], style.french),
    })
}

/// A date written with a pattern.
fn render(at: &ZonedDateTime, fields: &[Field], french: bool) -> String {
    let month = usize::try_from(at.month() - 1).unwrap_or(0).min(11);
    let weekday = usize::try_from(at.weekday().to_monday_zero_offset())
        .unwrap_or(0)
        .min(6);
    let pad = |n: i64, width: u8| format!("{n:0width$}", width = usize::from(width));
    let mut out = String::new();
    for f in fields {
        match f {
            Field::Year => out.push_str(&pad(i64::from(at.year()), 4)),
            Field::YearShort => out.push_str(&pad(i64::from(at.year()).rem_euclid(100), 2)),
            Field::Month(4) => out.push_str(if french {
                MONTHS_FR[month]
            } else {
                MONTHS_EN[month]
            }),
            Field::Month(3) => {
                if french {
                    out.push_str(MONTHS_FR_SHORT[month]);
                } else {
                    out.push_str(&MONTHS_EN[month][..3]);
                }
            }
            Field::Month(n) => out.push_str(&pad(i64::from(at.month()), *n)),
            Field::Day(n) => out.push_str(&pad(i64::from(at.day()), *n)),
            Field::Weekday(4) => out.push_str(if french {
                WEEKDAYS_FR[weekday]
            } else {
                WEEKDAYS_EN[weekday]
            }),
            Field::Weekday(_) => {
                if french {
                    out.push_str(WEEKDAYS_FR_SHORT[weekday]);
                } else {
                    out.push_str(&WEEKDAYS_EN[weekday][..3]);
                }
            }
            Field::Hour24(n) => out.push_str(&pad(i64::from(at.hour()), *n)),
            Field::Hour12(n) => {
                let h = i64::from(at.hour()) % 12;
                out.push_str(&pad(if h == 0 { 12 } else { h }, *n));
            }
            Field::Minute(n) => out.push_str(&pad(i64::from(at.minute()), *n)),
            Field::Second(n) => out.push_str(&pad(i64::from(at.second()), *n)),
            Field::Fraction(n) => {
                let ms = format!("{:03}", at.millisecond());
                out.push_str(&ms[..usize::from(*n).min(3)]);
            }
            Field::AmPm => out.push_str(if at.hour() >= 12 { "PM" } else { "AM" }),
            Field::Offset | Field::OffsetColon => {
                let seconds = at.offset().seconds();
                let sign = if seconds < 0 { '-' } else { '+' };
                let (h, m) = (seconds.abs() / 3600, seconds.abs() % 3600 / 60);
                let colon = if *f == Field::OffsetColon { ":" } else { "" };
                out.push_str(&format!("{sign}{h:02}{colon}{m:02}"));
            }
            Field::Literal(text) => out.push_str(text),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_presses_count_visible_characters() {
        let presses = |plain: &str, cursor| {
            Expanded {
                plain: plain.into(),
                html: None,
                cursor,
            }
            .left_presses()
        };
        assert_eq!(presses("Bonjour  !", Some(8)), 2);
        assert_eq!(presses("Bonjour", None), 0);
        assert_eq!(presses("Bonjour", Some(7)), 0);
        // A line break, a family emoji and a combining accent: one each.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(presses(&format!("a\n{family}e\u{301}"), Some(1)), 3);
        assert_eq!(presses("a\r\nb", Some(1)), 2);
    }
}
