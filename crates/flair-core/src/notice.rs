//! Notices: a problem, or something the user must do, told while Flair is
//! hidden. The same object becomes a system notification or a row of Flair.
//!
//! Notifications are shown on the lock screen and kept by the system: a
//! notice never holds the text of a snippet, the clipboard, anything typed,
//! nor a window title.

/// What happened: stable names, for the logs and the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// `> notifications test`.
    Test,
}

/// What a click on the notification opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeTarget {
    /// A query to write in the field (`> raccourci`).
    Query(String),
    /// The rows of the configuration errors (empty field).
    ConfigIssues,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    /// Translated, one short line.
    pub title: String,
    /// Translated, one or two sentences.
    pub body: Option<String>,
    /// `None`: a click only shows Flair, with the notice as a row.
    pub target: Option<NoticeTarget>,
}
