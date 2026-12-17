//! `snippets.json` in the data folder: a [`JsonStore`] of snippets, whose
//! citations follow when a snippet is renamed.
//!
//! ```json
//! { "format": 1, "snippets": [ { "id": "…", "name": "Adresse pro", … } ] }
//! ```

use std::path::{Path, PathBuf};

use crate::json_store::{self, JsonStore};
pub use crate::json_store::{FORMAT, MergeSummary, ParseError};

use super::editing::rename_references;
use super::{Invalid, Snippet};

/// File name in the data folder (and `data/` of `.flair` files).
pub const FILE_NAME: &str = "snippets.json";

/// A snippets file, read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    /// The valid snippets, in the file order.
    pub snippets: Vec<Snippet>,
    /// Invalid snippets left out (logged by id).
    pub skipped: usize,
    /// Written by a more recent format: read as well as possible, never
    /// overwritten.
    pub newer: bool,
}

/// Reads a snippets file, leniently (see [`json_store::parse`]).
pub fn parse(text: &str) -> Result<Parsed, ParseError> {
    json_store::parse(text).map(|p| Parsed {
        snippets: p.items,
        skipped: p.skipped,
        newer: p.newer,
    })
}

/// The file contents for these snippets.
pub fn serialize(snippets: &[Snippet]) -> String {
    json_store::serialize(snippets)
}

/// The snippets of `incoming` to add to `existing` (see
/// [`json_store::merge`]).
pub fn merge(existing: &[Snippet], incoming: Vec<Snippet>) -> (Vec<Snippet>, MergeSummary) {
    json_store::merge(existing, incoming, |_, _, _| {})
}

/// The user's snippets, read from `snippets.json` at the first use.
#[derive(Debug, Default)]
pub struct SnippetStore(JsonStore<Snippet>);

impl std::ops::Deref for SnippetStore {
    type Target = JsonStore<Snippet>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SnippetStore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl SnippetStore {
    /// Snippets of `file`, read at the first use.
    pub fn new(file: PathBuf) -> Self {
        Self(JsonStore::new(file))
    }

    /// In memory only (tests, benchmarks).
    pub fn in_memory(snippets: Vec<Snippet>) -> Self {
        Self(JsonStore::in_memory(snippets))
    }

    pub fn snippets(&mut self) -> &[Snippet] {
        self.0.items()
    }

    /// Replaces the snippet with the same id; `updated` becomes now. When
    /// its name changes, the `{snippet name="…"}` of the other snippets
    /// citing it follow, in the same write. The number of those, `None`
    /// when no snippet has this id (deleted meanwhile).
    pub fn update(&mut self, snippet: Snippet) -> Result<Option<usize>, Invalid> {
        self.0.update(snippet, |old, new, others| {
            if old.name == new.name {
                return 0;
            }
            let mut cited = 0;
            for other in others {
                if let Some(text) = rename_references(&other.text, &old.name, &new.name) {
                    other.text = text;
                    other.updated = new.updated;
                    cited += 1;
                }
            }
            cited
        })
    }
}

/// Reads a snippets file from disk, `None` when it is missing or unreadable.
pub fn read_file(file: &Path) -> Option<Parsed> {
    parse(&std::fs::read_to_string(file).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("flair-snippets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn named(name: &str, text: &str, keyword: Option<&str>) -> Snippet {
        Snippet {
            keyword: keyword.map(str::to_owned),
            ..Snippet::new(name, text)
        }
    }

    #[test]
    fn hand_written_files_are_read_leniently() {
        let parsed = parse(
            r#"{"format": 1, "snippets": [
                {"name": "Adresse pro", "text": "**Jeanne**", "keyword": ";adr", "icon": "map-pin"},
                {"name": "", "text": "sans nom"},
                {"name": "adresse PRO", "text": "doublon"},
                {"name": "Autre", "text": "x", "keyword": ";a"},
                {"name": "Tags", "text": "x", "tags": ["perso", "Perso"], "icon": "unicorn"},
                42
            ]}"#,
        )
        .expect("readable");
        let names: Vec<&str> = parsed.snippets.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Adresse pro", "Tags"]);
        assert_eq!(parsed.skipped, 4);
        assert!(!parsed.newer);
        // Missing ids are created, unknown icons read as the default.
        assert!(uuid::Uuid::parse_str(&parsed.snippets[0].id).is_ok());
        assert!(parsed.snippets[0].created > 0);
        assert_eq!(parsed.snippets[0].updated, parsed.snippets[0].created);
        assert_eq!(parsed.snippets[0].icon, super::super::SnippetIcon::MapPin);
        assert_eq!(parsed.snippets[1].icon, super::super::SnippetIcon::FileText);
        assert_eq!(parsed.snippets[1].tags, ["perso"]);
        assert!(matches!(parse("[]"), Err(ParseError::NoList)));
        assert!(matches!(parse("{"), Err(ParseError::Json(_))));
    }

    #[test]
    fn write_then_read_gives_the_same_snippets() {
        let snippets = vec![
            Snippet {
                tags: vec!["travail".into()],
                pinned: true,
                ..named(
                    "Adresse pro",
                    "**Jeanne Martin**\n12 rue des Lilas",
                    Some(";adr"),
                )
            },
            named("Signature", "Cordialement", None),
        ];
        let text = serialize(&snippets);
        assert!(text.contains("\"format\": 1"));
        // No keyword: no `keyword` field, as in Raycast files.
        assert_eq!(text.matches("\"keyword\"").count(), 1);
        assert_eq!(parse(&text).expect("readable").snippets, snippets);
    }

    #[test]
    fn the_store_loads_at_first_use_and_saves_each_change() {
        let dir = temp_dir("store");
        let file = dir.join(FILE_NAME);
        let mut store = SnippetStore::new(file.clone());
        assert!(!file.exists());
        let id = store
            .add(named("Adresse pro", "12 rue des Lilas", Some(";adr")))
            .expect("valid");
        assert_eq!(
            store.add(named("ADRESSE pro", "autre", None)),
            Err(Invalid::NameTaken {
                name: "Adresse pro".into()
            })
        );
        assert_eq!(store.toggle_pin(&id), Some(true));
        let mut again = SnippetStore::new(file.clone());
        assert_eq!(again.snippets().len(), 1);
        assert!(again.snippets()[0].pinned);

        let mut changed = again.get(&id).cloned().expect("exists");
        changed.text = "8 avenue Foch".into();
        assert_eq!(again.update(changed), Ok(Some(0)));
        assert_eq!(
            SnippetStore::new(file).get(&id).map(|s| s.text.clone()),
            Some("8 avenue Foch".into())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn renaming_updates_the_snippets_citing_it() {
        let mut store = SnippetStore::in_memory(Vec::new());
        let id = store
            .add(named("Signature", "Jeanne", None))
            .expect("valid");
        store
            .add(named("Mail", r#"Merci {snippet name="signature"}"#, None))
            .expect("valid");
        store
            .add(named("Autre", "{snippet name=\"X\"}", None))
            .expect("valid");
        let mut renamed = store.get(&id).cloned().expect("exists");
        renamed.name = "Signature pro".into();
        assert_eq!(store.update(renamed), Ok(Some(1)));
        let texts: Vec<&str> = store.snippets().iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Jeanne",
                r#"Merci {snippet name="Signature pro"}"#,
                "{snippet name=\"X\"}"
            ]
        );
        let mut gone = store.get(&id).cloned().expect("exists");
        store.remove(&id);
        gone.text = "x".into();
        assert_eq!(store.update(gone), Ok(None));
    }

    #[test]
    fn a_deleted_snippet_comes_back_at_its_place() {
        let mut store = SnippetStore::in_memory(Vec::new());
        let ids: Vec<String> = ["A", "B", "C"]
            .iter()
            .map(|n| store.add(named(n, "x", None)).expect("valid"))
            .collect();
        let generation = store.generation();
        assert!(store.remove(&ids[1]).is_some());
        assert!(store.generation() > generation);
        assert!(store.can_undo_remove());
        assert_eq!(store.undo_remove(), Some(ids[1].clone()));
        let names: Vec<&str> = store.snippets().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C"]);
        // Once only.
        assert_eq!(store.undo_remove(), None);
        // Not over a snippet that took its name since.
        store.remove(&ids[0]);
        store.add(named("a", "y", None)).expect("valid");
        assert_eq!(store.undo_remove(), None);
    }

    #[test]
    fn files_of_a_more_recent_format_are_kept_aside() {
        let dir = temp_dir("newer");
        std::fs::create_dir_all(&dir).expect("folder");
        let file = dir.join(FILE_NAME);
        let newer = r#"{"format": 2, "snippets": [{"name": "A", "text": "x"}], "folders": []}"#;
        std::fs::write(&file, newer).expect("file");
        let mut store = SnippetStore::new(file.clone());
        assert_eq!(store.snippets().len(), 1);
        store.add(named("B", "y", None)).expect("valid");
        assert_eq!(
            std::fs::read_to_string(dir.join("snippets.json.newer"))
                .ok()
                .as_deref(),
            Some(newer)
        );
        assert_eq!(read_file(&file).map(|p| p.snippets.len()), Some(2));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn imports_follow_raycast_rules() {
        let existing = vec![
            named("Adresse pro", "12 rue des Lilas", Some(";adr")),
            named("Signature", "Cordialement", Some("!sig")),
        ];
        let incoming = vec![
            named("adresse pro", "12 rue des Lilas", None),
            named("Signature", "Bien à vous", None),
            named("Mail", "Bonjour", Some(";adr")),
            named("Tel", "06", Some("!s")),
            named("Bad", "x", Some("a b")),
            named("", "sans nom", None),
            named("Neuf", "texte", Some(";neuf")),
        ];
        let (added, summary) = merge(&existing, incoming);
        let shown: Vec<(&str, Option<&str>)> = added
            .iter()
            .map(|s| (s.name.as_str(), s.keyword.as_deref()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Signature (2)", None),
                ("Mail", None),
                ("Tel", None),
                ("Bad", None),
                ("Neuf", Some(";neuf")),
            ]
        );
        assert_eq!(
            summary,
            MergeSummary {
                added: 5,
                identical: 1,
                renamed: 1,
                keywords_dropped: 3,
                invalid: 1,
            }
        );
        // Ids already used are renewed.
        let (again, _) = merge(&existing, vec![named("Autre", "x", None)]);
        let mut clash = again[0].clone();
        clash.id.clone_from(&existing[0].id);
        clash.name = "Encore".into();
        let (added, _) = merge(&existing, vec![clash]);
        assert_ne!(added[0].id, existing[0].id);
    }
}
