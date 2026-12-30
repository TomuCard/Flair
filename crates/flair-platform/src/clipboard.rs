//! The clipboard, with HTML: a formatted snippet is copied as HTML and as
//! plain text at once, and the target application takes what it reads.
//!
//! One `arboard` clipboard lives for the whole life of Flair, on its own
//! thread, started at the first use: on X11 the copied text only exists as
//! long as its owner answers the other applications. The thread sleeps on
//! its channel between requests (no wake-up).
//!
//! Passwords ([`set_secret`]) are kept out of the clipboard histories, never
//! given to the rest of Flair, and cleared after a delay: the thread then
//! wakes up once, at that moment.
//!
//! Privacy: contents are never logged.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

/// A password was copied since the start.
static USED: AtomicBool = AtomicBool::new(false);
/// Flair does not wait longer than that to close.
const FORGET_TIMEOUT: Duration = Duration::from_secs(2);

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
    Secret {
        text: Zeroizing<String>,
        clear_after: Duration,
        done: Sender<bool>,
    },
    ForgetSecret(Sender<()>),
}

/// The text replaced by a snippet being pasted.
struct Replaced {
    previous: Zeroizing<String>,
    /// It is a password, to clear at that moment.
    secret_until: Option<Instant>,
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

/// The password in the clipboard. Not the password itself: on Windows the
/// count of the clipboard, elsewhere a fingerprint under a random key.
struct Secret {
    #[cfg(windows)]
    mark: Mark,
    #[cfg(not(windows))]
    mark: (std::hash::RandomState, u64),
    until: Instant,
}

impl Secret {
    /// Right after `text` was written.
    #[cfg(windows)]
    fn new(clipboard: &mut arboard::Clipboard, _text: &str, until: Instant) -> Option<Self> {
        let mark = Mark::new(clipboard)?;
        Some(Self { mark, until })
    }

    #[cfg(not(windows))]
    fn new(_: &mut arboard::Clipboard, text: &str, until: Instant) -> Option<Self> {
        use std::hash::BuildHasher;
        let state = std::hash::RandomState::new();
        let hash = state.hash_one(text);
        Some(Self {
            mark: (state, hash),
            until,
        })
    }

    /// Nothing else was copied since.
    #[cfg(windows)]
    fn is_there(&self, clipboard: &mut arboard::Clipboard) -> bool {
        Mark::new(clipboard).as_ref() == Some(&self.mark)
    }

    #[cfg(not(windows))]
    fn is_there(&self, clipboard: &mut arboard::Clipboard) -> bool {
        use std::hash::BuildHasher;
        let (state, hash) = &self.mark;
        let text = clipboard.get_text().map(Zeroizing::new);
        text.is_ok_and(|text| state.hash_one(text.as_str()) == *hash)
    }
}

/// Copies a password: out of the clipboard histories, and out of the
/// synchronization between devices of Windows.
fn write_secret(
    clipboard: &mut arboard::Clipboard,
    text: &str,
    until: Instant,
) -> Result<Secret, arboard::Error> {
    #[cfg(windows)]
    {
        use arboard::SetExtWindows;
        clipboard
            .set()
            .exclude_from_monitoring()
            .exclude_from_history()
            .exclude_from_cloud()
            .text(text)?;
    }
    #[cfg(target_os = "linux")]
    {
        use arboard::SetExtLinux;
        clipboard.set().exclude_from_history().text(text)?;
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    clipboard.set_text(text)?;
    match Secret::new(clipboard, text, until) {
        Some(secret) => Ok(secret),
        // It could not be found again to be cleared: not left there.
        None => {
            clipboard.clear()?;
            Err(arboard::Error::ClipboardNotSupported)
        }
    }
}

/// Empties the clipboard if it still holds the password.
fn clear_secret(
    clipboard: &mut arboard::Clipboard,
    secret: &mut Option<Secret>,
) -> Result<(), arboard::Error> {
    match secret.take() {
        Some(s) if s.is_there(clipboard) => clipboard.clear(),
        _ => Ok(()),
    }
}

/// Waits for the next request, or for the moment to clear the password
/// (`None`).
fn next_request(requests: &Receiver<Request>, until: Option<Instant>) -> Option<Option<Request>> {
    let Some(until) = until else {
        return requests.recv().ok().map(Some);
    };
    match requests.recv_timeout(until.saturating_duration_since(Instant::now())) {
        Ok(request) => Some(Some(request)),
        Err(RecvTimeoutError::Timeout) => Some(None),
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

fn replace_content(
    clipboard: &mut arboard::Clipboard,
    replaced: &mut Option<Replaced>,
    secret: Option<Secret>,
    plain: String,
    html: Option<String>,
    keep: bool,
) -> Result<(), arboard::Error> {
    let pending = replaced.take();
    let previous = if keep {
        match pending {
            // Two snippets pasted in a row: the text before the first one.
            Some(r) if Mark::new(clipboard).as_ref() == Some(&r.mark) => {
                Some((r.previous, r.secret_until))
            }
            _ => {
                let secret_until = secret.filter(|s| s.is_there(clipboard)).map(|s| s.until);
                let text = clipboard.get_text().ok().map(Zeroizing::new);
                text.filter(|t| !t.is_empty()).map(|t| (t, secret_until))
            }
        }
    } else {
        None
    };
    match html {
        Some(html) => clipboard.set_html(html, Some(plain))?,
        None => clipboard.set_text(plain)?,
    }
    *replaced = previous.and_then(|(previous, secret_until)| {
        Some(Replaced {
            previous,
            secret_until,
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
            let mut secret: Option<Secret> = None;
            while let Some(request) = next_request(&rx, secret.as_ref().map(|s| s.until)) {
                let Some(request) = request else {
                    if let Err(e) = clear_secret(&mut clipboard, &mut secret) {
                        tracing::warn!(error = %e, "cannot clear the copied password");
                    }
                    continue;
                };
                let result = match request {
                    Request::Text(text) => clipboard.set_text(text),
                    Request::Html { html, plain } => clipboard.set_html(html, Some(plain)),
                    Request::GetText(reply) => {
                        // A password is not for snippets nor macros.
                        let hidden = secret.as_ref().is_some_and(|s| s.is_there(&mut clipboard));
                        let text = (!hidden).then(|| clipboard.get_text().ok()).flatten();
                        let _ = reply.send(text);
                        Ok(())
                    }
                    Request::Secret {
                        text,
                        clear_after,
                        done,
                    } => {
                        let until = Instant::now() + clear_after;
                        let written = write_secret(&mut clipboard, &text, until);
                        let _ = done.send(written.is_ok());
                        written.map(|written| {
                            secret = Some(written);
                            replaced = None;
                        })
                    }
                    Request::ForgetSecret(done) => {
                        // Also the one a snippet being pasted would put back.
                        replaced = replaced.take().filter(|r| r.secret_until.is_none());
                        let result = clear_secret(&mut clipboard, &mut secret);
                        let _ = done.send(());
                        result
                    }
                    Request::Replace {
                        plain,
                        html,
                        keep,
                        done,
                    } => {
                        let result = replace_content(
                            &mut clipboard,
                            &mut replaced,
                            secret.take(),
                            plain,
                            html,
                            keep,
                        );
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
                            match r.secret_until {
                                None => clipboard.set_text(r.previous.as_str()),
                                Some(until) if until <= Instant::now() => clipboard.clear(),
                                Some(until) => write_secret(&mut clipboard, &r.previous, until)
                                    .map(|written| secret = Some(written)),
                            }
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

/// Copies a password: kept out of the clipboard histories, and cleared after
/// `clear_after` unless something else was copied. Waits until it is
/// written; false when it could not be.
pub fn set_secret(text: Zeroizing<String>, clear_after: Duration) -> bool {
    USED.store(true, Ordering::SeqCst);
    let (done, answer) = channel();
    send(Request::Secret {
        text,
        clear_after,
        done,
    });
    answer.recv().unwrap_or(false)
}

/// Clears the password copied, if the clipboard still holds it (the vault
/// closes, or Flair: Windows keeps the clipboard after the end of a
/// program). Waits until it is done; does nothing when no password was
/// copied.
pub fn forget_secret() {
    if !USED.load(Ordering::SeqCst) {
        return; // never starts the thread for that
    }
    let (done, answer) = channel();
    send(Request::ForgetSecret(done));
    let _ = answer.recv_timeout(FORGET_TIMEOUT);
}

/// The text in the clipboard; `None` when it is empty, holds no text or
/// holds a password. Waits for the clipboard thread.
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
