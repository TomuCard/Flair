//! The clipboard, with HTML: a formatted snippet is copied as HTML and as
//! plain text at once, and the target application takes what it reads.
//!
//! One `arboard` clipboard lives for the whole life of Flair, on its own
//! thread, started at the first use: on X11 the copied text only exists as
//! long as its owner answers the other applications. The thread sleeps on
//! its channel between requests (no wake-up).
//!
//! Privacy: contents are never logged.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

enum Request {
    Text(String),
    Html {
        html: String,
        plain: String,
    },
    GetText(Sender<Option<String>>),
    Replace {
        plain: String,
        html: Option<String>,
        keep: bool,
        done: Sender<bool>,
    },
    KeepReplaced,
    RestoreReplaced,
    Write {
        plain: String,
        html: Option<String>,
        done: Sender<Option<u64>>,
    },
    Mark(Sender<Option<u64>>),
}

/// The text replaced by a snippet being pasted.
struct Replaced {
    previous: String,
    /// Tells whether the clipboard still holds the snippet.
    mark: Mark,
}

/// Windows counts the changes of the clipboard.
#[cfg(windows)]
#[derive(PartialEq)]
struct Mark(u32);

#[cfg(windows)]
impl Mark {
    fn value(&self) -> u64 {
        u64::from(self.0)
    }
}

#[cfg(not(windows))]
impl Mark {
    fn value(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.0.hash(&mut hasher);
        hasher.finish()
    }
}

#[cfg(windows)]
impl Mark {
    fn new(_: &mut arboard::Clipboard) -> Option<Self> {
        // SAFETY: no arguments.
        let n = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
        (n != 0).then_some(Self(n))
    }
}

/// Elsewhere the content itself is compared.
#[cfg(not(windows))]
#[derive(PartialEq)]
struct Mark(String);

#[cfg(not(windows))]
impl Mark {
    fn new(clipboard: &mut arboard::Clipboard) -> Option<Self> {
        clipboard.get_text().ok().map(Self)
    }
}

fn replace_content(
    clipboard: &mut arboard::Clipboard,
    replaced: &mut Option<Replaced>,
    plain: String,
    html: Option<String>,
    keep: bool,
) -> Result<(), arboard::Error> {
    let pending = replaced.take();
    let previous = if keep {
        match pending {
            // Two snippets pasted in a row: the text before the first one.
            Some(r) if Mark::new(clipboard).as_ref() == Some(&r.mark) => Some(r.previous),
            _ => clipboard.get_text().ok().filter(|t| !t.is_empty()),
        }
    } else {
        None
    };
    match html {
        Some(html) => clipboard.set_html(html, Some(plain))?,
        None => clipboard.set_text(plain)?,
    }
    *replaced = previous.and_then(|previous| {
        Some(Replaced {
            previous,
            mark: Mark::new(clipboard)?,
        })
    });
    Ok(())
}

fn sender() -> Option<Sender<Request>> {
    static SENDER: OnceLock<Mutex<Option<Sender<Request>>>> = OnceLock::new();
    let slot = SENDER.get_or_init(|| Mutex::new(start()));
    slot.lock().ok()?.clone()
}

fn start() -> Option<Sender<Request>> {
    let (tx, rx) = channel::<Request>();
    let spawned = std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let mut clipboard = match arboard::Clipboard::new() {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!(error = %e, "no clipboard");
                    return;
                }
            };
            let mut replaced: Option<Replaced> = None;
            for request in rx {
                let result = match request {
                    Request::Text(text) => clipboard.set_text(text),
                    Request::Html { html, plain } => clipboard.set_html(html, Some(plain)),
                    Request::GetText(reply) => {
                        let _ = reply.send(clipboard.get_text().ok());
                        Ok(())
                    }
                    Request::Replace {
                        plain,
                        html,
                        keep,
                        done,
                    } => {
                        let result =
                            replace_content(&mut clipboard, &mut replaced, plain, html, keep);
                        let _ = done.send(result.is_ok());
                        result
                    }
                    Request::KeepReplaced => {
                        replaced = None;
                        Ok(())
                    }
                    Request::Write { plain, html, done } => {
                        let written = match html {
                            Some(html) => clipboard.set_html(html, Some(plain)),
                            None => clipboard.set_text(plain),
                        };
                        let mark = written
                            .is_ok()
                            .then(|| Mark::new(&mut clipboard).map(|m| m.value()))
                            .flatten();
                        let _ = done.send(mark);
                        written
                    }
                    Request::Mark(reply) => {
                        let _ = reply.send(Mark::new(&mut clipboard).map(|m| m.value()));
                        Ok(())
                    }
                    Request::RestoreReplaced => match replaced.take() {
                        // Something else was copied meanwhile: left alone.
                        Some(r) if Mark::new(&mut clipboard).as_ref() == Some(&r.mark) => {
                            clipboard.set_text(r.previous)
                        }
                        _ => Ok(()),
                    },
                };
                if let Err(e) = result {
                    tracing::warn!(error = %e, "cannot write to the clipboard");
                }
            }
        });
    match spawned {
        Ok(_) => Some(tx),
        Err(e) => {
            tracing::error!(error = %e, "cannot start the clipboard thread");
            None
        }
    }
}

fn send(request: Request) {
    if let Some(tx) = sender() {
        let _ = tx.send(request);
    }
}

/// Copies plain text.
pub fn set_text(text: String) {
    send(Request::Text(text));
}

/// Copies an HTML fragment with its plain text version.
pub fn set_html(html: String, plain: String) {
    send(Request::Html { html, plain });
}

/// The text in the clipboard; `None` when it is empty or holds no text.
/// Waits for the clipboard thread.
pub fn text() -> Option<String> {
    let tx = sender()?;
    let (reply, answer) = channel();
    tx.send(Request::GetText(reply)).ok()?;
    answer.recv().ok().flatten()
}

/// Copies a text about to be pasted; with `keep`, the text it replaces is
/// remembered for [`restore_replaced`]. Waits until it is written; false
/// when it could not be.
pub(crate) fn replace(plain: String, html: Option<String>, keep: bool) -> bool {
    let (done, answer) = channel();
    send(Request::Replace {
        plain,
        html,
        keep,
        done,
    });
    answer.recv().unwrap_or(false)
}

/// The paste failed: the snippet stays in the clipboard.
pub(crate) fn keep_replaced() {
    send(Request::KeepReplaced);
}

/// Puts the text replaced by [`replace`] back, if the clipboard still holds
/// the snippet.
pub(crate) fn restore_replaced() {
    send(Request::RestoreReplaced);
}

/// Writes the clipboard and waits until it is written. Returns what tells
/// this content ([`mark`]); `None` when it could not be written.
pub fn write(plain: String, html: Option<String>) -> Option<u64> {
    let (done, answer) = channel();
    send(Request::Write { plain, html, done });
    answer.recv().ok().flatten()
}

/// Tells the content of the clipboard: the same as [`write`] returned as
/// long as nothing else was copied since.
pub fn mark() -> Option<u64> {
    let (reply, answer) = channel();
    send(Request::Mark(reply));
    answer.recv().ok().flatten()
}
