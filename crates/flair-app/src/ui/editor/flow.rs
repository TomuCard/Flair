//! The editor in the window: opening it, its messages and keys, saving,
//! going back to the list it came from.

use flair_core::ProviderKind;
use flair_core::snippets::{Field, Invalid, Snippet};
use iced::Task;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Id, operation};

use super::{Editor, ICON_FILTER_ID, IconGrid, KEYWORD_ID, Msg, NAME_ID, TAGS_ID, TEXT_ID};
use crate::ui::{FAVORITE_FLASH, FavoriteFlash, Flair, INPUT_ID, Message, after};

/// The widget showing a field (where the focus goes on an error).
fn field_id(field: Field) -> &'static str {
    match field {
        Field::Name => NAME_ID,
        Field::Text => TEXT_ID,
        Field::Keyword => KEYWORD_ID,
        Field::Tags => TAGS_ID,
    }
}

impl Flair {
    /// `> snippet nouveau`: the editor on an empty snippet.
    pub(in crate::ui) fn new_snippet(&mut self) -> Task<Message> {
        self.open_editor(None, &Snippet::default())
    }

    /// `Ctrl+E` (modify) or `Ctrl+D` (duplicate) on a snippet row.
    pub(in crate::ui) fn edit_snippet(&mut self, index: usize, duplicate: bool) -> Task<Message> {
        let Some(item) = self.rows().get(index) else {
            return Task::none();
        };
        if item.provider != ProviderKind::Snippet {
            return Task::none();
        }
        let Some(id) = flair_providers::snippets::snippet_id(&item.id) else {
            return Task::none();
        };
        let found = self
            .snippets
            .store()
            .and_then(|mut store| store.get(id).cloned());
        let Some(snippet) = found else {
            return Task::none();
        };
        if duplicate {
            let mut copy = snippet.clone();
            copy.name = self
                .i18n
                .t_args("snippet-copy-name", &[("name", &snippet.name)]);
            // Keywords are unique: the copy has none.
            copy.keyword = None;
            copy.pinned = false;
            self.open_editor(None, &copy)
        } else {
            self.open_editor(Some(snippet.clone()), &snippet)
        }
    }

    pub(in crate::ui) fn open_editor(
        &mut self,
        original: Option<Snippet>,
        start: &Snippet,
    ) -> Task<Message> {
        let back_row = self.rows().get(self.selected).map(|r| r.id.clone());
        self.pending_confirm = None;
        self.pending_delete = None;
        self.favorite_selected = None;
        self.favorite_flash = None;
        self.end_preview();
        tracing::info!(
            editing = original.as_ref().map(|s| s.id.as_str()),
            "snippet editor opened"
        );
        self.editor = Some(Box::new(Editor::new(
            original,
            start,
            self.input.clone(),
            back_row,
        )));
        self.refresh_warning();
        Task::batch([self.resize(), self.focus_field(TEXT_ID)])
    }

    /// `--dev-editor`: `new` or a snippet name, then `+icons`, `+select`
    /// (the whole text) or `+tags:<text>`.
    pub(in crate::ui) fn dev_editor(&mut self, spec: &str) -> Task<Message> {
        let mut parts = spec.split('+');
        let target = parts.next().unwrap_or_default();
        let found = self.snippets.store().and_then(|mut store| {
            store
                .snippets()
                .iter()
                .find(|s| flair_core::snippets::same_name(&s.name, target))
                .cloned()
        });
        let mut task = match found {
            Some(snippet) => self.open_editor(Some(snippet.clone()), &snippet),
            None => self.new_snippet(),
        };
        for part in parts {
            let next = if part == "icons" {
                self.on_editor(Msg::ToggleIcons)
            } else if part == "select" {
                self.on_editor(Msg::Text(iced::widget::text_editor::Action::SelectAll))
            } else if let Some(typed) = part.strip_prefix("tags:") {
                let focus = self.focus_field(TAGS_ID);
                Task::batch([focus, self.on_editor(Msg::TagInput(typed.to_owned()))])
            } else {
                Task::none()
            };
            task = Task::batch([task, next]);
        }
        task
    }

    /// Gives the focus to a field of the editor.
    fn focus_field(&mut self, id: &'static str) -> Task<Message> {
        if let Some(e) = self.editor.as_deref_mut() {
            e.focus = Some(Id::new(id));
        }
        operation::focus(Id::new(id))
    }

    /// Where the focus goes when the window shows: the search field, or the
    /// field of the editor that had it.
    pub(in crate::ui) fn focus_main(&self) -> Task<Message> {
        match self.editor.as_deref() {
            Some(e) => operation::focus(e.focus.clone().unwrap_or_else(|| Id::new(TEXT_ID))),
            None => operation::focus(Id::new(INPUT_ID)),
        }
    }

    /// Every tag of the snippets, once (case ignored).
    fn all_tags(&self) -> Vec<String> {
        let Some(mut store) = self.snippets.store() else {
            return Vec::new();
        };
        let mut tags: Vec<String> = Vec::new();
        for tag in store.snippets().iter().flat_map(|s| &s.tags) {
            if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                tags.push(tag.clone());
            }
        }
        tags
    }

    fn invalid_message(&self, invalid: &Invalid) -> String {
        let args = invalid.args();
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.i18n.t_args(invalid.message_id(), &args)
    }

    /// What prevents saving, shown while typing; an empty name or text is
    /// only reported when saving.
    fn refresh_warning(&mut self) {
        let Some(mut candidate) = self.editor.as_deref().map(Editor::candidate) else {
            return;
        };
        // Checked first, an empty name or text would hide the others.
        if candidate.name.trim().is_empty() {
            candidate.name = flair_core::snippets::new_id();
        }
        if candidate.text.trim().is_empty() {
            candidate.text = "-".into();
        }
        let result = match self.snippets.store() {
            Some(mut store) => flair_core::snippets::validate(&candidate, store.snippets()),
            None => Ok(()),
        };
        let warning = result.err().map(|invalid| self.invalid_message(&invalid));
        if let Some(e) = self.editor.as_deref_mut() {
            e.warning = warning;
        }
    }

    pub(in crate::ui) fn on_editor(&mut self, message: Msg) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        match message {
            Msg::Text(action) => {
                let edits = action.is_edit();
                e.perform(action);
                if edits {
                    self.refresh_warning();
                }
                Task::none()
            }
            Msg::Tool(tool) => {
                e.tool(tool);
                self.focus_field(TEXT_ID)
            }
            Msg::Undo => {
                e.undo();
                Task::none()
            }
            Msg::Redo => {
                e.redo();
                Task::none()
            }
            Msg::Name(value) => {
                e.name = value;
                e.touched();
                self.refresh_warning();
                Task::none()
            }
            Msg::Keyword(value) => {
                e.keyword = value;
                e.touched();
                self.refresh_warning();
                Task::none()
            }
            Msg::TagInput(value) => {
                e.tag_emptied = value.is_empty() && !e.tag_input.is_empty();
                e.tag_input = value;
                e.tag_selected = 0;
                e.touched();
                let tags = self.all_tags();
                if let Some(e) = self.editor.as_deref_mut() {
                    e.tag_list = e.tag_choices(&tags);
                }
                Task::none()
            }
            Msg::RemoveTag(index) => {
                if index < e.tags.len() {
                    e.tags.remove(index);
                    e.touched();
                }
                self.refresh_warning();
                Task::none()
            }
            Msg::PickTag(index) => {
                if let Some(choice) = e.tag_list.get(index).cloned() {
                    e.add_tag(&choice);
                }
                self.refresh_warning();
                self.focus_field(TAGS_ID)
            }
            Msg::ToggleIcons => {
                if e.icons.take().is_some() {
                    return self.focus_field(NAME_ID);
                }
                let selected = flair_core::snippets::SnippetIcon::ALL
                    .iter()
                    .position(|i| *i == e.icon)
                    .unwrap_or(0);
                e.icons = Some(IconGrid {
                    filter: String::new(),
                    selected,
                });
                self.focus_field(ICON_FILTER_ID)
            }
            Msg::IconFilter(value) => {
                if let Some(grid) = &mut e.icons {
                    grid.filter = value;
                    grid.selected = 0;
                }
                Task::none()
            }
            Msg::PickIcon(icon) => {
                e.icon = icon;
                e.icons = None;
                e.touched();
                self.focus_field(NAME_ID)
            }
            Msg::Save => self.save_snippet(),
            Msg::Back => self.editor_escape(),
            Msg::Focused(id) => {
                if id != Id::new(TAGS_ID) {
                    e.tag_list.clear();
                }
                e.focus = Some(id);
                Task::none()
            }
        }
    }

    /// A click may have moved the focus: ask which field has it.
    pub(in crate::ui) fn editor_clicked(&mut self) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        e.focus = None;
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::find_focused())
            .map(|id| Message::Editor(Msg::Focused(id)))
    }

    /// Keys of the window while the editor is open. The text field handles
    /// its own (typing, formatting, undo); these are the others.
    pub(in crate::ui) fn editor_key(&mut self, key: &Key, modifiers: Modifiers) -> Task<Message> {
        let i18n = std::sync::Arc::clone(&self.i18n);
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let emptied = std::mem::take(&mut e.tag_emptied);
        match key.as_ref() {
            Key::Named(Named::Escape) => self.editor_escape(),
            Key::Named(Named::Enter) if modifiers.control() => self.save_snippet(),
            Key::Named(Named::Enter) if e.icons.is_some() => {
                let choices = e.icon_choices(&i18n);
                let index = e.icons.as_ref().map_or(0, |g| g.selected);
                match choices.get(index) {
                    Some(icon) => self.on_editor(Msg::PickIcon(*icon)),
                    None => Task::none(),
                }
            }
            Key::Named(Named::Enter) if !e.tag_list.is_empty() => {
                let index = e.tag_selected;
                self.on_editor(Msg::PickTag(index))
            }
            Key::Named(Named::Tab) => {
                e.icons = None;
                e.tag_list.clear();
                e.focus = None;
                let next = if modifiers.shift() {
                    operation::focus_previous()
                } else {
                    operation::focus_next()
                };
                let find = iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::find_focused(),
                )
                .map(|id| Message::Editor(Msg::Focused(id)));
                next.chain(find)
            }
            Key::Named(Named::ArrowDown) if modifiers.alt() && e.has_focus(NAME_ID) => {
                self.on_editor(Msg::ToggleIcons)
            }
            Key::Named(
                arrow @ (Named::ArrowDown | Named::ArrowUp | Named::ArrowLeft | Named::ArrowRight),
            ) if e.icons.is_some() => {
                let count = e.icon_choices(&i18n).len();
                let (dx, dy) = match arrow {
                    Named::ArrowLeft => (-1, 0),
                    Named::ArrowRight => (1, 0),
                    Named::ArrowUp => (0, -1),
                    _ => (0, 1),
                };
                e.move_icon(dx, dy, count);
                Task::none()
            }
            Key::Named(Named::ArrowDown) if !e.tag_list.is_empty() => {
                e.tag_selected = (e.tag_selected + 1).min(e.tag_list.len() - 1);
                Task::none()
            }
            Key::Named(Named::ArrowUp) if !e.tag_list.is_empty() => {
                e.tag_selected = e.tag_selected.saturating_sub(1);
                Task::none()
            }
            // In the empty tags field, removes the last tag (not when this
            // key just emptied it).
            Key::Named(Named::Backspace)
                if e.has_focus(TAGS_ID) && e.tag_input.is_empty() && !emptied =>
            {
                if e.tags.pop().is_some() {
                    e.touched();
                    self.refresh_warning();
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// `Escape` or `←`: closes what is open, then leaves; with changes, a
    /// second time is needed.
    fn editor_escape(&mut self) -> Task<Message> {
        let message = self.i18n.t("snippet-editor-escape-again");
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        if e.icons.take().is_some() {
            return self.focus_field(NAME_ID);
        }
        if !e.tag_list.is_empty() || !e.tag_input.is_empty() {
            e.tag_list.clear();
            e.tag_input.clear();
            return self.focus_field(TAGS_ID);
        }
        if e.is_dirty() && !e.escape_armed {
            e.escape_armed = true;
            e.footer = Some(message);
            // A one-line field drops its focus on Escape: give it back.
            return self.focus_main();
        }
        tracing::info!("snippet editor left");
        self.close_editor(None)
    }

    /// `Ctrl+Enter`: validates, writes, goes back to the list with the
    /// snippet selected. On an error, the footer says it and the focus goes
    /// to the field.
    fn save_snippet(&mut self) -> Task<Message> {
        let Some(e) = self.editor.as_deref() else {
            return Task::none();
        };
        let candidate = e.candidate();
        let editing = e.original.is_some();
        let outcome = {
            let Some(mut store) = self.snippets.store() else {
                return Task::none();
            };
            if editing {
                let id = candidate.id.clone();
                match store.update(candidate.clone()) {
                    Ok(Some(cited)) => Ok((id, cited)),
                    // Deleted meanwhile: saved again as new.
                    Ok(None) => store.add(candidate).map(|id| (id, 0)),
                    Err(invalid) => Err(invalid),
                }
            } else {
                store.add(candidate).map(|id| (id, 0))
            }
        };
        match outcome {
            Err(invalid) => {
                let message = self.invalid_message(&invalid);
                tracing::info!(field = ?invalid.field(), "snippet not saved: {invalid}");
                if let Some(e) = self.editor.as_deref_mut() {
                    e.footer = Some(message);
                }
                self.focus_field(field_id(invalid.field()))
            }
            Ok((id, cited)) => {
                tracing::info!(%id, cited, "snippet saved");
                let row = format!("{}{id}", flair_providers::snippets::ID_PREFIX);
                let message = if cited > 0 {
                    self.i18n
                        .t_args("snippet-saved-cited", &[("count", &cited.to_string())])
                } else {
                    self.i18n.t("snippet-saved")
                };
                let close = self.close_editor(Some(row.clone()));
                self.flash_seq += 1;
                let seq = self.flash_seq;
                self.favorite_flash = Some(FavoriteFlash {
                    id: row,
                    added: true,
                    snippet: true,
                    message: Some(message),
                    seq,
                });
                Task::batch([close, after(FAVORITE_FLASH, Message::FavoriteFlashEnd(seq))])
            }
        }
    }

    /// Back to the list the editor came from, `select` (a row id) selected,
    /// or the row that was.
    fn close_editor(&mut self, select: Option<String>) -> Task<Message> {
        let Some(e) = self.editor.take() else {
            return Task::none();
        };
        self.select_after = select.or(e.back_row);
        let search = self.search(e.back_input);
        let selected = self.apply_select_after();
        Task::batch([
            search,
            selected,
            self.resize(),
            operation::focus(Id::new(INPUT_ID)),
            operation::move_cursor_to_end(Id::new(INPUT_ID)),
        ])
    }

    /// Selects the row waiting to be (after the editor), once listed.
    pub(in crate::ui) fn apply_select_after(&mut self) -> Task<Message> {
        if self.input.trim().is_empty() {
            self.select_after = None;
            return Task::none();
        }
        let Some(id) = &self.select_after else {
            return Task::none();
        };
        let Some(index) = self.rows().iter().position(|r| &r.id == id) else {
            return Task::none();
        };
        self.select_after = None;
        self.selected = index;
        self.ensure_visible()
    }
}
