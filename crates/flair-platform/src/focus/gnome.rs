//! Wayland on GNOME: the windows through Flair's GNOME Shell extension
//! (`crate::gnome_shell`). Waits are told by its signals, never polled.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::{ActiveWindow, AppMatch, Interrupt, Waited};
use crate::gnome_shell::{self, Seen, ShellWindow};

fn describe(window: ShellWindow) -> ActiveWindow {
    let names = window.names();
    let fallback_name = [&window.wm_class, &window.wm_instance, &window.app]
        .into_iter()
        .find(|n| !n.is_empty())
        .map(|n| n.trim_end_matches(".desktop").to_owned())
        .unwrap_or_default();
    ActiveWindow {
        id: usize::try_from(window.id).unwrap_or(usize::MAX),
        pid: window.pid,
        is_flair: window.pid == std::process::id(),
        elevated: false,
        // The extension only tells the windows of the applications.
        is_shell: false,
        title: window.title,
        names,
        exe: None,
        aumid: None,
        fallback_name,
    }
}

pub fn active() -> Option<ActiveWindow> {
    gnome_shell::active().map(describe)
}

pub fn raise(app: &AppMatch) -> bool {
    gnome_shell::activate(&app.names)
}

enum Event {
    Seen(Seen),
    Interrupted,
}

pub fn wait(
    timeout: Duration,
    interrupt: &Interrupt,
    raise: Option<&AppMatch>,
    done: &mut dyn FnMut(&ActiveWindow) -> bool,
) -> Waited {
    let deadline = Instant::now() + timeout;
    let (send, events) = mpsc::channel::<Event>();
    let forward = send.clone();
    interrupt.subscribe(Box::new(move || forward.send(Event::Interrupted).is_ok()));
    // Watched before the first look: no change falls between the two.
    let Some(_watch) = gnome_shell::watch(Box::new(move |seen| {
        let _ = send.send(Event::Seen(seen));
    })) else {
        return Waited::TimedOut;
    };
    if interrupt.is_triggered() {
        return Waited::Interrupted;
    }
    if active().is_some_and(|w| done(&w)) {
        return Waited::Done;
    }
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Waited::TimedOut;
        }
        match events.recv_timeout(left) {
            Ok(Event::Interrupted) => return Waited::Interrupted,
            Ok(Event::Seen(Seen::Active(Some(window)))) => {
                if done(&describe(window)) {
                    return Waited::Done;
                }
            }
            Ok(Event::Seen(Seen::Active(None))) => {}
            Ok(Event::Seen(Seen::Created(names))) => {
                // A window of the application, shown without the focus.
                if let Some(app) = raise
                    && names.iter().any(|n| app.names.contains(n))
                {
                    gnome_shell::activate(&app.names);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => return Waited::TimedOut,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Waited::TimedOut,
        }
    }
}
