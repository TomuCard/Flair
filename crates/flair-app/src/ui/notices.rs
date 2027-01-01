//! Notices: the only way to tell a problem that may happen while Flair is
//! hidden.
//!
//! - Flair shown: a row at the top of the list;
//! - Flair hidden: the notice waits (a single one, the latest), and a system
//!   notification shows it at once when they are enabled and available.
//!
//! A notice is read once: by a click on the notification, or as a row the
//! next time Flair shows, which removes the notification.

use std::path::PathBuf;
use std::time::Duration;

use flair_core::ResultItem;
use flair_core::i18n::I18n;
use flair_core::notice::{Notice, NoticeKind, NoticeTarget};
use flair_core::settings::ConfigIssue;
use flair_platform::hotkey::HotkeyError;
use iced::Task;

use super::{Flair, Message};
use crate::external::{self, External};
use crate::updater::RolledBack;

/// A theme or a language file ignored because of an error.
#[derive(Debug, Clone)]
pub struct BrokenFile {
    /// Message naming the file.
    message: &'static str,
    file: PathBuf,
    error: String,
}

/// Reads the themes again (the valid ones are kept by `themes`) and checks
/// the language files.
pub fn broken_files(paths: &flair_platform::paths::Paths) -> Vec<BrokenFile> {
    let named = |message: &'static str| {
        move |(file, error): (PathBuf, String)| BrokenFile {
            message,
            file,
            error,
        }
    };
    let themes = crate::themes::reload(&paths.themes_dir());
    let (_, lexicons) = flair_core::lexicon::load_dir(&paths.lexicon_dir());
    let mut broken: Vec<BrokenFile> = themes.into_iter().map(named("theme-invalid")).collect();
    broken.extend(lexicons.into_iter().map(named("lexicon-invalid")));
    broken
}

/// A configuration problem: its row, and one line for the notification.
pub(super) struct Problem {
    pub row: ResultItem,
    pub summary: String,
}

pub(super) fn problems(i18n: &I18n, issues: &[ConfigIssue], broken: &[BrokenFile]) -> Vec<Problem> {
    let mut out: Vec<Problem> = super::notices_for(i18n, issues)
        .into_iter()
        .zip(issues)
        .map(|(row, issue)| Problem {
            summary: match issue {
                ConfigIssue::Syntax {
                    line: Some(line),
                    message,
                } => i18n.t_args(
                    "notice-config-line",
                    &[("line", &line.to_string()), ("error", message)],
                ),
                _ => i18n.t_args(
                    "notice-config",
                    &[("detail", row.subtitle.as_deref().unwrap_or_default())],
                ),
            },
            row,
        })
        .collect();
    out.extend(broken.iter().map(|b| {
        let name = b
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = i18n.t_args(b.message, &[("file", &name)]);
        Problem {
            row: crate::commands::info(title.clone(), Some(b.error.clone())),
            summary: title,
        }
    }));
    out
}

/// Id of the row of a notice.
const ROW_ID: &str = "notice:line";
/// Between hiding and the trial notification.
const TEST_DELAY: Duration = Duration::from_secs(1);

/// The notice waiting to be read, and the numbers given to notices.
pub(super) struct Waiting {
    next: u64,
    pub(super) notice: Option<(u64, Notice)>,
    /// The notice of a hidden startup: the window shows if it is not sent.
    startup: Option<u64>,
}

impl Waiting {
    /// Numbers start from the time: a notification left by a previous run of
    /// Flair never has the number of a new notice.
    pub(super) fn new() -> Self {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            next: u64::try_from(now.as_millis()).unwrap_or_default(),
            notice: None,
            startup: None,
        }
    }

    /// A number for a notice sent and not kept.
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    pub(super) fn put(&mut self, notice: Notice) -> u64 {
        self.next += 1;
        self.notice = Some((self.next, notice));
        self.next
    }

    fn is(&self, n: u64) -> bool {
        self.notice.as_ref().is_some_and(|(found, _)| *found == n)
    }
}

impl Flair {
    /// Tells `notice`: as a row when Flair is shown, otherwise at once with a
    /// notification, and at the next show.
    pub(super) fn notify(&mut self, notice: Notice) -> Task<Message> {
        if self.visible {
            self.notice_line(&notice);
            return self.resize();
        }
        if notice.kind.is_passing() {
            if self.config.notifications.enabled {
                let n = self.waiting.number();
                self.services.notifier.send(&notice, n);
            }
            return Task::none();
        }
        let n = self.waiting.put(notice);
        if self.config.notifications.enabled
            && let Some((_, notice)) = &self.waiting.notice
        {
            self.services.notifier.send(notice, n);
        }
        Task::none()
    }

    /// The row of a notice, first in the list, replacing the previous one.
    fn notice_line(&mut self, notice: &Notice) {
        self.info_rows.retain(|row| row.id != ROW_ID);
        let row = ResultItem {
            id: ROW_ID.into(),
            ..crate::commands::info(notice.title.clone(), notice.body.clone())
        };
        self.info_rows.insert(0, row);
    }

    /// Moves the waiting notice to its row, once that row can be seen: not
    /// under a query kept, a screen or the editor, where it would be lost.
    pub(super) fn read_notice(&mut self) {
        let seen = self.visible
            && self.input.trim().is_empty()
            && self.screen_rows.is_empty()
            && self.editor.is_none()
            && self.args.is_none()
            && !self.vault_covers();
        if seen && let Some((_, notice)) = self.waiting.notice.take() {
            // A lasting problem already has its row.
            if !notice.kind.is_lasting() {
                self.notice_line(&notice);
            }
            self.services.notifier.withdraw();
        }
    }

    /// Click on the notification number `n`. An older one than the notice
    /// waiting only shows Flair.
    pub(super) fn notice_clicked(&mut self, n: u64) -> Task<Message> {
        // The editor keeps its draft, and the notice waits for it to close.
        if !self.waiting.is(n) || self.editor.is_some() {
            return self.show();
        }
        let target = self
            .waiting
            .notice
            .as_ref()
            .and_then(|(_, notice)| notice.target.clone());
        // On an empty field: nothing hides what the notice is about.
        self.input.clear();
        self.results.clear();
        self.screen = None;
        self.screen_rows.clear();
        let Some(target) = target else {
            return self.show();
        };
        self.waiting.notice = None;
        let show = self.show();
        let open = match target {
            NoticeTarget::Query(query) => self.fill(query),
            NoticeTarget::ConfigIssues => {
                self.info_rows.clear();
                self.resize()
            }
            // Its editor, on the line; a draft being edited is kept.
            NoticeTarget::Macro { .. } if self.editor.is_some() => self.resize(),
            NoticeTarget::Macro { id, line } => self.edit_macro_at(&id, line),
        };
        Task::batch([show, open])
    }

    /// The system did not show the notification number `n`: the notice keeps
    /// waiting. A trial is answered at once, and a problem at startup opens
    /// the window.
    pub(super) fn notice_unsent(&mut self, n: u64) -> Task<Message> {
        if self.waiting.startup == Some(n) && self.waiting.is(n) {
            return self.show();
        }
        match &mut self.waiting.notice {
            Some((found, notice)) if *found == n && notice.kind == NoticeKind::Test => {
                notice.title = self.i18n.t("notice-test-unavailable");
                notice.body = Some(self.i18n.t("notice-test-unavailable-desc"));
                self.show()
            }
            _ => Task::none(),
        }
    }

    /// A problem found while starting: told by a notification when Flair
    /// starts hidden (`asked`: the window was asked for). Returns true when
    /// the window must show instead. A single notice: first what is told only
    /// once, then what prevents opening Flair.
    pub(super) fn startup_notice(&mut self, asked: bool, rolled_back: Option<&RolledBack>) -> bool {
        let notice = rolled_back
            .map(|rolled| self.rolled_back_notice(rolled))
            .or_else(|| self.hotkey_alert())
            .or_else(|| self.config_notice(&self.problems));
        let Some(notice) = notice else {
            return false;
        };
        if asked || !self.config.notifications.enabled {
            if !notice.kind.is_lasting() {
                self.notice_line(&notice);
            }
            return true;
        }
        let _ = self.notify(notice);
        self.waiting.startup = self.waiting.notice.as_ref().map(|(n, _)| *n);
        false
    }

    fn rolled_back_notice(&self, rolled: &RolledBack) -> Notice {
        Notice {
            kind: NoticeKind::UpdateRolledBack,
            title: self.i18n.t("notice-rolled-back"),
            body: Some(self.i18n.t_args(
                "notice-rolled-back-desc",
                &[("from", &rolled.from), ("to", &rolled.to)],
            )),
            target: None,
        }
    }

    /// The global shortcut could not be registered.
    fn hotkey_alert(&self) -> Option<Notice> {
        let body = match self.services.hotkey_error.as_ref()? {
            HotkeyError::Taken(_) => "notice-hotkey-taken",
            HotkeyError::DesktopConflict { .. } => "notice-hotkey-desktop",
            HotkeyError::Failed(..) => "notice-hotkey-failed",
            HotkeyError::Unsupported => return None,
        };
        let command = self.words.shown("hotkey").unwrap_or("config hotkey");
        Some(Notice {
            kind: NoticeKind::HotkeyUnavailable,
            title: self
                .i18n
                .t_args("notice-hotkey", &[("hotkey", &self.config.hotkey)]),
            body: Some(self.i18n.t(body)),
            target: Some(NoticeTarget::Query(format!("> {command} "))),
        })
    }

    /// The first problem, and how many more.
    fn config_notice(&self, problems: &[String]) -> Option<Notice> {
        let (first, others) = problems.split_first()?;
        let body = if others.is_empty() {
            first.clone()
        } else {
            self.i18n.t_args(
                "notice-config-more",
                &[("first", first), ("count", &others.len().to_string())],
            )
        };
        Some(Notice {
            kind: NoticeKind::ConfigInvalid,
            title: self.i18n.t("config-error-title"),
            body: Some(body),
            target: Some(NoticeTarget::ConfigIssues),
        })
    }

    /// The configuration was read again. Its problems are told once, when
    /// they appear; fixed, their alert has no reason to stay.
    pub(super) fn config_problems(&mut self, problems: Vec<String>) {
        let old = std::mem::replace(&mut self.problems, problems);
        if self.problems.is_empty() {
            let alert = matches!(
                &self.waiting.notice,
                Some((_, notice)) if notice.kind == NoticeKind::ConfigInvalid
            );
            if alert {
                self.waiting.notice = None;
                self.services.notifier.withdraw();
            }
            return;
        }
        let new = self.problems.iter().any(|p| !old.contains(p));
        if new
            && !self.visible
            && let Some(notice) = self.config_notice(&self.problems)
        {
            let _ = self.notify(notice);
        }
    }

    /// `> notifications test`: hides, then sends a trial notice.
    pub(super) fn test_notice(&mut self) -> Task<Message> {
        if !self.config.notifications.enabled {
            return self.say(self.i18n.t("notice-test-disabled"));
        }
        let spawned = std::thread::Builder::new()
            .name("notice-test".into())
            .spawn(|| {
                std::thread::sleep(TEST_DELAY);
                external::send(External::NoticeTest);
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "cannot schedule the trial notification");
        }
        self.hide()
    }

    pub(super) fn trial_notice(&self) -> Notice {
        Notice {
            kind: NoticeKind::Test,
            title: self.i18n.t("notice-test"),
            body: Some(self.i18n.t("notice-test-desc")),
            target: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use flair_platform::notify::Notifier;

    use super::super::tests::{app, init};
    use super::*;
    use crate::services::Services;

    #[derive(Debug, PartialEq)]
    enum Call {
        Send(u64, String),
        Withdraw,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Vec<Call>>>);

    impl Notifier for Fake {
        fn send(&self, notice: &Notice, n: u64) {
            let call = Call::Send(n, notice.title.clone());
            self.0.lock().expect("lock").push(call);
        }

        fn withdraw(&self) {
            self.0.lock().expect("lock").push(Call::Withdraw);
        }
    }

    impl Fake {
        fn calls(&self) -> Vec<Call> {
            std::mem::take(&mut *self.0.lock().expect("lock"))
        }

        /// The number of the only notification sent.
        fn sent(&self) -> u64 {
            match self.calls()[..] {
                [Call::Send(n, _)] => n,
                ref other => panic!("{other:?}"),
            }
        }
    }

    fn hidden() -> (Flair, Fake) {
        let mut app = app();
        let fake = Fake::default();
        app.services.notifier = Box::new(fake.clone());
        let _ = app.update(Message::CloseRequested);
        assert!(!app.visible);
        (app, fake)
    }

    fn notice(title: &str, target: Option<NoticeTarget>) -> Notice {
        Notice {
            kind: NoticeKind::Test,
            title: title.into(),
            body: None,
            target,
        }
    }

    fn external(app: &mut Flair, event: External) {
        let _ = app.update(Message::External(event));
    }

    fn titles(app: &Flair) -> Vec<&str> {
        app.rows().iter().map(|r| r.title.as_str()).collect()
    }

    #[test]
    fn shown_a_notice_is_a_row() {
        let (mut app, fake) = hidden();
        external(&mut app, External::Show);
        let _ = app.notify(notice("one", None));
        let _ = app.notify(notice("two", None));
        assert_eq!(titles(&app), ["two"]);
        assert_eq!(fake.calls(), []);
        assert!(app.waiting.notice.is_none());
    }

    #[test]
    fn hidden_a_notice_is_sent_and_read_once() {
        let (mut app, fake) = hidden();
        let _ = app.notify(notice("one", None));
        let first = fake.sent();
        let _ = app.notify(notice("two", None));
        assert_eq!(fake.sent(), first + 1);
        assert!(!app.visible);

        external(&mut app, External::Show);
        assert_eq!(titles(&app), ["two"]);
        assert_eq!(fake.calls(), [Call::Withdraw]);
        let _ = app.update(Message::CloseRequested);
        external(&mut app, External::Show);
        assert!(app.rows().is_empty(), "read once");
        assert_eq!(fake.calls(), []);
    }

    #[test]
    fn a_click_opens_the_target() {
        let (mut app, fake) = hidden();
        let target = NoticeTarget::Query("> raccourci ".into());
        let _ = app.notify(notice("one", Some(target)));
        external(&mut app, External::NoticeClicked(fake.sent()));
        assert!(app.visible);
        assert_eq!(app.input, "> raccourci ");
        assert!(app.waiting.notice.is_none());

        // The configuration errors, over a query kept.
        let _ = app.update(Message::CloseRequested);
        app.config.keep_last_query = true;
        app.input = "firefox".into();
        app.notices = vec![crate::commands::info("an error".into(), None)];
        let _ = app.notify(notice("two", Some(NoticeTarget::ConfigIssues)));
        external(&mut app, External::NoticeClicked(fake.sent()));
        assert_eq!(titles(&app), ["an error"]);

        // Without a target: the notice itself.
        let _ = app.update(Message::CloseRequested);
        let _ = app.notify(notice("three", None));
        external(&mut app, External::NoticeClicked(fake.sent()));
        assert_eq!(titles(&app), ["three"]);
    }

    #[test]
    fn a_click_on_an_old_notification_only_shows_flair() {
        let (mut app, fake) = hidden();
        let target = NoticeTarget::Query("> raccourci ".into());
        let _ = app.notify(notice("old", Some(target)));
        let old = fake.sent();
        let _ = app.notify(notice("new", None));
        external(&mut app, External::NoticeClicked(old));
        assert!(app.visible);
        assert_eq!(app.input, "");
        assert_eq!(titles(&app), ["new"]);
    }

    #[test]
    fn disabled_or_unavailable_the_notice_waits() {
        let (mut app, fake) = hidden();
        let _ = app.notify(Notice {
            title: "refused".into(),
            ..app.trial_notice()
        });
        // A trial the system refuses is answered at once.
        external(&mut app, External::NoticeUnsent(fake.sent()));
        assert!(app.visible);
        assert_eq!(titles(&app), [app.i18n.t("notice-test-unavailable")]);

        let _ = app.update(Message::CloseRequested);
        let _ = fake.calls();
        app.config.notifications.enabled = false;
        let _ = app.notify(notice("kept", None));
        assert_eq!(fake.calls(), []);
        external(&mut app, External::Show);
        assert_eq!(titles(&app), ["kept"]);
    }

    #[test]
    fn a_notice_waits_for_an_empty_field() {
        let (mut app, fake) = hidden();
        app.config.keep_last_query = true;
        app.input = "firefox".into();
        let _ = app.notify(notice("one", None));
        let _ = fake.calls();
        external(&mut app, External::Show);
        assert!(app.waiting.notice.is_some(), "hidden by the query kept");
        assert_eq!(fake.calls(), []);
        let _ = app.update(Message::InputChanged(String::new()));
        assert_eq!(titles(&app), ["one"]);
        assert_eq!(fake.calls(), [Call::Withdraw]);
    }

    #[test]
    fn the_trial_hides_flair_or_says_it_is_disabled() {
        let (mut app, fake) = hidden();
        external(&mut app, External::Show);
        app.config.notifications.enabled = false;
        let _ = app.run_command("notifications:test");
        assert!(app.visible);
        assert_eq!(titles(&app), [app.i18n.t("notice-test-disabled")]);
        app.config.notifications.enabled = true;
        let _ = app.run_command("notifications:test");
        assert!(!app.visible);
        external(&mut app, External::NoticeTest);
        assert_eq!(fake.calls().len(), 1);
    }

    /// Flair started hidden, with a fake notifier.
    fn start(change: impl FnOnce(&mut super::super::Init, &mut Services)) -> (Flair, Fake) {
        let mut init = init();
        init.start_visible = false;
        let fake = Fake::default();
        let mut services = Services::none();
        services.notifier = Box::new(fake.clone());
        change(&mut init, &mut services);
        (Flair::new(init, services).0, fake)
    }

    fn taken(_: &mut super::super::Init, services: &mut Services) {
        services.hotkey_error = Some(HotkeyError::Taken("Alt+Space".into()));
    }

    #[test]
    fn a_taken_shortcut_is_notified_when_starting_hidden() {
        let (mut app, fake) = start(taken);
        assert!(!app.visible);
        let n = fake.sent();
        external(&mut app, External::NoticeClicked(n));
        assert!(app.visible);
        assert_eq!(app.input, "> raccourci ");

        // Opened otherwise: its lasting row, not a second one.
        let (mut app, fake) = start(taken);
        let _ = fake.sent();
        external(&mut app, External::Show);
        assert_eq!(titles(&app), ["Raccourci Alt+Space indisponible"]);
        assert_eq!(fake.calls(), [Call::Withdraw]);

        // Not shown by the system, or turned off: the window, as before.
        let (mut app, fake) = start(taken);
        external(&mut app, External::NoticeUnsent(fake.sent()));
        assert!(app.visible);
        let (app, fake) = start(|init, services| {
            taken(init, services);
            init.config.notifications.enabled = false;
        });
        assert!(app.visible);
        assert_eq!(fake.calls(), []);

        // The window was asked for (`> redémarrer flair`).
        let (app, fake) = start(|init, services| {
            taken(init, services);
            init.start_visible = true;
        });
        assert!(app.visible);
        assert_eq!(fake.calls(), []);

        // Nothing to say: hidden, nothing sent.
        let (app, fake) = start(|_, _| {});
        assert!(!app.visible);
        assert_eq!(fake.calls(), []);
    }

    #[test]
    fn an_update_undone_is_told_once() {
        let rolled = |init: &mut super::super::Init, _: &mut Services| {
            init.rolled_back = Some(RolledBack {
                from: "1.3.0".into(),
                to: "1.2.0".into(),
            });
        };
        let (mut app, fake) = start(rolled);
        assert!(!app.visible);
        external(&mut app, External::NoticeClicked(fake.sent()));
        assert_eq!(titles(&app), ["Mise à jour annulée"]);
        assert_eq!(
            app.rows()[0].subtitle.as_deref(),
            Some("La version 1.3.0 ne démarrait pas : Flair est revenu à la 1.2.0.")
        );
        let (app, fake) = start(|init, services| {
            rolled(init, services);
            init.start_visible = true;
        });
        assert_eq!(titles(&app), ["Mise à jour annulée"]);
        assert_eq!(fake.calls(), []);
    }

    #[test]
    fn configuration_problems_are_notified_when_they_appear() {
        let issues = [
            ConfigIssue::Syntax {
                line: Some(12),
                message: "expected `=`".into(),
            },
            ConfigIssue::UnknownKey("foo".into()),
        ];
        let (mut app, fake) = start(|init, _| init.issues = issues.to_vec());
        assert!(!app.visible);
        let body = |app: &Flair| {
            let (_, notice) = app.waiting.notice.as_ref().expect("waiting");
            notice.body.clone().expect("body")
        };
        assert_eq!(
            body(&app),
            "config.toml, ligne 12 : expected `=` (+ 1 autre)"
        );
        let _ = fake.calls();

        // Read again: the same problems, then a new one, then none.
        let same = app.problems.clone();
        app.config_problems(same.clone());
        assert_eq!(fake.calls(), []);
        app.config_problems(vec![same[1].clone(), "Thème ignoré : a.toml".into()]);
        assert_eq!(fake.calls().len(), 1);
        assert!(body(&app).starts_with("config.toml : réglage inconnu : foo"));
        app.config_problems(vec![]);
        assert_eq!(fake.calls(), [Call::Withdraw]);
        assert!(app.waiting.notice.is_none());

        // While Flair is shown: only the rows.
        external(&mut app, External::Show);
        app.config_problems(same);
        assert_eq!(fake.calls(), []);
    }

    #[test]
    fn a_snippet_copied_instead_is_notified_without_its_text() {
        const SECRET: &str = "s3cret-snippet";
        let (mut app, fake) = hidden();
        external(&mut app, External::Show);
        app.explain_copy = true;
        let expanded = flair_providers::snippets::expand::Expanded {
            plain: SECRET.into(),
            ..Default::default()
        };
        let _ = app.deliver_snippet(expanded, flair_core::result::SnippetMode::Copy);
        assert!(!app.visible);
        let _ = fake.sent();
        let (_, notice) = app.waiting.notice.as_ref().expect("waiting");
        assert_eq!(notice.kind, NoticeKind::SnippetElevated);
        assert!(!format!("{notice:?}").contains(SECRET));
    }

    #[test]
    fn every_event_has_its_texts_in_both_languages() {
        use flair_core::i18n::Lang;
        use flair_platform::paste::PasteError;
        for lang in [Lang::Fr, Lang::En] {
            let (mut app, _) = hidden();
            app.i18n = Arc::new(I18n::new(lang));
            let mut notices = Vec::new();
            for (error, kind) in [
                (PasteError::NotFocused, NoticeKind::SnippetNotPasted),
                (PasteError::Keys, NoticeKind::SnippetNotPasted),
                (PasteError::TypedOn, NoticeKind::SnippetNotPasted),
                (PasteError::Clipboard, NoticeKind::ClipboardUnavailable),
            ] {
                let _ = app.paste_failed(error);
                let (_, notice) = app.waiting.notice.take().expect("waiting");
                assert_eq!(notice.kind, kind);
                notices.push(notice);
            }
            notices.push(app.snippet_notice(NoticeKind::SnippetElevated));
            for error in [
                HotkeyError::Taken("Alt+Space".into()),
                HotkeyError::Failed("Alt+Space".into(), "reason".into()),
                HotkeyError::DesktopConflict {
                    hotkey: "Alt+Space".into(),
                    owner: "menu".into(),
                },
            ] {
                app.services.hotkey_error = Some(error);
                notices.push(app.hotkey_alert().expect("notice"));
            }
            app.services.hotkey_error = Some(HotkeyError::Unsupported);
            assert_eq!(app.hotkey_alert(), None);
            notices.push(app.config_notice(&["one".into()]).expect("notice"));
            notices.push(app.rolled_back_notice(&RolledBack {
                from: "2".into(),
                to: "1".into(),
            }));
            notices.push(app.trial_notice());
            for notice in notices {
                for text in [Some(&notice.title), notice.body.as_ref()] {
                    let text = text.expect("text");
                    assert!(!text.is_empty() && !text.contains("notice-"), "{text}");
                }
            }
        }
    }
}
