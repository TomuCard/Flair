//! Keyword expansion end to end on X11: the keys of a keyword are typed
//! (XTEST) in a test window, the observer tells it, and the paste erases it.
//! Needs an X server and no Wayland variable:
//! `env -u WAYLAND_DISPLAY cargo test -p flair-platform --test x11_expansion -- --ignored`.
#![cfg(target_os = "linux")]
#![allow(clippy::expect_used)]

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use flair_core::settings::config::ExpansionMode;
use flair_core::snippets::keywords::Rules;
use flair_platform::expansion::{self, Settings};
use flair_platform::paste::{self, Job, PasteError};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, PropMode, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

const BACKSPACE: u32 = 0xff08;
const LEFT: u32 = 0xff51;
const RIGHT: u32 = 0xff53;

struct Editor {
    conn: RustConnection,
    min: u8,
    per: usize,
    symbols: Vec<u32>,
}

/// Gives the keyboard to the window and announces it, as a window manager
/// does. The test windows are left alone by the real one, whose focus
/// depends on what the user is doing.
fn activate(conn: &RustConnection, root: u32, window: u32) {
    let atom = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")
        .expect("request")
        .reply()
        .expect("reply")
        .atom;
    conn.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)
        .expect("focus")
        .check()
        .expect("focus");
    conn.change_property32(PropMode::REPLACE, root, atom, AtomEnum::WINDOW, &[window])
        .expect("property")
        .check()
        .expect("property");
    std::thread::sleep(Duration::from_millis(200));
}

impl Editor {
    fn open(class: &str) -> Self {
        let (conn, screen) = x11rb::connect(None).expect("X server");
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let map = conn
            .get_keyboard_mapping(min, max - min + 1)
            .expect("request")
            .reply()
            .expect("reply");
        let root = conn.setup().roots[screen].root;
        let id = conn.generate_id().expect("id");
        let aux = CreateWindowAux::new()
            .override_redirect(1)
            .event_mask(EventMask::KEY_PRESS);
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
            &aux,
        )
        .expect("window");
        conn.change_property8(
            PropMode::REPLACE,
            id,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            format!("{class}\0{class}\0").as_bytes(),
        )
        .expect("class");
        conn.map_window(id).expect("map");
        activate(&conn, root, id);
        Self {
            conn,
            min,
            per: usize::from(map.keysyms_per_keycode),
            symbols: map.keysyms,
        }
    }

    /// Types characters of the first two levels of the layout.
    fn type_text(&self, text: &str) {
        let find = |symbol: u32| {
            self.symbols
                .chunks(self.per)
                .enumerate()
                .find_map(|(i, s)| {
                    let level = s.iter().take(2).position(|s| *s == symbol)?;
                    Some((self.min + u8::try_from(i).expect("small"), level == 1))
                })
                .expect("on the layout")
        };
        let press = |kind: u8, code: u8| {
            self.conn
                .xtest_fake_input(kind, code, 0, x11rb::NONE, 0, 0, 0)
                .expect("fake input");
        };
        let shift = find(0xffe1).0;
        for c in text.chars() {
            let (code, shifted) = find(u32::from(c));
            if shifted {
                press(2, shift);
            }
            press(2, code);
            press(3, code);
            if shifted {
                press(3, shift);
            }
        }
        self.conn.flush().expect("flush");
    }

    /// Symbols received until nothing comes for a while.
    fn keys(&self) -> Vec<u32> {
        let mut keys = Vec::new();
        let mut last = Instant::now();
        while last.elapsed() < Duration::from_millis(300) {
            match self.conn.poll_for_event().expect("event") {
                Some(Event::KeyPress(e)) => {
                    last = Instant::now();
                    keys.push(self.symbols[usize::from(e.detail - self.min) * self.per]);
                }
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        keys
    }
}

fn settings(mode: ExpansionMode) -> Settings {
    Settings {
        rules: Rules {
            keywords: vec![(";adr".into(), "adr".into())],
            mode,
            within_words: false,
        },
        excluded: vec!["keepassxc".into()],
    }
}

/// One test: the windows share the focus and the keyboard.
#[test]
#[ignore = "needs an X11 server"]
fn a_typed_keyword_is_replaced() {
    let (tx, rx) = mpsc::channel();
    let observe = |mode| {
        let tx = tx.clone();
        expansion::start(
            settings(mode),
            Arc::new(move |typed| {
                let _ = tx.send(typed);
            }),
        )
        .expect("observer")
    };
    let wait = || rx.recv_timeout(Duration::from_secs(2)).expect("keyword");
    let quiet = || rx.recv_timeout(Duration::from_millis(300)).is_err();
    let job = |typed| Job {
        plain: "1 rue".into(),
        html: None,
        left_presses: 0,
        restore: false,
        delay: Duration::ZERO,
        typed: Some(typed),
    };
    let count = |keys: &[u32], key| keys.iter().filter(|k| **k == key).count();

    let observer = observe(ExpansionMode::Immediate);
    let editor = Editor::open("flair-test-editor");
    let before = expansion::keystrokes();
    editor.type_text("le ;adr");
    let typed = wait();
    assert_eq!((typed.id.as_str(), typed.erase), ("adr", 4));
    assert!(expansion::keystrokes() >= before + 7);
    editor.keys();
    let window = typed.window;
    assert_eq!(paste::paste(&window, job(typed)), Ok(()));
    let keys = editor.keys();
    assert_eq!(count(&keys, BACKSPACE), 4);
    assert_eq!(count(&keys, 0x76), 1);

    // Typing went on: nothing is erased.
    editor.type_text(" ;adr");
    let typed = wait();
    editor.type_text("x");
    std::thread::sleep(Duration::from_millis(50));
    editor.keys();
    assert_eq!(paste::paste(&window, job(typed)), Err(PasteError::TypedOn));
    assert!(editor.keys().is_empty());

    // Not at the start of a word; not once stopped.
    editor.type_text("mot;adr");
    assert!(quiet());
    drop(observer);
    std::thread::sleep(Duration::from_millis(100));
    editor.type_text(" ;adr");
    assert!(quiet());

    // After a delimiter, which stays: stepped over, then back.
    let observer = observe(ExpansionMode::AfterDelimiter);
    // The observation starts on its thread.
    std::thread::sleep(Duration::from_millis(200));
    editor.type_text(" ;adr ");
    let typed = wait();
    assert!(typed.delimiter_kept);
    editor.keys();
    assert_eq!(paste::paste(&window, job(typed)), Ok(()));
    let keys = editor.keys();
    assert_eq!(count(&keys, LEFT), 1);
    assert_eq!(count(&keys, BACKSPACE), 4);
    assert_eq!(keys.last(), Some(&RIGHT));

    // Nothing in an excluded application.
    let vault = Editor::open("keepassxc");
    vault.type_text(";adr ");
    assert!(quiet());
    drop(observer);
}
