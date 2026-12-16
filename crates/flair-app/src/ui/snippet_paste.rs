//! Pasting a snippet into the application used before Flair: the target is
//! noted when Flair shows, then the paste runs on its own thread
//! (`flair_platform::paste`). When nothing can be pasted there, snippets are
//! copied and their rows say so.

use std::sync::atomic::Ordering;
use std::time::Duration;

use flair_core::result::SnippetMode;
use flair_core::settings::config::SnippetAction;
use flair_platform::paste::{self, PasteError, Target};
use flair_providers::snippets::expand::Expanded;
use iced::Task;

use super::{Flair, Message, Which};
use crate::external::{self, External};

impl Flair {
    /// Notes the window having the focus, before Flair takes it.
    pub(super) fn note_paste_target(&mut self) {
        // UI tests never look at (nor type into) the user's windows.
        let Some(sources) = &self.sources else {
            return;
        };
        self.paste_target = paste::target();
        let can_paste = matches!(self.paste_target, Some(Target::Window(_)));
        sources.can_paste.store(can_paste, Ordering::Relaxed);
        tracing::debug!(
            can_paste,
            elevated = self.paste_target == Some(Target::Elevated),
            "paste target"
        );
    }

    /// `Enter` would have pasted, but the target runs as administrator: the
    /// copy is explained at the next show.
    pub(super) fn explains_copy(&self, which: Which) -> bool {
        which != Which::Secondary
            && self.paste_target == Some(Target::Elevated)
            && self.config.snippets.primary_action == SnippetAction::Paste
    }

    /// Pastes (or copies) an expanded snippet, then hides.
    pub(super) fn deliver_snippet(
        &mut self,
        expanded: Expanded,
        mode: SnippetMode,
    ) -> Task<Message> {
        let target = match (mode, self.paste_target) {
            (SnippetMode::Paste | SnippetMode::PastePlain, Some(Target::Window(w))) => Some(w),
            _ => None,
        };
        let Some(window) = target else {
            match expanded.html {
                Some(html) => flair_platform::clipboard::set_html(html, expanded.plain),
                None => flair_platform::clipboard::set_text(expanded.plain),
            }
            let explain = std::mem::take(&mut self.explain_copy);
            let task = self.hide();
            if explain {
                self.paste_notice("snippet-paste-elevated");
            }
            return task;
        };
        let config = &self.config.snippets;
        let job = paste::Job {
            left_presses: expanded.left_presses(),
            plain: expanded.plain,
            html: expanded.html,
            restore: config.restore_clipboard,
            delay: Duration::from_millis(u64::from(config.paste_delay)),
        };
        // While Flair is still in the foreground: Windows asks for it.
        paste::focus(&window);
        let task = self.hide();
        let spawned = std::thread::Builder::new()
            .name("paste".into())
            .spawn(move || {
                if let Err(e) = paste::paste(&window, job) {
                    external::send(External::PasteFailed(e));
                }
            });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "cannot start the paste thread");
        }
        task
    }

    /// The paste did not happen: said at the next show.
    pub(super) fn paste_failed(&mut self, error: PasteError) -> Task<Message> {
        tracing::warn!(%error, "snippet not pasted");
        self.paste_notice(match error {
            PasteError::Clipboard => "snippet-paste-clipboard",
            PasteError::NotFocused | PasteError::Keys => "snippet-paste-failed",
        });
        if self.visible {
            self.resize()
        } else {
            Task::none()
        }
    }

    fn paste_notice(&mut self, text: &str) {
        self.info_rows = vec![crate::commands::info(self.i18n.t(text), None)];
    }
}
