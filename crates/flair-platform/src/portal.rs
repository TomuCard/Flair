//! What the XDG portals share (Linux): their address, the wait for the
//! answer of a request, Flair's application id, and calls from threads
//! outside the D-Bus runtime.

use std::collections::HashMap;
use std::time::Duration;

use futures_lite::StreamExt;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

pub const DESTINATION: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
/// Application id for the portals: the name of Flair's `.desktop` file.
const APP_ID: &str = "flair";

/// Waits for the `Response` of a portal request: `(code, results)`. Code 0:
/// done; 1: cancelled by the user; 2: failed.
pub async fn request(
    connection: &zbus::Connection,
    token: &str,
    call: impl std::future::Future<Output = zbus::Result<OwnedObjectPath>>,
) -> zbus::Result<(u32, HashMap<String, OwnedValue>)> {
    // The request object path is known in advance: subscribe first, so the
    // answer cannot be missed.
    let sender = connection
        .unique_name()
        .map(|n| n.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let path = format!("{PATH}/request/{sender}/{token}");
    let proxy = zbus::Proxy::new(
        connection,
        DESTINATION,
        path,
        "org.freedesktop.portal.Request",
    )
    .await?;
    let mut responses = proxy.receive_signal("Response").await?;
    call.await?;
    let message = responses
        .next()
        .await
        .ok_or_else(|| zbus::Error::Failure("no portal response".into()))?;
    message.body().deserialize()
}

/// The session a `CreateSession` answer names.
pub fn session_handle(
    code: u32,
    results: &HashMap<String, OwnedValue>,
) -> zbus::Result<OwnedObjectPath> {
    results
        .get("session_handle")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| String::try_from(v).ok())
        .and_then(|s| OwnedObjectPath::try_from(s).ok())
        .filter(|_| code == 0)
        .ok_or_else(|| zbus::Error::Failure(format!("session refused ({code})")))
}

/// Closes a portal session.
pub async fn close_session(connection: &zbus::Connection, session: &OwnedObjectPath) {
    let closed = connection
        .call_method(
            Some(DESTINATION),
            session.as_str(),
            Some("org.freedesktop.portal.Session"),
            "Close",
            &(),
        )
        .await;
    if let Err(e) = closed {
        tracing::debug!(error = %e, "portal session not closed");
    }
}

/// The `version` of a portal interface; `None` when the desktop lacks it.
/// Read with `Properties.Get`: a proxy would cache every property first, and
/// warn when the interface is missing.
pub async fn version(connection: &zbus::Connection, interface: &str) -> Option<u32> {
    let reply = connection
        .call_method(
            Some(DESTINATION),
            PATH,
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &(interface, "version"),
        )
        .await
        .ok()?;
    let value: OwnedValue = reply.body().deserialize().ok()?;
    u32::try_from(value).ok()
}

/// Options of a request: its `handle_token` and more.
pub fn options<'a>(token: &'a str) -> HashMap<&'static str, Value<'a>> {
    let mut options = HashMap::new();
    options.insert("handle_token", Value::from(token));
    options
}

/// Tells the portal which application this connection belongs to.
///
/// Without it the portal guesses from the systemd scope, which only names the
/// app when the desktop started Flair (session start, app grid): started from
/// a terminal, Flair got `NotAllowed: An app id is required` and no shortcut.
/// The id must name a `.desktop` file (`flair.desktop`, written by the
/// installation). Must come before any other portal call on the connection;
/// older portals lack the interface, and the scope's guess remains.
pub async fn register_app_id(connection: &zbus::Connection) {
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    if let Err(e) = connection
        .call_method(
            Some(DESTINATION),
            PATH,
            Some("org.freedesktop.host.portal.Registry"),
            "Register",
            &(APP_ID, options),
        )
        .await
    {
        tracing::debug!(error = %e, "portal app id not registered");
    }
}

/// Runs `future` on the D-Bus runtime and waits for it from another thread
/// (never from the runtime's own). `None`: no runtime, or `timeout` passed.
pub fn block_on<T: Send + 'static>(
    future: impl std::future::Future<Output = T> + Send + 'static,
    timeout: Option<Duration>,
) -> Option<T> {
    let runtime = crate::dbus::runtime().ok()?;
    let (tx, rx) = std::sync::mpsc::channel();
    runtime.spawn(async move {
        let _ = tx.send(future.await);
    });
    match timeout {
        Some(timeout) => rx.recv_timeout(timeout).ok(),
        None => rx.recv().ok(),
    }
}

/// Flair's application id, as the portals read it from its systemd scope.
const SCOPE_APP: &str = "flair";

/// Puts Flair in a systemd scope of its own, `app-flair-<pid>.scope`, when
/// it was started outside one (from a terminal). The portals know an
/// application by its scope: the desktop starts Flair in
/// `app-gnome-flair-<pid>.scope` (id `flair`), a terminal in its own (no
/// id). Their permissions follow the id, so the keyboard allowed to one was
/// asked again for the other; GNOME 46's portal has no other way to name
/// the application (`org.freedesktop.host.portal.Registry` came later).
/// Before any portal call.
pub fn enter_app_scope() {
    let cgroup = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let unit = cgroup
        .lines()
        .find_map(|l| l.strip_prefix("0::"))
        .and_then(|path| path.rsplit('/').next())
        .unwrap_or_default();
    if app_id_of(unit).as_deref() == Some(SCOPE_APP) {
        return;
    }
    let pid = std::process::id();
    let name = format!("app-{SCOPE_APP}-{pid}.scope");
    let moved = block_on(
        async move {
            let connection = zbus::Connection::session().await?;
            let properties: Vec<(&str, Value<'_>)> = vec![
                ("PIDs", Value::from(vec![pid])),
                ("Description", Value::from("Flair")),
            ];
            let aux: Vec<(&str, Vec<(&str, Value<'_>)>)> = Vec::new();
            connection
                .call_method(
                    Some("org.freedesktop.systemd1"),
                    "/org/freedesktop/systemd1",
                    Some("org.freedesktop.systemd1.Manager"),
                    "StartTransientUnit",
                    &(name.as_str(), "fail", properties, aux),
                )
                .await
                .map(drop)
        },
        Some(Duration::from_secs(2)),
    );
    match moved {
        Some(Ok(())) => tracing::info!("own systemd scope entered"),
        Some(Err(e)) => tracing::debug!(error = %e, "no systemd scope"),
        None => tracing::debug!("no systemd scope: no answer"),
    }
}

/// The application id the portals read from a systemd unit name:
/// `app-[<launcher>-]<id>[-<random>].scope` or `app-[<launcher>-]<id>[@<random>].service`.
fn app_id_of(unit: &str) -> Option<String> {
    let rest = unit.strip_prefix("app-")?;
    let rest = if let Some(scope) = rest.strip_suffix(".scope") {
        scope.rsplit_once('-').map_or(scope, |(name, _)| name)
    } else {
        let service = rest.strip_suffix(".service")?;
        service.split_once('@').map_or(service, |(name, _)| name)
    };
    let id = rest.split_once('-').map_or(rest, |(_, id)| id);
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_ids_come_from_scopes() {
        assert_eq!(
            app_id_of("app-gnome-flair-2207.scope").as_deref(),
            Some("flair")
        );
        assert_eq!(app_id_of("app-flair-4511.scope").as_deref(), Some("flair"));
        assert_eq!(
            app_id_of("app-gnome-flair@3.service").as_deref(),
            Some("flair")
        );
        assert_eq!(app_id_of("vte-spawn-1b2c.scope"), None);
        assert_eq!(app_id_of("session-2.scope"), None);
    }
}
