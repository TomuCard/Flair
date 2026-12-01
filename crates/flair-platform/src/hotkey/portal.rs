//! Wayland: the XDG GlobalShortcuts portal (GNOME 48+, KDE Plasma 5.27+,
//! Hyprland…). Applications cannot grab keys there: Flair asks the desktop to
//! bind its shortcut (the desktop may show a confirmation and let the user
//! choose another key), then listens to the `Activated` and `Deactivated`
//! signals. The D-Bus task sleeps until a signal arrives.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use flair_core::settings::Hotkey;
use futures_lite::StreamExt;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::gnome::KeyRepeat;
use super::{Callback, HotkeyError, keysym};

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
/// Id of Flair's only shortcut.
const SHORTCUT_ID: &str = "toggle";
/// Application id for the portals: the name of Flair's `.desktop` file.
const APP_ID: &str = "flair";

/// Kept while the shortcut is wanted; dropping it stops listening.
pub struct Registration {
    stop: Arc<AtomicBool>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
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

/// Waits for the `Response` of a portal request: `(code, results)`.
async fn request(
    connection: &zbus::Connection,
    token: &str,
    call: impl std::future::Future<Output = zbus::Result<OwnedObjectPath>>,
) -> zbus::Result<(u32, HashMap<String, OwnedValue>)> {
    // The request object path is known in advance: subscribe first, so the
    // answer cannot be missed.
    let sender = connection
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let path = format!("{PATH}/request/{sender}/{token}");
    let proxy = zbus::Proxy::new(
        connection,
        DESTINATION,
        path,
        "org.freedesktop.portal.Request",
    )
    .await?;
    let mut responses = proxy.receive_signal("Response").await?;
    call.await?;
    let message = responses
        .next()
        .await
        .ok_or_else(|| zbus::Error::Failure("no portal response".into()))?;
    message.body().deserialize()
}

async fn bind(
    hotkey: Hotkey,
    description: String,
    on_press: Callback,
    repeat: Option<(Duration, Duration)>,
    stop: Arc<AtomicBool>,
) -> zbus::Result<()> {
    let connection = zbus::Connection::session().await?;
    register_app_id(&connection).await;
    let portal = zbus::Proxy::new(&connection, DESTINATION, PATH, INTERFACE).await?;
    let pid = std::process::id();

    // 1. A session.
    let token = format!("flair_session_{pid}");
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("session_handle_token", Value::from(token.as_str()));
    let (code, results) = request(&connection, &token, async {
        portal.call("CreateSession", &(options,)).await
    })
    .await?;
    let session: OwnedObjectPath = results
        .get("session_handle")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| String::try_from(v).ok())
        .and_then(|s| OwnedObjectPath::try_from(s).ok())
        .filter(|_| code == 0)
        .ok_or_else(|| zbus::Error::Failure(format!("session refused ({code})")))?;

    // 2. The shortcut, with its preferred trigger (the desktop decides).
    let token = format!("flair_bind_{pid}");
    let mut shortcut: HashMap<&str, Value<'_>> = HashMap::new();
    shortcut.insert("description", Value::from(description.as_str()));
    let preferred = trigger(&hotkey);
    shortcut.insert("preferred_trigger", Value::from(preferred.as_str()));
    let shortcuts = vec![(SHORTCUT_ID, shortcut)];
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    let (code, _) = request(&connection, &token, async {
        portal
            .call("BindShortcuts", &(&session, shortcuts, "", options))
            .await
    })
    .await?;
    if code != 0 {
        return Err(zbus::Error::Failure(format!("shortcut refused ({code})")));
    }
    tracing::info!(trigger = %preferred, "global shortcut bound through the portal");

    // 3. Presses (`Activated`) and releases (`Deactivated`).
    let mut presses = Presses::new(repeat);
    let mut signals = portal.receive_all_signals().await?;
    loop {
        // A press waiting to be told from the first key repeat.
        let next = match presses.deadline() {
            Some(deadline) => {
                let deadline = tokio::time::Instant::from_std(deadline);
                match tokio::time::timeout_at(deadline, signals.next()).await {
                    Ok(next) => next,
                    Err(_) => {
                        if presses.expired(Instant::now()) {
                            on_press();
                        }
                        continue;
                    }
                }
            }
            None => signals.next().await,
        };
        let Some(message) = next else {
            break;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        if presses.expired(Instant::now()) {
            on_press();
        }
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
        if from != session || id != SHORTCUT_ID {
            continue;
        }
        let toggle = if pressed {
            presses.pressed(Instant::now())
        } else {
            presses.released()
        };
        if toggle {
            on_press();
        }
    }
    Ok(())
}

/// Tells the portal which application this connection belongs to.
///
/// Without it the portal guesses from the systemd scope, which only names the
/// app when the desktop started Flair (session start, app grid): started from
/// a terminal, Flair got `NotAllowed: An app id is required` and no shortcut.
/// The id must name a `.desktop` file (`flair.desktop`, written by the
/// installation). Must come before any other portal call on the connection;
/// older portals lack the interface, and the scope's guess remains.
async fn register_app_id(connection: &zbus::Connection) {
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    if let Err(e) = connection
        .call_method(
            Some(DESTINATION),
            PATH,
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(APP_ID, options),
        )
        .await
    {
        tracing::debug!(error = %e, "portal app id not registered");
    }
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
    match super::gnome::key_repeat() {
        Some(KeyRepeat::Off) => None,
        Some(KeyRepeat::On { delay, interval }) => Some((delay, interval)),
        None => Some(DEFAULT_REPEAT),
    }
}

/// True when the desktop offers the GlobalShortcuts portal.
async fn available() -> bool {
    let Ok(connection) = zbus::Connection::session().await else {
        return false;
    };
    let Ok(portal) = zbus::Proxy::new(&connection, DESTINATION, PATH, INTERFACE).await else {
        return false;
    };
    portal.get_property::<u32>("version").await.is_ok()
}

/// Asks the portal for the shortcut. Fails at once when there is no portal;
/// the binding itself (maybe confirmed by the user) goes on in the background.
pub fn register(
    hotkey: &Hotkey,
    on_press: Callback,
    description: &str,
) -> Result<Registration, HotkeyError> {
    let runtime = crate::dbus::runtime().map_err(|e| HotkeyError::Failed(hotkey.to_string(), e))?;
    let (tx, rx) = std::sync::mpsc::channel();
    runtime.spawn(async move {
        let _ = tx.send(available().await);
    });
    let present = rx.recv_timeout(Duration::from_millis(500)).unwrap_or(false);
    if !present {
        return Err(HotkeyError::Unsupported);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (hotkey, description, flag) = (hotkey.clone(), description.to_owned(), Arc::clone(&stop));
    let repeat = key_repeat();
    runtime.spawn(async move {
        if let Err(e) = bind(hotkey, description, on_press, repeat, flag).await {
            tracing::warn!(error = %e, "global shortcut portal");
        }
    });
    Ok(Registration { stop })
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
