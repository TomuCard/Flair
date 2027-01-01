//! Windows: foreground window, `SetWinEventHook` and `SetForegroundWindow`.

use std::cell::RefCell;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flair_core::LaunchTarget;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetEvent,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU;
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, DispatchMessageW, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, EnumChildWindows,
    EnumWindows, GA_ROOT, GW_OWNER, GetAncestor, GetForegroundWindow, GetWindow,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MSG,
    MsgWaitForMultipleObjects, OBJID_WINDOW, PM_REMOVE, PeekMessageW, QS_ALLINPUT, SW_RESTORE,
    SetForegroundWindow, ShowWindow, WINEVENT_OUTOFCONTEXT,
};
use windows::core::{BOOL, PWSTR};

use super::{ActiveWindow, AppMatch, Target, Waited};

/// Wakes a wait up from another thread: a manual-reset event, waited for
/// with the messages.
#[derive(Clone)]
pub struct Interrupt {
    event: Option<Arc<Event>>,
}

struct Event(isize);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: an event created by `Interrupt::new`, closed once.
        let _ = unsafe { CloseHandle(HANDLE(self.0 as *mut _)) };
    }
}

impl Default for Interrupt {
    fn default() -> Self {
        Self::new()
    }
}

impl Interrupt {
    pub fn new() -> Self {
        // SAFETY: no security attributes, unnamed, manual reset.
        let event = unsafe { CreateEventW(None, true, false, None) }.ok();
        Self {
            event: event.map(|h| Arc::new(Event(h.0 as isize))),
        }
    }

    /// Every wait, now and later, returns at once.
    pub fn trigger(&self) {
        if let Some(event) = &self.event {
            // SAFETY: a live event handle.
            let _ = unsafe { SetEvent(HANDLE(event.0 as *mut _)) };
        }
    }

    fn handle(&self) -> Option<HANDLE> {
        self.event.as_ref().map(|e| HANDLE(e.0 as *mut _))
    }
}

fn process_of(hwnd: HWND) -> u32 {
    let mut pid = 0_u32;
    // SAFETY: `pid` is a valid out parameter; a dead window gives 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    pid
}

/// Executable path and Store application of a process.
fn identity(pid: u32) -> (Option<String>, Option<String>) {
    // SAFETY: plain value arguments; the handle is closed below.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return (None, None);
    };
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
    let exe = read
        .is_ok()
        .then(|| String::from_utf16_lossy(&buffer[..(len as usize).min(buffer.len())]));
    let mut aumid = [0_u16; 512];
    let mut len = aumid.len() as u32;
    // SAFETY: the buffer is writable for `len` characters.
    let found = unsafe {
        GetApplicationUserModelId(process, &raw mut len, Some(PWSTR(aumid.as_mut_ptr())))
    };
    let aumid = (found.0 == 0).then(|| {
        let end = aumid.iter().position(|c| *c == 0).unwrap_or(aumid.len());
        String::from_utf16_lossy(&aumid[..end])
    });
    // SAFETY: a handle opened above, closed once.
    let _ = unsafe { CloseHandle(process) };
    (exe, aumid.filter(|a| !a.is_empty()))
}

fn stem(exe: &str) -> String {
    Path::new(exe)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A Store application runs inside a frame of `ApplicationFrameHost`: the
/// process of its content window is the application's.
fn content_process(frame: HWND, frame_pid: u32) -> u32 {
    struct Search {
        frame_pid: u32,
        found: u32,
    }
    extern "system" fn visit(child: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` points to the `Search` below, alive for the call.
        let search = unsafe { &mut *(data.0 as *mut Search) };
        let pid = process_of(child);
        if pid != 0 && pid != search.frame_pid {
            search.found = pid;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        frame_pid,
        found: frame_pid,
    };
    // SAFETY: the callback only uses `search`, which outlives the call.
    let _ = unsafe { EnumChildWindows(Some(frame), Some(visit), LPARAM(&raw mut search as isize)) };
    search.found
}

fn title(hwnd: HWND) -> String {
    // SAFETY: plain value argument.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    let mut buffer = vec![0_u16; usize::try_from(len).unwrap_or(0) + 1];
    // SAFETY: the buffer is writable for its whole length.
    let read = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..usize::try_from(read).unwrap_or(0)])
}

fn describe(hwnd: HWND) -> Option<ActiveWindow> {
    let frame_pid = process_of(hwnd);
    if frame_pid == 0 {
        return None;
    }
    let (mut exe, mut aumid) = identity(frame_pid);
    let mut pid = frame_pid;
    if exe
        .as_deref()
        .is_some_and(|e| stem(e).eq_ignore_ascii_case("applicationframehost"))
    {
        pid = content_process(hwnd, frame_pid);
        (exe, aumid) = identity(pid);
    }
    let fallback_name = exe.as_deref().map(stem).unwrap_or_default();
    // SAFETY: no arguments.
    let own = unsafe { GetCurrentProcessId() };
    Some(ActiveWindow {
        id: hwnd.0 as usize,
        pid,
        title: title(hwnd),
        is_flair: frame_pid == own,
        elevated: crate::paste::imp::is_more_privileged(pid),
        is_shell: crate::paste::imp::is_shell(hwnd),
        names: vec![fallback_name.to_lowercase()],
        exe: exe.map(|e| e.to_lowercase()),
        aumid,
        fallback_name,
    })
}

pub fn active() -> Option<ActiveWindow> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    describe(hwnd)
}

pub fn give_back(target: &Target) {
    let hwnd = HWND(target.id as *mut _);
    if process_of(hwnd) != target.pid {
        return;
    }
    // SAFETY: any handle value is accepted; a dead window only fails.
    if !unsafe { SetForegroundWindow(hwnd) }.as_bool() {
        tracing::debug!("the target window did not take the focus");
    }
}

/// Brings a window to the front. Windows refuses it to a process that is
/// not in the foreground, unless a key was just pressed: `Alt` is pressed
/// and released first (as AutoHotkey does).
fn bring(hwnd: HWND) -> bool {
    // SAFETY: plain value arguments; a dead window only fails.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd).as_bool() {
            return true;
        }
    }
    let alt = [
        crate::input::imp::key_input(VK_MENU, false),
        crate::input::imp::key_input(VK_MENU, true),
    ];
    let _ = crate::input::imp::send(&alt);
    // SAFETY: as above.
    unsafe { SetForegroundWindow(hwnd) }.as_bool()
}

/// A window shown in the taskbar: top-level, visible, not owned, not
/// hidden by the system (suspended Store applications).
fn is_app_window(hwnd: HWND) -> bool {
    // SAFETY: plain value arguments; the attribute is written into a `u32`
    // of the announced size.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid())
        {
            return false;
        }
        let mut cloaked = 0_u32;
        let read = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        read.is_err() || cloaked == 0
    }
}

/// Windows of the application, from the top of the stack.
fn windows_of(app: &AppMatch) -> Vec<HWND> {
    struct Search<'a> {
        app: &'a AppMatch,
        found: Vec<HWND>,
    }
    extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` points to the `Search` below, alive for the call.
        let search = unsafe { &mut *(data.0 as *mut Search<'_>) };
        if is_app_window(hwnd) && describe(hwnd).is_some_and(|w| w.belongs_to(search.app)) {
            search.found.push(hwnd);
        }
        BOOL(1)
    }
    let mut search = Search {
        app,
        found: Vec::new(),
    };
    // SAFETY: the callback only uses `search`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) };
    search.found
}

pub fn raise(app: &AppMatch) -> bool {
    windows_of(app).first().is_some_and(|w| bring(*w))
}

thread_local! {
    /// What the event hooks of this thread saw.
    static SEEN: RefCell<Seen> = RefCell::default();
}

#[derive(Default)]
struct Seen {
    foreground: bool,
    shown: Vec<isize>,
}

extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    SEEN.with_borrow_mut(|seen| {
        if event == EVENT_SYSTEM_FOREGROUND {
            seen.foreground = true;
        } else if object == OBJID_WINDOW.0
            && child == CHILDID_SELF as i32
            // SAFETY: plain value arguments.
            && unsafe { GetAncestor(hwnd, GA_ROOT) } == hwnd
        {
            seen.shown.push(hwnd.0 as isize);
        }
    });
}

/// Removes the hooks when dropped.
struct Hooks(Vec<HWINEVENTHOOK>);

impl Drop for Hooks {
    fn drop(&mut self) {
        for hook in &self.0 {
            // SAFETY: hooks set by this thread, removed once.
            let _ = unsafe { UnhookWinEvent(*hook) };
        }
    }
}

fn hook(event: u32) -> Option<HWINEVENTHOOK> {
    // SAFETY: out-of-context hook: the callback runs on this thread, from
    // its message loop below.
    let hook = unsafe {
        SetWinEventHook(
            event,
            event,
            None,
            Some(on_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    (!hook.is_invalid()).then_some(hook)
}

pub fn wait(
    timeout: Duration,
    interrupt: &Interrupt,
    raise: Option<&AppMatch>,
    done: &mut dyn FnMut(&ActiveWindow) -> bool,
) -> Waited {
    let deadline = Instant::now() + timeout;
    let Some(event) = interrupt.handle() else {
        return Waited::TimedOut;
    };
    SEEN.with_borrow_mut(|s| *s = Seen::default());
    let mut hooks = Hooks(Vec::new());
    hooks.0.extend(hook(EVENT_SYSTEM_FOREGROUND));
    if raise.is_some() {
        hooks.0.extend(hook(EVENT_OBJECT_SHOW));
    }
    let check = |done: &mut dyn FnMut(&ActiveWindow) -> bool| active().is_some_and(|w| done(&w));
    if check(done) {
        return Waited::Done;
    }
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: one live event handle.
        let woke = unsafe { MsgWaitForMultipleObjects(Some(&[event]), false, ms, QS_ALLINPUT) };
        if woke == WAIT_OBJECT_0 {
            return Waited::Interrupted;
        }
        if woke.0 != WAIT_OBJECT_0.0 + 1 {
            return Waited::TimedOut;
        }
        let mut message = MSG::default();
        // SAFETY: `message` is writable; the callbacks run inside.
        while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: a message just received.
            unsafe { DispatchMessageW(&raw const message) };
        }
        let seen = SEEN.with_borrow_mut(std::mem::take);
        if let Some(app) = raise {
            // SAFETY: no arguments.
            let foreground = unsafe { GetForegroundWindow() }.0 as isize;
            for shown in seen.shown {
                let hwnd = HWND(shown as *mut _);
                if shown != foreground
                    && is_app_window(hwnd)
                    && describe(hwnd).is_some_and(|w| w.belongs_to(app))
                {
                    bring(hwnd);
                }
            }
        }
        if seen.foreground && check(done) {
            return Waited::Done;
        }
        if Instant::now() >= deadline {
            return Waited::TimedOut;
        }
    }
}

pub fn app_match(target: &LaunchTarget) -> AppMatch {
    match target {
        LaunchTarget::Path { path, .. } => {
            let is_link = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
            let exe = if is_link {
                let _com = crate::apps::windows::Com::init();
                crate::apps::windows::shortcut_target(path)
            } else {
                Some(path.clone())
            };
            let exe = exe.map(|e| e.to_string_lossy().into_owned());
            AppMatch {
                names: exe
                    .as_deref()
                    .map(|e| stem(e).to_lowercase())
                    .into_iter()
                    .collect(),
                exe: exe.map(|e| e.to_lowercase()),
                aumid: None,
            }
        }
        LaunchTarget::AppUserModelId(aumid) => AppMatch {
            names: Vec::new(),
            exe: None,
            aumid: Some(aumid.clone()),
        },
        LaunchTarget::DesktopEntry(_) => AppMatch::default(),
    }
}
