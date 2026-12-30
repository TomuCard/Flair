//! KeePass auto-type sequences: the few Flair knows how to type.
//!
//! A sequence is kept in the KeePass field of the account, which KeePassXC
//! reads too. Anything unknown makes the whole sequence unsupported: typing
//! only its beginning could send a password to the wrong place.

/// Identifier, `Tab`, password. Without `Enter` at the end: if the cursor
/// were in a chat, `Enter` would send the password.
pub const DEFAULT: &str = "{USERNAME}{TAB}{PASSWORD}";
/// Sites that ask for the password on a second page (Google, Microsoft).
pub const TWO_PAGES: &str = "{USERNAME}{ENTER}{DELAY 2000}{PASSWORD}";
pub const PASSWORD_ONLY: &str = "{PASSWORD}";

/// Longest `{DELAY n}`, in milliseconds.
const MAX_DELAY: u32 = 10_000;
/// Most repetitions of a key (`{TAB 3}`).
const MAX_REPEAT: u32 = 50;
/// Most steps, once repetitions are expanded.
const MAX_STEPS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    User,
    Password,
    Tab,
    Enter,
    /// Milliseconds.
    Wait(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unsupported sequence")]
pub struct Unsupported;

/// The choices of the account editor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sequence {
    /// The empty KeePass field.
    #[default]
    Default,
    TwoPages,
    PasswordOnly,
    /// Written in KeePass or KeePassXC, kept as it is.
    Other(String),
}

impl Sequence {
    pub fn from_field(field: Option<&str>) -> Self {
        match field.map(str::trim) {
            None | Some("") => Self::Default,
            Some(s) if s.eq_ignore_ascii_case(DEFAULT) => Self::Default,
            Some(s) if s.eq_ignore_ascii_case(TWO_PAGES) => Self::TwoPages,
            Some(s) if s.eq_ignore_ascii_case(PASSWORD_ONLY) => Self::PasswordOnly,
            Some(s) => Self::Other(s.to_owned()),
        }
    }

    /// What goes in the file; `None` empties the field.
    pub fn to_field(&self) -> Option<String> {
        match self {
            Self::Default => None,
            Self::TwoPages => Some(TWO_PAGES.to_owned()),
            Self::PasswordOnly => Some(PASSWORD_ONLY.to_owned()),
            Self::Other(s) => Some(s.clone()),
        }
    }

    /// The steps to type. An account without identifier gets its password
    /// alone with the default sequence, not a `Tab` before it.
    pub fn steps(&self, has_user: bool) -> Result<Vec<Step>, Unsupported> {
        match self {
            Self::Default if !has_user => Ok(vec![Step::Password]),
            Self::Default => parse(DEFAULT),
            Self::TwoPages => parse(TWO_PAGES),
            Self::PasswordOnly => parse(PASSWORD_ONLY),
            Self::Other(s) => parse(s),
        }
    }
}

/// `{USERNAME}`, `{PASSWORD}`, `{TAB}`, `{ENTER}`, with a number of
/// repetitions for the keys, and `{DELAY n}`. Case does not matter.
pub fn parse(sequence: &str) -> Result<Vec<Step>, Unsupported> {
    let mut steps = Vec::new();
    let mut rest = sequence.trim();
    while !rest.is_empty() {
        let inside = rest.strip_prefix('{').ok_or(Unsupported)?;
        let (token, after) = inside.split_once('}').ok_or(Unsupported)?;
        rest = after;
        let mut words = token.split(' ');
        let name = words.next().unwrap_or_default().to_ascii_uppercase();
        let number = match (words.next(), words.next()) {
            (None, _) => None,
            // Digits only: `parse` would accept a `+`.
            (Some(n), None) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                Some(n.parse::<u32>().map_err(|_| Unsupported)?)
            }
            _ => return Err(Unsupported),
        };
        let (step, times) = match (name.as_str(), number) {
            ("USERNAME", None) => (Step::User, 1),
            ("PASSWORD", None) => (Step::Password, 1),
            ("TAB", n) => (Step::Tab, n.unwrap_or(1)),
            ("ENTER", n) => (Step::Enter, n.unwrap_or(1)),
            ("DELAY", Some(ms)) if ms <= MAX_DELAY => (Step::Wait(ms), 1),
            _ => return Err(Unsupported),
        };
        if times > MAX_REPEAT || steps.len() + times as usize > MAX_STEPS {
            return Err(Unsupported);
        }
        steps.extend(std::iter::repeat_n(step, times as usize));
    }
    if steps.is_empty() {
        return Err(Unsupported);
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sequences() {
        use Step::*;
        for (sequence, expected) in [
            (DEFAULT, vec![User, Tab, Password]),
            (TWO_PAGES, vec![User, Enter, Wait(2000), Password]),
            (PASSWORD_ONLY, vec![Password]),
            (
                "{username}{Tab 2}{password}{ENTER}",
                vec![User, Tab, Tab, Password, Enter],
            ),
            (" {PASSWORD} ", vec![Password]),
            ("{TAB 0}{PASSWORD}", vec![Password]),
        ] {
            assert_eq!(parse(sequence), Ok(expected), "{sequence}");
        }
    }

    #[test]
    fn anything_else_is_refused_as_a_whole() {
        for sequence in [
            "",
            "{USERNAME}{TAB}{PASSWORD}{F5}",
            "{USERNAME} {PASSWORD}",
            "{USERNAME}x",
            "{USERNAME}~",
            "+{TAB}{PASSWORD}",
            "{USERNAME",
            "{}",
            "{TAB -1}",
            "{TAB +1}",
            "{TAB  2}",
            "{TAB 51}",
            "{TAB 2 2}",
            "{TAB 99999999999}",
            "{USERNAME 2}",
            "{DELAY}",
            "{DELAY=100}",
            "{DELAY 10001}",
            "{S:Card}",
            "{TITLE}",
            "{REF:P@T:Other}",
            "{TAB 0}",
        ] {
            assert_eq!(parse(sequence), Err(Unsupported), "{sequence}");
        }
        assert_eq!(parse(&"{TAB 50}".repeat(5)), Err(Unsupported));
    }

    #[test]
    fn choices_survive_the_file() {
        for choice in [
            Sequence::Default,
            Sequence::TwoPages,
            Sequence::PasswordOnly,
            Sequence::Other("{USERNAME}{F2}".into()),
        ] {
            assert_eq!(Sequence::from_field(choice.to_field().as_deref()), choice);
        }
        assert_eq!(Sequence::from_field(Some(DEFAULT)), Sequence::Default);
    }

    #[test]
    fn no_identifier_no_tab() {
        assert_eq!(Sequence::Default.steps(false), Ok(vec![Step::Password]));
        assert_eq!(
            Sequence::Other("{USERNAME}{F2}".into()).steps(false),
            Err(Unsupported)
        );
    }
}
