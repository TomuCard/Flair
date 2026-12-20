//! `macros.json` in the data folder, next to `snippets.json` and with the
//! same rules ([`json_store`]). A macro whose script does not compile is
//! kept: its row says it.

use std::path::Path;

use super::{Macro, Taken};
use crate::json_store::{self, JsonStore, MergeSummary, ParseError, Parsed};

/// File name in the data folder (and `data/` of `.flair` files).
pub const FILE_NAME: &str = "macros.json";

/// The user's macros, read from `macros.json` at the first use.
pub type MacroStore = JsonStore<Macro>;

/// Reads a macros file, leniently (see [`json_store::parse`]).
pub fn parse(text: &str) -> Result<Parsed<Macro>, ParseError> {
    json_store::parse(text)
}

/// The file contents for these macros.
pub fn serialize(macros: &[Macro]) -> String {
    json_store::serialize(macros)
}

/// What [`merge`] did with imported macros.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Merged {
    pub summary: MergeSummary,
    /// Shortcut of Flair, of another macro or stopping the macros: added
    /// without it.
    pub hotkeys_dropped: usize,
}

/// The macros of `incoming` to add to `existing`, with the rules of the
/// snippets ([`json_store::merge`]); a keyword or a shortcut already taken
/// is dropped.
pub fn merge(existing: &[Macro], incoming: Vec<Macro>, taken: &Taken<'_>) -> (Vec<Macro>, Merged) {
    let mut hotkeys_dropped = 0;
    let (added, summary) = json_store::merge(existing, incoming, |item, all, summary| {
        if let Some(hotkey) = &item.hotkey {
            let used = all.iter().any(|m| m.hotkey.as_ref() == Some(hotkey));
            if used || taken.flair.as_ref() == Some(hotkey) || taken.stop.as_ref() == Some(hotkey) {
                item.hotkey = None;
                hotkeys_dropped += 1;
            }
        }
        if let Some(keyword) = &item.keyword
            && taken.snippet_with(keyword).is_some()
        {
            item.keyword = None;
            summary.keywords_dropped += 1;
        }
    });
    (
        added,
        Merged {
            summary,
            hotkeys_dropped,
        },
    )
}

/// Reads a macros file from disk, `None` when it is missing or unreadable.
pub fn read_file(file: &Path) -> Option<Parsed<Macro>> {
    parse(&std::fs::read_to_string(file).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::hotkey::Hotkey;
    use crate::snippets::{Snippet, SnippetIcon};

    fn hotkey(text: &str) -> Option<Hotkey> {
        Some(Hotkey::parse(text).expect("valid"))
    }

    #[test]
    fn hand_written_files_are_read_leniently() {
        let parsed = parse(
            r#"{"format": 1, "macros": [
                {"name": "Ticket", "script": "key(\"tab\");", "hotkey": "ctrl+alt+t"},
                {"name": "Cassée", "script": "key(", "icon": "unicorn"},
                {"name": "ticket", "script": "x"},
                {"name": "Vide", "script": " "},
                {"name": "Raccourci", "script": "x", "hotkey": "T"},
                {"name": "Pris", "script": "x", "hotkey": "Ctrl+Alt+T"},
                {"name": "Rien", "script": "x", "hotkey": "", "icon": "mail"},
                42
            ]}"#,
        )
        .expect("readable");
        let names: Vec<&str> = parsed.items.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Ticket", "Cassée", "Rien"]);
        assert_eq!(parsed.skipped, 5);
        assert_eq!(parsed.items[0].hotkey, hotkey("Ctrl+Alt+T"));
        assert_eq!(parsed.items[0].icon, SnippetIcon::Zap);
        assert_eq!(parsed.items[1].icon, SnippetIcon::Zap);
        assert_eq!(parsed.items[2].icon, SnippetIcon::Mail);
        assert!(uuid::Uuid::parse_str(&parsed.items[0].id).is_ok());
        assert!(parsed.items[0].created > 0);
    }

    #[test]
    fn write_then_read_gives_the_same_macros() {
        let macros = vec![
            Macro {
                keyword: Some("!ticket".into()),
                hotkey: hotkey("ctrl+alt+t"),
                tags: vec!["travail".into()],
                ..Macro::new("Nouveau ticket", "// Ouvre\nkey(\"ctrl+t\");")
            },
            Macro::new("Simple", "key(\"tab\");"),
        ];
        let text = serialize(&macros);
        assert!(text.contains("\"hotkey\": \"Ctrl+Alt+T\""), "{text}");
        // Omitted when empty.
        assert_eq!(text.matches("\"hotkey\"").count(), 1);
        assert_eq!(text.matches("\"keyword\"").count(), 1);
        assert_eq!(parse(&text).expect("readable").items, macros);
    }

    #[test]
    fn the_store_keeps_a_newer_file_aside_and_undoes_a_deletion() {
        let dir = std::env::temp_dir().join(format!("flair-macros-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("folder");
        let file = dir.join(FILE_NAME);
        let newer = r#"{"format": 2, "macros": [{"name": "A", "script": "x"}]}"#;
        std::fs::write(&file, newer).expect("file");
        let mut store = MacroStore::new(file.clone());
        let id = store.items()[0].id.clone();
        assert!(store.remove(&id).is_some());
        assert_eq!(
            std::fs::read_to_string(dir.join("macros.json.newer"))
                .ok()
                .as_deref(),
            Some(newer)
        );
        assert_eq!(read_file(&file).map(|p| p.items.len()), Some(0));
        assert_eq!(store.undo_remove(), Some(id));
        assert_eq!(read_file(&file).map(|p| p.items.len()), Some(1));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn imports_drop_what_is_taken() {
        let existing = vec![Macro {
            keyword: Some("!ticket".into()),
            hotkey: hotkey("Ctrl+Alt+T"),
            ..Macro::new("Ticket", "key(\"a\");")
        }];
        let snippets = [Snippet {
            keyword: Some(";sig".into()),
            ..Snippet::new("Signature", "x")
        }];
        let taken = Taken {
            snippets: &snippets,
            flair: hotkey("Alt+Space"),
            stop: None,
        };
        let named = |name: &str, script: &str, keyword: Option<&str>, key: Option<&str>| Macro {
            keyword: keyword.map(str::to_owned),
            hotkey: key.and_then(hotkey),
            ..Macro::new(name, script)
        };
        let incoming = vec![
            named("ticket", "key(\"a\");", None, None),
            named("Ticket", "key(\"b\");", Some("!TICKET"), Some("Ctrl+Alt+T")),
            named("Mail", "x", Some(";sig"), Some("Alt+Space")),
            named("Neuf", "x", Some("!neuf"), Some("Ctrl+Alt+N")),
            named("Encore", "x", None, Some("Ctrl+Alt+N")),
        ];
        let (added, merged) = merge(&existing, incoming, &taken);
        let shown: Vec<(&str, Option<&str>, Option<String>)> = added
            .iter()
            .map(|m| {
                let hotkey = m.hotkey.as_ref().map(ToString::to_string);
                (m.name.as_str(), m.keyword.as_deref(), hotkey)
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("Ticket (2)", None, None),
                ("Mail", None, None),
                ("Neuf", Some("!neuf"), Some("Ctrl+Alt+N".into())),
                ("Encore", None, None),
            ]
        );
        assert_eq!(merged.hotkeys_dropped, 3);
        assert_eq!(merged.summary.identical, 1);
        assert_eq!(merged.summary.keywords_dropped, 2);
    }
}
