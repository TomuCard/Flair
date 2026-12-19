//! The editor on a macro (macros spec, section 4): opening it, the line
//! under the code, the shortcut field, saving.
//!
//! Privacy: ids, lines and kinds of problems in the logs, never the script,
//! the name nor the shortcut.

use flair_core::ProviderKind;
use flair_core::macros::check::{ArgumentKey, Checker};
use flair_core::macros::{self as core_macros, Field, Invalid, Macro, Taken};
use flair_core::settings::Hotkey;
use iced::Task;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};

use super::{Editor, HOTKEY_ID, KEYWORD_ID, NAME_ID, Status, TAGS_ID, TEXT_ID};
use crate::sources::flair_combo;
use crate::ui::{FAVORITE_FLASH, FavoriteFlash, Flair, Message, after};

/// The widget showing a field of a macro.
fn field_id(field: Field) -> &'static str {
    match field {
        Field::Name => NAME_ID,
        Field::Script => TEXT_ID,
        Field::Keyword => KEYWORD_ID,
        Field::Hotkey => HOTKEY_ID,
        Field::Tags => TAGS_ID,
    }
}

/// The shortcut of a key pressed in the shortcut field; letters are
/// logical keys. `None` for a key a shortcut cannot hold (a letter
/// without modifier, a modifier alone).
pub fn hotkey_of(key: &Key, modifiers: Modifiers) -> Option<Hotkey> {
    let name = match key.as_ref() {
        Key::Character(c) => {
            let mut chars = c.chars();
            match (chars.next(), chars.next()) {
                (Some('`'), None) => "Backquote".to_owned(),
                (Some(c), None) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase().to_string(),
                _ => return None,
            }
        }
        Key::Named(named) => match named {
            Named::Space => "Space".into(),
            Named::Enter => "Enter".into(),
            Named::Tab => "Tab".into(),
            Named::Escape => "Escape".into(),
            Named::Insert => "Insert".into(),
            Named::Home => "Home".into(),
            Named::End => "End".into(),
            Named::PageUp => "PageUp".into(),
            Named::PageDown => "PageDown".into(),
            Named::ArrowUp => "Up".into(),
            Named::ArrowDown => "Down".into(),
            Named::ArrowLeft => "Left".into(),
            Named::ArrowRight => "Right".into(),
            other => {
                // `F1`…`F24`, as Iced names them.
                let name = format!("{other:?}");
                let n = name.strip_prefix('F')?.parse::<u8>().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                name
            }
        },
        _ => return None,
    };
    let mut text = String::new();
    for (on, part) in [
        (modifiers.control(), "Ctrl+"),
        (modifiers.alt(), "Alt+"),
        (modifiers.shift(), "Shift+"),
        (modifiers.logo(), "Super+"),
    ] {
        if on {
            text.push_str(part);
        }
    }
    text.push_str(&name);
    Hotkey::parse(&text).ok()
}

impl Flair {
    /// `> macro nouvelle`: the editor on an empty macro.
    pub(in crate::ui) fn new_macro(&mut self) -> Task<Message> {
        let start = Macro {
            id: String::new(),
            ..Macro::new("", "")
        };
        self.open_macro_editor(None, &start, None)
    }

    /// `Ctrl+E` (modify) or `Ctrl+D` (duplicate) on a macro row.
    pub(in crate::ui) fn edit_macro(&mut self, index: usize, duplicate: bool) -> Task<Message> {
        let Some(item) = self.rows().get(index) else {
            return Task::none();
        };
        if item.provider != ProviderKind::Macro {
            return Task::none();
        }
        let Some(id) = flair_providers::macros::macro_id(&item.id) else {
            return Task::none();
        };
        let found = self.macros.store().and_then(|mut s| s.get(id).cloned());
        let Some(item) = found else {
            return Task::none();
        };
        if duplicate {
            let copy = Macro {
                id: String::new(),
                name: self
                    .i18n
                    .t_args("snippet-copy-name", &[("name", &item.name)]),
                // Unique: the copy has none.
                keyword: None,
                hotkey: None,
                pinned: false,
                ..item
            };
            self.open_macro_editor(None, &copy, None)
        } else {
            self.open_macro_editor(Some(item.clone()), &item, None)
        }
    }

    /// The editor on the macro `id`, the cursor on `line` (a notice).
    pub(in crate::ui) fn edit_macro_at(&mut self, id: &str, line: Option<usize>) -> Task<Message> {
        let found = self.macros.store().and_then(|mut s| s.get(id).cloned());
        match found {
            Some(item) => self.open_macro_editor(Some(item.clone()), &item, line),
            None => Task::none(),
        }
    }

    fn open_macro_editor(
        &mut self,
        original: Option<Macro>,
        start: &Macro,
        line: Option<usize>,
    ) -> Task<Message> {
        let back_row = self.rows().get(self.selected).map(|r| r.id.clone());
        self.pending_confirm = None;
        self.pending_delete = None;
        self.favorite_selected = None;
        self.favorite_flash = None;
        self.args = None;
        self.end_preview();
        tracing::info!(
            editing = original.as_ref().map(|m| m.id.as_str()),
            "macro editor opened"
        );
        let mut editor = Editor::for_macro(original, start, self.input.clone(), back_row);
        if let Some(line) = line {
            editor.go_to_line(line);
        }
        self.editor = Some(Box::new(editor));
        self.refresh_macro_status();
        Task::batch([self.resize(), self.focus_field(TEXT_ID)])
    }

    /// The line under the code, after each change: the first error of the
    /// script or of a field, else its first warning, else its arguments.
    pub(in crate::ui) fn refresh_macro_status(&mut self) {
        let Some(e) = self.editor.as_deref().filter(|e| e.is_macro()) else {
            return;
        };
        let script = e.text();
        let mut candidate = e.macro_candidate();
        let apps = self.sources.as_ref().map(|s| &s.apps);
        let on_this_computer = |name: &str| apps.is_none_or(|apps| apps.knows(name));
        let report = flair_providers::macros::check(
            &Checker::new(),
            &script,
            &self.snippets,
            flair_combo(&self.config).as_ref(),
            Some(&on_this_computer),
        );
        // An empty name or script is only said when saving.
        if candidate.name.trim().is_empty() {
            candidate.name = flair_core::snippets::new_id();
        }
        if candidate.script.trim().is_empty() {
            candidate.script = "-".into();
        }
        let invalid = self.validate_macro(&mut candidate).err();
        let status = if script.trim().is_empty() {
            // Said when saving, not while starting to type.
            None
        } else if let Some(p) = report.errors.first() {
            Some(Status {
                text: p.line_message(&self.i18n),
                error: true,
                line: Some(p.place.line),
            })
        } else if let Some(invalid) = invalid {
            Some(Status {
                text: self.macro_invalid_message(&invalid),
                error: true,
                line: None,
            })
        } else if let Some(p) = report.warnings.first() {
            Some(Status {
                text: p.line_message(&self.i18n),
                error: false,
                line: Some(p.place.line),
            })
        } else if report.arguments.is_empty() {
            None
        } else {
            let names: Vec<String> = report
                .arguments
                .iter()
                .map(|a| match &a.key {
                    ArgumentKey::Named(name) => name.clone(),
                    ArgumentKey::Unnamed { snippet, index } => format!("{snippet} {index}"),
                })
                .collect();
            Some(Status {
                text: self.i18n.t_args(
                    "macro-editor-arguments",
                    &[
                        ("count", &names.len().to_string()),
                        ("names", &names.join(", ")),
                    ],
                ),
                error: false,
                line: None,
            })
        };
        if let Some(part) = self
            .editor
            .as_deref_mut()
            .and_then(|e| e.macro_part.as_deref_mut())
        {
            part.status = status;
        }
    }

    /// The rules of the fields: unique name, keyword and shortcut, not
    /// Flair's shortcut nor the stop key.
    fn validate_macro(&self, candidate: &mut Macro) -> Result<(), Invalid> {
        use flair_core::json_store::Saved;
        candidate.normalize();
        let snippets: Vec<flair_core::snippets::Snippet> = self
            .snippets
            .store()
            .map(|mut s| s.snippets().to_vec())
            .unwrap_or_default();
        let taken = Taken::new(&self.config, &snippets);
        let Some(mut store) = self.macros.store() else {
            return Ok(());
        };
        core_macros::validate(candidate, store.items(), &taken)
    }

    fn macro_invalid_message(&self, invalid: &Invalid) -> String {
        let args = invalid.args();
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.i18n.t_args(invalid.message_id(), &args)
    }

    /// `Ctrl+G`: the cursor on the line under the code.
    pub(in crate::ui) fn go_to_problem(&mut self) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let line = e
            .macro_part
            .as_ref()
            .and_then(|m| m.status.as_ref())
            .and_then(|s| s.line);
        if let Some(line) = line {
            e.go_to_line(line);
        }
        self.focus_field(TEXT_ID)
    }

    /// A key in the shortcut field: it records the combination. `Tab`,
    /// `Shift+Tab` and `Escape` keep their role (`None`); `Backspace` and
    /// `Delete` empty it.
    pub(in crate::ui) fn hotkey_field_key(
        &mut self,
        key: &Key,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        let plain = !modifiers.control() && !modifiers.alt() && !modifiers.logo();
        let hotkey = match key.as_ref() {
            Key::Named(Named::Tab | Named::Escape) if plain => return None,
            Key::Named(Named::Backspace | Named::Delete) => None,
            _ => Some(hotkey_of(key, modifiers)?),
        };
        self.set_macro_hotkey(hotkey);
        Some(Task::none())
    }

    pub(in crate::ui) fn set_macro_hotkey(&mut self, hotkey: Option<Hotkey>) {
        let Some(e) = self.editor.as_deref_mut() else {
            return;
        };
        let Some(part) = e.macro_part.as_deref_mut() else {
            return;
        };
        if part.hotkey != hotkey {
            part.hotkey = hotkey;
            e.touched();
            self.refresh_macro_status();
        }
    }

    /// `Ctrl+Enter`: checks the script and the fields, asks the system for
    /// the shortcut, writes, goes back to the list with the macro selected.
    /// On an error, the footer says it and the cursor goes to it.
    pub(in crate::ui) fn save_macro(&mut self) -> Task<Message> {
        self.refresh_macro_status();
        let Some(e) = self.editor.as_deref() else {
            return Task::none();
        };
        let mut candidate = e.macro_candidate();
        let editing = e.macro_part.as_ref().is_some_and(|m| m.original.is_some());
        let status = e.macro_part.as_ref().and_then(|m| m.status.clone());
        // An error of the script first: the cursor on its line.
        if let Some(Status {
            text,
            error: true,
            line: Some(line),
        }) = status
        {
            tracing::info!(line, "macro not saved: error in the script");
            if let Some(e) = self.editor.as_deref_mut() {
                e.footer = Some(text);
                e.go_to_line(line);
            }
            return self.focus_field(TEXT_ID);
        }
        if let Err(invalid) = self.validate_macro(&mut candidate) {
            return self.macro_not_saved(&invalid);
        }
        // The system may refuse the shortcut (another application has it).
        // Never asked in UI tests.
        if let Some(hotkey) = &candidate.hotkey
            && self.sources.is_some()
            && let Err(e) = self.macro_hotkeys.probe(&candidate.id, hotkey)
        {
            tracing::info!(
                error = crate::ui::macro_hotkeys::kind(&e),
                "macro not saved: shortcut refused"
            );
            let message = self
                .i18n
                .t_args("macro-hotkey-refused", &[("hotkey", &hotkey.to_string())]);
            if let Some(e) = self.editor.as_deref_mut() {
                e.footer = Some(message);
            }
            return self.focus_field(HOTKEY_ID);
        }
        let saved = {
            let Some(mut store) = self.macros.store() else {
                return Task::none();
            };
            if editing {
                let id = candidate.id.clone();
                match store.update(candidate.clone(), |_, _, _| 0) {
                    Ok(Some(_)) => Ok(id),
                    // Deleted meanwhile: saved again as new.
                    Ok(None) => store.add(candidate),
                    Err(invalid) => Err(invalid),
                }
            } else {
                store.add(candidate)
            }
        };
        match saved {
            Err(invalid) => self.macro_not_saved(&invalid),
            Ok(id) => {
                tracing::info!(%id, "macro saved");
                let hotkeys = self.sync_macro_hotkeys();
                let row = format!("{}{id}", flair_providers::macros::ID_PREFIX);
                let close = self.close_editor(Some(row.clone()));
                self.flash_seq += 1;
                let seq = self.flash_seq;
                self.favorite_flash = Some(FavoriteFlash {
                    id: row,
                    added: true,
                    snippet: true,
                    message: Some(self.i18n.t("macro-saved")),
                    seq,
                });
                Task::batch([
                    hotkeys,
                    close,
                    after(FAVORITE_FLASH, Message::FavoriteFlashEnd(seq)),
                ])
            }
        }
    }

    fn macro_not_saved(&mut self, invalid: &Invalid) -> Task<Message> {
        tracing::info!(field = ?invalid.field(), "macro not saved: {invalid}");
        let message = self.macro_invalid_message(invalid);
        if let Some(e) = self.editor.as_deref_mut() {
            e.footer = Some(message);
        }
        self.focus_field(field_id(invalid.field()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_make_shortcuts() {
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        let shortcut = |key: Key, m: Modifiers| hotkey_of(&key, m).map(|h| h.to_string());
        assert_eq!(
            shortcut(Key::Character("t".into()), ctrl_alt).as_deref(),
            Some("Ctrl+Alt+T")
        );
        assert_eq!(
            shortcut(Key::Named(Named::F5), Modifiers::empty()).as_deref(),
            Some("F5")
        );
        assert_eq!(
            shortcut(
                Key::Named(Named::ArrowUp),
                Modifiers::SHIFT | Modifiers::LOGO
            )
            .as_deref(),
            Some("Shift+Super+Up")
        );
        // A letter alone, a modifier alone, a key with no name: none.
        assert_eq!(
            shortcut(Key::Character("t".into()), Modifiers::empty()),
            None
        );
        assert_eq!(shortcut(Key::Named(Named::Control), Modifiers::CTRL), None);
        assert_eq!(shortcut(Key::Character("é".into()), ctrl_alt), None);
    }
}
