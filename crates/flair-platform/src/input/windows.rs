//! Windows: `SendInput`, one call per combination or character.

use flair_core::macros::keys::{Key, KeyCombo, Named};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_CAPITAL,
    VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT,
    VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
    VK_MEDIA_STOP, VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT,
    VK_RWIN, VK_SNAPSHOT, VK_SPACE, VK_TAB, VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::InputError;

/// Keys Windows wants with `KEYEVENTF_EXTENDEDKEY`.
const EXTENDED: [VIRTUAL_KEY; 23] = [
    VK_LEFT,
    VK_RIGHT,
    VK_UP,
    VK_DOWN,
    VK_INSERT,
    VK_DELETE,
    VK_HOME,
    VK_END,
    VK_PRIOR,
    VK_NEXT,
    VK_RCONTROL,
    VK_RMENU,
    VK_LWIN,
    VK_RWIN,
    VK_APPS,
    VK_SNAPSHOT,
    VK_VOLUME_UP,
    VK_VOLUME_DOWN,
    VK_VOLUME_MUTE,
    VK_MEDIA_PLAY_PAUSE,
    VK_MEDIA_NEXT_TRACK,
    VK_MEDIA_PREV_TRACK,
    VK_MEDIA_STOP,
];

pub fn caps_lock() -> Option<bool> {
    // SAFETY: a plain value argument. The low bit is the toggled state.
    Some(unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) } & 1 != 0)
}

/// One key event.
pub(crate) fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if EXTENDED.contains(&vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    // SAFETY: plain value arguments.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan as u16,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode_input(unit: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn is_held(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: plain value argument.
    unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
}

/// Releases of the modifiers still held: Shift first (with Ctrl, it could
/// change the keyboard layout), then Alt and Windows under Ctrl (released
/// alone, they would open a menu), then Ctrl.
pub(crate) fn release_held(inputs: &mut Vec<INPUT>) {
    for vk in [VK_LSHIFT, VK_RSHIFT] {
        if is_held(vk) {
            inputs.push(key_input(vk, true));
        }
    }
    let menus = [VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN];
    if menus.iter().any(|vk| is_held(*vk)) {
        inputs.push(key_input(VK_LCONTROL, false));
        for vk in menus {
            if is_held(vk) {
                inputs.push(key_input(vk, true));
            }
        }
        inputs.push(key_input(VK_LCONTROL, true));
    } else if is_held(VK_LCONTROL) {
        inputs.push(key_input(VK_LCONTROL, true));
    }
    if is_held(VK_RCONTROL) {
        inputs.push(key_input(VK_RCONTROL, true));
    }
}

pub(crate) fn send(inputs: &[INPUT]) -> Result<(), InputError> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: initialized keyboard inputs, with the size of one of them.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(InputError::Refused)
    }
}

/// Thread of the active window: its keyboard layout is used.
fn active_thread() -> u32 {
    // SAFETY: no arguments; a null window gives the thread 0, whose layout
    // is the one of this thread.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) }
}

/// Modifiers a character needs on its key (`VkKeyScanExW`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Needs {
    shift: bool,
    ctrl: bool,
    alt: bool,
}

fn virtual_key(key: Key) -> Option<(VIRTUAL_KEY, Needs)> {
    let plain = |vk: VIRTUAL_KEY| Some((vk, Needs::default()));
    match key {
        // Virtual keys of letters and digits follow the layout already.
        Key::Char(c) if c.is_ascii_alphanumeric() => {
            plain(VIRTUAL_KEY(u16::from(c.to_ascii_uppercase() as u8)))
        }
        Key::Char(c) => {
            let mut unit = [0_u16; 2];
            let _ = c.encode_utf16(&mut unit);
            // SAFETY: plain value arguments.
            let scan = unsafe { VkKeyScanExW(unit[0], GetKeyboardLayout(active_thread())) };
            if scan == -1 {
                return None;
            }
            let [low, high] = scan.to_le_bytes();
            Some((
                VIRTUAL_KEY(u16::from(low)),
                Needs {
                    shift: high & 1 != 0,
                    ctrl: high & 2 != 0,
                    alt: high & 4 != 0,
                },
            ))
        }
        Key::Function(n) => plain(VIRTUAL_KEY(VK_F1.0 + u16::from(n) - 1)),
        Key::Named(named) => plain(match named {
            Named::Enter => VK_RETURN,
            Named::Tab => VK_TAB,
            Named::Escape => VK_ESCAPE,
            Named::Space => VK_SPACE,
            Named::Backspace => VK_BACK,
            Named::Delete => VK_DELETE,
            Named::Insert => VK_INSERT,
            Named::Home => VK_HOME,
            Named::End => VK_END,
            Named::PageUp => VK_PRIOR,
            Named::PageDown => VK_NEXT,
            Named::Up => VK_UP,
            Named::Down => VK_DOWN,
            Named::Left => VK_LEFT,
            Named::Right => VK_RIGHT,
            Named::Menu => VK_APPS,
            Named::PrintScreen => VK_SNAPSHOT,
            Named::VolumeUp => VK_VOLUME_UP,
            Named::VolumeDown => VK_VOLUME_DOWN,
            Named::VolumeMute => VK_VOLUME_MUTE,
            Named::PlayPause => VK_MEDIA_PLAY_PAUSE,
            Named::MediaNext => VK_MEDIA_NEXT_TRACK,
            Named::MediaPrevious => VK_MEDIA_PREV_TRACK,
            Named::MediaStop => VK_MEDIA_STOP,
        }),
    }
}

pub struct Keyboard {
    /// Modifiers pressed by a batch that may not have been released.
    pressed: Vec<VIRTUAL_KEY>,
}

impl Keyboard {
    pub fn open() -> Result<Self, InputError> {
        Ok(Self {
            pressed: Vec::new(),
        })
    }

    pub fn release_held_modifiers(&mut self) -> Result<(), InputError> {
        let mut inputs = Vec::new();
        release_held(&mut inputs);
        send(&inputs)
    }

    pub fn combo(&mut self, combo: &KeyCombo) -> Result<(), InputError> {
        let (vk, needs) = match combo.key {
            Some(key) => {
                let (vk, needs) = virtual_key(key).ok_or(InputError::NoSuchKey)?;
                (Some(vk), needs)
            }
            None => (None, Needs::default()),
        };
        let mut modifiers = Vec::new();
        for (on, vk) in [
            (combo.ctrl || needs.ctrl, VK_LCONTROL),
            (combo.alt || needs.alt, VK_LMENU),
            (combo.shift || needs.shift, VK_LSHIFT),
            (combo.super_key, VK_LWIN),
        ] {
            if on {
                modifiers.push(vk);
            }
        }
        let mut inputs = Vec::new();
        for m in &modifiers {
            inputs.push(key_input(*m, false));
        }
        if let Some(vk) = vk {
            inputs.push(key_input(vk, false));
            inputs.push(key_input(vk, true));
        }
        for m in modifiers.iter().rev() {
            inputs.push(key_input(*m, true));
        }
        self.pressed.extend(&modifiers);
        let sent = send(&inputs);
        if sent.is_ok() {
            self.pressed.clear();
        }
        sent
    }

    pub fn char(&mut self, c: char) -> Result<(), InputError> {
        let mut units = [0_u16; 2];
        let mut inputs = Vec::new();
        for unit in c.encode_utf16(&mut units).iter() {
            inputs.push(unicode_input(*unit, false));
            inputs.push(unicode_input(*unit, true));
        }
        send(&inputs)
    }

    pub fn end_text(&mut self) {}
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        let inputs: Vec<INPUT> = self
            .pressed
            .iter()
            .filter(|vk| is_held(**vk))
            .map(|vk| key_input(*vk, true))
            .collect();
        let _ = send(&inputs);
    }
}
