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
    Html { html: String, plain: String },
    GetText(Sender<Option<String>>),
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
            for request in rx {
                let result = match request {
                    Request::Text(text) => clipboard.set_text(text),
                    Request::Html { html, plain } => clipboard.set_html(html, Some(plain)),
                    Request::GetText(reply) => {
                        let _ = reply.send(clipboard.get_text().ok());
                        Ok(())
                    }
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
