//! `> snippets`: every snippet, pinned ones first, then by use, then by
//! name. What follows filters (`> snippets adr`, `> snippets #travail`);
//! `Tab` on a `#ta` being typed completes the tag.

use flair_core::ResultItem;
use flair_core::i18n::I18n;
use flair_core::result::BuiltinIcon;
use flair_core::snippets::SnippetIcon;

use super::{Context, Row, info, row};

/// `> snippets` and what follows.
pub fn rows(rest: &str, cx: &Context<'_>) -> Vec<Row> {
    let Some(snippets) = cx.snippets else {
        return Vec::new();
    };
    let typed = cx.typed("snippets").unwrap_or_default();
    // « Créer un snippet »: first with nothing typed, alone after `nouveau`.
    let create = || Row {
        item: row(
            "snippet:new",
            cx.t("snippet-new"),
            Some(cx.t("snippet-new-desc")),
            BuiltinIcon::Snippet(SnippetIcon::default()),
        ),
        completion: Some(format!(
            "{typed} {}",
            cx.words.argument_shown("new").unwrap_or_default()
        )),
    };
    if cx.words.is_argument(rest, "new") {
        return vec![create()];
    }
    if let Some(("expansion", value)) = cx.words.argument(rest) {
        if !flair_platform::expansion::is_supported() {
            return vec![Row {
                item: expansion_unavailable(cx.i18n),
                completion: None,
            }];
        }
        let word = cx.words.argument_shown("expansion").unwrap_or_default();
        let prefix = format!("{typed} {word}");
        return super::settings::setting_values("snippets.expansion", &prefix, &value, cx);
    }
    let items = snippets.list(rest);
    if rest.trim().is_empty() {
        let mut out = vec![create()];
        out.extend(items.into_iter().map(|item| Row {
            item,
            completion: None,
        }));
        return out;
    }
    if items.is_empty() {
        let id = if rest.trim().is_empty() {
            "snippets-none"
        } else {
            "snippets-no-match"
        };
        return vec![Row {
            item: info(cx.t(id), None),
            completion: None,
        }];
    }
    let completion = tag_completion(rest, &snippets.tags()).map(|rest| format!("{typed} {rest}"));
    items
        .into_iter()
        .map(|item| Row {
            item,
            completion: completion.clone(),
        })
        .collect()
}

/// Wayland: why keywords cannot be expanded.
pub fn expansion_unavailable(i18n: &I18n) -> ResultItem {
    info(
        i18n.t("snippet-expansion-wayland"),
        Some(i18n.t("snippet-expansion-wayland-desc")),
    )
}

/// `adr #tr` → `adr #travail ` when a tag begins with `tr` (case ignored).
pub(super) fn tag_completion(rest: &str, tags: &[String]) -> Option<String> {
    if rest.ends_with(char::is_whitespace) {
        return None;
    }
    let (before, last) = rest.rsplit_once(char::is_whitespace).unwrap_or(("", rest));
    let begun = last.strip_prefix('#')?.to_lowercase();
    let tag = tags.iter().find(|t| t.to_lowercase().starts_with(&begun))?;
    let before = before.trim_end();
    Some(if before.is_empty() {
        format!("#{tag} ")
    } else {
        format!("{before} #{tag} ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_complete_on_the_last_word() {
        let tags = ["travail".to_owned(), "Perso".to_owned()];
        assert_eq!(tag_completion("#tr", &tags).as_deref(), Some("#travail "));
        assert_eq!(
            tag_completion("adr #pe", &tags).as_deref(),
            Some("adr #Perso ")
        );
        assert_eq!(tag_completion("#", &tags).as_deref(), Some("#travail "));
        assert_eq!(tag_completion("#xy", &tags), None);
        assert_eq!(tag_completion("adr", &tags), None);
        assert_eq!(tag_completion("#tr ", &tags), None);
    }

    #[test]
    fn expansion_is_a_shortcut_to_its_setting() {
        use crate::commands::tests::actions;
        // `with` gives no snippets: the command then lists nothing.
        assert!(actions("snippets expansion on").is_empty());
        let found = crate::commands::tests::with(&["fr", "en"], flair_core::i18n::Lang::Fr, |cx| {
            assert_eq!(
                cx.words.argument("expansion activer"),
                Some(("expansion", "activer".to_owned()))
            );
            super::super::settings::setting_values(
                "snippets.expansion",
                "> snippets expansion",
                "on",
                cx,
            )
        });
        assert_eq!(found.len(), 1);
        assert!(found[0].item.id.starts_with("set:snippets.expansion:true"));
    }
}
