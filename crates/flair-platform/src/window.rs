//! Window placement helpers: screen under the mouse, foreground rights.

use std::sync::atomic::{AtomicBool, Ordering};

/// Set when the session is Wayland but the window goes through XWayland.
static WAYLAND_SESSION: AtomicBool = AtomicBool::new(false);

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
/// true when XWayland is used.
pub fn prefer_xwayland() -> bool {
    if !cfg!(target_os = "linux")
        || std::env::var_os("WAYLAND_DISPLAY").is_none()
        || std::env::var_os("DISPLAY").is_none()
        || std::env::var_os("FLAIR_NATIVE_WAYLAND").is_some_and(|v| v != "0")
    {
        return false;
    }
    WAYLAND_SESSION.store(true, Ordering::Release);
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
        && (WAYLAND_SESSION.load(Ordering::Acquire)
            || std::env::var_os("WAYLAND_DISPLAY").is_some())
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

/// Allows any process to take the foreground (called by a `flair --toggle`
/// client before asking the running instance to show its window).
pub fn allow_foreground() {
    imp::allow_foreground();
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

    /// Compositor animations cannot be controlled from a Linux client.
    pub fn disable_animations(_raw: u64) {}
}
