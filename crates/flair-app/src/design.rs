//! Every dimension of the interface (spec section 7), on a 4 px grid.
//! These values are never repeated anywhere else in the code.

/// Window width.
pub const WINDOW_WIDTH: f32 = 680.0;
/// Corner radius of the window.
pub const WINDOW_RADIUS: f32 = 12.0;
/// Corner radius of the selected row.
pub const ROW_RADIUS: f32 = 8.0;
/// Window border width (`border` token).
pub const BORDER_WIDTH: f32 = 1.0;

/// Search field.
pub const INPUT_HEIGHT: f32 = 56.0;
pub const INPUT_TEXT_SIZE: f32 = 20.0;
pub const INPUT_PADDING_X: f32 = 16.0;
/// Flair logo shown in the search field.
pub const LOGO_SIZE: f32 = 20.0;
/// Gap between the logo and the text.
pub const INPUT_GAP: f32 = 12.0;

/// Separator between the field and the results (only with results).
pub const SEPARATOR_HEIGHT: f32 = 1.0;

/// Result rows.
pub const ROW_HEIGHT: f32 = 48.0;
pub const ROW_HEIGHT_SINGLE: f32 = 40.0;
/// Inner horizontal padding of a row and outer padding of the list.
pub const ROW_PADDING: f32 = 8.0;
pub const LIST_PADDING: f32 = 8.0;
/// Gap between the icon and the texts, and between right-side hints.
pub const ROW_GAP: f32 = 12.0;
pub const ICON_SIZE: f32 = 24.0;
pub const TITLE_SIZE: f32 = 14.0;
pub const SUBTITLE_SIZE: f32 = 12.0;
pub const HINT_SIZE: f32 = 12.0;
/// Main calculator result, in monospaced digits.
pub const CALC_RESULT_SIZE: f32 = 22.0;

/// Favorites bar: one square cell per app icon, like a taskbar.
pub const FAVORITE_CELL: f32 = 44.0;
pub const FAVORITE_ICON_SIZE: f32 = 28.0;
pub const FAVORITE_GAP: f32 = 4.0;
pub const FAVORITES_BAR_HEIGHT: f32 = FAVORITE_CELL + 2.0 * LIST_PADDING;

/// Scrollbar width.
pub const SCROLLBAR_WIDTH: f32 = 4.0;

/// Visible rows before scrolling.
pub const MAX_VISIBLE_ROWS: usize = 8;

/// Rows of the placeholder picker shown at once (40 px each).
pub const EDITOR_PICKER_ROWS: usize = 5;

/// Arguments screen (a snippet or a macro): one row per argument, its name
/// in a column of `ARGS_LABEL_WIDTH`, then its field; the choices of the
/// focused argument under it, shorter and aligned on the fields. Up to
/// `ARGS_VISIBLE_ROWS` rows, the rest scrolls. A snippet adds its preview
/// under the list, as tall as its lines once wrapped (at most
/// `ARGS_PREVIEW_LINES`, the rest scrolls), with its padding.
pub const ARGS_LABEL_WIDTH: f32 = 160.0;
pub const ARGS_CHOICE_HEIGHT: f32 = 32.0;
pub const ARGS_VISIBLE_ROWS: usize = 6;
pub const ARGS_PREVIEW_LINES: usize = 6;
pub const ARGS_PREVIEW_LINE_HEIGHT: f32 = 20.0;
pub const ARGS_PREVIEW_PADDING: f32 = 12.0;

/// Width of the preview text of the arguments screen.
pub fn args_preview_width() -> f32 {
    WINDOW_WIDTH - 2.0 * BORDER_WIDTH - 2.0 * INPUT_PADDING_X
}

/// Left padding of a choice: its text under the fields.
pub fn args_choice_indent() -> f32 {
    ROW_PADDING + ARGS_LABEL_WIDTH + ROW_GAP
}

/// Height of the list of the arguments screen, its padding included.
pub fn args_list_height(rows: impl IntoIterator<Item = f32>) -> f32 {
    rows.into_iter().take(ARGS_VISIBLE_ROWS).sum::<f32>() + 2.0 * LIST_PADDING
}

/// Window height of the arguments screen: the list, and a preview of
/// `preview` lines for a snippet.
pub fn args_window_height(rows: impl IntoIterator<Item = f32>, preview: Option<usize>) -> f32 {
    let list = INPUT_HEIGHT + 2.0 * BORDER_WIDTH + SEPARATOR_HEIGHT + args_list_height(rows);
    #[allow(clippy::cast_precision_loss)]
    preview.map_or(list, |lines| {
        let lines = lines.clamp(1, ARGS_PREVIEW_LINES) as f32;
        list + SEPARATOR_HEIGHT + 2.0 * ARGS_PREVIEW_PADDING + lines * ARGS_PREVIEW_LINE_HEIGHT
    })
}

/// Vertical position of the window: fraction of the screen height.
pub const WINDOW_TOP_FRACTION: f32 = 0.25;

/// Snippet editor: two columns between a header (the height of the search
/// field) and a footer.
pub const EDITOR_PADDING: f32 = 16.0;
pub const EDITOR_COLUMN_GAP: f32 = 16.0;
/// Right column (name, keyword, tags); the text takes the rest.
pub const EDITOR_RIGHT_WIDTH: f32 = 256.0;
/// Field labels (`Snippet`, `Nom et icône`…) and the gap to their field.
pub const EDITOR_LABEL_SIZE: f32 = 12.0;
pub const EDITOR_LABEL_HEIGHT: f32 = 16.0;
pub const EDITOR_LABEL_GAP: f32 = 8.0;
/// Between a field and the next label.
pub const EDITOR_GROUP_GAP: f32 = 12.0;
pub const EDITOR_FIELD_HEIGHT: f32 = 36.0;
pub const EDITOR_FIELD_RADIUS: f32 = 8.0;
pub const EDITOR_FIELD_PADDING: f32 = 12.0;
pub const EDITOR_TEXT_SIZE: f32 = 14.0;
/// Formatting bar under the text: square buttons with their icon.
pub const EDITOR_TOOLBAR_HEIGHT: f32 = 36.0;
pub const EDITOR_TOOL_SIZE: f32 = 28.0;
pub const EDITOR_TOOL_ICON: f32 = 16.0;
pub const EDITOR_SMALL_GAP: f32 = 4.0;
/// Back arrow of the header.
pub const EDITOR_HEADER_ICON: f32 = 20.0;
pub const EDITOR_FOOTER_HEIGHT: f32 = 40.0;
/// Keys drawn in the footer (`Ctrl` `↵`) and tag chips.
pub const EDITOR_KEYCAP_HEIGHT: f32 = 20.0;
pub const EDITOR_CHIP_HEIGHT: f32 = 20.0;
pub const EDITOR_CHIP_PADDING: f32 = 8.0;
/// Icon grid: square cells, columns.
pub const EDITOR_ICON_CELL: f32 = 28.0;
pub const EDITOR_ICON_SIZE: f32 = 20.0;
pub const EDITOR_ICON_COLUMNS: usize = 7;
/// Lists opened under a field (tags).
pub const EDITOR_POPUP_ROW_HEIGHT: f32 = 32.0;
pub const EDITOR_POPUP_ROWS: usize = 3;
pub const EDITOR_POPUP_PADDING: f32 = 8.0;

/// Macro editor: the fields in one line above the code (680 − 2 × 16 =
/// 648 px: name and icon, keyword, shortcut, then the tags take the rest).
pub const MACRO_FIELD_GAP: f32 = 8.0;
pub const MACRO_NAME_WIDTH: f32 = 200.0;
pub const MACRO_KEYWORD_WIDTH: f32 = 120.0;
pub const MACRO_HOTKEY_WIDTH: f32 = 136.0;
/// The code, in JetBrains Mono.
pub const MACRO_CODE_SIZE: f32 = 13.0;
/// A line of the code.
pub const MACRO_CODE_LINE: f32 = MACRO_CODE_SIZE * 1.3;
/// The completion list under the cursor.
pub const MACRO_COMPLETION_WIDTH: f32 = 400.0;
pub const MACRO_COMPLETION_ROWS: usize = 6;
/// The application list (`Ctrl+Shift+L`).
pub const MACRO_APPS_WIDTH: f32 = 320.0;
pub const MACRO_APPS_ROWS: usize = 6;
/// The numbers of the lines, left of the code, and the gap after them.
pub const MACRO_GUTTER_WIDTH: f32 = 40.0;
pub const MACRO_GUTTER_GAP: f32 = 8.0;
/// Between the end of a line and the message of its problem.
pub const MACRO_MARK_GAP: f32 = 24.0;
/// The `!` on a field with a problem, and its tooltip.
pub const EDITOR_BANG_SIZE: f32 = 16.0;
pub const EDITOR_TOOLTIP_WIDTH: f32 = 280.0;
/// The console of a trial: lines of `print`.
pub const MACRO_CONSOLE_HEIGHT: f32 = 96.0;
pub const MACRO_CONSOLE_LINE: f32 = 16.0;

/// Account editor: one row per field, laid out like the arguments screen;
/// the notes take what is left above the footer. The frame of the notes.
pub const ACCOUNT_NOTES_PADDING: f32 = 8.0;

/// Generator page: the result, its strength, the button, the tabs, then one
/// row per setting. As tall as its lines need.
pub const GENERATOR_PADDING_TOP: f32 = 12.0;
pub const GENERATOR_PADDING_X: f32 = 16.0;
pub const GENERATOR_RESULT_SIZE: f32 = 20.0;
pub const GENERATOR_RESULT_LINE: f32 = 24.0;
/// Lines always kept for the result: moving the slider of the length does
/// not move the page.
pub const GENERATOR_RESULT_LINES: usize = 2;
/// Inside the box of the result, which stays readable on a transparent theme.
pub const GENERATOR_RESULT_PADDING_X: f32 = 12.0;
pub const GENERATOR_RESULT_PADDING_Y: f32 = 4.0;
pub const GENERATOR_STRENGTH_HEIGHT: f32 = 20.0;
pub const GENERATOR_BUTTON_HEIGHT: f32 = 40.0;
pub const GENERATOR_GAP: f32 = 12.0;
pub const GENERATOR_TABS_HEIGHT: f32 = 32.0;
pub const GENERATOR_ROW_HEIGHT: f32 = 36.0;
pub const GENERATOR_ROWS: usize = 4;
/// Right of a slider, for its value.
pub const GENERATOR_VALUE_WIDTH: f32 = 24.0;
pub const GENERATOR_SLIDER_WIDTH: f32 = 280.0;
pub const GENERATOR_SLIDER_RAIL: f32 = 4.0;
pub const GENERATOR_SLIDER_HANDLE: f32 = 8.0;
pub const GENERATOR_TOGGLE_HEIGHT: f32 = 20.0;
/// A choice of several (the separator of the words).
pub const GENERATOR_CHOICE_WIDTH: f32 = 56.0;
pub const GENERATOR_CHOICE_HEIGHT: f32 = 24.0;
/// Inside a segmented control, around the one chosen.
pub const SEGMENT_PADDING: f32 = 4.0;
pub const SEGMENT_RADIUS: f32 = 4.0;

/// Width of the text of the result, inside its box left of its two buttons.
pub fn generator_result_width() -> f32 {
    WINDOW_WIDTH
        - 2.0 * BORDER_WIDTH
        - 2.0 * GENERATOR_PADDING_X
        - GENERATOR_GAP
        - 2.0 * EDITOR_TOOL_SIZE
        - EDITOR_SMALL_GAP
        - 2.0 * (GENERATOR_RESULT_PADDING_X + BORDER_WIDTH)
}

/// Height of the box of a result of so many lines.
pub fn generator_result_height(lines: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let lines = lines.max(GENERATOR_RESULT_LINES) as f32;
    lines * GENERATOR_RESULT_LINE + 2.0 * (GENERATOR_RESULT_PADDING_Y + BORDER_WIDTH)
}

/// Height of the generator page with a result of so many lines.
pub fn generator_window_height(lines: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let rows = GENERATOR_ROWS as f32 * GENERATOR_ROW_HEIGHT;
    2.0 * BORDER_WIDTH
        + INPUT_HEIGHT
        + SEPARATOR_HEIGHT
        + GENERATOR_PADDING_TOP
        + generator_result_height(lines)
        + EDITOR_SMALL_GAP
        + GENERATOR_STRENGTH_HEIGHT
        + GENERATOR_GAP
        + GENERATOR_BUTTON_HEIGHT
        + GENERATOR_GAP
        + GENERATOR_TABS_HEIGHT
        + LIST_PADDING
        + rows
        + LIST_PADDING
}

/// Height of the editor body, between the header and the footer, inside
/// the window border (the window is as tall as it can be).
pub fn editor_body_height() -> f32 {
    max_window_height()
        - 2.0 * BORDER_WIDTH
        - INPUT_HEIGHT
        - 2.0 * SEPARATOR_HEIGHT
        - EDITOR_FOOTER_HEIGHT
}

/// Top of the n-th field group (label then field) of the right column.
pub fn editor_group_top(n: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let n = n as f32;
    n * (EDITOR_LABEL_HEIGHT + EDITOR_LABEL_GAP + EDITOR_FIELD_HEIGHT + EDITOR_GROUP_GAP)
}

#[cfg(test)]
/// Height of the icon grid: its filter field, then rows of cells.
pub fn editor_icon_grid_height(icons: usize) -> f32 {
    let rows = icons.div_ceil(EDITOR_ICON_COLUMNS);
    #[allow(clippy::cast_precision_loss)]
    let rows = rows as f32;
    2.0 * EDITOR_POPUP_PADDING
        + EDITOR_FIELD_HEIGHT
        + EDITOR_SMALL_GAP
        + rows * EDITOR_ICON_CELL
        + (rows - 1.0).max(0.0) * EDITOR_SMALL_GAP
}

/// Height of a result row.
pub fn row_height(has_subtitle: bool) -> f32 {
    if has_subtitle {
        ROW_HEIGHT
    } else {
        ROW_HEIGHT_SINGLE
    }
}

/// Height of the visible part of the list (at most [`MAX_VISIBLE_ROWS`] rows).
pub fn list_viewport_height(rows: impl IntoIterator<Item = f32>) -> f32 {
    rows.into_iter().take(MAX_VISIBLE_ROWS).sum::<f32>() + 2.0 * LIST_PADDING
}

/// Window height for the given row heights: the field alone when empty.
pub fn window_height(rows: impl IntoIterator<Item = f32>) -> f32 {
    let mut rows = rows.into_iter().peekable();
    let base = INPUT_HEIGHT + 2.0 * BORDER_WIDTH;
    if rows.peek().is_none() {
        base
    } else {
        base + SEPARATOR_HEIGHT + list_viewport_height(rows)
    }
}

/// Window height with the favorites bar under the field.
pub fn favorites_window_height() -> f32 {
    INPUT_HEIGHT + 2.0 * BORDER_WIDTH + SEPARATOR_HEIGHT + FAVORITES_BAR_HEIGHT
}

/// Width left right of `count` favorite icons for the name of one and its
/// `↵ Ouvrir` hint, inside the window border and the padding of the bar.
pub fn favorites_label_width(count: usize) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let n = count as f32;
    let icons = n * FAVORITE_CELL + (n - 1.0).max(0.0) * FAVORITE_GAP;
    WINDOW_WIDTH - 2.0 * BORDER_WIDTH - 2.0 * LIST_PADDING - icons - ROW_GAP - ROW_PADDING
}

/// Tallest possible window: the field and [`MAX_VISIBLE_ROWS`] full rows.
pub fn max_window_height() -> f32 {
    window_height([ROW_HEIGHT; MAX_VISIBLE_ROWS])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_window_is_the_field_alone() {
        assert_eq!(window_height([]), INPUT_HEIGHT + 2.0 * BORDER_WIDTH);
    }

    #[test]
    fn grows_up_to_eight_rows() {
        let three = window_height([ROW_HEIGHT; 3]);
        assert_eq!(three, 58.0 + 1.0 + 16.0 + 3.0 * 48.0);
        assert_eq!(
            window_height([ROW_HEIGHT; 8]),
            window_height([ROW_HEIGHT; 20])
        );
    }

    #[test]
    fn the_favorites_bar_fits_in_the_tallest_window() {
        assert!(favorites_window_height() <= max_window_height());
        // Every favorite fits in the width, with room for a name and its hint.
        let room = favorites_label_width(flair_core::favorites::MAX_FAVORITES);
        assert!(room >= 160.0, "{room}");
        assert!(favorites_label_width(1) > room);
    }

    #[test]
    fn the_editor_and_its_lists_fit_in_the_window() {
        let body = editor_body_height() - 2.0 * EDITOR_PADDING;
        // Three field groups on the right.
        assert!(editor_group_top(3) - EDITOR_GROUP_GAP <= body, "{body}");
        // The icon grid, opened under the name field.
        let grid = editor_icon_grid_height(flair_core::snippets::SnippetIcon::ALL.len());
        assert!(
            editor_group_top(1) - EDITOR_GROUP_GAP + grid <= body,
            "{grid}"
        );
        // Its columns fit in the right column.
        #[allow(clippy::cast_precision_loss)]
        let columns = EDITOR_ICON_COLUMNS as f32;
        let width = 2.0 * EDITOR_POPUP_PADDING
            + columns * EDITOR_ICON_CELL
            + (columns - 1.0) * EDITOR_SMALL_GAP;
        assert!(width <= EDITOR_RIGHT_WIDTH, "{width}");
        // The tag list, under the tags field.
        #[allow(clippy::cast_precision_loss)]
        let list = 2.0 * EDITOR_POPUP_PADDING + EDITOR_POPUP_ROWS as f32 * EDITOR_POPUP_ROW_HEIGHT;
        assert!(
            editor_group_top(3) - EDITOR_GROUP_GAP + list <= body,
            "{list}"
        );
        // The placeholder picker, over the text above its bar, the hint
        // under the text.
        #[allow(clippy::cast_precision_loss)]
        let picker = 2.0 * (EDITOR_SMALL_GAP + EDITOR_POPUP_PADDING)
            + EDITOR_PICKER_ROWS as f32 * ROW_HEIGHT_SINGLE;
        let text = body - 2.0 * (EDITOR_LABEL_HEIGHT + EDITOR_LABEL_GAP) - EDITOR_TOOLBAR_HEIGHT;
        assert!(picker <= text, "{picker} > {text}");
    }

    /// Where the window has a fixed size (Wayland), the longest result must
    /// fit too: 12 words, on four lines at most.
    #[test]
    fn the_generator_fits_in_the_window() {
        assert!(generator_window_height(4) <= max_window_height());
    }

    #[test]
    fn dimensions_follow_the_4px_grid() {
        for v in [
            WINDOW_WIDTH,
            WINDOW_RADIUS,
            ROW_RADIUS,
            INPUT_HEIGHT,
            INPUT_PADDING_X,
            LOGO_SIZE,
            INPUT_GAP,
            ROW_HEIGHT,
            ROW_HEIGHT_SINGLE,
            ROW_PADDING,
            LIST_PADDING,
            ROW_GAP,
            ICON_SIZE,
            FAVORITE_CELL,
            FAVORITE_ICON_SIZE,
            FAVORITE_GAP,
            FAVORITES_BAR_HEIGHT,
            SCROLLBAR_WIDTH,
            EDITOR_PADDING,
            EDITOR_COLUMN_GAP,
            EDITOR_RIGHT_WIDTH,
            EDITOR_LABEL_HEIGHT,
            EDITOR_LABEL_GAP,
            EDITOR_GROUP_GAP,
            EDITOR_FIELD_HEIGHT,
            MACRO_COMPLETION_WIDTH,
            MACRO_APPS_WIDTH,
            MACRO_CONSOLE_HEIGHT,
            MACRO_CONSOLE_LINE,
            MACRO_GUTTER_WIDTH,
            MACRO_GUTTER_GAP,
            MACRO_MARK_GAP,
            EDITOR_BANG_SIZE,
            EDITOR_TOOLTIP_WIDTH,
            ARGS_LABEL_WIDTH,
            ARGS_CHOICE_HEIGHT,
            ARGS_PREVIEW_LINE_HEIGHT,
            ARGS_PREVIEW_PADDING,
            EDITOR_FIELD_RADIUS,
            EDITOR_FIELD_PADDING,
            EDITOR_TOOLBAR_HEIGHT,
            EDITOR_TOOL_SIZE,
            EDITOR_TOOL_ICON,
            EDITOR_SMALL_GAP,
            EDITOR_HEADER_ICON,
            EDITOR_FOOTER_HEIGHT,
            EDITOR_KEYCAP_HEIGHT,
            EDITOR_CHIP_HEIGHT,
            EDITOR_CHIP_PADDING,
            MACRO_FIELD_GAP,
            MACRO_NAME_WIDTH,
            MACRO_KEYWORD_WIDTH,
            MACRO_HOTKEY_WIDTH,
            EDITOR_ICON_CELL,
            EDITOR_ICON_SIZE,
            EDITOR_POPUP_ROW_HEIGHT,
            EDITOR_POPUP_PADDING,
            ACCOUNT_NOTES_PADDING,
            GENERATOR_PADDING_TOP,
            GENERATOR_PADDING_X,
            GENERATOR_RESULT_PADDING_X,
            GENERATOR_RESULT_PADDING_Y,
            GENERATOR_RESULT_LINE,
            GENERATOR_STRENGTH_HEIGHT,
            GENERATOR_BUTTON_HEIGHT,
            GENERATOR_GAP,
            GENERATOR_TABS_HEIGHT,
            GENERATOR_ROW_HEIGHT,
            GENERATOR_VALUE_WIDTH,
            GENERATOR_SLIDER_WIDTH,
            GENERATOR_SLIDER_RAIL,
            GENERATOR_SLIDER_HANDLE,
            GENERATOR_TOGGLE_HEIGHT,
            GENERATOR_CHOICE_WIDTH,
            GENERATOR_CHOICE_HEIGHT,
            SEGMENT_PADDING,
            SEGMENT_RADIUS,
        ] {
            assert_eq!(v % 4.0, 0.0, "{v} is not on the 4 px grid");
        }
    }
}
