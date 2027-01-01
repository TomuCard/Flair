//! When the vault closes, and what goes with it. By default only when Flair
//! quits, or with `> verrouiller coffre`; two settings add the lock of the
//! session (`vault.lock_with_session`) and a time without use
//! (`vault.lock_after`). Nothing is watched and no timer runs unless one of
//! them is enabled and the vault is open.
//!
//! Also here: the window left out of the captures while a secret shows.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, SystemTime};

use iced::Task;

use super::super::{Flair, Message, Undo, after};
use super::Msg;
use crate::external::{self, External};

/// Time for the secret to leave the screen before the captures show Flair
/// again.
const LEFT_THE_SCREEN: Duration = Duration::from_millis(200);

/// What closes the open vault by itself.
#[derive(Default)]
pub struct Guard {
    /// Last use of the vault. The time of the clock: the one of the timers
    /// may stop while the computer sleeps.
    used: Option<SystemTime>,
    idle: Option<Idle>,
    session: Option<flair_platform::session::Watch>,
    /// Native handle of the window.
    window: Option<u64>,
    /// The captures do not show Flair.
    pub(super) hidden: bool,
}

/// The one timer. Dropped, its thread ends.
struct Idle {
    minutes: u32,
    _cancel: Sender<()>,
}

impl Idle {
    fn start(minutes: u32, left: Duration) -> Option<Self> {
        let (cancel, cancelled) = channel::<()>();
        std::thread::Builder::new()
            .name("vault-idle".into())
            .spawn(move || {
                if cancelled.recv_timeout(left) == Err(RecvTimeoutError::Timeout) {
                    external::send(External::VaultIdle);
                }
            })
            .ok()?;
        Some(Self {
            minutes,
            _cancel: cancel,
        })
    }
}

/// What is left of `minutes` since the last use. Nothing when the clock went
/// back: better to ask the password again.
fn left(minutes: u32, used: SystemTime, now: SystemTime) -> Duration {
    let limit = Duration::from_secs(u64::from(minutes) * 60);
    now.duration_since(used)
        .map_or(Duration::ZERO, |since| limit.saturating_sub(since))
}

impl Flair {
    /// The vault was used: the time without use starts again.
    pub(super) fn vault_used(&mut self) {
        self.vault.guard.used = Some(SystemTime::now());
    }

    fn time_left(&self) -> Duration {
        let now = SystemTime::now();
        left(
            self.config.vault.lock_after,
            self.vault.guard.used.unwrap_or(now),
            now,
        )
    }

    /// Watches what the settings ask for, only while the vault is open.
    pub(in crate::ui) fn guard_vault(&mut self) {
        let open = self.vault.vault.is_open();
        let minutes = if open {
            self.config.vault.lock_after
        } else {
            0
        };
        if minutes == 0 {
            self.vault.guard.idle = None;
        } else if self
            .vault
            .guard
            .idle
            .as_ref()
            .is_none_or(|i| i.minutes != minutes)
        {
            self.vault.guard.idle = Idle::start(minutes, self.time_left());
        }
        let watched = open && self.config.vault.lock_with_session;
        if watched != self.vault.guard.session.is_some() {
            self.vault.guard.session = watched
                .then(|| flair_platform::session::watch(|| external::send(External::SessionLeft)))
                .flatten();
        }
    }

    /// The timer ended: the vault closes, unless it was used meanwhile.
    pub(in crate::ui) fn vault_idle(&mut self) -> Task<Message> {
        self.vault.guard.idle = None;
        if self.vault.vault.is_open()
            && self.config.vault.lock_after > 0
            && self.time_left().is_zero()
        {
            return self.close_now();
        }
        self.guard_vault();
        Task::none()
    }

    /// Not used for too long, noticed as Flair shows: a timer may be late
    /// after the computer slept.
    pub(super) fn close_if_idle(&mut self) {
        if self.vault.vault.is_open()
            && self.config.vault.lock_after > 0
            && self.time_left().is_zero()
        {
            self.close_vault();
        }
    }

    pub(in crate::ui) fn session_left(&mut self) -> Task<Message> {
        if self.config.vault.lock_with_session {
            self.close_now()
        } else {
            Task::none()
        }
    }

    /// Closes the vault, and shows the search again if Flair is there.
    fn close_now(&mut self) -> Task<Message> {
        let covered = self.vault_covers();
        if !self.close_vault() || !self.visible {
            return Task::none();
        }
        if covered {
            self.back_to_search()
        } else {
            self.refresh_accounts()
        }
    }

    /// Closes the vault: its key, its accounts and everything shown, typed
    /// or copied from it. False when it was already closed.
    pub(in crate::ui) fn close_vault(&mut self) -> bool {
        let was_open = self.vault.vault.close();
        self.vault.closings = self.vault.closings.wrapping_add(1);
        self.vault.gate = None;
        self.vault.waiting = None;
        self.vault.typing = None;
        // The page of the generator alone holds nothing of the vault.
        self.vault.generator = self.vault.generator.take().filter(|page| page.alone());
        self.vault.editor = None;
        self.undo.retain(|u| !matches!(u, Undo::Vault(_)));
        self.results
            .retain(|r| r.provider != flair_core::ProviderKind::Vault);
        self.selected = 0;
        self.favorite_flash = None;
        #[cfg(not(test))]
        flair_platform::clipboard::forget_secret();
        self.guard_vault();
        if was_open {
            tracing::info!("vault closed");
        }
        was_open
    }

    /// The window is ready: a new one is in the captures.
    pub(in crate::ui) fn vault_window(&mut self, raw: u64) {
        self.vault.guard.window = Some(raw);
        if self.vault.guard.hidden {
            flair_platform::window::hide_from_captures(raw, true);
        }
    }

    /// A password or a phrase is on the screen in clear.
    pub(super) fn secret_in_clear(&self) -> bool {
        self.visible
            && (self.vault.generator.is_some()
                || self.vault.gate.as_deref().is_some_and(|g| g.shows_phrase())
                || self.vault.editor.as_deref().is_some_and(|e| e.is_shown()))
    }

    /// Leaves the window out of the captures while a secret shows (Windows).
    /// It comes back a moment after: the last frame drawn still shows it.
    /// Nothing changes while the window is hidden.
    pub(in crate::ui) fn sync_captures(&mut self) -> Option<Task<Message>> {
        let secret = self.secret_in_clear();
        if secret == self.vault.guard.hidden {
            return None;
        }
        // Changed on a hidden window, Windows leaves its border on the
        // screen: it comes back into the captures once shown again.
        if !self.visible {
            return None;
        }
        self.vault.guard.hidden = secret;
        if secret {
            self.set_captures();
            return None;
        }
        cfg!(windows).then(|| after(LEFT_THE_SCREEN, Message::Vault(Msg::SecretGone)))
    }

    pub(super) fn set_captures(&self) {
        if let Some(raw) = self.vault.guard.window {
            flair_platform::window::hide_from_captures(raw, self.vault.guard.hidden);
        }
    }
}

#[cfg(test)]
impl Guard {
    pub fn set_used(&mut self, used: SystemTime) {
        self.used = Some(used);
    }

    /// A timer runs, the session is watched.
    pub fn watching(&self) -> (bool, bool) {
        (self.idle.is_some(), self.session.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_counts_from_the_last_use() {
        let used = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let after = |s| used + Duration::from_secs(s);
        assert_eq!(left(5, used, used), Duration::from_secs(300));
        assert_eq!(left(5, used, after(299)), Duration::from_secs(1));
        assert_eq!(left(5, used, after(300)), Duration::ZERO);
        assert_eq!(left(5, used, after(86_400)), Duration::ZERO);
        // The clock went back.
        assert_eq!(left(5, after(10), used), Duration::ZERO);
    }
}
