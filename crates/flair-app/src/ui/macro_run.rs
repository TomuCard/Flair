//! Playing a macro (`PROMPT-MACRO.md` section 6): checked, its arguments
//! asked, then Flair hides, gives the focus back to the window used before
//! it, and the script runs on a `macro` thread created for it. The stop key
//! is watched only while it runs; Flair's shortcut stops it too.
//!
//! [`SystemHost`] is the real system of the runtime: keys and text
//! (`flair_platform::input`), clipboard, windows (`flair_platform::focus`)
//! and applications.
//!
//! Privacy: only the id of the macro, a line, a function name and durations
//! are logged; never the script, values, keys, texts, titles nor messages.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flair_core::macros::check::{ArgumentKey, Checker, Place, Problem, ProblemKind};
use flair_core::macros::keys::{Key, KeyCombo};
use flair_core::notice::{Notice, NoticeKind, NoticeTarget};
use flair_core::settings::Hotkey;
use flair_platform::focus::{self, AppMatch, Interrupt, Waited};
use flair_platform::input::{InputError, Keyboard};
use flair_platform::paste::PasteKeys;
use flair_providers::apps::AppsProvider;
use flair_providers::calc::{Clock, SystemClock};
use flair_providers::macros::runtime::{
    self, Host, HostError, Job, Outcome, RunError, Services, Stop, StopCause, Timing,
};
use flair_providers::macros::{self, ID_PREFIX};
use iced::Task;

use super::{Flair, Message};
use crate::commands::info;
use crate::external::{self, External};
use crate::sources::flair_combo;

/// After `launch`, the first wait for the window; then a window of the
/// application already open is brought to the front (an application with a
/// single instance creates none).
const FIRST_WAIT: Duration = Duration::from_secs(2);
/// `focus`: how long the window may take to come to the front.
const FOCUS_WAIT: Duration = Duration::from_secs(2);
/// X11 tells the observer our own keys a moment after they are sent.
#[cfg(target_os = "linux")]
const OWN_KEYS_DELAY: Duration = Duration::from_millis(20);
/// After pasting characters the keyboard cannot type, before the clipboard
/// is put back (the application reads it when the paste arrives).
const MISSING_PASTE_SETTLE: Duration = Duration::from_millis(250);

/// The id of a trial from the editor: its script is the draft.
pub const TRIAL_ID: &str = "trial";

/// The macro being played.
pub struct Running {
    id: String,
    stop: Arc<Stop>,
}

impl Running {
    /// Something else that types, and stops the same way (an account of the
    /// vault).
    pub(super) fn new(id: &str, stop: Arc<Stop>) -> Self {
        Self {
            id: id.to_owned(),
            stop,
        }
    }
}

#[cfg(test)]
impl Running {
    pub(super) fn for_tests(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            stop: Stop::new(),
        }
    }
}

/// The end of a macro, sent to the interface.
#[derive(Clone, PartialEq, Eq)]
pub struct MacroDone {
    pub id: String,
    pub name: String,
    pub outcome: Outcome,
    pub took: Duration,
    /// What `print` said, for a trial (never logged).
    pub console: Vec<String>,
    /// Windows could not be seen: Flair's GNOME Shell extension waits for
    /// the next session.
    pub needs_new_session: bool,
}

impl std::fmt::Debug for MacroDone {
    // Neither the name nor the console (privacy).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacroDone")
            .field("id", &self.id)
            .field("took", &self.took)
            .finish_non_exhaustive()
    }
}

impl Flair {
    /// `Enter` on a macro: checked, then its arguments asked, then played.
    pub(super) fn run_macro(&mut self, id: &str) -> Task<Message> {
        if self.running.is_some() {
            return self.message(vec![info(self.i18n.t("macro-already-running"), None)]);
        }
        let found = self.macros.store().and_then(|mut store| {
            store
                .get(id)
                .map(|m| (m.script.clone(), m.name.clone(), m.icon))
        });
        let Some((script, name, icon)) = found else {
            return Task::none();
        };
        let apps = self.sources.as_ref().map(|s| &s.apps);
        let on_this_computer = |name: &str| apps.is_none_or(|apps| apps.knows(name));
        let report = macros::check(
            &Checker::new(),
            &script,
            &self.snippets,
            flair_combo(&self.config).as_ref(),
            Some(&on_this_computer),
        );
        // Never the messages: they quote the script.
        tracing::info!(
            %id,
            errors = report.errors.len(),
            warnings = report.warnings.len(),
            line = report.errors.first().map(|p| p.place.line),
            "macro checked"
        );
        if !report.errors.is_empty() && !self.visible {
            // Its shortcut, pressed in another application.
            let first = &report.errors[0];
            return self.notify(Notice {
                kind: NoticeKind::MacroFailed,
                title: self.i18n.t_args("macro-not-played", &[("name", &name)]),
                body: Some(first.line_message(&self.i18n)),
                target: Some(NoticeTarget::Macro {
                    id: id.to_owned(),
                    line: Some(first.place.line),
                }),
            });
        }
        if !report.errors.is_empty() {
            // The editor opens on the error from milestone 3.
            let mut rows = vec![info(
                self.i18n.t_args("macro-not-played", &[("name", &name)]),
                None,
            )];
            rows.extend(
                report
                    .errors
                    .iter()
                    .map(|p| info(p.line_message(&self.i18n), None)),
            );
            return self.message(rows);
        }
        if report.arguments.is_empty() {
            return self.start_macro(id, HashMap::new());
        }
        tracing::info!(%id, arguments = report.arguments.len(), "macro arguments asked");
        self.ask_macro_arguments(id, &name, icon, report.arguments)
    }

    /// Hides Flair, gives the focus back and plays the macro.
    pub(super) fn start_macro(
        &mut self,
        id: &str,
        arguments: HashMap<ArgumentKey, String>,
    ) -> Task<Message> {
        if self.running.is_some() {
            return Task::none();
        }
        let trial = id == TRIAL_ID;
        let found = if trial {
            let name = self.trial_name();
            self.editor.as_deref().map(|e| (e.text(), name))
        } else {
            self.macros
                .store()
                .and_then(|mut store| store.get(id).map(|m| (m.script.clone(), m.name.clone())))
        };
        let Some((script, name)) = found else {
            return Task::none();
        };
        let Some(sources) = self.sources.clone() else {
            // UI tests never type into the user's windows.
            return self.hide();
        };
        if !trial {
            sources.record_launch(&format!("{ID_PREFIX}{id}"));
        }
        if self.visible
            && let Some(target) = self.macro_target
        {
            // While Flair is still in the foreground: Windows asks for it.
            focus::give_back(&target);
        }
        let task = self.hide();

        let stop = Stop::new();
        let interrupt = Interrupt::new();
        let waker = interrupt.clone();
        stop.set_waker(Box::new(move || waker.trigger()));
        let config = &self.config.macros;
        let host = Arc::new(SystemHost {
            keyboard: Mutex::new(None),
            interrupt,
            apps: sources.apps.clone(),
            blind_wait: Duration::from_millis(u64::from(config.launch_blind_wait)),
            stop_key: Hotkey::parse_single(&config.stop_key).ok(),
        });
        let job = Job {
            script,
            arguments,
            timing: Timing::new(config),
            hotkey: flair_combo(&self.config),
            loop_limit: runtime::LOOP_LIMIT,
            console: trial,
        };
        let services = self.macro_services();
        let stop_key = Hotkey::parse_single(&config.stop_key).ok();
        let thread_stop = Arc::clone(&stop);
        let (thread_id, thread_name) = (id.to_owned(), name);
        let spawned = std::thread::Builder::new()
            .name("macro".into())
            .spawn(move || {
                let watch = stop_key.and_then(|key| {
                    let stop = Arc::clone(&thread_stop);
                    flair_platform::expansion::watch_stop_key(
                        &key,
                        Arc::new(move || stop.stop(StopCause::StopKey)),
                    )
                });
                tracing::info!(id = %thread_id, stop_key = watch.is_some(), "macro started");
                let report = runtime::run(job, services, host, thread_stop);
                drop(watch);
                log_outcome(&thread_id, &report.outcome, report.took);
                external::send(External::MacroDone(Box::new(MacroDone {
                    id: thread_id,
                    name: thread_name,
                    outcome: report.outcome,
                    took: report.took,
                    console: report.console,
                    needs_new_session: focus::needs_new_session(),
                })));
            });
        match spawned {
            Ok(_) => {
                self.running = Some(Running {
                    id: id.to_owned(),
                    stop,
                });
            }
            Err(e) => tracing::error!(error = %e, "cannot start the macro thread"),
        }
        task
    }

    /// Stops the macro being played (its end comes as [`MacroDone`]).
    pub(super) fn stop_macro(&mut self, cause: StopCause) {
        if let Some(running) = &self.running {
            tracing::info!(id = %running.id, ?cause, "macro stop asked");
            running.stop.stop(cause);
        }
    }

    pub(super) fn macro_done(&mut self, done: MacroDone) -> Task<Message> {
        if self.running.as_ref().is_some_and(|r| r.id == done.id) {
            self.running = None;
        }
        let stopped = matches!(done.outcome, Outcome::Stopped { .. });
        let failed = matches!(done.outcome, Outcome::Failed { .. });
        crate::stats::count_macro(stopped, failed);
        let trial = if done.id == TRIAL_ID {
            self.trial_done(&done)
        } else {
            Task::none()
        };
        let session = self.session_notice(done.needs_new_session);
        match self.macro_notice(&done) {
            Some(notice) => Task::batch([trial, session, self.notify(notice)]),
            None => Task::batch([trial, session]),
        }
    }

    /// Once per start: windows wait for a new session (GNOME loads Flair's
    /// extension at login).
    pub(super) fn session_notice(&mut self, needed: bool) -> Task<Message> {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !needed || SAID.swap(true, Ordering::SeqCst) {
            return Task::none();
        }
        self.notify(Notice {
            kind: NoticeKind::ShellExtensionPending,
            title: self.i18n.t("macro-shell-pending"),
            body: Some(self.i18n.t("macro-shell-pending-desc")),
            target: None,
        })
    }

    /// What is said at the end of a macro: nothing when it ended normally,
    /// with `stop()`, or by the stop key (the user just did it).
    fn macro_notice(&self, done: &MacroDone) -> Option<Notice> {
        let name = done.name.as_str();
        let stopped_at = |line: Option<usize>| match line {
            Some(line) => self.i18n.t_args(
                "macro-stopped-line",
                &[("name", name), ("line", &line.to_string())],
            ),
            None => self.i18n.t_args("macro-stopped", &[("name", name)]),
        };
        let target = |line: Option<usize>| {
            Some(NoticeTarget::Macro {
                id: done.id.clone(),
                line,
            })
        };
        match &done.outcome {
            Outcome::Finished
            | Outcome::Halted { message: None, .. }
            | Outcome::Stopped {
                cause: StopCause::StopKey | StopCause::Quit,
                ..
            } => None,
            Outcome::Stopped {
                cause: StopCause::FlairHotkey,
                line,
            } => Some(Notice {
                kind: NoticeKind::MacroStopped,
                title: stopped_at(*line),
                body: None,
                target: None,
            }),
            Outcome::Halted {
                message: Some(message),
                ..
            } => Some(Notice {
                kind: NoticeKind::MacroMessage,
                title: name.to_owned(),
                body: Some(message.clone()),
                target: target(None),
            }),
            Outcome::Failed {
                error: RunError::Host(HostError::KeysNotAllowed),
                ..
            } => Some(self.keyboard_notice()),
            Outcome::Failed { error, line, .. } => Some(Notice {
                kind: NoticeKind::MacroFailed,
                title: stopped_at(*line),
                body: Some(self.run_error_message(error)),
                target: target(*line),
            }),
        }
    }

    /// Wayland: the user refused the keyboard; a click asks again.
    pub(super) fn keyboard_notice(&self) -> Notice {
        let command = format!(
            "> {} {}",
            self.words.shown("macros").unwrap_or("macros"),
            self.words.argument_shown("allow").unwrap_or("allow")
        );
        Notice {
            kind: NoticeKind::KeyboardNotAllowed,
            title: self.i18n.t("macro-keys-not-allowed"),
            body: Some(self.i18n.t("macro-keys-not-allowed-desc")),
            target: Some(NoticeTarget::Query(command)),
        }
    }

    /// One sentence, in the interface language.
    pub(super) fn run_error_message(&self, error: &RunError) -> String {
        let t = |id: &str| self.i18n.t(id);
        let problem = |kind: ProblemKind| {
            capitalize(
                &Problem {
                    place: Place { line: 1, column: 1 },
                    kind,
                }
                .message(&self.i18n),
            )
        };
        match error {
            RunError::Host(e) => match e {
                HostError::KeysUnavailable => t("macro-err-keys-unavailable"),
                HostError::KeysNotAllowed => t("macro-err-keys-not-allowed"),
                HostError::Elevated => t("macro-err-elevated"),
                HostError::FlairActive => t("macro-err-flair-active"),
                HostError::KeysRefused => t("macro-err-keys-refused"),
                HostError::NoSuchKey => t("macro-err-no-such-key"),
                HostError::Clipboard => t("macro-err-clipboard"),
                HostError::NotOpened => t("macro-err-not-opened"),
                HostError::AppNotFound | HostError::NoWindow(_) | HostError::Stopped(_) => {
                    t("macro-err-keys-refused")
                }
            },
            RunError::AppNotFound(app) => problem(ProblemKind::UnknownApp(app.clone())),
            RunError::NoWindow { app, seconds } => self.i18n.t_args(
                "macro-err-no-window",
                &[("app", app), ("seconds", &seconds.to_string())],
            ),
            RunError::Combo { text, error } => problem(ProblemKind::Combo {
                text: text.clone(),
                error: error.clone(),
            }),
            RunError::KeyRepeat(_) => problem(ProblemKind::KeyRepeat),
            RunError::WaitTime(_) => problem(ProblemKind::WaitTime),
            RunError::LaunchTime(n) => self
                .i18n
                .t_args("macro-err-launch-time", &[("seconds", &n.to_string())]),
            RunError::UnknownSnippet(name) => problem(ProblemKind::UnknownSnippet(name.clone())),
            RunError::EndlessLoop => t("macro-err-endless-loop"),
            RunError::Thrown(text) | RunError::Script(text) => text.clone(),
        }
    }

    /// The snippets, the calculator and the clock, for the information
    /// functions.
    fn macro_services(&self) -> Services {
        let library: Vec<(String, String)> = self
            .snippets
            .store()
            .map(|mut s| {
                s.snippets()
                    .iter()
                    .map(|x| (x.name.clone(), x.text.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let calculator = self.sources.as_ref().and_then(|s| s.calc.calculator());
        let french = self.i18n.lang() == flair_core::i18n::Lang::Fr;
        let order = calculator
            .as_ref()
            .map_or(flair_core::lexicon::DateOrder::Dmy, |c| c.date_order());
        let clock = calculator.clone();
        Services {
            snippet: Box::new(move |name| {
                library
                    .iter()
                    .find(|(n, _)| flair_core::snippets::same_name(n, name))
                    .map(|(_, text)| text.clone())
            }),
            calculate: Box::new(move |e| calculator.as_ref().and_then(|c| c.main_result(e))),
            now: Box::new(move || {
                clock
                    .as_ref()
                    .map_or_else(|| SystemClock.now(), |c| c.now())
            }),
            french,
            order,
        }
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn log_outcome(id: &str, outcome: &Outcome, took: Duration) {
    let ms = took.as_millis();
    match outcome {
        Outcome::Finished => tracing::info!(%id, ms, "macro finished"),
        Outcome::Stopped { cause, line } => tracing::info!(%id, ms, ?cause, ?line, "macro stopped"),
        Outcome::Halted { message, line } => {
            tracing::info!(%id, ms, ?line, message = message.is_some(), "macro ended by stop()");
        }
        Outcome::Failed {
            error,
            line,
            function,
        } => {
            // The kind of error only: its values come from the script.
            let kind = match error {
                RunError::Host(e) => match e {
                    HostError::KeysUnavailable => "keys unavailable",
                    HostError::KeysNotAllowed => "keys not allowed",
                    HostError::Elevated => "elevated window",
                    HostError::FlairActive => "flair active",
                    HostError::KeysRefused => "keys refused",
                    HostError::NoSuchKey => "no such key",
                    HostError::Clipboard => "clipboard",
                    HostError::NotOpened => "not opened",
                    _ => "system",
                },
                RunError::AppNotFound(_) => "application not found",
                RunError::NoWindow { .. } => "no window",
                RunError::Combo { .. } => "combination",
                RunError::KeyRepeat(_) | RunError::WaitTime(_) | RunError::LaunchTime(_) => {
                    "value out of range"
                }
                RunError::UnknownSnippet(_) => "unknown snippet",
                RunError::EndlessLoop => "endless loop",
                RunError::Thrown(_) => "thrown",
                RunError::Script(_) => "script",
            };
            tracing::warn!(%id, ms, ?line, ?function, kind, "macro failed");
        }
    }
}

/// The real system.
struct SystemHost {
    /// Opened at the first key, closed (keys released) at the end.
    keyboard: Mutex<Option<Keyboard>>,
    /// Wakes the waits for a window up when the macro is stopped.
    interrupt: Interrupt,
    apps: AppsProvider,
    /// `launch` waits this long when windows cannot be seen.
    blind_wait: Duration,
    /// `macros.stop_key`: let through when the macro sends it (GNOME holds
    /// it on Wayland).
    stop_key: Option<Hotkey>,
}

impl SystemHost {
    /// Keys go to the active window: not Flair, not one running as
    /// administrator.
    fn guard(&self) -> Result<(), HostError> {
        // Wayland: opening the portal's session tells why it cannot.
        if !flair_platform::input::uses_portal() && !flair_platform::input::can_send_keys() {
            return Err(HostError::KeysUnavailable);
        }
        match focus::active() {
            Some(w) if w.is_flair => Err(HostError::FlairActive),
            Some(w) if w.elevated => Err(HostError::Elevated),
            _ => Ok(()),
        }
    }

    /// The keyboard, opened at the first key (Wayland: the portal's session,
    /// maybe after the user's permission).
    fn open_keyboard(&self) -> Result<std::sync::MutexGuard<'_, Option<Keyboard>>, HostError> {
        self.guard()?;
        let mut slot = self.keyboard.lock().map_err(|_| HostError::KeysRefused)?;
        if slot.is_none() {
            let mut keyboard = Keyboard::open().map_err(input_error)?;
            let _ = keyboard.release_held_modifiers();
            *slot = Some(keyboard);
        }
        Ok(slot)
    }

    /// False when `c` must be pasted instead of typed.
    fn can_type(&self, c: char) -> Result<bool, HostError> {
        let slot = self.open_keyboard()?;
        Ok(slot.as_ref().is_none_or(|k| k.can_type(c)))
    }

    /// Pastes characters the keyboard cannot type, then puts the user's
    /// clipboard back if nothing replaced it meanwhile.
    fn paste_missing(&self, text: &str) -> Result<(), HostError> {
        let saved = flair_platform::clipboard::text();
        let mark =
            flair_platform::clipboard::write(text.to_owned(), None).ok_or(HostError::Clipboard)?;
        self.send_paste(text)?;
        std::thread::sleep(MISSING_PASTE_SETTLE);
        if let Some(saved) = saved
            && flair_platform::clipboard::mark() == Some(mark)
        {
            flair_platform::clipboard::write(saved, None);
        }
        Ok(())
    }

    /// Runs `send` with the keyboard, the observation of the keywords
    /// suspended (a text typed by a macro must not expand a snippet).
    fn with_keyboard(
        &self,
        send: impl FnOnce(&mut Keyboard) -> Result<(), InputError>,
    ) -> Result<(), HostError> {
        let mut slot = self.open_keyboard()?;
        let Some(keyboard) = slot.as_mut() else {
            return Err(HostError::KeysRefused);
        };
        let suspension = flair_platform::expansion::suspend();
        let sent = send(keyboard);
        #[cfg(target_os = "linux")]
        std::thread::sleep(OWN_KEYS_DELAY);
        drop(suspension);
        sent.map_err(input_error)
    }

    fn app(&self, name: &str) -> Option<AppMatch> {
        self.apps
            .find(name)
            .map(|app| focus::app_match(&app.target))
    }

    /// Waits until a window of `app` is active, bringing one to the front
    /// when it appears without the focus.
    fn wait_for(
        &self,
        app: &AppMatch,
        timeout: Duration,
        raise: bool,
        stop: &Stop,
    ) -> Result<bool, HostError> {
        let waited = focus::wait(timeout, &self.interrupt, raise.then_some(app), &mut |w| {
            w.belongs_to(app)
        });
        match waited {
            Waited::Done => Ok(true),
            Waited::TimedOut => Ok(false),
            Waited::Interrupted => Err(HostError::Stopped(stop.cause().unwrap_or(StopCause::Quit))),
        }
    }
}

fn input_error(e: InputError) -> HostError {
    match e {
        InputError::Unavailable => HostError::KeysUnavailable,
        InputError::NotAllowed => HostError::KeysNotAllowed,
        InputError::Refused => HostError::KeysRefused,
        InputError::NoSuchKey => HostError::NoSuchKey,
    }
}

fn stopped(stop: &Stop) -> HostError {
    HostError::Stopped(stop.cause().unwrap_or(StopCause::Quit))
}

impl Host for SystemHost {
    fn begin(&self) {
        // The modifiers of `Ctrl+Enter` or of a shortcut, released at once.
        // Wayland: the portal's session opens at the first key, not before.
        if !flair_platform::input::uses_portal()
            && flair_platform::input::can_send_keys()
            && let Ok(mut slot) = self.keyboard.lock()
            && let Ok(mut keyboard) = Keyboard::open()
        {
            let _ = keyboard.release_held_modifiers();
            *slot = Some(keyboard);
        }
    }

    fn end(&self) {
        // Dropping the keyboard releases what it pressed.
        if let Ok(mut slot) = self.keyboard.lock() {
            *slot = None;
        }
    }

    fn key(&self, combo: &KeyCombo) -> Result<(), HostError> {
        let is_stop_key = self.stop_key.is_some()
            && Hotkey::parse_single(&combo.to_string()).ok() == self.stop_key;
        let _through = is_stop_key
            .then(flair_platform::expansion::let_stop_key_through)
            .flatten();
        self.with_keyboard(|k| k.combo(combo))
    }

    fn type_text(&self, text: &str, delay: Duration, stop: &Stop) -> Result<(), HostError> {
        // Characters the keyboard cannot type (Wayland: missing from the
        // layout) are pasted, together, before the next one it can.
        let mut missing = String::new();
        for c in text.chars() {
            if stop.cause().is_some() {
                return Err(stopped(stop));
            }
            if !self.can_type(c)? {
                missing.push(c);
                continue;
            }
            if !missing.is_empty() {
                self.paste_missing(&std::mem::take(&mut missing))?;
            }
            self.with_keyboard(|k| k.char(c))?;
            if !delay.is_zero() {
                stop.sleep(delay).map_err(HostError::Stopped)?;
            }
        }
        if !missing.is_empty() {
            self.paste_missing(&missing)?;
        }
        if let Ok(mut slot) = self.keyboard.lock()
            && let Some(keyboard) = slot.as_mut()
        {
            keyboard.end_text();
        }
        Ok(())
    }

    fn send_paste(&self, text: &str) -> Result<(), HostError> {
        let keys =
            focus::active().map_or(PasteKeys::CtrlV, |w| flair_platform::paste::keys_for(&w));
        let combo = |shift: bool| KeyCombo {
            ctrl: true,
            alt: false,
            shift,
            super_key: false,
            key: Some(Key::Char('v')),
        };
        match keys {
            PasteKeys::CtrlV => self.key(&combo(false)),
            PasteKeys::CtrlShiftV => self.key(&combo(true)),
            PasteKeys::TypeInstead => self.with_keyboard(|k| {
                for c in text.chars() {
                    k.char(c)?;
                }
                k.end_text();
                Ok(())
            }),
        }
    }

    fn clipboard(&self) -> Option<String> {
        flair_platform::clipboard::text()
    }

    fn write_clipboard(&self, plain: &str, html: Option<&str>) -> Option<u64> {
        flair_platform::clipboard::write(plain.to_owned(), html.map(str::to_owned))
    }

    fn clipboard_mark(&self) -> Option<u64> {
        flair_platform::clipboard::mark()
    }

    fn launch(&self, app: &str, timeout: Duration, stop: &Stop) -> Result<bool, HostError> {
        let Some(found) = self.apps.find(app) else {
            return Err(HostError::AppNotFound);
        };
        let matcher = focus::app_match(&found.target);
        // Never as administrator: Windows would then block the keys.
        if let Err(e) = flair_platform::apps::launch(&found.target, false) {
            tracing::warn!(error = %e, "macro: application not started");
            return Err(HostError::NotOpened);
        }
        if timeout.is_zero() {
            return Ok(false);
        }
        if !focus::is_supported() {
            stop.sleep(self.blind_wait).map_err(HostError::Stopped)?;
            return Ok(false);
        }
        let first = timeout.min(FIRST_WAIT);
        if self.wait_for(&matcher, first, true, stop)? {
            return Ok(true);
        }
        // Already open, with a single instance: its window is brought back.
        focus::raise(&matcher);
        if self.wait_for(&matcher, timeout.saturating_sub(first), true, stop)? {
            return Ok(true);
        }
        Err(HostError::NoWindow(timeout.as_secs()))
    }

    fn open(&self, target: &str, timeout: Duration, stop: &Stop) -> Result<(), HostError> {
        let path = match target.strip_prefix("~/") {
            Some(rest) => directories::BaseDirs::new()
                .map_or_else(|| PathBuf::from(target), |d| d.home_dir().join(rest)),
            None => PathBuf::from(target),
        };
        let before = focus::active().map(|w| w.target());
        if let Err(e) = flair_platform::open::open_path(&path) {
            tracing::warn!(error = %e, "macro: not opened");
            return Err(HostError::NotOpened);
        }
        if focus::is_supported() {
            let waited = focus::wait(timeout, &self.interrupt, None, &mut |w| {
                Some(w.target()) != before
            });
            if waited == Waited::Interrupted {
                return Err(stopped(stop));
            }
        }
        Ok(())
    }

    fn focus(&self, app: &str, stop: &Stop) -> Result<bool, HostError> {
        let Some(matcher) = self.app(app) else {
            return Ok(false);
        };
        if focus::active().is_some_and(|w| w.belongs_to(&matcher)) {
            return Ok(true);
        }
        if !focus::raise(&matcher) {
            return Ok(false);
        }
        self.wait_for(&matcher, FOCUS_WAIT, false, stop)?;
        Ok(true)
    }

    fn wait_window(&self, app: &str, timeout: Duration, stop: &Stop) -> Result<bool, HostError> {
        let Some(matcher) = self.app(app) else {
            return Ok(false);
        };
        self.wait_for(&matcher, timeout, false, stop)
    }

    fn active_app(&self) -> String {
        focus::active()
            .map(|w| {
                self.apps
                    .name_of(w.names())
                    .unwrap_or_else(|| w.fallback_name.clone())
            })
            .unwrap_or_default()
    }

    fn active_title(&self) -> String {
        focus::active().map(|w| w.title).unwrap_or_default()
    }

    fn can_send_keys(&self) -> bool {
        flair_platform::input::can_send_keys()
    }
}
