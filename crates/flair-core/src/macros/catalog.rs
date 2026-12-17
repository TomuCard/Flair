//! Flair's functions in the macros, described once. The checks, the editor
//! (completion, highlighter), the guide and the README section are made
//! from it.
//!
//! Texts are in the language files: `macro-fn-<name>` (what it does) and
//! `macro-fn-<name>-example` (a valid script).

/// What a parameter accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    /// A key combination ([`super::keys::KeyCombo`]).
    Combo,
    Text,
    Integer,
    /// The choices of an argument.
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Param {
    pub name: &'static str,
    pub kind: Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Returns {
    Nothing,
    Text,
    Integer,
    Bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Function {
    pub name: &'static str,
    /// Ways to call it, the shortest first.
    pub forms: &'static [&'static [Param]],
    pub returns: Returns,
}

const fn p(name: &'static str, kind: Type) -> Param {
    Param { name, kind }
}

const fn action(name: &'static str, forms: &'static [&'static [Param]]) -> Function {
    Function {
        name,
        forms,
        returns: Returns::Nothing,
    }
}

const fn value(
    name: &'static str,
    forms: &'static [&'static [Param]],
    returns: Returns,
) -> Function {
    Function {
        name,
        forms,
        returns,
    }
}

const TEXT: &[Param] = &[p("text", Type::Text)];
const NONE: &[Param] = &[];

/// Actions first, then information; in the order of the guide.
pub const FUNCTIONS: &[Function] = &[
    action(
        "key",
        &[
            &[p("combo", Type::Combo)],
            &[p("combo", Type::Combo), p("n", Type::Integer)],
        ],
    ),
    action("paste", &[TEXT]),
    action("paste_snippet", &[&[p("name", Type::Text)]]),
    action("type_text", &[TEXT]),
    action("wait", &[&[p("ms", Type::Integer)]]),
    action(
        "launch",
        &[
            &[p("app", Type::Text)],
            &[p("app", Type::Text), p("s", Type::Integer)],
        ],
    ),
    action("open", &[&[p("target", Type::Text)]]),
    value("focus", &[&[p("app", Type::Text)]], Returns::Bool),
    value(
        "wait_window",
        &[&[p("app", Type::Text), p("s", Type::Integer)]],
        Returns::Bool,
    ),
    action("set_clipboard", &[TEXT]),
    action("stop", &[NONE, &[p("message", Type::Text)]]),
    value("active_app", &[NONE], Returns::Text),
    value("active_title", &[NONE], Returns::Text),
    value("clipboard", &[NONE], Returns::Text),
    value("os", &[NONE], Returns::Text),
    value("can_send_keys", &[NONE], Returns::Bool),
    value(
        "date",
        &[
            &[p("format", Type::Text)],
            &[p("format", Type::Text), p("offset", Type::Text)],
        ],
        Returns::Text,
    ),
    value("hour", &[NONE], Returns::Integer),
    value("minute", &[NONE], Returns::Integer),
    value("weekday", &[NONE], Returns::Integer),
    value("uuid", &[NONE], Returns::Text),
    value("calc", &[&[p("expression", Type::Text)]], Returns::Text),
    value("snippet", &[&[p("name", Type::Text)]], Returns::Text),
    value("expand", &[TEXT], Returns::Text),
    value("url_encode", &[TEXT], Returns::Text),
    value(
        "arg",
        &[
            &[p("name", Type::Text)],
            &[p("name", Type::Text), p("default", Type::Text)],
            &[p("name", Type::Text), p("options", Type::List)],
        ],
        Returns::Text,
    ),
];

/// Most distinct arguments of a macro, those of the pasted snippets
/// included.
pub const MAX_ARGUMENTS: usize = 3;
/// Repetitions of `key(combo, n)`.
pub const KEY_REPEAT: std::ops::RangeInclusive<i64> = 1..=100;
/// Milliseconds of `wait(ms)`: 10 ms to 5 minutes.
pub const WAIT_MS: std::ops::RangeInclusive<i64> = 10..=300_000;

pub fn get(name: &str) -> Option<&'static Function> {
    FUNCTIONS.iter().find(|f| f.name == name)
}

impl Function {
    /// `key(combo, n)`, for each way to call it.
    pub fn signatures(&self) -> Vec<String> {
        self.forms
            .iter()
            .map(|form| {
                let params: Vec<&str> = form.iter().map(|p| p.name).collect();
                format!("{}({})", self.name, params.join(", "))
            })
            .collect()
    }

    /// Numbers of parameters accepted, each once.
    pub fn counts(&self) -> Vec<usize> {
        let mut counts: Vec<usize> = self.forms.iter().map(|f| f.len()).collect();
        counts.dedup();
        counts
    }
}

/// The README section (French, as the README).
pub fn markdown(i18n: &crate::i18n::I18n) -> String {
    // A `|` in a table cell must be escaped; an example holding a backquote
    // needs two around it.
    let cell = |text: String| text.replace('|', "\\|").replace('\n', " ");
    let code = |text: &str| {
        if text.contains('`') {
            format!("`` {text} ``")
        } else {
            format!("`{text}`")
        }
    };
    let mut out = String::from("| Fonction | Effet | Exemple |\n|---|---|---|\n");
    for f in FUNCTIONS {
        let signatures: Vec<String> = f.signatures().iter().map(|s| code(s)).collect();
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            signatures.join(", "),
            cell(i18n.t(&format!("macro-fn-{}", f.name))),
            cell(code(&i18n.t(&format!("macro-fn-{}-example", f.name))))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{I18n, Lang};
    use crate::macros::check::{Checker, Context};

    #[test]
    fn every_function_is_described_in_both_languages() {
        let checker = Checker::new();
        for lang in [Lang::Fr, Lang::En] {
            let i18n = I18n::new(lang);
            for f in FUNCTIONS {
                for id in [
                    format!("macro-fn-{}", f.name),
                    format!("macro-fn-{}-example", f.name),
                ] {
                    assert!(i18n.has(&id), "{lang:?}: {id}");
                }
                // The example is a valid script using its function.
                let example = i18n.t(&format!("macro-fn-{}-example", f.name));
                assert!(example.contains(&format!("{}(", f.name)), "{example}");
                let report = checker.check(&example, &Context::default());
                assert!(report.errors.is_empty(), "{example}: {:?}", report.errors);
                assert!(
                    report.warnings.is_empty(),
                    "{example}: {:?}",
                    report.warnings
                );
            }
        }
    }

    #[test]
    fn flair_functions_hide_none_of_rhai() {
        let engine = crate::macros::engine::base();
        let names = crate::macros::engine::function_names(&engine);
        for f in FUNCTIONS {
            assert!(!names.iter().any(|n| n == f.name), "{}", f.name);
            // As a variable or function of a script can be written.
            assert!(engine.compile(format!("{}();", f.name)).is_ok());
        }
    }

    #[test]
    fn signatures_show_every_form() {
        let key = get("key").expect("key");
        assert_eq!(key.signatures(), ["key(combo)", "key(combo, n)"]);
        assert_eq!(get("arg").expect("arg").counts(), [1, 2]);
        assert_eq!(get("stop").expect("stop").counts(), [0, 1]);
    }
}
