//! The editor on a macro (macros spec, section 4): opening it, the check
//! drawn on the lines of the code, the shortcut field, saving.
//!
//! Privacy: ids, lines and kinds of problems in the logs, never the script,
//! the name nor the shortcut.

use std::sync::Arc;

use flair_core::ProviderKind;
use flair_core::macros::check::Checker;
use flair_core::macros::{self as core_macros, Field, Invalid, Macro, Taken};
use flair_core::settings::Hotkey;
use iced::Task;
use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{Key, Modifiers};

use super::{Editor, HOTKEY_ID, KEYWORD_ID, Mark, NAME_ID, TAGS_ID, TEXT_ID, code_layout};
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
/// logical keys (where they are printed). A char that is no letter nor
/// digit comes from the physical key: digits of AZERTY (`&` is `1`), and
/// `Ctrl+Alt`, which is `AltGr` there (`Ctrl+Alt+E` types `€`). `None`
/// for a key a shortcut cannot hold (a letter without modifier, a
/// modifier alone).
pub fn hotkey_of(key: &Key, physical: Physical, modifiers: Modifiers) -> Option<Hotkey> {
    let name = match key.as_ref() {
        Key::Character(c) => {
            let mut chars = c.chars();
            match (chars.next(), chars.next()) {
                (Some('`'), None) => "Backquote".to_owned(),
                (Some(c), None) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase().to_string(),
                _ => super::macro_tools::physical_char(physical)?
                    .to_ascii_uppercase()
                    .to_string(),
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

    /// The check, after each change: the problems of the script on their
    /// lines, the first problem of the fields on its field.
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
        let field_problem = invalid
            .filter(|i| i.field() != Field::Script)
            .map(|i| (i.field(), self.macro_invalid_message(&i)));
        // Each problem on its line, the last line for those after it; one a
        // line, errors first.
        let lines = script.split('\n').count();
        let mut marks: Vec<Mark> = Vec::new();
        // An empty script is said when saving, not while starting to type.
        let empty = script.trim().is_empty();
        let problems = report
            .errors
            .iter()
            .map(|p| (p, true))
            .chain(report.warnings.iter().map(|p| (p, false)));
        for (problem, error) in problems.filter(|_| !empty) {
            let line = problem.place.line.clamp(1, lines);
            if marks.iter().all(|m| m.line != line) {
                marks.push(Mark {
                    line,
                    error,
                    text: problem.message(&self.i18n),
                });
            }
        }
        marks.sort_by_key(|m| m.line);
        if let Some(part) = self
            .editor
            .as_deref_mut()
            .and_then(|e| e.macro_part.as_deref_mut())
        {
            part.marks = marks;
            part.field_problem = field_problem;
        }
        self.refresh_code_layout();
    }

    /// The rows of the code, for the line numbers and the marks.
    pub(in crate::ui) fn refresh_code_layout(&mut self) {
        let Some(e) = self.editor.as_deref_mut() else {
            return;
        };
        let text = e.text();
        if let Some(part) = e.macro_part.as_deref_mut() {
            let width = super::macro_view::code_text_width();
            part.layout = Arc::new(code_layout::measure(&text, width));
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

    /// `Ctrl+G`: the cursor on the next problem after its line, the first
    /// one after the last.
    pub(in crate::ui) fn go_to_problem(&mut self) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let current = e.content.cursor().position.line + 1;
        let lines: Vec<usize> = e
            .macro_part
            .as_ref()
            .map(|m| m.shown_marks().iter().map(|m| m.line).collect())
            .unwrap_or_default();
        let next = lines
            .iter()
            .find(|&&l| l > current)
            .or_else(|| lines.first());
        if let Some(&line) = next {
            e.go_to_line(line);
        }
        Task::batch([self.focus_field(TEXT_ID), self.follow_cursor()])
    }

    /// The first error of the script, with its line, as the footer says it.
    pub(in crate::ui) fn first_code_error(&self) -> Option<(usize, String)> {
        let part = self.editor.as_deref()?.macro_part.as_deref()?;
        let mark = part.marks.iter().find(|m| m.error)?;
        let text = self.i18n.t_args(
            "macro-line-message",
            &[("line", &mark.line.to_string()), ("message", &mark.text)],
        );
        Some((mark.line, text))
    }

    /// A key in the shortcut field: it records the combination. `Tab`,
    /// `Shift+Tab` and `Escape` keep their role (`None`); `Backspace` and
    /// `Delete` empty it.
    pub(in crate::ui) fn hotkey_field_key(
        &mut self,
        key: &Key,
        physical: Physical,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        let plain = !modifiers.control() && !modifiers.alt() && !modifiers.logo();
        let hotkey = match key.as_ref() {
            Key::Named(Named::Tab | Named::Escape) if plain => return None,
            Key::Named(Named::Backspace | Named::Delete) => None,
            _ => Some(hotkey_of(key, physical, modifiers)?),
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
        // An error of the script first: the cursor on its line.
        if let Some((line, text)) = self.first_code_error() {
            tracing::info!(line, "macro not saved: error in the script");
            if let Some(e) = self.editor.as_deref_mut() {
                e.footer = Some(text);
                e.go_to_line(line);
            }
            return Task::batch([self.focus_field(TEXT_ID), self.follow_cursor()]);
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
    use iced::keyboard::key::{Code, NativeCode};

    use super::*;

    #[test]
    fn keys_make_shortcuts() {
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        let shortcut = |key: Key, m: Modifiers| {
            hotkey_of(&key, Physical::Unidentified(NativeCode::Unidentified), m)
                .map(|h| h.to_string())
        };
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

    #[test]
    fn azerty_and_altgr_keys_make_shortcuts_by_their_place() {
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        let shortcut = |key: &str, code: Code, m: Modifiers| {
            hotkey_of(&Key::Character(key.into()), Physical::Code(code), m).map(|h| h.to_string())
        };
        // `Ctrl+Alt` is `AltGr` in AZERTY: `€`, `#` are typed.
        assert_eq!(
            shortcut("€", Code::KeyE, ctrl_alt).as_deref(),
            Some("Ctrl+Alt+E")
        );
        assert_eq!(
            shortcut("#", Code::Digit3, ctrl_alt).as_deref(),
            Some("Ctrl+Alt+3")
        );
        // Digits without `Shift`: `&` is on `1`.
        assert_eq!(
            shortcut("&", Code::Digit1, Modifiers::CTRL).as_deref(),
            Some("Ctrl+1")
        );
        // Letters stay where they are printed (`a` on the `Q` place).
        assert_eq!(
            shortcut("a", Code::KeyQ, ctrl_alt).as_deref(),
            Some("Ctrl+Alt+A")
        );
    }
}
