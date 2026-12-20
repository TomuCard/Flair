//! Pasting into the application that had the focus before Flair: target
//! window noted when Flair shows, focus given back, `Ctrl+V` simulated, and
//! the previous clipboard text restored.
//!
//! Windows: `SendInput`. X11: the XTEST extension. Wayland lets no
//! application do either (nor know the active window): there is never a
//! target there, and snippets are copied.
//!
//! Privacy: neither the texts nor the names of the target are logged.

use std::time::Duration;

use crate::expansion::Typed;

#[cfg(windows)]
#[path = "windows.rs"]
pub(crate) mod imp;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod imp;

/// Above this, the `{cursor}` is not reached (that many `←` would be slow).
pub const MAX_LEFT_PRESSES: usize = 2000;

/// The previous clipboard text comes back this long after `Ctrl+V`: the
/// target reads the clipboard when it handles the keys, not when sent.
const RESTORE_DELAY: Duration = Duration::from_millis(500);

const OWN_KEYS_DELAY: Duration = Duration::from_millis(20);

/// The window that had the focus when Flair was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// `Ctrl+V` can be sent to it.
    Window(Window),
    /// It runs with more rights than Flair (administrator): Windows drops
    /// simulated keys without an error, so it is known beforehand.
    Elevated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// Native handle: `HWND`, or X11 window id.
    id: usize,
    /// Its process (Windows): a handle may be used again by another window.
    pid: u32,
    /// Pastes with `Ctrl+Shift+V` (X11 terminals).
    shift: bool,
}

#[cfg(test)]
impl Window {
    pub(crate) fn for_tests(id: usize) -> Self {
        Self {
            id,
            pid: 0,
            shift: false,
        }
    }
}

/// What to paste, and how.
#[derive(Debug, Clone)]
pub struct Job {
    pub plain: String,
    pub html: Option<String>,
    /// How many times `←` is pressed after pasting (`{cursor}`).
    pub left_presses: usize,
    /// Put the previous clipboard text back afterwards.
    pub restore: bool,
    /// Between giving the focus back and `Ctrl+V`.
    pub delay: Duration,
    /// The keyword this replaces (`snippets.expansion`).
    pub typed: Option<Typed>,
}

/// Keys to press around `Ctrl+V`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Keys {
    /// Characters erased first.
    erase: usize,
    /// They are before a delimiter: step over it, and back afterwards.
    delimiter: bool,
    left_presses: usize,
}

impl Keys {
    fn left_before(self) -> usize {
        usize::from(self.delimiter)
    }

    /// Back after the delimiter, unless the `{cursor}` is elsewhere.
    fn right_after(self) -> usize {
        usize::from(self.delimiter && self.left_presses == 0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasteError {
    #[error("the clipboard cannot be written")]
    Clipboard,
    #[error("the target window does not have the focus")]
    NotFocused,
    #[error("the keys cannot be simulated")]
    Keys,
    /// Something was typed after the keyword: it would not be erased right.
    #[error("typing went on after the keyword")]
    TypedOn,
}

/// How the clipboard is pasted into a window (macros).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteKeys {
    CtrlV,
    /// Terminals.
    CtrlShiftV,
    /// No shortcut pastes there (xterm, urxvt): the text is typed.
    TypeInstead,
}

/// The keys that paste into `window`.
pub fn keys_for(window: &crate::focus::ActiveWindow) -> PasteKeys {
    #[cfg(target_os = "linux")]
    {
        imp::keys_for(window.names())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        PasteKeys::CtrlV
    }
}

/// The window having the focus; `None` when nothing can be pasted there
/// (Flair itself, the desktop, the taskbar, xterm, Wayland…). Call it before
/// Flair takes the focus.
pub fn target() -> Option<Target> {
    if crate::window::is_wayland_session() {
        return None;
    }
    imp::target()
}

/// The active window, for the keyword expansion: whether it is Flair, the
/// target, and its names (`WM_CLASS`).
#[cfg(target_os = "linux")]
pub(crate) fn describe_active() -> (bool, Option<Target>, Vec<String>) {
    imp::describe_active()
}

/// Gives the focus back to the target. On Windows, only the process in the
/// foreground may do it: call it before hiding Flair's window.
pub fn focus(window: &Window) {
    imp::focus(window);
}

/// Copies, waits for the focus to be back (`focus` was called), pastes, then
/// restores the clipboard. Blocks for `job.delay` and half a second: call it
/// from its own thread. On error the snippet stays in the clipboard, unless it
/// replaced a keyword (nobody asked for a copy).
pub fn paste(window: &Window, job: Job) -> Result<(), PasteError> {
    if !crate::clipboard::replace(job.plain, job.html, job.restore) {
        return Err(PasteError::Clipboard);
    }
    std::thread::sleep(job.delay);
    let left = if job.left_presses > MAX_LEFT_PRESSES {
        tracing::info!(
            presses = job.left_presses,
            "cursor too far: left at the end"
        );
        0
    } else {
        job.left_presses
    };
    // The user may have moved to another window meanwhile: never type there.
    let keys = Keys {
        erase: job.typed.as_ref().map_or(0, |t| t.erase),
        delimiter: job.typed.as_ref().is_some_and(|t| t.delimiter_kept),
        left_presses: left,
    };
    let sent = if !imp::is_focused(window) {
        Err(PasteError::NotFocused)
    } else if job.typed.as_ref().is_some_and(|t| !t.is_current()) {
        Err(PasteError::TypedOn)
    } else {
        let suspension = crate::expansion::suspend();
        let sent = imp::send_paste(window, keys);
        // X11 tells our own keys to the observer a moment later.
        std::thread::sleep(OWN_KEYS_DELAY);
        drop(suspension);
        sent
    };
    if let Err(e) = sent {
        if job.typed.is_some() {
            crate::clipboard::restore_replaced();
        } else {
            crate::clipboard::keep_replaced();
        }
        return Err(e);
    }
    if job.restore {
        std::thread::sleep(RESTORE_DELAY);
        crate::clipboard::restore_replaced();
    }
    Ok(())
}
