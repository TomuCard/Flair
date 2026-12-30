//! The end of the presence of the user: session locked or left, computer put
//! to sleep. Watched only while someone asks for it (`vault.lock_with_session`
//! with an open vault), from a thread that sleeps until the system speaks.
//!
//! Windows: session notifications and `WM_POWERBROADCAST` on a hidden window.
//! Linux: logind (`Lock`, `LockedHint`, `PrepareForSleep`). GNOME and KDE
//! lock by themselves and only set the hint.

/// Watching, until dropped.
pub struct Watch(#[allow(dead_code)] imp::Watch);

/// Calls `on_leave` each time the session is locked or left, or the computer
/// goes to sleep. `None` when the system cannot tell.
pub fn watch(on_leave: impl Fn() + Send + Sync + 'static) -> Option<Watch> {
    imp::watch(Box::new(on_leave)).map(Watch)
}

type OnLeave = Box<dyn Fn() + Send + Sync>;

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::sync::mpsc;

    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Power::{
        RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification,
    };
    use windows::Win32::System::RemoteDesktop::{
        NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DestroyWindow,
        DispatchMessageW, GetMessageW, MSG, PBT_APMSUSPEND, PostMessageW, PostQuitMessage,
        RegisterClassW, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_POWERBROADCAST,
        WM_WTSSESSION_CHANGE, WNDCLASSW, WS_EX_TOOLWINDOW, WTS_CONSOLE_DISCONNECT,
        WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK, WTS_SESSION_LOGOFF,
    };
    use windows::core::w;

    use super::OnLeave;

    thread_local! {
        /// What the window of this thread calls.
        static ON_LEAVE: RefCell<Option<OnLeave>> = const { RefCell::new(None) };
    }

    pub struct Watch {
        hwnd: isize,
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: the window lives until it handles this message; its
            // thread ends with it.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    }

    pub fn watch(on_leave: OnLeave) -> Option<Watch> {
        let (ready, started) = mpsc::channel();
        std::thread::Builder::new()
            .name("session-watch".into())
            .spawn(move || run(on_leave, &ready))
            .ok()?;
        let hwnd = started.recv().ok().flatten()?;
        Some(Watch { hwnd })
    }

    fn run(on_leave: OnLeave, ready: &mpsc::Sender<Option<isize>>) {
        let class = w!("FlairSession");
        let definition = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            lpszClassName: class,
            ..Default::default()
        };
        // SAFETY: a valid class whose strings are static. Registering it
        // again (second start) fails without harm.
        unsafe { RegisterClassW(&raw const definition) };
        // A real window, never shown: message-only ones are not told when
        // the computer goes to sleep.
        // SAFETY: window of the class above, no other pointer.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        };
        let Ok(hwnd) = window else {
            tracing::error!("session: no window");
            let _ = ready.send(None);
            return;
        };
        ON_LEAVE.with_borrow_mut(|f| *f = Some(on_leave));
        // SAFETY: a live window of this thread.
        if let Err(e) = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } {
            tracing::error!("session: cannot be told of the lock: {e}");
            // SAFETY: own window, destroyed once on its thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            let _ = ready.send(None);
            return;
        }
        // Computers in modern standby only tell those who registered.
        // SAFETY: a live window of this thread, as the flag says.
        let sleep = unsafe {
            RegisterSuspendResumeNotification(HANDLE(hwnd.0), DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        tracing::debug!("session: watched");
        let _ = ready.send(Some(hwnd.0 as isize));
        let mut message = MSG::default();
        // SAFETY: `message` is writable; 0 is WM_QUIT, -1 an error.
        while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
            // SAFETY: a message just received.
            unsafe { DispatchMessageW(&raw const message) };
        }
        if let Ok(sleep) = sleep {
            // SAFETY: the handle received above, released once.
            let _ = unsafe { UnregisterSuspendResumeNotification(sleep) };
        }
        ON_LEAVE.with_borrow_mut(|f| *f = None);
        tracing::debug!("session: no longer watched");
    }

    fn leave() {
        ON_LEAVE.with_borrow(|f| {
            if let Some(f) = f {
                f();
            }
        });
    }

    extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let code = u32::try_from(w.0).unwrap_or_default();
        match message {
            WM_WTSSESSION_CHANGE
                if matches!(
                    code,
                    WTS_SESSION_LOCK
                        | WTS_SESSION_LOGOFF
                        | WTS_CONSOLE_DISCONNECT
                        | WTS_REMOTE_DISCONNECT
                ) =>
            {
                leave();
            }
            WM_POWERBROADCAST if code == PBT_APMSUSPEND => leave(),
            WM_CLOSE => {
                // SAFETY: registered on this window, still alive.
                let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
            }
            WM_DESTROY => {
                // SAFETY: no pointer argument.
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
            _ => {}
        }
        // SAFETY: the arguments received (WM_CLOSE destroys the window).
        unsafe { DefWindowProcW(hwnd, message, w, l) }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::collections::HashMap;

    use futures_lite::StreamExt;
    use zbus::zvariant::{OwnedObjectPath, OwnedValue};
    use zbus::{Connection, Proxy};

    use super::OnLeave;

    const LOGIND: &str = "org.freedesktop.login1";
    const MANAGER: &str = "org.freedesktop.login1.Manager";
    const SESSION: &str = "org.freedesktop.login1.Session";

    pub struct Watch(tokio::task::AbortHandle);

    impl Drop for Watch {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    pub fn watch(on_leave: OnLeave) -> Option<Watch> {
        let runtime = crate::dbus::runtime().ok()?;
        let task = runtime.spawn(async move {
            let followed = match Connection::system().await {
                Ok(connection) => follow(&connection, &*on_leave).await,
                Err(e) => Err(e),
            };
            if let Err(e) = followed {
                tracing::warn!("session: neither the lock nor the sleep is known: {e}");
            }
        });
        Some(Watch(task.abort_handle()))
    }

    /// Path of the session of the user: the one of the desktop when Flair
    /// was started outside of it (a user service).
    async fn session_path(manager: &Proxy<'_>) -> zbus::Result<OwnedObjectPath> {
        if let Ok(id) = std::env::var("XDG_SESSION_ID")
            && let Ok(path) = manager.call("GetSession", &(id.as_str(),)).await
        {
            return Ok(path);
        }
        let user = Proxy::new(
            manager.connection(),
            LOGIND,
            "/org/freedesktop/login1/user/self",
            "org.freedesktop.login1.User",
        )
        .await?;
        let (_, path): (String, OwnedObjectPath) = user.get_property("Display").await?;
        Ok(path)
    }

    async fn follow(connection: &Connection, on_leave: &(dyn Fn() + Sync)) -> zbus::Result<()> {
        let manager = Proxy::new(connection, LOGIND, "/org/freedesktop/login1", MANAGER).await?;
        let path = session_path(&manager).await?;
        let session = Proxy::new(connection, LOGIND, path.clone(), SESSION).await?;
        let properties =
            Proxy::new(connection, LOGIND, path, "org.freedesktop.DBus.Properties").await?;
        // Falling asleep, not waking up.
        let sleeping = manager
            .receive_signal("PrepareForSleep")
            .await?
            .filter(|m| m.body().deserialize::<bool>().unwrap_or_default())
            .map(|_| ());
        let asked = session.receive_signal("Lock").await?.map(|_| ());
        let locked = properties
            .receive_signal("PropertiesChanged")
            .await?
            .filter(|m| {
                m.body()
                    .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                    .is_ok_and(|(interface, changed, _)| {
                        interface == SESSION
                            && changed
                                .get("LockedHint")
                                .is_some_and(|v| bool::try_from(v).unwrap_or_default())
                    })
            })
            .map(|_| ());
        tracing::debug!("session: watched");
        let mut left = Box::pin(sleeping.or(asked).or(locked));
        while left.next().await.is_some() {
            on_leave();
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::BufRead;
        use std::process::{Child, Command, Stdio};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;

        /// A private bus, stopped with the test.
        struct Bus(Child, String);

        impl Bus {
            fn start() -> Option<Self> {
                let mut bus = Command::new("dbus-daemon")
                    .args(["--session", "--nofork", "--print-address"])
                    .stdout(Stdio::piped())
                    .spawn()
                    .ok()?;
                let mut address = String::new();
                std::io::BufReader::new(bus.stdout.take()?)
                    .read_line(&mut address)
                    .ok()?;
                Some(Self(bus, address.trim().to_owned()))
            }
        }

        impl Drop for Bus {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }

        struct User;

        #[zbus::interface(name = "org.freedesktop.login1.User")]
        impl User {
            #[zbus(property)]
            fn display(&self) -> (String, OwnedObjectPath) {
                let path = "/org/freedesktop/login1/session/_31";
                (
                    "1".into(),
                    OwnedObjectPath::try_from(path).expect("valid path"),
                )
            }
        }

        async fn connect(address: &str) -> Connection {
            zbus::connection::Builder::address(address)
                .expect("address")
                .build()
                .await
                .expect("bus")
        }

        #[test]
        #[ignore = "needs dbus-daemon"]
        fn locking_and_sleeping_are_told() {
            let bus = Bus::start().expect("dbus-daemon");
            let count = std::sync::Arc::new(AtomicUsize::new(0));
            let seen = count.clone();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime");
            runtime.block_on(async move {
                let logind = connect(&bus.1).await;
                logind
                    .object_server()
                    .at("/org/freedesktop/login1/user/self", User)
                    .await
                    .expect("user");
                logind.request_name(LOGIND).await.expect("name");
                let flair = connect(&bus.1).await;
                let task = tokio::spawn(async move {
                    follow(&flair, &|| {
                        seen.fetch_add(1, Ordering::Relaxed);
                    })
                    .await
                });
                tokio::time::sleep(Duration::from_millis(500)).await;

                let manager = "/org/freedesktop/login1";
                let session = "/org/freedesktop/login1/session/_31";
                let none: Option<&str> = None;
                let hint = |on: bool| {
                    (
                        SESSION,
                        HashMap::from([("LockedHint", zbus::zvariant::Value::from(on))]),
                        Vec::<String>::new(),
                    )
                };
                let properties = "org.freedesktop.DBus.Properties";
                let changed = "PropertiesChanged";
                let expect = async |n: usize, what: &str| {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    assert_eq!(count.load(Ordering::Relaxed), n, "{what}");
                };
                let sleep = "PrepareForSleep";
                logind
                    .emit_signal(none, manager, MANAGER, sleep, &(true,))
                    .await
                    .expect("signal");
                expect(1, "falling asleep").await;
                logind
                    .emit_signal(none, manager, MANAGER, sleep, &(false,))
                    .await
                    .expect("signal");
                expect(1, "waking up").await;
                logind
                    .emit_signal(none, session, SESSION, "Lock", &())
                    .await
                    .expect("signal");
                expect(2, "asked to lock").await;
                logind
                    .emit_signal(none, session, properties, changed, &hint(true))
                    .await
                    .expect("signal");
                expect(3, "locked").await;
                logind
                    .emit_signal(none, session, properties, changed, &hint(false))
                    .await
                    .expect("signal");
                expect(3, "unlocked").await;
                task.abort();
            });
        }
    }
}
