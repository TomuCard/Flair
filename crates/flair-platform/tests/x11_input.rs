//! Keys and text of the macros end to end on X11: a test window has the
//! focus, receives a combination and a typed text (accents and a character
//! missing from the layout included), and its keys are read back. Needs an
//! X server and no Wayland variable:
//! `env -u WAYLAND_DISPLAY cargo test -p flair-platform --test x11_input -- --ignored`.
#![cfg(target_os = "linux")]
#![allow(clippy::expect_used)]

use std::time::{Duration, Instant};

use flair_core::macros::keys::KeyCombo;
use flair_platform::focus;
use flair_platform::input::Keyboard;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, KeyButMask, PropMode,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use xkeysym::Keysym;

struct TestWindow {
    conn: RustConnection,
}

impl TestWindow {
    fn open(class: &str, title: &str) -> Self {
        let (conn, screen) = x11rb::connect(None).expect("X server");
        let screen = &conn.setup().roots[screen];
        let root = screen.root;
        let id = conn.generate_id().expect("id");
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            id,
            root,
            0,
            0,
            300,
            200,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .background_pixel(screen.white_pixel)
                .override_redirect(1)
                .event_mask(EventMask::KEY_PRESS),
        )
        .expect("window");
        let class = format!("{class}\0{class}\0");
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            class.as_bytes(),
        )
        .expect("class");
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            title.as_bytes(),
        )
        .expect("title");
        conn.map_window(id).expect("map");
        let active = conn
            .intern_atom(false, b"_NET_ACTIVE_WINDOW")
            .expect("request")
            .reply()
            .expect("reply")
            .atom;
        conn.set_input_focus(InputFocus::PARENT, id, x11rb::CURRENT_TIME)
            .expect("focus")
            .check()
            .expect("focus");
        conn.change_property32(PropMode::REPLACE, root, active, AtomEnum::WINDOW, &[id])
            .expect("property")
            .check()
            .expect("property");
        std::thread::sleep(Duration::from_millis(200));
        Self { conn }
    }

    /// The characters typed (by the layout of the moment), and the
    /// modifiers of each key, until nothing comes for a while.
    fn received(&self) -> Vec<(Option<char>, u32, KeyButMask)> {
        let mut keys = Vec::new();
        let mut last = Instant::now();
        while last.elapsed() < Duration::from_millis(600) {
            let Some(event) = self.conn.poll_for_event().expect("event") else {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            };
            if let Event::KeyPress(e) = event {
                last = Instant::now();
                let map = self
                    .conn
                    .get_keyboard_mapping(e.detail, 1)
                    .expect("request")
                    .reply()
                    .expect("reply");
                let state = u16::from(e.state);
                let shift = usize::from(state & 1 != 0);
                // AltGr (ISO_Level3_Shift) is Mod5 on usual layouts.
                let column = if state & (1 << 7) != 0 {
                    4 + shift
                } else {
                    shift
                };
                let sym = map
                    .keysyms
                    .get(column)
                    .copied()
                    .filter(|s| *s != 0)
                    .unwrap_or(map.keysyms[0]);
                // Modifiers pressed with the keys say nothing alone.
                let base = Keysym::new(map.keysyms[0]);
                if !base.is_modifier_key() && base.raw() != 0xfe03 {
                    keys.push((Keysym::new(sym).key_char(), sym, e.state));
                }
            }
        }
        keys
    }
}

/// One test: they share the focus.
#[test]
#[ignore = "needs an X11 server"]
fn keys_and_text_reach_the_active_window() {
    let window = TestWindow::open("flair-test-input", "Saisie — test");
    let active = focus::active().expect("active window");
    assert_eq!(active.names(), ["flair-test-input", "flair-test-input"]);
    assert_eq!(active.title, "Saisie — test");
    assert!(!active.is_flair);

    let typing = std::thread::spawn(|| {
        let mut keyboard = Keyboard::open().expect("XTEST");
        keyboard.release_held_modifiers().expect("released");
        keyboard
            .combo(&KeyCombo::parse("ctrl+shift+t").expect("combo"))
            .expect("sent");
        // `—` and `€` are on no usual layout: borrowed key codes.
        for c in "Pâte à crêpes — 3 €".chars() {
            keyboard.char(c).expect("typed");
        }
        keyboard.end_text();
    });
    let keys = window.received();
    typing.join().expect("thread");

    let (c, _, state) = keys.first().copied().expect("a key");
    // The T key, Shift held.
    assert_eq!(c, Some('T'));
    assert!(state.contains(KeyButMask::CONTROL) && state.contains(KeyButMask::SHIFT));
    let text: String = keys[1..].iter().filter_map(|k| k.0).collect();
    assert_eq!(text, "Pâte à crêpes — 3 €");
}

#[test]
#[ignore = "needs an X11 server"]
fn the_stop_key_is_seen_unless_flair_sends_it() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let pressed = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&pressed);
    let key = flair_core::settings::Hotkey::parse_single("Escape").expect("key");
    let watch = flair_platform::expansion::watch_stop_key(
        &key,
        Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .expect("watched");
    let escape = KeyCombo::parse("escape").expect("combo");
    let mut keyboard = Keyboard::open().expect("XTEST");
    // As the user would press it (XTEST is not told apart on X11).
    keyboard.combo(&escape).expect("sent");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(pressed.load(Ordering::SeqCst), 1);
    // Sent by a macro: not a stop.
    let suspension = flair_platform::expansion::suspend();
    keyboard.combo(&escape).expect("sent");
    std::thread::sleep(Duration::from_millis(200));
    drop(suspension);
    assert_eq!(pressed.load(Ordering::SeqCst), 1);
    // With a modifier, another combination.
    keyboard
        .combo(&KeyCombo::parse("ctrl+escape").expect("combo"))
        .expect("sent");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(pressed.load(Ordering::SeqCst), 1);
    drop(watch);
    keyboard.combo(&escape).expect("sent");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(pressed.load(Ordering::SeqCst), 1);
}
