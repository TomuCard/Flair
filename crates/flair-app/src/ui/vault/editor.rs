//! The editor of an account (section 4.3 of the vault spec): one column of
//! fields, between the header and the footer of the snippet editor.
//!
//! The password is hidden each time the editor shows, whatever it shows
//! before: only the eye (`Ctrl+R`) shows it. The draft stays when Flair
//! hides, and goes with the vault when it closes.

use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Action, Binding, Content, Edit, KeyPress};
use iced::widget::{
    Id, column, container, mouse_area, operation, row, space, svg, text, text_editor, text_input,
};
use iced::{Element, Fill, Length, Padding, Task, alignment, mouse};

use flair_core::ResultItem;
use flair_core::result::BuiltinIcon;
use flair_platform::expansion::Suspension;
use flair_providers::vault::ID_PREFIX;
use flair_vault::{AccountId, Change, Draft, Field, Saved, SecretText, Sequence};

use super::super::key_guard::{ctrl_letter, keep_keys};
use super::super::view::{INTER, INTER_MEDIUM, MONO};
use super::super::{Flair, INPUT_ID, Message, Undo};
use super::{Failure, account_id, work};
use crate::assets::{self, EditorIcon};
use crate::design;
use crate::style::Palette;

/// The rows, from the top.
const NAME: usize = 0;
const USER: usize = 1;
const PASSWORD: usize = 2;
const SITE: usize = 3;
const SEQUENCE: usize = 4;
const NOTES: usize = 5;
const ROWS: usize = 6;

#[derive(Debug, Clone)]
pub enum Msg {
    /// A one-line field changed.
    Input(usize, SecretText),
    Notes(Typed),
    /// `Ctrl+C` and `Ctrl+X` in the notes: the protected copy.
    CopyNotes(bool),
    Hover(Option<usize>),
    HoverSave(bool),
    Eye,
    Generate,
    /// The next choice of « Ctrl V writes ».
    NextSequence,
    Save,
    Back,
    Saved(Result<Saved, Failure>),
    /// An account went to the recycle bin.
    Recycled(Result<Saved, Failure>),
    /// `> undo` took it back.
    Restored(Result<Saved, Failure>),
}

/// What happens in the notes. Typed text must not be shown by `Debug`.
#[derive(Clone)]
pub struct Typed(pub Action);

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[…]")
    }
}

/// The account being edited.
pub struct Editor {
    /// `None`: a new one.
    id: Option<AccountId>,
    /// As it was when the editor opened. The notes of the draft are in
    /// `notes` while they are edited.
    start: Draft,
    draft: Draft,
    notes: Content,
    focus: usize,
    hovered: Option<usize>,
    save_hovered: bool,
    /// The password is in clear.
    shown: bool,
    saving: bool,
    /// What the footer says.
    footer: Option<String>,
    /// A second `Escape` leaves without saving.
    escape_armed: bool,
    /// The search to come back to, and its row.
    back_input: String,
    back_row: Option<String>,
    /// The keyword expansion does not look at the keys while the editor is
    /// on the screen.
    muted: Option<Suspension>,
}

impl Editor {
    /// The password is on the screen in clear.
    pub(super) fn is_shown(&self) -> bool {
        self.shown
    }

    fn is_dirty(&self) -> bool {
        self.current() != self.start
    }

    /// The draft with its notes.
    fn current(&self) -> Draft {
        let mut draft = self.draft.clone();
        draft.notes = notes_text(&self.notes).into();
        draft
    }

    fn field(&self, row: usize) -> &str {
        match row {
            NAME => &self.draft.name,
            USER => &self.draft.user,
            PASSWORD => self.draft.password.expose(),
            SITE => &self.draft.url,
            _ => "",
        }
    }

    pub(in crate::ui) fn focused_field(&self) -> Id {
        field_id(self.focus)
    }

    /// Flair hides: the password is hidden again, the expansion works.
    pub(super) fn hidden(&mut self) {
        self.shown = false;
        self.muted = None;
        self.hovered = None;
        self.save_hovered = false;
        self.disarm();
    }

    pub(super) fn displayed(&mut self) {
        self.muted = Some(flair_platform::expansion::mute_keywords());
    }

    fn disarm(&mut self) {
        if std::mem::take(&mut self.escape_armed) {
            self.footer = None;
        }
    }

    /// The choices of « Ctrl V writes », with the sequence written elsewhere
    /// if the account had one.
    fn next_sequence(&self, forward: bool) -> Sequence {
        let mut all = vec![
            Sequence::Default,
            Sequence::TwoPages,
            Sequence::PasswordOnly,
        ];
        if let other @ Sequence::Other(_) = &self.start.sequence {
            all.push(other.clone());
        }
        let at = all.iter().position(|s| *s == self.draft.sequence);
        let by = if forward { 1 } else { all.len() - 1 };
        all[(at.unwrap_or(0) + by) % all.len()].clone()
    }
}

/// The text of the notes, as it is saved.
fn notes_text(content: &Content) -> String {
    let text = content.text();
    // Iced ends the last line too.
    text.strip_suffix('\n').unwrap_or(&text).to_owned()
}

/// Id of a field. The choice of the sequence has no widget: focusing it
/// takes the focus from the others.
fn field_id(row: usize) -> Id {
    Id::from(format!("vault-account-{row}"))
}

fn row_of(field: Field) -> usize {
    match field {
        Field::Name => NAME,
        Field::User => USER,
        Field::Password => PASSWORD,
        Field::Url => SITE,
        Field::Notes => NOTES,
    }
}

fn msg(m: Msg) -> Message {
    Message::Vault(super::Msg::Account(m))
}

/// The keys the password field must not see: shown, it would copy without
/// protection.
fn copies(key: &Key, physical: Physical, modifiers: Modifiers) -> bool {
    matches!(ctrl_letter(key, physical, modifiers), Some('c' | 'x'))
}

/// Keys of the notes: they are secret too, so copying them is protected;
/// `Ctrl+Enter`, `Escape`, `Tab` and the shortcuts are left to the window.
fn notes_binding(press: KeyPress) -> Option<Binding<Message>> {
    let m = press.modifiers;
    let physical = press.physical_key;
    match ctrl_letter(&press.key, physical, m) {
        Some('c') if !m.shift() => return Some(Binding::Custom(msg(Msg::CopyNotes(false)))),
        Some('x') if !m.shift() => return Some(Binding::Custom(msg(Msg::CopyNotes(true)))),
        Some('c' | 'x' | 'g' | 'r') => return None,
        _ => {}
    }
    match press.key.as_ref() {
        Key::Named(Named::Escape | Named::Tab) => None,
        Key::Named(Named::Enter) if m.command() => None,
        _ => Binding::from_key_press(press),
    }
}

impl Flair {
    /// `Ctrl+E` (or `Enter`, without a password) and `Ctrl+D` on an account.
    pub(in crate::ui) fn edit_account(
        &mut self,
        item: &ResultItem,
        duplicate: bool,
    ) -> Task<Message> {
        let Some(id) = account_id(item) else {
            return Task::none();
        };
        let Some(mut draft) = self.vault.vault.session().and_then(|s| s.draft(id)) else {
            return self.refresh_accounts();
        };
        if duplicate {
            draft.name = self
                .i18n
                .t_args("snippet-copy-name", &[("name", &draft.name)]);
            // Another account has another password.
            draft.password = SecretText::default();
            return self.open_account(None, draft.clone(), draft, PASSWORD);
        }
        let focus = if draft.password.is_empty() {
            PASSWORD
        } else {
            NAME
        };
        self.open_account(Some(id), draft.clone(), draft, focus)
    }

    /// A new account, named after what was searched. When the vault is
    /// closed, it is opened first.
    pub(super) fn new_account(&mut self, name: String, password: SecretText) -> Task<Message> {
        if !self.vault.vault.is_open() {
            let kind = if self.vault.vault.file().exists() {
                super::gate::Kind::Unlock
            } else {
                super::gate::Kind::Create
            };
            let gate = self.open_gate(kind);
            self.vault.waiting = Some(password);
            return gate;
        }
        let start = Draft {
            name,
            ..Draft::default()
        };
        let draft = Draft {
            password,
            ..start.clone()
        };
        let focus = if start.name.is_empty() { NAME } else { USER };
        self.open_account(None, start, draft, focus)
    }

    /// The editor on `draft`; `start` is what is already saved, or worth
    /// nothing.
    fn open_account(
        &mut self,
        id: Option<AccountId>,
        start: Draft,
        draft: Draft,
        focus: usize,
    ) -> Task<Message> {
        self.pending_confirm = None;
        self.pending_delete = None;
        self.favorite_flash = None;
        let back_row = self.rows().get(self.selected).map(|r| r.id.clone());
        let mut editor = Editor {
            id,
            notes: Content::with_text(draft.notes.expose()),
            start,
            draft,
            focus,
            hovered: None,
            save_hovered: false,
            shown: false,
            saving: false,
            footer: None,
            escape_armed: false,
            back_input: self.input.clone(),
            back_row,
            muted: None,
        };
        // Compared with the notes as the field gives them back.
        editor.start.notes = notes_text(&editor.notes).into();
        editor.displayed();
        self.vault.editor = Some(Box::new(editor));
        tracing::info!(new = id.is_none(), "account editor opened");
        Task::batch([self.resize(), self.focus_account(focus)])
    }

    fn focus_account(&mut self, row: usize) -> Task<Message> {
        if let Some(e) = self.vault.editor.as_deref_mut() {
            e.focus = row;
        }
        operation::focus(field_id(row))
    }

    pub(in crate::ui) fn account_clicked(&mut self) -> Task<Message> {
        match self.vault.editor.as_deref().and_then(|e| e.hovered) {
            Some(row) => self.focus_account(row),
            None => Task::none(),
        }
    }

    /// The password chosen on the page of the generator.
    pub(super) fn set_account_password(&mut self, password: SecretText) {
        if let Some(e) = self.vault.editor.as_deref_mut() {
            e.draft.password = password;
            e.shown = false;
            e.focus = PASSWORD;
            e.footer = None;
            e.escape_armed = false;
        }
    }

    pub(super) fn on_account(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Recycled(result) => return self.account_recycled(result),
            Msg::Restored(result) => return self.account_restored(result),
            Msg::Saved(result) => return self.account_saved(result),
            _ => {}
        }
        let Some(e) = self.vault.editor.as_deref_mut() else {
            return Task::none();
        };
        match message {
            Msg::Hover(row) => {
                e.hovered = row;
                return Task::none();
            }
            Msg::HoverSave(over) => {
                e.save_hovered = over;
                return Task::none();
            }
            _ if e.saving => return Task::none(),
            _ => {}
        }
        match message {
            Msg::Input(row, value) => {
                match row {
                    NAME => value.expose().clone_into(&mut e.draft.name),
                    USER => value.expose().clone_into(&mut e.draft.user),
                    PASSWORD => e.draft.password = value,
                    SITE => value.expose().clone_into(&mut e.draft.url),
                    _ => {}
                }
                e.focus = row;
                e.footer = None;
                e.escape_armed = false;
                Task::none()
            }
            Msg::Notes(Typed(action)) => {
                if action.is_edit() {
                    e.footer = None;
                    e.escape_armed = false;
                }
                e.focus = NOTES;
                e.notes.perform(action);
                Task::none()
            }
            Msg::CopyNotes(cut) => {
                let Some(selection) = e.notes.selection() else {
                    return Task::none();
                };
                if self.copy_secret(selection.into())
                    && cut
                    && let Some(e) = self.vault.editor.as_deref_mut()
                {
                    e.notes.perform(Action::Edit(Edit::Delete));
                }
                Task::none()
            }
            Msg::Eye => {
                e.shown = !e.shown;
                Task::none()
            }
            Msg::Generate => self.open_generator(false),
            Msg::NextSequence => {
                e.draft.sequence = e.next_sequence(true);
                e.footer = None;
                Task::none()
            }
            Msg::Save => self.save_account(),
            Msg::Back => self.account_escape(),
            _ => Task::none(),
        }
    }

    pub(in crate::ui) fn account_key(
        &mut self,
        key: &Key,
        physical: Physical,
        modifiers: Modifiers,
    ) -> Task<Message> {
        self.vault_used();
        let Some(e) = self.vault.editor.as_deref_mut() else {
            return Task::none();
        };
        if e.saving {
            return Task::none();
        }
        let focus = e.focus;
        match ctrl_letter(key, physical, modifiers) {
            Some('g') => return self.on_account(Msg::Generate),
            Some('r') => return self.on_account(Msg::Eye),
            Some('c') if modifiers.shift() || (focus == PASSWORD && e.shown) => {
                return self.copy_draft_password();
            }
            _ => {}
        }
        match key.as_ref() {
            Key::Named(Named::Escape) => self.account_escape(),
            Key::Named(Named::Enter) if modifiers.control() => self.save_account(),
            Key::Named(Named::Tab) if !modifiers.control() => {
                let by = if modifiers.shift() { ROWS - 1 } else { 1 };
                self.focus_account((focus + by) % ROWS)
            }
            Key::Named(Named::Enter) if focus < NOTES => self.focus_account(focus + 1),
            Key::Named(Named::ArrowDown) if focus < NOTES => self.focus_account(focus + 1),
            Key::Named(Named::ArrowUp) if (NAME + 1..NOTES).contains(&focus) => {
                self.focus_account(focus - 1)
            }
            Key::Named(Named::ArrowLeft) if focus == SEQUENCE => {
                e.draft.sequence = e.next_sequence(false);
                Task::none()
            }
            Key::Named(Named::ArrowRight | Named::Space) if focus == SEQUENCE => {
                self.on_account(Msg::NextSequence)
            }
            _ => Task::none(),
        }
    }

    /// `Ctrl+Shift+C`: the password of the draft, saved or not.
    fn copy_draft_password(&mut self) -> Task<Message> {
        let Some(password) = self
            .vault
            .editor
            .as_deref()
            .map(|e| e.draft.password.clone())
            .filter(|p| !p.is_empty())
        else {
            return Task::none();
        };
        let copied = self.copy_secret(password);
        let message = self.copied_message(copied);
        if let Some(e) = self.vault.editor.as_deref_mut() {
            e.footer = Some(message);
        }
        Task::none()
    }

    fn account_escape(&mut self) -> Task<Message> {
        let message = self.i18n.t("snippet-editor-escape-again");
        let Some(e) = self.vault.editor.as_deref_mut() else {
            return Task::none();
        };
        if e.saving {
            return Task::none();
        }
        if e.is_dirty() && !e.escape_armed {
            e.escape_armed = true;
            e.footer = Some(message);
            // A one-line field drops its focus on Escape: give it back.
            return self.focus_main();
        }
        self.close_account(None)
    }

    /// Back to the list, `select` (or the row it came from) selected.
    fn close_account(&mut self, select: Option<String>) -> Task<Message> {
        let Some(e) = self.vault.editor.take() else {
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

    /// `Ctrl+Enter`: the editor only closes once the file is written.
    fn save_account(&mut self) -> Task<Message> {
        let Some(e) = self.vault.editor.as_deref_mut() else {
            return Task::none();
        };
        if e.saving {
            return Task::none();
        }
        e.escape_armed = false;
        let mut after = e.current();
        after.normalize();
        let before = e.id.map(|_| &e.start);
        if let Err(field) = after.check(before) {
            e.footer = Some(self.i18n.t(if field == Field::Name {
                "vault-name-missing"
            } else {
                "vault-invalid-field"
            }));
            return self.focus_account(row_of(field));
        }
        if e.id.is_some() && after == e.start {
            return self.close_account(None);
        }
        let change = match e.id {
            Some(id) => Change::Edit {
                id,
                before: e.start.clone(),
                after,
            },
            None => Change::Add(after),
        };
        e.saving = true;
        e.shown = false;
        e.footer = Some(self.i18n.t("vault-saving"));
        self.save_change(change, |r| super::Msg::Account(Msg::Saved(r)))
    }

    /// Writes a change on its own thread: about a second.
    fn save_change(
        &self,
        change: Change,
        done: fn(Result<Saved, Failure>) -> super::Msg,
    ) -> Task<Message> {
        let session = self.vault.vault.session();
        work(
            move || match session {
                Some(session) => session.save(&change).map_err(Failure::from),
                None => Err(Failure("vault-closed-now")),
            },
            done,
        )
    }

    fn account_saved(&mut self, result: Result<Saved, Failure>) -> Task<Message> {
        match result {
            Ok(saved) => {
                tracing::info!("account saved");
                let Some(e) = self.vault.editor.as_deref() else {
                    return self.refresh_accounts();
                };
                if !self.visible {
                    // The accounts are not kept behind a hidden window.
                    self.vault.editor = None;
                    return Task::none();
                }
                // Made from the generator: the list of the new account.
                let listed =
                    self.query(&e.back_input).filter == Some(flair_core::ProviderKind::Vault);
                let input = format!("* {}", e.draft.name.trim());
                if !listed && let Some(e) = self.vault.editor.as_deref_mut() {
                    e.back_input = input;
                }
                self.close_account(Some(format!("{ID_PREFIX}{}", saved.id)))
            }
            Err(failure) => {
                let message = self.failure(failure);
                if let Some(e) = self.vault.editor.as_deref_mut() {
                    e.saving = false;
                    e.footer = Some(message);
                }
                self.focus_main()
            }
        }
    }

    /// `Ctrl+Delete` on an account, twice: to the recycle bin of the vault.
    pub(in crate::ui) fn recycle_account(&mut self, item: &ResultItem) -> Task<Message> {
        let Some(id) = account_id(item) else {
            return Task::none();
        };
        if self.pending_delete.as_deref() != Some(item.id.as_str()) {
            let hint = self.i18n.t("vault-delete-again");
            if let Some(row) = self.results.iter_mut().find(|r| r.id == item.id) {
                row.subtitle = Some(hint);
            }
            self.pending_delete = Some(item.id.clone());
            return self.resize();
        }
        self.pending_delete = None;
        let saving = self.flash_row(&item.id, "vault-saving");
        let save = self.save_change(Change::Recycle(id), |r| {
            super::Msg::Account(Msg::Recycled(r))
        });
        Task::batch([saving, save])
    }

    fn account_recycled(&mut self, result: Result<Saved, Failure>) -> Task<Message> {
        match result {
            Ok(saved) => {
                tracing::info!("account in the recycle bin");
                // Closed meanwhile: nothing of the vault is kept.
                if let Some(change) = saved.undo
                    && self.vault.vault.is_open()
                {
                    self.record_undo(Undo::Vault(change));
                }
                self.refresh_accounts()
            }
            Err(failure) => {
                let message = self.failure(failure);
                let refreshed = self.refresh_accounts();
                Task::batch([refreshed, self.say(message)])
            }
        }
    }

    /// `> undo` after an account went to the recycle bin.
    pub(in crate::ui) fn restore_account(&mut self, change: Change) -> Task<Message> {
        self.save_change(change, |r| super::Msg::Account(Msg::Restored(r)))
    }

    fn account_restored(&mut self, result: Result<Saved, Failure>) -> Task<Message> {
        let message = match result {
            Ok(_) => {
                tracing::info!("account restored");
                self.i18n.t("vault-restored")
            }
            Err(failure) => self.failure(failure),
        };
        self.say(message)
    }

    pub(in crate::ui) fn account_view<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
    ) -> Element<'a, Message> {
        let separator = || {
            container(space())
                .width(Fill)
                .height(design::SEPARATOR_HEIGHT)
                .style(move |_| p.separator())
        };
        let title = self.i18n.t(if e.id.is_some() {
            "vault-edit-title"
        } else {
            "vault-add"
        });
        let mut rows = column((0..NOTES).map(|row| self.account_row(e, row, p)));
        rows = rows.push(self.account_notes(e, p));
        column![
            self.vault_header(title, msg(Msg::Back), p),
            separator(),
            container(rows).padding(design::LIST_PADDING).height(Fill),
            separator(),
            self.account_footer(e, p)
        ]
        .into()
    }

    /// `←`, the key, and what the page is.
    pub(super) fn vault_header<'a>(
        &self,
        title: String,
        back: Message,
        p: Palette,
    ) -> Element<'a, Message> {
        let arrow = svg(assets::editor(EditorIcon::Back))
            .width(design::EDITOR_HEADER_ICON)
            .height(design::EDITOR_HEADER_ICON)
            .style(move |_, status| {
                Palette::tint(if matches!(status, svg::Status::Hovered) {
                    p.text
                } else {
                    p.text_secondary
                })
            });
        let back = mouse_area(arrow)
            .on_press(back)
            .interaction(mouse::Interaction::Pointer);
        let title = row![
            svg(assets::builtin(BuiltinIcon::Key))
                .width(design::EDITOR_TOOL_ICON)
                .height(design::EDITOR_TOOL_ICON)
                .style(move |_, _| Palette::tint(p.text_secondary)),
            text(title)
                .size(design::EDITOR_TEXT_SIZE)
                .font(INTER_MEDIUM)
                .color(p.text),
        ]
        .spacing(design::INPUT_GAP)
        .align_y(alignment::Vertical::Center);
        container(
            row![back, title]
                .spacing(design::EDITOR_COLUMN_GAP)
                .align_y(alignment::Vertical::Center),
        )
        .padding(
            Padding::ZERO
                .left(design::INPUT_PADDING_X)
                .right(design::INPUT_PADDING_X),
        )
        .width(Fill)
        .height(design::INPUT_HEIGHT)
        .center_y(design::INPUT_HEIGHT)
        .into()
    }

    fn account_label(&self, id: &str, p: Palette) -> Element<'_, Message> {
        let label = text(self.i18n.t(id))
            .size(design::TITLE_SIZE)
            .font(INTER_MEDIUM)
            .color(p.text_secondary)
            .wrapping(Wrapping::None);
        container(label)
            .width(design::ARGS_LABEL_WIDTH)
            .clip(true)
            .into()
    }

    fn account_row<'a>(&'a self, e: &'a Editor, index: usize, p: Palette) -> Element<'a, Message> {
        let (label, placeholder) = match index {
            NAME => ("vault-name", "vault-name-placeholder"),
            USER => ("vault-user", "vault-user-placeholder"),
            PASSWORD => ("vault-password", "vault-password-placeholder"),
            SITE => ("vault-site", "vault-site-placeholder"),
            _ => ("vault-sequence", ""),
        };
        let focused = e.focus == index;
        let mut cells = row![self.account_label(label, p)]
            .spacing(design::ROW_GAP)
            .align_y(alignment::Vertical::Center);
        if index == SEQUENCE {
            let choice = match &e.draft.sequence {
                Sequence::Default => self.i18n.t("vault-sequence-default"),
                Sequence::TwoPages => self.i18n.t("vault-sequence-two-pages"),
                Sequence::PasswordOnly => self.i18n.t("vault-sequence-password"),
                Sequence::Other(sequence) => sequence.clone(),
            };
            let choice = container(
                text(choice)
                    .size(design::TITLE_SIZE)
                    .font(INTER)
                    .color(p.text)
                    .wrapping(Wrapping::None),
            )
            .width(Fill)
            .clip(true);
            cells = cells.push(
                mouse_area(choice)
                    .on_press(msg(Msg::NextSequence))
                    .interaction(mouse::Interaction::Pointer),
            );
            if focused {
                cells = cells.push(
                    text("← →")
                        .size(design::HINT_SIZE)
                        .font(INTER)
                        .color(p.text_secondary),
                );
            }
        } else {
            let secret = index == PASSWORD;
            let shown = secret && e.shown;
            let mut field = text_input(&self.i18n.t(placeholder), e.field(index))
                .id(field_id(index))
                .secure(secret && !shown)
                .size(design::TITLE_SIZE)
                .font(if shown { MONO } else { INTER })
                .padding(0)
                .style(move |_, _| p.input());
            if !e.saving {
                field = field.on_input(move |v| msg(Msg::Input(index, v.into())));
            }
            cells = if secret {
                let (icon, tip) = if shown {
                    (EditorIcon::EyeOff, "vault-hide")
                } else {
                    (EditorIcon::Eye, "vault-show")
                };
                let generate = text(self.i18n.t("vault-generate"))
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM)
                    .color(p.accent);
                cells
                    .push(keep_keys(field, copies))
                    .push(self.icon_button(icon, tip, msg(Msg::Eye), p))
                    .push(
                        mouse_area(generate)
                            .on_press(msg(Msg::Generate))
                            .interaction(mouse::Interaction::Pointer),
                    )
            } else {
                cells.push(field)
            };
        }
        let hovered = e.hovered == Some(index);
        let row = container(cells)
            .padding(
                Padding::ZERO
                    .left(design::ROW_PADDING)
                    .right(design::ROW_PADDING),
            )
            .width(Fill)
            .height(design::ROW_HEIGHT_SINGLE)
            .center_y(Length::Fixed(design::ROW_HEIGHT_SINGLE))
            .style(move |_| p.row(focused, hovered));
        mouse_area(row)
            .on_enter(msg(Msg::Hover(Some(index))))
            .on_exit(msg(Msg::Hover(None)))
            .into()
    }

    /// The notes: all the lines left.
    fn account_notes<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let focused = e.focus == NOTES;
        let mut field = text_editor(&e.notes)
            .id(field_id(NOTES))
            .key_binding(notes_binding)
            .font(INTER)
            .size(design::TITLE_SIZE)
            .padding(0)
            .height(Fill)
            .style(move |_, _| p.editor_text());
        if !e.saving {
            field = field.on_action(|a| msg(Msg::Notes(Typed(a))));
        }
        let cells = row![self.account_label("vault-notes", p), field].spacing(design::ROW_GAP);
        let hovered = e.hovered == Some(NOTES);
        let row = container(cells)
            .padding(design::ACCOUNT_NOTES_PADDING)
            .width(Fill)
            .height(Fill)
            .style(move |_| p.row(focused, hovered));
        mouse_area(row)
            .on_enter(msg(Msg::Hover(Some(NOTES))))
            .on_exit(msg(Msg::Hover(None)))
            .into()
    }

    /// Its message, and « Save Ctrl ↵ ».
    fn account_footer<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let left: Element<'a, Message> = match &e.footer {
            Some(message) => container(
                text(message)
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM)
                    .color(if e.saving { p.text_secondary } else { p.accent })
                    .wrapping(Wrapping::None),
            )
            .width(Fill)
            .clip(true)
            .into(),
            None => space::horizontal().into(),
        };
        let save = row![
            text(self.i18n.t("snippet-editor-save"))
                .size(design::HINT_SIZE)
                .font(INTER_MEDIUM)
                .color(if e.saving {
                    p.text_muted
                } else if e.save_hovered {
                    p.accent
                } else {
                    p.text
                }),
            Self::keycap("Ctrl".to_owned(), p),
            Self::keycap("↵".to_owned(), p),
        ]
        .spacing(design::EDITOR_SMALL_GAP)
        .align_y(alignment::Vertical::Center);
        let save = mouse_area(save)
            .on_press(msg(Msg::Save))
            .on_enter(msg(Msg::HoverSave(true)))
            .on_exit(msg(Msg::HoverSave(false)))
            .interaction(mouse::Interaction::Pointer);
        container(
            row![left, save]
                .spacing(design::EDITOR_COLUMN_GAP)
                .align_y(alignment::Vertical::Center),
        )
        .padding(
            Padding::ZERO
                .left(design::INPUT_PADDING_X)
                .right(design::INPUT_PADDING_X),
        )
        .height(design::EDITOR_FOOTER_HEIGHT)
        .center_y(design::EDITOR_FOOTER_HEIGHT)
        .into()
    }
}

#[cfg(test)]
impl Editor {
    pub fn draft_now(&self) -> Draft {
        self.current()
    }

    pub fn is_new(&self) -> bool {
        self.id.is_none()
    }

    pub fn row(&self) -> usize {
        self.focus
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn footer(&self) -> Option<&str> {
        self.footer.as_deref()
    }
}
