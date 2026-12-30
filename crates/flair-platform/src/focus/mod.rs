//! Windows of the other applications, for the macros: the active one (its
//! application and title), waiting until an application's window is
//! active, and bringing one to the front.
//!
//! Waits are event-driven and can be interrupted ([`Interrupt`]), never a
//! polling loop:
//! - Windows: `SetWinEventHook` (foreground changes, windows shown) on the
//!   waiting thread, with a message loop bounded by the delay
//!   (`MsgWaitForMultipleObjects`);
//! - X11: `PropertyNotify` on `_NET_ACTIVE_WINDOW` and `_NET_CLIENT_LIST` of
//!   the root window, on a connection opened for the wait, with `poll`.
//!
//! - Wayland on GNOME: Flair's GNOME Shell extension, by its signals
//!   (`gnome.rs`). Wayland lets no ordinary application see the windows of
//!   the others: without the extension there is never an active window.
//!
//! Privacy: titles are never logged.

use std::time::Duration;

use flair_core::LaunchTarget;

#[cfg(target_os = "linux")]
mod gnome;
#[cfg(windows)]
#[path = "windows.rs"]
mod imp;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod imp;

pub use imp::Interrupt;

/// A window to give the focus back to (the one used before Flair).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    /// `HWND` or X11 window id.
    id: usize,
    pid: u32,
}

/// The active window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveWindow {
    id: usize,
    pub pid: u32,
    pub title: String,
    /// One of Flair's windows.
    pub is_flair: bool,
    /// Runs with more rights than Flair (Windows, administrator): simulated
    /// keys would be dropped.
    pub elevated: bool,
    /// The desktop or a taskbar: nothing can be typed there.
    pub is_shell: bool,
    /// What tells its application, in lowercase: the executable's name
    /// without `.exe` (Windows), the two names of `WM_CLASS` (X11).
    names: Vec<String>,
    /// Executable path, in lowercase (Windows).
    exe: Option<String>,
    /// Application of the Store (Windows).
    aumid: Option<String>,
    /// Name of its application when Flair does not know it: process name,
    /// class of `WM_CLASS`.
    pub fallback_name: String,
}

/// What tells the windows of an application.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppMatch {
    /// In lowercase (see [`ActiveWindow`]).
    pub names: Vec<String>,
    pub exe: Option<String>,
    pub aumid: Option<String>,
}

impl ActiveWindow {
    pub fn target(&self) -> Target {
        Target {
            id: self.id,
            pid: self.pid,
        }
    }

    pub fn belongs_to(&self, app: &AppMatch) -> bool {
        let same = |a: &Option<String>, b: &Option<String>| {
            a.as_ref()
                .zip(b.as_ref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        };
        same(&self.aumid, &app.aumid)
            || same(&self.exe, &app.exe)
            || self.names.iter().any(|n| app.names.contains(n))
    }

    /// Names to look for among the applications Flair knows.
    pub fn names(&self) -> &[String] {
        &self.names
    }
}

/// How a wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    Done,
    TimedOut,
    Interrupted,
}

/// Through Flair's GNOME Shell extension (Wayland).
fn through_shell() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::window::is_wayland_session() && crate::gnome_shell::present()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Wayland on GNOME: Flair's extension is installed but GNOME has not
/// loaded it yet (loaded at the next session).
pub fn needs_new_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::window::is_wayland_session()
            && crate::gnome_shell::is_gnome()
            && crate::gnome_shell::is_installed()
            && !crate::gnome_shell::present()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether windows can be seen in this session.
pub fn is_supported() -> bool {
    !crate::window::is_wayland_session() || through_shell()
}

/// The active window, `None` when unknown (Wayland without the extension,
/// nothing active).
pub fn active() -> Option<ActiveWindow> {
    #[cfg(target_os = "linux")]
    if crate::window::is_wayland_session() {
        return if through_shell() {
            gnome::active()
        } else {
            None
        };
    }
    imp::active()
}

/// The window to give the focus back to after Flair: the active one, unless
/// it is Flair. The desktop and the taskbar count (`super+d` makes sense
/// there).
pub fn note() -> Option<Target> {
    active().filter(|w| !w.is_flair).map(|w| w.target())
}

/// Gives the focus to `target`. On Windows, only the process in the
/// foreground may do it: call it before hiding Flair's window.
pub fn give_back(target: &Target) {
    // Wayland: GNOME gives the focus back itself when Flair's window hides.
    if !crate::window::is_wayland_session() {
        imp::give_back(target);
    }
}

/// Brings a window of the application to the front; false when it has none.
pub fn raise(app: &AppMatch) -> bool {
    #[cfg(target_os = "linux")]
    if crate::window::is_wayland_session() {
        return through_shell() && gnome::raise(app);
    }
    imp::raise(app)
}

/// Waits until `done` accepts the active window, at most `timeout`. With
/// `raise`, a window of that application that appears without the focus is
/// brought to the front (Windows refuses the foreground to many processes
/// started from the background).
pub fn wait(
    timeout: Duration,
    interrupt: &Interrupt,
    raise: Option<&AppMatch>,
    done: &mut dyn FnMut(&ActiveWindow) -> bool,
) -> Waited {
    #[cfg(target_os = "linux")]
    if crate::window::is_wayland_session() {
        return if through_shell() {
            gnome::wait(timeout, interrupt, raise, done)
        } else {
            Waited::TimedOut
        };
    }
    imp::wait(timeout, interrupt, raise, done)
}

/// What tells the windows of an installed application.
pub fn app_match(target: &LaunchTarget) -> AppMatch {
    imp::app_match(target)
}

/// Executable names that say nothing about the application they start.
#[cfg_attr(windows, allow(dead_code))]
const LAUNCHERS: [&str; 8] = [
    "env",
    "sh",
    "bash",
    "flatpak",
    "snap",
    "python3",
    "python",
    "gtk-launch",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a desktop with a window in the foreground: Windows, or X11 with
    /// a window manager (not WSLg, where `_NET_ACTIVE_WINDOW` is not kept).
    #[test]
    #[ignore = "needs a desktop"]
    fn the_active_window_is_described() {
        let window = active().expect("active window");
        assert!(!window.fallback_name.is_empty());
        assert!(!window.is_flair);
        assert!(!window.names().is_empty());
        let app = AppMatch {
            names: window.names().to_vec(),
            ..AppMatch::default()
        };
        assert!(window.belongs_to(&app));
        assert!(note().is_some());
        let interrupt = Interrupt::new();
        let waited = wait(Duration::from_millis(300), &interrupt, None, &mut |_| false);
        assert_eq!(waited, Waited::TimedOut);
        interrupt.trigger();
        let started = std::time::Instant::now();
        let waited = wait(Duration::from_secs(5), &interrupt, None, &mut |_| false);
        assert_eq!(waited, Waited::Interrupted);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn windows_belong_to_their_application() {
        let window = ActiveWindow {
            names: vec!["navigator".into(), "firefox".into()],
            exe: Some(r"c:\program files\mozilla firefox\firefox.exe".into()),
            ..ActiveWindow::default()
        };
        let by_name = AppMatch {
            names: vec!["firefox".into()],
            ..AppMatch::default()
        };
        let by_path = AppMatch {
            exe: Some(r"C:\Program Files\Mozilla Firefox\firefox.exe".into()),
            ..AppMatch::default()
        };
        assert!(window.belongs_to(&by_name));
        assert!(window.belongs_to(&by_path));
        assert!(!window.belongs_to(&AppMatch::default()));
        let store = AppMatch {
            aumid: Some("MSTeams_8wekyb3d8bbwe!MSTeams".into()),
            ..AppMatch::default()
        };
        assert!(!window.belongs_to(&store));
    }
}
