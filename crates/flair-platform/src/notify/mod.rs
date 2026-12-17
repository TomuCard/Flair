//! System notifications: native ones, silent, a single one at a time (a new
//! one replaces the previous one).
//!
//! - Linux: `org.freedesktop.Notifications` (see `linux.rs`);
//! - Windows: not yet, every notice is reported as not sent.
//!
//! Sending never blocks: what happens next comes back as an [`Event`]. The
//! logs only hold the kind of a notice, never its text.

#[cfg(target_os = "linux")]
mod linux;

use std::sync::Arc;

use flair_core::notice::Notice;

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
    #[cfg(not(target_os = "linux"))]
    return Box::new(Unavailable(callback));
}

#[cfg(not(target_os = "linux"))]
struct Unavailable(Callback);

#[cfg(not(target_os = "linux"))]
impl Notifier for Unavailable {
    fn send(&self, notice: &Notice, n: u64) {
        tracing::info!(kind = ?notice.kind, "notifications are not supported here yet");
        (self.0)(Event::Unsent(n));
    }

    fn withdraw(&self) {}
}
