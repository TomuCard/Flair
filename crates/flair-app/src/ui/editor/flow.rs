//! The editor in the window: opening it, its messages and keys, saving,
//! going back to the list it came from.

use flair_core::ProviderKind;
use flair_core::snippets::{Field, Invalid, Snippet};
use iced::Task;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};
use iced::widget::{Id, operation};

use super::{
    Editor, HOTKEY_ID, ICON_FILTER_ID, IconGrid, KEYWORD_ID, Msg, NAME_ID, Popup, TAGS_ID, TEXT_ID,
};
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
        if item.provider == ProviderKind::Macro {
            return self.edit_macro(index, duplicate);
        }
        if item.provider == ProviderKind::Vault {
            let item = item.clone();
            return self.edit_account(&item, duplicate);
        }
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

    /// `--dev-editor`: `new` or a snippet name (`macro:new`, `macro:<name>`
    /// for a macro, then `+hotkey:<shortcut>`, `+problem`, `+complete`,
    /// `+apps`, `+listen`, `+trial`), then `+icons`, `+select`
    /// (the whole text), `+tags:<text>`, `+type:<text>` (typed at the end),
    /// `+picker` or `+guide`; or `use:<name>` (the snippet used: its
    /// arguments screen), then `+arg:<value>` and `+tab`; or
    /// `vault:<screen>` (see `vault/dev.rs`).
    pub(in crate::ui) fn dev_editor(&mut self, spec: &str) -> Task<Message> {
        let mut parts = spec.split('+');
        let target = parts.next().unwrap_or_default();
        if let Some(screen) = target.strip_prefix("vault:") {
            return self.dev_vault(screen, parts);
        }
        // `use:<name>`: the snippet used (its arguments screen).
        if let Some(name) = target.strip_prefix("use:") {
            let id = self.snippets.store().and_then(|mut store| {
                store
                    .snippets()
                    .iter()
                    .find(|s| flair_core::snippets::same_name(&s.name, name))
                    .map(|s| s.id.clone())
            });
            let Some(id) = id else {
                return Task::none();
            };
            let mut task = self.use_snippet(
                &format!("snippet:{id}"),
                &id,
                flair_core::result::SnippetMode::Copy,
            );
            for part in parts {
                if let Some(value) = part.strip_prefix("arg:") {
                    let index = self.args_focus();
                    task = Task::batch([
                        task,
                        self.on_args(crate::ui::snippet_args::ArgsMsg::Input(
                            index,
                            value.to_owned(),
                        )),
                    ]);
                } else if part == "tab" {
                    let key = iced::keyboard::Key::Named(Named::Tab);
                    task = Task::batch([task, self.args_key(&key, Modifiers::empty())]);
                }
            }
            return task;
        }
        let mut task = if let Some(name) = target.strip_prefix("macro:") {
            // `macro:new` or `macro:<name>`.
            let id = self.macros.store().and_then(|mut store| {
                store
                    .items()
                    .iter()
                    .find(|m| flair_core::snippets::same_name(&m.name, name))
                    .map(|m| m.id.clone())
            });
            match id {
                Some(id) => self.edit_macro_at(&id, None),
                None => self.new_macro(),
            }
        } else {
            let found = self.snippets.store().and_then(|mut store| {
                store
                    .snippets()
                    .iter()
                    .find(|s| flair_core::snippets::same_name(&s.name, target))
                    .cloned()
            });
            match found {
                Some(snippet) => self.open_editor(Some(snippet.clone()), &snippet),
                None => self.new_snippet(),
            }
        };
        for part in parts {
            let next = if part == "icons" {
                self.on_editor(Msg::ToggleIcons)
            } else if part == "picker" {
                self.on_editor(Msg::Placeholders)
            } else if part == "guide" {
                self.on_editor(Msg::Guide)
            } else if let Some(typed) = part.strip_prefix("type:") {
                let end = iced::widget::text_editor::Action::Move(
                    iced::widget::text_editor::Motion::DocumentEnd,
                );
                let mut t = self.on_editor(Msg::Text(end));
                for c in typed.chars() {
                    let insert = iced::widget::text_editor::Action::Edit(if c == '\n' {
                        iced::widget::text_editor::Edit::Enter
                    } else {
                        iced::widget::text_editor::Edit::Insert(c)
                    });
                    t = Task::batch([t, self.on_editor(Msg::Text(insert))]);
                }
                t
            } else if let Some(name) = part.strip_prefix("name:") {
                self.on_editor(Msg::Name(name.to_owned()))
            } else if let Some(text) = part.strip_prefix("hotkey:") {
                self.set_macro_hotkey(flair_core::settings::Hotkey::parse(text).ok());
                Task::none()
            } else if part == "problem" {
                self.go_to_problem()
            } else if part == "complete" {
                self.open_completion()
            } else if part == "apps" {
                self.open_apps()
            } else if part == "listen" {
                self.start_listening()
            } else if part == "trial" {
                // A trial that printed, as if it had run.
                self.trial_done(&crate::ui::MacroDone {
                    id: crate::ui::macro_run::TRIAL_ID.into(),
                    name: String::new(),
                    outcome: flair_providers::macros::runtime::Outcome::Finished,
                    took: std::time::Duration::from_millis(3200),
                    console: vec!["client : Dupont".into(), "3 onglets".into()],
                    needs_new_session: false,
                })
            } else if part == "end" {
                self.on_editor(Msg::Text(iced::widget::text_editor::Action::Move(
                    iced::widget::text_editor::Motion::DocumentEnd,
                )))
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
    pub(super) fn focus_field(&mut self, id: &'static str) -> Task<Message> {
        if let Some(e) = self.editor.as_deref_mut() {
            e.focus = Some(Id::new(id));
        }
        operation::focus(Id::new(id))
    }

    /// Where the focus goes when the window shows: the search field, or the
    /// field of the arguments screen or of the editor that had it.
    pub(in crate::ui) fn focus_main(&self) -> Task<Message> {
        if let Some(args) = self.args.as_deref() {
            return operation::focus(args.focused_field());
        }
        if let Some(gate) = self.vault.gate.as_deref() {
            return operation::focus(gate.focused_field());
        }
        if self.vault.generator.is_some() {
            return Task::none();
        }
        if let Some(e) = self.vault.editor.as_deref() {
            return operation::focus(e.focused_field());
        }
        match self.editor.as_deref() {
            Some(e) => operation::focus(e.focus.clone().unwrap_or_else(|| Id::new(TEXT_ID))),
            None => operation::focus(Id::new(INPUT_ID)),
        }
    }

    /// Every tag of the snippets and the macros, once (case ignored): a
    /// tag gathers both.
    fn all_tags(&self) -> Vec<String> {
        let mut all: Vec<String> = self
            .snippets
            .store()
            .map(|mut s| s.snippets().iter().flat_map(|x| x.tags.clone()).collect())
            .unwrap_or_default();
        if let Some(mut store) = self.macros.store() {
            all.extend(store.items().iter().flat_map(|m| m.tags.clone()));
        }
        let mut tags: Vec<String> = Vec::new();
        for tag in all {
            if !tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
                tags.push(tag);
            }
        }
        tags
    }

    fn invalid_message(&self, invalid: &Invalid) -> String {
        let args = invalid.args();
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.i18n.t_args(invalid.message_id(), &args)
    }

    /// Keywords are unique among the snippets and the macros.
    fn keyword_of_macro(&self, candidate: &Snippet) -> Result<(), Invalid> {
        let keyword = candidate.keyword.as_deref().unwrap_or_default().trim();
        let Some(mut store) = self.macros.store().filter(|_| !keyword.is_empty()) else {
            return Ok(());
        };
        match flair_core::macros::with_keyword(store.items(), keyword) {
            Some(other) => Err(Invalid::KeywordOfMacro {
                name: other.name.clone(),
            }),
            None => Ok(()),
        }
    }

    /// What prevents saving, shown while typing; an empty name or text is
    /// only reported when saving.
    fn refresh_warning(&mut self) {
        if self.editor.as_deref().is_some_and(Editor::is_macro) {
            return self.refresh_macro_status();
        }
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
        }
        .and_then(|()| self.keyword_of_macro(&candidate));
        let mut notes: Vec<String> = result
            .err()
            .map(|invalid| self.invalid_message(&invalid))
            .into_iter()
            .collect();
        if let Some(e) = self.editor.as_deref() {
            let (text, name) = (e.text(), e.name.clone());
            let keyword = !e.keyword.trim().is_empty();
            notes.extend(self.placeholder_warnings(&text, &name));
            if keyword && notes.is_empty() {
                notes.extend(self.expansion_hint());
            }
        }
        let warning = (!notes.is_empty()).then(|| notes.join("\n"));
        if let Some(e) = self.editor.as_deref_mut() {
            e.warning = warning;
        }
    }

    /// Names of the snippets (the picker proposes to cite them).
    fn snippet_names(&self) -> Vec<String> {
        self.snippets
            .store()
            .map(|mut s| s.snippets().iter().map(|x| x.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Opens the placeholder picker, its examples computed now.
    fn open_picker(&mut self, brace: Option<usize>) -> Task<Message> {
        let examples = flair_core::snippets::catalog::PLACEHOLDERS
            .iter()
            .map(|entry| self.placeholder_now(entry.name))
            .collect();
        if let Some(e) = self.editor.as_deref_mut() {
            e.icons = None;
            e.tag_list.clear();
            e.picker = Some(super::Picker {
                selected: 0,
                brace,
                examples,
            });
        }
        self.focus_field(TEXT_ID)
    }

    /// The guide of the placeholders, in the search screen; `Escape` comes
    /// back to the editor.
    fn open_guide(&mut self) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let topic = if e.is_macro() { "macros" } else { "snippets" };
        e.guide = true;
        e.picker = None;
        e.icons = None;
        e.tag_list.clear();
        let words = self.words.shown("help").unwrap_or("help").to_owned();
        let query = format!("> {words} {topic}");
        Task::batch([
            self.search(query),
            operation::focus(Id::new(crate::ui::INPUT_ID)),
            self.resize(),
        ])
    }

    /// Leaves the guide for the editor.
    pub(in crate::ui) fn close_guide(&mut self) -> Task<Message> {
        if let Some(e) = self.editor.as_deref_mut() {
            e.guide = false;
        }
        Task::batch([self.focus_main(), self.resize()])
    }

    /// Notes on the placeholders of the text that do not prevent saving.
    fn placeholder_warnings(&self, text: &str, own_name: &str) -> Vec<String> {
        use flair_core::snippets::placeholder;
        let found = placeholder::analyze(text);
        let mut notes = Vec::new();
        let invalid: Vec<&str> = found
            .iter()
            .filter(|f| !f.is_valid())
            .map(|f| &text[f.range.clone()])
            .collect();
        if !invalid.is_empty() {
            let mut list = invalid
                .iter()
                .take(3)
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            if invalid.len() > 3 {
                list.push_str(", …");
            }
            notes.push(self.i18n.t_args(
                "snippet-warning-invalid",
                &[("count", &invalid.len().to_string()), ("list", &list)],
            ));
        }
        let named = |name: &'static str| {
            found.iter().filter(move |f| {
                f.is_valid() && f.placeholder.as_ref().is_some_and(|p| p.name == name)
            })
        };
        let cursors = named("cursor").count();
        if cursors > 1 {
            notes.push(
                self.i18n
                    .t_args("snippet-warning-cursor", &[("count", &cursors.to_string())]),
            );
        }
        let snippets: Vec<(String, String)> = self
            .snippets
            .store()
            .map(|mut s| {
                s.snippets()
                    .iter()
                    .map(|x| (x.name.to_lowercase(), x.text.clone()))
                    .collect()
            })
            .unwrap_or_default();
        for f in named("snippet") {
            let Some(name) = f.placeholder.as_ref().and_then(|p| p.option("name")) else {
                continue;
            };
            let source = &text[f.range.clone()];
            let name = name.to_lowercase();
            let cited = snippets.iter().find(|(n, _)| *n == name);
            match cited {
                None if name != own_name.to_lowercase() => notes.push(
                    self.i18n
                        .t_args("snippet-warning-missing", &[("source", source)]),
                ),
                Some((_, cited))
                    if placeholder::analyze(cited).iter().any(|c| {
                        c.is_valid() && c.placeholder.as_ref().is_some_and(|p| p.name == "snippet")
                    }) =>
                {
                    notes.push(
                        self.i18n
                            .t_args("snippet-warning-nested", &[("source", source)]),
                    );
                }
                _ => {}
            }
        }
        notes
    }

    pub(in crate::ui) fn on_editor(&mut self, message: Msg) -> Task<Message> {
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        match message {
            Msg::Text(iced::widget::text_editor::Action::Scroll { lines }) if e.is_macro() => {
                self.scroll_code(lines)
            }
            Msg::Text(action) if e.is_macro() => {
                use iced::widget::text_editor::{Action, Edit};
                let edits = action.is_edit();
                let inserted = match &action {
                    Action::Edit(Edit::Insert(c)) => Some(*c),
                    _ => None,
                };
                if matches!(action, Action::Click(_)) {
                    self.stop_listening();
                }
                let Some(e) = self.editor.as_deref_mut() else {
                    return Task::none();
                };
                e.perform(action);
                if edits && let Some(part) = e.macro_part.as_deref_mut() {
                    part.trial_mark = None;
                }
                if edits {
                    self.refresh_macro_status();
                }
                self.after_code_action(inserted, edits);
                self.follow_cursor()
            }
            Msg::Text(action) => {
                let edits = action.is_edit();
                let brace = !e.is_macro()
                    && matches!(
                        action,
                        iced::widget::text_editor::Action::Edit(
                            iced::widget::text_editor::Edit::Insert('{')
                        )
                    );
                e.perform(action);
                if brace {
                    // Typing `{` proposes the placeholders.
                    let at = e.snapshot().cursor.saturating_sub(1);
                    return self.open_picker(Some(at));
                }
                // Opened by `{}`: any edit closes it; opened by typing `{`:
                // when what follows is no longer a name.
                let opened_by_button = e.picker.as_ref().is_some_and(|p| p.brace.is_none());
                if (opened_by_button && edits) || e.picker_filter().is_none() {
                    e.picker = None;
                }
                if let Some(picker) = e.picker.as_mut() {
                    picker.selected = 0;
                }
                if edits {
                    self.refresh_warning();
                }
                Task::none()
            }
            Msg::Placeholders => {
                if e.picker.take().is_some() {
                    return self.focus_field(TEXT_ID);
                }
                self.open_picker(None)
            }
            Msg::PickPlaceholder(index) => {
                let names = self.snippet_names();
                let Some(e) = self.editor.as_deref() else {
                    return Task::none();
                };
                let items = e.picker_items(&names);
                if let (Some(item), Some(e)) = (items.get(index), self.editor.as_deref_mut()) {
                    e.insert_placeholder(item, false);
                    self.refresh_warning();
                }
                self.focus_field(TEXT_ID)
            }
            Msg::Guide => self.open_guide(),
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
            Msg::Save if e.is_macro() => self.save_macro(),
            Msg::Save => self.save_snippet(),
            Msg::Indent(back) => {
                e.edit_code(|s| {
                    if back {
                        flair_core::macros::code::unindent(s)
                    } else {
                        flair_core::macros::code::indent(s)
                    }
                });
                self.refresh_macro_status();
                Task::none()
            }
            Msg::Comment => {
                e.edit_code(flair_core::macros::code::toggle_comment);
                self.refresh_macro_status();
                Task::none()
            }
            Msg::GoToProblem => self.go_to_problem(),
            // Recorded from the keys (`hotkey_field_key`).
            Msg::HotkeyTyped => Task::none(),
            Msg::PickCompletion(index) => self.pick_completion(index),
            Msg::AppFilter(value) => self.filter_apps(value),
            Msg::PickApp(index) => self.pick_app(index),
            Msg::Try => self.try_macro(),
            Msg::ToggleConsole => self.toggle_console(),
            Msg::CodeScrolled(offset) => {
                if let Some(part) = e.macro_part.as_deref_mut() {
                    part.scroll = offset;
                }
                Task::none()
            }
            Msg::PointerIn(popup) => {
                e.pointer_in = popup;
                Task::none()
            }
            Msg::Hover(button) => {
                e.hover = button;
                Task::none()
            }
            Msg::Back => self.editor_escape(),
            Msg::Clicked(focused, before) => {
                // A layered field (`stack!`) does not see a click another
                // widget took first, so the field it leaves may still think
                // it has the focus: the one clicked is the other one, and
                // gets the focus alone.
                let Some(clicked) = focused
                    .iter()
                    .find(|id| Some(*id) != before.as_ref())
                    .or_else(|| focused.first())
                    .cloned()
                else {
                    return Task::none();
                };
                let alone = if focused.len() > 1 {
                    operation::focus(clicked.clone())
                } else {
                    Task::none()
                };
                Task::batch([self.on_editor(Msg::Focused(clicked)), alone])
            }
            Msg::Focused(id) => {
                // The filter of a list just closed by the same click.
                let apps_open = e.macro_part.as_ref().is_some_and(|m| m.apps.is_some());
                if id == Id::new(super::APP_FILTER_ID) && !apps_open {
                    return Task::none();
                }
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
        let before = e.focus.take();
        // A click outside a popup closes it; it comes after what the click
        // did (a line picked, a toggle), and goes on to what is under it.
        let keep = e.pointer_in;
        let mut apps_closed = false;
        if keep != Some(Popup::Icons) {
            e.icons = None;
        }
        if keep != Some(Popup::Tags) {
            e.tag_list.clear();
        }
        if keep != Some(Popup::Placeholders) {
            e.picker = None;
        }
        if let Some(part) = e.macro_part.as_deref_mut() {
            part.listening = super::Listening::Off;
            if keep != Some(Popup::Completion) {
                part.completion = None;
            }
            if keep != Some(Popup::Apps) {
                apps_closed = part.apps.take().is_some();
            }
        }
        if apps_closed {
            self.update_icon_handles();
        }
        iced::advanced::widget::operate(all_focused())
            .map(move |focused| Message::Editor(Msg::Clicked(focused, before.clone())))
    }

    /// Keys of the window while the editor is open. The text field handles
    /// its own (typing, formatting, undo); these are the others.
    pub(in crate::ui) fn editor_key(
        &mut self,
        key: &Key,
        physical: iced::keyboard::key::Physical,
        modifiers: Modifiers,
    ) -> Task<Message> {
        let i18n = std::sync::Arc::clone(&self.i18n);
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        let emptied = std::mem::take(&mut e.tag_emptied);
        if e.is_macro()
            && let Some(task) = self.macro_editor_key(key, physical, modifiers)
        {
            return task;
        }
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        if e.picker.is_some() {
            let names = self.snippet_names();
            let items = self
                .editor
                .as_deref()
                .map(|e| e.picker_items(&names))
                .unwrap_or_default();
            let count = items.len();
            let Some(e) = self.editor.as_deref_mut() else {
                return Task::none();
            };
            let picker = e.picker.as_mut().map_or(0, |p| p.selected);
            match key.as_ref() {
                Key::Named(Named::Escape) => {
                    e.picker = None;
                    return self.focus_field(TEXT_ID);
                }
                Key::Named(Named::ArrowDown) => {
                    if let Some(p) = e.picker.as_mut() {
                        p.selected = (picker + 1).min(count.saturating_sub(1));
                    }
                    return Task::none();
                }
                Key::Named(Named::ArrowUp) => {
                    if let Some(p) = e.picker.as_mut() {
                        p.selected = picker.saturating_sub(1);
                    }
                    return Task::none();
                }
                Key::Named(Named::Enter | Named::Tab) if !modifiers.control() => {
                    match items.get(picker) {
                        Some(item) => {
                            e.insert_placeholder(item, matches!(key, Key::Named(Named::Tab)));
                            self.refresh_warning();
                        }
                        None => e.picker = None,
                    }
                    return self.focus_field(TEXT_ID);
                }
                _ => {}
            }
        }
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        match key.as_ref() {
            Key::Named(Named::Escape) => self.editor_escape(),
            Key::Named(Named::Enter) if modifiers.control() && e.is_macro() => self.save_macro(),
            Key::Named(Named::Enter) if modifiers.control() => self.save_snippet(),
            // In the code, `Tab` indents (the field does it); `Ctrl+Tab`
            // goes to the next field.
            Key::Named(Named::Tab)
                if e.is_macro() && e.has_focus(TEXT_ID) && !modifiers.control() =>
            {
                Task::none()
            }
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

    /// The keys of the macro editor before the shared ones: listening,
    /// the shortcut field, the completion, the application list, then its
    /// own shortcuts. Letters are logical keys.
    fn macro_editor_key(
        &mut self,
        key: &Key,
        physical: iced::keyboard::key::Physical,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        if let Some(task) = self.listened_key(key, physical, modifiers) {
            return Some(task);
        }
        let e = self.editor.as_deref()?;
        if e.has_focus(HOTKEY_ID)
            && let Some(task) = self.hotkey_field_key(key, physical, modifiers)
        {
            return Some(task);
        }
        if let Some(task) = self.completion_key(key, modifiers) {
            return Some(task);
        }
        if let Some(task) = self.apps_key(key, modifiers) {
            return Some(task);
        }
        let e = self.editor.as_deref()?;
        let in_code = e.has_focus(TEXT_ID);
        if !modifiers.control() {
            return None;
        }
        let letter = match key.as_ref() {
            Key::Character(c) => c.to_lowercase(),
            _ => String::new(),
        };
        match key.as_ref() {
            Key::Named(Named::Enter) if modifiers.shift() => Some(self.try_macro()),
            Key::Named(Named::Space) if in_code && !modifiers.shift() => {
                Some(self.open_completion())
            }
            Key::Character(_) if modifiers.shift() => match letter.as_str() {
                "k" if in_code => Some(self.start_listening()),
                "l" if in_code => Some(self.open_apps()),
                "o" => Some(self.toggle_console()),
                _ => None,
            },
            _ => None,
        }
    }

    /// `Escape` or `←`: closes what is open, then leaves; with changes, a
    /// second time is needed.
    fn editor_escape(&mut self) -> Task<Message> {
        let message = self.i18n.t("snippet-editor-escape-again");
        let Some(e) = self.editor.as_deref_mut() else {
            return Task::none();
        };
        if let Some(part) = e.macro_part.as_deref_mut() {
            let open = part.completion.take().is_some()
                || part.apps.take().is_some()
                || std::mem::take(&mut part.listening) != super::Listening::Off;
            if open {
                self.update_icon_handles();
                return self.focus_field(TEXT_ID);
            }
        }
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
        // Checked before the store of the snippets is held: the search holds
        // the one of the macros first.
        let keyword = self.keyword_of_macro(&candidate);
        let outcome = if let Err(invalid) = keyword {
            Err(invalid)
        } else {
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
                self.sync_expansion();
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
    pub(super) fn close_editor(&mut self, select: Option<String>) -> Task<Message> {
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

/// The ids of all the widgets that think they have the focus, in the order
/// of the window (Iced's `find_focused` gives the last one only).
fn all_focused() -> impl iced::advanced::widget::Operation<Vec<Id>> {
    use iced::Rectangle;
    use iced::advanced::widget::operation::{Focusable, Operation, Outcome};

    struct AllFocused(Vec<Id>);

    impl Operation<Vec<Id>> for AllFocused {
        fn focusable(&mut self, id: Option<&Id>, _bounds: Rectangle, state: &mut dyn Focusable) {
            if state.is_focused()
                && let Some(id) = id
            {
                self.0.push(id.clone());
            }
        }

        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Vec<Id>>)) {
            operate(self);
        }

        fn finish(&self) -> Outcome<Vec<Id>> {
            Outcome::Some(self.0.clone())
        }
    }

    AllFocused(Vec::new())
}
