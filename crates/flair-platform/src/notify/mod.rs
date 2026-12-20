//! System notifications: native ones, silent, a single one at a time (a new
//! one replaces the previous one).
//!
//! - Linux: `org.freedesktop.Notifications` (see `linux.rs`);
//! - Windows: WinRT toasts (see `windows.rs`).
//!
//! Sending never blocks: what happens next comes back as an [`Event`]. The
//! logs only hold the kind of a notice, never its text.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use std::sync::Arc;

use flair_core::notice::Notice;

const URI_PREFIX: &str = "flair:notice/";

/// What happened to the notice number `n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The system accepted it.
    Sent(u64),
    /// Nothing is shown: no notification service, or it refused.
    Unsent(u64),
    /// The user clicked on the notification.
    Clicked(u64),
}

/// Called from any thread.
pub type Callback = Arc<dyn Fn(Event) + Send + Sync>;

pub trait Notifier: Send {
    /// Shows `notice`, replacing the previous notification of Flair.
    fn send(&self, notice: &Notice, n: u64);
    /// Removes the notification, if there is still one.
    fn withdraw(&self);
}

/// Sends nothing (tests, development screenshots).
pub struct Silent;

impl Notifier for Silent {
    fn send(&self, _notice: &Notice, _n: u64) {}
    fn withdraw(&self) {}
}

/// The notifications of this system. Nothing is opened before the first one.
pub fn system(callback: Callback) -> Box<dyn Notifier> {
    #[cfg(target_os = "linux")]
    return Box::new(linux::Linux::new(callback));
    #[cfg(windows)]
    return Box::new(windows::Windows::new(callback));
}

/// What a click on the notification number `n` opens (Windows).
pub fn uri(n: u64) -> String {
    format!("{URI_PREFIX}{n}")
}

/// The number in `flair:notice/<n>`. Any program or web page may open such an
/// address: nothing else is accepted.
pub fn parse_uri(uri: &str) -> Option<u64> {
    let digits = uri.strip_prefix(URI_PREFIX)?;
    digits
        .bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| digits.parse().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_notice_numbers_are_read_from_addresses() {
        assert_eq!(parse_uri(&uri(1_797_530_708_123)), Some(1_797_530_708_123));
        for refused in [
            "flair:",
            "flair:notice/",
            "flair:notice/+1",
            "flair:notice/-1",
            "flair:notice/1/2",
            "flair:notice/1 --quit",
            "flair:notice/99999999999999999999999",
            "flair:quit",
            "https://example.com/notice/1",
            "1",
        ] {
            assert_eq!(parse_uri(refused), None, "{refused}");
        }
    }
}
