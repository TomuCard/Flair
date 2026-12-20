//! The body of the editor on a macro (macros spec, section 4.1): the fields
//! in one line, the code on the whole width as in a code editor: numbers
//! of the lines, the line of the cursor lit, the problems on their lines
//! (tinted, their message after the end).

use std::sync::Arc;

use flair_core::macros::complete::ItemKind;
use flair_core::macros::{Field, catalog, complete};
use iced::widget::text::LineHeight;
use iced::widget::text::Wrapping;
use iced::widget::{
    Id, column, container, mouse_area, opaque, row, scrollable, space, stack, text, text_editor,
    tooltip,
};
use iced::{Element, Fill, Font, Length, Padding, Pixels, alignment, font, mouse};

use super::highlight::{self, Highlighter};
use super::view::{CodeKeys, popup_area};
use super::{
    APP_FILTER_ID, CODE_SCROLL_ID, Editor, HOTKEY_ID, KEYWORD_ID, Listening, MacroPart, Mark, Msg,
    Popup, TEXT_ID,
};
use crate::design;
use crate::style::Palette;
use crate::ui::view::{INTER, MONO};
use crate::ui::{Flair, Message};

const INTER_SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..INTER
};

const MONO_SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..MONO
};

/// Top of the code field in the body, under the line of the fields.
const CODE_TOP: f32 = design::EDITOR_FIELD_HEIGHT + design::EDITOR_LABEL_GAP;

/// Height of the code field: the body less the fields and the console.
pub(super) fn code_height(console: bool) -> f32 {
    let console = if console {
        design::MACRO_CONSOLE_HEIGHT + design::EDITOR_LABEL_GAP
    } else {
        0.0
    };
    design::editor_body_height() - 2.0 * design::EDITOR_PADDING - CODE_TOP - console
}

/// Above the first line and under the last one.
const CODE_PAD: f32 = design::EDITOR_FIELD_PADDING;
/// From the left of the code field to the text.
const TEXT_LEFT: f32 = design::MACRO_GUTTER_WIDTH + design::MACRO_GUTTER_GAP;

/// Between the frame of the code and its scrolling area: the scrollbar
/// stays inside the rounded frame.
const CODE_INSET: f32 = 2.0;

/// The width the code is wrapped at.
pub(super) fn code_text_width() -> f32 {
    design::WINDOW_WIDTH - 2.0 * design::EDITOR_PADDING - 2.0 * CODE_INSET - TEXT_LEFT - CODE_PAD
}

/// The height of the scrolling area of the code.
pub(super) fn code_visible(console: bool) -> f32 {
    code_height(console) - 2.0 * CODE_INSET
}

/// Where the row `row` of the code starts, from the top of its content.
#[allow(clippy::cast_precision_loss)]
pub(super) fn row_top(row: usize) -> f32 {
    CODE_PAD + row as f32 * design::MACRO_CODE_LINE
}

/// The short description of a function: its first sentence.
fn first_sentence(text: &str) -> &str {
    text.split(". ")
        .next()
        .unwrap_or(text)
        .trim_end_matches('.')
}

fn msg(m: Msg) -> Message {
    Message::Editor(m)
}

impl Flair {
    pub(super) fn macro_body<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let keyword = self
            .one_line(
                KEYWORD_ID,
                self.i18n.t("macro-editor-keyword-placeholder"),
                &e.keyword,
                design::EDITOR_FIELD_PADDING,
                p,
            )
            .on_input(|v| msg(Msg::Keyword(v)));
        // Right of the icon and its chevron, in the name field.
        let after_icon = design::EDITOR_FIELD_PADDING
            + design::EDITOR_ICON_SIZE
            + design::EDITOR_TOOL_ICON
            + 3.0 * design::EDITOR_SMALL_GAP;
        let name = self.name_field(e, p, "macro-editor-name-placeholder");
        let fields = row![
            container(self.with_bang(e, p, Field::Name, name, after_icon))
                .width(design::MACRO_NAME_WIDTH),
            container(self.with_bang(
                e,
                p,
                Field::Keyword,
                keyword.into(),
                design::EDITOR_FIELD_PADDING
            ))
            .width(design::MACRO_KEYWORD_WIDTH),
            container(self.with_bang(
                e,
                p,
                Field::Hotkey,
                self.hotkey_field(e, p),
                design::EDITOR_FIELD_PADDING
            ))
            .width(design::MACRO_HOTKEY_WIDTH),
            container(self.with_bang(
                e,
                p,
                Field::Tags,
                self.tags_field(e, p, self.macro_tags_width()),
                design::EDITOR_FIELD_PADDING
            ))
            .width(Fill),
        ]
        .spacing(design::MACRO_FIELD_GAP)
        .height(design::EDITOR_FIELD_HEIGHT);

        let console_open = e.macro_part.as_ref().is_some_and(|m| m.console_open);
        let mut content = column![fields, self.macro_code(e, p, console_open)]
            .spacing(design::EDITOR_LABEL_GAP)
            .height(Fill);
        if console_open {
            content = content.push(self.macro_console(e, p));
        }
        let mut layers = stack![content];
        if let Some(popup) = self.completion_popup(e, p, console_open) {
            layers = layers.push(popup);
        }
        let top = design::EDITOR_FIELD_HEIGHT + design::EDITOR_GROUP_GAP;
        if e.icons.is_some() {
            layers =
                layers.push(container(self.icon_grid(e, p, top)).width(design::EDITOR_RIGHT_WIDTH));
        }
        if !e.tag_list.is_empty() {
            layers = layers.push(row![
                space::horizontal(),
                container(self.tag_list(e, p, top)).width(design::EDITOR_RIGHT_WIDTH)
            ]);
        }
        container(layers)
            .padding(design::EDITOR_PADDING)
            .height(Fill)
            .into()
    }

    /// `field` with a `!` at `right` from its right edge when the check
    /// finds a problem in it, the message in a tooltip.
    fn with_bang<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        which: Field,
        field: Element<'a, Message>,
        right: f32,
    ) -> Element<'a, Message> {
        let problem = e
            .macro_part
            .as_deref()
            .and_then(|m| m.field_problem.as_ref())
            .filter(|(f, _)| *f == which);
        // The same widgets with or without a problem: the field keeps its
        // focus when the `!` shows.
        let Some((_, message)) = problem else {
            return stack![field, space()].into();
        };
        let bang = container(
            text("!")
                .size(design::HINT_SIZE)
                .font(INTER_SEMIBOLD)
                .line_height(LineHeight::Absolute(Pixels(design::EDITOR_BANG_SIZE))),
        )
        .center(design::EDITOR_BANG_SIZE)
        .style(move |_| p.bang());
        let tip = container(
            text(message.clone())
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(p.text),
        )
        .max_width(design::EDITOR_TOOLTIP_WIDTH)
        .padding(design::EDITOR_POPUP_PADDING * 2.0)
        .style(move |_| p.popup());
        let bang = tooltip(bang, tip, tooltip::Position::Bottom).gap(design::EDITOR_SMALL_GAP);
        stack![
            field,
            container(row![space::horizontal(), bang])
                .padding(Padding::ZERO.right(right))
                .height(design::EDITOR_FIELD_HEIGHT)
                .center_y(design::EDITOR_FIELD_HEIGHT),
        ]
        .into()
    }

    /// What is left for the tags in the line of the fields.
    fn macro_tags_width(&self) -> f32 {
        design::WINDOW_WIDTH
            - 2.0 * design::EDITOR_PADDING
            - design::MACRO_NAME_WIDTH
            - design::MACRO_KEYWORD_WIDTH
            - design::MACRO_HOTKEY_WIDTH
            - 3.0 * design::MACRO_FIELD_GAP
    }

    /// The shortcut field: it records the keys pressed (`Msg::HotkeyTyped`
    /// keeps nothing); the shortcut is drawn as small keys over it.
    fn hotkey_field<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let placeholder = if e.hotkey().is_none() {
            self.i18n.t("macro-editor-hotkey-placeholder")
        } else {
            String::new()
        };
        let field = self
            .one_line(HOTKEY_ID, placeholder, "", design::EDITOR_FIELD_PADDING, p)
            .on_input(|_| msg(Msg::HotkeyTyped))
            // Nothing is typed there: no text cursor over the keys; the
            // border says the focus.
            .style(move |_, status| iced::widget::text_input::Style {
                value: iced::Color::TRANSPARENT,
                ..p.field_input(status)
            });
        // The same widgets with or without a shortcut: the field keeps its
        // focus when the first one shows.
        let shown = e.hotkey().map(ToString::to_string).unwrap_or_default();
        let keys = row(shown
            .split('+')
            .filter(|k| !k.is_empty())
            .map(|k| Self::keycap(k.to_owned(), p)))
        .spacing(design::EDITOR_SMALL_GAP)
        .align_y(alignment::Vertical::Center);
        stack![
            field,
            container(keys)
                .padding(Padding::ZERO.left(design::EDITOR_FIELD_PADDING))
                .height(design::EDITOR_FIELD_HEIGHT)
                .center_y(design::EDITOR_FIELD_HEIGHT)
                .clip(true),
        ]
        .into()
    }

    /// The code, highlighted, in JetBrains Mono, in a scrolling area of
    /// its own: the editor takes the height of its text, so that the
    /// numbers, the backgrounds and the messages of the lines scroll with
    /// it, drawn from [`code_layout`](super::code_layout).
    fn macro_code<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        console_open: bool,
    ) -> Element<'a, Message> {
        let settings = highlight::Settings {
            generation: e.generation,
            lines: Arc::clone(&e.lines),
            muted: p.text_muted,
            accent: p.accent,
        };
        let focused = e.has_focus(TEXT_ID);
        let part = e.macro_part.as_deref();
        let keys = CodeKeys {
            completion: part.is_some_and(|m| m.completion.is_some()),
            listening: part.is_some_and(|m| m.listening == Listening::On),
        };
        let height = code_height(console_open);
        let field = text_editor(&e.content)
            .id(Id::new(TEXT_ID))
            .placeholder(self.i18n.t("macro-editor-code-placeholder"))
            .on_action(|a| msg(Msg::Text(a)))
            .key_binding(move |press| super::view::code_binding(press, keys))
            .font(MONO)
            .size(design::MACRO_CODE_SIZE)
            .line_height(LineHeight::Absolute(Pixels(design::MACRO_CODE_LINE)))
            .wrapping(super::code_layout::WRAPPING)
            .padding(
                Padding::ZERO
                    .top(CODE_PAD)
                    .bottom(CODE_PAD)
                    .left(design::MACRO_GUTTER_GAP)
                    .right(CODE_PAD),
            )
            .height(Length::Shrink)
            .min_height(code_visible(console_open))
            .style(move |_, _| p.editor_text())
            .highlight_with::<Highlighter>(settings, highlight::format);

        let layout = part.map(|m| Arc::clone(&m.layout)).unwrap_or_default();
        let marks: Vec<&Mark> = part.map(MacroPart::shown_marks).unwrap_or_default();
        let cursor_line = e.content.cursor().position.line;
        let count = layout.tops.len().max(1);
        #[allow(clippy::cast_precision_loss)]
        let rows_height = |i: usize| {
            layout.rows.get(i).copied().unwrap_or(1).max(1) as f32 * design::MACRO_CODE_LINE
        };
        let mark_of = |i: usize| marks.iter().find(|m| m.line == i + 1).copied();
        let mark_color = |m: &Mark| if m.error { p.error } else { p.warning };
        let top = || space().height(CODE_PAD).into();

        // Under the text: the line of the cursor, the lines with a problem.
        // The first layer sets the size of the others: as tall as the
        // editor wants (all the rows and the margins), or the editor would
        // be cut and scroll by itself, its text off the numbers.
        #[allow(clippy::cast_precision_loss)]
        let content_height = (2.0 * CODE_PAD
            + layout
                .rows
                .iter()
                .map(|r| (*r).max(1))
                .sum::<usize>()
                .max(1) as f32
                * design::MACRO_CODE_LINE
            + 1.0)
            .max(code_visible(console_open));
        let backgrounds = column(std::iter::once(top()).chain((0..count).map(|i| {
            let tint = match mark_of(i) {
                Some(m) => Some(mark_color(m)),
                None if focused && i == cursor_line => Some(p.text),
                None => None,
            };
            container(space())
                .width(Fill)
                .height(rows_height(i))
                .style(move |_| p.code_line(tint))
                .into()
        })))
        .height(content_height);
        // Left of the text: the numbers, on the first row of their line.
        let numbers = column(std::iter::once(top()).chain((0..count).map(|i| {
            let color = if i == cursor_line {
                p.text_secondary
            } else {
                p.text_muted
            };
            container(
                text((i + 1).to_string())
                    .size(design::MACRO_CODE_SIZE)
                    .line_height(LineHeight::Absolute(Pixels(design::MACRO_CODE_LINE)))
                    .font(MONO)
                    .color(color)
                    .wrapping(Wrapping::None),
            )
            .width(design::MACRO_GUTTER_WIDTH)
            .height(rows_height(i))
            .align_x(alignment::Horizontal::Right)
            .into()
        })))
        .width(design::MACRO_GUTTER_WIDTH);
        // Over the text: the message of a problem after the end of its line.
        let messages = column(std::iter::once(top()).chain((0..count).map(|i| {
            let Some(mark) = mark_of(i) else {
                return space().height(rows_height(i)).into();
            };
            let last_row = rows_height(i) - design::MACRO_CODE_LINE;
            let left = TEXT_LEFT
                + layout.ends.get(i).copied().unwrap_or_default()
                + design::MACRO_MARK_GAP;
            container(column![
                space().height(last_row),
                row![
                    space().width(left),
                    text(mark.text.clone())
                        .size(design::MACRO_CODE_SIZE)
                        .line_height(LineHeight::Absolute(Pixels(design::MACRO_CODE_LINE)))
                        .font(MONO)
                        .color(mark_color(mark))
                        .wrapping(Wrapping::None),
                ]
            ])
            .width(Fill)
            .height(rows_height(i))
            .clip(true)
            .into()
        })))
        .padding(Padding::ZERO.right(CODE_PAD));

        let code = scrollable(stack![backgrounds, row![numbers, field], messages])
            .id(Id::new(CODE_SCROLL_ID))
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(design::SCROLLBAR_WIDTH)
                    .scroller_width(design::SCROLLBAR_WIDTH),
            ))
            .on_scroll(|viewport| msg(Msg::CodeScrolled(viewport.absolute_offset().y)))
            .style(move |_, status| p.scrollable(status))
            .height(code_visible(console_open));
        container(code)
            .padding(CODE_INSET)
            .height(height)
            .clip(true)
            .style(move |_| p.field(focused))
            .into()
    }

    /// The lines of `print` of the last trial.
    fn macro_console<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let lines = e
            .macro_part
            .as_ref()
            .map(|m| m.console.as_slice())
            .unwrap_or_default();
        let body: Element<'a, Message> = if lines.is_empty() {
            text(self.i18n.t("macro-editor-console-empty"))
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(p.text_muted)
                .into()
        } else {
            scrollable(column(lines.iter().map(|l| {
                container(
                    text(l.clone())
                        .size(design::HINT_SIZE)
                        .font(MONO)
                        .color(p.text_secondary)
                        .wrapping(Wrapping::None),
                )
                .height(design::MACRO_CONSOLE_LINE)
                .clip(true)
                .into()
            })))
            .anchor_bottom()
            .height(Fill)
            .into()
        };
        container(body)
            .padding(Padding::from([
                design::EDITOR_SMALL_GAP * 2.0,
                design::EDITOR_FIELD_PADDING,
            ]))
            .width(Fill)
            .height(design::MACRO_CONSOLE_HEIGHT)
            .style(move |_| p.field(false))
            .into()
    }

    /// The completion list, under the row where the completed text starts
    /// (above it near the bottom), from its column.
    fn completion_popup<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        console_open: bool,
    ) -> Option<Element<'a, Message>> {
        let part = e.macro_part.as_deref()?;
        let completion = part.completion.as_ref()?;
        let text_now = e.text();
        let (line, byte) =
            flair_core::snippets::editing::position(&text_now, completion.request.start);
        let line_text = text_now.split('\n').nth(line).unwrap_or_default();
        let (row, x) = super::code_layout::place(line_text, byte, part.layout.width);
        let first = part.layout.tops.get(line).copied().unwrap_or_default();
        let height = code_height(console_open);
        let row_y = CODE_INSET + row_top(first + row) - part.scroll;
        let shown = design::MACRO_COMPLETION_ROWS.min(completion.items.len());
        #[allow(clippy::cast_precision_loss)]
        let popup_height =
            2.0 * design::EDITOR_POPUP_PADDING + shown as f32 * design::EDITOR_POPUP_ROW_HEIGHT;
        let below = CODE_TOP + row_y + design::MACRO_CODE_LINE + design::EDITOR_SMALL_GAP;
        let top = if below + popup_height <= CODE_TOP + height {
            below
        } else {
            (CODE_TOP + row_y - design::EDITOR_SMALL_GAP - popup_height).max(0.0)
        };
        let width = design::WINDOW_WIDTH - 2.0 * design::EDITOR_PADDING;
        let left = (CODE_INSET + TEXT_LEFT + x)
            .min(width - design::MACRO_COMPLETION_WIDTH)
            .max(0.0);

        let start = completion
            .selected
            .saturating_sub(shown.saturating_sub(1))
            .min(completion.items.len().saturating_sub(shown));
        let rows = completion
            .items
            .iter()
            .enumerate()
            .skip(start)
            .take(shown)
            .map(|(i, item)| self.completion_row(i, item, i == completion.selected, p));
        let popup = container(column(rows))
            .padding(design::EDITOR_POPUP_PADDING)
            .width(design::MACRO_COMPLETION_WIDTH)
            .style(move |_| p.popup());
        Some(
            column![
                space().height(top),
                row![
                    space().width(left),
                    popup_area(opaque(popup), Popup::Completion)
                ]
            ]
            .into(),
        )
    }

    fn completion_row<'a>(
        &'a self,
        index: usize,
        item: &'a complete::Item,
        selected: bool,
        p: Palette,
    ) -> Element<'a, Message> {
        let (label, description) = match item.kind {
            ItemKind::Function => {
                let signature = catalog::get(&item.label)
                    .and_then(|f| f.signatures().into_iter().next())
                    .unwrap_or_else(|| item.label.clone());
                let description = self.i18n.t(&format!("macro-fn-{}", item.label));
                (signature, first_sentence(&description).to_owned())
            }
            ItemKind::Keyword => (item.label.clone(), self.i18n.t("macro-complete-keyword")),
            ItemKind::Name => (item.label.clone(), self.i18n.t("macro-complete-name")),
            ItemKind::Key => (item.label.clone(), self.i18n.t("macro-complete-key")),
            ItemKind::App => (item.label.clone(), self.i18n.t("macro-complete-app")),
            ItemKind::Snippet => (item.label.clone(), self.i18n.t("macro-complete-snippet")),
        };
        let font = if item.kind == ItemKind::Function {
            MONO_SEMIBOLD
        } else {
            MONO
        };
        let color = if item.kind == ItemKind::Keyword {
            p.accent
        } else {
            p.text
        };
        let line = row![
            text(label)
                .size(design::MACRO_CODE_SIZE)
                .font(font)
                .color(color)
                .wrapping(Wrapping::None),
            container(
                text(description)
                    .size(design::HINT_SIZE)
                    .font(INTER)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::None)
            )
            .width(Fill)
            .clip(true),
        ]
        .spacing(design::EDITOR_FIELD_PADDING)
        .align_y(alignment::Vertical::Center);
        let line = container(line)
            .padding(
                Padding::ZERO
                    .left(design::EDITOR_FIELD_PADDING)
                    .right(design::EDITOR_FIELD_PADDING),
            )
            .width(Fill)
            .height(design::EDITOR_POPUP_ROW_HEIGHT)
            .center_y(design::EDITOR_POPUP_ROW_HEIGHT)
            .clip(true)
            .style(move |_| p.row(selected, false));
        mouse_area(line)
            .on_press(msg(Msg::PickCompletion(index)))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }

    /// The application list over the code: a filter, the applications
    /// with their icons.
    /// The application list (`Ctrl+Shift+L`), over the whole window: a
    /// click anywhere else closes it.
    pub(super) fn apps_popup<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
    ) -> Option<Element<'a, Message>> {
        let list = e.macro_part.as_ref()?.apps.as_ref()?;
        let filter = self
            .one_line(
                APP_FILTER_ID,
                self.i18n.t("macro-editor-apps-placeholder"),
                &list.filter,
                design::EDITOR_FIELD_PADDING,
                p,
            )
            .on_input(|v| msg(Msg::AppFilter(v)));
        let shown = design::MACRO_APPS_ROWS;
        let start = list
            .selected
            .saturating_sub(shown - 1)
            .min(list.items.len().saturating_sub(shown));
        let rows = list
            .items
            .iter()
            .enumerate()
            .skip(start)
            .take(shown)
            .map(|(i, app)| {
                let selected = i == list.selected;
                let line = row![
                    self.icon(app, design::EDITOR_ICON_SIZE, p.text_secondary),
                    text(app.title.clone())
                        .size(design::EDITOR_TEXT_SIZE)
                        .font(INTER)
                        .color(p.text)
                        .wrapping(Wrapping::None),
                ]
                .spacing(design::EDITOR_FIELD_PADDING)
                .align_y(alignment::Vertical::Center);
                let line = container(line)
                    .padding(Padding::ZERO.left(design::EDITOR_FIELD_PADDING))
                    .width(Fill)
                    .height(design::EDITOR_POPUP_ROW_HEIGHT)
                    .center_y(design::EDITOR_POPUP_ROW_HEIGHT)
                    .clip(true)
                    .style(move |_| p.row(selected, false));
                mouse_area(line)
                    .on_press(msg(Msg::PickApp(i)))
                    .interaction(mouse::Interaction::Pointer)
                    .into()
            });
        let mut body = column![filter].spacing(design::EDITOR_SMALL_GAP);
        if list.items.is_empty() {
            body = body.push(
                container(
                    text(self.i18n.t("macro-editor-apps-none"))
                        .size(design::HINT_SIZE)
                        .font(INTER)
                        .color(p.text_secondary),
                )
                .padding(Padding::ZERO.left(design::EDITOR_FIELD_PADDING))
                .height(design::EDITOR_POPUP_ROW_HEIGHT)
                .center_y(design::EDITOR_POPUP_ROW_HEIGHT),
            );
        } else {
            body = body.push(column(rows));
        }
        let popup = container(body)
            .padding(design::EDITOR_POPUP_PADDING)
            .width(design::MACRO_APPS_WIDTH)
            .style(move |_| p.popup());
        let top = design::INPUT_HEIGHT
            + design::SEPARATOR_HEIGHT
            + design::EDITOR_PADDING
            + CODE_TOP
            + design::EDITOR_SMALL_GAP;
        Some(
            column![
                space().height(top),
                row![
                    space::horizontal(),
                    popup_area(opaque(popup), Popup::Apps),
                    space::horizontal()
                ]
            ]
            .into(),
        )
    }
}
