//! Platform-specific window settings. The `cfg` here cannot move to
//! `flair-platform`: Iced's `PlatformSpecific` has different fields on each
//! system, and `flair-platform` does not depend on Iced.

use iced::window;

#[cfg(windows)]
pub fn settings() -> window::settings::PlatformSpecific {
    window::settings::PlatformSpecific {
        // Not in the taskbar (nor Alt+Tab, as a tool window).
        skip_taskbar: true,
        drag_and_drop: false,
        // Native DWM shadow and rounded corners on Windows 11.
        undecorated_shadow: true,
        corner_preference: window::settings::platform::CornerPreference::Round,
    }
}

#[cfg(not(windows))]
pub fn settings() -> window::settings::PlatformSpecific {
    window::settings::PlatformSpecific {
        application_id: "flair".into(),
        ..Default::default()
    }
}

// Resizing and hiding differ by window system: decided in `flair-platform`.
pub use flair_platform::window::{RESIZABLE, can_hide, can_resize};
