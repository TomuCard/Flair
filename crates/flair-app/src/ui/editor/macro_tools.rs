//! The tools of the macro editor (macros spec, sections 4.3 and 4.4):
//! completion, recording a combination (`Ctrl+Shift+K`), choosing an
//! application (`Ctrl+Shift+L`), « Essayer » and its console.
//!
//! Privacy: nothing typed, recorded, chosen or printed is logged.

use std::collections::HashMap;

use flair_core::macros::check::Checker;
use flair_core::macros::complete::{self, Context};
use flair_core::macros::keys::{self, KeyCombo};
use flair_core::{CancellationToken, Provider, Query, ResultItem};
use flair_providers::macros::runtime::{Outcome, StopCause};
use iced::Task;

use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Id, operation, scrollable};

use super::{
    APP_FILTER_ID, AppList, CODE_SCROLL_ID, CONSOLE_LINES, Completion, Listening, MacroPart, Mark,
    TEXT_ID, code_layout, macro_view,
};
use crate::design;
use crate::sources::flair_combo;
use crate::ui::key_guard;
use crate::ui::macro_run::{MacroDone, TRIAL_ID};
use crate::ui::{Flair, Message};

/// A combination pressed, as `key("…")` writes it (`ctrl+shift+t`);
/// letters and digits where they are printed, the physical key when the
/// layout gives a sign (`&` on the `1` of AZERTY). `None` for a modifier
/// alone or a key without a name in the scripts.
pub fn combo_of(key: &Key, physical: Physical, modifiers: Modifiers) -> Option<String> {
    let name = match key.as_ref() {
        Key::Character(c) => {
            let lower = c.to_lowercase();
            let mut chars = lower.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None)
                    if ch.is_ascii_alphanumeric() || keys::PUNCTUATION.contains(&ch) =>
                {
                    ch.to_string()
                }
                _ => physical_char(physical)?.to_string(),
            }
        }
        Key::Named(named) => named_key(named)?,
        _ => physical_char(physical)?.to_string(),
    };
    let mut text = String::new();
    for (on, part) in [
        (modifiers.control(), "ctrl+"),
        (modifiers.alt(), "alt+"),
        (modifiers.shift(), "shift+"),
        (modifiers.logo(), "super+"),
    ] {
        if on {
            text.push_str(part);
        }
    }
    text.push_str(&name);
    KeyCombo::parse(&text).ok().map(|_| text)
}

/// The letter or digit of a physical key.
pub(super) fn physical_char(physical: Physical) -> Option<char> {
    let Physical::Code(code) = physical else {
        return None;
    };
    if let Some(digit) = match code {
        Code::Digit0 => Some('0'),
        Code::Digit1 => Some('1'),
        Code::Digit2 => Some('2'),
        Code::Digit3 => Some('3'),
        Code::Digit4 => Some('4'),
        Code::Digit5 => Some('5'),
        Code::Digit6 => Some('6'),
        Code::Digit7 => Some('7'),
        Code::Digit8 => Some('8'),
        Code::Digit9 => Some('9'),
        _ => None,
    } {
        return Some(digit);
    }
    // `KeyA`…`KeyZ`.
    let name = format!("{code:?}");
    let mut letter = name.strip_prefix("Key")?.chars();
    match (letter.next(), letter.next()) {
        (Some(c), None) if c.is_ascii_uppercase() => Some(c.to_ascii_lowercase()),
        _ => None,
    }
}

fn named_key(named: Named) -> Option<String> {
    let name = match named {
        Named::Enter => "enter",
        Named::Tab => "tab",
        Named::Escape => "escape",
        Named::Space => "space",
        Named::Backspace => "backspace",
        Named::Delete => "delete",
        Named::Insert => "insert",
        Named::Home => "home",
        Named::End => "end",
        Named::PageUp => "pageup",
        Named::PageDown => "pagedown",
        Named::ArrowUp => "up",
        Named::ArrowDown => "down",
        Named::ArrowLeft => "left",
        Named::ArrowRight => "right",
        Named::ContextMenu => "menu",
        Named::PrintScreen => "printscreen",
        Named::AudioVolumeUp => "volume_up",
        Named::AudioVolumeDown => "volume_down",
        Named::AudioVolumeMute => "volume_mute",
        Named::MediaPlayPause => "media_play_pause",
        Named::MediaTrackNext => "media_next",
        Named::MediaTrackPrevious => "media_previous",
        Named::MediaStop => "media_stop",
        other => {
            // `F1`…`F24`, as Iced names them.
            let name = format!("{other:?}");
            let n = name.strip_prefix('F')?.parse::<u8>().ok()?;
            return (1..=24).contains(&n).then(|| format!("f{n}"));
        }
    };
    Some(name.to_owned())
}

fn is_name_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

impl Flair {
    fn macro_part_mut(&mut self) -> Option<&mut MacroPart> {
        self.editor
            .as_deref_mut()
            .and_then(|e| e.macro_part.as_deref_mut())
    }

    /// The applications or snippets a string can name.
    fn completion_names(&self, context: Context) -> Vec<String> {
        match context {
            Context::App => self
                .sources
                .as_ref()
                .map(|s| s.apps.all().into_iter().map(|i| i.title).collect())
                .unwrap_or_default(),
            Context::Snippet => self
                .snippets
                .store()
                .map(|mut s| s.snippets().iter().map(|x| x.name.clone()).collect())
                .unwrap_or_default(),
            Context::Code | Context::Key => Vec::new(),
        }
    }

    /// The completion at the cursor, if it has lines.
    fn compute_completion(&self, explicit: bool) -> Option<Completion> {
        let e = self.editor.as_deref()?;
        let request = e.completion_request()?;
        let names = self.completion_names(request.context);
        let items = complete::items(&e.text(), &request, &names);
        (!items.is_empty()).then_some(Completion {
            request,
            items,
            selected: 0,
            explicit,
        })
    }

    /// `Ctrl+Space`: the completion, even with nothing typed.
    pub(in crate::ui) fn open_completion(&mut self) -> Task<Message> {
        let completion = self.compute_completion(true);
        if let Some(part) = self.macro_part_mut() {
            part.apps = None;
            part.completion = completion;
        }
        Task::none()
    }

    /// After an action in the code: the completion follows what is typed,
    /// opens by itself after 2 letters of a name or at the start of a
    /// string of `key`, `launch`…, closes when the cursor moves away.
    pub(in crate::ui) fn after_code_action(&mut self, inserted: Option<char>, edited: bool) {
        let Some(part) = self.editor.as_deref().and_then(|e| e.macro_part.as_ref()) else {
            return;
        };
        let open = part.completion.as_ref().map(|c| c.explicit);
        let completion = match (open, edited) {
            (_, false) => None,
            (Some(explicit), true) => self
                .compute_completion(explicit)
                // A name ended (`key(`): closed, unless asked.
                .filter(|c| {
                    explicit || c.request.context != Context::Code || !c.request.typed.is_empty()
                }),
            (None, true) => inserted.and_then(|c| {
                let completion = self.compute_completion(false)?;
                let typed = completion.request.typed.chars().count();
                let opens = match completion.request.context {
                    Context::Code => is_name_char(c) && typed >= 2,
                    _ => c == '"' || c == '+' || typed > 0,
                };
                opens.then_some(completion)
            }),
        };
        if let Some(part) = self.macro_part_mut() {
            part.completion = completion;
        }
    }

    /// A line of the completion: written in place of what was typed.
    pub(in crate::ui) fn pick_completion(&mut self, index: usize) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let Some(completion) = e.macro_part.as_mut().and_then(|m| m.completion.take()) else {
            return Task::none();
        };
        if let Some(item) = completion.items.get(index) {
            e.insert_completion(&completion.request, item);
            self.refresh_macro_status();
        }
        self.focus_field(TEXT_ID)
    }

    /// Keys while the completion is open: arrows, `Enter` or `Tab` to
    /// insert, `Escape` to close.
    pub(in crate::ui) fn completion_key(
        &mut self,
        key: &Key,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        let completion = self
            .editor
            .as_deref()
            .filter(|e| e.has_focus(TEXT_ID))
            .and_then(|e| e.macro_part.as_ref())
            .and_then(|m| m.completion.as_ref())?;
        let (selected, count) = (completion.selected, completion.items.len());
        if modifiers.control() || modifiers.alt() {
            return None;
        }
        let select = |this: &mut Self, index: usize| {
            if let Some(c) = this.macro_part_mut().and_then(|m| m.completion.as_mut()) {
                c.selected = index;
            }
            Task::none()
        };
        match key.as_ref() {
            Key::Named(Named::ArrowDown) => Some(select(self, (selected + 1) % count.max(1))),
            Key::Named(Named::ArrowUp) => Some(select(
                self,
                selected.checked_sub(1).unwrap_or(count.saturating_sub(1)),
            )),
            Key::Named(Named::Enter | Named::Tab) => Some(self.pick_completion(selected)),
            Key::Named(Named::Escape) => {
                if let Some(part) = self.macro_part_mut() {
                    part.completion = None;
                }
                Some(Task::none())
            }
            _ => None,
        }
    }

    /// `Ctrl+Shift+K`: the next combination is written as `key(…)`.
    pub(in crate::ui) fn start_listening(&mut self) -> Task<Message> {
        if let Some(part) = self.macro_part_mut() {
            part.listening = Listening::On;
            part.completion = None;
            part.apps = None;
        }
        // Its `K`, repeated while held, is not the combination.
        self.held_key = Some(Key::Character("k".into()));
        Task::none()
    }

    /// A key while listening: a modifier waits for the rest, any other
    /// key ends the combination, which is written at the cursor.
    pub(in crate::ui) fn listened_key(
        &mut self,
        key: &Key,
        physical: Physical,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        let part = self
            .editor
            .as_deref_mut()
            .and_then(|e| e.macro_part.as_deref_mut())?;
        match part.listening {
            Listening::Off => return None,
            // The close request of `Alt+F4` did not come: done with it.
            Listening::AfterAltF4 => {
                part.listening = Listening::Off;
                return None;
            }
            Listening::On => {}
        }
        if key_guard::is_modifier(key) {
            return Some(Task::none());
        }
        let combo = combo_of(key, physical, modifiers);
        part.listening = if combo.as_deref() == Some("alt+f4") {
            Listening::AfterAltF4
        } else {
            Listening::Off
        };
        if let Some(combo) = combo
            && let Some(e) = self.editor.as_deref_mut()
        {
            e.insert_code(&format!("key(\"{combo}\");"));
            self.refresh_macro_status();
        }
        Some(self.focus_field(TEXT_ID))
    }

    /// A close request of the window (`Alt+F4`) while listening is
    /// recorded, not done. `true` when it was taken.
    pub(in crate::ui) fn close_while_listening(&mut self) -> bool {
        let Some(e) = self.editor.as_deref_mut() else {
            return false;
        };
        let Some(part) = e.macro_part.as_deref_mut() else {
            return false;
        };
        match part.listening {
            Listening::Off => false,
            Listening::AfterAltF4 => {
                part.listening = Listening::Off;
                true
            }
            Listening::On => {
                part.listening = Listening::Off;
                e.insert_code("key(\"alt+f4\");");
                self.refresh_macro_status();
                true
            }
        }
    }

    /// A click elsewhere ends the listening.
    pub(in crate::ui) fn stop_listening(&mut self) {
        if let Some(part) = self.macro_part_mut() {
            part.listening = Listening::Off;
        }
    }

    /// The applications for a filter: all by name, or ranked as in the
    /// search.
    fn app_choices(&self, filter: &str) -> Vec<ResultItem> {
        let Some(sources) = &self.sources else {
            return Vec::new();
        };
        if filter.trim().is_empty() {
            return sources.apps.all();
        }
        let mut found = sources
            .apps
            .query(&Query::parse(filter), &CancellationToken::new());
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        found
    }

    /// `Ctrl+Shift+L`: the application list over the code.
    pub(in crate::ui) fn open_apps(&mut self) -> Task<Message> {
        let items = self.app_choices("");
        let Some(part) = self.macro_part_mut() else {
            return Task::none();
        };
        if part.apps.take().is_some() {
            return self.focus_field(TEXT_ID);
        }
        part.completion = None;
        part.apps = Some(AppList {
            filter: String::new(),
            selected: 0,
            items,
        });
        self.update_icon_handles();
        self.focus_field(APP_FILTER_ID)
    }

    pub(in crate::ui) fn filter_apps(&mut self, filter: String) -> Task<Message> {
        let items = self.app_choices(&filter);
        if let Some(list) = self.macro_part_mut().and_then(|m| m.apps.as_mut()) {
            list.filter = filter;
            list.selected = 0;
            list.items = items;
        }
        self.update_icon_handles();
        Task::none()
    }

    /// An application of the list: `launch("…");` at the cursor.
    pub(in crate::ui) fn pick_app(&mut self, index: usize) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let Some(list) = e.macro_part.as_mut().and_then(|m| m.apps.take()) else {
            return Task::none();
        };
        if let Some(app) = list.items.get(index) {
            e.insert_code(&format!("launch(\"{}\");", complete::quoted(&app.title)));
            self.refresh_macro_status();
        }
        self.update_icon_handles();
        self.focus_field(TEXT_ID)
    }

    /// Keys while the application list is open.
    pub(in crate::ui) fn apps_key(
        &mut self,
        key: &Key,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        let list = self
            .editor
            .as_deref()
            .and_then(|e| e.macro_part.as_ref())
            .and_then(|m| m.apps.as_ref())?;
        let (selected, count) = (list.selected, list.items.len());
        if modifiers.control() || modifiers.alt() {
            return None;
        }
        let select = |this: &mut Self, index: usize| {
            if let Some(l) = this.macro_part_mut().and_then(|m| m.apps.as_mut()) {
                l.selected = index;
            }
            Task::none()
        };
        match key.as_ref() {
            Key::Named(Named::ArrowDown) => {
                Some(select(self, (selected + 1).min(count.saturating_sub(1))))
            }
            Key::Named(Named::ArrowUp) => Some(select(self, selected.saturating_sub(1))),
            Key::Named(Named::Enter) => Some(self.pick_app(selected)),
            Key::Named(Named::Escape) => {
                if let Some(part) = self.macro_part_mut() {
                    part.apps = None;
                }
                self.update_icon_handles();
                Some(self.focus_field(TEXT_ID))
            }
            _ => None,
        }
    }

    /// The wheel over the code: the editor, as tall as its text, gives
    /// the lines to its scrolling area.
    pub(in crate::ui) fn scroll_code(&mut self, lines: i32) -> Task<Message> {
        let Some(part) = self.macro_part_mut() else {
            return Task::none();
        };
        let rows: usize = part.layout.rows.iter().map(|r| (*r).max(1)).sum();
        let end = macro_view::row_top(rows) + design::EDITOR_FIELD_PADDING
            - macro_view::code_visible(part.console_open);
        #[allow(clippy::cast_precision_loss)]
        let target =
            (part.scroll + lines as f32 * design::MACRO_CODE_LINE).clamp(0.0, end.max(0.0));
        if (target - part.scroll).abs() < f32::EPSILON {
            return Task::none();
        }
        part.scroll = target;
        operation::scroll_to(
            Id::new(CODE_SCROLL_ID),
            scrollable::AbsoluteOffset { x: 0.0, y: target },
        )
    }

    /// Scrolls the code so that the row of the cursor shows, with the
    /// margin above the first line and under the last one.
    pub(in crate::ui) fn follow_cursor(&mut self) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let cursor = e.content.cursor().position;
        let text = e.text();
        let Some(part) = e.macro_part.as_deref_mut() else {
            return Task::none();
        };
        let line = text.split('\n').nth(cursor.line).unwrap_or_default();
        let (row, _) = code_layout::place(line, cursor.column, part.layout.width);
        let first = part
            .layout
            .tops
            .get(cursor.line)
            .copied()
            .unwrap_or_default();
        let y = macro_view::row_top(first + row);
        let height = macro_view::code_visible(part.console_open);
        let pad = design::EDITOR_FIELD_PADDING;
        let target = if y - pad < part.scroll {
            (y - pad).max(0.0)
        } else if y + design::MACRO_CODE_LINE + pad > part.scroll + height {
            y + design::MACRO_CODE_LINE + pad - height
        } else {
            return Task::none();
        };
        part.scroll = target;
        operation::scroll_to(
            Id::new(CODE_SCROLL_ID),
            scrollable::AbsoluteOffset { x: 0.0, y: target },
        )
    }

    /// `Ctrl+Shift+Enter`: plays the draft without saving it, its
    /// arguments asked first, as `Enter` on a macro.
    pub(in crate::ui) fn try_macro(&mut self) -> Task<Message> {
        if self.running.is_some() {
            let message = self.i18n.t("macro-already-running");
            if let Some(e) = self.editor.as_deref_mut() {
                e.footer = Some(message);
            }
            return Task::none();
        }
        self.refresh_macro_status();
        let Some(e) = self.editor.as_deref() else {
            return Task::none();
        };
        let script = e.text();
        let (name, icon) = (self.trial_name(), e.icon);
        if let Some((line, text)) = self.first_code_error() {
            tracing::info!(line, "macro not tried: error in the script");
            if let Some(e) = self.editor.as_deref_mut() {
                e.footer = Some(text);
                e.go_to_line(line);
            }
            return Task::batch([self.focus_field(TEXT_ID), self.follow_cursor()]);
        }
        if script.trim().is_empty() {
            return Task::none();
        }
        let apps = self.sources.as_ref().map(|s| &s.apps);
        let on_this_computer = |name: &str| apps.is_none_or(|apps| apps.knows(name));
        let report = flair_providers::macros::check(
            &Checker::new(),
            &script,
            &self.snippets,
            flair_combo(&self.config).as_ref(),
            Some(&on_this_computer),
        );
        tracing::info!(arguments = report.arguments.len(), "macro tried");
        if report.arguments.is_empty() {
            return self.start_macro(TRIAL_ID, HashMap::new());
        }
        self.ask_macro_arguments(TRIAL_ID, &name, icon, &script, report.arguments)
    }

    /// The name of the draft, for the arguments screen and the notices.
    pub(in crate::ui) fn trial_name(&self) -> String {
        let name = self
            .editor
            .as_deref()
            .map(|e| e.name.trim())
            .unwrap_or_default();
        if name.is_empty() {
            self.i18n.t("macro-trial-name")
        } else {
            name.to_owned()
        }
    }

    /// The end of a trial: said in the footer, an error also on its line
    /// with the cursor there, `print` in the console.
    pub(in crate::ui) fn trial_done(&mut self, done: &MacroDone) -> Task<Message> {
        let seconds = done.took.as_secs_f64();
        let seconds = if self.i18n.lang() == flair_core::i18n::Lang::Fr {
            format!("{seconds:.1}").replace('.', ",")
        } else {
            format!("{seconds:.1}")
        };
        let (footer, mark) = match &done.outcome {
            Outcome::Finished | Outcome::Halted { .. } => (
                self.i18n
                    .t_args("macro-trial-done", &[("seconds", &seconds)]),
                None,
            ),
            Outcome::Stopped { line, cause } => {
                let text = match line {
                    Some(line) if *cause != StopCause::Quit => self
                        .i18n
                        .t_args("macro-trial-stopped-line", &[("line", &line.to_string())]),
                    _ => self.i18n.t("macro-trial-stopped"),
                };
                (text, None)
            }
            Outcome::Failed { error, line, .. } => {
                let message = self.run_error_message(error);
                match line {
                    Some(line) => (
                        self.i18n.t_args(
                            "macro-line-message",
                            &[("line", &line.to_string()), ("message", &message)],
                        ),
                        Some(Mark {
                            line: *line,
                            error: true,
                            text: message,
                        }),
                    ),
                    None => (message, None),
                }
            }
        };
        let console: Vec<String> = done
            .console
            .iter()
            .skip(done.console.len().saturating_sub(CONSOLE_LINES))
            .cloned()
            .collect();
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        e.footer = Some(footer);
        let go_to = mark.as_ref().map(|m| m.line);
        if let Some(part) = e.macro_part.as_deref_mut() {
            part.console_open |= !console.is_empty();
            part.console = console;
            part.trial_mark = mark;
        }
        match go_to {
            Some(line) => {
                e.go_to_line(line);
                Task::batch([self.resize(), self.follow_cursor()])
            }
            None => self.resize(),
        }
    }

    /// `Ctrl+Shift+O`.
    pub(in crate::ui) fn toggle_console(&mut self) -> Task<Message> {
        if let Some(part) = self.macro_part_mut() {
            part.console_open = !part.console_open;
        }
        self.resize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_are_written_as_in_scripts() {
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        let combo = |key: Key, code: Code, m: Modifiers| combo_of(&key, Physical::Code(code), m);
        assert_eq!(
            combo(Key::Character("t".into()), Code::KeyT, ctrl_shift).as_deref(),
            Some("ctrl+shift+t")
        );
        // AZERTY: the letter where it is printed, the digit of the key.
        assert_eq!(
            combo(Key::Character("q".into()), Code::KeyA, Modifiers::CTRL).as_deref(),
            Some("ctrl+q")
        );
        assert_eq!(
            combo(Key::Character("&".into()), Code::Digit1, Modifiers::CTRL).as_deref(),
            Some("ctrl+1")
        );
        assert_eq!(
            combo(Key::Named(Named::Tab), Code::Tab, Modifiers::empty()).as_deref(),
            Some("tab")
        );
        assert_eq!(
            combo(Key::Named(Named::F4), Code::F4, Modifiers::ALT).as_deref(),
            Some("alt+f4")
        );
        assert_eq!(
            combo(
                Key::Named(Named::ArrowLeft),
                Code::ArrowLeft,
                Modifiers::LOGO
            )
            .as_deref(),
            Some("super+left")
        );
        assert_eq!(
            combo(
                Key::Named(Named::Control),
                Code::ControlLeft,
                Modifiers::CTRL
            ),
            None
        );
    }
}
