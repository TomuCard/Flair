//! Wayland portals, in a real GNOME session (Ubuntu 24.04, 26.04; not WSLg,
//! which has neither the portals nor GNOME Shell). Run from a terminal of
//! the session:
//!
//! `cargo test -p flair-platform --test wayland_portal -- --ignored --nocapture --test-threads 1`
//!
//! The token is kept in `/tmp/flair-portal-test`: GNOME asks the first time
//! only. Delete that folder to see the question again.
#![cfg(target_os = "linux")]
#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use flair_core::macros::keys::KeyCombo;
use flair_platform::input::{self, Keyboard};

fn data_dir() -> PathBuf {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("debug")
        .with_test_writer()
        .try_init();
    let dir = std::env::temp_dir().join("flair-portal-test");
    input::set_data_dir(dir.clone());
    dir
}

/// Opens the RemoteDesktop session (GNOME asks the first time), sends a
/// lone `Shift` (harmless anywhere), and closes it. The token is saved.
#[test]
#[ignore = "needs a real GNOME Wayland session"]
fn the_keyboard_goes_through_the_remote_desktop_portal() {
    let dir = data_dir();
    assert!(
        std::env::var_os("WAYLAND_DISPLAY").is_some(),
        "not a Wayland session"
    );
    assert!(input::uses_portal());
    assert!(input::can_send_keys(), "no RemoteDesktop portal");
    let asked = Instant::now();
    let mut keyboard = Keyboard::open().expect("the session starts (answer the question)");
    println!("session started in {} ms", asked.elapsed().as_millis());
    keyboard
        .combo(&KeyCombo::parse("shift").expect("combo"))
        .expect("Shift sent");
    drop(keyboard);
    let token = dir.join("remote-desktop.token");
    let saved = std::fs::read_to_string(&token).unwrap_or_default();
    println!(
        "token saved: {}",
        !saved.trim().is_empty() && saved.trim() != "refused"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&token).map(|m| m.permissions().mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o600), "the token is private");
    }
}

/// A second session with the token: GNOME must not ask again (it starts
/// in well under a second when nobody has to answer).
#[test]
#[ignore = "needs a real GNOME Wayland session, after the test above"]
fn the_token_avoids_asking_again() {
    data_dir();
    let asked = Instant::now();
    let keyboard = Keyboard::open().expect("the session starts");
    let took = asked.elapsed();
    drop(keyboard);
    println!("second session started in {} ms", took.as_millis());
    assert!(
        took < Duration::from_secs(2),
        "GNOME seems to have asked again"
    );
}

/// The text typed, in the window that has the focus 3 s after the start
/// (open a text editor and click in it): ASCII, accents of the layout, and
/// characters it lacks (`NoSuchKey`: Flair pastes those).
#[test]
#[ignore = "needs a real GNOME Wayland session and a text editor"]
fn text_is_typed_by_keysyms() {
    data_dir();
    println!("click in a text editor: typing in 3 s");
    std::thread::sleep(Duration::from_secs(3));
    let mut keyboard = Keyboard::open().expect("the session starts");
    // As `macros.type_delay`: `FLAIR_TYPE_DELAY` ms (5 by default).
    let delay = Duration::from_millis(
        std::env::var("FLAIR_TYPE_DELAY")
            .ok()
            .and_then(|d| d.parse().ok())
            .unwrap_or(5),
    );
    let mut missing = String::new();
    let line = format!("{} ms: azerty QWERTY 123 éèàç €@#\n", delay.as_millis());
    for c in line.chars() {
        if keyboard.can_type(c) {
            keyboard.char(c).expect("typed");
            std::thread::sleep(delay);
        } else {
            missing.push(c);
        }
    }
    for c in "→ ü ñ 😀".chars() {
        if keyboard.can_type(c) {
            keyboard.char(c).expect("typed");
        } else {
            missing.push(c);
        }
    }
    println!("missing from the layout: {missing:?}");
}
