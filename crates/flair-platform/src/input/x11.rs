//! X11: the XTEST extension, on one connection for the time of a macro.

use flair_core::macros::keys::{Key, KeyCombo, Named};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyButMask, Keycode, Window as XWindow,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use xkeysym::Keysym;

use super::InputError;

/// Shift, Control, Meta, Alt, Super, Hyper (left and right; not Caps Lock),
/// and AltGr.
const MODIFIERS: [u32; 13] = [
    0xffe1, 0xffe2, 0xffe3, 0xffe4, 0xffe7, 0xffe8, 0xffe9, 0xffea, 0xffeb, 0xffec, 0xffed, 0xffee,
    0xfe03,
];
pub(super) const SHIFT_L: u32 = 0xffe1;
pub(super) const CONTROL_L: u32 = 0xffe3;
pub(super) const ALT_L: u32 = 0xffe9;
pub(super) const SUPER_L: u32 = 0xffeb;
const ALT_GR: u32 = 0xfe03;

/// Key codes of the letters and digits on a US keyboard (evdev): where the
/// applications look for a shortcut when the layout has no such letter
/// (Cyrillic…).
const LATIN: [(char, u8); 36] = [
    ('a', 38),
    ('b', 56),
    ('c', 54),
    ('d', 40),
    ('e', 26),
    ('f', 41),
    ('g', 42),
    ('h', 43),
    ('i', 31),
    ('j', 44),
    ('k', 45),
    ('l', 46),
    ('m', 58),
    ('n', 57),
    ('o', 32),
    ('p', 33),
    ('q', 24),
    ('r', 27),
    ('s', 39),
    ('t', 28),
    ('u', 30),
    ('v', 55),
    ('w', 25),
    ('x', 53),
    ('y', 29),
    ('z', 52),
    ('1', 10),
    ('2', 11),
    ('3', 12),
    ('4', 13),
    ('5', 14),
    ('6', 15),
    ('7', 16),
    ('8', 17),
    ('9', 18),
    ('0', 19),
];

pub fn caps_lock() -> Option<bool> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let pointer = conn.query_pointer(root).ok()?.reply().ok()?;
    Some(pointer.mask.contains(KeyButMask::LOCK))
}

/// Releases the modifiers the user still holds.
pub(crate) fn release_held(conn: &RustConnection, root: XWindow) -> Option<()> {
    let map = Mapping::read(conn)?;
    let held = conn.query_keymap().ok()?.reply().ok()?.keys;
    for keysym in MODIFIERS {
        if let Some(code) = map.find(keysym, &[0, 1]).map(|(c, _)| c)
            && held[usize::from(code / 8)] & (1 << (code % 8)) != 0
        {
            fake(conn, root, code, false)?;
        }
    }
    Some(())
}

fn fake(conn: &RustConnection, root: XWindow, code: Keycode, down: bool) -> Option<()> {
    let kind = if down {
        KEY_PRESS_EVENT
    } else {
        KEY_RELEASE_EVENT
    };
    conn.xtest_fake_input(kind, code, x11rb::CURRENT_TIME, root, 0, 0, 0)
        .ok()
        .map(drop)
}

/// The key symbols of each key code.
struct Mapping {
    min: u8,
    per: usize,
    symbols: Vec<u32>,
}

impl Mapping {
    fn read(conn: &RustConnection) -> Option<Self> {
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let reply = conn
            .get_keyboard_mapping(min, max - min + 1)
            .ok()?
            .reply()
            .ok()?;
        Some(Self {
            min,
            per: usize::from(reply.keysyms_per_keycode).max(1),
            symbols: reply.keysyms,
        })
    }

    /// The first key code having `keysym` in one of `columns`, with the
    /// column.
    fn find(&self, keysym: u32, columns: &[usize]) -> Option<(Keycode, usize)> {
        for &column in columns {
            if column >= self.per {
                continue;
            }
            let found = self
                .symbols
                .chunks(self.per)
                .position(|syms| syms[column] == keysym);
            if let Some(i) = found {
                return Some((self.min + u8::try_from(i).ok()?, column));
            }
        }
        None
    }

    fn code(&self, keysym: u32) -> Result<Keycode, InputError> {
        self.find(keysym, &[0, 1])
            .map(|(c, _)| c)
            .ok_or(InputError::NoSuchKey)
    }

    /// The modifiers and the key of a combination, in this layout: a sign
    /// printed above another one adds Shift; a letter the layout lacks
    /// (Cyrillic…) is taken where a US keyboard has it.
    fn combo_codes(&self, combo: &KeyCombo) -> Result<(Vec<Keycode>, Option<Keycode>), InputError> {
        let mut shift = combo.shift;
        let key = match combo.key {
            None => None,
            Some(key) => {
                let sym = keysym(key);
                let code = match (self.find(sym, &[0, 1]), key) {
                    (Some((code, column)), _) => {
                        shift |= column == 1
                            && !matches!(key, Key::Char(c) if c.is_ascii_alphanumeric());
                        code
                    }
                    (None, Key::Char(c)) => LATIN
                        .iter()
                        .find(|(l, _)| *l == c)
                        .map(|(_, code)| *code)
                        .ok_or(InputError::NoSuchKey)?,
                    (None, _) => return Err(InputError::NoSuchKey),
                };
                Some(code)
            }
        };
        let mut modifiers = Vec::new();
        for (on, sym) in [
            (combo.ctrl, CONTROL_L),
            (combo.alt, ALT_L),
            (shift, SHIFT_L),
            (combo.super_key, SUPER_L),
        ] {
            if on {
                modifiers.push(self.code(sym)?);
            }
        }
        Ok((modifiers, key))
    }

    /// The key typing `keysym` and the modifiers of its level (Shift,
    /// AltGr); `None` when the layout lacks it.
    fn char_codes(&self, keysym: u32) -> Option<(Keycode, Vec<Keycode>)> {
        let (code, column) = self.find(keysym, &[0, 1, 4, 5])?;
        let mut modifiers = Vec::new();
        if column % 2 == 1 {
            modifiers.push(self.code(SHIFT_L).ok()?);
        }
        if column >= 4 {
            modifiers.push(self.code(ALT_GR).ok()?);
        }
        Some((code, modifiers))
    }

    /// Key codes with no symbol at all, to borrow, the highest first.
    fn spares(&self) -> Vec<Keycode> {
        self.symbols
            .chunks(self.per)
            .enumerate()
            .rev()
            .filter(|(_, syms)| syms.iter().all(|s| *s == 0))
            .filter_map(|(i, _)| Some(self.min + u8::try_from(i).ok()?))
            .collect()
    }
}

pub(super) fn keysym(key: Key) -> u32 {
    match key {
        // Latin-1 characters are their own symbol.
        Key::Char(c) => u32::from(c),
        Key::Function(n) => 0xffbe + u32::from(n) - 1,
        Key::Named(named) => match named {
            Named::Enter => 0xff0d,
            Named::Tab => 0xff09,
            Named::Escape => 0xff1b,
            Named::Space => 0x20,
            Named::Backspace => 0xff08,
            Named::Delete => 0xffff,
            Named::Insert => 0xff63,
            Named::Home => 0xff50,
            Named::End => 0xff57,
            Named::PageUp => 0xff55,
            Named::PageDown => 0xff56,
            Named::Up => 0xff52,
            Named::Down => 0xff54,
            Named::Left => 0xff51,
            Named::Right => 0xff53,
            Named::Menu => 0xff67,
            Named::PrintScreen => 0xff61,
            Named::VolumeUp => 0x1008_ff13,
            Named::VolumeDown => 0x1008_ff11,
            Named::VolumeMute => 0x1008_ff12,
            Named::PlayPause => 0x1008_ff14,
            Named::MediaNext => 0x1008_ff17,
            Named::MediaPrevious => 0x1008_ff16,
            Named::MediaStop => 0x1008_ff15,
        },
    }
}

/// The current layout, read through XWayland (which follows the
/// compositor's): what the portal can type.
pub(super) struct Layout(Mapping);

impl Layout {
    pub(super) fn read() -> Option<Self> {
        let (conn, _) = RustConnection::connect(None).ok()?;
        Mapping::read(&conn).map(Self)
    }

    /// The modifiers and the key of a combination (X key codes).
    pub(super) fn combo(
        &self,
        combo: &KeyCombo,
    ) -> Result<(Vec<Keycode>, Option<Keycode>), InputError> {
        self.0.combo_codes(combo)
    }

    /// The key typing `keysym` and the modifiers of its level (X key
    /// codes); `None` when the layout lacks it.
    pub(super) fn char(&self, keysym: u32) -> Option<(Keycode, Vec<Keycode>)> {
        self.0.char_codes(keysym)
    }
}

/// After a key code is mapped, before it is used.
const MAPPED: std::time::Duration = std::time::Duration::from_millis(20);
/// Before a key code lent is mapped again or given back.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);

/// A key code lent to a missing character.
struct Borrowed {
    code: Keycode,
    keysym: u32,
}

pub struct Keyboard {
    conn: RustConnection,
    root: XWindow,
    mapping: Mapping,
    /// Key codes lent to missing characters, one each, the oldest first:
    /// an application reads the mapping when it handles a key, so a key
    /// code mapped again too soon would give it the next character.
    borrowed: Vec<Borrowed>,
    spares: Vec<Keycode>,
    /// Pressed and not yet released.
    down: Vec<Keycode>,
}

impl Keyboard {
    pub fn open() -> Result<Self, InputError> {
        let (conn, screen) = RustConnection::connect(None).map_err(|_| InputError::Unavailable)?;
        let root = conn
            .setup()
            .roots
            .get(screen)
            .ok_or(InputError::Unavailable)?
            .root;
        conn.xtest_get_version(2, 2)
            .ok()
            .and_then(|c| c.reply().ok())
            .ok_or(InputError::Unavailable)?;
        let mapping = Mapping::read(&conn).ok_or(InputError::Unavailable)?;
        let spares = mapping.spares();
        Ok(Self {
            conn,
            root,
            mapping,
            borrowed: Vec::new(),
            spares,
            down: Vec::new(),
        })
    }

    fn press(&mut self, code: Keycode, down: bool) -> Result<(), InputError> {
        fake(&self.conn, self.root, code, down).ok_or(InputError::Refused)?;
        if down {
            self.down.push(code);
        } else {
            self.down.retain(|c| *c != code);
        }
        Ok(())
    }

    /// A round trip: everything was handled by the server.
    fn sync(&self) -> Result<(), InputError> {
        self.conn
            .get_input_focus()
            .ok()
            .and_then(|c| c.reply().ok())
            .map(drop)
            .ok_or(InputError::Refused)
    }

    pub fn release_held_modifiers(&mut self) -> Result<(), InputError> {
        release_held(&self.conn, self.root).ok_or(InputError::Refused)?;
        self.sync()
    }

    pub fn combo(&mut self, combo: &KeyCombo) -> Result<(), InputError> {
        let (modifiers, key) = self.mapping.combo_codes(combo)?;
        for m in &modifiers {
            self.press(*m, true)?;
        }
        if let Some(code) = key {
            self.press(code, true)?;
            self.press(code, false)?;
        }
        for m in modifiers.iter().rev() {
            self.press(*m, false)?;
        }
        self.sync()
    }

    pub fn char(&mut self, c: char) -> Result<(), InputError> {
        let sym = Keysym::from_char(c).raw();
        if sym == 0 {
            return Err(InputError::NoSuchKey);
        }
        let (code, modifiers) = match self.mapping.char_codes(sym) {
            Some(found) => found,
            None => (self.borrow(sym)?, Vec::new()),
        };
        for m in &modifiers {
            self.press(*m, true)?;
        }
        self.press(code, true)?;
        self.press(code, false)?;
        for m in modifiers.iter().rev() {
            self.press(*m, false)?;
        }
        self.sync()
    }

    /// Maps a spare key code to `keysym`, at both levels.
    fn borrow(&mut self, keysym: u32) -> Result<Keycode, InputError> {
        if let Some(b) = self.borrowed.iter().find(|b| b.keysym == keysym) {
            return Ok(b.code);
        }
        let code = match self.spares.pop() {
            Some(code) => code,
            None if self.borrowed.is_empty() => return Err(InputError::NoSuchKey),
            // Every spare one is lent: the oldest is mapped again, once the
            // keys already sent had time to be read.
            None => {
                std::thread::sleep(SETTLE);
                self.borrowed.remove(0).code
            }
        };
        self.remap(code, keysym)?;
        self.borrowed.push(Borrowed { code, keysym });
        // The applications read the new mapping when told: a moment.
        std::thread::sleep(MAPPED);
        Ok(code)
    }

    fn remap(&self, code: Keycode, keysym: u32) -> Result<(), InputError> {
        let per = u8::try_from(self.mapping.per).unwrap_or(1);
        let mut symbols = vec![0_u32; self.mapping.per];
        if keysym != 0 {
            symbols[0] = keysym;
            if let Some(second) = symbols.get_mut(1) {
                *second = keysym;
            }
        }
        self.conn
            .change_keyboard_mapping(1, code, per, &symbols)
            .ok()
            .and_then(|c| c.check().ok())
            .ok_or(InputError::Refused)?;
        self.sync()
    }

    pub fn end_text(&mut self) {
        if self.borrowed.is_empty() {
            return;
        }
        // Typed keys are handled before the key codes go back.
        std::thread::sleep(SETTLE);
        for b in std::mem::take(&mut self.borrowed) {
            let _ = self.remap(b.code, 0);
            self.spares.push(b.code);
        }
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        for code in std::mem::take(&mut self.down) {
            let _ = fake(&self.conn, self.root, code, false);
        }
        self.end_text();
        let _ = self.sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_found_by_column() {
        let mapping = Mapping {
            min: 8,
            per: 4,
            symbols: [
                [0x61, 0x41, 0, 0], // a A
                [0x26, 0x31, 0, 0], // & 1
                [0, 0, 0, 0],       // spare
                [0xffe1, 0, 0, 0],  // Shift
                [0x2f, 0x3f, 0, 0], // / ?
            ]
            .concat(),
        };
        assert_eq!(mapping.find(0x61, &[0, 1]), Some((8, 0)));
        assert_eq!(mapping.find(0x31, &[0, 1]), Some((9, 1)));
        assert_eq!(mapping.find(0x3f, &[0]), None);
        assert_eq!(mapping.spares(), [10]);
        assert_eq!(keysym(Key::Function(12)), 0xffc9);
        assert_eq!(keysym(Key::Char('/')), 0x2f);
    }
}
