//! OS-specific code. Everything platform-dependent lives here, behind common
//! types and functions, so the rest of Flair has no scattered `#[cfg]`.
//!
//! This is the only crate allowed to use `unsafe`; every block has a
//! `// SAFETY:` comment (enforced by clippy).
#![allow(unsafe_code)]

pub mod apps;
pub mod autostart;
pub mod clipboard;
pub mod console;
#[cfg(target_os = "linux")]
mod dbus;
pub mod dialog;
pub mod expansion;
pub mod file_icon;
pub mod focus;
pub mod fs;
#[cfg(target_os = "linux")]
pub mod gnome_shell;
pub mod hotkey;
pub mod image;
pub mod input;
pub mod install;
pub mod ipc;
pub mod memory;
pub mod mmap;
pub mod notify;
pub mod open;
pub mod paste;
pub mod paths;
#[cfg(target_os = "linux")]
mod portal;
pub mod power;
pub mod priority;
pub mod process;
pub mod renderer;
pub mod secret_memory;
pub mod session;
pub mod system;
pub mod theme;
pub mod tray;
pub mod window;
