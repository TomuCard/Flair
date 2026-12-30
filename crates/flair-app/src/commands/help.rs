//! `> help` / `> aide`: every command by category, generated from the
//! catalog, the language files and the settings registry (it cannot lag
//! behind the code). `> help fich` filters; `Enter` shows the details of a
//! command, `Tab` writes it.

use flair_core::rank::{Prepared, Ranker};
use flair_core::result::BuiltinIcon;
use flair_core::{Action, ResultItem};

use flair_core::snippets::catalog::{MODIFIERS, PLACEHOLDERS};

use super::{CATALOG, Category, Command, Context, Row, info, item};

/// `> transparence 0.9`: the command with its example.
fn example(c: &Command, cx: &Context<'_>) -> String {
    let typed = cx.typed(c.id).unwrap_or_else(|| format!("> {}", c.id));
    let args = cx.t(&format!("cmd-{}-example", c.id));
    if args.trim().is_empty() {
        typed
    } else {
        format!("{typed} {args}")
    }
}

fn category(c: &Command, cx: &Context<'_>) -> String {
    cx.t(c.category.label_id())
}

fn help_row(c: &Command, cx: &Context<'_>) -> Row {
    Row {
        item: item(
            format!("help:{}", c.id),
            example(c, cx),
            Some(format!(
                "{} · {}",
                category(c, cx),
                cx.t(&format!("cmd-{}-desc", c.id))
            )),
            BuiltinIcon::Command,
            Some(Action::Internal {
                command: format!("help:{}", c.id),
            }),
        ),
        completion: cx.typed(c.id).map(|t| format!("{t} ")),
    }
}

/// Commands of the active languages, in help order.
fn available<'a>(cx: &'a Context<'_>) -> impl Iterator<Item = &'static Command> + 'a {
    Category::ALL.into_iter().flat_map(move |cat| {
        CATALOG
            .iter()
            .filter(move |c| c.category == cat && cx.available(c))
    })
}

/// `> help` and `> help <word>`; `> help snippets` is the guide of the
/// placeholders, `> help macros` the guide of the macros, `> help vault`
/// what the vault protects from.
pub fn rows(rest: &str, cx: &Context<'_>) -> Vec<Row> {
    if rest.trim().is_empty() {
        return available(cx).map(|c| help_row(c, cx)).collect();
    }
    if is_guide(rest) {
        return guide(cx);
    }
    if is_macro_guide(rest) {
        return macro_guide(cx);
    }
    if super::vault::is_guide(rest, cx) {
        return super::vault::guide(cx);
    }
    search(rest, cx)
}

fn is_macro_guide(rest: &str) -> bool {
    matches!(
        flair_core::rank::fold_text(rest.trim()).as_str(),
        "macro" | "macros" | "script" | "scripts"
    )
}

const MACRO_ICON: BuiltinIcon = BuiltinIcon::Snippet(flair_core::snippets::SnippetIcon::Zap);

/// A row of the macro guide: `Enter` shows its details.
fn macro_row(id: &str, title: String, subtitle: String, icon: BuiltinIcon) -> Row {
    Row {
        item: item(
            format!("help:macro:{id}"),
            title,
            Some(subtitle),
            icon,
            Some(Action::Internal {
                command: format!("help:macro:{id}"),
            }),
        ),
        completion: None,
    }
}

/// The guide of the macros: the bases of the language, a row per function,
/// the key names, stopping a macro, the examples and the book of Rhai.
pub fn macro_guide(cx: &Context<'_>) -> Vec<Row> {
    use flair_core::macros::{catalog, guide};
    let lang = cx.i18n.lang();
    let category = |id: &str, text: String| format!("{} · {text}", cx.t(id));
    let mut rows: Vec<Row> = guide::BASICS
        .iter()
        .map(|b| {
            macro_row(
                &format!("basic:{}", b.id),
                cx.t(&format!("macro-guide-{}", b.id)),
                category(
                    "macro-guide-cat-language",
                    cx.t(&format!("macro-guide-{}-desc", b.id)),
                ),
                MACRO_ICON,
            )
        })
        .collect();
    rows.extend(catalog::FUNCTIONS.iter().map(|f| {
        macro_row(
            &format!("fn:{}", f.name),
            f.signatures().join(", "),
            category(
                "macro-guide-cat-function",
                cx.t(&format!("macro-fn-{}", f.name)),
            ),
            MACRO_ICON,
        )
    }));
    rows.push(macro_row(
        "keys",
        cx.t("macro-guide-keys"),
        cx.t("macro-guide-keys-desc"),
        BuiltinIcon::Keyboard,
    ));
    rows.push(macro_row(
        "stop",
        cx.t("macro-guide-stop"),
        cx.t("macro-guide-stop-desc"),
        BuiltinIcon::Keyboard,
    ));
    rows.extend(guide::EXAMPLES.iter().map(|e| {
        macro_row(
            &format!("example:{}", e.id),
            e.title(lang).to_owned(),
            category("macro-guide-cat-example", cx.t("macro-guide-copy")),
            MACRO_ICON,
        )
    }));
    rows.push(Row {
        item: item(
            "help:macro:rhai".into(),
            cx.t("macro-guide-rhai"),
            Some(cx.t("macro-guide-rhai-desc")),
            BuiltinIcon::Web,
            Some(Action::OpenUrl {
                url: guide::RHAI_BOOK.to_owned(),
            }),
        ),
        completion: None,
    });
    rows
}

/// One row per line of code; `Enter` copies the whole code.
fn code_rows(id: &str, code: &str) -> Vec<ResultItem> {
    code.lines()
        .enumerate()
        .map(|(n, line)| {
            item(
                format!("code:{id}:{n}"),
                if line.is_empty() {
                    " ".into()
                } else {
                    line.to_owned()
                },
                None,
                MACRO_ICON,
                Some(Action::CopyToClipboard {
                    text: code.to_owned(),
                }),
            )
        })
        .collect()
}

/// Details of a row of the macro guide.
fn macro_detail(id: &str, cx: &Context<'_>) -> Vec<ResultItem> {
    use flair_core::macros::{catalog, guide, keys};
    let lang = cx.i18n.lang();
    if let Some(name) = id.strip_prefix("basic:") {
        let Some(basic) = guide::basic(name) else {
            return Vec::new();
        };
        let mut rows = vec![info(
            cx.t(&format!("macro-guide-{name}")),
            Some(cx.t(&format!("macro-guide-{name}-desc"))),
        )];
        rows.extend(code_rows(id, basic.text(lang)));
        return rows;
    }
    if let Some(name) = id.strip_prefix("example:") {
        let Some(example) = guide::example(name) else {
            return Vec::new();
        };
        let mut rows = vec![info(
            example.title(lang).to_owned(),
            Some(cx.t("macro-guide-copy")),
        )];
        rows.extend(code_rows(id, example.text(lang)));
        return rows;
    }
    if let Some(name) = id.strip_prefix("fn:") {
        let Some(f) = catalog::get(name) else {
            return Vec::new();
        };
        let example = cx.t(&format!("macro-fn-{name}-example"));
        let mut rows = vec![info(
            f.signatures().join(", "),
            Some(cx.t(&format!("macro-fn-{name}"))),
        )];
        let mut example_row = item(
            format!("code:{id}"),
            example.clone(),
            Some(cx.t("macro-guide-copy")),
            MACRO_ICON,
            Some(Action::CopyToClipboard { text: example }),
        );
        example_row.subtitle = Some(cx.t("macro-guide-copy"));
        rows.push(example_row);
        return rows;
    }
    match id {
        "keys" => {
            let modifiers: Vec<&str> = keys::names()
                .take_while(|n| !keys::Named::ALL.iter().any(|k| k.name() == *n))
                .collect();
            let named: Vec<&str> = keys::Named::ALL.iter().map(|k| k.name()).collect();
            let punctuation: Vec<String> = keys::PUNCTUATION.iter().map(char::to_string).collect();
            vec![
                info(
                    cx.t("macro-guide-keys"),
                    Some(cx.t("macro-guide-keys-desc")),
                ),
                info(
                    cx.ta(
                        "macro-guide-keys-modifiers",
                        &[("list", &modifiers.join(", "))],
                    ),
                    None,
                ),
                info(
                    cx.ta("macro-guide-keys-named", &[("list", &named.join(", "))]),
                    None,
                ),
                info(
                    cx.ta(
                        "macro-guide-keys-chars",
                        &[("list", &punctuation.join(" "))],
                    ),
                    None,
                ),
                info(cx.t("macro-guide-keys-function"), None),
            ]
        }
        "stop" => [
            "macro-guide-stop-key",
            "macro-guide-stop-hotkey",
            "macro-guide-stop-script",
            "macro-guide-stop-wayland",
        ]
        .into_iter()
        .map(|id| info(cx.t(id), None))
        .collect(),
        _ => Vec::new(),
    }
}

fn is_guide(rest: &str) -> bool {
    matches!(
        flair_core::rank::fold_text(rest.trim()).as_str(),
        "snippet" | "snippets" | "placeholder" | "placeholders"
    )
}

/// The guide of the placeholders: one row per placeholder, then the
/// modifiers; `Enter` gives the details.
pub fn guide(cx: &Context<'_>) -> Vec<Row> {
    let row = |id: String, title: String, subtitle: String| Row {
        item: item(
            format!("help:{id}"),
            title,
            Some(subtitle),
            BuiltinIcon::Snippet(flair_core::snippets::SnippetIcon::default()),
            Some(Action::Internal {
                command: format!("help:{id}"),
            }),
        ),
        completion: None,
    };
    let mut rows: Vec<Row> = PLACEHOLDERS
        .iter()
        .map(|e| {
            row(
                format!("placeholder:{}", e.name),
                e.base(),
                cx.t(&format!("placeholder-{}", e.name)),
            )
        })
        .collect();
    rows.push(row(
        "placeholder:modifiers".into(),
        cx.t("placeholder-modifiers"),
        MODIFIERS.join(", "),
    ));
    if flair_platform::window::is_wayland_session() {
        rows.push(Row {
            item: info(
                cx.t("snippet-guide-wayland"),
                Some(cx.t("snippet-guide-wayland-desc")),
            ),
            completion: None,
        });
    }
    rows
}

/// Details of a placeholder: what it gives, its syntax, options and an
/// example evaluated now.
fn placeholder_detail(name: &str, cx: &Context<'_>) -> Vec<ResultItem> {
    if name == "modifiers" {
        let mut rows = vec![info(
            cx.t("placeholder-modifiers"),
            Some(cx.t("placeholder-modifiers-help")),
        )];
        rows.extend(MODIFIERS.iter().map(|m| {
            info(
                format!("| {m}"),
                Some(cx.t(&format!("placeholder-modifier-{m}"))),
            )
        }));
        return rows;
    }
    let Some(entry) = flair_core::snippets::catalog::get(name) else {
        return Vec::new();
    };
    let mut rows = vec![info(
        entry.base(),
        Some(cx.t(&format!("placeholder-{name}"))),
    )];
    rows.push(info(cx.t(&format!("placeholder-{name}-help")), None));
    let mut syntax = info(cx.ta("help-syntax", &[("forms", entry.form)]), None);
    syntax.actions = vec![Action::CopyToClipboard {
        text: entry.form.to_owned(),
    }];
    rows.push(syntax);
    if !entry.options.is_empty() {
        let options: Vec<&str> = entry.options.iter().map(|o| o.name).collect();
        rows.push(info(
            cx.ta(
                "help-placeholder-options",
                &[("options", &options.join(", "))],
            ),
            None,
        ));
    }
    let example = cx.t(&format!("placeholder-{name}-example"));
    let value = cx
        .example
        .map(|f| f(name))
        .unwrap_or_else(|| example.clone());
    let mut example_row = info(
        cx.ta(
            "help-placeholder-example",
            &[("example", &example), ("value", &value)],
        ),
        None,
    );
    example_row.actions = vec![Action::CopyToClipboard { text: example }];
    rows.push(example_row);
    rows.push(info(
        cx.ta(
            "help-placeholder-modifiers",
            &[("list", &MODIFIERS.join(", "))],
        ),
        None,
    ));
    rows
}

/// Commands and settings matching a word (fuzzy, both languages).
pub fn search(text: &str, cx: &Context<'_>) -> Vec<Row> {
    let prepared = Prepared::new(text);
    let mut ranker = Ranker::new();
    let mut scored: Vec<(f32, Row)> = available(cx)
        .filter_map(|c| {
            let mut texts: Vec<String> = cx
                .words
                .all_forms(c.id)
                .iter()
                .map(|f| (*f).to_owned())
                .collect();
            texts.push(cx.t(&format!("cmd-{}", c.id)));
            texts.push(cx.t(&format!("cmd-{}-desc", c.id)));
            let score = texts
                .iter()
                .filter_map(|t| ranker.match_text(&prepared, t).map(|m| m.score))
                .fold(None, |acc: Option<f32>, s| {
                    Some(acc.map_or(s, |a| a.max(s)))
                })?;
            Some((score, help_row(c, cx)))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Row> = scored.into_iter().map(|(_, r)| r).collect();
    // Settings too: `> help transparence` also finds `theme.opacity`.
    let settings = super::settings::config(text, cx);
    out.extend(
        settings
            .into_iter()
            .filter(|r| r.item.id.starts_with("setting:"))
            .take(5),
    );
    out
}

/// Details of a command: syntax, example, description.
pub fn detail(id: &str, cx: &Context<'_>) -> Vec<ResultItem> {
    if let Some(name) = id.strip_prefix("placeholder:") {
        return placeholder_detail(name, cx);
    }
    if let Some(rest) = id.strip_prefix("macro:") {
        return macro_detail(rest, cx);
    }
    let Some(c) = super::find(id) else {
        return Vec::new();
    };
    let forms: Vec<String> = cx
        .words
        .all_forms(id)
        .iter()
        .map(|f| format!("> {f}"))
        .collect();
    let mut rows = vec![info(
        cx.t(&format!("cmd-{id}")),
        Some(cx.t(&format!("cmd-{id}-desc"))),
    )];
    rows.push(info(
        cx.ta("help-syntax", &[("forms", &forms.join(" | "))]),
        Some(category(c, cx)),
    ));
    let mut example_row = info(cx.ta("help-example", &[("example", &example(c, cx))]), None);
    example_row.actions = vec![super::fill(&example(c, cx))];
    rows.push(example_row);
    rows
}

#[cfg(test)]
mod tests {
    use super::super::rows as command_rows;
    use super::super::tests::with;
    use super::*;
    use flair_core::i18n::Lang;

    #[test]
    fn lists_every_command_by_category() {
        with(&["fr", "en"], Lang::Fr, |cx| {
            let all = rows("", cx);
            let available = CATALOG.iter().filter(|c| cx.available(c)).count();
            assert_eq!(all.len(), available);
            assert!(
                all[0]
                    .item
                    .subtitle
                    .as_deref()
                    .is_some_and(|s| s.starts_with("Réglages"))
            );
            assert!(all.iter().any(|r| r.item.title == "> transparence 0.9"));
        });
        with(&["fr", "en"], Lang::En, |cx| {
            assert!(rows("", cx).iter().any(|r| r.item.title == "> opacity 0.9"));
        });
    }

    #[test]
    fn filters_and_details() {
        with(&["fr", "en"], Lang::Fr, |cx| {
            let files = rows("fich", cx);
            assert!(
                files[0].item.id == "help:files" || files[0].item.id == "help:reindex",
                "{:?}",
                files[0].item.id
            );
            let opacity = rows("transparence", cx);
            assert!(opacity.iter().any(|r| r.item.id == "help:opacity"));
            assert!(opacity.iter().any(|r| r.item.id == "setting:theme.opacity"));
            let d = detail("lock", cx);
            assert_eq!(d[0].title, "Verrouiller la session");
            assert!(d[1].title.contains("> verrouiller") && d[1].title.contains("> lock"));
            // Unknown words fall back to the help search.
            assert!(!command_rows("transparenc", cx).is_empty());
        });
    }

    #[test]
    fn the_guide_lists_every_placeholder_and_details_them() {
        with(&["fr", "en"], Lang::Fr, |cx| {
            let guide = rows("snippets", cx);
            let wayland = usize::from(flair_platform::window::is_wayland_session());
            assert_eq!(guide.len(), PLACEHOLDERS.len() + 1 + wayland);
            assert_eq!(guide[1].item.title, "{date}");
            assert_eq!(guide[1].item.subtitle.as_deref(), Some("La date du jour"));
            let date = detail("placeholder:date", cx);
            assert!(date.iter().any(|r| r.title.contains("yyyy-MM-dd")));
            assert!(
                date.iter()
                    .any(|r| r.title.starts_with("Exemple : {date offset=+1d}"))
            );
            assert!(detail("placeholder:modifiers", cx).len() > MODIFIERS.len());
        });
    }

    #[test]
    fn the_macro_guide_covers_the_language_the_functions_and_examples() {
        use flair_core::macros::{catalog, guide};
        with(&["fr", "en"], Lang::Fr, |cx| {
            let rows = rows("macros", cx);
            assert_eq!(
                rows.len(),
                guide::BASICS.len() + catalog::FUNCTIONS.len() + 2 + guide::EXAMPLES.len() + 1
            );
            assert_eq!(rows[0].item.title, "Variables");
            assert!(
                rows.iter()
                    .any(|r| r.item.title == "key(combo), key(combo, n)")
            );
            assert!(
                rows.iter()
                    .any(|r| r.item.title == "Salutation selon l'heure, puis la signature")
            );
            // Every row has details.
            for row in &rows[..rows.len() - 1] {
                let id = row.item.id.strip_prefix("help:").expect("help row");
                assert!(!detail(id, cx).is_empty(), "{id}");
            }
            let example = detail("macro:example:spotify", cx);
            assert_eq!(example[2].title, "if !focus(\"Spotify\") {");
            assert!(matches!(
                &example[2].actions[0],
                Action::CopyToClipboard { text } if text.ends_with("key(\"media_play_pause\");")
            ));
            let keys = detail("macro:keys", cx);
            assert!(keys.iter().any(|r| r.title.contains("media_play_pause")));
            assert!(keys[1].title.starts_with("Modificateurs : ctrl, alt"));
            let strings = detail("macro:basic:strings", cx);
            assert!(
                strings[0]
                    .subtitle
                    .as_deref()
                    .is_some_and(|s| s.contains("${…}"))
            );
        });
        with(&["fr", "en"], Lang::En, |cx| {
            let rows = rows("macros", cx);
            assert!(rows.iter().any(|r| r.item.title == "Key names"));
        });
    }
}
