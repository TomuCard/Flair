//! Wayland: the XDG RemoteDesktop portal, keyboard only.
//!
//! A session is opened at the first key of a macro and closed at its end:
//! nothing stays open at rest. The first time, the desktop asks the user
//! (GNOME: « Allow remote interaction? »); its restore token (portal
//! version 2, `persist_mode = 2`) is kept in the data folder so it does not
//! ask again, even after a reboot. A token serves once: every session gives
//! the next one. Never exported, never logged.
//!
//! Keys are key codes, found in the current layout read through XWayland
//! (which follows the compositor's), with Shift and AltGr pressed by Flair,
//! as under X11. Keysyms were tried first: GNOME 46 drops those missing
//! from the layout, and the keys it shifts itself came after the next ones
//! (`123 é` typed `12é3`). A character the layout lacks answers
//! `NoSuchKey`, and the caller pastes it. Without XWayland, keysyms remain.
//!
//! Privacy: neither the keys nor the token are logged.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use flair_core::macros::keys::KeyCombo;
use xkeysym::Keysym;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::InputError;
use super::imp::{ALT_L, CONTROL_L, Layout, SHIFT_L, SUPER_L, keysym};
use crate::portal::{self, block_on};

const INTERFACE: &str = "org.freedesktop.portal.RemoteDesktop";
/// `types` of `SelectDevices`: the keyboard.
const KEYBOARD: u32 = 1;
/// `persist_mode`: until the user revokes it.
const PERSIST: u32 = 2;
/// The token's file, in the data folder; `REFUSED` in it when the user said no.
const TOKEN_FILE: &str = "remote-desktop.token";
const REFUSED_MARK: &str = "refused";
/// The user's answer to the desktop's question.
const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// One call of the portal.
const CALL_WAIT: Duration = Duration::from_secs(3);
/// The keys of a shortcut the user still holds: the portal cannot release
/// them (a virtual keyboard only releases its own keys), so Flair waits for
/// the hand to leave them.
const HELD_WAIT: Duration = Duration::from_millis(300);
/// Between two sends: IBus (Ubuntu's input method) mixes keys that come
/// with no gap at all (`123 é` typed `12é3` at 0 ms, right from 1 ms).
const MIN_GAP: Duration = Duration::from_millis(2);

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
/// The user refused (or revoked) the keyboard; `allow` forgets it.
static REFUSED: AtomicBool = AtomicBool::new(false);
static REFUSED_READ: OnceLock<()> = OnceLock::new();

/// Where the token is kept (Flair's data folder; portable mode included).
pub fn set_data_dir(dir: PathBuf) {
    let _ = DATA_DIR.set(dir);
}

fn token_path() -> Option<PathBuf> {
    DATA_DIR.get().map(|d| d.join(TOKEN_FILE))
}

fn read_token() -> Option<String> {
    let text = std::fs::read_to_string(token_path()?).ok()?;
    let token = text.trim();
    (!token.is_empty() && token != REFUSED_MARK).then(|| token.to_owned())
}

/// Writes the token (or the refusal), readable by the user alone.
fn write_token(content: &str) {
    let Some(path) = token_path() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let written = {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut f| f.write_all(content.as_bytes()))
    };
    if let Err(e) = written {
        tracing::warn!(error = %e, "remote desktop token not saved");
    }
}

fn forget_token() {
    if let Some(path) = token_path() {
        let _ = std::fs::remove_file(path);
    }
}

/// True when the user refused the keyboard (here or in an earlier run).
pub fn refused() -> bool {
    REFUSED_READ.get_or_init(|| {
        let marked = token_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .is_some_and(|t| t.trim() == REFUSED_MARK);
        if marked {
            REFUSED.store(true, Ordering::Release);
        }
    });
    REFUSED.load(Ordering::Acquire)
}

fn set_refused() {
    let _ = refused();
    REFUSED.store(true, Ordering::Release);
    write_token(REFUSED_MARK);
    tracing::info!("remote desktop: keyboard refused");
}

/// Forgets the token and a refusal: the desktop asks again at the next key.
pub fn allow() {
    let _ = refused();
    REFUSED.store(false, Ordering::Release);
    forget_token();
    tracing::info!("remote desktop: authorization forgotten");
}

/// The portal's version; 0 when the desktop lacks it (asked once).
pub fn version() -> u32 {
    static VERSION: OnceLock<u32> = OnceLock::new();
    *VERSION.get_or_init(|| {
        block_on(
            async {
                let connection = zbus::Connection::session().await.ok()?;
                portal::version(&connection, INTERFACE).await
            },
            Some(Duration::from_millis(500)),
        )
        .flatten()
        .unwrap_or(0)
    })
}

pub struct Keyboard {
    connection: zbus::Connection,
    session: OwnedObjectPath,
    /// Keys pressed and not yet released.
    down: Vec<Press>,
    /// The current layout, when XWayland gives it.
    layout: Option<Layout>,
    /// The end of the last send.
    last: Instant,
}

/// Why a session did not start.
enum Opening {
    Refused,
    Failed(String),
}

impl Keyboard {
    pub fn open() -> Result<Self, InputError> {
        if refused() {
            return Err(InputError::NotAllowed);
        }
        let version = version();
        if version == 0 {
            return Err(InputError::Unavailable);
        }
        let token = read_token();
        let opened = block_on(start(version, token), Some(ANSWER_WAIT));
        match opened {
            Some(Ok((connection, session, token))) => {
                match token {
                    Some(token) => write_token(&token),
                    None => forget_token(),
                }
                tracing::info!(version, "remote desktop session started");
                Ok(Self {
                    connection,
                    session,
                    down: Vec::new(),
                    layout: Layout::read(),
                    last: Instant::now(),
                })
            }
            Some(Err(Opening::Refused)) => {
                set_refused();
                Err(InputError::NotAllowed)
            }
            Some(Err(Opening::Failed(e))) => {
                tracing::warn!(error = %e, "remote desktop session not started");
                Err(InputError::Refused)
            }
            None => {
                tracing::warn!("remote desktop: no answer");
                Err(InputError::Refused)
            }
        }
    }

    /// Sends the keys in order, in one go.
    fn send(&mut self, events: &[(Press, bool)]) -> Result<(), InputError> {
        let since = self.last.elapsed();
        if since < MIN_GAP {
            std::thread::sleep(MIN_GAP - since);
        }
        let (connection, session) = (self.connection.clone(), self.session.clone());
        let list = events.to_vec();
        let sent = block_on(
            async move {
                for (key, pressed) in list {
                    let options: HashMap<&str, Value<'_>> = HashMap::new();
                    let (method, value) = match key {
                        Press::Code(code) => ("NotifyKeyboardKeycode", code),
                        Press::Sym(sym) => ("NotifyKeyboardKeysym", sym),
                    };
                    connection
                        .call_method(
                            Some(portal::DESTINATION),
                            portal::PATH,
                            Some(INTERFACE),
                            method,
                            &(
                                &session,
                                options,
                                i32::try_from(value).unwrap_or(0),
                                u32::from(pressed),
                            ),
                        )
                        .await?;
                }
                zbus::Result::Ok(())
            },
            Some(CALL_WAIT),
        );
        self.last = Instant::now();
        for &(key, pressed) in events {
            if pressed {
                self.down.push(key);
            } else {
                self.down.retain(|k| *k != key);
            }
        }
        match sent {
            Some(Ok(())) => Ok(()),
            Some(Err(e)) => {
                tracing::warn!(error = %e, "remote desktop refused a key");
                Err(InputError::Refused)
            }
            None => Err(InputError::Refused),
        }
    }

    pub fn release_held_modifiers(&mut self) -> Result<(), InputError> {
        std::thread::sleep(HELD_WAIT);
        Ok(())
    }

    pub fn combo(&mut self, combo: &KeyCombo) -> Result<(), InputError> {
        let (modifiers, key) = match &self.layout {
            Some(layout) => {
                let (modifiers, key) = layout.combo(combo)?;
                (
                    modifiers.into_iter().map(Press::x11).collect::<Vec<_>>(),
                    key.map(Press::x11),
                )
            }
            // No layout: keysyms, and the compositor finds the keys.
            None => (
                [
                    (combo.ctrl, CONTROL_L),
                    (combo.alt, ALT_L),
                    (combo.shift, SHIFT_L),
                    (combo.super_key, SUPER_L),
                ]
                .into_iter()
                .filter_map(|(on, sym)| on.then_some(Press::Sym(sym)))
                .collect(),
                combo.key.map(|k| Press::Sym(keysym(k))),
            ),
        };
        self.send(&sequence(&modifiers, key))
    }

    pub fn can_type(&self, c: char) -> bool {
        let sym = Keysym::from_char(c).raw();
        sym != 0 && self.layout.as_ref().is_none_or(|l| l.char(sym).is_some())
    }

    pub fn char(&mut self, c: char) -> Result<(), InputError> {
        let sym = Keysym::from_char(c).raw();
        if sym == 0 {
            return Err(InputError::NoSuchKey);
        }
        let events = match &self.layout {
            Some(layout) => {
                let (code, modifiers) = layout.char(sym).ok_or(InputError::NoSuchKey)?;
                let modifiers: Vec<Press> = modifiers.into_iter().map(Press::x11).collect();
                sequence(&modifiers, Some(Press::x11(code)))
            }
            None => sequence(&[], Some(Press::Sym(sym))),
        };
        self.send(&events)
    }
}

/// A key for the portal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    /// An evdev key code: the key itself, whatever the layout.
    Code(u32),
    /// A keysym: the compositor finds the key (and its level).
    Sym(u32),
}

impl Press {
    /// From an X key code (evdev + 8).
    fn x11(code: u8) -> Self {
        Self::Code(u32::from(code).saturating_sub(8))
    }
}

/// The modifiers pressed in order, the key pressed and released, the
/// modifiers released in the reverse order.
fn sequence(modifiers: &[Press], key: Option<Press>) -> Vec<(Press, bool)> {
    let mut events: Vec<(Press, bool)> = modifiers.iter().map(|m| (*m, true)).collect();
    if let Some(key) = key {
        events.push((key, true));
        events.push((key, false));
    }
    events.extend(modifiers.iter().rev().map(|m| (*m, false)));
    events
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let held: Vec<(Press, bool)> = self.down.iter().rev().map(|k| (*k, false)).collect();
        if !held.is_empty() {
            let _ = self.send(&held);
        }
        let (connection, session) = (self.connection.clone(), self.session.clone());
        block_on(
            async move { portal::close_session(&connection, &session).await },
            Some(CALL_WAIT),
        );
        tracing::info!("remote desktop session closed");
    }
}

/// `CreateSession`, `SelectDevices` (keyboard, with the token), `Start`:
/// the connection, the session and the next token.
async fn start(
    version: u32,
    token: Option<String>,
) -> Result<(zbus::Connection, OwnedObjectPath, Option<String>), Opening> {
    let failed = |e: zbus::Error| Opening::Failed(e.to_string());
    let connection = zbus::Connection::session().await.map_err(failed)?;
    portal::register_app_id(&connection).await;
    let proxy = zbus::Proxy::new(&connection, portal::DESTINATION, portal::PATH, INTERFACE)
        .await
        .map_err(failed)?;
    let pid = std::process::id();

    let handle = format!("flair_rd_{pid}");
    let mut options = portal::options(&handle);
    options.insert("session_handle_token", Value::from(handle.as_str()));
    let (code, results) = portal::request(&connection, &handle, async {
        proxy.call("CreateSession", &(options,)).await
    })
    .await
    .map_err(failed)?;
    let session = portal::session_handle(code, &results).map_err(failed)?;
    tracing::debug!("remote desktop: session created");

    let handle = format!("flair_rd_select_{pid}");
    let mut options = portal::options(&handle);
    options.insert("types", Value::from(KEYBOARD));
    if version >= 2 {
        options.insert("persist_mode", Value::from(PERSIST));
        if let Some(token) = token.as_deref() {
            options.insert("restore_token", Value::from(token));
        }
    }
    let (code, _) = portal::request(&connection, &handle, async {
        proxy.call("SelectDevices", &(&session, options)).await
    })
    .await
    .map_err(failed)?;
    tracing::debug!(code, "remote desktop: devices selected");
    if code != 0 {
        portal::close_session(&connection, &session).await;
        return Err(answer(code));
    }

    let handle = format!("flair_rd_start_{pid}");
    let options = portal::options(&handle);
    let (code, results) = portal::request(&connection, &handle, async {
        proxy.call("Start", &(&session, "", options)).await
    })
    .await
    .map_err(failed)?;
    let devices = number(&results, "devices").unwrap_or(0);
    tracing::debug!(code, devices, "remote desktop: started");
    if code != 0 || devices & KEYBOARD == 0 {
        portal::close_session(&connection, &session).await;
        return Err(if code == 0 {
            Opening::Refused
        } else {
            answer(code)
        });
    }
    let next = results
        .get("restore_token")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| String::try_from(v).ok());
    Ok((connection, session, next))
}

/// Code 1: the user said no; 2: the desktop failed.
fn answer(code: u32) -> Opening {
    if code == 1 {
        Opening::Refused
    } else {
        Opening::Failed(format!("portal answered {code}"))
    }
}

fn number(results: &HashMap<String, OwnedValue>, key: &str) -> Option<u32> {
    results
        .get(key)
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| u32::try_from(v).ok())
}
