//! `Enter` on a macro. Macros are not run yet: what is wrong in the script
//! is shown, or else what it would ask.

use flair_core::macros::check::{ArgumentKey, Checker};
use flair_providers::macros;
use iced::Task;

use super::{Flair, Message};
use crate::commands::info;
use crate::sources::flair_combo;

impl Flair {
    pub(super) fn run_macro(&mut self, id: &str) -> Task<Message> {
        let script = self
            .macros
            .store()
            .and_then(|mut store| store.get(id).map(|m| m.script.clone()));
        let Some(script) = script else {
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
        let mut rows = Vec::new();
        if report.errors.is_empty() {
            let names: Vec<&str> = report
                .arguments
                .iter()
                .map(|a| match &a.key {
                    ArgumentKey::Named(name) => name.as_str(),
                    ArgumentKey::Unnamed { snippet, .. } => snippet.as_str(),
                })
                .collect();
            let asked = if names.is_empty() {
                self.i18n.t("macro-valid")
            } else {
                self.i18n.t_args(
                    "macro-arguments",
                    &[
                        ("count", &names.len().to_string()),
                        ("names", &names.join(", ")),
                    ],
                )
            };
            rows.push(info(self.i18n.t("macro-not-yet"), Some(asked)));
        }
        rows.extend(
            report
                .errors
                .iter()
                .chain(&report.warnings)
                .map(|p| info(p.line_message(&self.i18n), None)),
        );
        self.message(rows)
    }
}
