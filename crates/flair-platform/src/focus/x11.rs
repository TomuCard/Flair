//! X11: EWMH properties of the root window, on short connections.

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flair_core::LaunchTarget;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, EventMask,
    Window as XWindow,
};
use x11rb::rust_connection::RustConnection;

use super::{ActiveWindow, AppMatch, LAUNCHERS, Target, Waited};
use crate::apps::desktop_entry::DesktopEntry;

type Waiter = Box<dyn Fn() -> bool + Send>;

/// Wakes a wait up from another thread: a pipe watched with the X
/// connection, and the waits on the GNOME Shell extension, told directly.
#[derive(Clone)]
pub struct Interrupt {
    pipe: Option<Arc<(OwnedFd, OwnedFd)>>,
    /// Each returns false once its wait is over.
    waiters: Arc<Mutex<Vec<Waiter>>>,
}

impl Default for Interrupt {
    fn default() -> Self {
        Self::new()
    }
}

impl Interrupt {
    pub fn new() -> Self {
        let mut fds = [0; 2];
        // SAFETY: `fds` is writable for two descriptors.
        let made = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) };
        let pipe = (made == 0).then(|| {
            // SAFETY: two descriptors just created, owned from here on.
            unsafe { Arc::new((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))) }
        });
        Self {
            pipe,
            waiters: Arc::default(),
        }
    }

    /// Every wait, now and later, returns at once.
    pub fn trigger(&self) {
        if let Ok(mut waiters) = self.waiters.lock() {
            waiters.retain(|w| w());
        }
        if let Some(pipe) = &self.pipe {
            // SAFETY: a live descriptor and a one-byte buffer.
            let _ = unsafe { libc::write(pipe.1.as_raw_fd(), [1_u8].as_ptr().cast(), 1) };
        }
    }

    fn fd(&self) -> Option<i32> {
        self.pipe.as_ref().map(|p| p.0.as_raw_fd())
    }

    /// Told when triggered (a wait that is not on the X connection).
    pub(super) fn subscribe(&self, waiter: Waiter) {
        if let Ok(mut waiters) = self.waiters.lock() {
            waiters.push(waiter);
        }
    }

    pub(super) fn is_triggered(&self) -> bool {
        let Some(fd) = self.fd() else { return false };
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid entry, no wait.
        unsafe { libc::poll(&raw mut poll, 1, 0) > 0 }
    }
}

struct X {
    conn: RustConnection,
    root: XWindow,
}

impl X {
    fn connect() -> Option<Self> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(Self { conn, root })
    }

    fn atom(&self, name: &str) -> Option<Atom> {
        Some(
            self.conn
                .intern_atom(false, name.as_bytes())
                .ok()?
                .reply()
                .ok()?
                .atom,
        )
    }

    fn property(&self, window: XWindow, name: &str, kind: impl Into<Atom>) -> Option<Vec<u8>> {
        let atom = self.atom(name)?;
        let reply = self
            .conn
            .get_property(false, window, atom, kind, 0, 4096)
            .ok()?
            .reply()
            .ok()?;
        Some(reply.value)
    }

    fn values(&self, window: XWindow, name: &str, kind: AtomEnum) -> Vec<u32> {
        let read = || {
            let atom = self.atom(name)?;
            let reply = self
                .conn
                .get_property(false, window, atom, kind, 0, 4096)
                .ok()?
                .reply()
                .ok()?;
            Some(reply.value32()?.collect())
        };
        read().unwrap_or_default()
    }

    fn active_id(&self) -> Option<XWindow> {
        self.values(self.root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW)
            .first()
            .copied()
            .filter(|w| *w != x11rb::NONE)
    }

    /// The desktop, a panel or a dock.
    fn is_shell(&self, window: XWindow) -> bool {
        let types = self.values(window, "_NET_WM_WINDOW_TYPE", AtomEnum::ATOM);
        !types.is_empty()
            && ["_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK"]
                .iter()
                .any(|name| self.atom(name).is_some_and(|atom| types.contains(&atom)))
    }

    fn describe(&self, window: XWindow) -> ActiveWindow {
        let pid = self
            .values(window, "_NET_WM_PID", AtomEnum::CARDINAL)
            .first()
            .copied()
            .unwrap_or(0);
        let class = self
            .property(window, "WM_CLASS", AtomEnum::STRING)
            .map(|v| String::from_utf8_lossy(&v).into_owned())
            .unwrap_or_default();
        let parts: Vec<&str> = class.split('\0').filter(|p| !p.is_empty()).collect();
        let title = self
            .atom("UTF8_STRING")
            .and_then(|utf8| self.property(window, "_NET_WM_NAME", utf8))
            .filter(|t| !t.is_empty())
            .or_else(|| self.property(window, "WM_NAME", AtomEnum::STRING))
            .map(|v| String::from_utf8_lossy(&v).into_owned())
            .unwrap_or_default();
        ActiveWindow {
            id: window as usize,
            pid,
            title,
            is_flair: pid == std::process::id(),
            elevated: false,
            is_shell: self.is_shell(window),
            names: parts.iter().map(|p| p.to_lowercase()).collect(),
            exe: None,
            aumid: None,
            fallback_name: parts.last().map(|p| (*p).to_owned()).unwrap_or_default(),
        }
    }

    fn activate(&self, window: XWindow) -> bool {
        let Some(atom) = self.atom("_NET_ACTIVE_WINDOW") else {
            return false;
        };
        // Source 2: asked by the user, so no focus-stealing prevention.
        let event =
            ClientMessageEvent::new(32, window, atom, [2_u32, x11rb::CURRENT_TIME, 0, 0, 0]);
        self.conn
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )
            .ok()
            .and_then(|c| c.check().ok())
            .is_some()
    }

    /// Windows of the application, the topmost first.
    fn windows_of(&self, app: &AppMatch) -> Vec<XWindow> {
        let mut list = self.values(self.root, "_NET_CLIENT_LIST_STACKING", AtomEnum::WINDOW);
        if list.is_empty() {
            list = self.values(self.root, "_NET_CLIENT_LIST", AtomEnum::WINDOW);
        }
        list.into_iter()
            .rev()
            .filter(|w| self.describe(*w).belongs_to(app))
            .collect()
    }
}

pub fn active() -> Option<ActiveWindow> {
    let x = X::connect()?;
    let id = x.active_id()?;
    Some(x.describe(id))
}

pub fn give_back(target: &Target) {
    let Ok(id) = XWindow::try_from(target.id) else {
        return;
    };
    if let Some(x) = X::connect()
        && !x.activate(id)
    {
        tracing::debug!("the target window cannot be activated");
    }
}

pub fn raise(app: &AppMatch) -> bool {
    let Some(x) = X::connect() else { return false };
    x.windows_of(app).first().is_some_and(|w| x.activate(*w))
}

pub fn wait(
    timeout: Duration,
    interrupt: &Interrupt,
    raise: Option<&AppMatch>,
    done: &mut dyn FnMut(&ActiveWindow) -> bool,
) -> Waited {
    let deadline = Instant::now() + timeout;
    let Some(x) = X::connect() else {
        return Waited::TimedOut;
    };
    let (Some(active), Some(clients)) = (x.atom("_NET_ACTIVE_WINDOW"), x.atom("_NET_CLIENT_LIST"))
    else {
        return Waited::TimedOut;
    };
    let watched = x
        .conn
        .change_window_attributes(
            x.root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .ok()
        .and_then(|c| c.check().ok());
    if watched.is_none() {
        return Waited::TimedOut;
    }
    let check = |done: &mut dyn FnMut(&ActiveWindow) -> bool| {
        x.active_id().is_some_and(|id| done(&x.describe(id)))
    };
    if interrupt.is_triggered() {
        return Waited::Interrupted;
    }
    if check(done) {
        return Waited::Done;
    }
    let mut known: Vec<XWindow> = raise.map(|app| x.windows_of(app)).unwrap_or_default();
    loop {
        // Events already read by the replies above.
        let mut changed = false;
        let mut listed = false;
        while let Ok(Some(event)) = x.conn.poll_for_event() {
            if let Event::PropertyNotify(e) = event {
                changed |= e.atom == active;
                listed |= e.atom == clients;
            }
        }
        if listed && let Some(app) = raise {
            // A new window of the application, shown without the focus.
            let now = x.windows_of(app);
            if let Some(new) = now.iter().find(|w| !known.contains(w)) {
                x.activate(*new);
            }
            known = now;
        }
        if changed && check(done) {
            return Waited::Done;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Waited::TimedOut;
        }
        let mut fds = vec![libc::pollfd {
            fd: x.conn.stream().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        if let Some(fd) = interrupt.fd() {
            fds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let ms = i32::try_from(left.as_millis().max(1)).unwrap_or(i32::MAX);
        // SAFETY: `fds` is valid and writable for its length.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
        if ready < 0 {
            return Waited::TimedOut;
        }
        if fds.get(1).is_some_and(|f| f.revents != 0) {
            return Waited::Interrupted;
        }
    }
}

pub fn app_match(target: &LaunchTarget) -> AppMatch {
    let mut names = Vec::new();
    let mut push = |name: &str| {
        let name = name.to_lowercase();
        if !name.is_empty() && !LAUNCHERS.contains(&name.as_str()) && !names.contains(&name) {
            names.push(name);
        }
    };
    match target {
        LaunchTarget::DesktopEntry(path) => {
            if let Some(stem) = path.file_stem() {
                push(&stem.to_string_lossy());
            }
            if let Some(entry) = std::fs::read_to_string(path)
                .ok()
                .and_then(|t| DesktopEntry::parse(&t))
            {
                if let Some(class) = entry.get("StartupWMClass") {
                    push(class);
                }
                if let Some(first) = entry.get("Exec").and_then(|e| e.split_whitespace().next())
                    && let Some(file) = Path::new(first.trim_matches('"')).file_name()
                {
                    push(&file.to_string_lossy());
                }
            }
        }
        LaunchTarget::Path { path, .. } => {
            if let Some(file) = path.file_name() {
                push(&file.to_string_lossy());
            }
        }
        LaunchTarget::AppUserModelId(_) => {}
    }
    AppMatch {
        names,
        exe: None,
        aumid: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_interrupt_stays_triggered() {
        let interrupt = Interrupt::new();
        assert!(!interrupt.is_triggered());
        interrupt.trigger();
        assert!(interrupt.is_triggered());
        assert!(interrupt.clone().is_triggered());
    }

    #[test]
    fn desktop_entries_tell_their_windows() {
        let dir = std::env::temp_dir().join(format!("flair-focus-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let file = dir.join("org.mozilla.firefox.desktop");
        std::fs::write(
            &file,
            "[Desktop Entry]\nName=Firefox\nExec=/usr/lib/firefox/firefox %u\nStartupWMClass=Firefox-esr\n",
        )
        .expect("write");
        let found = app_match(&LaunchTarget::DesktopEntry(file));
        assert_eq!(
            found.names,
            ["org.mozilla.firefox", "firefox-esr", "firefox"]
        );
        let flatpak = dir.join("org.gnome.Calculator.desktop");
        std::fs::write(
            &flatpak,
            "[Desktop Entry]\nExec=flatpak run org.gnome.Calculator\n",
        )
        .expect("write");
        let found = app_match(&LaunchTarget::DesktopEntry(flatpak));
        assert_eq!(found.names, ["org.gnome.calculator"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
