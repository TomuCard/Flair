//! Conversion of theme tokens into Iced styles. This is the only place where
//! widget colors are chosen, always from the tokens.

use flair_core::theme::{self, Tokens};
use iced::widget::{container, scrollable, slider, svg, text_editor, text_input, toggler};
use iced::{Background, Border, Color, Shadow, Theme, border};

use crate::design;

/// Tokens converted to Iced colors, with the window opacity applied.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub hover: Color,
    pub selection: Color,
    pub border: Color,
    pub accent: Color,
    /// Problems in the code of a macro: errors red, warnings yellow, in
    /// the shades of the editors (themes have no such tokens).
    pub error: Color,
    pub warning: Color,
}

fn color(c: theme::Color, alpha: f32) -> Color {
    Color::from_rgba(c.r, c.g, c.b, alpha)
}

/// A light theme: its background is light.
fn light_background(tokens: &Tokens) -> bool {
    let b = tokens.background;
    0.2126 * b.r + 0.7152 * b.g + 0.0722 * b.b > 0.5
}

impl Palette {
    /// `opacity` applies to the background (setting `theme.opacity`).
    pub fn new(tokens: &Tokens, opacity: f32) -> Self {
        let bg_alpha = opacity.clamp(0.0, 1.0);
        Self {
            background: color(tokens.background, bg_alpha),
            text: color(tokens.text, 1.0),
            text_secondary: color(tokens.text_secondary, 1.0),
            text_muted: color(tokens.text_muted, 1.0),
            hover: color(tokens.hover, bg_alpha),
            selection: color(tokens.selection, bg_alpha),
            border: color(tokens.border, 1.0),
            accent: color(tokens.accent, 1.0),
            error: if light_background(tokens) {
                Color::from_rgb8(0xD3, 0x2F, 0x2F)
            } else {
                Color::from_rgb8(0xF1, 0x4C, 0x4C)
            },
            warning: if light_background(tokens) {
                Color::from_rgb8(0xA8, 0x6E, 0x00)
            } else {
                Color::from_rgb8(0xE0, 0xAF, 0x3A)
            },
        }
    }

    /// Iced theme built from the tokens, used as a fallback by any widget
    /// that is not explicitly styled (there should be none).
    pub fn iced_theme(tokens: &Tokens) -> Theme {
        let accent = color(tokens.accent, 1.0);
        Theme::custom(
            "Flair",
            iced::theme::Palette {
                background: color(tokens.background, 1.0),
                text: color(tokens.text, 1.0),
                primary: accent,
                success: accent,
                warning: accent,
                danger: accent,
            },
        )
    }

    /// Main window frame: background, 1 px border, rounded corners.
    ///
    /// No shadow drawn by Flair: Iced's software renderer only redraws the
    /// bounds of a quad, not its shadow, so a shadow outside the frame was
    /// painted again and again over itself until it turned black. The shadow
    /// comes from the OS where available (DWM on Windows).
    pub fn window(self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.background)),
            border: Border {
                color: self.border,
                width: design::BORDER_WIDTH,
                radius: design::WINDOW_RADIUS.into(),
            },
            shadow: Shadow::default(),
            text_color: Some(self.text),
            snap: true,
        }
    }

    pub fn separator(self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.border)),
            ..container::Style::default()
        }
    }

    /// Result row: selection, hover, or nothing.
    pub fn row(self, selected: bool, hovered: bool) -> container::Style {
        let background = if selected {
            Some(self.selection)
        } else if hovered {
            Some(self.hover)
        } else {
            None
        };
        container::Style {
            background: background.map(Background::Color),
            border: border::rounded(design::ROW_RADIUS),
            ..container::Style::default()
        }
    }

    pub fn input(self) -> text_input::Style {
        text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            icon: self.text_muted,
            placeholder: self.text_muted,
            value: self.text,
            selection: self.text_selection(),
        }
    }

    /// Frame of an editor field: `hover` background, accent border when
    /// it has the focus.
    pub fn field(self, focused: bool) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.hover)),
            border: Border {
                color: if focused { self.accent } else { self.border },
                width: design::BORDER_WIDTH,
                radius: design::EDITOR_FIELD_RADIUS.into(),
            },
            ..container::Style::default()
        }
    }

    /// A one-line editor field drawing its own frame.
    pub fn field_input(self, status: text_input::Status) -> text_input::Style {
        let focused = matches!(status, text_input::Status::Focused { .. });
        let frame = self.field(focused);
        text_input::Style {
            background: Background::Color(self.hover),
            border: frame.border,
            ..self.input()
        }
    }

    /// The snippet text: its frame is drawn around it and its toolbar.
    pub fn editor_text(self) -> text_editor::Style {
        text_editor::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            placeholder: self.text_muted,
            value: self.text,
            selection: self.text_selection(),
        }
    }

    /// The background of a line of code: `color` faint (a problem, the
    /// line of the cursor), or none.
    pub fn code_line(self, color: Option<Color>) -> container::Style {
        let alpha = |c: Color| {
            let faint = if c == self.text { 0.05 } else { 0.14 };
            Color { a: faint, ..c }
        };
        container::Style {
            background: color.map(|c| Background::Color(alpha(c))),
            ..container::Style::default()
        }
    }

    /// The `!` on a field with a problem: a round accent badge.
    pub fn bang(self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.accent)),
            border: border::rounded(design::EDITOR_BANG_SIZE / 2.0),
            text_color: Some(self.on_accent()),
            ..container::Style::default()
        }
    }

    /// Over the accent: the background of the theme, opaque.
    pub fn on_accent(self) -> Color {
        Color {
            a: 1.0,
            ..self.background
        }
    }

    /// The large button of a page, brighter under the pointer.
    pub fn button(self, hovered: bool) -> container::Style {
        container::Style {
            background: Some(Background::Color(Color {
                a: if hovered { 0.9 } else { 1.0 },
                ..self.accent
            })),
            border: border::rounded(design::EDITOR_FIELD_RADIUS),
            text_color: Some(self.on_accent()),
            ..container::Style::default()
        }
    }

    /// Around the choices of a segmented control.
    pub fn segments(self, focused: bool) -> container::Style {
        self.field(focused)
    }

    /// One of them: the chosen one is cut out in the background.
    pub fn segment(self, chosen: bool) -> container::Style {
        let shown = chosen.then_some(Color {
            a: 1.0,
            ..self.background
        });
        container::Style {
            background: shown.map(Background::Color),
            border: Border {
                color: if chosen {
                    self.border
                } else {
                    Color::TRANSPARENT
                },
                width: design::BORDER_WIDTH,
                radius: design::SEGMENT_RADIUS.into(),
            },
            text_color: Some(if chosen {
                self.text
            } else {
                self.text_secondary
            }),
            ..container::Style::default()
        }
    }

    pub fn slider(self) -> slider::Style {
        slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(self.accent),
                    Background::Color(self.border),
                ),
                width: design::GENERATOR_SLIDER_RAIL,
                border: border::rounded(design::GENERATOR_SLIDER_RAIL / 2.0),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle {
                    radius: design::GENERATOR_SLIDER_HANDLE,
                },
                background: Background::Color(self.accent),
                border_width: 2.0,
                border_color: self.on_accent(),
            },
        }
    }

    pub fn toggler(self, on: bool) -> toggler::Style {
        toggler::Style {
            background: Background::Color(if on { self.accent } else { self.text_muted }),
            background_border_width: 0.0,
            background_border_color: Color::TRANSPARENT,
            foreground: Background::Color(self.on_accent()),
            foreground_border_width: 0.0,
            foreground_border_color: Color::TRANSPARENT,
            text_color: None,
            border_radius: None,
            padding_ratio: 0.1,
        }
    }

    /// A list or grid opened over the editor: opaque, bordered.
    pub fn popup(self) -> container::Style {
        container::Style {
            background: Some(Background::Color(Color {
                a: 1.0,
                ..self.background
            })),
            border: Border {
                color: self.border,
                width: design::BORDER_WIDTH,
                radius: design::EDITOR_FIELD_RADIUS.into(),
            },
            ..container::Style::default()
        }
    }

    /// A key drawn in the footer (`Ctrl` `↵`).
    pub fn keycap(self) -> container::Style {
        container::Style {
            border: Border {
                color: self.border,
                width: design::BORDER_WIDTH,
                radius: 4.0.into(),
            },
            text_color: Some(self.text_secondary),
            ..container::Style::default()
        }
    }

    /// A chosen tag.
    pub fn chip(self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.selection)),
            border: border::rounded(design::EDITOR_CHIP_HEIGHT / 2.0),
            text_color: Some(self.text),
            ..container::Style::default()
        }
    }

    /// Selected text in a field: the accent, see-through. The `selection`
    /// token (a selected row) is too close to the `hover` background of the
    /// editor fields to be seen.
    pub fn text_selection(self) -> Color {
        Color {
            a: 0.35,
            ..self.accent
        }
    }

    pub fn tint(color: Color) -> svg::Style {
        svg::Style { color: Some(color) }
    }

    /// Thin scrollbar, visible only while the list is hovered or dragged.
    pub fn scrollable(self, status: scrollable::Status) -> scrollable::Style {
        let visible = matches!(
            status,
            scrollable::Status::Hovered { .. } | scrollable::Status::Dragged { .. }
        );
        let scroller = if visible {
            self.text_muted
        } else {
            Color::TRANSPARENT
        };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                background: Background::Color(scroller),
                border: border::rounded(design::SCROLLBAR_WIDTH / 2.0),
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
            auto_scroll: scrollable::AutoScroll {
                background: Background::Color(self.background),
                border: Border::default(),
                shadow: Shadow::default(),
                icon: self.text_muted,
            },
        }
    }
}
