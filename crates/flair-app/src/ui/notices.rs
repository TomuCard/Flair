//! Notices: the only way to tell a problem that may happen while Flair is
//! hidden.
//!
//! - Flair shown: a row at the top of the list;
//! - Flair hidden: the notice waits (a single one, the latest), and a system
//!   notification shows it at once when they are enabled and available.
//!
//! A notice is read once: by a click on the notification, or as a row the
//! next time Flair shows, which removes the notification.

use std::time::Duration;

use flair_core::ResultItem;
use flair_core::notice::{Notice, NoticeKind, NoticeTarget};
use iced::Task;

use super::{Flair, Message};
use crate::external::{self, External};

/// Id of the row of a notice.
const ROW_ID: &str = "notice:line";
/// Between hiding and the trial notification.
const TEST_DELAY: Duration = Duration::from_secs(1);

/// The notice waiting to be read, and the numbers given to notices.
pub(super) struct Waiting {
    next: u64,
    notice: Option<(u64, Notice)>,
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
        }
    }

    fn put(&mut self, notice: Notice) -> u64 {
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
            && self.args.is_none();
        if seen && let Some((_, notice)) = self.waiting.notice.take() {
            self.notice_line(&notice);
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
        };
        Task::batch([show, open])
    }

    /// The system did not show the notification number `n`: the notice keeps
    /// waiting. A trial is answered at once.
    pub(super) fn notice_unsent(&mut self, n: u64) -> Task<Message> {
        match &mut self.waiting.notice {
            Some((found, notice)) if *found == n && notice.kind == NoticeKind::Test => {
                notice.title = self.i18n.t("notice-test-unavailable");
                notice.body = Some(self.i18n.t("notice-test-unavailable-desc"));
                self.show()
            }
            _ => Task::none(),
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

    use super::super::tests::app;
    use super::*;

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
}
