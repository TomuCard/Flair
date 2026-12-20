//! Global shortcut.
//!
//! - Windows: `global-hotkey` (hidden message window, event-driven).
//! - X11: own implementation with `x11rb`, blocking on the X connection.
//!   `global-hotkey`'s X11 backend wakes up every 50 ms to poll, which breaks
//!   the "no wake-up when hidden" requirement.
//! - Wayland: the XDG GlobalShortcuts portal when the desktop has it; on
//!   GNOME without it (46, 47), GNOME custom shortcuts running
//!   `flair --toggle` and `flair --macro <id>`; elsewhere, the user binds
//!   Flair's by hand, and the macros have none.

use std::sync::Arc;

use flair_core::settings::Hotkey;

#[cfg(target_os = "linux")]
mod gnome;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
pub(crate) mod x11;

/// Called on the shortcut press (from a background thread).
pub type Callback = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HotkeyError {
    /// Wayland session: applications cannot grab keys.
    #[error("global shortcuts are not available on Wayland")]
    Unsupported,
    /// Another application already uses this shortcut.
    #[error("the shortcut {0} is already used by another application")]
    Taken(String),
    /// GNOME already uses the key for one of its shortcuts (`owner`, as GNOME
    /// describes it); `free_desktop_conflict` frees it.
    #[error("the shortcut {hotkey} is already used by GNOME ({owner})")]
    DesktopConflict { hotkey: String, owner: String },
    #[error("cannot register the shortcut {0}: {1}")]
    Failed(String, String),
}

/// A registered shortcut; dropping it unregisters the shortcut.
pub struct Registration {
    #[cfg(windows)]
    _inner: windows::Registration,
    #[cfg(target_os = "linux")]
    _inner: Inner,
}

#[cfg(target_os = "linux")]
enum Inner {
    X11(#[allow(dead_code)] x11::Registration),
    Portal(#[allow(dead_code)] portal::Registration),
    Gnome(#[allow(dead_code)] gnome::Registration),
}

/// Several shortcuts registered together (the macros'), each with an id.
///
/// On Wayland they go to the GlobalShortcuts portal, all at once in
/// `commit`, or to GNOME custom shortcuts running `flair --macro <id>`
/// (their press reaches the running instance by IPC, not `on_press`).
pub struct HotkeySet {
    #[cfg(windows)]
    inner: Vec<(String, windows::Registration)>,
    #[cfg(target_os = "linux")]
    inner: x11::Set,
    /// Wayland: what the portal or GNOME has, `(id, shortcut, description,
    /// callback)`.
    #[cfg(target_os = "linux")]
    wayland: Vec<(String, Hotkey, String, Callback)>,
    ids: Vec<String>,
}

impl Default for HotkeySet {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeySet {
    pub fn new() -> Self {
        Self {
            #[cfg(windows)]
            inner: Vec::new(),
            #[cfg(target_os = "linux")]
            inner: x11::Set::new(),
            #[cfg(target_os = "linux")]
            wayland: Vec::new(),
            ids: Vec::new(),
        }
    }

    /// Registers `hotkey` under `id` (an id already there is replaced).
    /// `description` names it in the desktop's settings (Wayland).
    pub fn add(
        &mut self,
        id: &str,
        hotkey: &Hotkey,
        description: &str,
        on_press: Callback,
    ) -> Result<(), HotkeyError> {
        self.remove(id);
        #[cfg(target_os = "linux")]
        {
            if is_wayland() {
                if !portal::available() {
                    if !gnome::available() {
                        return Err(HotkeyError::Unsupported);
                    }
                    gnome::register_macro(id, hotkey, description)?;
                }
                self.wayland.push((
                    id.to_owned(),
                    hotkey.clone(),
                    description.to_owned(),
                    on_press,
                ));
            } else {
                self.inner.add(id, hotkey, on_press)?;
            }
        }
        #[cfg(windows)]
        {
            let _ = description;
            let registration = windows::register(hotkey, on_press)?;
            self.inner.push((id.to_owned(), registration));
        }
        self.ids.push(id.to_owned());
        Ok(())
    }

    pub fn remove(&mut self, id: &str) {
        if !self.ids.iter().any(|i| i == id) {
            return;
        }
        self.ids.retain(|i| i != id);
        #[cfg(target_os = "linux")]
        {
            self.inner.remove(id);
            self.wayland.retain(|(i, ..)| i != id);
        }
        #[cfg(windows)]
        self.inner.retain(|(i, _)| i != id);
    }

    /// After the changes: Wayland binds the list in one portal session, or
    /// drops the GNOME shortcuts of the macros no longer there.
    pub fn commit(&mut self) {
        #[cfg(target_os = "linux")]
        if is_wayland() {
            if portal::available() {
                portal::set_macros(self.wayland.clone());
                // Shortcuts from a GNOME before the portal would play twice.
                if gnome::available() {
                    gnome::keep_macros(&[]);
                }
            } else if gnome::available() {
                gnome::keep_macros(&self.ids);
            }
        }
    }

    /// Whether the system would give `hotkey` to `id`, without keeping it.
    pub fn check(id: &str, hotkey: &Hotkey) -> Result<(), HotkeyError> {
        #[cfg(target_os = "linux")]
        if is_wayland() {
            // The portal's desktop asks the user, who may choose another key.
            if portal::available() {
                return Ok(());
            }
            if gnome::available() {
                return gnome::check_macro(id, hotkey);
            }
            return Err(HotkeyError::Unsupported);
        }
        let _ = id;
        let mut set = Self::new();
        set.add("probe", hotkey, "", Arc::new(|| {}))
    }

    /// Ids registered.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

/// Key name in the XKB keysym form used by the portals and GNOME
/// (`Space` → `space`, `Enter` → `Return`, `K` → `k`).
#[cfg(target_os = "linux")]
fn keysym(key: &str) -> String {
    match key {
        "Space" => "space".to_owned(),
        "Enter" => "Return".to_owned(),
        "Backspace" => "BackSpace".to_owned(),
        "PageUp" => "Prior".to_owned(),
        "PageDown" => "Next".to_owned(),
        "Backquote" => "grave".to_owned(),
        k if k.len() == 1 => k.to_lowercase(),
        k => k.to_owned(),
    }
}

/// Frees `hotkey` from the GNOME shortcut using it, after the user agreed
/// (`HotkeyError::DesktopConflict`).
pub fn free_desktop_conflict(hotkey: &Hotkey) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        gnome::free_conflict(hotkey)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = hotkey;
        Ok(())
    }
}

/// Removes the desktop shortcut Flair created, if any (uninstallation, or
/// the portal is now there).
pub fn forget_desktop_shortcut() {
    #[cfg(target_os = "linux")]
    if gnome::available() {
        gnome::remove();
    }
}

/// Removes the desktop shortcuts of the macros (uninstallation).
pub fn forget_macro_shortcuts() {
    #[cfg(target_os = "linux")]
    if gnome::available() {
        gnome::keep_macros(&[]);
    }
}

/// `hotkey` as GNOME writes it (`<Control><Alt>k`).
#[cfg(target_os = "linux")]
pub(crate) fn gnome_accelerator(hotkey: &Hotkey) -> String {
    gnome::accelerator(hotkey)
}

/// True when the session is Wayland, even when the window goes through
/// XWayland: applications cannot grab keys globally there.
pub fn is_wayland() -> bool {
    crate::window::is_wayland_session()
}

/// Registers on X11 even when a Wayland session is detected (tests, XWayland).
#[cfg(target_os = "linux")]
pub fn register_x11(hotkey: &Hotkey, on_press: Callback) -> Result<Registration, HotkeyError> {
    x11::register(hotkey, on_press).map(|inner| Registration {
        _inner: Inner::X11(inner),
    })
}

/// Registers `hotkey`; `on_press` runs on every press (not on key repeat).
/// `description` is shown by Wayland desktops (portal).
pub fn register(
    hotkey: &Hotkey,
    on_press: Callback,
    description: &str,
) -> Result<Registration, HotkeyError> {
    #[cfg(target_os = "linux")]
    {
        if is_wayland() {
            return match portal::register(hotkey, on_press, description) {
                Ok(inner) => {
                    // A GNOME shortcut from before the portal would toggle twice.
                    forget_desktop_shortcut();
                    Ok(Registration {
                        _inner: Inner::Portal(inner),
                    })
                }
                Err(HotkeyError::Unsupported) if gnome::available() => {
                    gnome::register(hotkey).map(|inner| Registration {
                        _inner: Inner::Gnome(inner),
                    })
                }
                Err(e) => Err(e),
            };
        }
        let _ = description;
        let inner = x11::register(hotkey, on_press)?;
        Ok(Registration {
            _inner: Inner::X11(inner),
        })
    }
    #[cfg(windows)]
    {
        let _ = description;
        let inner = windows::register(hotkey, on_press)?;
        Ok(Registration { _inner: inner })
    }
}
