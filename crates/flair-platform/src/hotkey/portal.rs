//! Wayland: the XDG GlobalShortcuts portal (GNOME 48+, KDE Plasma 5.27+,
//! Hyprland…). Applications cannot grab keys there: Flair asks the desktop to
//! bind its shortcuts (the desktop may show a confirmation and let the user
//! choose other keys), then listens to the `Activated` and `Deactivated`
//! signals. The D-Bus task sleeps until a signal arrives.
//!
//! One session holds every shortcut of Flair: its own (`toggle`) and the
//! macros' (`macro-<id>`). When the list changes, the session is closed and
//! a new one binds the whole list (a moment later, so a burst of changes
//! makes one session).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use flair_core::settings::Hotkey;
use futures_lite::StreamExt;
use tokio::sync::watch;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::gnome::KeyRepeat;
use super::{Callback, HotkeyError, keysym};

use crate::portal::{DESTINATION, PATH, register_app_id, request};

const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
/// Id of Flair's own shortcut.
const TOGGLE_ID: &str = "toggle";
/// Changes this close together make one session.
const SETTLE: Duration = Duration::from_millis(300);

/// A shortcut wanted from the portal.
#[derive(Clone)]
struct Shortcut {
    id: String,
    hotkey: Hotkey,
    description: String,
    on_press: Callback,
}

/// The shortcuts wanted, and the generation of the list: a session ends as
/// soon as a newer list exists.
struct Wanted {
    list: Mutex<Vec<Shortcut>>,
    generation: watch::Sender<u64>,
}

fn wanted() -> &'static Wanted {
    static WANTED: OnceLock<Wanted> = OnceLock::new();
    WANTED.get_or_init(|| Wanted {
        list: Mutex::new(Vec::new()),
        generation: watch::channel(0).0,
    })
}

/// Changes the list, then binds it again in a new session.
fn change(edit: impl FnOnce(&mut Vec<Shortcut>)) {
    let wanted = wanted();
    let Ok(mut list) = wanted.list.lock() else {
        return;
    };
    edit(&mut list);
    let snapshot = list.clone();
    drop(list);
    let mut generation = 0;
    wanted.generation.send_modify(|g| {
        *g += 1;
        generation = *g;
    });
    let Ok(runtime) = crate::dbus::runtime() else {
        return;
    };
    let repeat = key_repeat();
    runtime.spawn(async move {
        if let Err(e) = session(snapshot, generation, repeat).await {
            tracing::warn!(error = %e, "global shortcut portal");
        }
    });
}

/// Kept while Flair's shortcut is wanted; dropping it unbinds it.
pub struct Registration;

impl Drop for Registration {
    fn drop(&mut self) {
        change(|list| list.retain(|s| s.id != TOGGLE_ID));
    }
}

/// `Alt+Space` → `ALT+space` (shortcuts specification of the portals).
pub fn trigger(hotkey: &Hotkey) -> String {
    let mut parts = Vec::new();
    if hotkey.ctrl {
        parts.push("CTRL".to_owned());
    }
    if hotkey.alt {
        parts.push("ALT".to_owned());
    }
    if hotkey.shift {
        parts.push("SHIFT".to_owned());
    }
    if hotkey.super_key {
        parts.push("LOGO".to_owned());
    }
    let key = keysym(&hotkey.key);
    parts.push(key);
    parts.join("+")
}

/// True while the list is still the one of `generation`.
fn current(generation: u64) -> bool {
    *wanted().generation.borrow() == generation
}

/// What woke the session up.
enum Wake {
    Signal(Option<zbus::Message>),
    Deadline,
    Replaced,
}

/// Binds `list` and calls the callbacks until a newer list replaces it.
async fn session(
    list: Vec<Shortcut>,
    generation: u64,
    repeat: Option<(Duration, Duration)>,
) -> zbus::Result<()> {
    tokio::time::sleep(SETTLE).await;
    if !current(generation) || list.is_empty() {
        return Ok(());
    }
    let connection = zbus::Connection::session().await?;
    register_app_id(&connection).await;
    let portal = zbus::Proxy::new(&connection, DESTINATION, PATH, INTERFACE).await?;
    let pid = std::process::id();

    // 1. A session.
    let token = format!("flair_session_{pid}_{generation}");
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("session_handle_token", Value::from(token.as_str()));
    let (code, results) = request(&connection, &token, async {
        portal.call("CreateSession", &(options,)).await
    })
    .await?;
    let session = crate::portal::session_handle(code, &results)?;

    // 2. The shortcuts, with their preferred triggers (the desktop decides).
    let token = format!("flair_bind_{pid}_{generation}");
    let triggers: Vec<String> = list.iter().map(|s| trigger(&s.hotkey)).collect();
    let shortcuts: Vec<(&str, HashMap<&str, Value<'_>>)> = list
        .iter()
        .zip(&triggers)
        .map(|(s, preferred)| {
            let mut shortcut: HashMap<&str, Value<'_>> = HashMap::new();
            shortcut.insert("description", Value::from(s.description.as_str()));
            shortcut.insert("preferred_trigger", Value::from(preferred.as_str()));
            (s.id.as_str(), shortcut)
        })
        .collect();
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    let (code, _) = request(&connection, &token, async {
        portal
            .call("BindShortcuts", &(&session, shortcuts, "", options))
            .await
    })
    .await?;
    if code != 0 {
        crate::portal::close_session(&connection, &session).await;
        return Err(zbus::Error::Failure(format!("shortcuts refused ({code})")));
    }
    // Ids only: the triggers are the user's shortcuts.
    tracing::info!(
        count = list.len(),
        "global shortcuts bound through the portal"
    );

    // 3. Presses (`Activated`) and releases (`Deactivated`), until replaced.
    let mut presses: HashMap<&str, Presses> = list
        .iter()
        .map(|s| (s.id.as_str(), Presses::new(repeat)))
        .collect();
    let callback = |id: &str| {
        if let Some(s) = list.iter().find(|s| s.id == id) {
            (s.on_press)();
        }
    };
    let mut signals = portal.receive_all_signals().await?;
    let mut replaced = wanted().generation.subscribe();
    loop {
        let deadline = presses.values().filter_map(Presses::deadline).min();
        let signal = async { Wake::Signal(signals.next().await) };
        let timer = async {
            match deadline {
                Some(at) => {
                    tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
                    Wake::Deadline
                }
                None => std::future::pending().await,
            }
        };
        let newer = async {
            loop {
                if replaced.changed().await.is_err() || *replaced.borrow() != generation {
                    return Wake::Replaced;
                }
            }
        };
        let wake = futures_lite::future::or(newer, futures_lite::future::or(signal, timer)).await;
        let now = Instant::now();
        for (id, p) in &mut presses {
            if p.expired(now) {
                callback(id);
            }
        }
        let message = match wake {
            Wake::Replaced | Wake::Signal(None) => break,
            Wake::Deadline => continue,
            Wake::Signal(Some(message)) => message,
        };
        let header = message.header();
        let pressed = match header.member().map(|m| m.as_str()) {
            Some("Activated") => true,
            Some("Deactivated") => false,
            _ => continue,
        };
        let Ok((from, id, _time, _options)) =
            message
                .body()
                .deserialize::<(OwnedObjectPath, String, u64, HashMap<String, OwnedValue>)>()
        else {
            continue;
        };
        if from != session {
            continue;
        }
        let Some(p) = presses.get_mut(id.as_str()) else {
            continue;
        };
        let toggle = if pressed {
            p.pressed(now)
        } else {
            p.released()
        };
        if toggle {
            callback(&id);
        }
    }
    crate::portal::close_session(&connection, &session).await;
    Ok(())
}

/// Tells real presses from key repeats.
///
/// GNOME sends `Activated` again on every key repeat while the shortcut is
/// held, which made the window flicker. It sends `Deactivated` only when the
/// key is released while the modifiers are still down: released after `Alt`,
/// `Space` ends the shortcut without any signal. Without a `Deactivated`
/// since the previous `Activated`:
/// - one coming within `interval` of it is a repeat (nobody presses a key
///   twice in 100 ms);
/// - one coming about `delay` after it may be the first repeat, or the user
///   pressing again at that pace: it waits `interval`, and only counts as a
///   press when no repeat follows.
struct Presses {
    /// `(delay, interval)`; `None`: the desktop does not repeat keys.
    repeat: Option<(Duration, Duration)>,
    /// Last `Activated` (press or repeat) since the last `Deactivated`.
    last: Option<Instant>,
    /// A press that may be the first repeat, applied at this time unless a
    /// repeat comes first.
    pending: Option<Instant>,
}

/// Key repeat assumed when the desktop's is unknown (GNOME's default delay;
/// the margins below also cover KDE's 600 ms).
const DEFAULT_REPEAT: (Duration, Duration) =
    (Duration::from_millis(500), Duration::from_millis(30));
/// Timer and D-Bus latency around the expected time of a repeat.
const EARLY: Duration = Duration::from_millis(100);
const LATE: Duration = Duration::from_millis(200);
/// Latency allowed between two repeats, on top of `interval`.
const NEXT: Duration = Duration::from_millis(70);

impl Presses {
    fn new(repeat: Option<(Duration, Duration)>) -> Self {
        Self {
            repeat,
            last: None,
            pending: None,
        }
    }

    /// An `Activated`: true when it toggles the window now.
    fn pressed(&mut self, now: Instant) -> bool {
        let previous = self.last.replace(now);
        let (Some((delay, interval)), Some(previous)) = (self.repeat, previous) else {
            return true;
        };
        let gap = now.saturating_duration_since(previous);
        if gap <= interval + NEXT {
            // A repeat; a pending press before it was the first one.
            self.pending = None;
            false
        } else if gap + EARLY >= delay && gap <= delay + LATE {
            self.pending = Some(now + interval + NEXT);
            false
        } else {
            true
        }
    }

    /// A `Deactivated`: true when it applies a pending press (released before
    /// any repeat, so it was a real press).
    fn released(&mut self) -> bool {
        self.last = None;
        self.pending.take().is_some()
    }

    fn deadline(&self) -> Option<Instant> {
        self.pending
    }

    /// True when a pending press is due: no repeat followed it.
    fn expired(&mut self, now: Instant) -> bool {
        if self.pending.is_some_and(|due| now >= due) {
            self.pending = None;
            true
        } else {
            false
        }
    }
}

/// The desktop's key repeat: GNOME's settings, or a usual one.
fn key_repeat() -> Option<(Duration, Duration)> {
    static REPEAT: OnceLock<Option<(Duration, Duration)>> = OnceLock::new();
    *REPEAT.get_or_init(|| match super::gnome::key_repeat() {
        Some(KeyRepeat::Off) => None,
        Some(KeyRepeat::On { delay, interval }) => Some((delay, interval)),
        None => Some(DEFAULT_REPEAT),
    })
}

/// True when the desktop offers the GlobalShortcuts portal (asked once).
pub fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        crate::portal::block_on(
            async {
                let connection = zbus::Connection::session().await.ok()?;
                crate::portal::version(&connection, INTERFACE).await
            },
            Some(Duration::from_millis(500)),
        )
        .flatten()
        .is_some()
    })
}

/// Asks the portal for Flair's shortcut. Fails at once when there is no
/// portal; the binding itself (maybe confirmed by the user) goes on in the
/// background.
pub fn register(
    hotkey: &Hotkey,
    on_press: Callback,
    description: &str,
) -> Result<Registration, HotkeyError> {
    if !available() {
        return Err(HotkeyError::Unsupported);
    }
    let shortcut = Shortcut {
        id: TOGGLE_ID.to_owned(),
        hotkey: hotkey.clone(),
        description: description.to_owned(),
        on_press,
    };
    change(|list| {
        list.retain(|s| s.id != TOGGLE_ID);
        list.insert(0, shortcut);
    });
    Ok(Registration)
}

/// The macros' shortcuts, `(id, shortcut, description, callback)`: they
/// replace the previous ones (Flair's own stays).
pub fn set_macros(macros: Vec<(String, Hotkey, String, Callback)>) {
    let unchanged = wanted().list.lock().is_ok_and(|list| {
        let mut bound: Vec<String> = list
            .iter()
            .filter(|s| s.id != TOGGLE_ID)
            .map(|s| format!("{}\u{1f}{}\u{1f}{}", s.id, s.hotkey, s.description))
            .collect();
        let mut asked: Vec<String> = macros
            .iter()
            .map(|(id, h, d, _)| format!("{}\u{1f}{h}\u{1f}{d}", macro_id(id)))
            .collect();
        bound.sort();
        asked.sort();
        bound == asked
    });
    if unchanged {
        return;
    }
    change(move |list| {
        list.retain(|s| s.id == TOGGLE_ID);
        list.extend(
            macros
                .into_iter()
                .map(|(id, hotkey, description, on_press)| Shortcut {
                    id: macro_id(&id),
                    hotkey,
                    description,
                    on_press,
                }),
        );
    });
}

/// The portal id of a macro's shortcut.
fn macro_id(id: &str) -> String {
    format!("macro-{id}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers_follow_the_portal_format() {
        let t = |s: &str| trigger(&Hotkey::parse(s).expect("hotkey"));
        assert_eq!(t("Alt+Space"), "ALT+space");
        assert_eq!(t("Ctrl+Shift+K"), "CTRL+SHIFT+k");
        assert_eq!(t("Super+Enter"), "LOGO+Return");
        assert_eq!(t("F12"), "F12");
    }

    /// Feeds `(ms, activated)` signals (`false`: `Deactivated`); returns when
    /// the window toggled (ms), driving the deadlines like the D-Bus loop.
    fn presses(repeat: Option<(Duration, Duration)>, signals: &[(u64, bool)]) -> Vec<u64> {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut presses = Presses::new(repeat);
        let mut toggled = Vec::new();
        let expire = |presses: &mut Presses, toggled: &mut Vec<u64>, ms: u64| {
            if let Some(due) = presses.deadline()
                && presses.expired(at(ms))
            {
                toggled.push(u64::try_from((due - start).as_millis()).unwrap_or(u64::MAX));
            }
        };
        for &(ms, activated) in signals {
            expire(&mut presses, &mut toggled, ms);
            let toggle = if activated {
                presses.pressed(at(ms))
            } else {
                presses.released()
            };
            if toggle {
                toggled.push(ms);
            }
        }
        expire(&mut presses, &mut toggled, u64::from(u32::MAX));
        toggled
    }

    const fn press(ms: u64) -> (u64, bool) {
        (ms, true)
    }

    const fn release(ms: u64) -> (u64, bool) {
        (ms, false)
    }

    #[test]
    fn a_held_shortcut_toggles_once() {
        // Held 1 s (measured on GNOME 50): a repeat after 496 ms, then every
        // 30 ms, and `Deactivated` with the last one.
        let mut held = vec![press(0)];
        held.extend((0..30).map(|i| press(496 + 30 * i)));
        held.push(release(1366));
        assert_eq!(presses(Some(DEFAULT_REPEAT), &held), vec![0]);
        held.push(press(2000));
        assert_eq!(presses(Some(DEFAULT_REPEAT), &held), vec![0, 2000]);
    }

    #[test]
    fn a_press_at_the_pace_of_the_first_repeat_is_kept() {
        let repeat = Some(DEFAULT_REPEAT);
        // Measured: `Alt` released first (no `Deactivated`), pressed again
        // 658 ms later. Applied once no repeat followed, or on its release.
        assert_eq!(presses(repeat, &[press(0), press(658)]), vec![0, 758]);
        assert_eq!(
            presses(repeat, &[press(0), press(658), release(751)]),
            vec![0, 751]
        );
    }

    #[test]
    fn real_presses_are_kept() {
        let repeat = Some(DEFAULT_REPEAT);
        // Released after `Alt`: no `Deactivated` in between.
        assert_eq!(presses(repeat, &[press(0), press(300)]), vec![0, 300]);
        assert_eq!(presses(repeat, &[press(0), press(900)]), vec![0, 900]);
        // Released before `Alt`: `Deactivated`, whatever the pace.
        let tapped = [press(0), release(80), press(500), release(580)];
        assert_eq!(presses(repeat, &tapped), vec![0, 500]);
        let quick = [press(0), release(80), press(130)];
        assert_eq!(presses(repeat, &quick), vec![0, 130]);
        // No key repeat on this desktop: every press counts.
        let all = [press(0), press(500), press(530)];
        assert_eq!(presses(None, &all), vec![0, 500, 530]);
    }
}
