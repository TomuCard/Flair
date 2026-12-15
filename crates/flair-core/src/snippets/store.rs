//! `snippets.json` in the data folder: reading (lenient), atomic writing,
//! changes, the undo of the last deletion, and the merge of imported
//! snippets.
//!
//! ```json
//! { "format": 1, "snippets": [ { "id": "…", "name": "Adresse pro", … } ] }
//! ```
//!
//! The file is read at the first use, not when Flair starts. A file written
//! by a more recent format is never overwritten: it is renamed
//! `snippets.json.newer` before the first write.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::editing::rename_references;
use super::{Invalid, Snippet, new_id, now, same_name, validate, validate_alone};

/// Format written by this version.
pub const FORMAT: u32 = 1;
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

/// Why a snippets file cannot be read at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("not JSON: {0}")]
    Json(String),
    #[error("no \"snippets\" list")]
    NoList,
}

/// Reads a snippets file. Lenient: an invalid snippet (bad field, name or
/// keyword already used by an earlier one) is left out and logged without
/// its text; a missing id is given a new one.
pub fn parse(text: &str) -> Result<Parsed, ParseError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::Json(e.to_string()))?;
    let format = value
        .get("format")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(u64::from(FORMAT));
    let list = value
        .get("snippets")
        .and_then(serde_json::Value::as_array)
        .ok_or(ParseError::NoList)?;
    let mut parsed = Parsed {
        newer: format > u64::from(FORMAT),
        ..Parsed::default()
    };
    for (index, item) in list.iter().enumerate() {
        let mut snippet = match serde_json::from_value::<Snippet>(item.clone()) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!(index, error = %e, "snippet ignored");
                parsed.skipped += 1;
                continue;
            }
        };
        snippet.normalize();
        // Hand-written: dates of the first reading.
        if snippet.created == 0 {
            snippet.created = now();
        }
        if snippet.updated == 0 {
            snippet.updated = snippet.created;
        }
        if uuid::Uuid::parse_str(&snippet.id).is_err()
            || parsed.snippets.iter().any(|s| s.id == snippet.id)
        {
            snippet.id = new_id();
        }
        if let Err(e) = validate(&snippet, &parsed.snippets) {
            tracing::warn!(index, id = %snippet.id, reason = %e, "snippet ignored");
            parsed.skipped += 1;
            continue;
        }
        parsed.snippets.push(snippet);
    }
    Ok(parsed)
}

/// The file contents for these snippets.
pub fn serialize(snippets: &[Snippet]) -> String {
    #[derive(Serialize)]
    struct File<'a> {
        format: u32,
        snippets: &'a [Snippet],
    }
    serde_json::to_string_pretty(&File {
        format: FORMAT,
        snippets,
    })
    .unwrap_or_default()
}

/// What [`merge`] did with imported snippets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeSummary {
    pub added: usize,
    /// Same name and same text as an existing snippet: left out.
    pub identical: usize,
    /// Same name, other text: added as `Name (2)`.
    pub renamed: usize,
    /// Keyword already used, invalid or the beginning of another: added
    /// without it.
    pub keywords_dropped: usize,
    /// Not a valid snippet (no name, empty or too long text…): left out.
    pub invalid: usize,
}

/// The snippets of `incoming` to add to `existing`, with Raycast's rules: an
/// identical snippet (same name, same text) is left out; same name with
/// another text → `Name (2)`; a keyword already taken, invalid or the
/// beginning of another is dropped. Ids already used are renewed.
pub fn merge(existing: &[Snippet], incoming: Vec<Snippet>) -> (Vec<Snippet>, MergeSummary) {
    let mut summary = MergeSummary::default();
    let mut all: Vec<Snippet> = existing.to_vec();
    let start = all.len();
    for mut snippet in incoming {
        snippet.normalize();
        // The keyword is checked on its own below: an invalid one is dropped,
        // it does not leave the snippet out.
        let keyword = snippet.keyword.take();
        if validate_alone(&snippet).is_err() {
            summary.invalid += 1;
            continue;
        }
        if let Some(same) = all.iter().find(|s| same_name(&s.name, &snippet.name)) {
            if same.text == snippet.text {
                summary.identical += 1;
                continue;
            }
            snippet.name = free_name(&all, &snippet.name);
            summary.renamed += 1;
        }
        if all.iter().any(|s| s.id == snippet.id) || uuid::Uuid::parse_str(&snippet.id).is_err() {
            snippet.id = new_id();
        }
        if keyword.is_some() {
            snippet.keyword = keyword;
            if validate(&snippet, &all).is_err() {
                snippet.keyword = None;
                summary.keywords_dropped += 1;
            }
        }
        // Name and keyword are free now; anything else left was checked above.
        if validate(&snippet, &all).is_err() {
            summary.invalid += 1;
            continue;
        }
        all.push(snippet);
        summary.added += 1;
    }
    (all.split_off(start), summary)
}

/// `Nom (2)`, `Nom (3)`… until no snippet has it.
fn free_name(all: &[Snippet], name: &str) -> String {
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|candidate| !all.iter().any(|s| same_name(&s.name, candidate)))
        .unwrap_or_else(|| name.to_owned())
}

/// The user's snippets, read from `snippets.json` at the first use.
#[derive(Debug, Default)]
pub struct SnippetStore {
    file: Option<PathBuf>,
    loaded: bool,
    snippets: Vec<Snippet>,
    /// The file comes from a more recent format: kept aside before writing.
    newer: bool,
    /// Last deleted snippet and its place (`> annuler`).
    deleted: Option<(usize, Snippet)>,
    /// Changes at each modification (search caches).
    generation: u64,
}

impl SnippetStore {
    /// Snippets of `file`, read at the first use.
    pub fn new(file: PathBuf) -> Self {
        Self {
            file: Some(file),
            ..Self::default()
        }
    }

    /// In memory only (tests, benchmarks).
    pub fn in_memory(snippets: Vec<Snippet>) -> Self {
        Self {
            loaded: true,
            snippets,
            ..Self::default()
        }
    }

    fn ensure_loaded(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.generation += 1;
        let Some(file) = &self.file else {
            return;
        };
        let text = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => {
                tracing::warn!(error = %e, "cannot read the snippets");
                return;
            }
        };
        match parse(&text) {
            Ok(parsed) => {
                tracing::info!(
                    count = parsed.snippets.len(),
                    skipped = parsed.skipped,
                    "snippets loaded"
                );
                if parsed.newer {
                    tracing::warn!("snippets.json comes from a more recent Flair");
                }
                self.newer = parsed.newer;
                self.snippets = parsed.snippets;
            }
            Err(e) => {
                // Never overwritten blindly: kept aside at the next write.
                tracing::warn!(error = %e, "snippets.json is damaged");
                self.newer = true;
            }
        }
    }

    /// The file changed (import): read it again at the next use.
    pub fn reload(&mut self) {
        self.loaded = false;
        self.snippets.clear();
        self.deleted = None;
        self.newer = false;
    }

    /// Changes at each modification and reload.
    pub fn generation(&mut self) -> u64 {
        self.ensure_loaded();
        self.generation
    }

    pub fn snippets(&mut self) -> &[Snippet] {
        self.ensure_loaded();
        &self.snippets
    }

    pub fn get(&mut self, id: &str) -> Option<&Snippet> {
        self.snippets().iter().find(|s| s.id == id)
    }

    /// Adds a new snippet; its id.
    pub fn add(&mut self, mut snippet: Snippet) -> Result<String, Invalid> {
        self.ensure_loaded();
        snippet.normalize();
        if snippet.id.is_empty() || self.snippets.iter().any(|s| s.id == snippet.id) {
            snippet.id = new_id();
        }
        validate(&snippet, &self.snippets)?;
        let id = snippet.id.clone();
        self.snippets.push(snippet);
        self.changed();
        Ok(id)
    }

    /// Replaces the snippet with the same id; `updated` becomes now. When
    /// its name changes, the `{snippet name="…"}` of the other snippets
    /// citing it follow, in the same write. The number of those, `None`
    /// when no snippet has this id (deleted meanwhile).
    pub fn update(&mut self, mut snippet: Snippet) -> Result<Option<usize>, Invalid> {
        self.ensure_loaded();
        snippet.normalize();
        validate(&snippet, &self.snippets)?;
        let Some(index) = self.snippets.iter().position(|s| s.id == snippet.id) else {
            return Ok(None);
        };
        let now = now();
        let old = std::mem::take(&mut self.snippets[index].name);
        let mut cited = 0;
        if old != snippet.name {
            for other in self.snippets.iter_mut().filter(|s| s.id != snippet.id) {
                if let Some(text) = rename_references(&other.text, &old, &snippet.name) {
                    other.text = text;
                    other.updated = now;
                    cited += 1;
                }
            }
        }
        snippet.updated = now;
        self.snippets[index] = snippet;
        self.changed();
        Ok(Some(cited))
    }

    /// Deletes a snippet, kept for [`SnippetStore::undo_remove`].
    pub fn remove(&mut self, id: &str) -> Option<Snippet> {
        self.ensure_loaded();
        let index = self.snippets.iter().position(|s| s.id == id)?;
        let snippet = self.snippets.remove(index);
        self.deleted = Some((index, snippet.clone()));
        self.changed();
        Some(snippet)
    }

    /// Whether a deleted snippet can be restored.
    pub fn can_undo_remove(&self) -> bool {
        self.deleted.is_some()
    }

    /// Restores the last deleted snippet at its place; its id. `None` when
    /// there is none, or when its name or keyword was taken since.
    pub fn undo_remove(&mut self) -> Option<String> {
        self.ensure_loaded();
        let (index, snippet) = self.deleted.take()?;
        if validate(&snippet, &self.snippets).is_err() {
            return None;
        }
        let id = snippet.id.clone();
        self.snippets
            .insert(index.min(self.snippets.len()), snippet);
        self.changed();
        Some(id)
    }

    /// Pins or unpins a snippet; whether it is pinned now.
    pub fn toggle_pin(&mut self, id: &str) -> Option<bool> {
        self.ensure_loaded();
        let snippet = self.snippets.iter_mut().find(|s| s.id == id)?;
        snippet.pinned = !snippet.pinned;
        let pinned = snippet.pinned;
        self.changed();
        Some(pinned)
    }

    fn changed(&mut self) {
        self.generation += 1;
        self.save();
    }

    fn save(&mut self) {
        let Some(file) = &self.file else {
            return;
        };
        if self.newer && file.exists() {
            let aside = file.with_extension("json.newer");
            match std::fs::rename(file, &aside) {
                Ok(()) => tracing::warn!(
                    "snippets.json of a more recent Flair kept as snippets.json.newer"
                ),
                Err(e) => {
                    tracing::warn!(error = %e, "cannot keep snippets.json aside: not saved");
                    return;
                }
            }
        }
        self.newer = false;
        if let Err(e) = crate::archive::write_atomic(file, serialize(&self.snippets).as_bytes()) {
            tracing::warn!(error = %e, "cannot save the snippets");
        }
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
                {"name": "Tags", "text": "x", "tags": ["perso", "Perso"], "icon": "rocket"},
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
