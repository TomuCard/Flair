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
//! - Wayland: the XDG RemoteDesktop portal (`portal.rs`), with the user's
//!   permission; never XTEST through XWayland (it asks again and again).
//!
//! Privacy: neither the keys nor the text are logged.

use flair_core::macros::keys::KeyCombo;

#[cfg(windows)]
#[path = "windows.rs"]
pub(crate) mod imp;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
pub(crate) mod imp;
#[cfg(target_os = "linux")]
mod portal;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    /// No XTEST, no RemoteDesktop portal.
    #[error("keys cannot be simulated in this session")]
    Unavailable,
    /// Wayland: the user refused the keyboard to Flair.
    #[error("the keyboard is not allowed")]
    NotAllowed,
    /// The system refused them.
    #[error("the keys were not sent")]
    Refused,
    /// The key is not on this keyboard (X11, a rare media key).
    #[error("the key is not on this keyboard")]
    NoSuchKey,
}

/// Whether keys can be simulated in this session. On Wayland: the portal is
/// there and the user did not refuse it.
pub fn can_send_keys() -> bool {
    #[cfg(target_os = "linux")]
    if uses_portal() {
        return !portal::refused() && portal::version() > 0;
    }
    true
}

/// True when keys go through the portal (Wayland): its session opens at the
/// first key, never before.
pub fn uses_portal() -> bool {
    crate::window::is_wayland_session()
}

/// Where the portal's token is kept: Flair's data folder.
pub fn set_data_dir(dir: std::path::PathBuf) {
    #[cfg(target_os = "linux")]
    portal::set_data_dir(dir);
    #[cfg(not(target_os = "linux"))]
    let _ = dir;
}

/// `> macros allow`: forgets the portal's permission (and a refusal), so the
/// desktop asks again. False where there is nothing to allow.
pub fn allow() -> bool {
    #[cfg(target_os = "linux")]
    if uses_portal() {
        portal::allow();
        return true;
    }
    false
}

/// The backend.
enum Imp {
    Native(Box<imp::Keyboard>),
    #[cfg(target_os = "linux")]
    Portal(portal::Keyboard),
}

macro_rules! each {
    ($self:ident, $k:ident => $e:expr) => {
        match &mut $self.imp {
            Imp::Native($k) => $e,
            #[cfg(target_os = "linux")]
            Imp::Portal($k) => $e,
        }
    };
}

/// True while Caps Lock is on; false when the system does not tell.
pub fn caps_lock() -> bool {
    imp::caps_lock().unwrap_or(false)
}

/// Sends keys for as long as it lives. Every key it pressed is released when
/// it is dropped, even after an error or a panic: no `Ctrl` stays held.
pub struct Keyboard {
    imp: Imp,
}

impl Keyboard {
    pub fn open() -> Result<Self, InputError> {
        #[cfg(target_os = "linux")]
        if uses_portal() {
            return Ok(Self {
                imp: Imp::Portal(portal::Keyboard::open()?),
            });
        }
        Ok(Self {
            imp: Imp::Native(Box::new(imp::Keyboard::open()?)),
        })
    }

    /// Releases the modifiers the user still holds (the `Ctrl` of
    /// `Ctrl+Enter`, those of a shortcut), so they do not change the keys
    /// sent next.
    pub fn release_held_modifiers(&mut self) -> Result<(), InputError> {
        each!(self, k => k.release_held_modifiers())
    }

    /// Presses the modifiers in order, the key, and releases them in the
    /// reverse order, in one batch.
    pub fn combo(&mut self, combo: &KeyCombo) -> Result<(), InputError> {
        each!(self, k => k.combo(combo))
    }

    /// Types one character; `\n` is `Enter`, `\t` is `Tab`, `\r` nothing.
    pub fn char(&mut self, c: char) -> Result<(), InputError> {
        match c {
            '\r' => Ok(()),
            '\n' => self.combo(&named(flair_core::macros::keys::Named::Enter)),
            '\t' => self.combo(&named(flair_core::macros::keys::Named::Tab)),
            c => each!(self, k => k.char(c)),
        }
    }

    /// False when `c` cannot be typed and must be pasted (Wayland: a
    /// character missing from the layout).
    pub fn can_type(&self, c: char) -> bool {
        #[cfg(target_os = "linux")]
        if let Imp::Portal(k) = &self.imp {
            return matches!(c, '\n' | '\t' | '\r') || k.can_type(c);
        }
        let _ = c;
        true
    }

    /// The end of a text: a key code borrowed for missing characters is
    /// given back (X11).
    pub fn end_text(&mut self) {
        #[allow(irrefutable_let_patterns)]
        if let Imp::Native(k) = &mut self.imp {
            k.end_text();
        }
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
