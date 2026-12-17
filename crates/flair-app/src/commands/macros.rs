//! `> macros`: every macro, pinned ones first, then by use, then by name.
//! What follows filters (`> macros ticket`, `> macros #travail`); `Tab` on a
//! `#ta` being typed completes the tag.

use super::snippets::tag_completion;
use super::{Context, Row, info};

/// `> macros` and what follows.
pub fn rows(rest: &str, cx: &Context<'_>) -> Vec<Row> {
    let Some(macros) = cx.macros else {
        return Vec::new();
    };
    let items = macros.list(rest);
    if items.is_empty() {
        let item = if rest.trim().is_empty() {
            info(cx.t("macros-none"), Some(cx.t("macros-none-desc")))
        } else {
            info(cx.t("macros-no-match"), None)
        };
        return vec![Row {
            item,
            completion: None,
        }];
    }
    let typed = cx.typed("macros").unwrap_or_default();
    let completion = tag_completion(rest, &macros.tags()).map(|rest| format!("{typed} {rest}"));
    items
        .into_iter()
        .map(|item| Row {
            item,
            completion: completion.clone(),
        })
        .collect()
}
