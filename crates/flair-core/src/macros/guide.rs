//! The guide of the macros (`> help macros`, "Macro guide" in the editor):
//! the bases of the language and full examples. The language is not
//! translated, but the names and texts of the examples are (French, English).
//! Descriptions are in the language files: `macro-guide-<id>`.
//!
//! Every piece of code here passes the checks (test below).

use crate::i18n::Lang;

/// A piece of code in both languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code {
    pub id: &'static str,
    pub fr: &'static str,
    pub en: &'static str,
}

impl Code {
    pub fn text(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Fr => self.fr,
            Lang::En => self.en,
        }
    }

    /// The first line: the comment of an example, the code of a basis.
    pub fn title(&self, lang: Lang) -> &'static str {
        let first = self.text(lang).lines().next().unwrap_or_default();
        first.strip_prefix("// ").unwrap_or(first)
    }
}

/// The bases of the language, one short example each.
pub const BASICS: &[Code] = &[
    Code {
        id: "variables",
        fr: "let client = arg(\"client\");\nlet total = 3 * 4;\nclient = client.to_upper();",
        en: "let customer = arg(\"customer\");\nlet total = 3 * 4;\ncustomer = customer.to_upper();",
    },
    Code {
        id: "if",
        fr: "if hour() < 12 {\n    paste(\"Bonjour\");\n} else if hour() < 18 {\n    paste(\"Bon après-midi\");\n} else {\n    paste(\"Bonsoir\");\n}",
        en: "if hour() < 12 {\n    paste(\"Good morning\");\n} else if hour() < 18 {\n    paste(\"Good afternoon\");\n} else {\n    paste(\"Good evening\");\n}",
    },
    Code {
        id: "loops",
        fr: "for i in 1..=3 {\n    paste(`Ligne ${i}`);\n    key(\"enter\");\n}\nlet n = 0;\nwhile n < 5 {\n    key(\"down\");\n    n += 1;\n}",
        en: "for i in 1..=3 {\n    paste(`Line ${i}`);\n    key(\"enter\");\n}\nlet n = 0;\nwhile n < 5 {\n    key(\"down\");\n    n += 1;\n}",
    },
    Code {
        id: "functions",
        fr: "fn signer(nom) {\n    paste(`Cordialement,\\n${nom}`);\n}\nsigner(\"Camille\");",
        en: "fn sign(name) {\n    paste(`Best regards,\\n${name}`);\n}\nsign(\"Camille\");",
    },
    Code {
        id: "try",
        fr: "try {\n    launch(\"Firefox\", 5);\n} catch {\n    stop(\"Firefox ne répond pas\");\n}",
        en: "try {\n    launch(\"Firefox\", 5);\n} catch {\n    stop(\"Firefox does not answer\");\n}",
    },
    Code {
        id: "strings",
        fr: "let nom = arg(\"nom\");\npaste(`Bonjour ${nom}, nous sommes le ${date(\"d MMMM\")}`);\nlet ligne = clipboard();\nligne.trim();\npaste(ligne.to_upper());",
        en: "let name = arg(\"name\");\npaste(`Hello ${name}, today is ${date(\"MMMM d\")}`);\nlet line = clipboard();\nline.trim();\npaste(line.to_upper());",
    },
];

/// Full examples.
pub const EXAMPLES: &[Code] = &[
    Code {
        id: "lines",
        fr: "// Colle chaque ligne du presse-papier dans un champ, puis passe au suivant\nfor line in clipboard().split(\"\\n\") {\n    line.trim();\n    if line == \"\" { continue; }\n    paste(line);\n    key(\"tab\");\n}",
        en: "// Pastes each line of the clipboard in a field, then moves to the next one\nfor line in clipboard().split(\"\\n\") {\n    line.trim();\n    if line == \"\" { continue; }\n    paste(line);\n    key(\"tab\");\n}",
    },
    Code {
        id: "spotify",
        fr: "// Lecture / pause de Spotify, lancé s'il n'est pas ouvert\nif !focus(\"Spotify\") {\n    launch(\"Spotify\");\n    wait(2000);\n}\nkey(\"media_play_pause\");",
        en: "// Play / pause Spotify, started when it is not open\nif !focus(\"Spotify\") {\n    launch(\"Spotify\");\n    wait(2000);\n}\nkey(\"media_play_pause\");",
    },
    Code {
        id: "greeting",
        fr: "// Salutation selon l'heure, puis la signature\nlet salut = if hour() < 18 { \"Bonjour\" } else { \"Bonsoir\" };\npaste(`${salut} ${arg(\"prénom\")},`);\nkey(\"enter\", 2);\npaste_snippet(\"Signature\");",
        en: "// A greeting for the time of day, then the signature\nlet greeting = if hour() < 18 { \"Hello\" } else { \"Good evening\" };\npaste(`${greeting} ${arg(\"first name\")},`);\nkey(\"enter\", 2);\npaste_snippet(\"Signature\");",
    },
    Code {
        id: "upper",
        fr: "// Copie la sélection et la colle en majuscules dans un nouvel onglet\nkey(\"ctrl+c\");\nwait(100);\nlet texte = clipboard();\nif texte == \"\" { stop(\"Rien de sélectionné\"); }\ntry {\n    launch(\"Firefox\", 5);\n} catch {\n    stop(\"Firefox ne répond pas\");\n}\nkey(\"ctrl+t\");\npaste(texte.to_upper());",
        en: "// Copies the selection and pastes it in capitals in a new tab\nkey(\"ctrl+c\");\nwait(100);\nlet text = clipboard();\nif text == \"\" { stop(\"Nothing selected\"); }\ntry {\n    launch(\"Firefox\", 5);\n} catch {\n    stop(\"Firefox does not answer\");\n}\nkey(\"ctrl+t\");\npaste(text.to_upper());",
    },
];

pub fn basic(id: &str) -> Option<&'static Code> {
    BASICS.iter().find(|c| c.id == id)
}

pub fn example(id: &str) -> Option<&'static Code> {
    EXAMPLES.iter().find(|c| c.id == id)
}

/// The book of Rhai, for the rest of the language.
pub const RHAI_BOOK: &str = "https://rhai.rs/book/";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::I18n;
    use crate::macros::check::{Checker, Context};

    #[test]
    fn every_piece_of_code_passes_the_checks() {
        let checker = Checker::new();
        for code in BASICS.iter().chain(EXAMPLES) {
            for lang in [Lang::Fr, Lang::En] {
                let text = code.text(lang);
                let report = checker.check(text, &Context::default());
                assert!(report.errors.is_empty(), "{text}: {:?}", report.errors);
                assert!(report.warnings.is_empty(), "{text}: {:?}", report.warnings);
            }
        }
    }

    #[test]
    fn every_basis_is_described_in_both_languages() {
        for lang in [Lang::Fr, Lang::En] {
            let i18n = I18n::new(lang);
            for code in BASICS {
                assert!(i18n.has(&format!("macro-guide-{}", code.id)), "{}", code.id);
            }
        }
        assert_eq!(
            EXAMPLES[1].title(Lang::Fr),
            "Lecture / pause de Spotify, lancé s'il n'est pas ouvert"
        );
    }
}
