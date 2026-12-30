//! Observation of the keyboard for the keyword expansion
//! (`snippets.expansion`, off by default): tells when a keyword was typed in
//! another application. It only watches: it can neither slow down nor block
//! typing.
//!
//! Windows: Raw Input. X11: the RECORD extension. Never on Wayland, where no
//! protocol lets an application see the keys of the others.
//!
//! Privacy: the characters go to the matcher, which keeps the last few in
//! memory; nothing is written or logged. In the excluded applications they
//! are not even kept.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use flair_core::settings::Hotkey;
use flair_core::settings::config::ExpansionMode;
use flair_core::snippets::keywords::{Matcher, Rules};

use crate::paste::{self, Target};

#[cfg(windows)]
#[path = "windows.rs"]
mod imp;
#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod imp;

/// Keys pressed since the start (`flair --stats`).
static KEYSTROKES: AtomicU64 = AtomicU64::new(0);
/// Changes whenever something is typed or clicked in another application:
/// the text before the cursor is then no longer the keyword.
static ACTIVITY: AtomicU64 = AtomicU64::new(0);
/// Parts of Flair simulating keys now: nothing is observed.
static SUSPENDED: AtomicUsize = AtomicUsize::new(0);
/// Parts of Flair that keep the keywords from being followed: a secret is
/// typed. The stop key still works.
static MUTED: AtomicUsize = AtomicUsize::new(0);
/// Observers running for the keyword expansion.
static OBSERVERS: AtomicUsize = AtomicUsize::new(0);
/// The key that stops the running macro.
static STOP_KEY: Mutex<Option<StopKey>> = Mutex::new(None);

pub fn keystrokes() -> u64 {
    KEYSTROKES.load(Ordering::Relaxed)
}

/// What to observe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub rules: Rules,
    /// Process names (Windows, without `.exe`) or `WM_CLASS` (X11), case
    /// ignored.
    pub excluded: Vec<String>,
}

/// A keyword typed in another application, to replace by its snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    /// The snippet.
    pub id: String,
    pub window: paste::Window,
    /// Characters to erase.
    pub erase: usize,
    /// They are before a delimiter, which stays.
    pub delimiter_kept: bool,
    activity: u64,
}

impl Typed {
    /// Nothing was typed nor clicked since: the keyword is still right
    /// before the cursor.
    pub fn is_current(&self) -> bool {
        ACTIVITY.load(Ordering::SeqCst) == self.activity
    }
}

pub type Callback = Arc<dyn Fn(Typed) + Send + Sync>;

/// Observes until dropped.
pub struct Observer {
    _imp: imp::Observer,
    settings: Settings,
}

impl Drop for Observer {
    fn drop(&mut self) {
        OBSERVERS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Observer {
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
}

/// Whether keywords can be expanded in this session.
pub fn is_supported() -> bool {
    !crate::window::is_wayland_session()
}

/// Starts observing; `on_typed` is called from the observing thread.
pub fn start(settings: Settings, on_typed: Callback) -> Option<Observer> {
    if !is_supported() {
        return None;
    }
    let tracker = Tracker::new(&settings, on_typed);
    let imp = imp::Observer::start(tracker)?;
    OBSERVERS.fetch_add(1, Ordering::SeqCst);
    Some(Observer {
        _imp: imp,
        settings,
    })
}

/// Modifiers held with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
}

struct StopKey {
    /// Virtual key (Windows) or key symbol (X11), as the observer sees it.
    code: u32,
    mods: Mods,
    on_press: Arc<dyn Fn() + Send + Sync>,
}

/// Watches the stop key of a macro (`macros.stop_key`) until dropped, with
/// the observer of the expansion (Windows lets a process observe the
/// keyboard once): the one running, or one of its own. The key still goes
/// to the active application.
///
/// Wayland on GNOME: Flair's GNOME Shell extension holds the key instead,
/// which then does not reach the application ([`let_stop_key_through`]).
pub struct StopWatch {
    _own: Option<imp::Observer>,
    #[cfg(target_os = "linux")]
    _grab: Option<crate::gnome_shell::StopGrab>,
}

impl Drop for StopWatch {
    fn drop(&mut self) {
        if let Ok(mut key) = STOP_KEY.lock() {
            *key = None;
        }
    }
}

/// Lets the stop key held on GNOME (Wayland) reach the application while the
/// result lives: the macro sends that key itself. Elsewhere, nothing.
pub fn let_stop_key_through() -> Option<impl Drop> {
    #[cfg(target_os = "linux")]
    {
        crate::gnome_shell::lift_stop()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None::<Suspension>
    }
}

/// Starts watching `key`; `None` when it cannot be (Wayland, unknown key).
/// `on_press` is called from the observing thread.
pub fn watch_stop_key(key: &Hotkey, on_press: Arc<dyn Fn() + Send + Sync>) -> Option<StopWatch> {
    #[cfg(target_os = "linux")]
    if crate::window::is_wayland_session() {
        let accelerator = crate::hotkey::gnome_accelerator(key);
        let grab = crate::gnome_shell::grab_stop(&accelerator, Box::new(move || on_press()))?;
        return Some(StopWatch {
            _own: None,
            _grab: Some(grab),
        });
    }
    if !is_supported() {
        return None;
    }
    let code = imp::key_code(&key.key)?;
    let stop = StopKey {
        code,
        mods: Mods {
            ctrl: key.ctrl,
            alt: key.alt,
            shift: key.shift,
            super_key: key.super_key,
        },
        on_press,
    };
    *STOP_KEY.lock().ok()? = Some(stop);
    let own = if OBSERVERS.load(Ordering::SeqCst) == 0 {
        let settings = Settings {
            rules: Rules {
                keywords: Vec::new(),
                mode: ExpansionMode::Immediate,
                within_words: false,
            },
            excluded: Vec::new(),
        };
        let started = imp::Observer::start(Tracker::new(&settings, Arc::new(|_| {})));
        if started.is_none() {
            if let Ok(mut key) = STOP_KEY.lock() {
                *key = None;
            }
            return None;
        }
        started
    } else {
        None
    };
    Some(StopWatch {
        _own: own,
        #[cfg(target_os = "linux")]
        _grab: None,
    })
}

/// A key pressed by the user (never one Flair simulates).
pub(crate) fn key_down(code: u32, mods: Mods) {
    if SUSPENDED.load(Ordering::SeqCst) > 0 {
        return;
    }
    let on_press = STOP_KEY.lock().ok().and_then(|key| {
        key.as_ref()
            .filter(|k| k.code == code && k.mods == mods)
            .map(|k| Arc::clone(&k.on_press))
    });
    if let Some(on_press) = on_press {
        on_press();
    }
}

/// While this lives, keys are not observed. Several may live at once: each
/// only ends its own.
pub struct Suspension(&'static AtomicUsize);

/// No key is counted while this lives (Flair types).
pub fn suspend() -> Suspension {
    Suspension::new(&SUSPENDED)
}

/// No keyword is looked for while this lives (a secret is being typed, by
/// the user or by Flair); the stop key of the macros still works.
pub fn mute_keywords() -> Suspension {
    Suspension::new(&MUTED)
}

impl Suspension {
    fn new(count: &'static AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for Suspension {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A key pressed, translated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Char(char),
    /// A dead key: its combining accent.
    Dead(char),
    Backspace,
    /// Shift, Ctrl, Caps Lock…: changes nothing by itself.
    Modifier,
    /// Arrow, Enter, Escape, shortcut…
    Other,
}

/// Where the keys go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    /// Flair itself.
    Flair,
    /// An excluded application, or one where nothing can be pasted.
    Ignored,
    Window(paste::Window),
}

struct Tracker {
    matcher: Matcher,
    excluded: Vec<String>,
    focus: Focus,
    dead: Option<char>,
    on_typed: Callback,
}

impl Tracker {
    fn new(settings: &Settings, on_typed: Callback) -> Self {
        Self {
            matcher: Matcher::new(settings.rules.clone()),
            excluded: settings.excluded.iter().map(|e| e.to_lowercase()).collect(),
            focus: Focus::Ignored,
            dead: None,
            on_typed,
        }
    }

    /// Another window is active: `names` are those an exclusion may give.
    fn focus_changed(&mut self, is_flair: bool, target: Option<Target>, names: &[String]) {
        self.clear();
        let excluded = names
            .iter()
            .any(|n| self.excluded.contains(&n.to_lowercase()));
        self.focus = match target {
            _ if is_flair => Focus::Flair,
            Some(Target::Window(w)) if !excluded => Focus::Window(w),
            _ => Focus::Ignored,
        };
    }

    fn clear(&mut self) {
        self.matcher.clear();
        self.dead = None;
    }

    fn clicked(&mut self) {
        if self.focus != Focus::Flair {
            ACTIVITY.fetch_add(1, Ordering::SeqCst);
        }
        self.clear();
    }

    fn key(&mut self, key: Key) {
        if SUSPENDED.load(Ordering::SeqCst) > 0 || MUTED.load(Ordering::SeqCst) > 0 {
            self.clear();
            return;
        }
        KEYSTROKES.fetch_add(1, Ordering::Relaxed);
        if key == Key::Modifier {
            return;
        }
        if self.focus != Focus::Flair {
            ACTIVITY.fetch_add(1, Ordering::SeqCst);
        }
        let Focus::Window(window) = self.focus else {
            return;
        };
        match key {
            Key::Char(c) => match self.dead.take() {
                None => self.push(window, c),
                Some(accent) => match compose(accent, c) {
                    Some(composed) => self.push(window, composed),
                    None => {
                        self.push(window, spacing(accent));
                        // Accent then space gives the accent alone.
                        if c != ' ' {
                            self.push(window, c);
                        }
                    }
                },
            },
            Key::Dead(accent) => self.dead = Some(accent),
            // Cancels a dead key, or erases.
            Key::Backspace => {
                if self.dead.take().is_none() {
                    self.matcher.backspace();
                }
            }
            Key::Other => self.clear(),
            Key::Modifier => {}
        }
    }

    fn push(&mut self, window: paste::Window, c: char) {
        if let Some(found) = self.matcher.push(c) {
            let typed = Typed {
                id: found.id.to_owned(),
                window,
                erase: found.erase,
                delimiter_kept: found.delimiter_kept,
                activity: ACTIVITY.load(Ordering::SeqCst),
            };
            (self.on_typed)(typed);
        }
    }
}

/// Combining accent, the character alone, letters with and without it.
const ACCENTS: [(char, char, &str, &str); 7] = [
    ('\u{300}', '`', "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
    ('\u{301}', '´', "aeiouyAEIOUY", "áéíóúýÁÉÍÓÚÝ"),
    ('\u{302}', '^', "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
    ('\u{303}', '~', "anoANO", "ãñõÃÑÕ"),
    ('\u{308}', '¨', "aeiouyAEIOUY", "äëïöüÿÄËÏÖÜŸ"),
    ('\u{30C}', 'ˇ', "cesrzCESRZ", "čěšřžČĚŠŘŽ"),
    ('\u{327}', '¸', "csCS", "çşÇŞ"),
];

/// The letter with its accent; a letter that already has it stays.
fn compose(accent: char, c: char) -> Option<char> {
    let (_, _, plain, accented) = ACCENTS.iter().find(|a| a.0 == accent)?;
    if accented.contains(c) {
        return Some(c);
    }
    let index = plain.chars().position(|p| p == c)?;
    accented.chars().nth(index)
}

fn spacing(accent: char) -> char {
    ACCENTS
        .iter()
        .find(|a| a.0 == accent)
        .map_or(accent, |a| a.1)
}

/// The combining accent of a dead key given as the character alone.
#[cfg(windows)]
fn combining(spacing: char) -> char {
    ACCENTS
        .iter()
        .find(|a| a.1 == spacing)
        .map_or(spacing, |a| a.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// One test: the counters are shared by the whole process.
    #[test]
    fn keys_are_followed_by_window() {
        let seen: Arc<Mutex<Vec<Typed>>> = Arc::default();
        let settings = Settings {
            rules: Rules {
                keywords: vec![(";été".into(), "a".into()), ("^x".into(), "b".into())],
                mode: ExpansionMode::Immediate,
                within_words: false,
            },
            excluded: vec!["KeePassXC".into()],
        };
        let sink = Arc::clone(&seen);
        let mut t = Tracker::new(
            &settings,
            Arc::new(move |typed| sink.lock().expect("lock").push(typed)),
        );
        let window = Some(Target::Window(paste::Window::for_tests(7)));
        let take = || std::mem::take(&mut *seen.lock().expect("lock"));
        let typed = |t: &mut Tracker| {
            for key in [
                Key::Char(';'),
                Key::Dead('\u{301}'),
                Key::Char('e'),
                Key::Modifier,
                Key::Char('t'),
                Key::Dead('\u{301}'),
                Key::Char('é'), // already composed by the system
            ] {
                t.key(key);
            }
        };

        t.focus_changed(false, window, &["gedit".into()]);
        typed(&mut t);
        let found = take();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].erase), ("a", 4));
        assert!(found[0].is_current());
        t.key(Key::Modifier);
        assert!(found[0].is_current());
        // Typing goes on in Flair (arguments of the snippet): still there.
        t.focus_changed(true, None, &[]);
        t.key(Key::Char('z'));
        assert!(found[0].is_current());
        t.focus_changed(false, window, &[]);
        t.key(Key::Char('z'));
        assert!(!found[0].is_current());

        // A dead key that does not compose gives both characters.
        t.key(Key::Other);
        t.key(Key::Dead('\u{302}'));
        t.key(Key::Char('x'));
        assert_eq!(take().len(), 1);

        // Nothing in the excluded applications, nor where pasting fails.
        t.focus_changed(false, window, &["keepassxc".into()]);
        typed(&mut t);
        t.focus_changed(false, Some(Target::Elevated), &[]);
        typed(&mut t);
        assert!(take().is_empty());

        // Nor while Flair types, nor while a secret is typed: two reasons at
        // once, until the last one ends.
        t.focus_changed(false, window, &[]);
        let stops = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&stops);
        *STOP_KEY.lock().expect("lock") = Some(StopKey {
            code: 9,
            mods: Mods::default(),
            on_press: Arc::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
            }),
        });
        let (muted, suspended) = (mute_keywords(), suspend());
        let second = suspend();
        drop(suspended);
        typed(&mut t);
        key_down(9, Mods::default());
        assert_eq!(stops.load(Ordering::SeqCst), 0);
        drop(second);
        typed(&mut t);
        assert!(take().is_empty());
        key_down(9, Mods::default());
        assert_eq!(stops.load(Ordering::SeqCst), 1, "the stop key still works");
        drop(muted);
        typed(&mut t);
        assert_eq!(take().len(), 1);
        *STOP_KEY.lock().expect("lock") = None;
    }
}
