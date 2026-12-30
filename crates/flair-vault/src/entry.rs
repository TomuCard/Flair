//! An account: what the list shows, and what the editor changes.

use uuid::Uuid;

use crate::{SecretText, Sequence, VaultError};

/// Longest name, identifier, password or site, in bytes.
const MAX_FIELD: usize = 4 * 1024;
const MAX_NOTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccountId(pub(crate) Uuid);

impl std::fmt::Display for AccountId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::str::FromStr for AccountId {
    type Err = uuid::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(text).map(Self)
    }
}

/// Everything about an account but its secrets. Its `Debug` shows only the
/// identifier: messages of the interface are logged.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountInfo {
    pub id: AccountId,
    pub name: String,
    pub user: String,
    pub url: String,
    /// `accounts.google.com`
    pub host: String,
    pub tags: Vec<String>,
    pub has_password: bool,
    /// What `Ctrl+V` types.
    pub sequence: Sequence,
}

impl std::fmt::Debug for AccountInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AccountInfo({})", self.id.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    User,
    Password,
    Url,
    Notes,
}

/// The content of the account editor.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub user: String,
    pub password: SecretText,
    pub url: String,
    pub notes: SecretText,
    pub sequence: Sequence,
}

/// Shows nothing: names and identifiers must stay out of the logs too.
impl std::fmt::Debug for Draft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Draft([…])")
    }
}

impl Draft {
    /// Texts by field, as they are written.
    pub(crate) fn fields(&self) -> [(Field, &str); 5] {
        [
            (Field::Name, &self.name),
            (Field::User, &self.user),
            (Field::Password, self.password.expose()),
            (Field::Url, &self.url),
            (Field::Notes, self.notes.expose()),
        ]
    }

    /// Spaces around the name, the identifier and the site are mistakes;
    /// around a password they may be wanted. The file only keeps `\n`.
    pub fn normalize(&mut self) {
        for text in [&mut self.name, &mut self.user, &mut self.url] {
            let trimmed = text.trim();
            if trimmed.len() != text.len() {
                *text = trimmed.to_owned();
            }
        }
        if self.notes.expose().contains('\r') {
            let notes = self.notes.expose().replace("\r\n", "\n");
            self.notes = notes.replace('\r', "\n").into();
        }
    }

    /// The first field that cannot be saved. `before` is the account as it
    /// was: a field left as it is may hold anything.
    pub fn check(&self, before: Option<&Draft>) -> Result<(), Field> {
        if self.name.trim().is_empty() {
            return Err(Field::Name);
        }
        let old = before.map(Draft::fields);
        for (i, (field, text)) in self.fields().into_iter().enumerate() {
            if old.is_some_and(|old| old[i].1 == text) {
                continue;
            }
            let notes = field == Field::Notes;
            let max = if notes { MAX_NOTES } else { MAX_FIELD };
            // XML, the format inside the file, cannot hold the others.
            let allowed = |c: char| match c {
                '\n' | '\t' => notes,
                '\u{fffe}' | '\u{ffff}' => false,
                c => !c.is_control(),
            };
            if text.len() > max || !text.chars().all(allowed) {
                return Err(field);
            }
        }
        Ok(())
    }

    pub(crate) fn checked(&self, before: Option<&Draft>) -> Result<(), VaultError> {
        self.check(before).map_err(VaultError::InvalidField)
    }
}

/// The host of an address, for the list and the search. Not a full parser:
/// opening the site uses the address itself.
pub(crate) fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let end = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next().unwrap_or_default();
    // Not the colons of an IPv6 address.
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    host.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        for (url, expected) in [
            ("https://accounts.google.com", "accounts.google.com"),
            (
                "https://Accounts.Google.com:443/a?b#c",
                "accounts.google.com",
            ),
            ("http://user:pass@example.org/x@y", "example.org"),
            ("example.org/login", "example.org"),
            ("https://[::1]:8080/", "[::1]"),
            ("https://example.org?x=1", "example.org"),
            ("", ""),
        ] {
            assert_eq!(host(url), expected, "{url}");
        }
    }

    #[test]
    fn invalid_fields_are_named() {
        let draft = |f: fn(&mut Draft)| {
            let mut d = Draft {
                name: "Google".into(),
                ..Default::default()
            };
            f(&mut d);
            d
        };
        for (d, expected) in [
            (draft(|_| {}), Ok(())),
            (draft(|d| d.name = "  ".into()), Err(Field::Name)),
            (draft(|d| d.user = "a\tb".into()), Err(Field::User)),
            (draft(|d| d.password = "a\nb".into()), Err(Field::Password)),
            (draft(|d| d.password = " é€😀 ".into()), Ok(())),
            (draft(|d| d.url = "\u{ffff}".into()), Err(Field::Url)),
            (draft(|d| d.notes = "a\n\tb".into()), Ok(())),
            (draft(|d| d.notes = "a\0b".into()), Err(Field::Notes)),
            (draft(|d| d.user = "a".repeat(5000)), Err(Field::User)),
        ] {
            assert_eq!(d.check(None), expected);
        }
        // Written elsewhere, and not touched.
        let before = draft(|d| d.password = "a\nb".into());
        let after = Draft {
            user: "me".into(),
            ..before.clone()
        };
        assert_eq!(after.check(Some(&before)), Ok(()));
    }

    #[test]
    fn normalized_once_saved() {
        let mut d = Draft {
            name: " Google ".into(),
            password: " a ".into(),
            notes: "a\r\nb\rc".into(),
            ..Default::default()
        };
        d.normalize();
        assert_eq!(d.name, "Google");
        assert_eq!(d.password.expose(), " a ");
        assert_eq!(d.notes.expose(), "a\nb\nc");
    }

    #[test]
    fn debug_shows_no_account() {
        let d = Draft {
            name: "Google".into(),
            user: "me".into(),
            ..Default::default()
        };
        assert_eq!(format!("{d:?}"), "Draft([…])");
    }
}
