//! The screen asking for the master password: opening the vault, creating
//! it, changing the password. Laid out like the arguments of a snippet (`snippet_args`): a header,
//! one row per field, and what there is to say under them.
//!
//! The fields are always hidden: only the password of an account can be
//! shown, in the editor. While the screen is open, the keyword expansion
//! does not look at the keys.

use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::text::Wrapping;
use iced::widget::{
    Id, column, container, mouse_area, operation, row, space, svg, text, text_input,
};
use iced::{Element, Fill, Font, Length, Padding, Task, alignment};

use flair_core::result::BuiltinIcon;
use flair_platform::expansion::Suspension;
use flair_vault::generate::{self, Passphrase};
use flair_vault::{BACKUPS_DIR, MIN_MASTER_LEN, SecretText, Session};

use super::super::view::{INTER, INTER_MEDIUM, MONO};
use super::super::{Flair, Message};
use super::commands::Outdated;
use super::{Failure, Msg, work};
use crate::assets;
use crate::design;
use crate::style::Palette;

/// Below this length, a password not made by Flair gets a warning.
const SHORT_MASTER: usize = 20;

const DAMAGED: Failure = Failure("vault-damaged");
const WRONG_PASSWORD: Failure = Failure("vault-wrong-password");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The master password of the vault.
    Unlock,
    /// A new master password, twice.
    Create,
    /// The current one, then the new one, twice. The vault may be closed.
    Change,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Unlock => "vault-unlock-title",
            Self::Create => "vault-create-title",
            Self::Change => "vault-change-title",
        }
    }

    /// Label and placeholder of each field.
    fn fields(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Unlock => &[("vault-master", "vault-master-placeholder")],
            Self::Create => &[
                ("vault-master", "vault-master-placeholder"),
                ("vault-confirm", "vault-confirm-placeholder"),
            ],
            Self::Change => &[
                ("vault-master-old", "vault-master-placeholder"),
                ("vault-master-new", "vault-master-new-placeholder"),
                ("vault-confirm", "vault-confirm-placeholder"),
            ],
        }
    }

    /// `↵ Ouvrir`
    fn action(self) -> &'static str {
        match self {
            Self::Unlock => "action-open",
            Self::Create => "action-create",
            Self::Change => "action-edit",
        }
    }

    /// While the key is computed.
    fn working(self) -> &'static str {
        match self {
            Self::Unlock => "vault-opening",
            Self::Create => "vault-creating",
            Self::Change => "vault-changing",
        }
    }

    /// `Entrée à nouveau : créer le coffre`
    fn confirm(self) -> &'static str {
        match self {
            Self::Change => "vault-change-confirm",
            _ => "vault-create-confirm",
        }
    }

    /// A master password is being chosen: the fields of the new one.
    fn chooses(self) -> bool {
        self != Self::Unlock
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Typing,
    /// A second `Enter` creates the vault: nobody can recover the password.
    Confirming,
    /// The key is being computed: one attempt at a time.
    Working,
    Failed(Failure),
}

/// The screen itself.
pub struct Gate {
    kind: Kind,
    values: Vec<SecretText>,
    /// The field with the focus.
    focus: usize,
    pub(super) hovered: Option<usize>,
    step: Step,
    caps_lock: bool,
    /// The phrase proposed, in clear, to be typed again.
    phrase: Option<SecretText>,
    /// Dropped with the screen: the expansion looks at the keys again.
    _muted: Suspension,
}

impl Gate {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            values: vec![SecretText::default(); kind.fields().len()],
            focus: 0,
            hovered: None,
            step: Step::Typing,
            caps_lock: false,
            phrase: None,
            _muted: flair_platform::expansion::mute_keywords(),
        }
    }

    pub(in crate::ui) fn focused_field(&self) -> Id {
        field_id(self.focus)
    }

    /// The phrase proposed is on the screen.
    pub(super) fn shows_phrase(&self) -> bool {
        self.phrase.is_some() && !matches!(self.step, Step::Working | Step::Confirming)
    }

    /// The new master password and its confirmation.
    fn chosen(&self) -> Option<(&SecretText, &SecretText)> {
        match &self.values[..] {
            [.., new, again] if self.kind.chooses() => Some((new, again)),
            _ => None,
        }
    }

    /// What is wrong with the new password, and the field to correct.
    fn problem(&self) -> Option<(Failure, usize)> {
        let (new, again) = self.chosen()?;
        let last = self.values.len() - 1;
        if new.expose().chars().count() < MIN_MASTER_LEN {
            Some((Failure("vault-too-short"), last - 1))
        } else if new != again {
            Some((Failure("vault-mismatch"), last))
        } else {
            None
        }
    }

    /// Long enough to be accepted, short enough to be guessed.
    fn is_short(&self) -> bool {
        self.chosen().is_some_and(|(new, _)| {
            let len = new.expose().chars().count();
            (MIN_MASTER_LEN..SHORT_MASTER).contains(&len) && self.phrase.as_ref() != Some(new)
        })
    }
}

/// Id of a field.
fn field_id(index: usize) -> Id {
    Id::from(format!("vault-gate-{index}"))
}

/// A line under the fields.
struct Note {
    text: String,
    accent: bool,
    font: Font,
}

impl Flair {
    pub(in crate::ui) fn open_gate(&mut self, kind: Kind) -> Task<Message> {
        self.vault.gate = Some(Box::new(Gate::new(kind)));
        self.read_caps_lock();
        Task::batch([operation::focus(field_id(0)), self.resize()])
    }

    fn close_gate(&mut self) -> Task<Message> {
        self.vault.gate = None;
        self.vault.waiting = None;
        self.back_to_search()
    }

    fn read_caps_lock(&mut self) {
        if let Some(gate) = self.vault.gate.as_deref_mut() {
            gate.caps_lock = !cfg!(test) && flair_platform::input::caps_lock();
        }
    }

    pub(super) fn gate_input(&mut self, index: usize, value: SecretText) -> Task<Message> {
        self.read_caps_lock();
        let Some(gate) = self.vault.gate.as_deref_mut() else {
            return Task::none();
        };
        if gate.step == Step::Working {
            return Task::none();
        }
        if let Some(field) = gate.values.get_mut(index) {
            *field = value;
            gate.focus = index;
            gate.step = Step::Typing;
        }
        self.resize()
    }

    /// A click on the row of a field focuses it.
    pub(in crate::ui) fn gate_clicked(&mut self) -> Task<Message> {
        match self.vault.gate.as_deref().and_then(|g| g.hovered) {
            Some(field) => self.focus_gate(field),
            None => Task::none(),
        }
    }

    fn focus_gate(&mut self, index: usize) -> Task<Message> {
        if let Some(gate) = self.vault.gate.as_deref_mut() {
            gate.focus = index;
        }
        Task::batch([operation::focus(field_id(index)), self.resize()])
    }

    pub(in crate::ui) fn gate_key(&mut self, key: &Key, modifiers: Modifiers) -> Task<Message> {
        let Some(gate) = self.vault.gate.as_deref() else {
            return Task::none();
        };
        let (focus, count) = (gate.focus, gate.values.len());
        match key.as_ref() {
            Key::Named(Named::Escape) => self.close_gate(),
            Key::Named(Named::CapsLock) => {
                self.read_caps_lock();
                self.resize()
            }
            Key::Named(Named::Tab) if modifiers.shift() => {
                self.focus_gate((focus + count - 1) % count)
            }
            Key::Named(Named::Tab) => self.focus_gate((focus + 1) % count),
            Key::Named(Named::ArrowDown) if focus + 1 < count => self.focus_gate(focus + 1),
            Key::Named(Named::ArrowUp) if focus > 0 => self.focus_gate(focus - 1),
            Key::Named(Named::Enter) if focus + 1 < count && !modifiers.control() => {
                self.focus_gate(focus + 1)
            }
            Key::Named(Named::Enter) => self.submit_gate(),
            Key::Character("g" | "G") if modifiers.control() => self.propose_phrase(),
            _ => Task::none(),
        }
    }

    /// `Ctrl+G`: words drawn at random, shown, and to be typed again.
    fn propose_phrase(&mut self) -> Task<Message> {
        let french = self.i18n.lang() == flair_core::i18n::Lang::Fr;
        let Some(gate) = self.vault.gate.as_deref_mut() else {
            return Task::none();
        };
        if !gate.kind.chooses() || gate.step == Step::Working {
            return Task::none();
        }
        match generate::passphrase(&Passphrase::default(), &flair_vault::words::list(french)) {
            Ok(phrase) => {
                gate.phrase = Some(phrase);
                gate.step = Step::Typing;
                // The new password, whatever was typed before.
                let new = gate.values.len() - 2;
                for value in &mut gate.values[new..] {
                    *value = SecretText::default();
                }
                self.focus_gate(new)
            }
            Err(error) => {
                gate.step = Step::Failed(error.into());
                self.resize()
            }
        }
    }

    fn submit_gate(&mut self) -> Task<Message> {
        let path = self.vault.vault.file();
        let session = self.vault.vault.session();
        let closings = self.vault.closings;
        let Some(gate) = self.vault.gate.as_deref_mut() else {
            return Task::none();
        };
        match gate.step {
            Step::Working => return Task::none(),
            // Nothing else to try: the copies are the way out.
            Step::Failed(DAMAGED) => return self.show_backups(),
            Step::Typing | Step::Confirming | Step::Failed(_) => {}
        }
        if let Some((failure, field)) = gate.problem() {
            gate.step = Step::Failed(failure);
            return self.focus_gate(field);
        }
        if gate.values[0].is_empty() {
            return if gate.focus == 0 {
                Task::none()
            } else {
                self.focus_gate(0)
            };
        }
        if gate.kind.chooses() && gate.step != Step::Confirming {
            gate.step = Step::Confirming;
            return self.resize();
        }
        gate.step = Step::Working;
        let master = gate.values[0].clone();
        let task = match gate.kind {
            Kind::Unlock => work(
                move || {
                    let opened = Session::open(&path, &master);
                    (closings, opened.map_err(Failure::from))
                },
                Msg::Opened,
            ),
            Kind::Create => work(
                move || (closings, create(&path, &master).map_err(Failure::from)),
                Msg::Opened,
            ),
            Kind::Change => {
                let new = gate.values[1].clone();
                let change = move || -> Result<Session, flair_vault::VaultError> {
                    let session = match session {
                        Some(session) => session,
                        None => Session::open(&path, &master)?,
                    };
                    session.change_master(&master, &new)?;
                    Ok(session)
                };
                work(
                    move || (closings, change().map_err(Failure::from)),
                    Msg::Changed,
                )
            }
        };
        Task::batch([task, self.resize()])
    }

    /// `changed`: with a new master password.
    pub(super) fn gate_opened(
        &mut self,
        closings: u32,
        result: Result<Session, Failure>,
        changed: bool,
    ) -> Task<Message> {
        match result {
            // The session was locked meanwhile.
            Ok(_) if closings != self.vault.closings => {
                self.vault.vault.set_old_copies(changed);
                Task::none()
            }
            Ok(session) => {
                tracing::info!(changed, "vault open");
                // Even when Flair was hidden meanwhile: the password was
                // right.
                self.vault.vault.open(session);
                self.vault.looked = true;
                self.vault.gate = None;
                self.vault_used();
                self.guard_vault();
                if changed {
                    return self.ask_about_copies(Outdated::Master);
                }
                match self.vault.waiting.take() {
                    Some(password) if self.visible => self.new_account(String::new(), password),
                    _ => self.back_to_search(),
                }
            }
            Err(failure) => {
                let Some(gate) = self.vault.gate.as_deref_mut() else {
                    return Task::none();
                };
                gate.step = Step::Failed(failure);
                if failure == WRONG_PASSWORD {
                    gate.focus = 0;
                }
                let field = gate.focused_field();
                Task::batch([
                    // To type it again over the wrong one.
                    operation::focus(field.clone()),
                    operation::select_all(field),
                    self.resize(),
                ])
            }
        }
    }

    /// The folder of the backup copies, or the one of the vault.
    fn show_backups(&mut self) -> Task<Message> {
        let file = self.vault.vault.file();
        let folder = file.parent().unwrap_or(&file);
        let backups = folder.join(BACKUPS_DIR);
        let shown = if backups.is_dir() { &backups } else { folder };
        if let Err(e) = flair_platform::open::open_path(shown) {
            tracing::error!(kind = %e.kind(), "cannot show the backups of the vault");
        }
        self.hide()
    }

    fn gate_notes(&self, gate: &Gate) -> Vec<Note> {
        let note = |text: String, accent: bool| Note {
            text,
            accent,
            font: INTER,
        };
        let t = |id: &str| self.i18n.t(id);
        let mut notes = Vec::new();
        match gate.step {
            Step::Typing => {}
            Step::Working => notes.push(note(t(gate.kind.working()), false)),
            Step::Confirming => {
                notes.push(note(t("vault-create-warning"), true));
                notes.push(note(t(gate.kind.confirm()), false));
            }
            Step::Failed(Failure(id)) => {
                let count = MIN_MASTER_LEN.to_string();
                notes.push(note(self.i18n.t_args(id, &[("count", &count)]), true));
                if gate.step == Step::Failed(DAMAGED) {
                    notes.push(note(format!("↵ {}", t("vault-see-backups")), false));
                }
            }
        }
        if gate.caps_lock {
            notes.push(note(t("vault-caps-lock"), true));
        }
        if gate.is_short() && gate.step != Step::Working {
            notes.push(note(t("vault-short-warning"), false));
        }
        if gate.kind.chooses() && !matches!(gate.step, Step::Working | Step::Confirming) {
            if let Some(phrase) = &gate.phrase {
                notes.push(Note {
                    text: phrase.expose().to_owned(),
                    accent: false,
                    font: MONO,
                });
                notes.push(note(t("vault-phrase-again"), false));
            } else {
                notes.push(note(t("vault-propose-phrase"), false));
            }
        }
        notes
    }

    /// Lines of the notes once wrapped, and with the space between them.
    fn gate_lines(&self, gate: &Gate) -> usize {
        self.gate_notes(gate)
            .iter()
            .map(|n| {
                super::super::fit::wrapped_lines(
                    &n.text,
                    n.font,
                    design::TITLE_SIZE,
                    design::ARGS_PREVIEW_LINE_HEIGHT,
                    design::args_preview_width(),
                )
            })
            .sum()
    }

    pub(in crate::ui) fn gate_height(&self, gate: &Gate) -> f32 {
        let lines = self.gate_lines(gate);
        design::args_window_height(
            gate.values.iter().map(|_| design::ROW_HEIGHT_SINGLE),
            (lines > 0).then_some(lines),
        )
    }

    pub(in crate::ui) fn gate_view<'a>(
        &'a self,
        gate: &'a Gate,
        p: Palette,
    ) -> Element<'a, Message> {
        let icon = svg(assets::builtin(BuiltinIcon::Key))
            .width(design::LOGO_SIZE)
            .height(design::LOGO_SIZE)
            .style(move |_, _| Palette::tint(p.accent));
        let title = text(self.i18n.t(gate.kind.title()))
            .size(design::INPUT_TEXT_SIZE)
            .font(INTER_MEDIUM)
            .color(p.text)
            .wrapping(Wrapping::None);
        let sides = |inset: f32| Padding::ZERO.left(inset).right(inset);
        let header = container(
            row![icon, title]
                .spacing(design::INPUT_GAP)
                .align_y(alignment::Vertical::Center),
        )
        .padding(sides(design::INPUT_PADDING_X))
        .width(Fill)
        .height(design::INPUT_HEIGHT)
        .center_y(design::INPUT_HEIGHT);
        let separator = || {
            container(space())
                .width(Fill)
                .height(design::SEPARATOR_HEIGHT)
                .style(move |_| p.separator())
        };

        let count = gate.values.len();
        let working = gate.step == Step::Working;
        let rows = gate.kind.fields().iter().zip(&gate.values).enumerate().map(
            |(i, ((label, placeholder), value))| -> Element<'a, Message> {
                let focused = i == gate.focus;
                let label = text(self.i18n.t(label))
                    .size(design::TITLE_SIZE)
                    .font(INTER_MEDIUM)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::None);
                let mut field = text_input(&self.i18n.t(placeholder), value.expose())
                    .id(field_id(i))
                    .secure(true)
                    .size(design::TITLE_SIZE)
                    .font(INTER)
                    .padding(0)
                    .style(move |_, _| p.input());
                if !working {
                    field = field.on_input(move |v| Message::Vault(Msg::Input(i, v.into())));
                }
                let mut cells = row![
                    container(label).width(design::ARGS_LABEL_WIDTH).clip(true),
                    field
                ]
                .spacing(design::ROW_GAP)
                .align_y(alignment::Vertical::Center);
                if focused && !working {
                    let action = if i + 1 < count {
                        self.i18n.t("snippet-args-next")
                    } else {
                        self.i18n.t(gate.kind.action())
                    };
                    cells = cells.push(
                        text(format!("↵ {action}"))
                            .size(design::HINT_SIZE)
                            .font(INTER)
                            .color(p.text_secondary),
                    );
                }
                let hovered = gate.hovered == Some(i);
                let row = container(cells)
                    .padding(sides(design::ROW_PADDING))
                    .width(Fill)
                    .height(design::ROW_HEIGHT_SINGLE)
                    .center_y(Length::Fixed(design::ROW_HEIGHT_SINGLE))
                    .style(move |_| p.row(focused, hovered));
                mouse_area(row)
                    .on_enter(Message::Vault(Msg::Hover(Some(i))))
                    .on_exit(Message::Vault(Msg::Hover(None)))
                    .into()
            },
        );
        let list = column(rows).padding(design::LIST_PADDING);
        let mut screen = column![header, separator(), list];

        let notes = self.gate_notes(gate);
        if !notes.is_empty() {
            let notes = column(notes.into_iter().map(|n| {
                text(n.text)
                    .size(design::TITLE_SIZE)
                    .line_height(iced::widget::text::LineHeight::Absolute(
                        design::ARGS_PREVIEW_LINE_HEIGHT.into(),
                    ))
                    .font(n.font)
                    .color(if n.accent { p.accent } else { p.text_secondary })
                    .wrapping(Wrapping::WordOrGlyph)
                    .into()
            }));
            screen = screen.push(separator()).push(
                container(notes)
                    .padding(
                        sides(design::INPUT_PADDING_X)
                            .top(design::ARGS_PREVIEW_PADDING)
                            .bottom(design::ARGS_PREVIEW_PADDING),
                    )
                    .width(Fill),
            );
        }
        screen.into()
    }
}

/// A new vault. The tests use a fast key derivation.
fn create(path: &std::path::Path, master: &SecretText) -> Result<Session, flair_vault::VaultError> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    #[cfg(test)]
    return Session::create_for_tests(path, master);
    #[cfg(not(test))]
    Session::create(path, master)
}

#[cfg(test)]
impl Gate {
    pub fn focused_index(&self) -> usize {
        self.focus
    }

    pub fn values_len(&self) -> Vec<usize> {
        self.values.iter().map(|v| v.expose().len()).collect()
    }
}

#[cfg(test)]
impl Flair {
    pub fn gate_lines_text(&self, gate: &Gate) -> Vec<String> {
        self.gate_notes(gate).into_iter().map(|n| n.text).collect()
    }
}
