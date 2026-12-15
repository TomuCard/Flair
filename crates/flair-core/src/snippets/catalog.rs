//! Every placeholder, its options and the modifiers, described once. The
//! analysis, the editor picker, the `{` proposal, the highlighter, the guide
//! (`> aide snippets`) and the README section are made from it.
//!
//! Texts are in the language files: `placeholder-<name>` (short
//! description), `placeholder-<name>-help` (what it gives, its options),
//! `placeholder-<name>-example` (a source, evaluated in the guide), and
//! `placeholder-modifier-<name>`.

/// What an option accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// Any text, even empty.
    Text,
    /// Not empty.
    Required,
    /// Signed shifts: `+2y -5d +3h`.
    Offset,
    /// A date pattern ([`super::datefmt`]).
    Format,
    /// `fr`, `en-US`, `fr-CA-u-hc-h12`…
    Locale,
    /// `poli, neutre, familier`: at least one choice.
    Choices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionSpec {
    pub name: &'static str,
    pub value: Value,
    /// The placeholder is invalid without it.
    pub required: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    pub options: &'static [OptionSpec],
    /// Inserted by `Tab` in the picker: the usual options, the first quoted
    /// value selected to be replaced.
    pub form: &'static str,
}

const fn opt(name: &'static str, value: Value) -> OptionSpec {
    OptionSpec {
        name,
        value,
        required: false,
    }
}

const fn required(name: &'static str, value: Value) -> OptionSpec {
    OptionSpec {
        name,
        value,
        required: true,
    }
}

const DATE_OPTIONS: &[OptionSpec] = &[
    opt("offset", Value::Offset),
    opt("format", Value::Format),
    opt("locale", Value::Locale),
];

/// In the order of the picker and the guide.
pub const PLACEHOLDERS: &[Entry] = &[
    Entry {
        name: "clipboard",
        options: &[],
        form: "{clipboard | trim}",
    },
    Entry {
        name: "date",
        options: DATE_OPTIONS,
        form: "{date format=\"yyyy-MM-dd\"}",
    },
    Entry {
        name: "time",
        options: DATE_OPTIONS,
        form: "{time offset=\"+1h\"}",
    },
    Entry {
        name: "datetime",
        options: DATE_OPTIONS,
        form: "{datetime format=\"dd/MM/yyyy HH:mm\"}",
    },
    Entry {
        name: "day",
        options: DATE_OPTIONS,
        form: "{day offset=\"+1d\"}",
    },
    Entry {
        name: "argument",
        options: &[
            opt("name", Value::Required),
            opt("default", Value::Text),
            opt("options", Value::Choices),
        ],
        form: "{argument name=\"\"}",
    },
    Entry {
        name: "cursor",
        options: &[],
        form: "{cursor}",
    },
    Entry {
        name: "snippet",
        options: &[required("name", Value::Required)],
        form: "{snippet name=\"\"}",
    },
    Entry {
        name: "calculator",
        options: &[required("expression", Value::Required)],
        form: "{calculator expression=\"\"}",
    },
    Entry {
        name: "uuid",
        options: &[],
        form: "{uuid}",
    },
];

/// Modifiers, chained with `|` on every placeholder.
pub const MODIFIERS: &[&str] = &[
    "uppercase",
    "lowercase",
    "trim",
    "percent-encode",
    "json-stringify",
    "raw",
];

/// Most distinct `{argument}` in a snippet (as Raycast).
pub const MAX_ARGUMENTS: usize = 3;

pub fn get(name: &str) -> Option<&'static Entry> {
    PLACEHOLDERS.iter().find(|e| e.name == name)
}

impl Entry {
    pub fn option(&self, name: &str) -> Option<&'static OptionSpec> {
        self.options.iter().find(|o| o.name == name)
    }

    /// `{date}`: inserted by `Enter` in the picker.
    pub fn base(&self) -> String {
        format!("{{{}}}", self.name)
    }

    /// Byte range of the first quoted value of [`Entry::form`] (selected
    /// after `Tab`), empty between the quotes when there is no value.
    pub fn form_value(&self) -> Option<std::ops::Range<usize>> {
        let start = self.form.find('"')? + 1;
        let len = self.form[start..].find('"')?;
        Some(start..start + len)
    }
}

/// The README section: the placeholders, then the modifiers (French, as
/// the README).
pub fn markdown(i18n: &crate::i18n::I18n) -> String {
    // A `|` in a table cell must be escaped.
    let cell = |text: String| text.replace('|', "\\|");
    let mut out = String::from("| Placeholder | Description | Exemple |\n|---|---|---|\n");
    for e in PLACEHOLDERS {
        let description = format!(
            "{}. {}",
            i18n.t(&format!("placeholder-{}", e.name)),
            i18n.t(&format!("placeholder-{}-help", e.name))
        );
        out.push_str(&format!(
            "| `{}` | {} | `{}` |\n",
            cell(e.base()),
            cell(description),
            cell(i18n.t(&format!("placeholder-{}-example", e.name)))
        ));
    }
    out.push_str(&format!(
        "\n{}\n\n| Modificateur | Effet |\n|---|---|\n",
        i18n.t("placeholder-modifiers-help")
    ));
    for m in MODIFIERS {
        out.push_str(&format!(
            "| `{m}` | {} |\n",
            cell(i18n.t(&format!("placeholder-modifier-{m}")))
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_are_valid_placeholders_of_their_entry() {
        for e in PLACEHOLDERS {
            let p = super::super::placeholder::parse(e.form).expect(e.form);
            assert_eq!(p.name, e.name);
            for o in &p.options {
                assert!(e.option(&o.name).is_some(), "{}", e.form);
            }
        }
    }

    #[test]
    fn the_value_of_a_form_is_found() {
        let date = get("date").unwrap();
        assert_eq!(&date.form[date.form_value().unwrap()], "yyyy-MM-dd");
        let argument = get("argument").unwrap();
        assert_eq!(argument.form_value().unwrap().len(), 0);
        assert_eq!(get("uuid").unwrap().form_value(), None);
    }

    #[test]
    fn every_placeholder_is_described_in_both_languages() {
        use crate::i18n::{I18n, Lang};
        for lang in [Lang::Fr, Lang::En] {
            let i18n = I18n::new(lang);
            let has = |id: String| {
                let text = i18n.t(&id);
                assert!(text != id && !text.trim().is_empty(), "{id} ({lang:?})");
            };
            for e in PLACEHOLDERS {
                has(format!("placeholder-{}", e.name));
                has(format!("placeholder-{}-help", e.name));
                has(format!("placeholder-{}-example", e.name));
                // The example is a valid use of its placeholder.
                let example = i18n.t(&format!("placeholder-{}-example", e.name));
                let found = super::super::placeholder::analyze(&example);
                assert!(
                    found.iter().any(|f| f.is_valid()
                        && f.placeholder.as_ref().is_some_and(|p| p.name == e.name)),
                    "{example}"
                );
            }
            for m in MODIFIERS {
                has(format!("placeholder-modifier-{m}"));
            }
        }
    }
}
