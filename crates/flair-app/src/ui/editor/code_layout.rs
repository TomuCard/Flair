//! Where the lines of the code of a macro are drawn: how many rows each
//! one takes once wrapped, where it ends, where a column is. Iced's text
//! editor keeps this to itself; it is measured again here with the same
//! text engine, font, size and width, so that the line numbers, the
//! backgrounds of the lines and the messages of the problems fall on the
//! rows the editor draws.

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::text::{self, Paragraph as _};
use iced::{Pixels, Size, alignment};

use crate::design;
use crate::ui::view::MONO;

/// The wrapping of the code, the same in the editor and here.
pub const WRAPPING: text::Wrapping = text::Wrapping::WordOrGlyph;

/// The rows of the code wrapped at a width.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CodeLayout {
    /// The width the text was wrapped at.
    pub width: f32,
    /// For each line: its first row, counted from the top of the code.
    pub tops: Vec<usize>,
    /// For each line: how many rows it takes (at least one).
    pub rows: Vec<usize>,
    /// For each line: where its last row ends.
    pub ends: Vec<f32>,
}

fn paragraph(line: &str, width: f32) -> Paragraph {
    Paragraph::with_text(text::Text {
        content: line,
        bounds: Size::new(width, f32::INFINITY),
        size: Pixels(design::MACRO_CODE_SIZE),
        line_height: text::LineHeight::Absolute(Pixels(design::MACRO_CODE_LINE)),
        font: MONO,
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: WRAPPING,
    })
}

/// Each row of `line`: the byte where it starts, and its width.
fn rows_of(line: &str, width: f32) -> Vec<(usize, f32)> {
    let paragraph = paragraph(line, width);
    let rows: Vec<(usize, f32)> = paragraph
        .buffer()
        .layout_runs()
        .map(|run| (run.glyphs.first().map_or(0, |g| g.start), run.line_w))
        .collect();
    if rows.is_empty() {
        vec![(0, 0.0)]
    } else {
        rows
    }
}

/// The rows of `text` wrapped at `width`.
pub fn measure(text: &str, width: f32) -> CodeLayout {
    let mut layout = CodeLayout {
        width,
        ..CodeLayout::default()
    };
    let mut top = 0;
    for line in text.split('\n') {
        let rows = rows_of(line, width);
        layout.tops.push(top);
        layout.rows.push(rows.len());
        layout.ends.push(rows.last().map_or(0.0, |r| r.1));
        top += rows.len();
    }
    layout
}

/// Where the byte `byte` of `line` is drawn: its row in the line and its
/// distance from the left.
pub fn place(line: &str, byte: usize, width: f32) -> (usize, f32) {
    let paragraph = paragraph(line, width);
    let mut found = (0, 0.0);
    for (row, run) in paragraph.buffer().layout_runs().enumerate() {
        let Some(first) = run.glyphs.first() else {
            continue;
        };
        if byte < first.start {
            break;
        }
        // At the end of the row, or a glyph of it.
        found = (row, run.line_w);
        if let Some(glyph) = run.glyphs.iter().find(|g| g.end > byte) {
            found = (row, glyph.x);
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The advance of a character of JetBrains Mono: 600/1000 em.
    const ADVANCE: f32 = design::MACRO_CODE_SIZE * 0.6;

    /// The fonts of the window, as the application loads them.
    pub(crate) fn load_fonts() {
        let mut fonts = iced::advanced::graphics::text::font_system()
            .write()
            .expect("fonts");
        for font in crate::assets::fonts() {
            fonts.load_font(std::borrow::Cow::Borrowed(font));
        }
    }

    #[test]
    fn long_lines_take_several_rows() {
        load_fonts();
        // About ten characters a row.
        let width = ADVANCE * 10.5;
        let layout = measure("key();\n\nwait(1000); key(\"tab\"); key(\"enter\");", width);
        assert_eq!(layout.tops.len(), 3);
        assert_eq!(layout.rows[0], 1);
        assert_eq!(layout.rows[1], 1, "an empty line takes a row");
        assert!(layout.rows[2] >= 3, "{:?}", layout.rows);
        assert_eq!(layout.tops[2], 2);
        assert!(layout.ends[0] > 0.0 && layout.ends[1] == 0.0);
    }

    #[test]
    fn a_column_is_placed_on_its_row() {
        load_fonts();
        let width = ADVANCE * 14.5;
        let line = "wait(1000); key(\"tab\");";
        assert_eq!(place(line, 0, width), (0, 0.0));
        let (row, x) = place(line, line.find("key").unwrap_or_default(), width);
        assert_eq!(row, 1);
        assert!(x.abs() < 0.5, "{x}");
        let (row, _) = place(line, line.len(), width);
        assert!(row >= 1);
    }
}
