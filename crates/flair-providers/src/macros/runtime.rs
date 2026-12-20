//! Running a macro: the Rhai engine with Flair's functions, its limits, and
//! how it stops. The system is reached through a [`Host`] (keys, clipboard,
//! windows, applications), simulated in the tests.
//!
//! - A run happens on its own thread, created for it; the engine is made at
//!   its start and dropped at its end.
//! - Waits (`wait`, `launch`…) can be interrupted at once ([`Stop`]): a
//!   condition with a delay, never a polling loop.
//! - A script that computes without doing anything for too long is stopped
//!   ("endless loop?"); a loop that acts runs until it is stopped.
//! - The user's clipboard is saved before the first paste and put back once,
//!   after the run, if it still holds what the macro pasted.
//!
//! Privacy: the errors hold pieces of the script and values; they are shown
//! to the user, never logged (only the line and the function may be).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use flair_core::lexicon::DateOrder;
use flair_core::macros::catalog;
use flair_core::macros::check::{ArgumentKey, error_line};
use flair_core::macros::engine;
use flair_core::macros::keys::{Key, KeyCombo, KeyError, Named};
use flair_core::settings::config::MacrosConfig;
use flair_core::snippets::placeholder;
use flair_core::snippets::{markup, same_name};
use rhai::{Array, Dynamic, EvalAltResult, INT, ImmutableString, NativeCallContext, Position};

use crate::snippets::expand::{self, Env, Expanded};

/// Operations a script may compute between two actions: a few seconds.
pub const LOOP_LIMIT: u64 = 200_000_000;
/// After a paste, before the clipboard may change again: the target reads
/// it when it handles `Ctrl+V`, not when it is sent.
const PASTE_SETTLE: Duration = Duration::from_millis(100);
/// The user's clipboard comes back this long after the run.
const RESTORE_DELAY: Duration = Duration::from_millis(500);
/// Most `←` pressed to reach the `{cursor}` of a pasted snippet.
const MAX_LEFT_PRESSES: usize = 2000;

/// Why a macro was stopped from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopCause {
    /// `macros.stop_key`.
    StopKey,
    /// Flair's global shortcut.
    FlairHotkey,
    /// Flair quits.
    Quit,
}

/// Stops a run from another thread, and wakes its waits up.
#[derive(Default)]
pub struct Stop {
    cause: Mutex<Option<StopCause>>,
    woken: Condvar,
    /// Also wakes up a wait of the system (a window to come).
    waker: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Stop {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// The first cause wins.
    pub fn stop(&self, cause: StopCause) {
        if let Ok(mut current) = self.cause.lock()
            && current.is_none()
        {
            *current = Some(cause);
        }
        self.woken.notify_all();
        if let Ok(waker) = self.waker.lock()
            && let Some(wake) = waker.as_ref()
        {
            wake();
        }
    }

    pub fn cause(&self) -> Option<StopCause> {
        self.cause.lock().ok().and_then(|c| *c)
    }

    /// Called by [`Stop::stop`] (once set, it stays).
    pub fn set_waker(&self, wake: Box<dyn Fn() + Send + Sync>) {
        if let Ok(mut waker) = self.waker.lock() {
            *waker = Some(wake);
        }
        if self.cause().is_some()
            && let Ok(waker) = self.waker.lock()
            && let Some(wake) = waker.as_ref()
        {
            wake();
        }
    }

    /// Sleeps `duration`, or less when stopped.
    pub fn sleep(&self, duration: Duration) -> Result<(), StopCause> {
        let deadline = Instant::now() + duration;
        let Ok(mut cause) = self.cause.lock() else {
            return Err(StopCause::Quit);
        };
        loop {
            if let Some(c) = *cause {
                return Err(c);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            cause = match self.woken.wait_timeout(cause, left) {
                Ok((guard, _)) => guard,
                Err(_) => return Err(StopCause::Quit),
            };
        }
    }
}

/// What the system refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    /// Keys cannot be simulated here (no XTEST, no portal).
    KeysUnavailable,
    /// Wayland: the user refused the keyboard to Flair.
    KeysNotAllowed,
    /// The active window runs as administrator: Windows drops the keys.
    Elevated,
    /// Flair's window is active.
    FlairActive,
    /// The system did not take the keys.
    KeysRefused,
    /// The key is not on this keyboard.
    NoSuchKey,
    Clipboard,
    AppNotFound,
    /// No window of the application came (seconds waited).
    NoWindow(u64),
    /// The application or the address could not be opened.
    NotOpened,
    Stopped(StopCause),
}

/// The system, as a macro sees it. Its waits end early when `stop` is
/// stopped.
pub trait Host: Send + Sync {
    /// Before the first action: the modifiers still held by the user are
    /// released.
    fn begin(&self) {}
    /// After the last one, whatever happened: every key pressed is released.
    fn end(&self) {}
    fn key(&self, combo: &KeyCombo) -> Result<(), HostError>;
    /// Types `text`, `delay` between two characters.
    fn type_text(&self, text: &str, delay: Duration, stop: &Stop) -> Result<(), HostError>;
    /// Pastes what is in the clipboard (`text`: typed where no shortcut
    /// pastes).
    fn send_paste(&self, text: &str) -> Result<(), HostError>;
    fn clipboard(&self) -> Option<String>;
    /// Writes the clipboard; what tells this content afterwards.
    fn write_clipboard(&self, plain: &str, html: Option<&str>) -> Option<u64>;
    /// What tells the content of the clipboard now.
    fn clipboard_mark(&self) -> Option<u64>;
    /// Starts an application; with a delay, waits until one of its windows
    /// is active. True when a window was waited for.
    fn launch(&self, app: &str, timeout: Duration, stop: &Stop) -> Result<bool, HostError>;
    /// Opens an address, a file or a folder, then waits until the active
    /// window changes (at most `timeout`).
    fn open(&self, target: &str, timeout: Duration, stop: &Stop) -> Result<(), HostError>;
    /// Brings a window of the application to the front; false when none.
    fn focus(&self, app: &str, stop: &Stop) -> Result<bool, HostError>;
    fn wait_window(&self, app: &str, timeout: Duration, stop: &Stop) -> Result<bool, HostError>;
    fn active_app(&self) -> String;
    fn active_title(&self) -> String;
    fn can_send_keys(&self) -> bool;
    /// Waits, or less when stopped.
    fn sleep(&self, duration: Duration, stop: &Stop) -> Result<(), StopCause> {
        stop.sleep(duration)
    }
    /// Waits after the run, before the clipboard is put back.
    fn pause(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// Delays of `[macros]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub start_delay: Duration,
    pub key_delay: Duration,
    pub type_delay: Duration,
    pub launch_timeout: Duration,
    pub launch_settle: Duration,
    /// After a paste ([`PASTE_SETTLE`]).
    pub paste_settle: Duration,
    pub restore_clipboard: bool,
}

impl Timing {
    pub fn new(config: &MacrosConfig) -> Self {
        let ms = |n: u32| Duration::from_millis(u64::from(n));
        Self {
            start_delay: ms(config.start_delay),
            key_delay: ms(config.key_delay),
            type_delay: ms(config.type_delay),
            launch_timeout: Duration::from_secs(u64::from(config.launch_timeout)),
            launch_settle: ms(config.launch_settle),
            paste_settle: PASTE_SETTLE,
            restore_clipboard: config.restore_clipboard,
        }
    }
}

/// A text found from a name or an expression.
pub type Lookup = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// What the information functions need from Flair.
pub struct Services {
    /// Source of a snippet by name, its cited snippets as they are.
    pub snippet: Lookup,
    /// Main result of the calculator.
    pub calculate: Lookup,
    pub now: Box<dyn Fn() -> jiff::ZonedDateTime + Send + Sync>,
    pub french: bool,
    pub order: DateOrder,
}

/// A macro to run.
pub struct Job {
    pub script: String,
    /// Values typed in the arguments screen.
    pub arguments: HashMap<ArgumentKey, String>,
    pub timing: Timing,
    /// Flair's global shortcut, never sent.
    pub hotkey: Option<KeyCombo>,
    /// Operations allowed between two actions ([`LOOP_LIMIT`]).
    pub loop_limit: u64,
    /// Keeps what `print` and `debug` say (a trial from the editor).
    pub console: bool,
}

/// What went wrong while running. Messages are made by the interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    Host(HostError),
    /// `launch` of an application that is not on this computer.
    AppNotFound(String),
    /// No window of the application after this many seconds.
    NoWindow {
        app: String,
        seconds: u64,
    },
    /// A combination computed by the script.
    Combo {
        text: String,
        error: KeyError,
    },
    KeyRepeat(INT),
    WaitTime(INT),
    LaunchTime(INT),
    UnknownSnippet(String),
    /// Too many operations without an action.
    EndlessLoop,
    /// `throw` of the script.
    Thrown(String),
    /// Anything else, in Rhai's English words.
    Script(String),
}

impl RunError {
    /// English, for a `catch` that prints its error.
    fn english(&self) -> String {
        match self {
            Self::Host(e) => format!("{e:?}"),
            Self::AppNotFound(app) => format!("{app} is not on this computer"),
            Self::NoWindow { app, seconds } => format!("no window of {app} after {seconds} s"),
            Self::Combo { text, .. } => format!("invalid key combination: {text}"),
            Self::KeyRepeat(n) => format!("key repeated {n} times (1 to 100)"),
            Self::WaitTime(n) => format!("wait of {n} ms (10 ms to 5 min)"),
            Self::LaunchTime(n) => format!("wait of {n} s"),
            Self::UnknownSnippet(name) => format!("no snippet named {name}"),
            Self::EndlessLoop => "endless loop".into(),
            Self::Thrown(text) | Self::Script(text) => text.clone(),
        }
    }
}

/// An error of a Flair function, as a `catch` gets it.
#[derive(Debug, Clone)]
struct Thrown {
    error: RunError,
    function: &'static str,
}

/// Ends the run, uncatchable.
#[derive(Debug, Clone)]
enum Halt {
    Stopped(StopCause),
    /// `stop()` of the script.
    Script(Option<String>),
    EndlessLoop,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    /// From outside; the line reached.
    Stopped {
        cause: StopCause,
        line: Option<usize>,
    },
    /// `stop()` or `stop(message)`.
    Halted {
        message: Option<String>,
        line: Option<usize>,
    },
    Failed {
        error: RunError,
        line: Option<usize>,
        /// The Flair function that failed.
        function: Option<&'static str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub outcome: Outcome,
    /// What `print` and `debug` said, with [`Job::console`].
    pub console: Vec<String>,
    pub took: Duration,
}

/// The user's clipboard around the pastes of the macro.
#[derive(Default)]
struct Clipboard {
    /// Saved before the first paste (`Some(None)`: it held no text).
    saved: Option<Option<String>>,
    /// What tells the text the macro pasted last; `None` once something
    /// else was put there by `set_clipboard`.
    pasted: Option<u64>,
}

struct Ctx {
    host: Arc<dyn Host>,
    stop: Arc<Stop>,
    timing: Timing,
    services: Services,
    arguments: HashMap<ArgumentKey, String>,
    hotkey: Option<KeyCombo>,
    /// Operations counted by the engine, and their count at the last action.
    operations: AtomicU64,
    last_action: AtomicU64,
    clipboard: Mutex<Clipboard>,
    console: Option<Mutex<Vec<String>>>,
    /// Line of the last call that ended the run (a stop inside a function
    /// of the script is reported where that function is called).
    halted_at: Mutex<Option<usize>>,
}

type Fallible<T> = Result<T, Box<EvalAltResult>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Ctx {
    fn acted(&self) {
        self.last_action
            .store(self.operations.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    fn fail(&self, at: Position, function: &'static str, error: RunError) -> Box<EvalAltResult> {
        if let RunError::Host(HostError::Stopped(cause)) = error {
            return self.halt(at, Halt::Stopped(cause));
        }
        Box::new(EvalAltResult::ErrorRuntime(
            Dynamic::from(Thrown { error, function }),
            at,
        ))
    }

    fn halt(&self, at: Position, halt: Halt) -> Box<EvalAltResult> {
        *lock(&self.halted_at) = at.line();
        Box::new(EvalAltResult::ErrorTerminated(Dynamic::from(halt), at))
    }

    fn sleep(&self, at: Position, duration: Duration) -> Fallible<()> {
        self.host
            .sleep(duration, &self.stop)
            .map_err(|cause| self.halt(at, Halt::Stopped(cause)))
    }

    fn host<T>(
        &self,
        at: Position,
        function: &'static str,
        result: Result<T, HostError>,
    ) -> Fallible<T> {
        result.map_err(|e| self.fail(at, function, RunError::Host(e)))
    }

    fn key(&self, at: Position, combo: &str, times: INT) -> Fallible<()> {
        let parsed = KeyCombo::parse(combo).and_then(|c| c.allowed(self.hotkey.as_ref()));
        let combo = parsed.map_err(|error| {
            self.fail(
                at,
                "key",
                RunError::Combo {
                    text: combo.to_owned(),
                    error,
                },
            )
        })?;
        if !catalog::KEY_REPEAT.contains(&times) {
            return Err(self.fail(at, "key", RunError::KeyRepeat(times)));
        }
        for _ in 0..times {
            self.check_stop(at)?;
            self.host(at, "key", self.host.key(&combo))?;
            self.acted();
            self.sleep(at, self.timing.key_delay)?;
        }
        Ok(())
    }

    fn check_stop(&self, at: Position) -> Fallible<()> {
        match self.stop.cause() {
            Some(cause) => Err(self.halt(at, Halt::Stopped(cause))),
            None => Ok(()),
        }
    }

    fn paste(
        &self,
        at: Position,
        function: &'static str,
        plain: &str,
        html: Option<&str>,
    ) -> Fallible<()> {
        self.check_stop(at)?;
        {
            let mut clipboard = lock(&self.clipboard);
            if clipboard.saved.is_none() {
                clipboard.saved = Some(self.host.clipboard());
            }
            let mark = self.host.write_clipboard(plain, html);
            if mark.is_none() {
                return Err(self.fail(at, function, RunError::Host(HostError::Clipboard)));
            }
            clipboard.pasted = mark;
        }
        self.host(at, function, self.host.send_paste(plain))?;
        self.acted();
        self.sleep(at, self.timing.paste_settle.max(self.timing.key_delay))
    }

    /// `clipboard()`: the user's text while the clipboard holds a paste of
    /// the macro.
    fn read_clipboard(&self) -> String {
        let clipboard = lock(&self.clipboard);
        if clipboard.pasted.is_some() && self.host.clipboard_mark() == clipboard.pasted {
            return clipboard.saved.clone().flatten().unwrap_or_default();
        }
        drop(clipboard);
        self.host.clipboard().unwrap_or_default()
    }

    fn set_clipboard(&self, at: Position, text: &str) -> Fallible<()> {
        if self.host.write_clipboard(text, None).is_none() {
            return Err(self.fail(at, "set_clipboard", RunError::Host(HostError::Clipboard)));
        }
        // Wanted there: not replaced at the end.
        lock(&self.clipboard).pasted = None;
        Ok(())
    }

    /// Puts the user's text back, if the clipboard still holds the paste.
    fn restore_clipboard(&self) {
        let clipboard = lock(&self.clipboard);
        let (Some(Some(saved)), Some(pasted)) = (&clipboard.saved, clipboard.pasted) else {
            return;
        };
        if !self.timing.restore_clipboard || saved.is_empty() {
            return;
        }
        self.host.pause(RESTORE_DELAY);
        if self.host.clipboard_mark() == Some(pasted) {
            self.host.write_clipboard(saved, None);
        }
    }

    /// Evaluates a snippet; `None` when there is none with this name.
    fn snippet(&self, name: &str, plain_only: bool) -> Option<Expanded> {
        let source = (self.services.snippet)(name)?;
        // The values asked for this snippet: its unnamed arguments, and the
        // named ones of the macro.
        let arguments: HashMap<placeholder::ArgumentKey, String> = self
            .arguments
            .iter()
            .filter_map(|(key, value)| match key {
                ArgumentKey::Named(n) => {
                    Some((placeholder::ArgumentKey::Named(n.clone()), value.clone()))
                }
                ArgumentKey::Unnamed { snippet, index } if same_name(snippet, name) => {
                    Some((placeholder::ArgumentKey::Unnamed(*index), value.clone()))
                }
                ArgumentKey::Unnamed { .. } => None,
            })
            .collect();
        let clipboard = expand::reads_clipboard(&source, &*self.services.snippet)
            .then(|| self.read_clipboard());
        Some(expand::expand(
            &source,
            &self.env(clipboard.as_deref(), &arguments),
            plain_only,
        ))
    }

    fn env<'a>(
        &'a self,
        clipboard: Option<&'a str>,
        arguments: &'a HashMap<placeholder::ArgumentKey, String>,
    ) -> Env<'a> {
        Env {
            now: (self.services.now)(),
            french: self.services.french,
            order: self.services.order,
            clipboard,
            arguments,
            snippet: &*self.services.snippet,
            calculate: &*self.services.calculate,
        }
    }

    /// `expand(text)`: a text with placeholders.
    fn expand(&self, text: &str) -> String {
        let none = HashMap::new();
        let clipboard =
            expand::reads_clipboard(text, &*self.services.snippet).then(|| self.read_clipboard());
        expand::expand(text, &self.env(clipboard.as_deref(), &none), true).plain
    }

    fn date(&self, format: &str, offset: Option<&str>) -> String {
        let quote = |v: &str| v.replace('\\', "\\\\").replace('"', "\\\"");
        let mut source = format!("{{date format=\"{}\"", quote(format));
        if let Some(offset) = offset {
            source.push_str(&format!(" offset=\"{}\"", quote(offset)));
        }
        source.push('}');
        let none = HashMap::new();
        expand::value_of(&source, &self.env(None, &none)).unwrap_or_default()
    }

    fn argument(&self, name: &str) -> Option<String> {
        self.arguments
            .get(&ArgumentKey::Named(name.trim().to_owned()))
            .cloned()
    }

    fn seconds(&self, at: Position, function: &'static str, s: INT) -> Fallible<Duration> {
        u64::try_from(s)
            .ok()
            .filter(|s| *s <= 3600)
            .map(Duration::from_secs)
            .ok_or_else(|| self.fail(at, function, RunError::LaunchTime(s)))
    }

    fn launch(&self, at: Position, app: &str, timeout: Duration) -> Fallible<()> {
        self.check_stop(at)?;
        let launched = self.host.launch(app, timeout, &self.stop);
        self.acted();
        let waited = launched.map_err(|e| match e {
            HostError::AppNotFound => {
                self.fail(at, "launch", RunError::AppNotFound(app.to_owned()))
            }
            HostError::NoWindow(seconds) => self.fail(
                at,
                "launch",
                RunError::NoWindow {
                    app: app.to_owned(),
                    seconds,
                },
            ),
            other => self.fail(at, "launch", RunError::Host(other)),
        })?;
        if waited {
            self.sleep(at, self.timing.launch_settle)?;
        }
        Ok(())
    }
}

/// Runs a macro to its end. Blocks for as long as the macro runs: call it
/// from the thread of the macro.
pub fn run(job: Job, services: Services, host: Arc<dyn Host>, stop: Arc<Stop>) -> Report {
    let started = Instant::now();
    let Job {
        script,
        arguments,
        timing,
        hotkey,
        loop_limit,
        console,
    } = job;
    let ctx = Arc::new(Ctx {
        host,
        stop,
        timing,
        services,
        arguments,
        hotkey,
        operations: AtomicU64::new(0),
        last_action: AtomicU64::new(0),
        clipboard: Mutex::default(),
        console: console.then(Mutex::default),
        halted_at: Mutex::new(None),
    });
    // Keys are released and the engine dropped even if the thread panics.
    struct Ending(Arc<Ctx>);
    impl Drop for Ending {
        fn drop(&mut self) {
            self.0.host.end();
        }
    }
    let ending = Ending(Arc::clone(&ctx));

    let outcome = match ctx.host.sleep(timing.start_delay, &ctx.stop) {
        Err(cause) => Outcome::Stopped { cause, line: None },
        Ok(()) => {
            ctx.host.begin();
            let engine = make_engine(&ctx, loop_limit);
            let result = engine.run(&script);
            drop(engine);
            outcome(&ctx, result)
        }
    };
    drop(ending);
    ctx.restore_clipboard();
    let console = ctx
        .console
        .as_ref()
        .map(|c| std::mem::take(&mut *lock(c)))
        .unwrap_or_default();
    Report {
        outcome,
        console,
        took: started.elapsed(),
    }
}

/// The innermost error (a call inside a function of the script).
fn innermost(error: &EvalAltResult) -> &EvalAltResult {
    match error {
        EvalAltResult::ErrorInFunctionCall(_, _, inner, _) => innermost(inner),
        other => other,
    }
}

fn outcome(ctx: &Ctx, result: Result<(), Box<EvalAltResult>>) -> Outcome {
    let Err(error) = result else {
        return Outcome::Finished;
    };
    let line = error_line(&error);
    match innermost(&error) {
        EvalAltResult::ErrorTerminated(token, at) => {
            let line = lock(&ctx.halted_at).or(at.line()).or(line);
            match token.clone().try_cast::<Halt>() {
                Some(Halt::Stopped(cause)) => Outcome::Stopped { cause, line },
                Some(Halt::Script(message)) => Outcome::Halted { message, line },
                Some(Halt::EndlessLoop) | None => Outcome::Failed {
                    error: RunError::EndlessLoop,
                    line,
                    function: None,
                },
            }
        }
        EvalAltResult::ErrorRuntime(value, _) => match value.clone().try_cast::<Thrown>() {
            Some(Thrown { error, function }) => Outcome::Failed {
                error,
                line,
                function: Some(function),
            },
            None => Outcome::Failed {
                error: RunError::Thrown(value.to_string()),
                line,
                function: None,
            },
        },
        other => Outcome::Failed {
            error: RunError::Script(other.to_string()),
            line,
            function: None,
        },
    }
}

fn make_engine(ctx: &Arc<Ctx>, loop_limit: u64) -> rhai::Engine {
    let mut engine = engine::base();
    let c = Arc::clone(ctx);
    engine.on_progress(move |operations| {
        c.operations.store(operations, Ordering::Relaxed);
        if let Some(cause) = c.stop.cause() {
            return Some(Dynamic::from(Halt::Stopped(cause)));
        }
        let idle = operations.saturating_sub(c.last_action.load(Ordering::Relaxed));
        (idle > loop_limit).then(|| Dynamic::from(Halt::EndlessLoop))
    });
    if ctx.console.is_some() {
        let c = Arc::clone(ctx);
        engine.on_print(move |text| {
            if let Some(console) = &c.console {
                lock(console).push(text.to_owned());
            }
        });
        let c = Arc::clone(ctx);
        engine.on_debug(move |text, _, _| {
            if let Some(console) = &c.console {
                lock(console).push(text.to_owned());
            }
        });
    }
    engine
        .register_type_with_name::<Thrown>("Error")
        .register_fn("to_string", |t: &mut Thrown| t.error.english())
        .register_fn("to_debug", |t: &mut Thrown| t.error.english());
    register_actions(&mut engine, ctx);
    register_information(&mut engine, ctx);
    engine
}

fn register_actions(engine: &mut rhai::Engine, ctx: &Arc<Ctx>) {
    let c = Arc::clone(ctx);
    engine.register_fn(
        "key",
        move |n: NativeCallContext, combo: ImmutableString| c.key(n.call_position(), &combo, 1),
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "key",
        move |n: NativeCallContext, combo: ImmutableString, times: INT| {
            c.key(n.call_position(), &combo, times)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "paste",
        move |n: NativeCallContext, text: ImmutableString| {
            c.paste(n.call_position(), "paste", &text, None)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "paste_snippet",
        move |n: NativeCallContext, name: ImmutableString| -> Fallible<()> {
            let at = n.call_position();
            let Some(expanded) = c.snippet(&name, false) else {
                return Err(c.fail(
                    at,
                    "paste_snippet",
                    RunError::UnknownSnippet(name.to_string()),
                ));
            };
            let left = expanded.left_presses();
            c.paste(
                at,
                "paste_snippet",
                &expanded.plain,
                expanded.html.as_deref(),
            )?;
            if left > 0 && left <= MAX_LEFT_PRESSES {
                let combo = KeyCombo {
                    ctrl: false,
                    alt: false,
                    shift: false,
                    super_key: false,
                    key: Some(Key::Named(Named::Left)),
                };
                for _ in 0..left {
                    c.check_stop(at)?;
                    c.host(at, "paste_snippet", c.host.key(&combo))?;
                }
            }
            Ok(())
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "type_text",
        move |n: NativeCallContext, text: ImmutableString| -> Fallible<()> {
            let at = n.call_position();
            c.check_stop(at)?;
            let typed = c.host.type_text(&text, c.timing.type_delay, &c.stop);
            c.acted();
            c.host(at, "type_text", typed)?;
            c.sleep(at, c.timing.key_delay)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "wait",
        move |n: NativeCallContext, ms: INT| -> Fallible<()> {
            let at = n.call_position();
            if !catalog::WAIT_MS.contains(&ms) {
                return Err(c.fail(at, "wait", RunError::WaitTime(ms)));
            }
            c.acted();
            c.sleep(at, Duration::from_millis(ms.unsigned_abs()))
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "launch",
        move |n: NativeCallContext, app: ImmutableString| {
            c.launch(n.call_position(), &app, c.timing.launch_timeout)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "launch",
        move |n: NativeCallContext, app: ImmutableString, s: INT| -> Fallible<()> {
            let at = n.call_position();
            let timeout = c.seconds(at, "launch", s)?;
            c.launch(at, &app, timeout)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "open",
        move |n: NativeCallContext, target: ImmutableString| -> Fallible<()> {
            let at = n.call_position();
            c.check_stop(at)?;
            let opened = c.host.open(&target, c.timing.launch_timeout, &c.stop);
            c.acted();
            c.host(at, "open", opened)?;
            c.sleep(at, c.timing.launch_settle)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "focus",
        move |n: NativeCallContext, app: ImmutableString| -> Fallible<bool> {
            let at = n.call_position();
            c.check_stop(at)?;
            let found = c.host.focus(&app, &c.stop);
            c.acted();
            let found = c.host(at, "focus", found)?;
            if found {
                c.sleep(at, c.timing.launch_settle)?;
            }
            Ok(found)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "wait_window",
        move |n: NativeCallContext, app: ImmutableString, s: INT| -> Fallible<bool> {
            let at = n.call_position();
            let timeout = c.seconds(at, "wait_window", s)?;
            c.check_stop(at)?;
            let found = c.host.wait_window(&app, timeout, &c.stop);
            c.acted();
            c.host(at, "wait_window", found)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn(
        "set_clipboard",
        move |n: NativeCallContext, text: ImmutableString| {
            c.set_clipboard(n.call_position(), &text)
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn("stop", move |n: NativeCallContext| -> Fallible<()> {
        Err(c.halt(n.call_position(), Halt::Script(None)))
    });
    let c = Arc::clone(ctx);
    engine.register_fn(
        "stop",
        move |n: NativeCallContext, message: ImmutableString| -> Fallible<()> {
            let message = (!message.trim().is_empty()).then(|| message.to_string());
            Err(c.halt(n.call_position(), Halt::Script(message)))
        },
    );
}

fn register_information(engine: &mut rhai::Engine, ctx: &Arc<Ctx>) {
    let c = Arc::clone(ctx);
    engine.register_fn("active_app", move || c.host.active_app());
    let c = Arc::clone(ctx);
    engine.register_fn("active_title", move || c.host.active_title());
    let c = Arc::clone(ctx);
    engine.register_fn("clipboard", move || c.read_clipboard());
    engine.register_fn("os", || if cfg!(windows) { "windows" } else { "linux" });
    let c = Arc::clone(ctx);
    engine.register_fn("can_send_keys", move || c.host.can_send_keys());
    let c = Arc::clone(ctx);
    engine.register_fn("date", move |format: ImmutableString| c.date(&format, None));
    let c = Arc::clone(ctx);
    engine.register_fn(
        "date",
        move |format: ImmutableString, offset: ImmutableString| c.date(&format, Some(&offset)),
    );
    let c = Arc::clone(ctx);
    engine.register_fn("hour", move || INT::from((c.services.now)().hour()));
    let c = Arc::clone(ctx);
    engine.register_fn("minute", move || INT::from((c.services.now)().minute()));
    let c = Arc::clone(ctx);
    engine.register_fn("weekday", move || {
        INT::from((c.services.now)().weekday().to_monday_one_offset())
    });
    engine.register_fn("uuid", flair_core::snippets::new_id);
    let c = Arc::clone(ctx);
    engine.register_fn("calc", move |expression: ImmutableString| {
        (c.services.calculate)(&expression).unwrap_or_default()
    });
    let c = Arc::clone(ctx);
    engine.register_fn(
        "snippet",
        move |n: NativeCallContext, name: ImmutableString| -> Fallible<String> {
            c.snippet(&name, true).map(|e| e.plain).ok_or_else(|| {
                c.fail(
                    n.call_position(),
                    "snippet",
                    RunError::UnknownSnippet(name.to_string()),
                )
            })
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn("expand", move |text: ImmutableString| c.expand(&text));
    engine.register_fn("url_encode", |text: ImmutableString| {
        markup::percent_encode(&text)
    });
    let c = Arc::clone(ctx);
    engine.register_fn("arg", move |name: ImmutableString| {
        c.argument(&name).unwrap_or_default()
    });
    let c = Arc::clone(ctx);
    engine.register_fn(
        "arg",
        move |name: ImmutableString, default: ImmutableString| {
            c.argument(&name)
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_string())
        },
    );
    let c = Arc::clone(ctx);
    engine.register_fn("arg", move |name: ImmutableString, options: Array| {
        c.argument(&name)
            .unwrap_or_else(|| options.first().map(|o| o.to_string()).unwrap_or_default())
    });
}
