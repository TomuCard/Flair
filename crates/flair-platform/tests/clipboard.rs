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
