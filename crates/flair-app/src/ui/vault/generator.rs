//! The generator page: a password or a passphrase drawn at random, in
//! clear, with its settings (section 4.4 of the vault spec). Opened from the
//! editor of an account, or alone (`> vault generate`), without opening the
//! vault.
//!
//! The page holds its active row itself and changes its value with the
//! keys: the widgets never have the focus. The result is written nowhere,
//! and is erased when Flair hides.

use iced::keyboard::key::{Named, Physical};
use iced::keyboard::{Key, Modifiers};
use iced::widget::text::{LineHeight, Span, Wrapping};
use iced::widget::{
    column, container, mouse_area, rich_text, row, slider, space, span, svg, text, toggler, tooltip,
};
use iced::{Element, Fill, Font, Padding, Pixels, Task, alignment, mouse};

use flair_core::settings::config::{GeneratorConfig, GeneratorMode, Separator};
use flair_vault::SecretText;
use flair_vault::generate::{self, Characters, LENGTHS, Passphrase, Strength, WORDS};

use super::super::key_guard::{ctrl_letter, keep_keys};
use super::super::view::{INTER, INTER_MEDIUM, MONO};
use super::super::{Flair, Message, fit};
use super::Failure;
use crate::assets::{self, EditorIcon};
use crate::design;
use crate::style::Palette;

/// Rows of the page: the tabs, then the settings of the tab.
const ROWS: usize = 1 + design::GENERATOR_ROWS;

/// `←` and `→` with `Shift`.
const BIG_STEP: u8 = 5;

#[derive(Debug, Clone)]
pub enum Msg {
    Set(Setting),
    Hover(Option<usize>),
    HoverButton(bool),
    New,
    Copy,
    Use,
    Back,
}

/// A setting changed with the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Mode(GeneratorMode),
    /// Characters, or words.
    Count(u8),
    /// The switches of the rows.
    Switch(usize, bool),
    Separator(Separator),
}

/// The page itself.
pub struct Generator {
    /// Opened alone: its result is not for an account being edited.
    alone: bool,
    config: GeneratorConfig,
    row: usize,
    hovered: Option<usize>,
    button_hovered: bool,
    result: Result<SecretText, Failure>,
    /// Lines of the result in the window.
    lines: usize,
    /// `Mot de passe copié…`
    message: Option<String>,
    words: Vec<&'static str>,
}

impl Generator {
    fn new(alone: bool, config: GeneratorConfig, french: bool) -> Self {
        let mut page = Self {
            alone,
            config,
            row: 1,
            hovered: None,
            button_hovered: false,
            result: Ok(SecretText::default()),
            lines: 1,
            message: None,
            words: flair_vault::words::list(french),
        };
        page.draw();
        page
    }

    /// Whether the page goes away with the window: a page of the editor
    /// waits with it.
    pub(super) fn alone(&self) -> bool {
        self.alone
    }

    fn characters(&self) -> Characters {
        let c = &self.config;
        Characters {
            length: c.length,
            symbols: c.symbols,
            uppercase: c.uppercase,
            digits: c.digits,
            avoid_ambiguous: c.avoid_ambiguous,
        }
    }

    fn passphrase(&self) -> Passphrase {
        let c = &self.config;
        Passphrase {
            words: c.words,
            separator: c.separator.as_str().to_owned(),
            capitalize: c.capitalize,
            add_digit: c.add_digit,
        }
    }

    fn bits(&self) -> f64 {
        match self.config.mode {
            GeneratorMode::Characters => self.characters().bits(),
            GeneratorMode::Words => self.passphrase().bits(),
        }
    }

    /// Another result.
    pub(super) fn draw(&mut self) {
        self.message = None;
        self.result = match self.config.mode {
            GeneratorMode::Characters => generate::password(&self.characters()),
            GeneratorMode::Words => generate::passphrase(&self.passphrase(), &self.words),
        }
        .map_err(Failure::from);
        self.lines = match &self.result {
            Ok(result) => fit::wrapped_lines(
                result.expose(),
                MONO,
                design::GENERATOR_RESULT_SIZE,
                design::GENERATOR_RESULT_LINE,
                design::generator_result_width(),
            ),
            Err(_) => 1,
        };
    }

    /// Erases the result: Flair hides.
    pub(super) fn erase(&mut self) {
        self.result = Ok(SecretText::default());
        self.message = None;
    }

    /// Changes a setting; true if it was another value.
    fn set(&mut self, setting: Setting) -> bool {
        let before = self.config.clone();
        let c = &mut self.config;
        match (setting, c.mode) {
            (Setting::Mode(mode), _) => c.mode = mode,
            (Setting::Count(n), GeneratorMode::Characters) => {
                c.length = n.clamp(*LENGTHS.start(), *LENGTHS.end());
            }
            (Setting::Count(n), GeneratorMode::Words) => {
                c.words = n.clamp(*WORDS.start(), *WORDS.end());
            }
            (Setting::Separator(separator), _) => c.separator = separator,
            (Setting::Switch(row, on), mode) => match (mode, row) {
                (GeneratorMode::Characters, 2) => c.symbols = on,
                (GeneratorMode::Characters, 3) => c.uppercase = on,
                (GeneratorMode::Characters, 4) => c.digits = on,
                (GeneratorMode::Words, 3) => c.capitalize = on,
                (GeneratorMode::Words, 4) => c.add_digit = on,
                _ => {}
            },
        }
        *c != before
    }

    /// The switch of a row, if it has one.
    fn switch(&self, row: usize) -> Option<bool> {
        let c = &self.config;
        match (c.mode, row) {
            (GeneratorMode::Characters, 2) => Some(c.symbols),
            (GeneratorMode::Characters, 3) => Some(c.uppercase),
            (GeneratorMode::Characters, 4) => Some(c.digits),
            (GeneratorMode::Words, 3) => Some(c.capitalize),
            (GeneratorMode::Words, 4) => Some(c.add_digit),
            _ => None,
        }
    }

    /// What `←` (or `→`) changes on the active row.
    fn step(&self, forward: bool, big: bool) -> Option<Setting> {
        let c = &self.config;
        let words = c.mode == GeneratorMode::Words;
        match self.row {
            0 => Some(Setting::Mode(if forward {
                GeneratorMode::Words
            } else {
                GeneratorMode::Characters
            })),
            1 => {
                let by = if big { BIG_STEP } else { 1 };
                let count = if words { c.words } else { c.length };
                Some(Setting::Count(if forward {
                    count.saturating_add(by)
                } else {
                    count.saturating_sub(by)
                }))
            }
            2 if words => {
                let all = Separator::ALL;
                let at = all.iter().position(|s| *s == c.separator).unwrap_or(0);
                let next = if forward {
                    (at + 1).min(all.len() - 1)
                } else {
                    at.saturating_sub(1)
                };
                Some(Setting::Separator(all[next]))
            }
            row => self.switch(row).map(|_| Setting::Switch(row, forward)),
        }
    }

    /// What changed since `saved`, as settings to write.
    fn changes(&self, saved: &GeneratorConfig) -> Vec<(&'static str, toml::Value)> {
        let (new, old) = (&self.config, saved);
        let int = |n: u8| toml::Value::Integer(i64::from(n));
        let mode = |m: GeneratorMode| {
            toml::Value::String(
                match m {
                    GeneratorMode::Characters => "characters",
                    GeneratorMode::Words => "words",
                }
                .into(),
            )
        };
        let separator = |s: Separator| {
            toml::Value::String(
                match s {
                    Separator::Dash => "dash",
                    Separator::Dot => "dot",
                    Separator::Underscore => "underscore",
                    Separator::Space => "space",
                }
                .into(),
            )
        };
        let flag = toml::Value::Boolean;
        [
            ("vault.generator.mode", mode(new.mode), mode(old.mode)),
            ("vault.generator.length", int(new.length), int(old.length)),
            (
                "vault.generator.symbols",
                flag(new.symbols),
                flag(old.symbols),
            ),
            (
                "vault.generator.uppercase",
                flag(new.uppercase),
                flag(old.uppercase),
            ),
            ("vault.generator.digits", flag(new.digits), flag(old.digits)),
            ("vault.generator.words", int(new.words), int(old.words)),
            (
                "vault.generator.separator",
                separator(new.separator),
                separator(old.separator),
            ),
            (
                "vault.generator.capitalize",
                flag(new.capitalize),
                flag(old.capitalize),
            ),
            (
                "vault.generator.add_digit",
                flag(new.add_digit),
                flag(old.add_digit),
            ),
        ]
        .into_iter()
        .filter(|(_, new, old)| new != old)
        .map(|(key, new, _)| (key, new))
        .collect()
    }
}

fn msg(m: Msg) -> Message {
    Message::Vault(super::Msg::Generator(m))
}

/// The arrows are for the page, not for the slider under the pointer.
fn any_key(_: &Key, _: Physical, _: Modifiers) -> bool {
    true
}

impl Flair {
    /// Opens the page: `alone`, or for the account being edited.
    pub(in crate::ui) fn open_generator(&mut self, alone: bool) -> Task<Message> {
        let french = self.i18n.lang() == flair_core::i18n::Lang::Fr;
        self.vault.generator = Some(Box::new(Generator::new(
            alone,
            self.config.vault.generator.clone(),
            french,
        )));
        Task::batch([
            self.resize(),
            // No field here: the keys are for the page.
            iced::widget::operation::focus(iced::widget::Id::new("vault-generator")),
        ])
    }

    /// Leaves the page: back to the account, or to the search.
    pub(super) fn leave_generator(&mut self) -> Task<Message> {
        self.save_generator();
        let Some(page) = self.vault.generator.take() else {
            return Task::none();
        };
        if page.alone {
            self.back_to_search()
        } else {
            Task::batch([self.resize(), self.focus_main()])
        }
    }

    /// Writes the settings changed on the page.
    pub(super) fn save_generator(&mut self) {
        let Some(page) = self.vault.generator.as_deref() else {
            return;
        };
        let changes = page.changes(&self.config.vault.generator);
        if changes.is_empty() {
            return;
        }
        self.config.vault.generator = page.config.clone();
        if let Err(e) = flair_core::settings::edit::set_all_in_file(&self.config_path, &changes) {
            tracing::error!("cannot save the settings of the generator: {e}");
        }
    }

    pub(super) fn on_generator(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Set(setting) => {
                let Some(page) = self.vault.generator.as_deref_mut() else {
                    return Task::none();
                };
                if page.set(setting) {
                    page.draw();
                }
                self.resize()
            }
            Msg::Hover(row) => {
                if let Some(page) = self.vault.generator.as_deref_mut() {
                    page.hovered = row;
                }
                Task::none()
            }
            Msg::HoverButton(over) => {
                if let Some(page) = self.vault.generator.as_deref_mut() {
                    page.button_hovered = over;
                }
                Task::none()
            }
            Msg::New => {
                if let Some(page) = self.vault.generator.as_deref_mut() {
                    page.draw();
                }
                self.resize()
            }
            Msg::Copy => {
                self.copy_generated();
                Task::none()
            }
            Msg::Use => self.use_generated(),
            Msg::Back => self.leave_generator(),
        }
    }

    /// The row under the pointer becomes the active one.
    pub(in crate::ui) fn generator_clicked(&mut self) -> Task<Message> {
        if let Some(page) = self.vault.generator.as_deref_mut()
            && let Some(row) = page.hovered
        {
            page.row = row;
        }
        Task::none()
    }

    fn copy_generated(&mut self) -> bool {
        let Some(Ok(result)) = self.vault.generator.as_deref().map(|p| p.result.clone()) else {
            return false;
        };
        let copied = self.copy_secret(result);
        let message = self.copied_message(copied);
        if let Some(page) = self.vault.generator.as_deref_mut() {
            page.message = Some(message);
        }
        copied
    }

    /// `Enter`: into the account being edited; alone, copied.
    fn use_generated(&mut self) -> Task<Message> {
        let Some(page) = self.vault.generator.as_deref() else {
            return Task::none();
        };
        if page.alone {
            if self.copy_generated() {
                self.save_generator();
                self.vault.generator = None;
                return self.hide();
            }
            return Task::none();
        }
        let Ok(result) = page.result.clone() else {
            return Task::none();
        };
        self.set_account_password(result);
        self.leave_generator()
    }

    /// `Ctrl+Enter`, the page opened alone: a new account with the result.
    fn account_from_generated(&mut self) -> Task<Message> {
        let Some(Ok(result)) = self.vault.generator.as_deref().map(|p| p.result.clone()) else {
            return Task::none();
        };
        self.save_generator();
        self.vault.generator = None;
        self.new_account(String::new(), result)
    }

    pub(in crate::ui) fn generator_key(
        &mut self,
        key: &Key,
        physical: Physical,
        modifiers: Modifiers,
    ) -> Task<Message> {
        self.vault_used();
        let Some(page) = self.vault.generator.as_deref_mut() else {
            return Task::none();
        };
        match ctrl_letter(key, physical, modifiers) {
            Some('g') => return self.on_generator(Msg::New),
            Some('c') => return self.on_generator(Msg::Copy),
            _ => {}
        }
        let ctrl = modifiers.control();
        let setting = match key.as_ref() {
            Key::Named(Named::Escape) => return self.leave_generator(),
            Key::Named(Named::Enter) if ctrl && page.alone => {
                return self.account_from_generated();
            }
            Key::Named(Named::Enter) => return self.use_generated(),
            Key::Named(Named::ArrowDown) => {
                page.row = (page.row + 1).min(ROWS - 1);
                None
            }
            Key::Named(Named::ArrowUp) => {
                page.row = page.row.saturating_sub(1);
                None
            }
            Key::Named(Named::Tab) => {
                let by = if modifiers.shift() { ROWS - 1 } else { 1 };
                page.row = (page.row + by) % ROWS;
                None
            }
            Key::Named(Named::ArrowLeft) => page.step(false, modifiers.shift()),
            Key::Named(Named::ArrowRight) => page.step(true, modifiers.shift()),
            Key::Named(Named::Space) => page
                .switch(page.row)
                .map(|on| Setting::Switch(page.row, !on)),
            _ => None,
        };
        match setting {
            Some(setting) => self.on_generator(Msg::Set(setting)),
            None => Task::none(),
        }
    }

    pub(in crate::ui) fn generator_height(&self, page: &Generator) -> f32 {
        design::generator_window_height(page.lines).min(design::max_window_height())
    }

    pub(in crate::ui) fn generator_view<'a>(
        &'a self,
        page: &'a Generator,
        p: Palette,
    ) -> Element<'a, Message> {
        let gap = |height: f32| space().height(height);
        let body = column![
            gap(design::GENERATOR_PADDING_TOP),
            self.generated(page, p),
            gap(design::EDITOR_SMALL_GAP),
            self.generated_strength(page, p),
            gap(design::GENERATOR_GAP),
            self.generator_button(page, p),
            gap(design::GENERATOR_GAP),
            self.generator_tabs(page, p),
            gap(design::LIST_PADDING),
        ]
        .padding(
            Padding::ZERO
                .left(design::GENERATOR_PADDING_X)
                .right(design::GENERATOR_PADDING_X),
        );
        let rows = column((1..ROWS).map(|row| self.generator_row(page, row, p))).padding(
            Padding::ZERO
                .left(design::LIST_PADDING)
                .right(design::LIST_PADDING),
        );
        let content = column![
            self.vault_header(self.i18n.t("vault-generator"), msg(Msg::Back), p),
            container(space())
                .width(Fill)
                .height(design::SEPARATOR_HEIGHT)
                .style(move |_| p.separator()),
            body,
            rows
        ];
        keep_keys(content, any_key).into()
    }

    /// The result, its digits and symbols told apart, and its two buttons.
    fn generated<'a>(&'a self, page: &'a Generator, p: Palette) -> Element<'a, Message> {
        let result: Element<'a, Message> = match &page.result {
            Ok(result) => {
                let spans: Vec<Span<'a, (), Font>> = runs(result.expose())
                    .map(|(kind, part)| {
                        span(part).color(match kind {
                            Kind::Letter => p.text,
                            Kind::Digit => p.accent,
                            Kind::Symbol => p.text_secondary,
                        })
                    })
                    .collect();
                rich_text(spans)
                    .font(MONO)
                    .size(design::GENERATOR_RESULT_SIZE)
                    .line_height(LineHeight::Absolute(Pixels(design::GENERATOR_RESULT_LINE)))
                    .wrapping(Wrapping::WordOrGlyph)
                    .into()
            }
            Err(Failure(id)) => text(self.i18n.t(id))
                .size(design::TITLE_SIZE)
                .font(INTER)
                .color(p.accent)
                .into(),
        };
        let height = design::generator_result_height(page.lines);
        let copy = self.icon_button(EditorIcon::Copy, "vault-copy", msg(Msg::Copy), p);
        let new = self.icon_button(EditorIcon::Refresh, "vault-another", msg(Msg::New), p);
        row![
            container(result)
                .width(Fill)
                .height(height)
                .center_y(height)
                .padding(Padding::from([
                    design::GENERATOR_RESULT_PADDING_Y + design::BORDER_WIDTH,
                    design::GENERATOR_RESULT_PADDING_X + design::BORDER_WIDTH,
                ]))
                .clip(true)
                .style(move |_| p.field(false)),
            row![copy, new].spacing(design::EDITOR_SMALL_GAP)
        ]
        .spacing(design::GENERATOR_GAP)
        .align_y(alignment::Vertical::Center)
        .into()
    }

    fn generated_strength<'a>(&'a self, page: &'a Generator, p: Palette) -> Element<'a, Message> {
        let bits = page.bits();
        let strength = Strength::of(bits);
        let strong = strength >= Strength::Strong;
        let (icon, color) = if strong {
            (EditorIcon::ShieldCheck, p.accent)
        } else {
            (EditorIcon::ShieldAlert, p.text_secondary)
        };
        let label = self.i18n.t(match strength {
            Strength::Weak => "vault-strength-weak",
            Strength::Fair => "vault-strength-fair",
            Strength::Strong => "vault-strength-strong",
            Strength::VeryStrong => "vault-strength-very-strong",
        });
        let label = row![
            svg(assets::editor(icon))
                .width(design::EDITOR_TOOL_ICON)
                .height(design::EDITOR_TOOL_ICON)
                .style(move |_, _| Palette::tint(color)),
            text(label)
                .size(design::HINT_SIZE)
                .font(INTER_MEDIUM)
                .color(p.text_secondary)
        ]
        .spacing(design::EDITOR_SMALL_GAP)
        .align_y(alignment::Vertical::Center);
        let bits = self
            .i18n
            .t_args("vault-bits", &[("bits", &format!("{:.0}", bits.floor()))]);
        let label = self.tip(label, bits, p);
        let mut line = row![label, space::horizontal()]
            .height(design::GENERATOR_STRENGTH_HEIGHT)
            .align_y(alignment::Vertical::Center);
        if let Some(message) = &page.message {
            line = line.push(
                text(message)
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM)
                    .color(p.accent)
                    .wrapping(Wrapping::None),
            );
        }
        line.into()
    }

    fn generator_button<'a>(&'a self, page: &'a Generator, p: Palette) -> Element<'a, Message> {
        let label = self.i18n.t(if page.alone {
            "vault-copy-close"
        } else {
            "vault-use-password"
        });
        let hovered = page.button_hovered;
        let button = container(
            text(format!("{label}  ↵"))
                .size(design::TITLE_SIZE)
                .font(INTER_MEDIUM),
        )
        .center_x(Fill)
        .center_y(design::GENERATOR_BUTTON_HEIGHT)
        .style(move |_| p.button(hovered));
        mouse_area(button)
            .on_press(msg(Msg::Use))
            .on_enter(msg(Msg::HoverButton(true)))
            .on_exit(msg(Msg::HoverButton(false)))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }

    fn generator_tabs<'a>(&'a self, page: &'a Generator, p: Palette) -> Element<'a, Message> {
        let height = design::GENERATOR_TABS_HEIGHT - 2.0 * design::SEGMENT_PADDING;
        let tabs = [
            (GeneratorMode::Characters, "vault-tab-characters"),
            (GeneratorMode::Words, "vault-tab-words"),
        ]
        .map(|(mode, label)| {
            let chosen = page.config.mode == mode;
            let tab = container(
                text(self.i18n.t(label))
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM),
            )
            .center_x(Fill)
            .center_y(height)
            .style(move |_| p.segment(chosen));
            Element::from(
                mouse_area(tab)
                    .on_press(msg(Msg::Set(Setting::Mode(mode))))
                    .interaction(mouse::Interaction::Pointer),
            )
        });
        let active = page.row == 0;
        let tabs = container(row(tabs))
            .padding(design::SEGMENT_PADDING)
            .height(design::GENERATOR_TABS_HEIGHT)
            .style(move |_| p.segments(active));
        mouse_area(tabs)
            .on_enter(msg(Msg::Hover(Some(0))))
            .on_exit(msg(Msg::Hover(None)))
            .into()
    }

    /// One setting: its name, a hint, and what changes it.
    fn generator_row<'a>(
        &'a self,
        page: &'a Generator,
        index: usize,
        p: Palette,
    ) -> Element<'a, Message> {
        let config = &page.config;
        let words = config.mode == GeneratorMode::Words;
        let t = |id: &str| self.i18n.t(id);
        let (label, hint) = match (words, index) {
            (false, 1) => ("vault-length", String::new()),
            (false, 2) => ("vault-symbols", "! @ # $ % & *".to_owned()),
            (false, 3) => ("vault-uppercase", t("vault-uppercase-hint")),
            (false, _) => (
                "vault-digits",
                t(if config.avoid_ambiguous {
                    "vault-digits-hint"
                } else {
                    "vault-digits-hint-all"
                }),
            ),
            (true, 1) => ("vault-words", String::new()),
            (true, 2) => ("vault-separator", String::new()),
            (true, 3) => ("vault-capitalize", String::new()),
            (true, _) => ("vault-add-digit", String::new()),
        };
        let label = text(t(label))
            .size(design::TITLE_SIZE)
            .font(INTER)
            .color(p.text)
            .wrapping(Wrapping::None);
        let hint = text(hint)
            .size(design::HINT_SIZE)
            .font(INTER)
            .color(p.text_secondary)
            .wrapping(Wrapping::None);
        let mut cells = row![label, hint, space::horizontal()]
            .spacing(design::ROW_GAP)
            .align_y(alignment::Vertical::Center);
        cells = match index {
            1 => {
                let (range, count) = if words {
                    (WORDS, config.words)
                } else {
                    (LENGTHS, config.length)
                };
                let value = container(
                    text(count.to_string())
                        .size(design::TITLE_SIZE)
                        .font(INTER_MEDIUM)
                        .color(p.text),
                )
                .align_right(design::GENERATOR_VALUE_WIDTH);
                cells
                    .push(
                        slider(range, count, |n| msg(Msg::Set(Setting::Count(n))))
                            .width(design::GENERATOR_SLIDER_WIDTH)
                            .style(move |_, _| p.slider()),
                    )
                    .push(value)
            }
            2 if words => cells.push(self.separators(config.separator, p)),
            _ => {
                let on = page.switch(index).unwrap_or_default();
                cells.push(
                    toggler(on)
                        .on_toggle(move |on| msg(Msg::Set(Setting::Switch(index, on))))
                        .size(design::GENERATOR_TOGGLE_HEIGHT)
                        .style(move |_, _| p.toggler(on)),
                )
            }
        };
        let (active, hovered) = (page.row == index, page.hovered == Some(index));
        let row = container(cells)
            .padding(
                Padding::ZERO
                    .left(design::ROW_PADDING)
                    .right(design::ROW_PADDING),
            )
            .width(Fill)
            .height(design::GENERATOR_ROW_HEIGHT)
            .center_y(design::GENERATOR_ROW_HEIGHT)
            .style(move |_| p.row(active, hovered));
        mouse_area(row)
            .on_enter(msg(Msg::Hover(Some(index))))
            .on_exit(msg(Msg::Hover(None)))
            .into()
    }

    /// `[ - | . | _ | espace ]`
    fn separators<'a>(&'a self, chosen: Separator, p: Palette) -> Element<'a, Message> {
        let choices = Separator::ALL.map(|separator| {
            let label = match separator {
                Separator::Space => text(self.i18n.t("vault-space")).font(INTER),
                _ => text(separator.as_str()).font(MONO),
            };
            let chosen = separator == chosen;
            let choice = container(label.size(design::HINT_SIZE).wrapping(Wrapping::None))
                .center_x(design::GENERATOR_CHOICE_WIDTH)
                .center_y(design::GENERATOR_CHOICE_HEIGHT)
                .style(move |_| p.segment(chosen));
            Element::from(
                mouse_area(choice)
                    .on_press(msg(Msg::Set(Setting::Separator(separator))))
                    .interaction(mouse::Interaction::Pointer),
            )
        });
        container(row(choices))
            .padding(design::SEGMENT_PADDING / 2.0)
            .style(move |_| p.segments(false))
            .into()
    }

    /// A small button with an icon, brighter under the pointer, and what it
    /// does in a tooltip.
    pub(super) fn icon_button<'a>(
        &self,
        icon: EditorIcon,
        tip: &str,
        message: Message,
        p: Palette,
    ) -> Element<'a, Message> {
        let glyph = svg(assets::editor(icon))
            .width(design::EDITOR_TOOL_ICON)
            .height(design::EDITOR_TOOL_ICON)
            .style(move |_, status| {
                Palette::tint(if matches!(status, svg::Status::Hovered) {
                    p.text
                } else {
                    p.text_secondary
                })
            });
        let button = mouse_area(container(glyph).center(design::EDITOR_TOOL_SIZE))
            .on_press(message)
            .interaction(mouse::Interaction::Pointer);
        self.tip(button, self.i18n.t(tip), p)
    }

    /// `content`, and a text shown while the pointer is over it.
    fn tip<'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        tip: String,
        p: Palette,
    ) -> Element<'a, Message> {
        let tip = container(
            text(tip)
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(p.text)
                .wrapping(Wrapping::None),
        )
        .padding(design::EDITOR_POPUP_PADDING)
        .style(move |_| p.popup());
        tooltip(content, tip, tooltip::Position::Bottom)
            .gap(design::EDITOR_SMALL_GAP)
            .into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Letter,
    Digit,
    Symbol,
}

/// The parts of a result to draw in the same color.
fn runs(result: &str) -> impl Iterator<Item = (Kind, &str)> {
    let kind = |c: char| match c {
        c if c.is_alphabetic() => Kind::Letter,
        c if c.is_ascii_digit() => Kind::Digit,
        _ => Kind::Symbol,
    };
    let mut rest = result;
    std::iter::from_fn(move || {
        let first = kind(rest.chars().next()?);
        let end = rest.find(|c| kind(c) != first).unwrap_or(rest.len());
        let (part, after) = rest.split_at(end);
        rest = after;
        Some((first, part))
    })
}

#[cfg(test)]
impl Generator {
    pub fn result(&self) -> &str {
        self.result.as_ref().map_or("", SecretText::expose)
    }

    pub fn active(&self) -> usize {
        self.row
    }

    pub fn config(&self) -> &GeneratorConfig {
        &self.config
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_in_parts() {
        let parts: Vec<_> = runs("ab1^&Cd").collect();
        assert_eq!(
            parts,
            [
                (Kind::Letter, "ab"),
                (Kind::Digit, "1"),
                (Kind::Symbol, "^&"),
                (Kind::Letter, "Cd")
            ]
        );
        assert_eq!(runs("").count(), 0);
    }

    /// The longest result fits in the window where its size is fixed.
    #[test]
    fn the_longest_results_fit() {
        for mode in [GeneratorMode::Characters, GeneratorMode::Words] {
            for french in [true, false] {
                let config = GeneratorConfig {
                    mode,
                    length: *LENGTHS.end(),
                    words: *WORDS.end(),
                    ..GeneratorConfig::default()
                };
                let mut page = Generator::new(true, config, french);
                for _ in 0..50 {
                    page.draw();
                    assert!((2..=4).contains(&page.lines), "{}", page.lines);
                }
            }
        }
    }
}
