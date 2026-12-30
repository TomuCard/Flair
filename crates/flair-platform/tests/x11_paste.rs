//! Pasting end to end on X11: a test window has the focus, the snippet is
//! pasted into it, and the window reads the clipboard when it receives
//! `Ctrl+V`, as an application does. Needs an X server
//! and no Wayland variable:
//! `env -u WAYLAND_DISPLAY cargo test -p flair-platform --test x11_paste -- --ignored`.
#![cfg(target_os = "linux")]
#![allow(clippy::expect_used)]

use std::time::{Duration, Instant};

use flair_platform::clipboard;
use flair_platform::paste::{self, Job, PasteError, Target};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, KeyButMask, PropMode,
    WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

struct TestWindow {
    conn: RustConnection,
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

impl TestWindow {
    fn open(class: &str) -> Self {
        let (conn, screen) = x11rb::connect(None).expect("X server");
        let screen = &conn.setup().roots[screen];
        let root = screen.root;
        let id = conn.generate_id().expect("id");
        conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            id,
            screen.root,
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
        conn.map_window(id).expect("map");
        activate(&conn, root, id);
        Self { conn }
    }

    /// Keys received until nothing comes for a while: (keysym, modifiers),
    /// with the clipboard read at each `v`.
    fn keys(&self) -> Vec<(u32, KeyButMask, Option<String>)> {
        let mut keys = Vec::new();
        let mut last = Instant::now();
        while last.elapsed() < Duration::from_millis(400) {
            let Some(event) = self.conn.poll_for_event().expect("event") else {
                std::thread::sleep(Duration::from_millis(5));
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
                let sym = map.keysyms[0];
                let text = (sym == 0x76)
                    .then(|| arboard::Clipboard::new().ok()?.get_text().ok())
                    .flatten();
                keys.push((sym, e.state, text));
            }
        }
        keys
    }
}

fn job(left_presses: usize) -> Job {
    Job {
        plain: "Bonjour  !".into(),
        html: None,
        left_presses,
        restore: true,
        delay: Duration::from_millis(50),
        typed: None,
    }
}

/// One test: they share the focus and the clipboard.
#[test]
#[ignore = "needs an X11 server"]
fn a_snippet_is_pasted_and_the_clipboard_restored() {
    const V: u32 = 0x76;
    const LEFT: u32 = 0xff51;

    // An ordinary application, the `Shift` of the user still held.
    clipboard::set_text("avant".into());
    let editor = TestWindow::open("flair-test-editor");
    let Some(Target::Window(target)) = paste::target() else {
        panic!("no target");
    };
    paste::focus(&target);
    let shift = {
        let setup = editor.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let map = editor
            .conn
            .get_keyboard_mapping(min, max - min + 1)
            .expect("request")
            .reply()
            .expect("reply");
        let per = usize::from(map.keysyms_per_keycode);
        let i = map
            .keysyms
            .chunks(per)
            .position(|s| s.contains(&0xffe1))
            .expect("shift");
        min + u8::try_from(i).expect("small")
    };
    editor
        .conn
        .xtest_fake_input(2, shift, 0, x11rb::NONE, 0, 0, 0)
        .expect("shift held");
    editor.conn.flush().expect("flush");
    let paster = std::thread::spawn(move || paste::paste(&target, job(2)));
    let keys = editor.keys();
    assert_eq!(paster.join().expect("thread"), Ok(()));
    let v = keys.iter().find(|k| k.0 == V).expect("Ctrl+V received");
    assert!(v.1.contains(KeyButMask::CONTROL) && !v.1.contains(KeyButMask::SHIFT));
    assert_eq!(v.2.as_deref(), Some("Bonjour  !"));
    assert_eq!(keys.iter().filter(|k| k.0 == LEFT).count(), 2);
    assert_eq!(clipboard::text().as_deref(), Some("avant"));

    // Something copied before the restoration: left alone.
    let paster = std::thread::spawn(move || paste::paste(&target, job(0)));
    std::thread::sleep(Duration::from_millis(250));
    clipboard::set_text("entre-temps".into());
    assert_eq!(paster.join().expect("thread"), Ok(()));
    assert_eq!(clipboard::text().as_deref(), Some("entre-temps"));
    editor.keys();

    // A password copied before: put back as a password, out of the
    // histories, and still cleared in time.
    let password = zeroize::Zeroizing::new(String::from("PASS-zebre"));
    assert!(clipboard::set_secret(password, Duration::from_secs(3)));
    let copied = Instant::now();
    let paster = std::thread::spawn(move || paste::paste(&target, job(0)));
    let keys = editor.keys();
    assert_eq!(paster.join().expect("thread"), Ok(()));
    let v = keys.iter().find(|k| k.0 == V).expect("Ctrl+V received");
    assert_eq!(v.2.as_deref(), Some("Bonjour  !"));
    let raw = || arboard::Clipboard::new().ok()?.get_text().ok();
    // First: answered once the clipboard was put back.
    assert_eq!(clipboard::text(), None, "hidden from the rest of Flair");
    assert_eq!(raw().as_deref(), Some("PASS-zebre"));
    assert!(
        copied.elapsed() < Duration::from_secs(3),
        "too slow to tell"
    );
    std::thread::sleep(Duration::from_secs(4).saturating_sub(copied.elapsed()));
    assert!(raw().unwrap_or_default().is_empty());

    // A terminal takes the focus: nothing is typed there for the editor,
    // and the snippet stays in the clipboard.
    let terminal = TestWindow::open("kitty");
    assert_eq!(paste::paste(&target, job(0)), Err(PasteError::NotFocused));
    assert!(terminal.keys().is_empty());
    assert_eq!(clipboard::text().as_deref(), Some("Bonjour  !"));

    // Terminals paste with Ctrl+Shift+V.
    let Some(Target::Window(target)) = paste::target() else {
        panic!("no target");
    };
    let paster = std::thread::spawn(move || paste::paste(&target, job(0)));
    let keys = terminal.keys();
    assert_eq!(paster.join().expect("thread"), Ok(()));
    let v = keys.iter().find(|k| k.0 == V).expect("Ctrl+Shift+V");
    assert!(v.1.contains(KeyButMask::CONTROL) && v.1.contains(KeyButMask::SHIFT));
    drop(terminal);

    // xterm has no such shortcut.
    let xterm = TestWindow::open("xterm");
    assert_eq!(paste::target(), None);
    drop(xterm);
}
