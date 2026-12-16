//! Windows: foreground window, integrity levels and `SendInput`.

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
    VIRTUAL_KEY, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
};

use super::{PasteError, Target, Window};

/// The desktop and the taskbar (the foreground window after a click on the
/// tray icon): nothing to paste into.
const SHELL_CLASSES: [&str; 6] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForXamlIslands",
];

fn foreground() -> Option<(HWND, u32)> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0_u32;
    // SAFETY: `pid` is a valid out parameter; a dead window gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    (pid != 0).then_some((hwnd, pid))
}

pub fn target() -> Option<Target> {
    let (hwnd, pid) = foreground()?;
    // SAFETY: no arguments.
    if pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let mut class = [0_u16; 64];
    // SAFETY: the buffer is writable for its whole length.
    let len = unsafe { GetClassNameW(hwnd, &mut class) };
    let class = String::from_utf16_lossy(&class[..usize::try_from(len).unwrap_or(0)]);
    if SHELL_CLASSES.contains(&class.as_str()) {
        return None;
    }
    if is_more_privileged(pid) {
        return Some(Target::Elevated);
    }
    Some(Target::Window(Window {
        id: hwnd.0 as usize,
        pid,
        shift: false,
    }))
}

/// Whether the process has a higher integrity level than Flair. A process
/// whose token cannot be read is one Flair has no rights on: counted as
/// higher.
fn is_more_privileged(pid: u32) -> bool {
    // SAFETY: pseudo handle, always valid, never closed.
    let Some(own) = integrity(unsafe { GetCurrentProcess() }) else {
        return false;
    };
    // SAFETY: plain value arguments; the handle is closed below.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return true;
    };
    let level = integrity(process);
    // SAFETY: a handle opened above, closed once.
    let _ = unsafe { CloseHandle(process) };
    level.is_none_or(|l| l > own)
}

/// Integrity level of a process (medium: 0x2000, administrator: 0x3000).
fn integrity(process: HANDLE) -> Option<u32> {
    let mut token = HANDLE::default();
    // SAFETY: valid process handle, writable out parameter.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.ok()?;
    // Large enough for the label and its SID; `u64` for the alignment.
    let mut buffer = [0_u64; 16];
    let mut len = 0_u32;
    // SAFETY: the buffer is writable for the announced size.
    let read = unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &raw mut len,
        )
    };
    // SAFETY: a token opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    read.ok()?;
    // SAFETY: on success the buffer (aligned) starts with a
    // TOKEN_MANDATORY_LABEL whose SID points into the same live buffer; the
    // level is the last of its sub-authorities.
    unsafe {
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let count = *GetSidSubAuthorityCount(label.Label.Sid);
        let last = u32::from(count).checked_sub(1)?;
        Some(*GetSidSubAuthority(label.Label.Sid, last))
    }
}

pub fn focus(window: &Window) {
    // SAFETY: any handle value is accepted; a dead window only fails.
    if !unsafe { SetForegroundWindow(HWND(window.id as *mut _)) }.as_bool() {
        tracing::debug!("the target window did not take the focus");
    }
}

pub fn is_focused(window: &Window) -> bool {
    foreground().is_some_and(|(hwnd, pid)| hwnd.0 as usize == window.id && pid == window.pid)
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if [VK_LEFT, VK_RCONTROL, VK_RMENU, VK_LWIN, VK_RWIN].contains(&vk) {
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

pub fn send_paste(_window: &Window, left_presses: usize) -> Result<(), PasteError> {
    // SAFETY: plain value argument.
    let held = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(i32::from(vk.0)) } < 0;
    // Ctrl first: an Alt or Windows key released alone would open a menu.
    let mut inputs = vec![key(VK_LCONTROL, false)];
    for vk in [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN] {
        if held(vk) {
            inputs.push(key(vk, true));
        }
    }
    inputs.push(key(VK_V, false));
    inputs.push(key(VK_V, true));
    if held(VK_RCONTROL) {
        inputs.push(key(VK_RCONTROL, true));
    }
    inputs.push(key(VK_LCONTROL, true));
    for _ in 0..left_presses {
        inputs.push(key(VK_LEFT, false));
        inputs.push(key(VK_LEFT, true));
    }
    // SAFETY: initialized keyboard inputs, with the size of one of them.
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(PasteError::Keys)
    }
}
