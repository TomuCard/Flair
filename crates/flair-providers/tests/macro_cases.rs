//! The macro test table: `tests/macros.toml`, each script run against a
//! simulated system that records what it is asked, with the clock fixed on
//! Tuesday, December 15, 2026, 14:05 in Paris.

// Helpers of a test file: panicking on a broken test table is intended.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flair_core::i18n::{I18n, Lang};
use flair_core::lexicon::DateOrder;
use flair_core::macros::check::ArgumentKey;
use flair_core::macros::keys::KeyCombo;
use flair_core::settings::Hotkey;
use flair_providers::calc::{Calculator, FixedClock, Labels, Settings};
use flair_providers::macros::runtime::{
    self, Host, HostError, Job, Outcome, RunError, Services, Stop, StopCause, Timing,
};
use serde::Deserialize;

const CASES: &str = include_str!("macros.toml");
const NOW: &str = "2026-12-15T14:05:00+01:00[Europe/Paris]";

const SNIPPETS: &[(&str, &str)] = &[
    ("Signature", "**Jeanne Martin**"),
    ("Adresse pro", "12 rue des Lilas"),
    ("Prix", "{argument default=100} € HT"),
    ("Bonjour", "Bonjour {argument name=prénom},{cursor} !"),
    ("Copie", "<{clipboard}>"),
];

#[derive(Debug, Deserialize)]
struct File {
    case: Vec<Case>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    script: String,
    /// What the system was asked, in order.
    #[serde(default)]
    ops: Option<Vec<String>>,
    /// `finished` (default), `stopped`, `halted`, or the error.
    #[serde(default)]
    outcome: Option<String>,
    line: Option<usize>,
    /// `stop("…")`.
    message: Option<String>,
    #[serde(default)]
    args: HashMap<String, String>,
    /// Applications on this computer.
    #[serde(default)]
    apps: Vec<String>,
    /// Applications with an open window.
    #[serde(default)]
    windows: Vec<String>,
    /// Applications whose window never comes.
    #[serde(default)]
    no_window: Vec<String>,
    active: Option<String>,
    title: Option<String>,
    clipboard: Option<String>,
    /// The system refuses keys: `elevated`, `flair`, `unavailable`.
    keys: Option<String>,
    /// The user presses the stop key while this operation (1-based) runs.
    stop_at: Option<usize>,
    /// What `print` said.
    console: Option<Vec<String>>,
    /// The clipboard at the end.
    clipboard_after: Option<String>,
    loop_limit: Option<u64>,
}

#[derive(Default)]
struct State {
    ops: Vec<String>,
    clipboard: Option<String>,
    mark: u64,
    active: String,
    began: bool,
    ended: bool,
}

struct FakeHost {
    case: Case,
    state: Mutex<State>,
    stop: Arc<Stop>,
}

impl FakeHost {
    fn record(&self, op: String) {
        let mut state = self.state.lock().unwrap();
        state.ops.push(op);
        if self.case.stop_at == Some(state.ops.len()) {
            self.stop.stop(StopCause::StopKey);
        }
    }

    fn keys_refused(&self) -> Option<HostError> {
        match self.case.keys.as_deref() {
            Some("elevated") => Some(HostError::Elevated),
            Some("flair") => Some(HostError::FlairActive),
            Some("unavailable") => Some(HostError::KeysUnavailable),
            _ => None,
        }
    }

    fn known(&self, app: &str) -> bool {
        self.case.apps.iter().any(|a| a.eq_ignore_ascii_case(app))
    }
}

impl Host for FakeHost {
    fn begin(&self) {
        self.state.lock().unwrap().began = true;
    }

    fn end(&self) {
        self.state.lock().unwrap().ended = true;
    }

    fn key(&self, combo: &KeyCombo) -> Result<(), HostError> {
        if let Some(e) = self.keys_refused() {
            return Err(e);
        }
        self.record(format!("key {combo}"));
        Ok(())
    }

    fn type_text(&self, text: &str, _delay: Duration, stop: &Stop) -> Result<(), HostError> {
        if let Some(e) = self.keys_refused() {
            return Err(e);
        }
        self.record(format!("type {text}"));
        stop.cause().map_or(Ok(()), |c| Err(HostError::Stopped(c)))
    }

    fn send_paste(&self, _text: &str) -> Result<(), HostError> {
        if let Some(e) = self.keys_refused() {
            return Err(e);
        }
        let text = self
            .state
            .lock()
            .unwrap()
            .clipboard
            .clone()
            .unwrap_or_default();
        self.record(format!("paste {text}"));
        Ok(())
    }

    fn clipboard(&self) -> Option<String> {
        self.state.lock().unwrap().clipboard.clone()
    }

    fn write_clipboard(&self, plain: &str, html: Option<&str>) -> Option<u64> {
        {
            let mut state = self.state.lock().unwrap();
            state.clipboard = Some(plain.to_owned());
            state.mark += 1;
        }
        match html {
            Some(html) => self.record(format!("copy {plain} | {html}")),
            None => self.record(format!("copy {plain}")),
        }
        Some(self.state.lock().unwrap().mark)
    }

    fn clipboard_mark(&self) -> Option<u64> {
        Some(self.state.lock().unwrap().mark)
    }

    fn launch(&self, app: &str, timeout: Duration, _stop: &Stop) -> Result<bool, HostError> {
        if !self.known(app) {
            return Err(HostError::AppNotFound);
        }
        self.record(format!("launch {app}"));
        if timeout.is_zero() {
            return Ok(false);
        }
        if self.case.no_window.iter().any(|a| a == app) {
            return Err(HostError::NoWindow(timeout.as_secs()));
        }
        self.state.lock().unwrap().active = app.to_owned();
        Ok(true)
    }

    fn open(&self, target: &str, _timeout: Duration, _stop: &Stop) -> Result<(), HostError> {
        self.record(format!("open {target}"));
        Ok(())
    }

    fn focus(&self, app: &str, _stop: &Stop) -> Result<bool, HostError> {
        if !self.case.windows.iter().any(|a| a == app) {
            return Ok(false);
        }
        self.record(format!("focus {app}"));
        self.state.lock().unwrap().active = app.to_owned();
        Ok(true)
    }

    fn wait_window(&self, app: &str, _timeout: Duration, _stop: &Stop) -> Result<bool, HostError> {
        Ok(self.state.lock().unwrap().active == app)
    }

    fn active_app(&self) -> String {
        self.state.lock().unwrap().active.clone()
    }

    fn active_title(&self) -> String {
        self.case.title.clone().unwrap_or_default()
    }

    fn can_send_keys(&self) -> bool {
        self.case.keys.as_deref() != Some("unavailable")
    }

    fn sleep(&self, duration: Duration, stop: &Stop) -> Result<(), StopCause> {
        if !duration.is_zero() {
            self.record(format!("wait {}", duration.as_millis()));
        }
        stop.cause().map_or(Ok(()), Err)
    }

    fn pause(&self, _duration: Duration) {}
}

fn cases() -> Vec<Case> {
    toml::from_str::<File>(CASES).expect("test file").case
}

fn services() -> Services {
    let settings = Settings {
        french_interface: true,
        labels: Labels::new(&I18n::new(Lang::Fr)),
        ..Settings::default()
    };
    let calculator = Calculator::new(&settings, &[])
        .with_clock(Arc::new(FixedClock(NOW.parse().expect("test time"))));
    Services {
        snippet: Box::new(|name| {
            SNIPPETS
                .iter()
                .find(|(n, _)| flair_core::snippets::same_name(n, name))
                .map(|(_, t)| (*t).to_owned())
        }),
        calculate: Box::new(move |e| calculator.main_result(e)),
        now: Box::new(|| NOW.parse().expect("test time")),
        french: true,
        order: DateOrder::Dmy,
    }
}

fn zero_timing() -> Timing {
    Timing {
        start_delay: Duration::ZERO,
        key_delay: Duration::ZERO,
        type_delay: Duration::ZERO,
        launch_timeout: Duration::from_secs(10),
        launch_settle: Duration::ZERO,
        paste_settle: Duration::ZERO,
        restore_clipboard: true,
    }
}

struct Ran {
    outcome: Outcome,
    ops: Vec<String>,
    console: Vec<String>,
    clipboard: Option<String>,
    began: bool,
    ended: bool,
}

fn run(case: &Case) -> Ran {
    let stop = Stop::new();
    let host = Arc::new(FakeHost {
        case: case.clone(),
        state: Mutex::new(State {
            clipboard: case.clipboard.clone(),
            active: case.active.clone().unwrap_or_default(),
            ..State::default()
        }),
        stop: Arc::clone(&stop),
    });
    let hotkey = KeyCombo::from_hotkey(&Hotkey::parse("Alt+Space").expect("hotkey"));
    let job = Job {
        script: case.script.clone(),
        arguments: case
            .args
            .iter()
            .map(|(k, v)| {
                let key = match k.split_once('#') {
                    Some((snippet, index)) => ArgumentKey::Unnamed {
                        snippet: snippet.to_owned(),
                        index: index.parse().expect("index"),
                    },
                    None => ArgumentKey::Named(k.clone()),
                };
                (key, v.clone())
            })
            .collect(),
        timing: zero_timing(),
        hotkey,
        loop_limit: case.loop_limit.unwrap_or(100_000),
        console: true,
    };
    let report = runtime::run(job, services(), host.clone(), stop);
    let state = host.state.lock().unwrap();
    Ran {
        outcome: report.outcome,
        ops: state.ops.clone(),
        console: report.console,
        clipboard: state.clipboard.clone(),
        began: state.began,
        ended: state.ended,
    }
}

/// The short name of an outcome, as the table writes it.
fn kind(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Finished => "finished".into(),
        Outcome::Stopped { .. } => "stopped".into(),
        Outcome::Halted { .. } => "halted".into(),
        Outcome::Failed { error, .. } => match error {
            RunError::Host(HostError::Elevated) => "elevated".into(),
            RunError::Host(HostError::FlairActive) => "flair-active".into(),
            RunError::Host(HostError::KeysUnavailable) => "keys-unavailable".into(),
            RunError::Host(other) => format!("host {other:?}"),
            RunError::AppNotFound(_) => "app-not-found".into(),
            RunError::NoWindow { .. } => "no-window".into(),
            RunError::Combo { .. } => "combo".into(),
            RunError::KeyRepeat(_) => "key-repeat".into(),
            RunError::WaitTime(_) => "wait-time".into(),
            RunError::LaunchTime(_) => "launch-time".into(),
            RunError::UnknownSnippet(_) => "unknown-snippet".into(),
            RunError::EndlessLoop => "endless-loop".into(),
            RunError::Thrown(_) => "thrown".into(),
            RunError::Script(_) => "script".into(),
        },
    }
}

fn line(outcome: &Outcome) -> Option<usize> {
    match outcome {
        Outcome::Finished => None,
        Outcome::Stopped { line, .. }
        | Outcome::Halted { line, .. }
        | Outcome::Failed { line, .. } => *line,
    }
}

#[test]
fn macro_table() {
    let cases = cases();
    assert!(cases.len() >= 60, "{} cases", cases.len());
    let mut failures = Vec::new();
    for case in &cases {
        let ran = run(case);
        let mut fail = |what: &str, expected: String, got: String| {
            failures.push(format!(
                "{} ({what})\n   expected {expected}\n        got {got}",
                case.name
            ));
        };
        let expected = case.outcome.clone().unwrap_or_else(|| "finished".into());
        if kind(&ran.outcome) != expected {
            fail("outcome", expected, format!("{:?}", ran.outcome));
        }
        if let Some(ops) = &case.ops
            && *ops != ran.ops
        {
            fail("ops", format!("{ops:?}"), format!("{:?}", ran.ops));
        }
        if case.line.is_some() && case.line != line(&ran.outcome) {
            fail(
                "line",
                format!("{:?}", case.line),
                format!("{:?}", line(&ran.outcome)),
            );
        }
        if let Some(message) = &case.message {
            let got = match &ran.outcome {
                Outcome::Halted { message, .. } => message.clone(),
                Outcome::Failed {
                    error: RunError::Thrown(text),
                    ..
                } => Some(text.clone()),
                _ => None,
            };
            if got.as_deref() != Some(message.as_str()) {
                fail("message", message.clone(), format!("{got:?}"));
            }
        }
        if let Some(console) = &case.console
            && *console != ran.console
        {
            fail(
                "console",
                format!("{console:?}"),
                format!("{:?}", ran.console),
            );
        }
        if let Some(after) = &case.clipboard_after
            && Some(after) != ran.clipboard.as_ref()
        {
            fail("clipboard", after.clone(), format!("{:?}", ran.clipboard));
        }
        if !ran.ended {
            fail("end", "keys released".into(), "never".into());
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_case_has_a_name_and_expects_something() {
    let cases = cases();
    for case in &cases {
        assert!(!case.name.is_empty());
        assert!(
            case.ops.is_some()
                || case.outcome.is_some()
                || case.console.is_some()
                || case.clipboard_after.is_some(),
            "{}",
            case.name
        );
    }
    let mut names: Vec<&str> = cases.iter().map(|c| c.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), cases.len(), "two cases have the same name");
}

#[test]
fn a_stop_from_another_thread_wakes_a_long_wait() {
    struct Real;
    impl Host for Real {
        fn key(&self, _: &KeyCombo) -> Result<(), HostError> {
            Ok(())
        }
        fn type_text(&self, _: &str, _: Duration, _: &Stop) -> Result<(), HostError> {
            Ok(())
        }
        fn send_paste(&self, _: &str) -> Result<(), HostError> {
            Ok(())
        }
        fn clipboard(&self) -> Option<String> {
            None
        }
        fn write_clipboard(&self, _: &str, _: Option<&str>) -> Option<u64> {
            Some(1)
        }
        fn clipboard_mark(&self) -> Option<u64> {
            Some(1)
        }
        fn launch(&self, _: &str, _: Duration, _: &Stop) -> Result<bool, HostError> {
            Ok(false)
        }
        fn open(&self, _: &str, _: Duration, _: &Stop) -> Result<(), HostError> {
            Ok(())
        }
        fn focus(&self, _: &str, _: &Stop) -> Result<bool, HostError> {
            Ok(false)
        }
        fn wait_window(&self, _: &str, _: Duration, _: &Stop) -> Result<bool, HostError> {
            Ok(false)
        }
        fn active_app(&self) -> String {
            String::new()
        }
        fn active_title(&self) -> String {
            String::new()
        }
        fn can_send_keys(&self) -> bool {
            true
        }
    }
    let stop = Stop::new();
    let job = Job {
        script: "loop { wait(300000); }".into(),
        arguments: HashMap::new(),
        timing: zero_timing(),
        hotkey: None,
        loop_limit: runtime::LOOP_LIMIT,
        console: false,
    };
    let stopper = Arc::clone(&stop);
    let thread = std::thread::spawn(move || runtime::run(job, services(), Arc::new(Real), stopper));
    std::thread::sleep(Duration::from_millis(100));
    stop.stop(StopCause::FlairHotkey);
    let report = thread.join().expect("run");
    assert_eq!(
        report.outcome,
        Outcome::Stopped {
            cause: StopCause::FlairHotkey,
            line: Some(1)
        }
    );
    assert!(report.took < Duration::from_secs(2), "{:?}", report.took);
}

#[test]
fn the_examples_of_the_guide_run() {
    for (script, apps) in [
        (
            "for line in clipboard().split(\"\\n\") {\n    line.trim();\n    if line == \"\" { continue; }\n    paste(line);\n    key(\"tab\");\n}",
            vec![],
        ),
        (
            "if !focus(\"Spotify\") {\n    launch(\"Spotify\");\n    wait(2000);\n}\nkey(\"media_play_pause\");",
            vec!["Spotify".to_owned()],
        ),
    ] {
        let ran = run(&Case {
            name: "example".into(),
            script: script.into(),
            apps,
            clipboard: Some("a\n b \n\nc".into()),
            ..Case::default()
        });
        assert_eq!(ran.outcome, Outcome::Finished, "{script}");
        assert!(ran.began);
    }
}
