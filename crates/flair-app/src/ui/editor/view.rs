//! Rendering of the snippet editor (mockup of section 4.1 of the snippets
//! spec). Every dimension comes from `design.rs`, every color from the
//! palette.

use std::sync::Arc;

use flair_core::result::BuiltinIcon;
use flair_core::snippets::markup::Style;
use iced::keyboard::Key;
use iced::keyboard::key::{Code, Named, Physical};
use iced::widget::text::Wrapping;
use iced::widget::text_editor::{Binding, KeyPress};
use iced::widget::{
    Id, column, container, mouse_area, opaque, rich_text, row, space, span, stack, svg, text,
    text_editor, text_input,
};
use iced::{Color, Element, Fill, Font, Length, Padding, alignment, mouse};

use super::highlight::{self, Highlighter};
use super::{
    Editor, FooterButton, ICON_FILTER_ID, KEYWORD_ID, Msg, NAME_ID, PickerItem, Popup, TAGS_ID,
    TEXT_ID, TagChoice, Tool,
};
use crate::assets::{self, EditorIcon};
use crate::design;
use crate::style::Palette;
use crate::ui::view::INTER;
use crate::ui::{Flair, Message};

const INTER_MEDIUM: Font = Font {
    weight: iced::font::Weight::Medium,
    ..INTER
};

const INTER_SEMIBOLD: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..INTER
};

/// Tells the editor when the pointer is over `content`, a popup or the
/// button that opens it, so that a click there keeps the popup open.
pub(super) fn popup_area<'a>(
    content: impl Into<Element<'a, Message>>,
    popup: Popup,
) -> iced::widget::MouseArea<'a, Message> {
    mouse_area(content)
        .on_enter(msg(Msg::PointerIn(Some(popup))))
        .on_exit(msg(Msg::PointerIn(None)))
}

fn msg(m: Msg) -> Message {
    Message::Editor(m)
}

/// Keys of the text field: formatting, undo and picker shortcuts;
/// `Ctrl+Enter`,
/// `Escape` and `Tab` are left to the window (save, back, next field).
/// Letters are logical keys: `Ctrl+Z` is where Z is printed.
fn binding(press: KeyPress, picker_open: bool) -> Option<Binding<Message>> {
    let m = press.modifiers;
    // The picker takes the arrows and `Enter`.
    if picker_open
        && !m.command()
        && matches!(
            press.key.as_ref(),
            Key::Named(Named::ArrowUp | Named::ArrowDown | Named::Enter)
        )
    {
        return None;
    }
    if m.command() {
        let custom = |m: Msg| Some(Binding::Custom(msg(m)));
        match press.key.as_ref() {
            Key::Character(c) => match c.to_lowercase().as_str() {
                "b" => return custom(Msg::Tool(Tool::Style(Style::Bold))),
                "i" => return custom(Msg::Tool(Tool::Style(Style::Italic))),
                "u" => return custom(Msg::Tool(Tool::Style(Style::Underline))),
                "x" if m.shift() => return custom(Msg::Tool(Tool::Style(Style::Strike))),
                "p" if m.shift() => return custom(Msg::Placeholders),
                "k" => return custom(Msg::Tool(Tool::Link)),
                "z" if m.shift() => return custom(Msg::Redo),
                "z" => return custom(Msg::Undo),
                "y" => return custom(Msg::Redo),
                _ => {}
            },
            Key::Named(Named::Space) => return custom(Msg::Tool(Tool::Clear)),
            Key::Named(Named::Enter) => return None,
            _ => {}
        }
    }
    match press.key.as_ref() {
        Key::Named(Named::Escape | Named::Tab) => None,
        _ => Binding::from_key_press(press),
    }
}

/// Keys of the code of a macro: indentation, comments, the line of the
/// problem, undo; no formatting. `Ctrl+Enter`, `Ctrl+Tab` and `Escape` are
/// left to the window.
/// What changes the keys of the code.
#[derive(Debug, Clone, Copy)]
pub(super) struct CodeKeys {
    /// The completion takes the arrows, `Enter` and `Tab`.
    pub completion: bool,
    /// `Ctrl+Shift+K`: every key goes to the recording.
    pub listening: bool,
}

pub(super) fn code_binding(press: KeyPress, keys: CodeKeys) -> Option<Binding<Message>> {
    let m = press.modifiers;
    let custom = |m: Msg| Some(Binding::Custom(msg(m)));
    if keys.listening {
        return None;
    }
    if keys.completion
        && !m.command()
        && !m.alt()
        && matches!(
            press.key.as_ref(),
            Key::Named(Named::ArrowUp | Named::ArrowDown | Named::Enter | Named::Tab)
        )
    {
        return None;
    }
    if m.command() {
        // `Ctrl+/`: where `/` is printed, or the key of `/` on a US layout.
        let slash = matches!(press.key.as_ref(), Key::Character("/"))
            || matches!(press.modified_key.as_ref(), Key::Character("/"))
            || press.physical_key == Physical::Code(Code::Slash);
        if slash {
            return custom(Msg::Comment);
        }
        return match press.key.as_ref() {
            Key::Character(c) => match c.to_lowercase().as_str() {
                "z" if m.shift() => custom(Msg::Redo),
                "z" => custom(Msg::Undo),
                "y" => custom(Msg::Redo),
                "g" => custom(Msg::GoToProblem),
                // Formatting shortcuts of the snippets do nothing here;
                // `Ctrl+Shift+K`, `L` and `O` are the window's.
                "b" | "i" | "u" | "k" | "p" | "l" | "o" => None,
                _ => Binding::from_key_press(press),
            },
            Key::Named(Named::Enter | Named::Tab | Named::Space) => None,
            _ => Binding::from_key_press(press),
        };
    }
    match press.key.as_ref() {
        Key::Named(Named::Tab) => custom(Msg::Indent(m.shift())),
        Key::Named(Named::Escape) => None,
        _ => Binding::from_key_press(press),
    }
}

/// Vertical padding of a one-line field, for its height.
fn field_padding_y() -> f32 {
    ((design::EDITOR_FIELD_HEIGHT - design::EDITOR_TEXT_SIZE * 1.3) / 2.0).max(0.0)
}

impl Flair {
    pub(in crate::ui) fn editor_view<'a>(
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
        let body: Element<'a, Message> = if e.is_macro() {
            self.macro_body(e, p)
        } else {
            row![self.editor_text(e, p), self.editor_fields(e, p)]
                .spacing(design::EDITOR_COLUMN_GAP)
                .padding(design::EDITOR_PADDING)
                .height(Fill)
                .into()
        };
        let page = column![
            self.editor_header(e, p),
            separator(),
            body,
            separator(),
            self.editor_footer(e, p)
        ];
        match self.apps_popup(e, p) {
            Some(popup) => stack![page, popup].into(),
            None => page.into(),
        }
    }

    fn editor_header<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let back = svg(assets::editor(EditorIcon::Back))
            .width(design::EDITOR_HEADER_ICON)
            .height(design::EDITOR_HEADER_ICON)
            .style(move |_, status| {
                Palette::tint(if matches!(status, svg::Status::Hovered) {
                    p.text
                } else {
                    p.text_secondary
                })
            });
        let back = mouse_area(back)
            .on_press(msg(Msg::Back))
            .interaction(mouse::Interaction::Pointer);
        let label: iced::widget::text::Span<'_, (), Font> =
            span(self.i18n.t("snippet-editor-guide"))
                .underline(true)
                .color(p.text_secondary)
                .size(design::HINT_SIZE)
                .font(INTER);
        let guide = mouse_area(rich_text([label]))
            .on_press(msg(Msg::Guide))
            .interaction(mouse::Interaction::Pointer);
        let id = match &e.macro_part {
            Some(m) if m.original.is_some() => "macro-editor-edit",
            Some(_) => "macro-editor-create",
            None if e.original.is_some() => "snippet-editor-edit",
            None => "snippet-editor-create",
        };
        let title = row![
            svg(assets::builtin(BuiltinIcon::Snippet(e.icon)))
                .width(design::EDITOR_TOOL_ICON)
                .height(design::EDITOR_TOOL_ICON)
                .style(move |_, _| Palette::tint(p.text_secondary)),
            text(self.i18n.t(id))
                .size(design::EDITOR_TEXT_SIZE)
                .font(INTER_MEDIUM)
                .color(p.text),
        ]
        .spacing(design::INPUT_GAP)
        .align_y(alignment::Vertical::Center);
        // The guide of the macros comes with milestone 5.
        let mut line = row![back, title, space::horizontal()]
            .spacing(design::EDITOR_COLUMN_GAP)
            .align_y(alignment::Vertical::Center);
        if !e.is_macro() {
            line = line.push(guide);
        }
        container(line)
            .padding(
                Padding::ZERO
                    .left(design::INPUT_PADDING_X)
                    .right(design::INPUT_PADDING_X),
            )
            .height(design::INPUT_HEIGHT)
            .center_y(design::INPUT_HEIGHT)
            .into()
    }

    fn label(&self, id: &str, p: Palette) -> Element<'_, Message> {
        container(
            text(self.i18n.t(id))
                .size(design::EDITOR_LABEL_SIZE)
                .font(INTER_MEDIUM)
                .color(p.text_secondary),
        )
        .height(design::EDITOR_LABEL_HEIGHT)
        .into()
    }

    /// Left column: the text, its formatting bar, the counter.
    fn editor_text<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let picker_open = e.picker.is_some();
        let settings = highlight::Settings {
            generation: e.generation,
            lines: Arc::clone(&e.lines),
            muted: p.text_muted,
            accent: p.accent,
        };
        let field = text_editor(&e.content)
            .id(Id::new(TEXT_ID))
            .placeholder(self.i18n.t("snippet-editor-text-placeholder"))
            .on_action(|a| msg(Msg::Text(a)))
            .key_binding(move |press| binding(press, picker_open))
            .font(INTER)
            .size(design::EDITOR_TEXT_SIZE)
            .padding(design::EDITOR_FIELD_PADDING)
            .height(Fill)
            .style(move |_, _| p.editor_text())
            .highlight_with::<Highlighter>(settings, highlight::format);

        let tool = |icon: EditorIcon, tool: Tool| -> Element<'a, Message> {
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
            mouse_area(container(glyph).center(Length::Fixed(design::EDITOR_TOOL_SIZE)))
                .on_press(msg(Msg::Tool(tool)))
                .interaction(mouse::Interaction::Pointer)
                .into()
        };
        let divider = container(space())
            .width(design::BORDER_WIDTH)
            .height(design::EDITOR_TOOL_ICON)
            .style(move |_| p.separator());
        let mut bar = row![
            tool(EditorIcon::Bold, Tool::Style(Style::Bold)),
            tool(EditorIcon::Italic, Tool::Style(Style::Italic)),
            tool(EditorIcon::Underline, Tool::Style(Style::Underline)),
            tool(EditorIcon::Strike, Tool::Style(Style::Strike)),
            tool(EditorIcon::Link, Tool::Link),
            container(divider).padding(
                Padding::ZERO
                    .left(design::EDITOR_SMALL_GAP)
                    .right(design::EDITOR_SMALL_GAP)
            ),
            tool(EditorIcon::ClearFormatting, Tool::Clear),
            space::horizontal(),
            self.braces_button(p),
        ]
        .spacing(design::EDITOR_SMALL_GAP)
        .align_y(alignment::Vertical::Center);
        if let Some(count) = e.counter() {
            bar = bar.push(
                text(self.i18n.t_args(
                    "snippet-editor-counter",
                    &[
                        ("count", &count.to_string()),
                        ("max", &flair_core::snippets::MAX_TEXT_CHARS.to_string()),
                    ],
                ))
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(p.text_muted),
            );
        }
        let bar = container(bar)
            .padding(
                Padding::ZERO
                    .left(design::EDITOR_SMALL_GAP)
                    .right(design::EDITOR_FIELD_PADDING),
            )
            .height(design::EDITOR_TOOLBAR_HEIGHT)
            .center_y(design::EDITOR_TOOLBAR_HEIGHT);
        let inner_separator = container(space())
            .width(Fill)
            .height(design::SEPARATOR_HEIGHT)
            .style(move |_| p.separator());
        let focused = e.has_focus(TEXT_ID);
        let frame = container(column![field, inner_separator, bar])
            .height(Fill)
            .style(move |_| p.field(focused));
        let mut layers = stack![frame];
        if e.picker.is_some() {
            layers = layers.push(self.placeholder_picker(e, p));
        }
        column![
            self.label("snippet-editor-text", p),
            layers,
            self.placeholder_hint(p)
        ]
        .spacing(design::EDITOR_LABEL_GAP)
        .width(Fill)
        .into()
    }

    /// `{}` at the right of the formatting bar: opens the picker.
    fn braces_button(&self, p: Palette) -> Element<'_, Message> {
        let glyph = text("{}")
            .size(design::EDITOR_TEXT_SIZE)
            .font(INTER_MEDIUM)
            .color(p.text_secondary);
        popup_area(
            container(glyph).center(Length::Fixed(design::EDITOR_TOOL_SIZE)),
            Popup::Placeholders,
        )
        .on_press(msg(Msg::Placeholders))
        .interaction(mouse::Interaction::Pointer)
        .into()
    }

    /// « Add {dynamic placeholders} for… », the braces part opening the
    /// picker.
    fn placeholder_hint(&self, p: Palette) -> Element<'_, Message> {
        let part = |id: &str, color| {
            text(self.i18n.t(id))
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(color)
                .wrapping(Wrapping::None)
        };
        let link = popup_area(
            part("snippet-editor-hint-link", p.accent),
            Popup::Placeholders,
        )
        .on_press(msg(Msg::Placeholders))
        .interaction(mouse::Interaction::Pointer);
        container(row![
            part("snippet-editor-hint-before", p.text_secondary),
            link,
            part("snippet-editor-hint-after", p.text_secondary),
        ])
        .height(design::EDITOR_LABEL_HEIGHT)
        .clip(true)
        .into()
    }

    /// The placeholder picker, over the top of the text.
    fn placeholder_picker<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let Some(picker) = &e.picker else {
            return space().into();
        };
        let names = self
            .snippets
            .store()
            .map(|mut s| {
                s.snippets()
                    .iter()
                    .map(|x| x.name.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let items = e.picker_items(&names);
        // A window of rows around the selection.
        let shown = design::EDITOR_PICKER_ROWS;
        let start = picker
            .selected
            .saturating_sub(shown - 1)
            .min(items.len().saturating_sub(shown));
        let rows = items
            .iter()
            .enumerate()
            .skip(start)
            .take(shown)
            .map(|(i, item)| {
                let (name, description, example) = match item {
                    PickerItem::Placeholder(entry) => {
                        let index = flair_core::snippets::catalog::PLACEHOLDERS
                            .iter()
                            .position(|x| x.name == entry.name)
                            .unwrap_or(0);
                        (
                            entry.base(),
                            self.i18n.t(&format!("placeholder-{}", entry.name)),
                            picker.examples.get(index).cloned().unwrap_or_default(),
                        )
                    }
                    PickerItem::Snippet(n) => (
                        "{snippet}".to_owned(),
                        self.i18n.t_args("snippet-picker-snippet", &[("name", n)]),
                        String::new(),
                    ),
                };
                let selected = i == picker.selected;
                let example = example.lines().next().unwrap_or_default().to_owned();
                let line = row![
                    text(name)
                        .size(design::EDITOR_TEXT_SIZE)
                        .font(INTER_MEDIUM)
                        .color(p.accent)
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
                    text(example)
                        .size(design::HINT_SIZE)
                        .font(INTER)
                        .color(p.text_muted)
                        .wrapping(Wrapping::None),
                ]
                .spacing(design::EDITOR_COLUMN_GAP / 2.0)
                .align_y(alignment::Vertical::Center);
                let line = container(line)
                    .padding(
                        Padding::ZERO
                            .left(design::EDITOR_FIELD_PADDING)
                            .right(design::EDITOR_FIELD_PADDING),
                    )
                    .width(Fill)
                    .height(design::ROW_HEIGHT_SINGLE)
                    .center_y(design::ROW_HEIGHT_SINGLE)
                    .clip(true)
                    .style(move |_| p.row(selected, false));
                mouse_area(line)
                    .on_press(msg(Msg::PickPlaceholder(i)))
                    .interaction(mouse::Interaction::Pointer)
                    .into()
            });
        let popup = container(column(rows))
            .padding(design::EDITOR_POPUP_PADDING)
            .width(Fill)
            .style(move |_| p.popup());
        // At the bottom of the text, over the end of it: the line being
        // typed, usually near the top, stays visible.
        column![
            space().height(Fill),
            container(popup_area(opaque(popup), Popup::Placeholders))
                .padding(design::EDITOR_SMALL_GAP)
                .width(Fill),
            space().height(design::EDITOR_TOOLBAR_HEIGHT),
        ]
        .into()
    }

    /// Right column: name and icon, keyword, tags; the icon grid and the tag
    /// list open over it.
    fn editor_fields<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let name_field = self.name_field(e, p, "snippet-editor-name-placeholder");

        let keyword = self
            .one_line(
                KEYWORD_ID,
                self.i18n.t("snippet-editor-keyword-placeholder"),
                &e.keyword,
                design::EDITOR_FIELD_PADDING,
                p,
            )
            .on_input(|v| msg(Msg::Keyword(v)));

        let group = |label: &str, field: Element<'a, Message>| -> Element<'a, Message> {
            column![self.label(label, p), field]
                .spacing(design::EDITOR_LABEL_GAP)
                .into()
        };
        let mut fields = column![
            group("snippet-editor-name", name_field),
            group("snippet-editor-keyword", keyword.into()),
            group(
                "snippet-editor-tags",
                self.tags_field(e, p, design::EDITOR_RIGHT_WIDTH)
            ),
        ]
        .spacing(design::EDITOR_GROUP_GAP)
        .width(design::EDITOR_RIGHT_WIDTH)
        // The whole height: the lists opened over it are not cut.
        .height(Fill);
        if let Some(warning) = &e.warning {
            fields = fields.push(
                text(warning.clone())
                    .size(design::HINT_SIZE)
                    .font(INTER)
                    .color(p.text_secondary),
            );
        }

        let mut layers = stack![fields];
        if e.icons.is_some() {
            layers = layers.push(self.icon_grid(e, p, design::editor_group_top(1)));
        }
        if !e.tag_list.is_empty() {
            layers = layers.push(self.tag_list(e, p, design::editor_group_top(3)));
        }
        container(layers)
            .width(design::EDITOR_RIGHT_WIDTH)
            .height(Fill)
            .into()
    }

    /// A one-line field of the editor.
    pub(super) fn one_line<'a>(
        &self,
        id: &'static str,
        placeholder: String,
        value: &str,
        right: f32,
        p: Palette,
    ) -> iced::widget::TextInput<'a, Message> {
        let pad_y = field_padding_y();
        text_input(&placeholder, value)
            .id(Id::new(id))
            .font(INTER)
            .size(design::EDITOR_TEXT_SIZE)
            .padding(
                Padding::ZERO
                    .top(pad_y)
                    .bottom(pad_y)
                    .left(design::EDITOR_FIELD_PADDING)
                    .right(right),
            )
            .style(move |_, status| p.field_input(status))
    }

    /// The name, and the icon with its chevron inside the same frame.
    pub(super) fn name_field<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        placeholder: &str,
    ) -> Element<'a, Message> {
        let icon_room = design::EDITOR_ICON_SIZE
            + design::EDITOR_SMALL_GAP
            + design::EDITOR_TOOL_ICON
            + 2.0 * design::EDITOR_FIELD_PADDING;
        let name = self
            .one_line(NAME_ID, self.i18n.t(placeholder), &e.name, icon_room, p)
            .on_input(|v| msg(Msg::Name(v)));
        let chosen = svg(assets::builtin(BuiltinIcon::Snippet(e.icon)))
            .width(design::EDITOR_ICON_SIZE)
            .height(design::EDITOR_ICON_SIZE)
            .style(move |_, _| Palette::tint(p.text_secondary));
        let chevron = svg(assets::editor(EditorIcon::ChevronDown))
            .width(design::EDITOR_TOOL_ICON)
            .height(design::EDITOR_TOOL_ICON)
            .style(move |_, status| {
                Palette::tint(if matches!(status, svg::Status::Hovered) {
                    p.text
                } else {
                    p.text_muted
                })
            });
        let picker = popup_area(
            row![chosen, chevron]
                .spacing(design::EDITOR_SMALL_GAP)
                .align_y(alignment::Vertical::Center),
            Popup::Icons,
        )
        .on_press(msg(Msg::ToggleIcons))
        .interaction(mouse::Interaction::Pointer);
        stack![
            name,
            container(row![space::horizontal(), picker])
                .padding(Padding::ZERO.right(design::EDITOR_FIELD_PADDING))
                .height(design::EDITOR_FIELD_HEIGHT)
                .center_y(design::EDITOR_FIELD_HEIGHT),
        ]
        .into()
    }

    /// Chosen tags as chips, then the field to type a new one; `+2` when
    /// they do not all fit.
    pub(super) fn tags_field<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        width: f32,
    ) -> Element<'a, Message> {
        // Rough width of a chip (12 px text): enough to keep room to type.
        let chip_width = |tag: &str| {
            #[allow(clippy::cast_precision_loss)]
            let chars = tag.chars().count() as f32;
            chars * 7.0 + 2.0 * design::EDITOR_CHIP_PADDING + design::EDITOR_SMALL_GAP
        };
        let room = width - 2.0 * design::EDITOR_FIELD_PADDING - 64.0;
        let mut used = 0.0;
        let mut shown = 0;
        for tag in &e.tags {
            used += chip_width(tag);
            if used > room {
                break;
            }
            shown += 1;
        }
        let mut line = row![]
            .spacing(design::EDITOR_SMALL_GAP)
            .align_y(alignment::Vertical::Center);
        for (i, tag) in e.tags.iter().enumerate().take(shown) {
            let chip = container(text(tag.clone()).size(design::HINT_SIZE).font(INTER))
                .padding(
                    Padding::ZERO
                        .left(design::EDITOR_CHIP_PADDING)
                        .right(design::EDITOR_CHIP_PADDING),
                )
                .height(design::EDITOR_CHIP_HEIGHT)
                .center_y(design::EDITOR_CHIP_HEIGHT)
                .style(move |_| p.chip());
            line = line.push(
                mouse_area(chip)
                    .on_press(msg(Msg::RemoveTag(i)))
                    .interaction(mouse::Interaction::Pointer),
            );
        }
        if e.tags.len() > shown {
            line = line.push(
                text(format!("+{}", e.tags.len() - shown))
                    .size(design::HINT_SIZE)
                    .font(INTER)
                    .color(p.text_secondary),
            );
        }
        let placeholder = if e.tags.is_empty() {
            self.i18n.t("snippet-editor-tags-placeholder")
        } else {
            String::new()
        };
        let input = text_input(&placeholder, &e.tag_input)
            .id(Id::new(TAGS_ID))
            .on_input(|v| msg(Msg::TagInput(v)))
            .font(INTER)
            .size(design::EDITOR_TEXT_SIZE)
            .padding(0)
            .style(move |_, _| p.input());
        let focused = e.has_focus(TAGS_ID);
        let field = container(line.push(input))
            .padding(
                Padding::ZERO
                    .left(design::EDITOR_FIELD_PADDING)
                    .right(design::EDITOR_FIELD_PADDING),
            )
            .height(design::EDITOR_FIELD_HEIGHT)
            .center_y(design::EDITOR_FIELD_HEIGHT)
            .style(move |_| p.field(focused));
        popup_area(field, Popup::Tags).into()
    }

    /// The icon grid, under the name field, over the column.
    /// `top`: where the field under which it opens begins.
    pub(super) fn icon_grid<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        top: f32,
    ) -> Element<'a, Message> {
        let choices = e.icon_choices(&self.i18n);
        let selected = e
            .icons
            .as_ref()
            .map_or(0, |g| g.selected.min(choices.len().saturating_sub(1)));
        let pad_y = field_padding_y();
        let filter = text_input(
            &self.i18n.t("snippet-editor-icon-filter"),
            e.icons.as_ref().map_or("", |g| g.filter.as_str()),
        )
        .id(Id::new(ICON_FILTER_ID))
        .on_input(|v| msg(Msg::IconFilter(v)))
        .font(INTER)
        .size(design::EDITOR_TEXT_SIZE)
        .padding(
            Padding::ZERO
                .top(pad_y)
                .bottom(pad_y)
                .left(design::EDITOR_FIELD_PADDING)
                .right(design::EDITOR_FIELD_PADDING),
        )
        .style(move |_, status| p.field_input(status));
        let mut grid = column![filter].spacing(design::EDITOR_SMALL_GAP);
        for (r, chunk) in choices.chunks(design::EDITOR_ICON_COLUMNS).enumerate() {
            let mut line = row![].spacing(design::EDITOR_SMALL_GAP);
            for (c, icon) in chunk.iter().enumerate() {
                let index = r * design::EDITOR_ICON_COLUMNS + c;
                let is_selected = index == selected;
                let is_current = *icon == e.icon;
                let glyph = svg(assets::builtin(BuiltinIcon::Snippet(*icon)))
                    .width(design::EDITOR_ICON_SIZE)
                    .height(design::EDITOR_ICON_SIZE)
                    .style(move |_, status| {
                        Palette::tint(if is_current {
                            p.accent
                        } else if matches!(status, svg::Status::Hovered) || is_selected {
                            p.text
                        } else {
                            p.text_secondary
                        })
                    });
                let cell = container(glyph)
                    .center(Length::Fixed(design::EDITOR_ICON_CELL))
                    .style(move |_| p.row(is_selected, false));
                line = line.push(
                    mouse_area(cell)
                        .on_press(msg(Msg::PickIcon(*icon)))
                        .interaction(mouse::Interaction::Pointer),
                );
            }
            grid = grid.push(line);
        }
        let popup = container(grid)
            .padding(design::EDITOR_POPUP_PADDING)
            .width(Fill)
            .style(move |_| p.popup());
        column![
            space().height(top - design::EDITOR_GROUP_GAP + design::EDITOR_SMALL_GAP),
            popup_area(opaque(popup), Popup::Icons)
        ]
        .into()
    }

    /// The tag list, under the tags field (`top`: where it begins).
    pub(super) fn tag_list<'a>(
        &'a self,
        e: &'a Editor,
        p: Palette,
        top: f32,
    ) -> Element<'a, Message> {
        let rows = e.tag_list.iter().enumerate().map(|(i, choice)| {
            let label = match choice {
                TagChoice::Existing(tag) => tag.clone(),
                TagChoice::Create(tag) => self
                    .i18n
                    .t_args("snippet-editor-tag-create", &[("tag", tag)]),
            };
            let selected = i == e.tag_selected;
            let line = container(
                text(label)
                    .size(design::EDITOR_TEXT_SIZE)
                    .font(INTER)
                    .color(p.text),
            )
            .padding(Padding::ZERO.left(design::EDITOR_FIELD_PADDING))
            .width(Fill)
            .height(design::EDITOR_POPUP_ROW_HEIGHT)
            .center_y(design::EDITOR_POPUP_ROW_HEIGHT)
            .style(move |_| p.row(selected, false));
            mouse_area(line)
                .on_press(msg(Msg::PickTag(i)))
                .interaction(mouse::Interaction::Pointer)
                .into()
        });
        let popup = container(column(rows))
            .padding(design::EDITOR_POPUP_PADDING)
            .width(Fill)
            .style(move |_| p.popup());
        column![
            space().height(top - design::EDITOR_GROUP_GAP + design::EDITOR_SMALL_GAP),
            popup_area(opaque(popup), Popup::Tags)
        ]
        .into()
    }

    /// A key drawn in a small frame (`Ctrl`, `↵`).
    pub(super) fn keycap<'a>(key: String, p: Palette) -> Element<'a, Message> {
        container(text(key).size(design::HINT_SIZE).font(INTER))
            .padding(
                Padding::ZERO
                    .left(design::EDITOR_SMALL_GAP + 2.0)
                    .right(design::EDITOR_SMALL_GAP + 2.0),
            )
            .height(design::EDITOR_KEYCAP_HEIGHT)
            .center_y(design::EDITOR_KEYCAP_HEIGHT)
            .style(move |_| p.keycap())
            .into()
    }

    /// Footer: what the editor does (or its message), and « Save Ctrl ↵ ».
    fn editor_footer<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        // `Ctrl+Shift+K` takes the place of the message while it listens.
        let part = e.macro_part.as_deref();
        let listening = part.is_some_and(|m| m.listening == super::Listening::On);
        let message = if listening {
            Some(self.i18n.t("macro-editor-listening"))
        } else {
            e.footer.clone()
        };
        let left: Element<'a, Message> = match message {
            Some(message) => container(
                text(message)
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM)
                    .color(p.accent)
                    .wrapping(Wrapping::None),
            )
            .width(Fill)
            .clip(true)
            .into(),
            None => space::horizontal().into(),
        };
        let keycap = |key: String| Self::keycap(key, p);
        // Under the pointer, a button is brighter and bolder.
        let button = |which: FooterButton, label: String, keys: Vec<String>, rest: Color| {
            let hovered = e.hover == Some(which);
            let mut line = row![
                text(label)
                    .size(design::HINT_SIZE)
                    .font(if hovered {
                        INTER_SEMIBOLD
                    } else {
                        INTER_MEDIUM
                    })
                    .color(if hovered { p.text } else { rest })
            ]
            .spacing(design::EDITOR_SMALL_GAP)
            .align_y(alignment::Vertical::Center);
            for key in keys {
                line = line.push(keycap(key));
            }
            let pressed = match which {
                FooterButton::Console => Msg::ToggleConsole,
                FooterButton::Try => Msg::Try,
                FooterButton::Save => Msg::Save,
            };
            mouse_area(line)
                .on_press(msg(pressed))
                .on_enter(msg(Msg::Hover(Some(which))))
                .on_exit(msg(Msg::Hover(None)))
                .interaction(mouse::Interaction::Pointer)
        };
        let save = button(
            FooterButton::Save,
            self.i18n.t("snippet-editor-save"),
            vec!["Ctrl".to_owned(), "↵".to_owned()],
            p.text,
        );
        // After a trial that printed: « Console (n) », `Ctrl+Shift+O`.
        let console: Element<'a, Message> = match part.map(|m| m.console.len()) {
            Some(count) if count > 0 => button(
                FooterButton::Console,
                self.i18n
                    .t_args("macro-editor-console", &[("count", &count.to_string())]),
                Vec::new(),
                p.text_secondary,
            )
            .into(),
            _ => space().into(),
        };
        // A macro: « Essayer Ctrl Maj ↵ » before.
        let try_it: Element<'a, Message> = if e.is_macro() {
            button(
                FooterButton::Try,
                self.i18n.t("macro-editor-try"),
                vec![
                    "Ctrl".to_owned(),
                    self.i18n.t("macro-editor-shift"),
                    "↵".to_owned(),
                ],
                p.text_secondary,
            )
            .into()
        } else {
            space().into()
        };
        container(
            row![left, console, try_it, save]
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
