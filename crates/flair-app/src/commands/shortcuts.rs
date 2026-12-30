//! `> raccourcis` / `> shortcuts`: every keyboard shortcut and search prefix,
//! by group, in the interface language. `> raccourcis fav` filters. The keys
//! and descriptions are the i18n messages `keys-<id>` and `keys-<id>-desc`;
//! the global shortcut and the web keywords come from the configuration.

use flair_core::rank::{Prepared, Ranker};
use flair_core::result::BuiltinIcon;

use super::{Context, Row, fill, item};

/// Where a shortcut works, in list order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Anywhere,
    List,
    Favorites,
    Snippets,
    Macros,
    Vault,
    Prefixes,
}

impl Group {
    fn label_id(self) -> &'static str {
        match self {
            Self::Anywhere => "keys-group-anywhere",
            Self::List => "keys-group-list",
            Self::Favorites => "keys-group-favorites",
            Self::Snippets => "keys-group-snippets",
            Self::Macros => "keys-group-macros",
            Self::Vault => "keys-group-vault",
            Self::Prefixes => "keys-group-prefixes",
        }
    }
}

/// Every shortcut, in list order.
const SHORTCUTS: &[(&str, Group)] = &[
    ("show", Group::Anywhere),
    ("move", Group::List),
    ("open", Group::List),
    ("secondary", Group::List),
    ("raw", Group::List),
    ("nth", Group::List),
    ("complete", Group::List),
    ("copy", Group::List),
    ("favorite", Group::List),
    ("escape", Group::List),
    ("fav-open", Group::Favorites),
    ("fav-choose", Group::Favorites),
    ("fav-reorder", Group::Favorites),
    ("fav-launch", Group::Favorites),
    ("fav-nth", Group::Favorites),
    ("fav-remove", Group::Favorites),
    ("fav-close", Group::Favorites),
    ("snippet-use", Group::Snippets),
    ("snippet-other", Group::Snippets),
    ("snippet-plain", Group::Snippets),
    ("snippet-pin", Group::Snippets),
    ("snippet-delete", Group::Snippets),
    ("snippet-tag", Group::Snippets),
    ("snippet-edit", Group::Snippets),
    ("snippet-duplicate", Group::Snippets),
    ("snippet-save", Group::Snippets),
    ("snippet-format", Group::Snippets),
    ("snippet-link", Group::Snippets),
    ("snippet-clear", Group::Snippets),
    ("snippet-undo", Group::Snippets),
    ("macro-run", Group::Macros),
    ("macro-edit", Group::Macros),
    ("macro-duplicate", Group::Macros),
    ("macro-delete", Group::Macros),
    ("macro-pin", Group::Macros),
    ("macro-stop", Group::Macros),
    ("macro-complete", Group::Macros),
    ("macro-record", Group::Macros),
    ("macro-app", Group::Macros),
    ("macro-comment", Group::Macros),
    ("macro-problem", Group::Macros),
    ("macro-try", Group::Macros),
    ("macro-console", Group::Macros),
    ("macro-save", Group::Macros),
    ("macro-guide", Group::Macros),
    ("vault-use", Group::Vault),
    ("vault-user", Group::Vault),
    ("vault-site", Group::Vault),
    ("vault-type", Group::Vault),
    ("vault-type-password", Group::Vault),
    ("vault-copy", Group::Vault),
    ("vault-edit", Group::Vault),
    ("vault-duplicate", Group::Vault),
    ("vault-delete", Group::Vault),
    ("prefix-command", Group::Prefixes),
    ("prefix-calc", Group::Prefixes),
    ("prefix-web", Group::Prefixes),
    ("prefix-files", Group::Prefixes),
    ("prefix-vault", Group::Prefixes),
    ("prefix-engines", Group::Prefixes),
];

/// The keys of a shortcut: the configured ones for the global shortcut and
/// the web keywords, the translated ones otherwise.
fn keys(id: &str, cx: &Context<'_>) -> Option<String> {
    match id {
        "show" => Some(cx.config.hotkey.clone()),
        "macro-stop" => Some(cx.config.macros.stop_key.clone()),
        "prefix-engines" => {
            let keywords: Vec<&str> = cx.config.web.iter().map(|e| e.keyword.as_str()).collect();
            (!keywords.is_empty()).then(|| keywords.join(" · "))
        }
        _ => Some(cx.t(&format!("keys-{id}"))),
    }
}

fn shortcut_row(id: &str, group: Group, cx: &Context<'_>) -> Option<Row> {
    let keys = keys(id, cx)?;
    // The global shortcut can be changed from its row: `> raccourci `.
    let action = (id == "show")
        .then(|| cx.typed("hotkey"))
        .flatten()
        .map(|typed| fill(&format!("{typed} ")));
    Some(Row {
        item: item(
            format!("keys:{id}"),
            keys,
            Some(format!(
                "{} · {}",
                cx.t(group.label_id()),
                cx.t(&format!("keys-{id}-desc"))
            )),
            BuiltinIcon::Keyboard,
            action,
        ),
        completion: None,
    })
}

/// `> raccourcis` and `> raccourcis <word>`.
pub fn rows(rest: &str, cx: &Context<'_>) -> Vec<Row> {
    let all = SHORTCUTS
        .iter()
        .filter_map(|(id, group)| shortcut_row(id, *group, cx));
    let rest = rest.trim();
    if rest.is_empty() {
        return all.collect();
    }
    // Keys, description and group are searched (`fav`, `ctrl`, `entrée`).
    let prepared = Prepared::new(rest);
    let mut ranker = Ranker::new();
    let mut scored: Vec<(f32, Row)> = all
        .filter_map(|row| {
            let subtitle = row.item.subtitle.clone().unwrap_or_default();
            let score = [row.item.title.as_str(), subtitle.as_str()]
                .into_iter()
                .filter_map(|t| ranker.match_text(&prepared, t).map(|m| m.score))
                .reduce(f32::max)?;
            Some((score, row))
        })
        .collect();
    // Stable: equal scores keep the list order.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.into_iter().map(|(_, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::super::rows as command_rows;
    use super::super::tests::with;
    use super::*;
    use flair_core::i18n::Lang;

    #[test]
    fn lists_every_shortcut_translated() {
        for ui in [Lang::Fr, Lang::En] {
            with(&["fr", "en"], ui, |cx| {
                let all = rows("", cx);
                assert_eq!(all.len(), SHORTCUTS.len());
                for row in &all {
                    let id = row.item.id.trim_start_matches("keys:");
                    // A missing message would show its id.
                    assert!(!row.item.title.starts_with("keys-"), "{id}");
                    let subtitle = row.item.subtitle.as_deref().unwrap_or_default();
                    assert!(!subtitle.contains("keys-"), "{id}: {subtitle}");
                }
            });
        }
    }

    #[test]
    fn global_shortcut_and_keywords_come_from_the_config() {
        with(&["fr", "en"], Lang::Fr, |cx| {
            let all = rows("", cx);
            assert_eq!(all[0].item.title, cx.config.hotkey);
            // Enter writes the command that changes it.
            assert!(all[0].item.primary_action().is_some());
            let engines = all
                .iter()
                .find(|r| r.item.id == "keys:prefix-engines")
                .expect("engines");
            assert!(
                engines.item.title.starts_with("g · ddg"),
                "{}",
                engines.item.title
            );
        });
    }

    #[test]
    fn typed_in_both_languages_and_filtered() {
        with(&["fr", "en"], Lang::Fr, |cx| {
            for typed in ["raccourcis", "shortcuts", "touches", "keys"] {
                assert_eq!(command_rows(typed, cx).len(), SHORTCUTS.len(), "> {typed}");
            }
            // `> raccourci` (singular) still changes the global shortcut; the
            // list is offered under it.
            let ids: Vec<String> = command_rows("raccourci", cx)
                .into_iter()
                .map(|r| r.item.id)
                .collect();
            assert!(ids[0].ends_with("hotkey"), "{ids:?}");
            assert!(ids.iter().any(|id| id == "cmd:shortcuts"), "{ids:?}");
            let favorites = rows("favoris", cx);
            assert!(!favorites.is_empty());
            assert!(
                favorites
                    .iter()
                    .take(7)
                    .all(|r| r.item.id.starts_with("keys:fav")),
                "{:?}",
                favorites.iter().map(|r| &r.item.id).collect::<Vec<_>>()
            );
        });
    }
}
