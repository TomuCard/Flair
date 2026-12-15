//! Text shortened to a width with an ellipsis (`Advanced Network Co…`):
//! Iced 0.14 can only clip. Widths come from Iced's own text engine, with
//! the fonts the window uses.

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::text::{self, Paragraph as _};
use iced::{Font, Pixels, Size, alignment};

/// Width of `content` on a single line, as a text widget lays it out.
pub fn width(content: &str, font: Font, size: f32) -> f32 {
    Paragraph::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: Pixels(size),
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::None,
    })
    .min_width()
}

/// Lines drawn for `content` wrapped by words to `max_width`, each
/// `line_height` tall (at least one).
pub fn wrapped_lines(
    content: &str,
    font: Font,
    size: f32,
    line_height: f32,
    max_width: f32,
) -> usize {
    let height = Paragraph::with_text(text::Text {
        content,
        bounds: Size::new(max_width, f32::INFINITY),
        size: Pixels(size),
        line_height: text::LineHeight::Absolute(Pixels(line_height)),
        font,
        align_x: text::Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::WordOrGlyph,
    })
    .min_bounds()
    .height;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let lines = (height / line_height).round() as usize;
    lines.max(1)
}

/// `content` if it fits in `max_width`, otherwise its longest start followed
/// by `…` that fits.
pub fn ellipsize(content: &str, font: Font, size: f32, max_width: f32) -> String {
    if width(content, font, size) <= max_width {
        return content.to_owned();
    }
    let chars: Vec<char> = content.chars().collect();
    // Binary search on the number of characters kept.
    let (mut fits, mut too_long) = (0, chars.len());
    while too_long - fits > 1 {
        let middle = (fits + too_long) / 2;
        if width(&cut(&chars, middle), font, size) <= max_width {
            fits = middle;
        } else {
            too_long = middle;
        }
    }
    cut(&chars, fits)
}

fn cut(chars: &[char], kept: usize) -> String {
    let start: String = chars[..kept].iter().collect();
    format!("{}…", start.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: f32 = 14.0;

    #[test]
    fn short_names_are_kept() {
        assert_eq!(ellipsize("Firefox", Font::DEFAULT, SIZE, 200.0), "Firefox");
    }

    #[test]
    fn long_names_end_with_an_ellipsis_and_fit() {
        let name = "Advanced Network Configuration";
        let max = width(name, Font::DEFAULT, SIZE) / 2.0;
        let short = ellipsize(name, Font::DEFAULT, SIZE, max);
        assert!(short.ends_with('…'), "{short}");
        assert!(name.starts_with(short.trim_end_matches('…')), "{short}");
        assert!(width(&short, Font::DEFAULT, SIZE) <= max);
        // No space left before the ellipsis.
        assert!(!short.contains(" …"), "{short}");
    }

    #[test]
    fn no_room_leaves_the_ellipsis_alone() {
        assert_eq!(ellipsize("Firefox", Font::DEFAULT, SIZE, 1.0), "…");
    }
}
