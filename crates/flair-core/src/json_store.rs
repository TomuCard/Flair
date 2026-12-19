//! What the user saves in a JSON file of the data folder (snippets, macros):
//! lenient reading, atomic writing, changes, the undo of the last deletion,
//! and the merge of imported items.
//!
//! ```json
//! { "format": 1, "snippets": [ { "id": "…", "name": "Adresse pro", … } ] }
//! ```
//!
//! The file is read at the first use, not when Flair starts. A file written
//! by a more recent format is never overwritten: it is renamed
//! `<name>.json.newer` before the first write. Logs never hold the items'
//! texts: only ids, counts and reasons.

use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

use crate::snippets::{new_id, now, same_name};

/// Format written by this version.
pub const FORMAT: u32 = 1;

/// An item with a unique name, an optional keyword and tags.
pub trait Saved: Clone + Serialize + DeserializeOwned {
    /// Why an item is refused; its `Display` goes to the logs and never
    /// holds the user's texts.
    type Invalid: std::fmt::Display;
    /// Key of the list in the file, also used in the logs.
    const LIST: &'static str;

    fn id(&self) -> &str;
    fn set_id(&mut self, id: String);
    fn name(&self) -> &str;
    fn set_name(&mut self, name: String);
    /// The text of a snippet, the script of a macro.
    fn content(&self) -> &str;
    fn keyword(&self) -> Option<&str>;
    fn set_keyword(&mut self, keyword: Option<String>);
    fn tags(&self) -> &[String];
    fn pinned(&self) -> bool;
    fn set_pinned(&mut self, pinned: bool);
    fn created(&self) -> i64;
    fn updated(&self) -> i64;
    fn set_dates(&mut self, created: i64, updated: i64);

    fn normalize(&mut self);
    /// Checks a normalized item, against the others (itself skipped).
    fn check(&self, others: &[Self]) -> Result<(), Self::Invalid>;
    /// The checks that do not depend on the others.
    fn check_alone(&self) -> Result<(), Self::Invalid>;
}

/// The accessors of [`Saved`] on the usual fields.
macro_rules! saved_fields {
    ($content:ident) => {
        fn id(&self) -> &str {
            &self.id
        }
        fn set_id(&mut self, id: String) {
            self.id = id;
        }
        fn name(&self) -> &str {
            &self.name
        }
        fn set_name(&mut self, name: String) {
            self.name = name;
        }
        fn content(&self) -> &str {
            &self.$content
        }
        fn keyword(&self) -> Option<&str> {
            self.keyword.as_deref()
        }
        fn set_keyword(&mut self, keyword: Option<String>) {
            self.keyword = keyword;
        }
        fn tags(&self) -> &[String] {
            &self.tags
        }
        fn pinned(&self) -> bool {
            self.pinned
        }
        fn set_pinned(&mut self, pinned: bool) {
            self.pinned = pinned;
        }
        fn created(&self) -> i64 {
            self.created
        }
        fn updated(&self) -> i64 {
            self.updated
        }
        fn set_dates(&mut self, created: i64, updated: i64) {
            self.created = created;
            self.updated = updated;
        }
    };
}
pub(crate) use saved_fields;

/// A file, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed<T> {
    /// The valid items, in the file order.
    pub items: Vec<T>,
    /// Invalid items left out (logged by id).
    pub skipped: usize,
    /// Written by a more recent format: read as well as possible, never
    /// overwritten.
    pub newer: bool,
}

/// Why a file cannot be read at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("not JSON: {0}")]
    Json(String),
    #[error("the expected list is missing")]
    NoList,
}

/// Reads a file. Lenient: an invalid item (bad field, name or keyword
/// already used by an earlier one) is left out and logged without its text;
/// a missing id is given a new one.
pub fn parse<T: Saved>(text: &str) -> Result<Parsed<T>, ParseError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::Json(e.to_string()))?;
    let format = value
        .get("format")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(u64::from(FORMAT));
    let list = value
        .get(T::LIST)
        .and_then(serde_json::Value::as_array)
        .ok_or(ParseError::NoList)?;
    let mut parsed = Parsed {
        items: Vec::new(),
        skipped: 0,
        newer: format > u64::from(FORMAT),
    };
    for (index, value) in list.iter().enumerate() {
        let mut item = match serde_json::from_value::<T>(value.clone()) {
            Ok(item) => item,
            Err(e) => {
                // The error of serde quotes the value: only its kind is kept.
                tracing::warn!(list = T::LIST, index, kind = ?e.classify(), "item ignored");
                parsed.skipped += 1;
                continue;
            }
        };
        item.normalize();
        // Hand-written: dates of the first reading.
        let created = if item.created() == 0 {
            now()
        } else {
            item.created()
        };
        let updated = if item.updated() == 0 {
            created
        } else {
            item.updated()
        };
        item.set_dates(created, updated);
        if uuid::Uuid::parse_str(item.id()).is_err()
            || parsed.items.iter().any(|o: &T| o.id() == item.id())
        {
            item.set_id(new_id());
        }
        if let Err(e) = item.check(&parsed.items) {
            tracing::warn!(list = T::LIST, index, id = %item.id(), reason = %e, "item ignored");
            parsed.skipped += 1;
            continue;
        }
        parsed.items.push(item);
    }
    Ok(parsed)
}

/// The file contents for these items.
pub fn serialize<T: Saved>(items: &[T]) -> String {
    struct File<'a, T>(&'a [T]);
    impl<T: Saved> Serialize for File<'_, T> {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let mut map = s.serialize_map(Some(2))?;
            map.serialize_entry("format", &FORMAT)?;
            map.serialize_entry(T::LIST, self.0)?;
            map.end()
        }
    }
    serde_json::to_string_pretty(&File(items)).unwrap_or_default()
}

/// What [`merge`] did with imported items.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MergeSummary {
    pub added: usize,
    /// Same name and same text as an existing item: left out.
    pub identical: usize,
    /// Same name, other text: added as `Name (2)`.
    pub renamed: usize,
    /// Keyword already used, invalid or the beginning of another: added
    /// without it.
    pub keywords_dropped: usize,
    /// Not valid (no name, empty or too long text…): left out.
    pub invalid: usize,
}

/// The items of `incoming` to add to `existing`, with Raycast's rules: an
/// identical item (same name, same text) is left out; same name with
/// another text → `Name (2)`; a keyword already taken, invalid or the
/// beginning of another is dropped. Ids already used are renewed. `settle`
/// first removes from an item what conflicts outside of these rules.
pub fn merge<T: Saved>(
    existing: &[T],
    incoming: Vec<T>,
    mut settle: impl FnMut(&mut T, &[T], &mut MergeSummary),
) -> (Vec<T>, MergeSummary) {
    let mut summary = MergeSummary::default();
    let mut all: Vec<T> = existing.to_vec();
    let start = all.len();
    for mut item in incoming {
        item.normalize();
        // The keyword is checked on its own below: an invalid one is dropped,
        // it does not leave the item out.
        let keyword = item.keyword().map(str::to_owned);
        item.set_keyword(None);
        if item.check_alone().is_err() {
            summary.invalid += 1;
            continue;
        }
        if let Some(same) = all.iter().find(|s| same_name(s.name(), item.name())) {
            if same.content() == item.content() {
                summary.identical += 1;
                continue;
            }
            let name = free_name(&all, item.name());
            item.set_name(name);
            summary.renamed += 1;
        }
        if all.iter().any(|s| s.id() == item.id()) || uuid::Uuid::parse_str(item.id()).is_err() {
            item.set_id(new_id());
        }
        item.set_keyword(keyword);
        settle(&mut item, &all, &mut summary);
        if item.keyword().is_some() && item.check(&all).is_err() {
            item.set_keyword(None);
            summary.keywords_dropped += 1;
        }
        // Name and keyword are free now; anything else left was checked above.
        if item.check(&all).is_err() {
            summary.invalid += 1;
            continue;
        }
        all.push(item);
        summary.added += 1;
    }
    (all.split_off(start), summary)
}

/// `Nom (2)`, `Nom (3)`… until no item has it.
fn free_name<T: Saved>(all: &[T], name: &str) -> String {
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|candidate| !all.iter().any(|s| same_name(s.name(), candidate)))
        .unwrap_or_else(|| name.to_owned())
}

/// The user's items, read from their file at the first use.
#[derive(Debug)]
pub struct JsonStore<T> {
    file: Option<PathBuf>,
    loaded: bool,
    items: Vec<T>,
    /// The file comes from a more recent format: kept aside before writing.
    newer: bool,
    /// Last deleted item and its place (`> annuler`).
    deleted: Option<(usize, T)>,
    /// Changes at each modification (search caches).
    generation: u64,
}

impl<T> Default for JsonStore<T> {
    fn default() -> Self {
        Self {
            file: None,
            loaded: false,
            items: Vec::new(),
            newer: false,
            deleted: None,
            generation: 0,
        }
    }
}

impl<T: Saved> JsonStore<T> {
    /// Items of `file`, read at the first use.
    pub fn new(file: PathBuf) -> Self {
        Self {
            file: Some(file),
            ..Self::default()
        }
    }

    /// In memory only (tests, benchmarks).
    pub fn in_memory(items: Vec<T>) -> Self {
        Self {
            loaded: true,
            items,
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
                tracing::warn!(list = T::LIST, error = %e, "cannot read the file");
                return;
            }
        };
        match parse(&text) {
            Ok(parsed) => {
                tracing::info!(
                    list = T::LIST,
                    count = parsed.items.len(),
                    skipped = parsed.skipped,
                    "items loaded"
                );
                if parsed.newer {
                    tracing::warn!(list = T::LIST, "the file comes from a more recent Flair");
                }
                self.newer = parsed.newer;
                self.items = parsed.items;
            }
            Err(e) => {
                // Never overwritten blindly: kept aside at the next write.
                tracing::warn!(list = T::LIST, error = %e, "the file is damaged");
                self.newer = true;
            }
        }
    }

    /// True once the file was read.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// The file of the items (none in memory).
    pub fn file(&self) -> Option<&std::path::Path> {
        self.file.as_deref()
    }

    /// The file changed (import): read it again at the next use.
    pub fn reload(&mut self) {
        self.loaded = false;
        self.items.clear();
        self.deleted = None;
        self.newer = false;
    }

    /// Changes at each modification and reload.
    pub fn generation(&mut self) -> u64 {
        self.ensure_loaded();
        self.generation
    }

    pub fn items(&mut self) -> &[T] {
        self.ensure_loaded();
        &self.items
    }

    pub fn get(&mut self, id: &str) -> Option<&T> {
        self.items().iter().find(|s| s.id() == id)
    }

    /// Adds a new item; its id.
    pub fn add(&mut self, mut item: T) -> Result<String, T::Invalid> {
        self.ensure_loaded();
        item.normalize();
        if item.id().is_empty() || self.items.iter().any(|s| s.id() == item.id()) {
            item.set_id(new_id());
        }
        item.check(&self.items)?;
        let id = item.id().to_owned();
        self.items.push(item);
        self.changed();
        Ok(id)
    }

    /// Replaces the item with the same id; `updated` becomes now. `follow`
    /// changes the other items in the same write (old item, new item, the
    /// others) and gives their number; `None` when no item has this id
    /// (deleted meanwhile).
    pub fn update(
        &mut self,
        mut item: T,
        follow: impl FnOnce(&T, &T, &mut dyn Iterator<Item = &mut T>) -> usize,
    ) -> Result<Option<usize>, T::Invalid> {
        self.ensure_loaded();
        item.normalize();
        item.check(&self.items)?;
        let Some(index) = self.items.iter().position(|s| s.id() == item.id()) else {
            return Ok(None);
        };
        item.set_dates(item.created(), now());
        let old = std::mem::replace(&mut self.items[index], item.clone());
        let mut others = self.items.iter_mut().filter(|s| s.id() != item.id());
        let followed = follow(&old, &item, &mut others);
        self.changed();
        Ok(Some(followed))
    }

    /// Deletes an item, kept for [`JsonStore::undo_remove`].
    pub fn remove(&mut self, id: &str) -> Option<T> {
        self.ensure_loaded();
        let index = self.items.iter().position(|s| s.id() == id)?;
        let item = self.items.remove(index);
        self.deleted = Some((index, item.clone()));
        self.changed();
        Some(item)
    }

    /// Whether a deleted item can be restored.
    pub fn can_undo_remove(&self) -> bool {
        self.deleted.is_some()
    }

    /// Restores the last deleted item at its place; its id. `None` when
    /// there is none, or when its name or keyword was taken since.
    pub fn undo_remove(&mut self) -> Option<String> {
        self.ensure_loaded();
        let (index, item) = self.deleted.take()?;
        if item.check(&self.items).is_err() {
            return None;
        }
        let id = item.id().to_owned();
        self.items.insert(index.min(self.items.len()), item);
        self.changed();
        Some(id)
    }

    /// Pins or unpins an item; whether it is pinned now.
    pub fn toggle_pin(&mut self, id: &str) -> Option<bool> {
        self.ensure_loaded();
        let item = self.items.iter_mut().find(|s| s.id() == id)?;
        let pinned = !item.pinned();
        item.set_pinned(pinned);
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
                    list = T::LIST,
                    "file of a more recent Flair kept aside (.json.newer)"
                ),
                Err(e) => {
                    tracing::warn!(list = T::LIST, error = %e, "cannot keep the file aside: not saved");
                    return;
                }
            }
        }
        self.newer = false;
        if let Err(e) = crate::archive::write_atomic(file, serialize(&self.items).as_bytes()) {
            tracing::warn!(list = T::LIST, error = %e, "cannot save the file");
        }
    }
}
