//! Favorite apps, shown in the favorites bar (added with `Ctrl+F` or the star
//! of a result row).
//!
//! Stored as `favorites.json` in the data folder (exported in `.flair`
//! files): the result ids in the order of the bar,
//! `["app:firefox.desktop", "app:lnk:Code.lnk"]`.

use std::path::{Path, PathBuf};

/// Icons the bar holds at most (they all fit in the window width).
pub const MAX_FAVORITES: usize = 10;

/// What [`Favorites::toggle`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggled {
    Added,
    Removed,
    /// Not added: the bar already holds [`MAX_FAVORITES`] apps.
    Full,
}

/// The favorite result ids, in the order of the bar.
#[derive(Debug, Default, Clone)]
pub struct Favorites {
    ids: Vec<String>,
    file: Option<PathBuf>,
}

impl Favorites {
    /// In memory only (tests).
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Loads the favorites from `file`; a missing or damaged file gives none.
    pub fn load(file: &Path) -> Self {
        Self {
            ids: parse(&std::fs::read_to_string(file).unwrap_or_default()),
            file: Some(file.to_owned()),
        }
    }

    /// Reads the file again (after an import replaced it).
    pub fn reload(&mut self) {
        if let Some(file) = &self.file {
            self.ids = parse(&std::fs::read_to_string(file).unwrap_or_default());
        }
    }

    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.iter().any(|i| i == id)
    }

    /// Adds `id` at the end of the bar, or removes it if it is there.
    pub fn toggle(&mut self, id: &str) -> Toggled {
        if self.remove(id) {
            return Toggled::Removed;
        }
        if self.ids.len() >= MAX_FAVORITES {
            return Toggled::Full;
        }
        self.ids.push(id.to_owned());
        self.save();
        Toggled::Added
    }

    /// Removes `id`; `false` if it was not a favorite.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.ids.len();
        self.ids.retain(|i| i != id);
        let removed = self.ids.len() != before;
        if removed {
            self.save();
        }
        removed
    }

    /// Swaps two favorites (moving one in the bar); `false` if one of them
    /// is not a favorite.
    pub fn swap(&mut self, a: &str, b: &str) -> bool {
        let position = |id: &str| self.ids.iter().position(|i| i == id);
        let (Some(i), Some(j)) = (position(a), position(b)) else {
            return false;
        };
        self.ids.swap(i, j);
        self.save();
        true
    }

    fn save(&self) {
        if let Some(file) = &self.file
            && let Err(e) = crate::archive::write_atomic(file, serialize(&self.ids).as_bytes())
        {
            tracing::warn!(error = %e, file = %file.display(), "cannot save the favorites");
        }
    }
}

/// Reads the JSON list. Lenient: anything but a non-empty string is skipped,
/// as are duplicates and ids beyond [`MAX_FAVORITES`].
pub fn parse(text: &str) -> Vec<String> {
    let Ok(serde_json::Value::Array(values)) = serde_json::from_str(text) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = Vec::new();
    for value in values {
        if let serde_json::Value::String(id) = value
            && !id.is_empty()
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    ids.truncate(MAX_FAVORITES);
    ids
}

fn serialize(ids: &[String]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_adds_at_the_end_then_removes() {
        let mut f = Favorites::in_memory();
        assert_eq!(f.toggle("app:a"), Toggled::Added);
        assert_eq!(f.toggle("app:b"), Toggled::Added);
        assert_eq!(f.ids(), ["app:a", "app:b"]);
        assert_eq!(f.toggle("app:a"), Toggled::Removed);
        assert_eq!(f.ids(), ["app:b"]);
        assert!(!f.contains("app:a"));
        assert!(!f.remove("app:a"));
    }

    #[test]
    fn swap_reorders_the_bar() {
        let mut f = Favorites::in_memory();
        for id in ["app:a", "app:b", "app:c"] {
            f.toggle(id);
        }
        assert!(f.swap("app:c", "app:b"));
        assert_eq!(f.ids(), ["app:a", "app:c", "app:b"]);
        assert!(!f.swap("app:a", "app:gone"));
        assert_eq!(f.ids(), ["app:a", "app:c", "app:b"]);
    }

    #[test]
    fn the_bar_is_bounded() {
        let mut f = Favorites::in_memory();
        for i in 0..MAX_FAVORITES {
            assert_eq!(f.toggle(&format!("app:{i}")), Toggled::Added);
        }
        assert_eq!(f.toggle("app:one-more"), Toggled::Full);
        assert_eq!(f.ids().len(), MAX_FAVORITES);
        // Removing still works when full.
        assert_eq!(f.toggle("app:0"), Toggled::Removed);
    }

    #[test]
    fn save_and_reload_keep_the_order() {
        let dir = std::env::temp_dir().join(format!("flair-favorites-{}", std::process::id()));
        let file = dir.join("favorites.json");
        let mut f = Favorites::load(&file);
        f.toggle("app:firefox.desktop");
        f.toggle("app:lnk:Code.lnk");
        assert_eq!(
            Favorites::load(&file).ids(),
            ["app:firefox.desktop", "app:lnk:Code.lnk"]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn damaged_lists_are_read_leniently() {
        assert_eq!(
            parse(r#"["app:a", 3, "", "app:a", null, "app:b"]"#),
            ["app:a", "app:b"]
        );
        assert!(parse("not json").is_empty());
        assert!(parse(r#"{"app:a": 1}"#).is_empty());
        let many: Vec<String> = (0..20).map(|i| format!("app:{i}")).collect();
        let text = serde_json::to_string(&many).expect("json");
        assert_eq!(parse(&text).len(), MAX_FAVORITES);
    }
}
