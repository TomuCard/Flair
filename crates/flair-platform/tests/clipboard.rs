//! The clipboard thread writes HTML with its plain text version. Needs a
//! desktop session (X11 or Windows): `cargo test -p flair-platform --test
//! clipboard -- --ignored`.

#![allow(clippy::expect_used, clippy::unwrap_used)]

#[test]
#[ignore = "needs a desktop session"]
fn html_and_plain_text_are_both_offered() {
    flair_platform::clipboard::set_html("<b>Jeanne</b> Martin".into(), "Jeanne Martin".into());
    // Read through the same thread: the write is done once it answers.
    assert_eq!(
        flair_platform::clipboard::text().as_deref(),
        Some("Jeanne Martin")
    );
    // Another application (another clipboard instance) sees both.
    let mut other = arboard::Clipboard::new().expect("clipboard");
    assert_eq!(other.get_text().expect("text"), "Jeanne Martin");
    let html = other.get().html().expect("html");
    assert!(html.contains("<b>Jeanne</b> Martin"), "{html}");

    flair_platform::clipboard::set_text("brut".into());
    assert_eq!(flair_platform::clipboard::text().as_deref(), Some("brut"));
}

/// Reads the clipboard as another application does.
#[cfg(target_os = "linux")]
fn xclip(target: &str) -> String {
    let output = std::process::Command::new("xclip")
        .args(["-o", "-selection", "clipboard", "-t", target])
        .output()
        .expect("xclip");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Times the clipboard thread went to sleep so far.
#[cfg(target_os = "linux")]
fn sleeps() -> u64 {
    let tasks = std::fs::read_dir("/proc/self/task").unwrap();
    let thread = tasks
        .flatten()
        .map(|t| t.path())
        .find(|t| std::fs::read_to_string(t.join("comm")).is_ok_and(|c| c.trim() == "clipboard"))
        .expect("clipboard thread");
    let status = std::fs::read_to_string(thread.join("status")).unwrap();
    let line = status
        .lines()
        .find_map(|l| l.strip_prefix("voluntary_ctxt_switches:"))
        .unwrap();
    line.trim().parse().unwrap()
}

/// X11 only, needs `xclip`. One test: the clipboard is shared.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs an X11 session"]
fn a_password_is_marked_hidden_and_cleared() {
    use flair_platform::clipboard;
    use std::time::Duration;

    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let secret =
        |text: &str, ms| clipboard::set_secret(text.to_owned().into(), Duration::from_millis(ms));
    clipboard::forget_secret(); // nothing copied: nothing happens

    // Other applications read it, with the mark the histories look for;
    // the rest of Flair does not.
    assert!(secret("hunter2", 1000));
    assert_eq!(xclip("UTF8_STRING"), "hunter2");
    assert!(xclip("TARGETS").contains("x-kde-passwordManagerHint"));
    assert_eq!(xclip("x-kde-passwordManagerHint"), "secret");
    assert_eq!(clipboard::text(), None);
    wait(200);
    // Cleared at the deadline, and the thread slept until then.
    let before = sleeps();
    wait(500);
    assert_eq!(sleeps(), before, "woken up before the deadline");
    wait(600);
    assert_eq!(xclip("UTF8_STRING"), "");
    let after = sleeps();
    wait(300);
    assert_eq!(sleeps(), after, "woken up after the deadline");

    // Something else copied meanwhile stays, and is not a password.
    assert!(secret("hunter2", 300));
    let mut other = arboard::Clipboard::new().unwrap();
    other.set_text("mine").unwrap();
    wait(500);
    assert_eq!(clipboard::text().as_deref(), Some("mine"));

    // Forgotten when the vault closes, unless something else was copied.
    assert!(secret("hunter2", 60_000));
    clipboard::forget_secret();
    assert_eq!(xclip("UTF8_STRING"), "");
    assert!(secret("hunter2", 60_000));
    clipboard::set_text("mine".into());
    clipboard::forget_secret();
    assert_eq!(xclip("UTF8_STRING"), "mine");
}
