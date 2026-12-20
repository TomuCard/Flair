//! Flair's GNOME Shell extension (`assets/gnome-extension/`): the windows of
//! the other applications on Wayland, for the macros. GNOME gives them to no
//! ordinary application, so Flair installs a small extension of its own and
//! asks it on the session bus (`PROMPT-MACRO.md` section 6.9).
//!
//! - Installation: written to `~/.local/share/gnome-shell/extensions/` with
//!   the version of Flair and the path of its executable (the extension
//!   answers that executable alone), and enabled. GNOME loads it at the next
//!   session only.
//! - An extension of another version than Flair (updated, session not yet
//!   restarted) counts as absent.
//! - Every call goes through one shared connection: the extension knows
//!   Flair by its bus name, and sends its signals to that name alone.
//!
//! Privacy: titles are never logged.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_lite::StreamExt;
use zbus::zvariant::OwnedValue;

use crate::portal::block_on;

pub const UUID: &str = "flair@tomucard.github.io";
const BUS_NAME: &str = "io.github.tomucard.Flair.Shell";
const PATH: &str = "/io/github/tomucard/Flair/Shell";
const INTERFACE: &str = "io.github.tomucard.Flair.Shell";
const EXTENSION_JS: &str = include_str!("../../../assets/gnome-extension/extension.js");
const METADATA: &str = include_str!("../../../assets/gnome-extension/metadata.json");
/// The executable the extension answers, next to its files.
const EXE_FILE: &str = "flair-exe";
/// One call: the extension answers at once.
const CALL_WAIT: Duration = Duration::from_secs(1);
/// How long the presence of the extension is trusted.
const PRESENCE_TTL: Duration = Duration::from_secs(5);

static VERSION: OnceLock<String> = OnceLock::new();

/// The version of Flair, which the extension must have.
pub fn set_version(version: &str) {
    let _ = VERSION.set(version.to_owned());
}

fn version() -> &'static str {
    VERSION
        .get()
        .map_or(env!("CARGO_PKG_VERSION"), String::as_str)
}

/// The connection shared by every call.
fn connection() -> Option<zbus::Connection> {
    static CONNECTION: OnceLock<Option<zbus::Connection>> = OnceLock::new();
    CONNECTION
        .get_or_init(|| {
            block_on(
                async { zbus::Connection::session().await.ok() },
                Some(CALL_WAIT),
            )
            .flatten()
        })
        .clone()
}

/// Calls a method of the extension; `None` when absent or refused.
fn call<B, R>(method: &'static str, body: B) -> Option<R>
where
    B: serde::Serialize + zbus::zvariant::DynamicType + Send + Sync + 'static,
    R: for<'d> serde::Deserialize<'d> + zbus::zvariant::Type + Send + 'static,
{
    let connection = connection()?;
    let reply = block_on(
        async move {
            let reply = connection
                .call_method(Some(BUS_NAME), PATH, Some(INTERFACE), method, &body)
                .await?;
            reply.body().deserialize::<R>()
        },
        Some(CALL_WAIT),
    )?;
    match reply {
        Ok(r) => Some(r),
        Err(e) => {
            tracing::debug!(method, error = %e, "GNOME Shell extension");
            None
        }
    }
}

/// The version of the extension running; `None` when GNOME has none.
fn running_version() -> Option<String> {
    let connection = connection()?;
    block_on(
        async move {
            let reply = connection
                .call_method(
                    Some(BUS_NAME),
                    PATH,
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &(INTERFACE, "Version"),
                )
                .await
                .ok()?;
            let value: OwnedValue = reply.body().deserialize().ok()?;
            String::try_from(value).ok()
        },
        Some(CALL_WAIT),
    )
    .flatten()
}

/// True when the extension of this version of Flair runs (Wayland only).
pub fn present() -> bool {
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    if !crate::window::is_wayland_session() {
        return false;
    }
    if let Ok(cache) = CACHE.lock()
        && let Some((at, present)) = *cache
        && at.elapsed() < PRESENCE_TTL
    {
        return present;
    }
    let running = running_version();
    let present = running.as_deref() == Some(version());
    if running.is_some() && !present {
        tracing::info!("GNOME Shell extension of another version: ignored until the next session");
    }
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some((Instant::now(), present));
    }
    present
}

/// A window, as the extension describes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellWindow {
    /// `.desktop` id (`org.gnome.TextEditor.desktop`), empty when unknown.
    pub app: String,
    pub wm_class: String,
    pub wm_instance: String,
    pub title: String,
    pub pid: u32,
    /// GNOME's window id, stable while the window lives.
    pub id: u64,
}

impl ShellWindow {
    fn from_tuple(
        (app, wm_class, wm_instance, title, pid, id): (String, String, String, String, u32, u64),
    ) -> Option<Self> {
        let window = Self {
            app,
            wm_class,
            wm_instance,
            title,
            pid,
            id,
        };
        (window != Self::default()).then_some(window)
    }

    /// What tells its application, in lowercase: the `.desktop` id without
    /// `.desktop`, the two names of `WM_CLASS`.
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for name in [
            self.app.trim_end_matches(".desktop"),
            &self.wm_class,
            &self.wm_instance,
        ] {
            let name = name.to_lowercase();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

/// The active window; `None` when there is none or no extension.
pub fn active() -> Option<ShellWindow> {
    call::<_, (String, String, String, String, u32, u64)>("ActiveWindow", ())
        .and_then(ShellWindow::from_tuple)
}

/// Brings a window of the application named by `names` to the front; false
/// when it has none.
pub fn activate(names: &[String]) -> bool {
    call::<_, (bool,)>("Activate", (names.to_vec(),)).is_some_and(|(done,)| done)
}

/// What a watch tells.
#[derive(Debug, Clone)]
pub enum Seen {
    /// The active window changed.
    Active(Option<ShellWindow>),
    /// A window was shown, with the names of its application.
    Created(Vec<String>),
}

/// The changes of windows, while it lives.
pub struct Watch {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = call::<_, ()>("Watch", (false,));
    }
}

/// Starts watching the windows; every change goes to `on_seen`, from the
/// D-Bus thread. Returns once the extension sends them.
pub fn watch(on_seen: Box<dyn Fn(Seen) + Send + Sync>) -> Option<Watch> {
    if !present() {
        return None;
    }
    let connection = connection()?;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (ready, is_ready) = std::sync::mpsc::channel::<bool>();
    let runtime = crate::dbus::runtime().ok()?;
    runtime.spawn(async move {
        let streams = async {
            let proxy = zbus::Proxy::new(&connection, BUS_NAME, PATH, INTERFACE).await?;
            let active = proxy.receive_signal("ActiveChanged").await?;
            let created = proxy.receive_signal("WindowCreated").await?;
            zbus::Result::Ok((active, created))
        };
        let Ok((active, created)) = streams.await else {
            let _ = ready.send(false);
            return;
        };
        let _ = ready.send(true);
        let active = active.map(|m| {
            m.body()
                .deserialize::<(String, String, String, String, u32, u64)>()
                .ok()
                .map(|t| Seen::Active(ShellWindow::from_tuple(t)))
        });
        let created = created.map(|m| {
            m.body()
                .deserialize::<(Vec<String>,)>()
                .ok()
                .map(|(names,)| Seen::Created(names))
        });
        let mut seen = active.or(created);
        let forward = async {
            while let Some(item) = seen.next().await {
                if let Some(item) = item {
                    on_seen(item);
                }
            }
        };
        futures_lite::future::or(forward, async {
            let _ = stopped.await;
        })
        .await;
    });
    if !is_ready.recv_timeout(CALL_WAIT).unwrap_or(false) {
        return None;
    }
    call::<_, ()>("Watch", (true,))?;
    Some(Watch { stop: Some(stop) })
}

/// The accelerator held by [`grab_stop`], while its grab lives.
static HELD: Mutex<Option<String>> = Mutex::new(None);
/// Lets the key sent reach GNOME before the stop key is held again.
const LIFT_SETTLE: Duration = Duration::from_millis(60);

/// The stop key held by GNOME Shell while it lives (released when dropped).
pub struct StopGrab {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for StopGrab {
    fn drop(&mut self) {
        if let Ok(mut held) = HELD.lock() {
            *held = None;
        }
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let _ = call::<_, ()>("ReleaseStop", ());
    }
}

/// Lets the stop key reach the application while it lives: the macro sends
/// it itself (`key("escape")`). `None` when no key is held.
pub fn lift_stop() -> Option<Lift> {
    let accelerator = HELD.lock().ok()?.clone()?;
    call::<_, ()>("ReleaseStop", ())?;
    Some(Lift { accelerator })
}

/// The stop key let through; held again when dropped.
pub struct Lift {
    accelerator: String,
}

impl Drop for Lift {
    fn drop(&mut self) {
        std::thread::sleep(LIFT_SETTLE);
        // Not when the macro ended meanwhile.
        if HELD.lock().is_ok_and(|h| h.is_some()) {
            let _ = call::<_, (bool,)>("GrabStop", (self.accelerator.clone(),));
        }
    }
}

/// Holds `accelerator` (GTK form, `Escape`) for the macro; `on_press` runs
/// from the D-Bus thread. `None` without the extension or when GNOME
/// refuses the key.
pub fn grab_stop(accelerator: &str, on_press: Box<dyn Fn() + Send + Sync>) -> Option<StopGrab> {
    if !present() {
        return None;
    }
    let connection = connection()?;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (ready, is_ready) = std::sync::mpsc::channel::<bool>();
    let runtime = crate::dbus::runtime().ok()?;
    runtime.spawn(async move {
        let stream = async {
            let proxy = zbus::Proxy::new(&connection, BUS_NAME, PATH, INTERFACE).await?;
            proxy.receive_signal("StopPressed").await
        };
        let Ok(mut presses) = stream.await else {
            let _ = ready.send(false);
            return;
        };
        let _ = ready.send(true);
        let forward = async {
            while presses.next().await.is_some() {
                on_press();
            }
        };
        futures_lite::future::or(forward, async {
            let _ = stopped.await;
        })
        .await;
    });
    if !is_ready.recv_timeout(CALL_WAIT).unwrap_or(false) {
        return None;
    }
    let grabbed = call::<_, (bool,)>("GrabStop", (accelerator.to_owned(),));
    if grabbed != Some((true,)) {
        tracing::info!("GNOME refused the stop key");
        let _ = stop.send(());
        return None;
    }
    if let Ok(mut held) = HELD.lock() {
        *held = Some(accelerator.to_owned());
    }
    Some(StopGrab { stop: Some(stop) })
}

// --- Installation ---------------------------------------------------------

fn extensions_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.data_dir().join("gnome-shell/extensions"))
}

/// True on a GNOME session (where the extension can serve).
pub fn is_gnome() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case("gnome")))
}

/// What `install` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installed {
    /// Already there, this version, for this executable.
    Unchanged,
    /// Written: GNOME loads it at the next session.
    Written,
}

/// Writes the extension for `exe` and enables it. Outside GNOME, nothing.
pub fn install(exe: &Path, flair_version: &str) -> std::io::Result<Option<Installed>> {
    if !is_gnome() {
        return Ok(None);
    }
    let dir = extensions_dir()
        .ok_or_else(|| std::io::Error::other("no home directory"))?
        .join(UUID);
    let metadata = METADATA.replace("@VERSION@", flair_version);
    let exe = exe.display().to_string();
    let same = |name: &str, content: &str| {
        std::fs::read_to_string(dir.join(name)).is_ok_and(|c| c == content)
    };
    let unchanged = same("metadata.json", &metadata)
        && same("extension.js", EXTENSION_JS)
        && same(EXE_FILE, &exe);
    if !unchanged {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("metadata.json"), &metadata)?;
        std::fs::write(dir.join("extension.js"), EXTENSION_JS)?;
        std::fs::write(dir.join(EXE_FILE), &exe)?;
        tracing::info!("GNOME Shell extension written");
    }
    enable();
    Ok(Some(if unchanged {
        Installed::Unchanged
    } else {
        Installed::Written
    }))
}

/// Adds the extension to GNOME's enabled ones (read at the next session too).
fn enable() {
    let list = |key: &str| -> Vec<String> {
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.shell", key])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .split('\'')
                    .skip(1)
                    .step_by(2)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let write = |key: &str, items: &[String]| {
        let value = format!(
            "[{}]",
            items
                .iter()
                .map(|i| format!("'{i}'"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let _ = std::process::Command::new("gsettings")
            .args(["set", "org.gnome.shell", key, &value])
            .output();
    };
    let mut enabled = list("enabled-extensions");
    if !enabled.iter().any(|e| e == UUID) {
        enabled.push(UUID.to_owned());
        write("enabled-extensions", &enabled);
    }
    let disabled = list("disabled-extensions");
    if disabled.iter().any(|e| e == UUID) {
        let kept: Vec<String> = disabled.into_iter().filter(|e| e != UUID).collect();
        write("disabled-extensions", &kept);
    }
}

/// True when the files of the extension are there (installed or not loaded
/// yet).
pub fn is_installed() -> bool {
    extensions_dir().is_some_and(|d| d.join(UUID).join("extension.js").exists())
}

/// Removes the extension (uninstallation). GNOME unloads it at the next
/// session.
pub fn uninstall() {
    let Some(dir) = extensions_dir().map(|d| d.join(UUID)) else {
        return;
    };
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
        tracing::info!("GNOME Shell extension removed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_told_by_their_names() {
        let window = ShellWindow {
            app: "org.gnome.TextEditor.desktop".into(),
            wm_class: "org.gnome.TextEditor".into(),
            wm_instance: String::new(),
            title: "Notes".into(),
            pid: 12,
            id: 3,
        };
        assert_eq!(window.names(), ["org.gnome.texteditor"]);
        assert!(ShellWindow::from_tuple(Default::default()).is_none());
    }

    #[test]
    fn the_extension_ships_its_version_placeholder() {
        assert!(METADATA.contains("\"version-name\": \"@VERSION@\""));
        assert!(METADATA.contains(UUID));
        assert!(EXTENSION_JS.contains(BUS_NAME) && EXTENSION_JS.contains(PATH));
    }
}
