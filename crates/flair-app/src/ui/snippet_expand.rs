//! Keywords typed in other applications replaced by their snippet
//! (`snippets.expansion`): starts and stops the observation of the keyboard,
//! and uses the snippet of a keyword (`flair_platform::expansion`).

use std::sync::Arc;

use flair_core::result::SnippetMode;
use flair_core::snippets::keywords::Rules;
use flair_platform::expansion::{self, Settings, Typed};
use iced::Task;

use super::{Flair, Message};
use crate::external::{self, External};

impl Flair {
    /// Observes the keyboard only when the setting is on and a snippet has a
    /// keyword; call it after any change of either. The snippets are not
    /// read when the setting is off.
    pub(super) fn sync_expansion(&mut self) {
        let wanted = self.expansion_settings();
        if self.observer.as_ref().map(expansion::Observer::settings) == wanted.as_ref() {
            return;
        }
        // Stopped before another one starts.
        self.observer = None;
        self.observer = wanted.and_then(|settings| {
            expansion::start(
                settings,
                Arc::new(|typed| external::send(External::Keyword(typed))),
            )
        });
        crate::stats::set_expansion(self.observer.is_some());
    }

    fn expansion_settings(&self) -> Option<Settings> {
        let config = &self.config.snippets;
        // Never in UI tests nor development screenshots.
        if !config.expansion || !expansion::is_supported() || self.dev.screenshot.is_some() {
            return None;
        }
        let mut store = self.sources.as_ref()?.snippets.store()?;
        let keywords: Vec<(String, String)> = store
            .snippets()
            .iter()
            .filter_map(|s| Some((s.keyword.clone()?, s.id.clone())))
            .collect();
        (!keywords.is_empty()).then(|| Settings {
            rules: Rules {
                keywords,
                mode: config.expansion_mode,
                within_words: config.expand_within_words,
            },
            excluded: config.excluded_apps.clone(),
        })
    }

    /// A keyword was typed: its snippet replaces it, after the arguments
    /// screen when it has required ones.
    pub(super) fn keyword_typed(&mut self, typed: Typed) -> Task<Message> {
        if self.visible || self.observer.is_none() {
            return Task::none();
        }
        let id = typed.id.clone();
        let row = format!("{}{id}", flair_providers::snippets::ID_PREFIX);
        let used = self.use_snippet_for(&row, &id, SnippetMode::Paste, Some(typed));
        if self.args.is_some() {
            return Task::batch([self.show(), used]);
        }
        used
    }

    /// Advice of the editor: the first keyword typed while the expansion is
    /// off.
    pub(super) fn expansion_hint(&self) -> Option<String> {
        if self.config.snippets.expansion || !expansion::is_supported() {
            return None;
        }
        let first = !self
            .snippets
            .store()?
            .snippets()
            .iter()
            .any(|s| s.keyword.is_some());
        first.then(|| {
            let words = |id: &str| self.words.argument_shown(id).unwrap_or(id).to_owned();
            let command = format!(
                "> {} {} {}",
                self.words.shown("snippets").unwrap_or("snippets"),
                words("expansion"),
                words("on")
            );
            self.i18n
                .t_args("snippet-expansion-hint", &[("command", &command)])
        })
    }
}
