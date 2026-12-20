//! Key combinations of `key("ctrl+shift+t")`, in English, case ignored.
//!
//! Not the syntax of the global shortcut ([`Hotkey`]): here a key alone or a
//! modifier alone is allowed, as are punctuation and media keys, and the
//! French names are not.

use std::fmt;

use crate::settings::hotkey::Hotkey;

/// A key, without modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// A letter (lowercase), a digit or a punctuation sign: the key where it
    /// is printed, whatever the layout.
    Char(char),
    /// `f1` to `f24`.
    Function(u8),
    Named(Named),
}

macro_rules! named_keys {
    ($($variant:ident = $name:literal $(| $alias:literal)*),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Named {
            $($variant),*
        }

        impl Named {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            /// Canonical name in a script.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),*
                }
            }

            fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name $(| $alias)* => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

named_keys! {
    Enter = "enter",
    Tab = "tab",
    Escape = "escape" | "esc",
    Space = "space",
    Backspace = "backspace",
    Delete = "delete" | "del",
    Insert = "insert",
    Home = "home",
    End = "end",
    PageUp = "pageup",
    PageDown = "pagedown",
    Up = "up",
    Down = "down",
    Left = "left",
    Right = "right",
    Menu = "menu",
    PrintScreen = "printscreen",
    VolumeUp = "volume_up",
    VolumeDown = "volume_down",
    VolumeMute = "volume_mute",
    PlayPause = "media_play_pause",
    MediaNext = "media_next",
    MediaPrevious = "media_previous",
    MediaStop = "media_stop",
}

/// Punctuation keys.
pub const PUNCTUATION: &[char] = &[',', ';', '.', '/', '-', '=', '[', ']', '\'', '\\', '`'];
const MODIFIERS: &[&str] = &["ctrl", "alt", "shift", "super", "win"];

impl Key {
    fn parse(lower: &str) -> Option<Self> {
        let mut chars = lower.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return (c.is_ascii_alphanumeric() || PUNCTUATION.contains(&c))
                .then_some(Self::Char(c));
        }
        if let Some(digits) = lower.strip_prefix('f')
            && !digits.starts_with('0')
            && digits.bytes().all(|b| b.is_ascii_digit())
            && let Ok(n) = digits.parse::<u8>()
            && (1..=24).contains(&n)
        {
            return Some(Self::Function(n));
        }
        Named::from_name(lower).map(Self::Named)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Char(c) => write!(f, "{c}"),
            Self::Function(n) => write!(f, "f{n}"),
            Self::Named(named) => f.write_str(named.name()),
        }
    }
}

/// Modifiers and at most one key; never empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Windows / Super key.
    pub super_key: bool,
    pub key: Option<Key>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("empty combination")]
    Empty,
    #[error("unknown key")]
    Unknown {
        key: String,
        suggestion: Option<&'static str>,
    },
    #[error("more than one key")]
    TooManyKeys,
    /// The system lets no application simulate it.
    #[error("combination reserved by the system")]
    System,
    /// It would stop the macro.
    #[error("global shortcut of Flair")]
    Flair,
}

impl KeyCombo {
    /// Reads a combination, without the forbidden ones
    /// ([`KeyCombo::allowed`]).
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        let mut combo = Self {
            ctrl: false,
            alt: false,
            shift: false,
            super_key: false,
            key: None,
        };
        if text.trim().is_empty() {
            return Err(KeyError::Empty);
        }
        for part in text.split('+') {
            let part = part.trim().to_lowercase();
            match part.as_str() {
                "ctrl" => combo.ctrl = true,
                "alt" => combo.alt = true,
                "shift" => combo.shift = true,
                "super" | "win" => combo.super_key = true,
                other => {
                    let Some(key) = Key::parse(other) else {
                        return Err(KeyError::Unknown {
                            suggestion: suggest(other),
                            key: part,
                        });
                    };
                    if combo.key.replace(key).is_some() {
                        return Err(KeyError::TooManyKeys);
                    }
                }
            }
        }
        Ok(combo)
    }

    /// The same combination as a shortcut registered with the system.
    pub fn from_hotkey(hotkey: &Hotkey) -> Option<Self> {
        let key = match hotkey.key.to_lowercase().as_str() {
            "backquote" => Key::Char('`'),
            other => Key::parse(other)?,
        };
        Some(Self {
            ctrl: hotkey.ctrl,
            alt: hotkey.alt,
            shift: hotkey.shift,
            super_key: hotkey.super_key,
            key: Some(key),
        })
    }

    /// Refuses what cannot be simulated, and Flair's own shortcut (it would
    /// stop the macro).
    pub fn allowed(self, flair: Option<&Self>) -> Result<Self, KeyError> {
        let delete = self.key == Some(Key::Named(Named::Delete));
        let secure = self.ctrl && self.alt && delete;
        let lock = self.super_key
            && !(self.ctrl || self.alt || self.shift)
            && self.key == Some(Key::Char('l'));
        if secure || lock {
            return Err(KeyError::System);
        }
        if flair == Some(&self) {
            return Err(KeyError::Flair);
        }
        Ok(self)
    }
}

/// Every name accepted between the `+`, modifiers first (completion,
/// suggestions); letters and digits left out.
pub fn names() -> impl Iterator<Item = &'static str> {
    MODIFIERS
        .iter()
        .copied()
        .chain(Named::ALL.iter().map(|n| n.name()))
}

fn suggest(typed: &str) -> Option<&'static str> {
    super::closest(typed, names())
}

impl fmt::Display for KeyCombo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (on, name) in [
            (self.ctrl, "ctrl"),
            (self.alt, "alt"),
            (self.shift, "shift"),
            (self.super_key, "super"),
        ] {
            if on {
                if !first {
                    f.write_str("+")?;
                }
                f.write_str(name)?;
                first = false;
            }
        }
        if let Some(key) = self.key {
            if !first {
                f.write_str("+")?;
            }
            write!(f, "{key}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> Result<String, KeyError> {
        KeyCombo::parse(text).map(|c| c.to_string())
    }

    #[test]
    fn combinations_have_a_canonical_form() {
        for (typed, canonical) in [
            ("ctrl+shift+t", "ctrl+shift+t"),
            (" Shift + CTRL + T ", "ctrl+shift+t"),
            ("win+e", "super+e"),
            ("super", "super"),
            ("tab", "tab"),
            ("esc", "escape"),
            ("F5", "f5"),
            ("alt+f24", "alt+f24"),
            ("ctrl+;", "ctrl+;"),
            ("ctrl+\\", "ctrl+\\"),
            ("media_play_pause", "media_play_pause"),
            ("ctrl+-", "ctrl+-"),
        ] {
            assert_eq!(shown(typed).as_deref(), Ok(canonical), "{typed}");
            assert_eq!(shown(canonical).as_deref(), Ok(canonical));
        }
        for named in Named::ALL {
            assert_eq!(shown(named.name()).as_deref(), Ok(named.name()));
        }
    }

    #[test]
    fn wrong_combinations_say_why() {
        assert_eq!(shown(" "), Err(KeyError::Empty));
        assert_eq!(shown("a+b"), Err(KeyError::TooManyKeys));
        assert_eq!(
            shown("ctlr+t"),
            Err(KeyError::Unknown {
                key: "ctlr".into(),
                suggestion: Some("ctrl")
            })
        );
        // Not translated, no numeric pad, nothing empty.
        for wrong in [
            "maj+a", "entrée", "capslock", "altgr+e", "f25", "f0", "f05", "é", "ctrl++",
        ] {
            assert!(
                matches!(shown(wrong), Err(KeyError::Unknown { .. })),
                "{wrong}"
            );
        }
    }

    #[test]
    fn some_combinations_are_forbidden() {
        let hotkey = Hotkey::parse("Alt+Space").expect("valid");
        let flair = KeyCombo::from_hotkey(&hotkey);
        let allowed = |text: &str| {
            KeyCombo::parse(text)
                .and_then(|c| c.allowed(flair.as_ref()))
                .map(|_| ())
        };
        assert_eq!(allowed("ctrl+alt+del"), Err(KeyError::System));
        assert_eq!(allowed("super+l"), Err(KeyError::System));
        assert_eq!(allowed("alt+space"), Err(KeyError::Flair));
        assert_eq!(allowed("ctrl+l"), Ok(()));
        assert_eq!(allowed("ctrl+alt+space"), Ok(()));
        let backquote = Hotkey::parse("Ctrl+`").expect("valid");
        assert_eq!(
            KeyCombo::from_hotkey(&backquote).map(|c| c.to_string()),
            Some("ctrl+`".into())
        );
    }
}
