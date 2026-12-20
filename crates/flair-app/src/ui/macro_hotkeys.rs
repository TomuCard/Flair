//! Global shortcuts of the macros (`PROMPT-MACRO.md` section 6.8): kept
//! registered with the system as long as their macro has one, and played in
//! the active window when pressed.
//!
//! `macros.json` is read at startup only when it holds a shortcut: the one
//! exception to reading it at the first use.
//!
//! Privacy: ids and counts in the logs, never names nor shortcuts.

use std::collections::HashMap;
use std::sync::Arc;

use flair_core::notice::{Notice, NoticeKind, NoticeTarget};
use flair_core::settings::Hotkey;
use flair_platform::hotkey::{HotkeyError, HotkeySet};
use iced::Task;

use super::{Flair, Message};
use crate::external::{self, External};

/// The shortcuts of the macros, as registered.
#[derive(Default)]
pub struct MacroHotkeys {
    pub(super) set: HotkeySet,
    /// What was asked for each macro, registered or not.
    pub(super) asked: HashMap<String, Hotkey>,
    /// The name each was registered with (Wayland shows it).
    names: HashMap<String, String>,
    /// Refused by the system.
    refused: HashMap<String, HotkeyError>,
}

impl MacroHotkeys {
    /// The shortcut of a macro, when it is registered.
    pub fn registered(&self, id: &str) -> Option<&Hotkey> {
        self.set
            .ids()
            .iter()
            .any(|i| i == id)
            .then(|| self.asked.get(id))
            .flatten()
    }

    /// Registers what changed: `wanted` is every macro with a shortcut.
    /// Answers the macros newly refused.
    fn sync(&mut self, wanted: &[(String, Hotkey, String)]) -> Vec<(String, HotkeyError)> {
        let gone: Vec<String> = self
            .asked
            .keys()
            .filter(|id| !wanted.iter().any(|(w, ..)| w == *id))
            .cloned()
            .collect();
        for id in gone {
            self.set.remove(&id);
            self.asked.remove(&id);
            self.names.remove(&id);
            self.refused.remove(&id);
        }
        let mut refused = Vec::new();
        for (id, hotkey, name) in wanted {
            if self.asked.get(id) == Some(hotkey) && self.names.get(id) == Some(name) {
                continue;
            }
            self.set.remove(id);
            self.asked.insert(id.clone(), hotkey.clone());
            self.names.insert(id.clone(), name.clone());
            let pressed = id.clone();
            let added = self.set.add(
                id,
                hotkey,
                name,
                Arc::new(move || external::send(External::MacroHotkey(pressed.clone()))),
            );
            match added {
                Ok(()) => {
                    self.refused.remove(id);
                }
                // A Wayland desktop without the portal nor GNOME.
                Err(HotkeyError::Unsupported) => {
                    self.refused.remove(id);
                }
                Err(e) => {
                    tracing::warn!(%id, error = kind(&e), "macro shortcut refused");
                    self.refused.insert(id.clone(), e.clone());
                    refused.push((id.clone(), e));
                }
            }
        }
        self.set.commit();
        refused
    }

    /// Whether the system gives `hotkey` to the macro `id`: kept when it
    /// already has it, else asked for a moment (GNOME's shortcuts read on
    /// Wayland; the portal's desktop asks the user itself).
    pub(in crate::ui) fn probe(&self, id: &str, hotkey: &Hotkey) -> Result<(), HotkeyError> {
        if self.registered(id) == Some(hotkey) {
            return Ok(());
        }
        match HotkeySet::check(id, hotkey) {
            Ok(()) | Err(HotkeyError::Unsupported) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn refused_ids(&self) -> Vec<String> {
        self.refused.keys().cloned().collect()
    }
}

/// The kind of a refusal, for the logs (the error quotes the shortcut).
pub(in crate::ui) fn kind(e: &HotkeyError) -> &'static str {
    match e {
        HotkeyError::Unsupported => "unsupported",
        HotkeyError::Taken(_) => "taken",
        HotkeyError::DesktopConflict { .. } => "desktop conflict",
        HotkeyError::Failed(..) => "failed",
    }
}

/// Whether the file of the macros holds a shortcut, without reading the
/// macros themselves.
fn file_has_hotkey(file: Option<&std::path::Path>) -> bool {
    file.and_then(|f| std::fs::read_to_string(f).ok())
        .is_some_and(|text| text.contains("\"hotkey\""))
}

impl Flair {
    /// Registers the shortcuts of the macros after a change: at startup, after
    /// a deletion, `> undo`, an import or a reload.
    pub(super) fn sync_macro_hotkeys(&mut self) -> Task<Message> {
        // Never in UI tests nor development screenshots.
        if self.sources.is_none() || self.dev.screenshot.is_some() {
            return Task::none();
        }
        let wanted = self.wanted_macro_hotkeys();
        let refused = self.macro_hotkeys.sync(&wanted);
        let registered = self.macro_hotkeys.set.len();
        crate::stats::set_macro_hotkeys(registered);
        self.macros
            .set_unavailable_hotkeys(self.macro_hotkeys.refused_ids());
        if !wanted.is_empty() {
            tracing::info!(
                registered,
                refused = self.macro_hotkeys.refused.len(),
                "macro shortcuts"
            );
        }
        match self.hotkey_refused_notice(&refused) {
            Some(notice) => self.notify(notice),
            None => Task::none(),
        }
    }

    /// Every macro with a shortcut; the file is read only if it holds one.
    fn wanted_macro_hotkeys(&self) -> Vec<(String, Hotkey, String)> {
        let Some(mut store) = self.macros.store() else {
            return Vec::new();
        };
        if !store.is_loaded() && !file_has_hotkey(store.file()) {
            return Vec::new();
        }
        // Flair's own shortcut wins: the macro keeps it, unregistered.
        let flair = Hotkey::parse(&self.config.hotkey).ok();
        store
            .items()
            .iter()
            .filter_map(|m| Some((m.id.clone(), m.hotkey.clone()?, m.name.clone())))
            .filter(|(_, h, _)| Some(h) != flair.as_ref())
            .collect()
    }

    /// « Raccourci Ctrl+Alt+T indisponible ».
    pub(super) fn hotkey_refused_notice(
        &self,
        refused: &[(String, HotkeyError)],
    ) -> Option<Notice> {
        let (id, _) = refused.first()?;
        let mut store = self.macros.store()?;
        let name_of = |store: &mut flair_core::macros::store::MacroStore, id: &str| {
            store.get(id).map(|m| m.name.clone()).unwrap_or_default()
        };
        if let [(id, _)] = refused {
            let hotkey = self
                .macro_hotkeys
                .asked
                .get(id)
                .map(ToString::to_string)
                .unwrap_or_default();
            return Some(Notice {
                kind: NoticeKind::MacroHotkeyUnavailable,
                title: self
                    .i18n
                    .t_args("macro-hotkey-unavailable", &[("hotkey", &hotkey)]),
                body: Some(self.i18n.t_args(
                    "macro-hotkey-unavailable-desc",
                    &[("name", &name_of(&mut store, id))],
                )),
                target: Some(NoticeTarget::Macro {
                    id: id.clone(),
                    line: None,
                }),
            });
        }
        let names: Vec<String> = refused
            .iter()
            .map(|(id, _)| format!("« {} »", name_of(&mut store, id)))
            .collect();
        Some(Notice {
            kind: NoticeKind::MacroHotkeyUnavailable,
            title: self.i18n.t_args(
                "macro-hotkeys-unavailable",
                &[("count", &refused.len().to_string())],
            ),
            body: Some(self.i18n.t_args(
                "macro-hotkeys-unavailable-desc",
                &[("names", &names.join(", "))],
            )),
            target: Some(NoticeTarget::Macro {
                id: id.clone(),
                line: None,
            }),
        })
    }

    /// The shortcut of a macro was pressed: it plays in the active window
    /// (the one before Flair, if Flair is shown), after its arguments.
    pub(super) fn macro_hotkey_pressed(&mut self, id: &str) -> Task<Message> {
        if self.running.is_some() {
            tracing::info!(%id, "macro shortcut ignored: a macro is running");
            return Task::none();
        }
        // Pressed in the shortcut field of the editor: what it records.
        if self.visible
            && self
                .editor
                .as_deref()
                .is_some_and(|e| e.is_macro() && e.has_focus(super::editor::HOTKEY_ID))
        {
            let hotkey = self.macro_hotkeys.asked.get(id).cloned();
            self.set_macro_hotkey(hotkey);
            return Task::none();
        }
        tracing::info!(%id, "macro shortcut pressed");
        if !self.visible {
            self.macro_target = flair_platform::focus::note();
        }
        let task = self.run_macro(id);
        // Its arguments are asked in Flair, then it plays in that window.
        if !self.visible && self.args.is_some() {
            return Task::batch([self.show(), task]);
        }
        task
    }
}
