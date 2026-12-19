//! X11: the RECORD extension on its own connection, its thread blocked on
//! the reception; a second thread, blocked too, follows the active window
//! and the keyboard layout.

use std::sync::{Arc, Mutex};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::record::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _,
    CreateWindowAux, EventMask, KEY_PRESS_EVENT, KeyPressEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::x11_utils::TryParse;
use xkeysym::Keysym;

use super::{Key, Tracker};
use crate::paste;

const SHIFT: u16 = 1;
const LOCK: u16 = 1 << 1;
const CONTROL: u16 = 1 << 2;
const ALT: u16 = 1 << 3;
const NUM_LOCK: u16 = 1 << 4;
const SUPER: u16 = 1 << 6;
const ALT_GR: u16 = 1 << 7;

/// Symbols of each key, as the server gives them.
struct Keymap {
    min: u8,
    per: usize,
    symbols: Vec<u32>,
}

impl Keymap {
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

    fn symbol(&self, code: u8, column: usize) -> u32 {
        let key = usize::from(code.saturating_sub(self.min)) * self.per;
        if column >= self.per {
            return 0;
        }
        self.symbols.get(key + column).copied().unwrap_or(0)
    }

    /// The key as typed with these modifiers (bits of a key event). Columns:
    /// two levels of the first layout, two of the second one, then the AltGr
    /// levels of each.
    fn translate(&self, code: u8, state: u16) -> Key {
        let group = usize::from(state >> 13 & 1) * 2;
        let base = if state & ALT_GR != 0 && self.symbol(code, 4 + group) != 0 {
            4 + group
        } else {
            group
        };
        let low = Keysym::new(self.symbol(code, base));
        if low.is_modifier_key() || matches!(low.raw(), 0xfe01..=0xfe13 | 0xff7f) {
            return Key::Modifier;
        }
        if state & (CONTROL | ALT | SUPER) != 0 {
            return Key::Other;
        }
        if low.raw() == 0xff08 {
            return Key::Backspace;
        }
        let mut shifted = state & SHIFT != 0;
        let high = self.symbol(code, base + 1);
        if Keysym::new(high).is_keypad_key() {
            shifted ^= state & NUM_LOCK != 0;
        } else if state & LOCK != 0 && low.key_char().is_some_and(char::is_alphabetic) {
            shifted = !shifted;
        }
        let symbol = if shifted && high != 0 {
            high
        } else {
            low.raw()
        };
        if let Some(accent) = dead(symbol) {
            return Key::Dead(accent);
        }
        match Keysym::new(symbol).key_char() {
            Some(c) if !c.is_control() => Key::Char(c),
            _ => Key::Other,
        }
    }
}

/// Key symbol of a canonical key name (`flair_core::settings::Hotkey`).
pub fn key_code(key: &str) -> Option<u32> {
    crate::hotkey::x11::keysym(key)
}

/// The combining accent of a `dead_*` symbol.
fn dead(symbol: u32) -> Option<char> {
    Some(match symbol {
        0xfe50 => '\u{300}',
        0xfe51 => '\u{301}',
        0xfe52 => '\u{302}',
        0xfe53 => '\u{303}',
        0xfe57 => '\u{308}',
        0xfe5a => '\u{30C}',
        0xfe5b => '\u{327}',
        _ => return None,
    })
}

struct Shared {
    tracker: Tracker,
    keymap: Keymap,
}

pub struct Observer {
    control: Arc<RustConnection>,
    context: record::Context,
    waker: Window,
}

impl Drop for Observer {
    fn drop(&mut self) {
        // Ends the stream of the first thread, then wakes the second one up.
        let _ = self.control.record_disable_context(self.context);
        let _ = self.control.record_free_context(self.context);
        let event = ClientMessageEvent::new(32, self.waker, x11rb::NONE, [0_u32; 5]);
        let _ = self
            .control
            .send_event(false, self.waker, EventMask::NO_EVENT, event);
        let _ = self.control.flush();
    }
}

impl Observer {
    pub fn start(tracker: Tracker) -> Option<Self> {
        let started = Self::try_start(tracker);
        match &started {
            Some(_) => tracing::info!("expansion: observing the keyboard"),
            None => tracing::error!("expansion: cannot observe the keyboard (X11 RECORD)"),
        }
        started
    }

    fn try_start(tracker: Tracker) -> Option<Self> {
        let (control, screen) = RustConnection::connect(None).ok()?;
        let control = Arc::new(control);
        let (data, _) = RustConnection::connect(None).ok()?;
        control.record_query_version(1, 13).ok()?.reply().ok()?;
        let root = control.setup().roots.get(screen)?.root;
        let active = control
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom;

        // Keys and buttons pressed only: no wake-up when the mouse moves.
        let range = |event: u8| record::Range {
            device_events: record::Range8 {
                first: event,
                last: event,
            },
            ..Default::default()
        };
        let context = control.generate_id().ok()?;
        control
            .record_create_context(
                context,
                0,
                &[record::CS::ALL_CLIENTS.into()],
                &[range(KEY_PRESS_EVENT), range(BUTTON_PRESS_EVENT)],
            )
            .ok()?
            .check()
            .ok()?;

        control
            .change_window_attributes(
                root,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .ok()?
            .check()
            .ok()?;
        let waker = control.generate_id().ok()?;
        control
            .create_window(
                0,
                waker,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )
            .ok()?
            .check()
            .ok()?;

        let mut shared = Shared {
            tracker,
            keymap: Keymap::read(&control)?,
        };
        shared.focus_changed();
        let shared = Arc::new(Mutex::new(shared));

        let keys = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("expansion".into())
            .spawn(move || observe(&data, context, &keys))
            .ok()?;
        let conn = Arc::clone(&control);
        std::thread::Builder::new()
            .name("expansion-focus".into())
            .spawn(move || follow(&conn, active, waker, &shared))
            .ok()?;
        Some(Self {
            control,
            context,
            waker,
        })
    }
}

impl Shared {
    fn focus_changed(&mut self) {
        let (is_flair, target, names) = paste::describe_active();
        self.tracker.focus_changed(is_flair, target, &names);
    }
}

/// Until the context is disabled.
fn observe(data: &RustConnection, context: record::Context, shared: &Mutex<Shared>) {
    let Ok(replies) = data.record_enable_context(context) else {
        return;
    };
    for reply in replies {
        let Ok(reply) = reply else { break };
        // 0: from the server (then the start and the end of the stream).
        if reply.category != 0 || reply.client_swapped {
            continue;
        }
        let Ok(mut shared) = shared.lock() else { break };
        let mut rest = reply.data.as_slice();
        // Key and button events have the same layout.
        while let Ok((event, next)) = KeyPressEvent::try_parse(rest) {
            rest = next;
            match event.response_type & 0x7f {
                KEY_PRESS_EVENT => {
                    let state = u16::from(event.state);
                    super::key_down(
                        shared.keymap.symbol(event.detail, 0),
                        super::Mods {
                            ctrl: state & CONTROL != 0,
                            alt: state & ALT != 0,
                            shift: state & SHIFT != 0,
                            super_key: state & SUPER != 0,
                        },
                    );
                    let key = shared.keymap.translate(event.detail, event.state.into());
                    shared.tracker.key(key);
                }
                // Not the wheel: the cursor stays where it is.
                BUTTON_PRESS_EVENT if event.detail <= 3 => shared.tracker.clicked(),
                _ => {}
            }
        }
    }
    tracing::info!("expansion: stopped");
}

fn follow(conn: &RustConnection, active: u32, waker: Window, shared: &Mutex<Shared>) {
    while let Ok(event) = conn.wait_for_event() {
        match event {
            Event::ClientMessage(e) if e.window == waker => break,
            Event::PropertyNotify(e) if e.atom == active => {
                if let Ok(mut s) = shared.lock() {
                    s.focus_changed();
                }
            }
            Event::MappingNotify(_) => {
                if let Some(keymap) = Keymap::read(conn)
                    && let Ok(mut s) = shared.lock()
                {
                    s.keymap = keymap;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_translated_with_their_modifiers() {
        let keymap = Keymap {
            min: 8,
            per: 8,
            symbols: [
                // a A, then AltGr æ Æ
                [0x61, 0x41, 0x61, 0x41, 0xe6, 0xc6, 0, 0],
                // dead circumflex and diaeresis
                [0xfe52, 0xfe57, 0xfe52, 0xfe57, 0, 0, 0, 0],
                // & 1 (French digits row: Caps Lock does not shift here)
                [0x26, 0x31, 0x26, 0x31, 0, 0, 0, 0],
                // keypad 7
                [0xff95, 0xffb7, 0xff95, 0xffb7, 0, 0, 0, 0],
                [0xff08, 0xff08, 0xff08, 0xff08, 0, 0, 0, 0],
                [0xffe1, 0, 0xffe1, 0, 0, 0, 0, 0],
                // Enter, Left
                [0xff0d, 0, 0xff0d, 0, 0, 0, 0, 0],
                [0xff51, 0, 0xff51, 0, 0, 0, 0, 0],
            ]
            .concat(),
        };
        let t = |code, state| keymap.translate(code, state);
        assert_eq!(t(8, 0), Key::Char('a'));
        assert_eq!(t(8, SHIFT), Key::Char('A'));
        assert_eq!(t(8, LOCK), Key::Char('A'));
        assert_eq!(t(8, LOCK | SHIFT), Key::Char('a'));
        assert_eq!(t(8, ALT_GR), Key::Char('æ'));
        assert_eq!(t(8, CONTROL), Key::Other);
        assert_eq!(t(9, 0), Key::Dead('\u{302}'));
        assert_eq!(t(9, SHIFT), Key::Dead('\u{308}'));
        assert_eq!(t(10, LOCK), Key::Char('&'));
        assert_eq!(t(11, NUM_LOCK), Key::Char('7'));
        assert_eq!(t(11, 0), Key::Other);
        assert_eq!(t(12, 0), Key::Backspace);
        assert_eq!(t(13, 0), Key::Modifier);
        assert_eq!(t(14, 0), Key::Other);
        assert_eq!(t(15, 0), Key::Other);
    }
}
