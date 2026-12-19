//! Simulated keys: combinations (`key("ctrl+shift+t")`) and text typed
//! character by character (`type_text`), for the macros; `paste/` sends its
//! `Ctrl+V` through the same code.
//!
//! Keys are logical: `ctrl+z` is the key where the Z is printed, in AZERTY
//! as in QWERTY.
//!
//! - Windows: `SendInput`; virtual keys of letters already follow the
//!   layout, punctuation goes through `VkKeyScanExW`, text through
//!   `KEYEVENTF_UNICODE`.
//! - X11: the XTEST extension; keys looked up in the current layout, and a
//!   character missing from it is typed through a spare key code mapped for
//!   the time of the text (as `xdotool` does).
//! - Wayland: nothing yet (`PROMPT-MACRO.md` milestone 4).
//!
//! Privacy: neither the keys nor the text are logged.

use flair_core::macros::keys::KeyCombo;

#[cfg(windows)]
#[path = "windows.rs"]
pub(crate) mod imp;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
pub(crate) mod imp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    /// Wayland, or no XTEST.
    #[error("keys cannot be simulated in this session")]
    Unavailable,
    /// The system refused them.
    #[error("the keys were not sent")]
    Refused,
    /// The key is not on this keyboard (X11, a rare media key).
    #[error("the key is not on this keyboard")]
    NoSuchKey,
}

/// Whether keys can be simulated in this session.
pub fn can_send_keys() -> bool {
    !crate::window::is_wayland_session()
}

/// Sends keys for as long as it lives. Every key it pressed is released when
/// it is dropped, even after an error or a panic: no `Ctrl` stays held.
pub struct Keyboard {
    imp: imp::Keyboard,
}

impl Keyboard {
    pub fn open() -> Result<Self, InputError> {
        if !can_send_keys() {
            return Err(InputError::Unavailable);
        }
        Ok(Self {
            imp: imp::Keyboard::open()?,
        })
    }

    /// Releases the modifiers the user still holds (the `Ctrl` of
    /// `Ctrl+Enter`, those of a shortcut), so they do not change the keys
    /// sent next.
    pub fn release_held_modifiers(&mut self) -> Result<(), InputError> {
        self.imp.release_held_modifiers()
    }

    /// Presses the modifiers in order, the key, and releases them in the
    /// reverse order, in one batch.
    pub fn combo(&mut self, combo: &KeyCombo) -> Result<(), InputError> {
        self.imp.combo(combo)
    }

    /// Types one character; `\n` is `Enter`, `\t` is `Tab`, `\r` nothing.
    pub fn char(&mut self, c: char) -> Result<(), InputError> {
        match c {
            '\r' => Ok(()),
            '\n' => self
                .imp
                .combo(&named(flair_core::macros::keys::Named::Enter)),
            '\t' => self.imp.combo(&named(flair_core::macros::keys::Named::Tab)),
            c => self.imp.char(c),
        }
    }

    /// The end of a text: a key code borrowed for missing characters is
    /// given back (X11).
    pub fn end_text(&mut self) {
        self.imp.end_text();
    }
}

fn named(key: flair_core::macros::keys::Named) -> KeyCombo {
    KeyCombo {
        ctrl: false,
        alt: false,
        shift: false,
        super_key: false,
        key: Some(flair_core::macros::keys::Key::Named(key)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_are_named_keys() {
        assert_eq!(
            named(flair_core::macros::keys::Named::Enter).to_string(),
            "enter"
        );
    }
}
