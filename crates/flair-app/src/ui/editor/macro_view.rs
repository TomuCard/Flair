//! The body of the editor on a macro (macros spec, section 4.1): the fields
//! in one line, the code on the whole width, the line under it.

use std::sync::Arc;

use iced::widget::text::Wrapping;
use iced::widget::{Id, column, container, mouse_area, row, space, stack, text, text_editor};
use iced::{Element, Fill, Padding, alignment, mouse};

use super::highlight::{self, Highlighter};
use super::{Editor, HOTKEY_ID, KEYWORD_ID, Msg, TEXT_ID};
use crate::design;
use crate::style::Palette;
use crate::ui::view::{INTER, MONO};
use crate::ui::{Flair, Message};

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
        let fields = row![
            container(self.name_field(e, p, "macro-editor-name-placeholder"))
                .width(design::MACRO_NAME_WIDTH),
            container(keyword).width(design::MACRO_KEYWORD_WIDTH),
            container(self.hotkey_field(e, p)).width(design::MACRO_HOTKEY_WIDTH),
            container(self.tags_field(e, p, self.macro_tags_width())).width(Fill),
        ]
        .spacing(design::MACRO_FIELD_GAP)
        .height(design::EDITOR_FIELD_HEIGHT);

        let content = column![fields, self.macro_code(e, p), self.macro_status(e, p)]
            .spacing(design::EDITOR_LABEL_GAP)
            .height(Fill);
        let mut layers = stack![content];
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
            .on_input(|_| msg(Msg::HotkeyTyped));
        let Some(hotkey) = e.hotkey() else {
            return field.into();
        };
        let keys = row(hotkey
            .to_string()
            .split('+')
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

    /// The code, highlighted, in JetBrains Mono.
    fn macro_code<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let settings = highlight::Settings {
            generation: e.generation,
            lines: Arc::clone(&e.lines),
            muted: p.text_muted,
            accent: p.accent,
        };
        let focused = e.has_focus(TEXT_ID);
        let field = text_editor(&e.content)
            .id(Id::new(TEXT_ID))
            .placeholder(self.i18n.t("macro-editor-code-placeholder"))
            .on_action(|a| msg(Msg::Text(a)))
            .key_binding(super::view::code_binding)
            .font(MONO)
            .size(design::MACRO_CODE_SIZE)
            .padding(design::EDITOR_FIELD_PADDING)
            .height(Fill)
            .style(move |_, _| p.editor_text())
            .highlight_with::<Highlighter>(settings, highlight::format);
        container(field)
            .height(Fill)
            .style(move |_| p.field(focused))
            .into()
    }

    /// Under the code: the first error in accent, else the first warning or
    /// the arguments; a click goes to the line.
    fn macro_status<'a>(&'a self, e: &'a Editor, p: Palette) -> Element<'a, Message> {
        let status = e.macro_part.as_ref().and_then(|m| m.status.as_ref());
        let line: Element<'a, Message> = match status {
            Some(status) => {
                let color = if status.error {
                    p.accent
                } else {
                    p.text_secondary
                };
                let label = text(status.text.clone())
                    .size(design::HINT_SIZE)
                    .font(INTER)
                    .color(color)
                    .wrapping(Wrapping::None);
                if status.line.is_some() {
                    mouse_area(label)
                        .on_press(msg(Msg::GoToProblem))
                        .interaction(mouse::Interaction::Pointer)
                        .into()
                } else {
                    label.into()
                }
            }
            None => space().into(),
        };
        container(line)
            .padding(Padding::ZERO.left(design::EDITOR_SMALL_GAP))
            .height(design::EDITOR_LABEL_HEIGHT)
            .width(Fill)
            .clip(true)
            .into()
    }
}
