//! Window placement helpers: screen under the mouse, foreground rights.

use std::ffi::OsString;
use std::sync::OnceLock;

/// `WAYLAND_DISPLAY` of the session, when `prefer_xwayland` removed it from
/// Flair's environment.
static WAYLAND_DISPLAY: OnceLock<OsString> = OnceLock::new();

/// On a Wayland session with XWayland, makes the window an X11 one.
///
/// Wayland lets no application place its window, and GNOME has no
/// layer-shell: the launcher opened wherever the compositor chose. Through
/// XWayland, Flair centres its window, hides it instead of closing it and
/// resizes it like on X11. The global shortcut still follows the real session
/// (`is_wayland_session`): an X11 key grab only works while an X11 window has
/// the focus.
///
/// `FLAIR_NATIVE_WAYLAND=1` keeps the native Wayland window. Must be called
/// at the very start of `main`, before any other thread is spawned. Returns
/// true when XWayland is used. Processes started by Flair get the variable
/// back (`give_session_env`).
pub fn prefer_xwayland() -> bool {
    let Some(display) = std::env::var_os("WAYLAND_DISPLAY") else {
        return false;
    };
    if !cfg!(target_os = "linux")
        || std::env::var_os("DISPLAY").is_none()
        || std::env::var_os("FLAIR_NATIVE_WAYLAND").is_some_and(|v| v != "0")
    {
        return false;
    }
    let _ = WAYLAND_DISPLAY.set(display);
    // SAFETY: `remove_var` is only unsound when other threads read or write
    // the environment concurrently. This is called from `main` before the UI,
    // logging or any worker thread is started (documented contract above).
    unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    true
}

/// True when the desktop session is Wayland, even when the window goes
/// through XWayland (`prefer_xwayland`).
pub fn is_wayland_session() -> bool {
    cfg!(target_os = "linux")
        && (WAYLAND_DISPLAY.get().is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some())
}

/// Gives a process started by Flair the session's `WAYLAND_DISPLAY` back:
/// apps opened from Flair belong to the Wayland session, and Flair restarted
/// by an update must see it too (otherwise it took the session for X11 and
/// grabbed its shortcut there, where it only works over X11 windows).
pub fn give_session_env(command: &mut std::process::Command) {
    if let Some(display) = WAYLAND_DISPLAY.get() {
        command.env("WAYLAND_DISPLAY", display);
    }
}

/// Work area of a screen, in physical pixels, with its scale factor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkArea {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
}

/// Work area of the screen under the mouse pointer. `None` when unknown
/// (Linux for now: X11 support comes later, Wayland forbids it).
pub fn cursor_work_area() -> Option<WorkArea> {
    imp::cursor_work_area()
}

/// Disables the OS animations when the window appears and disappears
/// (`DWMWA_TRANSITIONS_FORCEDISABLED` on Windows). `raw` is the native handle.
pub fn disable_animations(raw: u64) {
    imp::disable_animations(raw);
}

/// Keeps the window out of the screenshots, recordings and shared screens, or
/// puts it back in them. Windows only: nothing like it on Linux. `raw` is the
/// native handle.
pub fn hide_from_captures(raw: u64, hidden: bool) {
    imp::hide_from_captures(raw, hidden);
}

/// Allows any process to take the foreground (called by a `flair --toggle`
/// client before asking the running instance to show its window).
pub fn allow_foreground() {
    imp::allow_foreground();
}

/// Whether the window is created resizable. Flair resizes it itself as
/// results come and go, the user never does:
/// - Windows: `false`, otherwise winit adds a resize border to the
///   undecorated window; programmatic resizing works anyway.
/// - Wayland: must be `true`, because winit pins min = max size on
///   non-resizable windows, which blocks programmatic resizing.
pub const RESIZABLE: bool = cfg!(not(windows));

/// Whether resizing the window from code is reliable.
///
/// On Wayland, winit applies `request_inner_size` immediately without sending
/// `WindowEvent::Resized`, and Iced only updates its layout on that event: the
/// window would grow but its content would not. There, the transparent window
/// keeps its maximum height and only the visible frame changes size (the
/// transparent area below it is not drawn). Layer-shell (milestone 8) will
/// revisit this.
pub fn can_resize() -> bool {
    !(cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some())
}

/// Whether the window can be hidden and shown again. winit cannot hide a
/// window on Wayland (`set_visible` is a no-op there): Flair then closes the
/// window and opens a new one on the next show.
pub fn can_hide() -> bool {
    can_resize()
}

#[cfg(windows)]
mod imp {
    use super::WorkArea;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, GetCursorPos,
    };

    pub fn cursor_work_area() -> Option<WorkArea> {
        let mut point = POINT::default();
        // SAFETY: `point` is a valid, writable POINT.
        unsafe { GetCursorPos(&mut point) }.ok()?;
        // SAFETY: plain value arguments; the returned handle may be used directly.
        let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is a valid MONITORINFO with `cbSize` set.
        if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            return None;
        }
        let (mut dpi_x, mut dpi_y) = (96_u32, 96_u32);
        // SAFETY: valid monitor handle and writable out parameters.
        let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let r = info.rcWork;
        #[allow(clippy::cast_precision_loss)]
        Some(WorkArea {
            x: r.left,
            y: r.top,
            width: r.right - r.left,
            height: r.bottom - r.top,
            scale: dpi_x as f32 / 96.0,
        })
    }

    pub fn disable_animations(raw: u64) {
        use windows::Win32::Foundation::{HWND, TRUE};
        use windows::Win32::Graphics::Dwm::{
            DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
        };
        let disabled = TRUE;
        // SAFETY: `raw` is the HWND of our own live window (from Iced); the
        // attribute value points to a BOOL of the announced size.
        let result = unsafe {
            DwmSetWindowAttribute(
                HWND(raw as *mut core::ffi::c_void),
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const disabled).cast(),
                std::mem::size_of_val(&disabled) as u32,
            )
        };
        if let Err(e) = result {
            tracing::warn!("cannot disable window animations: {e}");
        }
    }

    pub fn hide_from_captures(raw: u64, hidden: bool) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE,
        };
        let hwnd = HWND(raw as *mut core::ffi::c_void);
        let wanted = if hidden {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        // SAFETY: `raw` is the HWND of our own live window (from Iced).
        let mut result = unsafe { SetWindowDisplayAffinity(hwnd, wanted) };
        if hidden && result.is_err() {
            // Before Windows 10 2004: black instead of absent.
            // SAFETY: as above.
            result = unsafe { SetWindowDisplayAffinity(hwnd, WDA_MONITOR) };
        }
        match result {
            Ok(()) => tracing::debug!(hidden, "window out of the captures"),
            Err(e) => tracing::warn!(hidden, "cannot change what captures show: {e}"),
        }
    }

    pub fn allow_foreground() {
        // SAFETY: no pointer arguments; failure is harmless (logged nowhere).
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
}

#[cfg(not(windows))]
mod imp {
    use super::WorkArea;

    pub fn cursor_work_area() -> Option<WorkArea> {
        None
    }

    pub fn allow_foreground() {}

    /// No such thing on X11 nor Wayland.
    pub fn hide_from_captures(_raw: u64, _hidden: bool) {}

    /// Compositor animations cannot be controlled from a Linux client.
    pub fn disable_animations(_raw: u64) {}
}
