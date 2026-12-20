//! Windows: Raw Input on a message-only window, its thread blocked in
//! `GetMessageW`. Unlike a keyboard hook, it is not in the path of the keys.
//! Simulated keys (no device) are ignored.
//!
//! winit registers the keyboard for its own device events, unused by Flair:
//! a process has one registration, so this one takes its place.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VIRTUAL_KEY, VK_BACK,
    VK_CAPITAL, VK_CONTROL, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON,
    VK_MENU, VK_NUMLOCK, VK_RBUTTON, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL,
    VK_SHIFT,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, GetWindowThreadProcessId, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_INPUT, WNDCLASSW,
};
use windows::core::{PWSTR, w};

use super::{Key, Tracker, combining};

/// `RAWKEYBOARD::Flags`: key released; extended key (right Ctrl, right Alt).
const KEY_BREAK: u16 = 1;
const KEY_E0: u16 = 2;
/// `ToUnicodeEx`: leave the dead keys of the application alone.
const KEEP_KEYBOARD_STATE: u32 = 1 << 2;

pub struct Observer {
    /// The message window.
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl Observer {
    pub fn start(tracker: Tracker) -> Option<Self> {
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("expansion".into())
            .spawn(move || run(tracker, &ready))
            .ok()?;
        let hwnd = started.recv().ok().flatten()?;
        Some(Self {
            hwnd,
            thread: Some(thread),
        })
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: the window lives until it handles this message.
        let posted = unsafe {
            PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            )
        };
        // Waited for: a new observer registers the keyboard again, which
        // this one must not remove afterwards.
        if posted.is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

thread_local! {
    /// The state of the window of this thread.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct State {
    tracker: Tracker,
    foreground: isize,
    /// Thread of the active window: its keyboard layout is used.
    thread: u32,
    /// As `ToUnicodeEx` wants it. Own copy: a thread without the focus has
    /// no up-to-date one.
    keys: [u8; 256],
    caps_down: bool,
}

fn device(flags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS, hwnd: HWND) -> RAWINPUTDEVICE {
    RAWINPUTDEVICE {
        usUsagePage: 1, // generic desktop
        usUsage: 6,     // keyboard
        dwFlags: flags,
        hwndTarget: hwnd,
    }
}

fn run(tracker: Tracker, ready: &mpsc::Sender<Option<isize>>) {
    let class = w!("FlairExpansion");
    let definition = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        lpszClassName: class,
        ..Default::default()
    };
    // SAFETY: a valid class whose strings are static. Registering it again
    // (second start) fails without harm.
    unsafe { RegisterClassW(&raw const definition) };
    // SAFETY: message-only window of the class above, no other pointer.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!(""),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    };
    let Ok(hwnd) = window else {
        tracing::error!("expansion: no message window");
        let _ = ready.send(None);
        return;
    };
    STATE.with_borrow_mut(|s| {
        *s = Some(State {
            tracker,
            foreground: 0,
            thread: 0,
            keys: [0; 256],
            caps_down: false,
        });
    });
    let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    // SAFETY: one initialized device, its size, and a live window.
    if let Err(e) = unsafe { RegisterRawInputDevices(&[device(RIDEV_INPUTSINK, hwnd)], size) } {
        tracing::error!("expansion: cannot observe the keyboard: {e}");
        // SAFETY: own window, destroyed once on its thread.
        let _ = unsafe { DestroyWindow(hwnd) };
        let _ = ready.send(None);
        return;
    }
    tracing::info!("expansion: observing the keyboard");
    let _ = ready.send(Some(hwnd.0 as isize));
    let mut message = MSG::default();
    // SAFETY: `message` is writable; 0 is WM_QUIT, -1 an error.
    while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: a message just received.
        unsafe { DispatchMessageW(&raw const message) };
    }
    // SAFETY: removing takes a null window.
    let _ = unsafe { RegisterRawInputDevices(&[device(RIDEV_REMOVE, HWND::default())], size) };
    STATE.with_borrow_mut(|s| *s = None);
    tracing::info!("expansion: stopped");
}

extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_INPUT => {
            if let Some((vk, flags)) = keyboard_input(HRAWINPUT(l.0 as *mut _)) {
                STATE.with_borrow_mut(|s| {
                    if let Some(s) = s {
                        s.input(vk, flags);
                    }
                });
            }
        }
        WM_DESTROY => {
            // SAFETY: no pointer argument.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    // SAFETY: the arguments received (WM_INPUT frees its data there,
    // WM_CLOSE destroys the window).
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

/// The virtual key and flags of a real keyboard event.
fn keyboard_input(handle: HRAWINPUT) -> Option<(VIRTUAL_KEY, u16)> {
    let mut input = RAWINPUT::default();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    // SAFETY: handle of the WM_INPUT being handled; the buffer is as large
    // as announced, and keyboard data fits in it.
    let read = unsafe {
        GetRawInputData(
            handle,
            RID_INPUT,
            Some((&raw mut input).cast()),
            &raw mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == 0 || read == u32::MAX {
        return None;
    }
    // Simulated keys have no device: those of Flair, among others.
    if input.header.dwType != RIM_TYPEKEYBOARD.0 || input.header.hDevice.is_invalid() {
        return None;
    }
    // SAFETY: the type says which member of the union is set.
    let keyboard = unsafe { input.data.keyboard };
    // 255: part of a longer sequence, no key.
    (keyboard.VKey < 255).then_some((VIRTUAL_KEY(keyboard.VKey), keyboard.Flags))
}

/// Virtual key of a canonical key name (`flair_core::settings::Hotkey`).
pub fn key_code(key: &str) -> Option<u32> {
    let b = key.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_uppercase() || b[0].is_ascii_digit()) {
        return Some(u32::from(b[0]));
    }
    if let Some(n) = key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x70 + n - 1);
    }
    Some(match key {
        "Space" => 0x20,
        "Backquote" => 0xc0,
        "Enter" => 0x0d,
        "Tab" => 0x09,
        "Escape" => 0x1b,
        "Backspace" => 0x08,
        "Insert" => 0x2d,
        "Delete" => 0x2e,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Pause" => 0x13,
        _ => return None,
    })
}

fn is_down(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: plain value argument.
    let state = unsafe { GetAsyncKeyState(i32::from(vk.0)) };
    state < 0
}

/// A thread without the focus does not see Caps Lock change, but a new one
/// starts with the current state.
fn caps_lock() -> bool {
    std::thread::spawn(|| {
        // SAFETY: plain value argument.
        unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 }
    })
    .join()
    .unwrap_or(false)
}

/// Name of the executable, without `.exe`.
fn process_name(pid: u32) -> Option<String> {
    // SAFETY: plain value arguments; the handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0_u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: the buffer is writable for `len` characters.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut len,
        )
    };
    // SAFETY: a handle opened above, closed once.
    let _ = unsafe { CloseHandle(process) };
    read.ok()?;
    let path = String::from_utf16_lossy(buffer.get(..len as usize)?);
    let name = path.rsplit('\\').next()?;
    Some(
        name.strip_suffix(".exe")
            .or_else(|| name.strip_suffix(".EXE"))
            .unwrap_or(name)
            .to_owned(),
    )
}

impl State {
    fn set(&mut self, vk: VIRTUAL_KEY, down: bool) {
        self.keys[usize::from(vk.0)] = if down { 0x80 } else { 0 };
    }

    /// A key may have been missed in another application (administrator,
    /// locked session): the state is read again.
    fn refresh_focus(&mut self, hwnd: HWND) {
        self.foreground = hwnd.0 as isize;
        let mut pid = 0_u32;
        // SAFETY: `pid` is writable; a dead window gives 0.
        self.thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        // SAFETY: no arguments.
        let is_flair = pid == unsafe { GetCurrentProcessId() };
        let name = process_name(pid);
        self.tracker
            .focus_changed(is_flair, crate::paste::target(), name.as_slice());
        for vk in [
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
        ] {
            self.set(vk, is_down(vk));
        }
        self.sync_generic();
        self.keys[usize::from(VK_CAPITAL.0)] = u8::from(caps_lock());
    }

    /// `VK_SHIFT` is either Shift, and so on.
    fn sync_generic(&mut self) {
        for (any, left, right) in [
            (VK_SHIFT, VK_LSHIFT, VK_RSHIFT),
            (VK_CONTROL, VK_LCONTROL, VK_RCONTROL),
            (VK_MENU, VK_LMENU, VK_RMENU),
        ] {
            let down = self.held(left) || self.held(right);
            self.set(any, down);
        }
    }

    fn held(&self, vk: VIRTUAL_KEY) -> bool {
        self.keys[usize::from(vk.0)] & 0x80 != 0
    }

    fn input(&mut self, vk: VIRTUAL_KEY, flags: u16) {
        // SAFETY: no arguments.
        let foreground = unsafe { GetForegroundWindow() };
        if foreground.0 as isize != self.foreground {
            self.refresh_focus(foreground);
        }
        let down = flags & KEY_BREAK == 0;
        if self.modifier(vk, down, flags & KEY_E0 != 0) {
            if down {
                self.tracker.key(Key::Modifier);
            }
            return;
        }
        if !down {
            return;
        }
        super::key_down(
            u32::from(vk.0),
            super::Mods {
                ctrl: self.held(VK_CONTROL),
                alt: self.held(VK_MENU),
                shift: self.held(VK_SHIFT),
                super_key: self.held(VK_LWIN) || self.held(VK_RWIN),
            },
        );
        // Clicks are not observed (Flair would wake up at each move of the
        // mouse): Windows tells whether a button was pressed since the last
        // call.
        let mut clicked = false;
        for button in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON] {
            // SAFETY: plain value argument.
            clicked |= unsafe { GetAsyncKeyState(i32::from(button.0)) } != 0;
        }
        if clicked {
            self.tracker.clicked();
        }
        let key = self.translate(vk);
        self.tracker.key(key);
    }

    /// Follows the modifiers; true when `vk` is one.
    fn modifier(&mut self, vk: VIRTUAL_KEY, down: bool, extended: bool) -> bool {
        match vk {
            // Left or right: only the generic key is told, with the scan
            // code for Shift. Either is enough here.
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => {
                self.set(VK_LSHIFT, down);
                self.set(VK_RSHIFT, false);
            }
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => {
                let side = if extended { VK_RCONTROL } else { VK_LCONTROL };
                self.set(side, down);
            }
            VK_MENU | VK_LMENU | VK_RMENU => {
                let side = if extended { VK_RMENU } else { VK_LMENU };
                self.set(side, down);
            }
            VK_LWIN | VK_RWIN => self.set(vk, down),
            VK_CAPITAL => {
                if down && !self.caps_down {
                    self.keys[usize::from(VK_CAPITAL.0)] ^= 1;
                }
                self.caps_down = down;
            }
            VK_NUMLOCK | VK_SCROLL => {}
            _ => return false,
        }
        self.sync_generic();
        true
    }

    fn translate(&self, vk: VIRTUAL_KEY) -> Key {
        let (ctrl, alt) = (self.held(VK_CONTROL), self.held(VK_MENU));
        // Ctrl and Alt together are AltGr, which types characters.
        if ctrl != alt || self.held(VK_LWIN) || self.held(VK_RWIN) {
            return Key::Other;
        }
        if vk == VK_BACK {
            return if ctrl { Key::Other } else { Key::Backspace };
        }
        let mut text = [0_u16; 8];
        // SAFETY: the state has 256 entries and the buffer is writable for
        // its length; the layout handle comes from the system.
        let count = unsafe {
            ToUnicodeEx(
                u32::from(vk.0),
                0,
                &self.keys,
                &mut text,
                KEEP_KEYBOARD_STATE,
                Some(GetKeyboardLayout(self.thread)),
            )
        };
        let len = usize::try_from(count.unsigned_abs()).unwrap_or(0);
        let mut chars = char::decode_utf16(text.iter().copied().take(len)).filter_map(Result::ok);
        match (count, chars.next(), chars.next()) {
            (..0, Some(c), _) => Key::Dead(combining(c)),
            // An accent that did not compose, then the key: the accent was
            // already told by its own key.
            (_, Some(_), Some(c)) | (_, Some(c), None) if !c.is_control() => Key::Char(c),
            _ => Key::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expansion::{Settings, start};
    use flair_core::settings::config::ExpansionMode;
    use flair_core::snippets::keywords::Rules;
    use std::sync::Arc;

    fn settings() -> Settings {
        Settings {
            rules: Rules {
                keywords: vec![(";flair-test-keyword".into(), "x".into())],
                mode: ExpansionMode::Immediate,
                within_words: false,
            },
            excluded: Vec::new(),
        }
    }

    #[test]
    fn the_observation_starts_and_stops_twice() {
        for _ in 0..2 {
            drop(start(settings(), Arc::new(|_| {})).expect("observer"));
        }
    }

    #[test]
    fn keys_are_translated_with_their_modifiers() {
        let mut state = State {
            tracker: Tracker::new(&settings(), Arc::new(|_| {})),
            foreground: 0,
            thread: 0,
            keys: [0; 256],
            caps_down: false,
        };
        let digit = VIRTUAL_KEY(0x67); // numeric keypad 7
        assert_eq!(state.translate(digit), Key::Char('7'));
        assert_eq!(state.translate(VK_BACK), Key::Backspace);
        assert_eq!(state.translate(VIRTUAL_KEY(0x25)), Key::Other); // Left
        assert_eq!(state.translate(VIRTUAL_KEY(0x0D)), Key::Other); // Enter
        assert!(state.modifier(VK_CONTROL, true, false));
        assert_eq!(state.translate(digit), Key::Other);
        assert!(state.modifier(VK_CONTROL, false, false));
        assert_eq!(state.translate(digit), Key::Char('7'));
    }
}
