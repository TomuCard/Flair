//! `> macros`: every macro, pinned ones first, then by use, then by name.
//! What follows filters (`> macros ticket`, `> macros #travail`); `Tab` on a
//! `#ta` being typed completes the tag.

use super::snippets::tag_completion;
use flair_core::result::BuiltinIcon;
use flair_core::snippets::SnippetIcon;

use super::{Context, Row, info, row};

/// `> macros` and what follows.
pub fn rows(rest: &str, cx: &Context<'_>) -> Vec<Row> {
    if cx.words.is_argument(rest, "allow") {
        return vec![allow(cx)];
    }
    let Some(macros) = cx.macros else {
        return Vec::new();
    };
    let typed = cx.typed("macros").unwrap_or_default();
    // « Créer une macro »: first with nothing typed, alone after `nouvelle`.
    let create = || Row {
        item: row(
            "macro:new",
            cx.t("macro-new"),
            Some(cx.t("macro-new-desc")),
            BuiltinIcon::Snippet(SnippetIcon::Zap),
        ),
        completion: Some(format!(
            "{typed} {}",
            cx.words
                .argument_shown("new_feminine")
                .or_else(|| cx.words.argument_shown("new"))
                .unwrap_or_default()
        )),
    };
    if cx.words.is_argument(rest, "new") {
        return vec![create()];
    }
    let items = macros.list(rest);
    if rest.trim().is_empty() {
        let mut out = vec![create()];
        out.extend(items.into_iter().map(|item| Row {
            item,
            completion: None,
        }));
        return out;
    }
    if items.is_empty() {
        return vec![Row {
            item: info(cx.t("macros-no-match"), None),
            completion: None,
        }];
    }
    let completion = tag_completion(rest, &macros.tags()).map(|rest| format!("{typed} {rest}"));
    items
        .into_iter()
        .map(|item| Row {
            item,
            completion: completion.clone(),
        })
        .collect()
}

/// `> macros autoriser`: Wayland asks again for the keyboard; elsewhere a
/// line says there is nothing to allow.
fn allow(cx: &Context<'_>) -> Row {
    let item = if flair_platform::input::uses_portal() {
        row(
            "macro:allow",
            cx.t("macro-allow"),
            Some(cx.t("macro-allow-desc")),
            BuiltinIcon::Snippet(SnippetIcon::Zap),
        )
    } else {
        info(cx.t("macro-allow-nothing"), None)
    };
    Row {
        item,
        completion: None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::with;
    use flair_core::i18n::Lang;

    #[test]
    fn allow_asks_again_on_wayland_only() {
        for (text, lang) in [("macros autoriser", Lang::Fr), ("macros allow", Lang::En)] {
            with(&["fr", "en"], lang, |cx| {
                let rows = super::rows(text.trim_start_matches("macros "), cx);
                assert_eq!(rows.len(), 1, "{text}");
                let item = &rows[0].item;
                if flair_platform::input::uses_portal() {
                    assert_eq!(item.id, "cmd:macro:allow");
                } else {
                    assert_eq!(item.title, cx.t("macro-allow-nothing"));
                    assert!(item.actions.is_empty());
                }
            });
        }
    }
}
