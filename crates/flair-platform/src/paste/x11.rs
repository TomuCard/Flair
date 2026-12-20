//! X11: `_NET_ACTIVE_WINDOW` and the XTEST extension. One short connection
//! per operation: nothing stays open at rest.

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, InputFocus, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, Window as XWindow,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use super::{Keys, PasteError, Target, Window};
use crate::hotkey::x11::keycode_for;

/// Terminals where `Ctrl+V` is not "paste" but `Ctrl+Shift+V` is. Parts of
/// `WM_CLASS`, in lowercase.
const TERMINALS: [&str; 18] = [
    "gnome-terminal",
    // Application ids on Wayland (GNOME extension).
    "org.gnome.terminal",
    "org.gnome.console",
    "kgx",
    "ptyxis",
    "konsole",
    "yakuake",
    "xfce4-terminal",
    "mate-terminal",
    "lxterminal",
    "qterminal",
    "tilix",
    "terminator",
    "guake",
    "alacritty",
    "kitty",
    "wezterm",
    "ghostty",
];

/// No shortcut pastes the clipboard there by default: copy only.
const NO_PASTE: [&str; 3] = ["xterm", "uxterm", "urxvt"];

const KEYSYM_V: u32 = 0x76;
const KEYSYM_LEFT: u32 = 0xff51;
const KEYSYM_RIGHT: u32 = 0xff53;
const KEYSYM_BACKSPACE: u32 = 0xff08;
const KEYSYM_CONTROL: u32 = 0xffe3;
const KEYSYM_SHIFT: u32 = 0xffe1;

struct X {
    conn: RustConnection,
    root: XWindow,
}

impl X {
    fn connect() -> Option<Self> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(Self { conn, root })
    }

    fn atom(&self, name: &str) -> Option<Atom> {
        let reply = self.conn.intern_atom(false, name.as_bytes()).ok()?;
        Some(reply.reply().ok()?.atom)
    }

    fn values(&self, window: XWindow, property: &str, kind: AtomEnum) -> Vec<u32> {
        let read = || {
            let atom = self.atom(property)?;
            let reply = self
                .conn
                .get_property(false, window, atom, kind, 0, 32)
                .ok()?
                .reply()
                .ok()?;
            Some(reply.value32()?.collect())
        };
        read().unwrap_or_default()
    }

    fn active(&self) -> Option<XWindow> {
        self.values(self.root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW)
            .first()
            .copied()
            .filter(|w| *w != x11rb::NONE)
    }

    /// `WM_CLASS` (instance and class), in lowercase.
    fn class(&self, window: XWindow) -> String {
        self.conn
            .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.value).to_lowercase())
            .unwrap_or_default()
    }

    /// The desktop or a panel: nothing to paste into.
    fn is_shell(&self, window: XWindow) -> bool {
        let types = self.values(window, "_NET_WM_WINDOW_TYPE", AtomEnum::ATOM);
        ["_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK"]
            .iter()
            .any(|t| self.atom(t).is_some_and(|a| types.contains(&a)))
    }
}

pub fn target() -> Option<Target> {
    let x = X::connect()?;
    let window = x.active()?;
    x.target(window)
}

pub fn describe_active() -> (bool, Option<Target>, Vec<String>) {
    let described = || {
        let x = X::connect()?;
        let window = x.active()?;
        let names = x
            .class(window)
            .split('\0')
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect();
        Some((x.pid(window) == std::process::id(), x.target(window), names))
    };
    described().unwrap_or_default()
}

impl X {
    fn pid(&self, window: XWindow) -> u32 {
        self.values(window, "_NET_WM_PID", AtomEnum::CARDINAL)
            .first()
            .copied()
            .unwrap_or(0)
    }

    fn target(&self, window: XWindow) -> Option<Target> {
        let x = self;
        let pid = x.pid(window);
        if pid == std::process::id() || x.is_shell(window) {
            return None;
        }
        let class = x.class(window);
        let shift = is_one_of(&class, &TERMINALS);
        if !shift && is_one_of(&class, &NO_PASTE) {
            return None;
        }
        Some(Target::Window(Window {
            id: window as usize,
            pid,
            shift,
        }))
    }
}

/// `names`: those of `WM_CLASS`, in lowercase.
pub fn keys_for(names: &[String]) -> super::PasteKeys {
    let joined: String = names.iter().map(|n| format!("{n}\0")).collect();
    if is_one_of(&joined, &TERMINALS) {
        super::PasteKeys::CtrlShiftV
    } else if is_one_of(&joined, &NO_PASTE) {
        super::PasteKeys::TypeInstead
    } else {
        super::PasteKeys::CtrlV
    }
}

/// `class`: the two names of `WM_CLASS`, each ended by a NUL.
fn is_one_of(class: &str, names: &[&str]) -> bool {
    class
        .split('\0')
        .any(|part| names.iter().any(|n| part.contains(n)))
}

pub fn focus(window: &Window) {
    let Ok(id) = XWindow::try_from(window.id) else {
        return;
    };
    let Some(x) = X::connect() else { return };
    let send = || {
        let atom = x.atom("_NET_ACTIVE_WINDOW")?;
        // Source 2: asked by the user, so no focus-stealing prevention.
        let event = ClientMessageEvent::new(32, id, atom, [2_u32, x11rb::CURRENT_TIME, 0, 0, 0]);
        x.conn
            .send_event(
                false,
                x.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )
            .ok()?
            .check()
            .ok()
    };
    if send().is_none() {
        tracing::debug!("the target window cannot be activated");
    }
}

pub fn is_focused(window: &Window) -> bool {
    X::connect().is_some_and(|x| {
        // The window manager may announce the window before the keyboard
        // really goes there: nothing focused means keys would be lost.
        let focused = x
            .conn
            .get_input_focus()
            .ok()
            .and_then(|c| c.reply().ok())
            .is_some_and(|r| r.focus != XWindow::from(u8::from(InputFocus::NONE)));
        focused && x.active().is_some_and(|w| w as usize == window.id)
    })
}

pub fn send_paste(window: &Window, keys: Keys) -> Result<(), PasteError> {
    let x = X::connect().ok_or(PasteError::Keys)?;
    type_paste(&x, window.shift, keys).ok_or(PasteError::Keys)
}

fn type_paste(x: &X, shift: bool, keys: Keys) -> Option<()> {
    let conn = &x.conn;
    conn.xtest_get_version(2, 2).ok()?.reply().ok()?;
    let control = keycode_for(conn, KEYSYM_CONTROL)?;
    let shift_key = keycode_for(conn, KEYSYM_SHIFT)?;
    // Without a `v` on the layout (Cyrillic…), applications look at the key
    // where the Latin layout has it.
    let v = keycode_for(conn, KEYSYM_V).unwrap_or(55);
    let left = keycode_for(conn, KEYSYM_LEFT)?;
    let right = keycode_for(conn, KEYSYM_RIGHT)?;
    let backspace = keycode_for(conn, KEYSYM_BACKSPACE)?;
    let press = |code: u8, down: bool| {
        let kind = if down {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        conn.xtest_fake_input(kind, code, x11rb::CURRENT_TIME, x.root, 0, 0, 0)
            .ok()
            .map(drop)
    };
    // The modifiers still held (the `Ctrl` of `Ctrl+Enter`) are released.
    crate::input::imp::release_held(conn, x.root)?;
    let tap = |code: u8, times: usize| {
        for _ in 0..times {
            press(code, true)?;
            press(code, false)?;
        }
        Some(())
    };
    tap(left, keys.left_before())?;
    tap(backspace, keys.erase)?;
    press(control, true)?;
    if shift {
        press(shift_key, true)?;
    }
    press(v, true)?;
    press(v, false)?;
    if shift {
        press(shift_key, false)?;
    }
    press(control, false)?;
    tap(left, keys.left_presses)?;
    tap(right, keys.right_after())?;
    // A round trip: everything was handled before the connection closes.
    conn.get_input_focus().ok()?.reply().ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminals_are_known_by_their_class() {
        assert!(is_one_of(
            "gnome-terminal-server\0gnome-terminal\0",
            &TERMINALS
        ));
        assert!(is_one_of("org.wezfurlong.wezterm\0", &TERMINALS));
        assert!(!is_one_of("gedit\0gedit\0", &TERMINALS));
        assert!(is_one_of("xterm\0xterm\0", &NO_PASTE));
        assert!(!is_one_of("", &NO_PASTE));
    }
}
