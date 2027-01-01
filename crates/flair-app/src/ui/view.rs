//! Rendering of the launcher (mockups of spec section 7).

use flair_core::result::{Action, BuiltinIcon};
use std::collections::HashMap;
use std::sync::Arc;

use flair_core::{IconSource, ProviderKind, ResultItem};
use iced::font::Weight;
use iced::widget::text::{Span, Wrapping};
use iced::widget::{
    Id, column, container, image, mouse_area, rich_text, row, scrollable, space, span, svg, text,
    text_input,
};
use iced::{Color, Element, Fill, Font, Length, Padding, alignment, mouse, window};

use super::fit;
use super::key_guard::key_guard;
use super::{Flair, INPUT_ID, LIST_ID, Message};
use crate::assets;
use crate::design;
use crate::style::Palette;

/// Renderer handles of the pixel icons currently listed, keyed by the
/// address of their pixel buffer (kept alive here, so it cannot be reused).
/// Creating a handle on every frame would upload the image again each time.
#[derive(Default)]
pub struct IconHandles(HashMap<usize, (Arc<[u8]>, image::Handle)>);

impl IconHandles {
    fn key(pixels: &Arc<[u8]>) -> usize {
        Arc::as_ptr(pixels).cast::<u8>() as usize
    }

    /// Keeps the handles of the icons in `items`, creating missing ones.
    pub fn update<'a>(&mut self, items: impl IntoIterator<Item = &'a ResultItem>) {
        let mut next = HashMap::new();
        for item in items {
            if let IconSource::Rgba {
                width,
                height,
                pixels,
            } = &item.icon
            {
                let key = Self::key(pixels);
                let entry = self.0.remove(&key).unwrap_or_else(|| {
                    let handle = image::Handle::from_rgba(*width, *height, pixels.to_vec());
                    (Arc::clone(pixels), handle)
                });
                next.insert(key, entry);
            }
        }
        self.0 = next;
    }

    pub fn get(&self, icon: &IconSource) -> Option<&image::Handle> {
        match icon {
            IconSource::Rgba { pixels, .. } => self.0.get(&Self::key(pixels)).map(|(_, h)| h),
            _ => None,
        }
    }
}

/// Interface font (embedded Inter) and monospaced font for calculations.
pub const INTER: Font = Font::with_name("Inter");
pub const INTER_MEDIUM: Font = Font {
    weight: Weight::Medium,
    ..INTER
};
const INTER_SEMIBOLD: Font = Font {
    weight: Weight::Semibold,
    ..INTER
};
pub const MONO: Font = Font::with_name("JetBrains Mono");

/// Height of the row showing `item`.
pub fn row_height(item: &ResultItem) -> f32 {
    design::row_height(item.subtitle.is_some())
}

/// The main calculator result (shown larger, with the expression under it).
fn is_main_calc(item: &ResultItem) -> bool {
    item.provider == ProviderKind::Calculator
        && (item.id == flair_providers::calc::MAIN_ID || item.id == flair_providers::calc::STALE_ID)
}

impl Flair {
    pub fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let p = self.palette();

        // The magnifier of the mockups is the Flair logo: muted when empty,
        // accent as soon as something is typed.
        let logo_color = if self.input.is_empty() {
            p.text_muted
        } else {
            p.accent
        };
        let logo = svg(assets::logo())
            .width(design::LOGO_SIZE)
            .height(design::LOGO_SIZE)
            .style(move |_, _| Palette::tint(logo_color));

        let input = text_input(&self.i18n.t("search-placeholder"), &self.input)
            .id(Id::new(INPUT_ID))
            .on_input(Message::InputChanged)
            .size(design::INPUT_TEXT_SIZE)
            .font(INTER)
            .padding(0)
            .style(move |_, _| p.input());
        // Always wrapped (the guard adds no state), so the field keeps its focus.
        let input = key_guard(input, self.held_key.clone(), Message::ShortcutKeyReleased);
        // On an account, `Ctrl+V` types it instead of pasting here.
        let input = if self.account_selected() {
            input.keep(super::vault::is_paste)
        } else {
            input
        };

        let field = container(
            row![logo, input]
                .spacing(design::INPUT_GAP)
                .align_y(alignment::Vertical::Center),
        )
        .padding(
            Padding::ZERO
                .left(design::INPUT_PADDING_X)
                .right(design::INPUT_PADDING_X),
        )
        .height(design::INPUT_HEIGHT)
        .center_y(design::INPUT_HEIGHT);

        let rows = self.rows();
        let separator = container(space())
            .width(Fill)
            .height(design::SEPARATOR_HEIGHT)
            .style(move |_| p.separator());
        let mut content = column![field];
        // The arguments first: a keyword may ask them over a draft.
        if let Some(args) = self.args.as_deref() {
            content = column![self.args_view(args, p)];
        } else if let Some(gate) = self.vault.gate.as_deref() {
            content = column![self.gate_view(gate, p)];
        } else if let Some(page) = self.vault.generator.as_deref() {
            content = column![self.generator_view(page, p)];
        } else if let Some(account) = self.vault.editor.as_deref() {
            content = column![self.account_view(account, p)];
        } else if let Some(editor) = self.editor.as_deref().filter(|e| !e.guide) {
            content = column![self.editor_view(editor, p)];
        } else if self.favorites_shown() {
            content = content.push(separator).push(self.favorites_bar(p));
        } else if !rows.is_empty() {
            let list = column(
                rows.iter()
                    .enumerate()
                    .map(|(i, item)| self.row(i, item, p)),
            )
            .padding(design::LIST_PADDING);
            let list = scrollable(list)
                .id(Id::new(LIST_ID))
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(design::SCROLLBAR_WIDTH)
                        .scroller_width(design::SCROLLBAR_WIDTH),
                ))
                .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
                .style(move |_, status| p.scrollable(status))
                .height(Fill);
            content = content.push(separator).push(list);
        }

        // Explicit frame height: the window itself may be taller (Wayland, see
        // `platform_window::can_resize`); the rest of it stays transparent.
        let frame = container(content)
            .width(Fill)
            .height(self.frame_height())
            .style(move |_| p.window());
        container(frame)
            .width(Fill)
            .height(Fill)
            .align_top(Fill)
            .into()
    }

    /// Icon of a result: the real app icon in its colors, otherwise a
    /// monochrome one tinted with `color`.
    pub(super) fn icon<'a>(
        &self,
        item: &ResultItem,
        size: f32,
        color: Color,
    ) -> Element<'a, Message> {
        match self.icon_handles.get(&item.icon) {
            Some(handle) => image(handle.clone()).width(size).height(size).into(),
            None => {
                let handle = match &item.icon {
                    IconSource::Builtin(icon) => assets::builtin(*icon),
                    _ => assets::builtin(BuiltinIcon::App),
                };
                svg(handle)
                    .width(size)
                    .height(size)
                    .style(move |_, _| Palette::tint(color))
                    .into()
            }
        }
    }

    /// The favorite apps in a row of icons, like a taskbar, with the name of
    /// the one pointed at or selected on the right.
    fn favorites_bar(&self, p: Palette) -> Element<'_, Message> {
        let height = design::FAVORITES_BAR_HEIGHT;
        if self.favorite_items.is_empty() {
            let hint = text(self.i18n.t("favorites-empty"))
                .size(design::HINT_SIZE)
                .font(INTER)
                .color(p.text_secondary);
            return container(hint)
                .padding(Padding::ZERO.left(design::LIST_PADDING + design::ROW_PADDING))
                .width(Fill)
                .height(height)
                .center_y(Length::Fixed(height))
                .into();
        }

        let cells = self.favorite_items.iter().enumerate().map(|(i, item)| {
            let selected = self.favorite_selected == Some(i);
            let hovered = self.favorite_hovered == Some(i);
            let cell = container(self.icon(item, design::FAVORITE_ICON_SIZE, p.text_secondary))
                .center(Length::Fixed(design::FAVORITE_CELL))
                .style(move |_| p.row(selected, hovered));
            mouse_area(cell)
                .on_press(Message::LaunchFavorite(i))
                .on_enter(Message::FavoriteHover(Some(i)))
                .on_exit(Message::FavoriteHover(None))
                .interaction(mouse::Interaction::Pointer)
                .into()
        });
        let mut bar = row![row(cells).spacing(design::FAVORITE_GAP)]
            .spacing(design::ROW_GAP)
            .align_y(alignment::Vertical::Center);

        let shown = self.favorite_hovered.or(self.favorite_selected);
        if let Some(item) = shown.and_then(|i| self.favorite_items.get(i)) {
            // `↵ Ouvrir` once selected with the keyboard, always on one line;
            // the name is shortened to what is left (`Advanced Network Co…`).
            let hint = self
                .favorite_selected
                .and(item.primary_action())
                .map(|action| format!("↵ {}", self.i18n.t(action.label_id())));
            let mut room = design::favorites_label_width(self.favorite_items.len());
            if let Some(hint) = &hint {
                room -= design::ROW_GAP + fit::width(hint, INTER, design::HINT_SIZE);
            }
            let name = fit::ellipsize(&item.title, INTER_MEDIUM, design::TITLE_SIZE, room);
            let mut label = row![
                text(name)
                    .size(design::TITLE_SIZE)
                    .font(INTER_MEDIUM)
                    .color(p.text)
                    .wrapping(Wrapping::None)
            ]
            .spacing(design::ROW_GAP)
            .align_y(alignment::Vertical::Center);
            if let Some(hint) = hint {
                label = label.push(
                    text(hint)
                        .size(design::HINT_SIZE)
                        .font(INTER)
                        .color(p.text_secondary)
                        .wrapping(Wrapping::None),
                );
            }
            bar = bar.push(
                container(label)
                    .width(Fill)
                    .padding(Padding::ZERO.right(design::ROW_PADDING))
                    .align_x(alignment::Horizontal::Right)
                    .clip(true),
            );
        }
        container(bar)
            .padding(design::LIST_PADDING)
            .width(Fill)
            .height(height)
            .into()
    }

    fn row<'a>(&'a self, index: usize, item: &'a ResultItem, p: Palette) -> Element<'a, Message> {
        let selected = index == self.selected;
        let hovered = self.hovered == Some(index);
        let main_calc = is_main_calc(item);

        let icon_color = if main_calc {
            p.accent
        } else {
            p.text_secondary
        };
        let icon = self.icon(item, design::ICON_SIZE, icon_color);

        let mut texts = column![title(item, p)];
        if let Some(subtitle) = &item.subtitle {
            texts = texts.push(
                text(subtitle)
                    .size(design::SUBTITLE_SIZE)
                    .font(INTER)
                    .color(p.text_secondary)
                    .wrapping(Wrapping::None),
            );
        }

        // Long titles and paths are cut at the column edge, never drawn under
        // the hints on the right.
        let texts = container(texts).width(Fill).clip(true);
        let mut line = row![icon, texts]
            .spacing(design::ROW_GAP)
            .align_y(alignment::Vertical::Center);

        // Just after `Ctrl+F`, a short confirmation instead of `↵ Ouvrir`.
        let flash = self.favorite_flash.as_ref().filter(|f| f.id == item.id);
        if let Some(flash) = flash {
            let (key, color) = match (flash.snippet, flash.added) {
                (false, true) => ("favorite-added", p.accent),
                (false, false) => ("favorite-removed", p.text_secondary),
                (true, true) => ("snippet-pinned", p.accent),
                (true, false) => ("snippet-unpinned", p.text_secondary),
            };
            let message = flash.message.clone().unwrap_or_else(|| self.i18n.t(key));
            line = line.push(
                text(message)
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM)
                    .color(color),
            );
        } else if selected && let Some(action) = item.primary_action() {
            // A macro's own shortcut, before `↵ Jouer`.
            if let Action::Macro { id } = action
                && let Some(hotkey) = self.macro_hotkeys.registered(id)
            {
                line = line.push(
                    text(hotkey.to_string())
                        .size(design::HINT_SIZE)
                        .font(INTER_MEDIUM)
                        .color(p.text_muted),
                );
            }
            // `V  Écrire dans « … »`, while Ctrl is held on an account.
            if self.ctrl_held
                && let Some(hint) = self.typing_hint(item)
            {
                line = line.push(
                    text(hint)
                        .size(design::HINT_SIZE)
                        .font(INTER_MEDIUM)
                        .color(p.accent)
                        .wrapping(Wrapping::None),
                );
            }
            // `↵ Ouvrir` on the selected row only.
            line = line.push(
                text(format!("↵ {}", self.i18n.t(action.label_id())))
                    .size(design::HINT_SIZE)
                    .font(INTER)
                    .color(p.text_secondary),
            );
        }
        // `Ctrl+n` numbers only while Ctrl is held.
        if self.ctrl_held && index < 9 {
            line = line.push(
                text((index + 1).to_string())
                    .size(design::HINT_SIZE)
                    .font(INTER_MEDIUM)
                    .color(p.text_muted),
            );
        }

        let height = row_height(item);
        let row = container(line)
            .padding(
                Padding::ZERO
                    .left(design::ROW_PADDING)
                    .right(design::ROW_PADDING),
            )
            .width(Fill)
            .height(height)
            .center_y(Length::Fixed(height))
            .style(move |_| p.row(selected, hovered));

        mouse_area(row)
            .on_press(Message::Activate(index))
            .on_enter(Message::Hover(Some(index)))
            .on_exit(Message::Hover(None))
            .into()
    }
}

/// Title with the matched characters in accent color and semi-bold.
fn title(item: &ResultItem, p: Palette) -> Element<'_, Message> {
    if item.provider == ProviderKind::Calculator {
        let size = if is_main_calc(item) {
            design::CALC_RESULT_SIZE
        } else {
            design::TITLE_SIZE
        };
        // The last valid result, kept while the input is being typed: greyed.
        let color = if item.id == flair_providers::calc::STALE_ID {
            p.text_secondary
        } else {
            p.text
        };
        return text(&item.title)
            .font(MONO)
            .size(size)
            .color(color)
            .wrapping(Wrapping::None)
            .into();
    }

    let mut spans: Vec<Span<'_, (), Font>> = Vec::new();
    let mut current = String::new();
    let mut current_matched = false;
    for (i, c) in item.title.chars().enumerate() {
        #[allow(clippy::cast_possible_truncation)]
        let matched = item.match_indices.contains(&(i as u32));
        if matched != current_matched && !current.is_empty() {
            spans.push(styled_span(
                std::mem::take(&mut current),
                current_matched,
                p,
            ));
        }
        current_matched = matched;
        current.push(c);
    }
    if !current.is_empty() {
        spans.push(styled_span(current, current_matched, p));
    }
    rich_text(spans)
        .size(design::TITLE_SIZE)
        .wrapping(Wrapping::None)
        .into()
}

fn styled_span(content: String, matched: bool, p: Palette) -> Span<'static, (), Font> {
    if matched {
        span(content).color(p.accent).font(INTER_SEMIBOLD)
    } else {
        span(content).color(p.text).font(INTER_MEDIUM)
    }
}
