//! Pasting a snippet into the application used before Flair: the target is
//! noted when Flair shows, then the paste runs on its own thread
//! (`flair_platform::paste`). When nothing can be pasted there, snippets are
//! copied and their rows say so.

use std::sync::atomic::Ordering;
use std::time::Duration;

use flair_core::notice::{Notice, NoticeKind};
use flair_core::result::SnippetMode;
use flair_core::settings::config::SnippetAction;
use flair_platform::expansion::Typed;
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
        let window = flair_platform::focus::active().filter(|w| !w.is_flair);
        self.macro_target = window.as_ref().map(|w| w.target());
        let can_paste = matches!(self.paste_target, Some(Target::Window(_)));
        sources.can_paste.store(can_paste, Ordering::Relaxed);
        tracing::debug!(
            can_paste,
            elevated = self.paste_target == Some(Target::Elevated),
            "paste target"
        );
        self.note_window(window);
    }

    /// `Enter` would have pasted, but the target runs as administrator: the
    /// copy is explained by a notice.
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
            if !explain {
                return task;
            }
            let notice = self.snippet_notice(NoticeKind::SnippetElevated);
            return Task::batch([task, self.notify(notice)]);
        };
        self.paste_into(window, expanded, None)
    }

    /// Replaces a keyword typed in another application.
    pub(super) fn replace_keyword(&mut self, expanded: Expanded, typed: Typed) -> Task<Message> {
        self.paste_into(typed.window, expanded, Some(typed))
    }

    fn paste_into(
        &mut self,
        window: paste::Window,
        expanded: Expanded,
        typed: Option<Typed>,
    ) -> Task<Message> {
        let config = &self.config.snippets;
        // A keyword without arguments: the application still has the focus.
        let delay = if self.visible { config.paste_delay } else { 0 };
        let job = paste::Job {
            left_presses: expanded.left_presses(),
            plain: expanded.plain,
            html: expanded.html,
            restore: config.restore_clipboard,
            delay: Duration::from_millis(u64::from(delay)),
            typed,
        };
        if self.visible {
            // While Flair is still in the foreground: Windows asks for it.
            paste::focus(&window);
        }
        let task = self.hide();
        let spawned = std::thread::Builder::new()
            .name("paste".into())
            .spawn(move || {
                let keyword = job.typed.is_some();
                match paste::paste(&window, job) {
                    Ok(()) if keyword => crate::stats::count_expansion(),
                    Ok(()) => {}
                    // The text of the user is untouched: nothing to say.
                    Err(error) if keyword => tracing::info!(%error, "keyword not replaced"),
                    Err(e) => external::send(External::PasteFailed(e)),
                }
            });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "cannot start the paste thread");
        }
        task
    }

    /// The paste did not happen: said by a notice.
    pub(super) fn paste_failed(&mut self, error: PasteError) -> Task<Message> {
        tracing::warn!(%error, "snippet not pasted");
        let notice = self.snippet_notice(match error {
            PasteError::Clipboard => NoticeKind::ClipboardUnavailable,
            PasteError::NotFocused | PasteError::Keys | PasteError::TypedOn => {
                NoticeKind::SnippetNotPasted
            }
        });
        self.notify(notice)
    }

    /// Never the text nor the name of the snippet.
    pub(super) fn snippet_notice(&self, kind: NoticeKind) -> Notice {
        let (title, body) = match kind {
            NoticeKind::ClipboardUnavailable => ("notice-clipboard", "notice-clipboard-desc"),
            NoticeKind::SnippetElevated => ("notice-not-pasted", "notice-elevated-desc"),
            _ => ("notice-not-pasted", "notice-not-pasted-desc"),
        };
        Notice {
            kind,
            title: self.i18n.t(title),
            body: Some(self.i18n.t(body)),
            target: None,
        }
    }
}
