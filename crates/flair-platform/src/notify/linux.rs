//! `org.freedesktop.Notifications` on the session bus (GNOME, KDE and most
//! desktops, X11 and Wayland).
//!
//! A task of the D-Bus runtime lives exactly as long as a notification of
//! Flair: it holds the connection and listens to the clicks, then ends when
//! the notification is closed, clicked or withdrawn. Nothing is connected nor
//! listened to otherwise.
//!
//! The `ActivationToken` signal is ignored: Iced gives no way to hand the
//! token to an existing window. Flair's window is an X11 one wherever XWayland
//! exists, and takes the focus as it does for its shortcut.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use flair_core::notice::Notice;
use futures_lite::StreamExt;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::proxy::SignalStream;
use zbus::zvariant::Value;

use super::{Callback, Event, Notifier};

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// Name of Flair's `.desktop` file and of its installed icon.
const APP_ID: &str = "flair";
/// The service may be started by the first call (session start).
const TIMEOUT: Duration = Duration::from_secs(5);

enum Command {
    Send(Notice, u64),
    Withdraw,
}

pub struct Linux {
    callback: Callback,
    /// Bus to use instead of the session one (tests).
    address: Option<String>,
    /// To the task, while there is one.
    task: Mutex<Option<UnboundedSender<Command>>>,
}

impl Linux {
    pub fn new(callback: Callback) -> Self {
        Self {
            callback,
            address: None,
            task: Mutex::new(None),
        }
    }
}

impl Notifier for Linux {
    fn send(&self, notice: &Notice, n: u64) {
        let Ok(mut task) = self.task.lock() else {
            return;
        };
        let mut command = Command::Send(notice.clone(), n);
        if let Some(running) = &*task {
            match running.send(command) {
                Ok(()) => return,
                // Its notification is gone: a new task is needed.
                Err(returned) => command = returned.0,
            }
        }
        let runtime = match crate::dbus::runtime() {
            Ok(runtime) => runtime,
            Err(error) => {
                tracing::warn!(%error, "no D-Bus runtime for the notifications");
                (self.callback)(Event::Unsent(n));
                return;
            }
        };
        let (sender, receiver) = unbounded_channel();
        let _ = sender.send(command);
        *task = Some(sender);
        runtime.spawn(run(receiver, self.callback.clone(), self.address.clone()));
    }

    fn withdraw(&self) {
        if let Ok(task) = self.task.lock()
            && let Some(running) = &*task
        {
            let _ = running.send(Command::Withdraw);
        }
    }
}

/// The notification shown: its id for the service, and its notice number.
#[derive(Clone, Copy)]
struct Shown {
    id: u32,
    n: u64,
}

struct Session {
    proxy: zbus::Proxy<'static>,
    signals: SignalStream<'static>,
    /// The service reads the body as markup.
    markup: bool,
}

impl Session {
    async fn open(address: Option<&str>) -> zbus::Result<Self> {
        let connection = match address {
            Some(address) => zbus::connection::Builder::address(address)?.build().await?,
            None => zbus::Connection::session().await?,
        };
        let proxy = zbus::Proxy::new(&connection, SERVICE, PATH, SERVICE).await?;
        let capabilities: Vec<String> = proxy.call("GetCapabilities", &()).await?;
        // Before the first notification: no click can be missed.
        let signals = proxy.receive_all_signals().await?;
        Ok(Self {
            proxy,
            signals,
            markup: capabilities.iter().any(|c| c == "body-markup"),
        })
    }

    async fn notify(&self, notice: &Notice, replaces: u32) -> zbus::Result<u32> {
        let body = notice.body.as_deref().unwrap_or_default();
        let body = if self.markup {
            escape(body)
        } else {
            body.to_owned()
        };
        let hints: HashMap<&str, Value<'_>> = HashMap::from([
            ("desktop-entry", Value::from(APP_ID)),
            ("urgency", Value::from(1_u8)),
            ("suppress-sound", Value::from(true)),
        ]);
        self.proxy
            .call(
                "Notify",
                &(
                    "Flair",
                    replaces,
                    APP_ID,
                    notice.title.as_str(),
                    body,
                    ["default", ""].as_slice(),
                    hints,
                    -1_i32,
                ),
            )
            .await
    }

    async fn close(&self, id: u32) {
        // An error means it is already closed.
        let _: zbus::Result<()> = self.proxy.call("CloseNotification", &(id,)).await;
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

async fn within<T>(call: impl Future<Output = zbus::Result<T>>) -> zbus::Result<T> {
    tokio::time::timeout(TIMEOUT, call)
        .await
        .unwrap_or_else(|_| Err(zbus::Error::Failure("no answer".into())))
}

enum Next {
    Command(Option<Command>),
    Signal(Option<zbus::Message>),
}

async fn run(
    mut commands: UnboundedReceiver<Command>,
    callback: Callback,
    address: Option<String>,
) {
    let mut session: Option<Session> = None;
    let mut shown: Option<Shown> = None;
    loop {
        if shown.is_none() {
            // No notification left: the task ends, unless a command came
            // meanwhile (later ones start a new task).
            if session.is_some() {
                commands.close();
            }
            let Some(command) = commands.recv().await else {
                return;
            };
            let Command::Send(notice, n) = command else {
                continue;
            };
            shown = send(&mut session, address.as_deref(), &notice, n, 0, &callback).await;
            if shown.is_none() {
                // Refused: whatever waits is tried, then the task ends.
                commands.close();
            }
            continue;
        }
        let (Some(current), Some(open)) = (shown, session.as_mut()) else {
            return;
        };
        let next =
            futures_lite::future::or(async { Next::Command(commands.recv().await) }, async {
                Next::Signal(open.signals.next().await)
            })
            .await;
        match next {
            Next::Command(Some(Command::Send(notice, n))) => {
                shown = send(
                    &mut session,
                    address.as_deref(),
                    &notice,
                    n,
                    current.id,
                    &callback,
                )
                .await;
            }
            Next::Command(Some(Command::Withdraw)) => {
                open.close(current.id).await;
                shown = None;
            }
            // Flair stops, or the bus is gone.
            Next::Command(None) | Next::Signal(None) => return,
            Next::Signal(Some(message)) => match signal(&message) {
                Some(Signal::Clicked(id)) if id == current.id => {
                    callback(Event::Clicked(current.n));
                    // Some services keep it after a click.
                    open.close(id).await;
                    shown = None;
                }
                Some(Signal::Closed(id)) if id == current.id => shown = None,
                _ => {}
            },
        }
    }
}

/// Sends one notice, opening the session if needed.
async fn send(
    session: &mut Option<Session>,
    address: Option<&str>,
    notice: &Notice,
    n: u64,
    replaces: u32,
    callback: &Callback,
) -> Option<Shown> {
    let sent = within(async {
        let open = match session.take() {
            Some(open) => open,
            None => Session::open(address).await?,
        };
        session.insert(open).notify(notice, replaces).await
    })
    .await;
    match sent {
        Ok(id) => {
            tracing::info!(kind = ?notice.kind, "notification sent");
            callback(Event::Sent(n));
            Some(Shown { id, n })
        }
        Err(error) => {
            tracing::warn!(kind = ?notice.kind, %error, "notification not sent");
            callback(Event::Unsent(n));
            None
        }
    }
}

enum Signal {
    Clicked(u32),
    Closed(u32),
}

fn signal(message: &zbus::Message) -> Option<Signal> {
    let header = message.header();
    let body = message.body();
    match header.member()?.as_str() {
        "ActionInvoked" => {
            let (id, action) = body.deserialize::<(u32, String)>().ok()?;
            (action == "default").then_some(Signal::Clicked(id))
        }
        "NotificationClosed" => {
            let (id, _reason) = body.deserialize::<(u32, u32)>().ok()?;
            Some(Signal::Closed(id))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flair_core::notice::NoticeKind;
    use std::io::BufRead;
    use std::process::{Child, Stdio};
    use std::sync::{Arc, mpsc};
    use zbus::zvariant::OwnedValue;

    #[test]
    fn markup_is_escaped() {
        assert_eq!(escape("a < b & c > d"), "a &lt; b &amp; c &gt; d");
    }

    /// A call received by the fake service.
    #[derive(Debug)]
    enum Call {
        Notify {
            app: String,
            replaces: u32,
            icon: String,
            title: String,
            body: String,
            actions: Vec<String>,
            hints: HashMap<String, OwnedValue>,
            expire: i32,
        },
        Close(u32),
    }

    struct Fake {
        calls: mpsc::Sender<Call>,
        next: u32,
    }

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Fake {
        fn get_capabilities(&self) -> Vec<String> {
            vec!["actions".into(), "body".into(), "body-markup".into()]
        }

        #[allow(clippy::too_many_arguments)] // the specification's signature
        fn notify(
            &mut self,
            app: String,
            replaces: u32,
            icon: String,
            title: String,
            body: String,
            actions: Vec<String>,
            hints: HashMap<String, OwnedValue>,
            expire: i32,
        ) -> u32 {
            let _ = self.calls.send(Call::Notify {
                app,
                replaces,
                icon,
                title,
                body,
                actions,
                hints,
                expire,
            });
            if replaces == 0 {
                self.next += 1;
                self.next
            } else {
                replaces
            }
        }

        fn close_notification(&self, id: u32) {
            let _ = self.calls.send(Call::Close(id));
        }
    }

    struct Bus(Child);

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn bus() -> (Bus, String) {
        let mut child = std::process::Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon");
        let mut address = String::new();
        std::io::BufReader::new(child.stdout.take().expect("stdout"))
            .read_line(&mut address)
            .expect("address");
        (Bus(child), address.trim().to_owned())
    }

    const WAIT: Duration = Duration::from_secs(5);

    fn notice(title: &str) -> Notice {
        Notice {
            kind: NoticeKind::Test,
            title: title.into(),
            body: Some("a & b".into()),
            target: None,
        }
    }

    /// The task has ended: nothing is listened to any more.
    fn assert_ended(notifier: &Linux) {
        for _ in 0..100 {
            let ended = notifier
                .task
                .lock()
                .expect("lock")
                .as_ref()
                .is_some_and(UnboundedSender::is_closed);
            if ended {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("still listening");
    }

    /// `cargo test -p flair-platform -- --ignored notifications`
    #[test]
    #[ignore = "starts a D-Bus daemon"]
    fn notifications_on_a_test_bus() {
        let (_bus, address) = bus();
        let runtime = crate::dbus::runtime().expect("runtime");
        let (calls, received) = mpsc::channel();
        let (ready, connection) = mpsc::channel();
        let service_address = address.clone();
        runtime.spawn(async move {
            let connection = zbus::connection::Builder::address(service_address.as_str())
                .expect("address")
                .name(SERVICE)
                .expect("name")
                .serve_at(PATH, Fake { calls, next: 0 })
                .expect("object")
                .build()
                .await
                .expect("service");
            let _ = ready.send(connection);
        });
        let service = connection.recv_timeout(WAIT).expect("service ready");
        let emit = |member: &'static str, id: u32, action: Option<&'static str>| {
            let service = service.clone();
            runtime.spawn(async move {
                let none = None::<zbus::names::BusName<'_>>;
                match action {
                    Some(action) => {
                        service
                            .emit_signal(none, PATH, SERVICE, member, &(id, action))
                            .await
                    }
                    None => {
                        service
                            .emit_signal(none, PATH, SERVICE, member, &(id, 2_u32))
                            .await
                    }
                }
                .expect("signal");
            });
        };

        let (events, happened) = mpsc::channel();
        let mut notifier = Linux::new(Arc::new(move |event| {
            let _ = events.send(event);
        }));
        notifier.address = Some(address);

        // The first one.
        notifier.send(&notice("one"), 10);
        let Call::Notify {
            app,
            replaces,
            icon,
            title,
            body,
            actions,
            hints,
            expire,
        } = received.recv_timeout(WAIT).expect("notify")
        else {
            panic!("not a notification");
        };
        assert_eq!((app.as_str(), icon.as_str()), ("Flair", "flair"));
        assert_eq!((title.as_str(), body.as_str()), ("one", "a &amp; b"));
        assert_eq!((replaces, expire), (0, -1));
        assert_eq!(actions, ["default", ""]);
        let hint = |name: &str| Value::from(hints[name].try_clone().expect("hint"));
        assert_eq!(hint("desktop-entry"), Value::from("flair"));
        assert_eq!(hint("urgency"), Value::from(1_u8));
        assert_eq!(hint("suppress-sound"), Value::from(true));
        assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Sent(10)));

        // The second one replaces it.
        notifier.send(&notice("two"), 11);
        assert!(matches!(
            received.recv_timeout(WAIT),
            Ok(Call::Notify { replaces: 1, .. })
        ));
        assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Sent(11)));

        // A click on another application's notification, then on Flair's.
        emit("ActionInvoked", 99, Some("default"));
        assert!(happened.recv_timeout(Duration::from_millis(200)).is_err());
        emit("ActionInvoked", 1, Some("default"));
        assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Clicked(11)));
        assert!(matches!(received.recv_timeout(WAIT), Ok(Call::Close(1))));
        assert_ended(&notifier);

        // Withdrawn.
        notifier.send(&notice("three"), 12);
        assert!(matches!(
            received.recv_timeout(WAIT),
            Ok(Call::Notify { replaces: 0, .. })
        ));
        assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Sent(12)));
        notifier.withdraw();
        assert!(matches!(received.recv_timeout(WAIT), Ok(Call::Close(2))));
        assert_ended(&notifier);

        // Dismissed by the user.
        notifier.send(&notice("four"), 13);
        assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Sent(13)));
        emit("NotificationClosed", 3, None);
        assert_ended(&notifier);

        // No service on the bus.
        runtime.spawn(async move {
            let _ = service.release_name(SERVICE).await;
        });
        std::thread::sleep(Duration::from_millis(200));
        notifier.send(&notice("five"), 14);
        assert_eq!(happened.recv_timeout(WAIT), Ok(Event::Unsent(14)));
        assert_ended(&notifier);
    }
}
