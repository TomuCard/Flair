//! `Ctrl+V` on an account: Flair hides, gives the focus back, and types the
//! identifier and the password into the window used before it, like the
//! auto-type of KeePass (section 6.2 of the vault spec). Nothing goes
//! through the clipboard.
//!
//! The active window is compared with the target before every character:
//! when it changes, the typing stops at once. The password is only
//! decrypted when its turn comes, then erased.
//!
//! Privacy: the title of the window is not logged, nor how long the typing
//! took (it tells the length of the password).

use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;
use iced::keyboard::key::Physical;
use iced::keyboard::{Key, Modifiers};

use flair_core::ResultItem;
use flair_core::notice::{Notice, NoticeKind};
use flair_core::result::VaultUse;
use flair_core::settings::Hotkey;
use flair_platform::focus::{self, ActiveWindow, Interrupt, Target, Waited};
use flair_platform::input::{self, InputError, Keyboard};
use flair_providers::macros::runtime::{Stop, StopCause};
use flair_vault::{AccountId, SecretText, Sequence, Step};

use super::super::key_guard::ctrl_letter;
use super::super::macro_run::Running;
use super::super::{Flair, Message};
use super::usable;
use crate::external::{self, External};

/// What `Flair::running` holds during a typing: neither a macro nor the
/// name of an account.
const RUNNING_ID: &str = "vault";

/// How long the target may take to come back to the front once Flair is
/// hidden.
const FOCUS_WAIT: Duration = Duration::from_secs(2);

/// X11 tells the observer our own keys a moment after they are sent.
const OWN_KEYS_DELAY: Duration = Duration::from_millis(20);

/// The end of a typing is only told at a multiple of this: the times of the
/// log would give the length of the password away.
const ROUNDED: Duration = Duration::from_millis(500);

/// Longest title shown in « V  Type into … ».
const TITLE_WIDTH: f32 = 200.0;

/// A typing waiting for `V` to be released: held, it would repeat in the
/// target.
pub struct Pending {
    account: AccountId,
    steps: Vec<Step>,
    target: Target,
    /// Sign-in on two pages: the password is copied, not typed.
    copy_password: bool,
}

/// Why nothing was typed, or not all of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingError {
    /// The target did not come back: nothing typed.
    NoFocus,
    /// Another window came to the front.
    WindowChanged,
    /// A character of the identifier or the password cannot be typed:
    /// nothing was.
    Character,
    /// The account or the vault is gone.
    Gone,
    Stopped(StopCause),
    Keys(InputError),
}

impl From<InputError> for TypingError {
    fn from(e: InputError) -> Self {
        Self::Keys(e)
    }
}

impl From<StopCause> for TypingError {
    fn from(cause: StopCause) -> Self {
        Self::Stopped(cause)
    }
}

/// The keyboard and the window: simulated by the tests.
trait Desk {
    /// The target is still the active window.
    fn on_target(&mut self) -> bool;
    fn can_type(&mut self, c: char) -> bool;
    /// `\t` is `Tab`, `\n` is `Enter`.
    fn char(&mut self, c: char) -> Result<(), InputError>;
}

/// What is typed.
struct Script<'a> {
    steps: &'a [Step],
    user: &'a str,
    /// Decrypts it: called for the check, then when its turn comes.
    password: &'a dyn Fn() -> Option<SecretText>,
    /// Between two characters.
    delay: Duration,
}

impl Script<'_> {
    /// Every character can be typed; otherwise nothing is.
    fn check(&self, desk: &mut dyn Desk) -> Result<(), TypingError> {
        let mut fits = |text: &str| {
            text.chars()
                .all(|c| !c.is_control() && desk.can_type(c))
                .then_some(())
                .ok_or(TypingError::Character)
        };
        if self.steps.contains(&Step::User) {
            fits(self.user)?;
        }
        if self.steps.contains(&Step::Password) {
            fits((self.password)().ok_or(TypingError::Gone)?.expose())?;
        }
        Ok(())
    }

    fn play(&self, desk: &mut dyn Desk, stop: &Stop) -> Result<(), TypingError> {
        self.check(desk)?;
        let mut press = |c: char| -> Result<(), TypingError> {
            if let Some(cause) = stop.cause() {
                return Err(cause.into());
            }
            if !desk.on_target() {
                return Err(TypingError::WindowChanged);
            }
            desk.char(c)?;
            if !self.delay.is_zero() {
                stop.sleep(self.delay)?;
            }
            Ok(())
        };
        for step in self.steps {
            match step {
                Step::User => self.user.chars().try_for_each(&mut press)?,
                Step::Password => {
                    let password = (self.password)().ok_or(TypingError::Gone)?;
                    password.expose().chars().try_for_each(&mut press)?;
                }
                Step::Tab => press('\t')?,
                Step::Enter => press('\n')?,
                Step::Wait(ms) => stop.sleep(Duration::from_millis(u64::from(*ms)))?,
            }
        }
        Ok(())
    }
}

/// The real ones.
struct System {
    keyboard: Keyboard,
    target: Target,
}

impl Desk for System {
    fn on_target(&mut self) -> bool {
        focus::active().is_some_and(|w| w.target() == self.target)
    }

    fn can_type(&mut self, c: char) -> bool {
        self.keyboard.can_type(c)
    }

    fn char(&mut self, c: char) -> Result<(), InputError> {
        self.keyboard.char(c)
    }
}

/// The steps of a sequence, with the final `Enter` of `vault.type_enter`. A
/// sequence written in KeePass is typed as it is.
fn steps_of(sequence: &Sequence, has_user: bool, enter: bool) -> Option<Vec<Step>> {
    let mut steps = sequence.steps(has_user).ok()?;
    let ours = !matches!(sequence, Sequence::Other(_));
    if enter && ours && steps.last() != Some(&Step::Enter) {
        steps.push(Step::Enter);
    }
    Some(steps)
}

/// The search field must not paste when an account is selected.
pub(in crate::ui) fn is_paste(key: &Key, physical: Physical, modifiers: Modifiers) -> bool {
    ctrl_letter(key, physical, modifiers) == Some('v')
}

impl Flair {
    /// The row selected is an account: `Ctrl+V` types it.
    pub(in crate::ui) fn account_selected(&self) -> bool {
        self.rows()
            .get(self.selected)
            .is_some_and(|item| super::account_id(item).is_some())
    }

    /// Notes the window used before Flair, to say where it would type.
    pub(in crate::ui) fn note_window(&mut self, window: Option<ActiveWindow>) {
        self.vault.window = window;
    }

    /// Why nothing can be typed now, said on the row.
    fn typing_refused(&self) -> Option<&'static str> {
        // UI tests have a window of their own, and never type.
        let real = self.sources.is_some();
        if self.running.is_some() {
            return Some("vault-type-busy");
        }
        if real && !input::can_send_keys() {
            return Some("macro-err-keys-unavailable");
        }
        if real && !focus::is_supported() {
            return Some("vault-type-blind");
        }
        match &self.vault.window {
            Some(window) if window.elevated => Some("vault-type-elevated"),
            Some(window) if !window.is_shell => None,
            _ => Some("vault-type-nowhere"),
        }
    }

    /// `V  Écrire dans « … »`, on the row selected while `Ctrl` is held.
    pub(in crate::ui) fn typing_hint(&self, item: &ResultItem) -> Option<String> {
        usable(item, VaultUse::Type)?;
        if self.typing_refused().is_some() {
            return None;
        }
        let window = self.vault.window.as_ref()?;
        let title = if window.title.trim().is_empty() {
            &window.fallback_name
        } else {
            &window.title
        };
        let title = super::super::fit::ellipsize(
            title,
            super::super::view::INTER,
            crate::design::HINT_SIZE,
            TITLE_WIDTH,
        );
        Some(self.i18n.t_args("vault-type-into", &[("title", &title)]))
    }

    /// `Ctrl+V`, or `Ctrl+Shift+V` for the password alone.
    pub(in crate::ui) fn type_account(
        &mut self,
        item: &ResultItem,
        key: &Key,
        password_only: bool,
    ) -> Task<Message> {
        self.vault_used();
        self.pending_delete = None;
        let Some(id) = usable(item, VaultUse::Type) else {
            return self.flash_row(&item.id, "vault-type-no-password");
        };
        if let Some(reason) = self.typing_refused() {
            return self.flash_row(&item.id, reason);
        }
        let Some(account) = self.account(id) else {
            return self.refresh_accounts();
        };
        let sequence = if password_only {
            &Sequence::PasswordOnly
        } else {
            &account.sequence
        };
        let has_user = !account.user.is_empty();
        // Sign-in on two pages: the next page may not come (address refused,
        // slow page), and the password would be typed in clear in the
        // identifier field. It goes to the clipboard, to be pasted there.
        let copy_password = has_user && *sequence == Sequence::TwoPages;
        let steps = if copy_password {
            Some(vec![Step::User, Step::Enter])
        } else {
            steps_of(sequence, has_user, self.config.vault.type_enter)
        };
        let Some(steps) = steps else {
            return self.flash_row(&item.id, "vault-type-sequence");
        };
        let Some(target) = self.vault.window.as_ref().map(ActiveWindow::target) else {
            return Task::none();
        };
        // The key goes on repeating until it is released: dropped until
        // then, and the typing starts after it.
        self.held_key = Some(key.clone());
        self.vault.typing = Some(Pending {
            account: id,
            steps,
            target,
            copy_password,
        });
        Task::none()
    }

    /// `V` was released: Flair hides and types.
    pub(in crate::ui) fn start_typing(&mut self) -> Task<Message> {
        let Some(pending) = self.vault.typing.take() else {
            return Task::none();
        };
        let Some(session) = self.vault.vault.session() else {
            return Task::none();
        };
        let Some(user) = self.account(pending.account).map(|a| a.user) else {
            return self.refresh_accounts();
        };
        self.vault.copy_after_typing = pending.copy_password.then_some(pending.account);
        if self.sources.is_none() {
            // UI tests never type into the user's windows.
            self.running = Some(Running::new(RUNNING_ID, Stop::new()));
            return self.hide();
        }
        // While Flair is still in the foreground: Windows asks for it.
        focus::give_back(&pending.target);
        let task = self.hide();

        let stop = Stop::new();
        let interrupt = Interrupt::new();
        let waker = interrupt.clone();
        stop.set_waker(Box::new(move || waker.trigger()));
        let stop_key = Hotkey::parse_single(&self.config.macros.stop_key).ok();
        let wait = Duration::from_millis(u64::from(self.config.snippets.paste_delay));
        let delay = Duration::from_millis(u64::from(self.config.macros.type_delay));
        let thread_stop = Arc::clone(&stop);
        let spawned = std::thread::Builder::new()
            .name("vault-typing".into())
            .spawn(move || {
                let started = Instant::now();
                let stop = thread_stop;
                let watch = stop_key.and_then(|key| {
                    let stop = Arc::clone(&stop);
                    flair_platform::expansion::watch_stop_key(
                        &key,
                        Arc::new(move || stop.stop(StopCause::StopKey)),
                    )
                });
                // An identifier must not expand a keyword; the stop key is
                // still seen.
                let muted = flair_platform::expansion::mute_keywords();
                tracing::info!(stop_key = watch.is_some(), "typing an account");
                let script = Script {
                    steps: &pending.steps,
                    user: &user,
                    password: &|| session.password(pending.account),
                    delay,
                };
                let result = type_into(&script, pending.target, wait, &interrupt, &stop);
                std::thread::sleep(until_rounded(started.elapsed()));
                drop((muted, watch));
                match &result {
                    Ok(()) => tracing::info!("account typed"),
                    Err(error) => tracing::info!(?error, "typing stopped"),
                }
                external::send(External::Typed(result));
            });
        match spawned {
            Ok(_) => self.running = Some(Running::new(RUNNING_ID, stop)),
            Err(e) => tracing::error!(error = %e, "cannot start the typing thread"),
        }
        task
    }

    /// The typing ended: said when it did not go to its end.
    pub(in crate::ui) fn typing_done(&mut self, result: Result<(), TypingError>) -> Task<Message> {
        self.running = None;
        let session = self.session_notice(focus::needs_new_session());
        let copy = self.vault.copy_after_typing.take();
        let Err(error) = result else {
            return match copy {
                Some(id) => Task::batch([session, self.copy_for_next_page(id)]),
                None => session,
            };
        };
        // Never the name of the account: notifications stay on the lock
        // screen.
        let (title, body) = match error {
            // The user just did it, or Flair quits.
            TypingError::Stopped(StopCause::StopKey | StopCause::Quit) => return session,
            TypingError::Stopped(StopCause::FlairHotkey) => {
                ("vault-typing-stopped", Some("vault-typing-check"))
            }
            TypingError::WindowChanged => ("vault-typing-window", Some("vault-typing-check")),
            TypingError::NoFocus => ("vault-typing-no-focus", None),
            TypingError::Character => ("vault-typing-character", Some("vault-typing-nothing")),
            TypingError::Gone => ("vault-account-gone", None),
            TypingError::Keys(InputError::NotAllowed) => {
                let notice = self.keyboard_notice();
                return Task::batch([session, self.notify(notice)]);
            }
            TypingError::Keys(InputError::Unavailable) => ("macro-err-keys-unavailable", None),
            TypingError::Keys(InputError::Refused) => {
                ("macro-err-keys-refused", Some("vault-typing-check"))
            }
            TypingError::Keys(InputError::NoSuchKey) => {
                ("macro-err-no-such-key", Some("vault-typing-check"))
            }
        };
        let notice = Notice {
            kind: NoticeKind::VaultNotTyped,
            title: self.i18n.t(title),
            body: body.map(|id| self.i18n.t(id)),
            target: None,
        };
        Task::batch([session, self.notify(notice)])
    }
}

impl Flair {
    /// Sign-in on two pages, identifier typed: the password waits in the
    /// clipboard. Never the name of the account in the notification.
    fn copy_for_next_page(&mut self, id: AccountId) -> Task<Message> {
        let (kind, title, body) = if self.copy_password(id) {
            let seconds = self.config.vault.clipboard_clear.to_string();
            let body = self
                .i18n
                .t_args("vault-next-page-body", &[("seconds", &seconds)]);
            (
                NoticeKind::VaultPasswordCopied,
                "vault-next-page",
                Some(body),
            )
        } else {
            (NoticeKind::VaultNotTyped, "vault-copy-failed", None)
        };
        let notice = Notice {
            kind,
            title: self.i18n.t(title),
            body,
            target: None,
        };
        self.notify(notice)
    }
}

/// What is left until the next multiple of [`ROUNDED`], at least the time
/// the observer needs.
fn until_rounded(elapsed: Duration) -> Duration {
    let least = elapsed + OWN_KEYS_DELAY;
    let rounds = least.as_millis().div_ceil(ROUNDED.as_millis());
    (ROUNDED * u32::try_from(rounds).unwrap_or(1)).saturating_sub(elapsed)
}

/// Waits for the target to be back, then types.
fn type_into(
    script: &Script<'_>,
    target: Target,
    wait: Duration,
    interrupt: &Interrupt,
    stop: &Stop,
) -> Result<(), TypingError> {
    // Wayland: maybe a question of the desktop, before the wait.
    let mut keyboard = Keyboard::open()?;
    // The `Ctrl` of `Ctrl+V`.
    keyboard.release_held_modifiers()?;
    stop.sleep(wait)?;
    let back = focus::wait(FOCUS_WAIT, interrupt, None, &mut |w| {
        w.target() == target && !w.elevated
    });
    match back {
        Waited::Done => {}
        Waited::TimedOut => return Err(TypingError::NoFocus),
        Waited::Interrupted => {
            return Err(stop.cause().unwrap_or(StopCause::Quit).into());
        }
    }
    let mut desk = System { keyboard, target };
    let result = script.play(&mut desk, stop);
    desk.keyboard.end_text();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A keyboard and a window that remember what they got.
    #[derive(Default)]
    struct Fake {
        typed: String,
        /// The window changes once so many characters were typed.
        leaves_after: Option<usize>,
        /// The stop key is pressed at that moment.
        stops_after: Option<(usize, Arc<Stop>)>,
        refuses_after: Option<usize>,
        missing: &'static str,
    }

    impl Desk for Fake {
        fn on_target(&mut self) -> bool {
            self.leaves_after
                .is_none_or(|n| self.typed.chars().count() < n)
        }

        fn can_type(&mut self, c: char) -> bool {
            !self.missing.contains(c)
        }

        fn char(&mut self, c: char) -> Result<(), InputError> {
            let count = self.typed.chars().count();
            if self.refuses_after.is_some_and(|n| count >= n) {
                return Err(InputError::Refused);
            }
            self.typed.push(c);
            if let Some((n, stop)) = &self.stops_after
                && count + 1 == *n
            {
                stop.stop(StopCause::StopKey);
            }
            Ok(())
        }
    }

    fn other(sequence: &str) -> Sequence {
        Sequence::from_field(Some(sequence))
    }

    fn play(
        steps: &[Step],
        user: &str,
        password: Option<&str>,
        mut desk: Fake,
        stop: &Stop,
    ) -> (String, Result<(), TypingError>) {
        let password = || password.map(SecretText::from);
        let script = Script {
            steps,
            user,
            password: &password,
            delay: Duration::ZERO,
        };
        let result = script.play(&mut desk, stop);
        (desk.typed, result)
    }

    /// `(sequence, identifier, password, Enter at the end, typed)`; `None`:
    /// the sequence is not supported, and nothing is typed.
    #[test]
    fn what_is_typed() {
        let default = || Sequence::Default;
        for (sequence, user, password, enter, expected) in [
            (default(), "moi", "s3cret", false, Some("moi\ts3cret")),
            (default(), "moi", "s3cret", true, Some("moi\ts3cret\n")),
            // Without an identifier: no `Tab` before the password.
            (default(), "", "s3cret", false, Some("s3cret")),
            (default(), "", "s3cret", true, Some("s3cret\n")),
            // Every character of any language, with its accents.
            (
                default(),
                "é@à.fr",
                " pâss €😀 ",
                false,
                Some("é@à.fr\t pâss €😀 "),
            ),
            (
                Sequence::PasswordOnly,
                "moi",
                "s3cret",
                false,
                Some("s3cret"),
            ),
            (
                Sequence::PasswordOnly,
                "moi",
                "s3cret",
                true,
                Some("s3cret\n"),
            ),
            (Sequence::TwoPages, "moi", "x", false, Some("moi\nx")),
            (Sequence::TwoPages, "moi", "x", true, Some("moi\nx\n")),
            // Written in KeePass: typed as it is.
            (
                other("{USERNAME}{TAB}{PASSWORD}"),
                "moi",
                "x",
                false,
                Some("moi\tx"),
            ),
            (
                other("{USERNAME}{TAB 2}{PASSWORD}{ENTER}"),
                "moi",
                "x",
                false,
                Some("moi\t\tx\n"),
            ),
            (
                other("{USERNAME}{TAB 2}{PASSWORD}"),
                "moi",
                "x",
                true,
                Some("moi\t\tx"),
            ),
            (other("{password}{enter}"), "moi", "x", false, Some("x\n")),
            (other("{TAB}{USERNAME}"), "moi", "x", false, Some("\tmoi")),
            // Not even the beginning of an unknown one.
            (
                other("{USERNAME}{TAB}{PASSWORD}{F5}"),
                "moi",
                "x",
                false,
                None,
            ),
            (
                other("{USERNAME}bonjour{PASSWORD}"),
                "moi",
                "x",
                false,
                None,
            ),
            (other("{DELAY 999999}{PASSWORD}"), "moi", "x", false, None),
            (other("{S:Autre}"), "moi", "x", false, None),
        ] {
            let steps = steps_of(&sequence, !user.is_empty(), enter);
            let typed = steps.map(|steps| {
                // Without the two seconds of `{DELAY 2000}`.
                let steps: Vec<Step> = steps
                    .into_iter()
                    .filter(|s| !matches!(s, Step::Wait(_)))
                    .collect();
                let (typed, result) =
                    play(&steps, user, Some(password), Fake::default(), &Stop::new());
                assert_eq!(result, Ok(()), "{sequence:?}");
                typed
            });
            assert_eq!(typed.as_deref(), expected, "{sequence:?} {enter}");
        }
    }

    /// Whatever goes wrong, the typing stops there: never one character
    /// more.
    #[test]
    fn what_stops_it() {
        let steps = steps_of(&Sequence::Default, true, false).expect("steps");
        let fake = Fake::default;
        let refused = Err(TypingError::Keys(InputError::Refused));
        let changed = Err(TypingError::WindowChanged);
        let character = Err(TypingError::Character);
        let leaves = |n| Fake {
            leaves_after: Some(n),
            ..fake()
        };
        let refuses = |n| Fake {
            refuses_after: Some(n),
            ..fake()
        };
        let missing = |missing| Fake { missing, ..fake() };
        for (name, desk, user, password, typed, expected) in [
            (
                "before the first",
                leaves(0),
                "moi",
                Some("abc"),
                "",
                changed,
            ),
            (
                "in the identifier",
                leaves(2),
                "moi",
                Some("abc"),
                "mo",
                changed,
            ),
            ("at the tab", leaves(3), "moi", Some("abc"), "moi", changed),
            (
                "before the password",
                leaves(4),
                "moi",
                Some("abc"),
                "moi\t",
                changed,
            ),
            (
                "in the password",
                leaves(6),
                "moi",
                Some("abc"),
                "moi\tab",
                changed,
            ),
            ("refused", refuses(1), "moi", Some("abc"), "m", refused),
            // Checked before anything is typed.
            (
                "missing in the password",
                missing("€"),
                "moi",
                Some("a€"),
                "",
                character,
            ),
            (
                "missing in the identifier",
                missing("€"),
                "m€",
                Some("a"),
                "",
                character,
            ),
            (
                "control character",
                fake(),
                "moi",
                Some("a\u{1b}"),
                "",
                character,
            ),
            ("line break", fake(), "moi\n", Some("a"), "", character),
            (
                "tab in the password",
                fake(),
                "moi",
                Some("a\tb"),
                "",
                character,
            ),
            (
                "account gone",
                fake(),
                "moi",
                None,
                "",
                Err(TypingError::Gone),
            ),
        ] {
            let got = play(&steps, user, password, desk, &Stop::new());
            assert_eq!(got, (typed.to_owned(), expected), "{name}");
        }
    }

    #[test]
    fn the_end_is_told_at_a_round_time() {
        for ms in [0, 1, 480, 481, 500, 1203] {
            let elapsed = Duration::from_millis(ms);
            let left = until_rounded(elapsed);
            assert!(left >= OWN_KEYS_DELAY, "{ms}");
            assert_eq!(
                (elapsed + left).as_millis() % ROUNDED.as_millis(),
                0,
                "{ms}"
            );
        }
    }

    #[test]
    fn the_stop_key_stops_it_at_once() {
        let steps = steps_of(&Sequence::Default, true, false).expect("steps");
        let stopped = Err(TypingError::Stopped(StopCause::StopKey));
        for (after, typed) in [(1, "m"), (4, "moi\t"), (6, "moi\tab")] {
            let stop = Stop::new();
            let desk = Fake {
                stops_after: Some((after, Arc::clone(&stop))),
                ..Fake::default()
            };
            let got = play(&steps, "moi", Some("abc"), desk, &stop);
            assert_eq!(got, (typed.to_owned(), stopped), "{after}");
        }
        // During the wait between two pages.
        let stop = Stop::new();
        let desk = Fake {
            stops_after: Some((4, Arc::clone(&stop))),
            ..Fake::default()
        };
        let steps = steps_of(&Sequence::TwoPages, true, false).expect("steps");
        let started = std::time::Instant::now();
        let got = play(&steps, "moi", Some("abc"), desk, &stop);
        assert_eq!(got, ("moi\n".to_owned(), stopped));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}

/// End to end on X11: a window receives the identifier and the password.
/// Needs an X server and no Wayland variable:
/// `env -u WAYLAND_DISPLAY cargo test -p flair-app typed_on_x11 -- --ignored`.
#[cfg(test)]
#[cfg(target_os = "linux")]
mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, PropMode, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;
    use xkeysym::Keysym;

    struct Form {
        conn: RustConnection,
        id: u32,
        root: u32,
    }

    impl Form {
        fn open() -> Self {
            let (conn, screen) = x11rb::connect(None).expect("X server");
            let root = conn.setup().roots[screen].root;
            let id = conn.generate_id().expect("id");
            conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                id,
                root,
                0,
                0,
                300,
                200,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new()
                    .override_redirect(1)
                    .event_mask(EventMask::KEY_PRESS),
            )
            .expect("window");
            conn.map_window(id).expect("map");
            conn.flush().expect("flush");
            Self { conn, id, root }
        }

        /// Takes the keyboard, as a window manager would give it.
        fn activate(&self) {
            let active = self
                .conn
                .intern_atom(false, b"_NET_ACTIVE_WINDOW")
                .expect("request")
                .reply()
                .expect("reply")
                .atom;
            self.conn
                .set_input_focus(InputFocus::PARENT, self.id, x11rb::CURRENT_TIME)
                .expect("focus")
                .check()
                .expect("focus");
            self.conn
                .change_property32(
                    PropMode::REPLACE,
                    self.root,
                    active,
                    AtomEnum::WINDOW,
                    &[self.id],
                )
                .expect("property")
                .check()
                .expect("property");
        }

        /// What was typed, `Tab` as `\t`, until nothing comes for a while or
        /// `at_most` characters came.
        fn received(&self, at_most: usize) -> String {
            let mut text = String::new();
            let mut last = Instant::now();
            while last.elapsed() < Duration::from_millis(600) && text.chars().count() < at_most {
                let Some(event) = self.conn.poll_for_event().expect("event") else {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                };
                let Event::KeyPress(e) = event else { continue };
                last = Instant::now();
                let map = self
                    .conn
                    .get_keyboard_mapping(e.detail, 1)
                    .expect("request")
                    .reply()
                    .expect("reply");
                let state = u16::from(e.state);
                let shift = usize::from(state & 1 != 0);
                let level3 = if state & (1 << 7) != 0 { 4 } else { 0 };
                let sym = map
                    .keysyms
                    .get(level3 + shift)
                    .copied()
                    .filter(|s| *s != 0)
                    .unwrap_or(map.keysyms[0]);
                let base = Keysym::new(map.keysyms[0]);
                if base == Keysym::Tab {
                    text.push('\t');
                } else if !base.is_modifier_key() && base.raw() != 0xfe03 {
                    text.extend(Keysym::new(sym).key_char());
                }
            }
            text
        }
    }

    fn type_account(
        target: Target,
        delay: u64,
    ) -> std::thread::JoinHandle<Result<(), TypingError>> {
        std::thread::spawn(move || {
            let steps = steps_of(&Sequence::Default, true, false).expect("steps");
            let script = Script {
                steps: &steps,
                user: "zoé@exemple.fr",
                password: &|| Some("Pâs$ é#{[€ — W^w".into()),
                delay: Duration::from_millis(delay),
            };
            let wait = Duration::from_millis(50);
            type_into(&script, target, wait, &Interrupt::new(), &Stop::new())
        })
    }

    /// One test: its two parts share the focus.
    #[test]
    #[ignore = "needs an X11 server"]
    fn an_account_is_typed_on_x11() {
        const ALL: &str = "zoé@exemple.fr\tPâs$ é#{[€ — W^w";
        flair_platform::clipboard::set_text("avant".into());
        let form = Form::open();
        form.activate();
        std::thread::sleep(Duration::from_millis(200));
        let target = focus::active().expect("active").target();
        let typing = type_account(target, 5);
        assert_eq!(form.received(usize::MAX), ALL);
        assert_eq!(typing.join().expect("thread"), Ok(()));
        // Nothing went through the clipboard.
        assert_eq!(flair_platform::clipboard::text().as_deref(), Some("avant"));

        // Another window comes to the front after a few characters.
        let other = Form::open();
        let typing = type_account(target, 30);
        let first = form.received(6);
        assert_eq!(first, "zoé@ex");
        other.activate();
        let rest = form.received(usize::MAX);
        assert!(rest.chars().count() <= 1, "went on");
        assert!(
            other.received(usize::MAX).chars().count() <= 1,
            "in the other"
        );
        assert_eq!(
            typing.join().expect("thread"),
            Err(TypingError::WindowChanged)
        );
    }
}
