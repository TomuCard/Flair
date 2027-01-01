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
    /// The snippet was copied: another window took the focus, or its keys
    /// were refused.
    SnippetNotPasted,
    /// The snippet was copied: the application runs as administrator.
    SnippetElevated,
    /// An account of the vault was not typed, or not to the end.
    VaultNotTyped,
    /// Sign-in on two pages: the identifier was typed, the password is in
    /// the clipboard for the next page.
    VaultPasswordCopied,
    /// The snippet was neither pasted nor copied.
    ClipboardUnavailable,
    /// The global shortcut could not be registered at startup.
    HotkeyUnavailable,
    /// `config.toml`, a theme or a language file has an error.
    ConfigInvalid,
    /// The last update did not start: the previous version is back.
    UpdateRolledBack,
    /// A macro stopped on an error, or could not start.
    MacroFailed,
    /// A macro ended with `stop("message")`.
    MacroMessage,
    /// A macro stopped by Flair's global shortcut (said in Flair, shown).
    MacroStopped,
    /// The global shortcut of a macro could not be registered.
    MacroHotkeyUnavailable,
    /// Wayland: the user refused the keyboard to the macros.
    KeyboardNotAllowed,
    /// Wayland on GNOME: Flair's extension waits for the next session.
    ShellExtensionPending,
}

impl NoticeKind {
    /// The problem has its own row in Flair for as long as it exists: the
    /// notice is only its alert.
    pub fn is_lasting(self) -> bool {
        matches!(self, Self::HotkeyUnavailable | Self::ConfigInvalid)
    }

    /// True only for a moment: never kept for the next time Flair shows.
    pub fn is_passing(self) -> bool {
        self == Self::VaultPasswordCopied
    }
}

/// What a click on the notification opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeTarget {
    /// A query to write in the field (`> raccourci`).
    Query(String),
    /// The rows of the configuration errors (empty field).
    ConfigIssues,
    /// A macro, at a line of its script (its editor; its row until the
    /// editor exists).
    Macro { id: String, line: Option<usize> },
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
