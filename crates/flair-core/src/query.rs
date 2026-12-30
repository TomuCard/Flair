//! User query and optional filtering prefixes.

use crate::result::ProviderKind;

/// A query typed in the search field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    /// Exactly what the user typed.
    pub raw: String,
    /// Text without the filtering prefix, trimmed.
    pub text: String,
    /// Source restriction requested by a prefix, if any.
    pub filter: Option<ProviderKind>,
}

impl Query {
    /// Parses a raw input, recognizing the optional filtering prefixes:
    ///
    /// | Prefix | Filter |
    /// |---|---|
    /// | `=` | calculator |
    /// | `/` or `~` | files and paths (the prefix is kept: it is part of the path) |
    /// | `>` | commands |
    /// | `?` | web search |
    /// | `*` | accounts of the password vault |
    pub fn parse(raw: &str) -> Self {
        Self::parse_with(raw, true)
    }

    /// Without the `vault` (`providers.vault = false`), `*` is an ordinary
    /// character.
    pub fn parse_with(raw: &str, vault: bool) -> Self {
        let trimmed = raw.trim_start();
        let (filter, text) = match trimmed.chars().next() {
            Some('=') => (Some(ProviderKind::Calculator), &trimmed[1..]),
            Some('>') => (Some(ProviderKind::Command), &trimmed[1..]),
            Some('?') => (Some(ProviderKind::Web), &trimmed[1..]),
            Some('*') if vault => (Some(ProviderKind::Vault), &trimmed[1..]),
            // Paths keep their leading character: `/etc` and `~/Doc` are real paths.
            Some('/' | '~') => (Some(ProviderKind::File), trimmed),
            _ => (None, trimmed),
        };
        Self {
            raw: raw.to_owned(),
            text: text.trim().to_owned(),
            filter,
        }
    }

    /// True when nothing meaningful was typed (prefix alone counts as empty text).
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// True if the given source may answer this query. The accounts of the
    /// vault only answer their own prefix.
    pub fn accepts(&self, kind: ProviderKind) -> bool {
        match self.filter {
            Some(filter) => filter == kind,
            None => kind != ProviderKind::Vault,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_prefix() {
        let q = Query::parse("  firefox ");
        assert_eq!(q.text, "firefox");
        assert_eq!(q.filter, None);
        assert!(q.accepts(ProviderKind::App));
    }

    #[test]
    fn calc_prefix() {
        let q = Query::parse("= 15% de 240");
        assert_eq!(q.filter, Some(ProviderKind::Calculator));
        assert_eq!(q.text, "15% de 240");
        assert!(!q.accepts(ProviderKind::App));
    }

    #[test]
    fn command_and_web_prefixes() {
        assert_eq!(Query::parse(">help").filter, Some(ProviderKind::Command));
        assert_eq!(Query::parse("> aide").text, "aide");
        assert_eq!(Query::parse("? rust iced").filter, Some(ProviderKind::Web));
    }

    #[test]
    fn path_prefixes_keep_the_path() {
        let q = Query::parse("~/Doc");
        assert_eq!(q.filter, Some(ProviderKind::File));
        assert_eq!(q.text, "~/Doc");
        assert_eq!(Query::parse("/etc/").text, "/etc/");
    }

    #[test]
    fn accounts_only_answer_their_prefix() {
        for (raw, text) in [("* google", "google"), ("*google", "google"), (" *", "")] {
            let q = Query::parse(raw);
            assert_eq!(q.filter, Some(ProviderKind::Vault), "{raw}");
            assert_eq!(q.text, text);
            assert!(q.accepts(ProviderKind::Vault) && !q.accepts(ProviderKind::App));
        }
        assert!(!Query::parse("google").accepts(ProviderKind::Vault));
        // Only the first character counts: still calculations.
        assert_eq!(Query::parse("3 * 4").filter, None);
        assert_eq!(Query::parse("2 ** 8").filter, None);
        assert_eq!(Query::parse("$100").filter, None);
        let off = Query::parse_with("* google", false);
        assert_eq!((off.filter, off.text.as_str()), (None, "* google"));
    }

    #[test]
    fn prefix_alone_is_empty() {
        assert!(Query::parse("=").is_empty());
        assert!(Query::parse(">  ").is_empty());
        assert!(!Query::parse("x").is_empty());
    }
}
