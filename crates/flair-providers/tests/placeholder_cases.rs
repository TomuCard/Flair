//! The placeholder test table: `tests/placeholders.toml`, evaluated with
//! the clock fixed on Tuesday, December 15, 2026, 14:05 in Paris, with the
//! interface in French and in English.

// Helpers of a test file: panicking on a broken test table is intended.
#![allow(clippy::expect_used)]

use std::collections::HashMap;
use std::sync::Arc;

use flair_core::i18n::{I18n, Lang};
use flair_core::lexicon::DateOrder;
use flair_core::snippets::placeholder::ArgumentKey;
use flair_providers::calc::{Calculator, FixedClock, Labels, Settings};
use flair_providers::snippets::expand::{self, Env, Expanded};
use serde::Deserialize;

const CASES: &str = include_str!("placeholders.toml");
const NOW: &str = "2026-12-15T14:05:00+01:00[Europe/Paris]";

/// Snippets that the cases cite.
const SNIPPETS: &[(&str, &str)] = &[
    ("Signature", "**Jeanne Martin**\nFlair{cursor}"),
    ("Adresse", "12 rue des Lilas, {snippet name=Signature}"),
    ("Prix", "{argument name=HT default=100} € HT"),
    ("Lien", "[Flair](https://github.com/TomuCard/Flair)"),
];

#[derive(Debug, Deserialize)]
struct File {
    case: Vec<Case>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    input: String,
    /// Plain text, both languages.
    expect: Option<String>,
    fr: Option<String>,
    en: Option<String>,
    /// HTML (both languages); `""` for none.
    html: Option<String>,
    #[serde(default)]
    plain_only: bool,
    clipboard: Option<String>,
    #[serde(default)]
    args: HashMap<String, String>,
    /// Values of the unnamed arguments, in order.
    #[serde(default)]
    unnamed: Vec<String>,
    /// `dmy` (default), `mdy`, `ymd`.
    date: Option<String>,
    /// Another time than [`NOW`].
    now: Option<String>,
    /// Place of the `{cursor}`, in chars.
    cursor: Option<usize>,
}

fn cases() -> Vec<Case> {
    toml::from_str::<File>(CASES).expect("test file").case
}

fn calculator(french: bool, now: &str) -> Calculator {
    let settings = Settings {
        french_interface: french,
        labels: Labels::new(&I18n::new(if french { Lang::Fr } else { Lang::En })),
        ..Settings::default()
    };
    Calculator::new(&settings, &[])
        .with_clock(Arc::new(FixedClock(now.parse().expect("test time"))))
}

fn run(case: &Case, french: bool) -> Expanded {
    let now = case.now.as_deref().unwrap_or(NOW);
    let calculator = calculator(french, now);
    let mut arguments: HashMap<ArgumentKey, String> = case
        .args
        .iter()
        .map(|(k, v)| (ArgumentKey::Named(k.clone()), v.clone()))
        .collect();
    for (i, v) in case.unnamed.iter().enumerate() {
        arguments.insert(ArgumentKey::Unnamed(i + 1), v.clone());
    }
    let snippet = |name: &str| {
        SNIPPETS
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, t)| (*t).to_owned())
    };
    let calculate = |e: &str| calculator.main_result(e);
    let env = Env {
        now: now.parse().expect("test time"),
        french,
        order: match case.date.as_deref() {
            Some("mdy") => DateOrder::Mdy,
            Some("ymd") => DateOrder::Ymd,
            _ => DateOrder::Dmy,
        },
        clipboard: case.clipboard.as_deref(),
        arguments: &arguments,
        snippet: &snippet,
        calculate: &calculate,
    };
    expand::expand(&case.input, &env, case.plain_only)
}

#[test]
fn placeholder_table() {
    let cases = cases();
    assert!(cases.len() >= 120, "{} cases", cases.len());
    let mut failures = Vec::new();
    for case in &cases {
        for french in [true, false] {
            let lang = if french { "fr" } else { "en" };
            let expected = if french { &case.fr } else { &case.en };
            let Some(expected) = expected.as_ref().or(case.expect.as_ref()) else {
                continue;
            };
            let got = run(case, french);
            if &got.plain != expected {
                failures.push(format!(
                    "[{lang}] {:?}\n   expected {expected:?}\n        got {:?}",
                    case.input, got.plain
                ));
            }
            if let Some(html) = &case.html {
                let got_html = got.html.clone().unwrap_or_default();
                if &got_html != html {
                    failures.push(format!(
                        "[{lang}] {:?} (HTML)\n   expected {html:?}\n        got {got_html:?}",
                        case.input
                    ));
                }
            }
            if got.cursor != case.cursor {
                failures.push(format!(
                    "[{lang}] {:?} (cursor)\n   expected {:?}\n        got {:?}",
                    case.input, case.cursor, got.cursor
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_case_expects_something() {
    for case in cases() {
        assert!(
            case.expect.is_some() || (case.fr.is_some() && case.en.is_some()),
            "{:?}",
            case.input
        );
    }
}

fn plain(input: &str, clipboard: Option<&str>) -> String {
    run(
        &Case {
            input: input.into(),
            clipboard: clipboard.map(str::to_owned),
            ..Case::default()
        },
        true,
    )
    .plain
}

#[test]
fn uuids_are_new_each_time() {
    let a = plain("{uuid}", None);
    let b = plain("{uuid}", None);
    assert_ne!(a, b);
    assert_eq!(a.len(), 36);
    assert!(
        a.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase() || c == '-')
    );
    assert_eq!(plain("{uuid | uppercase}", None).len(), 36);
}

#[test]
fn a_huge_clipboard_is_cut() {
    let huge = "é".repeat(expand::MAX_EXPANDED_BYTES);
    let text = plain("{clipboard}", Some(&huge));
    assert!(text.len() <= expand::MAX_EXPANDED_BYTES);
    assert!(text.len() > expand::MAX_EXPANDED_BYTES - 4);
}

#[test]
fn arguments_are_listed_in_order_of_the_text() {
    let snippet = |name: &str| {
        SNIPPETS
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, t)| (*t).to_owned())
    };
    let args = expand::arguments(
        "{argument name=client} {argument options=\"poli, neutre\"} {argument name=client} \
         {snippet name=Prix} {calculator expression=\"{argument name=d} * 2\"}",
        &snippet,
    );
    let keys: Vec<_> = args.iter().map(|a| a.key.clone()).collect();
    assert_eq!(
        keys,
        [
            ArgumentKey::Named("client".into()),
            ArgumentKey::Unnamed(1),
            ArgumentKey::Named("HT".into()),
            ArgumentKey::Named("d".into()),
        ]
    );
    assert_eq!(args[1].choices, ["poli", "neutre"]);
    assert!(args[0].required());
    assert!(!args[2].required());
    assert!(expand::reads_clipboard("a {clipboard | trim}", &snippet));
    assert!(!expand::reads_clipboard("a {date} \\{clipboard}", &snippet));
}

proptest::proptest! {
    #[test]
    fn expansion_never_panics(text in "[{}a-z =\"|\\\\*+~\\[\\]()é:/0-9-]{0,60}") {
        let _ = plain(&text, Some("x"));
    }
}
