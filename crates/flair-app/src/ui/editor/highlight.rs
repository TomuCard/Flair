//! Highlighting of the snippet text being edited: formatting markers in
//! the muted color, bold text in semibold, valid placeholders in accent
//! (braces included; an invalid one keeps the text color, as Raycast). Underline and strikethrough
//! cannot be drawn by the text widget of Iced 0.14 (color and font only):
//! their markers show them.
//!
//! The spans of every line are computed once per change of the text
//! ([`spans`]), styles may span several lines; the Iced highlighter only
//! hands them out line by line.

use std::ops::Range;
use std::sync::Arc;

use flair_core::snippets::markup::{self, Style};
use flair_core::snippets::placeholder;
use iced::advanced::text::highlighter::{self, Highlighter as IcedHighlighter};
use iced::{Color, Font};

use crate::ui::view::INTER;

/// What a span of a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Marker,
    Bold,
    /// A marker of (or in) a bold part: muted, but semibold, because the
    /// text engine picks the font of a word at its first char (`**Jeanne`
    /// would stay regular).
    BoldMarker,
    Placeholder,
    BoldPlaceholder,
    /// Macro scripts: keywords and `${…}` in accent, Flair's functions in
    /// semibold, comments muted.
    Keyword,
    Function,
    Comment,
}

/// Spans of each line, byte ranges within the line.
pub type Lines = Vec<Vec<(Range<usize>, Kind)>>;

/// The spans of each line of `text` (lines split on `\n`).
pub fn spans(text: &str) -> Lines {
    const MARKER: u8 = 1;
    const BOLD: u8 = 2;
    const PLACEHOLDER: u8 = 4;
    let mut flags = vec![0u8; text.len()];
    for found in placeholder::analyze(text) {
        if found.is_valid() {
            flags[found.range]
                .iter_mut()
                .for_each(|f| *f |= PLACEHOLDER);
        }
    }
    for mark in markup::marks(text) {
        for range in [mark.open.clone(), mark.close.clone()] {
            flags[range].iter_mut().for_each(|f| *f |= MARKER);
        }
        if mark.style == Some(Style::Bold) {
            flags[mark.open.start..mark.close.end]
                .iter_mut()
                .for_each(|f| *f |= BOLD);
        }
    }
    let mut lines = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let mut out: Vec<(Range<usize>, Kind)> = Vec::new();
        for (i, &flag) in flags[start..start + line.len()].iter().enumerate() {
            let kind = if flag & PLACEHOLDER != 0 {
                Some(if flag & BOLD != 0 {
                    Kind::BoldPlaceholder
                } else {
                    Kind::Placeholder
                })
            } else if flag == MARKER | BOLD {
                Some(Kind::BoldMarker)
            } else if flag & MARKER != 0 {
                Some(Kind::Marker)
            } else if flag & BOLD != 0 {
                Some(Kind::Bold)
            } else {
                None
            };
            let Some(kind) = kind else { continue };
            match out.last_mut() {
                Some((range, last)) if *last == kind && range.end == i => range.end = i + 1,
                _ => out.push((i..i + 1, kind)),
            }
        }
        lines.push(out);
        start += line.len() + 1;
    }
    lines
}

/// The spans of each line of a macro script (`lexer`): tokens may span
/// lines (comments, strings), split here.
pub fn code_spans(text: &str) -> Lines {
    use flair_core::macros::lexer::{self, Kind as Token};
    let mut lines: Lines = vec![Vec::new(); text.split('\n').count()];
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    for token in lexer::tokens(text) {
        let kind = match token.kind {
            Token::Keyword | Token::Interpolation => Kind::Keyword,
            Token::Function => Kind::Function,
            Token::Comment => Kind::Comment,
            _ => continue,
        };
        let first = starts.partition_point(|&s| s <= token.range.start) - 1;
        for (line, &start) in starts.iter().enumerate().skip(first) {
            if start >= token.range.end && line > first {
                break;
            }
            let end = starts.get(line + 1).map_or(text.len(), |next| next - 1);
            let from = token.range.start.max(start) - start;
            let to = token.range.end.min(end) - start;
            if from < to {
                lines[line].push((from..to, kind));
            }
        }
    }
    lines
}

/// What the text widget compares to know the highlighting changed.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Changes with each change of the text.
    pub generation: u64,
    pub lines: Arc<Lines>,
    pub muted: Color,
    pub accent: Color,
}

impl PartialEq for Settings {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
            && self.muted == other.muted
            && self.accent == other.accent
    }
}

/// A span to draw: its color or font.
#[derive(Debug, Clone, Copy)]
pub enum Highlight {
    Muted(Color),
    Bold,
    MutedBold(Color),
    Accent(Color),
    AccentBold(Color),
    /// A function of Flair in a macro script.
    CodeBold,
}

pub struct Highlighter {
    settings: Settings,
    line: usize,
}

impl IcedHighlighter for Highlighter {
    type Settings = Settings;
    type Highlight = Highlight;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Highlight)>;

    fn new(settings: &Settings) -> Self {
        Self {
            settings: settings.clone(),
            line: 0,
        }
    }

    fn update(&mut self, settings: &Settings) {
        self.settings = settings.clone();
        self.line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let (muted, accent) = (self.settings.muted, self.settings.accent);
        let spans: Vec<_> = self
            .settings
            .lines
            .get(self.line)
            .into_iter()
            .flatten()
            // A line changed since the spans were computed: nothing past it.
            .filter(|(range, _)| range.end <= line.len() && line.is_char_boundary(range.start))
            .map(|(range, kind)| {
                let highlight = match kind {
                    Kind::Marker => Highlight::Muted(muted),
                    Kind::Bold => Highlight::Bold,
                    Kind::BoldMarker => Highlight::MutedBold(muted),
                    Kind::Placeholder => Highlight::Accent(accent),
                    Kind::BoldPlaceholder => Highlight::AccentBold(accent),
                    Kind::Keyword => Highlight::Accent(accent),
                    Kind::Function => Highlight::CodeBold,
                    Kind::Comment => Highlight::Muted(muted),
                };
                (range.clone(), highlight)
            })
            .collect();
        self.line += 1;
        spans.into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

const INTER_SEMIBOLD: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..INTER
};

const MONO_SEMIBOLD: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..Font::with_name("JetBrains Mono")
};

pub fn format(highlight: &Highlight, _theme: &iced::Theme) -> highlighter::Format<Font> {
    match highlight {
        Highlight::Muted(color) | Highlight::Accent(color) => highlighter::Format {
            color: Some(*color),
            font: None,
        },
        Highlight::Bold => highlighter::Format {
            color: None,
            font: Some(INTER_SEMIBOLD),
        },
        Highlight::MutedBold(color) | Highlight::AccentBold(color) => highlighter::Format {
            color: Some(*color),
            font: Some(INTER_SEMIBOLD),
        },
        Highlight::CodeBold => highlighter::Format {
            color: None,
            font: Some(MONO_SEMIBOLD),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_and_bold_text_per_line() {
        let lines = spans("a **gras\nsuite** et *it*\n\nfin");
        assert_eq!(
            lines,
            vec![
                vec![(2..4, Kind::BoldMarker), (4..8, Kind::Bold)],
                vec![
                    (0..5, Kind::Bold),
                    (5..7, Kind::BoldMarker),
                    (11..12, Kind::Marker),
                    (14..15, Kind::Marker)
                ],
                vec![],
                vec![],
            ]
        );
        assert_eq!(
            spans("**Jeanne Martin**\n12"),
            vec![
                vec![
                    (0..2, Kind::BoldMarker),
                    (2..15, Kind::Bold),
                    (15..17, Kind::BoldMarker)
                ],
                vec![]
            ]
        );
        // Valid placeholders in accent, invalid ones as text.
        assert_eq!(
            spans("Le {date} et {foo} **{day}**"),
            vec![vec![
                (3..9, Kind::Placeholder),
                (19..21, Kind::BoldMarker),
                (21..26, Kind::BoldPlaceholder),
                (26..28, Kind::BoldMarker)
            ]]
        );
        // Plain text: nothing to draw differently.
        assert_eq!(spans("2 * 3 * 4"), vec![Vec::new()]);
    }

    #[test]
    fn scripts_by_line() {
        assert_eq!(
            code_spans("let a = 1; /* x\ny */ key(`${a}`);"),
            vec![
                vec![(0..3, Kind::Keyword), (11..15, Kind::Comment)],
                vec![
                    (0..4, Kind::Comment),
                    (5..8, Kind::Function),
                    (10..12, Kind::Keyword),
                    (13..14, Kind::Keyword)
                ],
            ]
        );
        assert_eq!(code_spans(""), vec![Vec::new()]);
        assert_eq!(
            code_spans("\n// é"),
            vec![vec![], vec![(0..5, Kind::Comment)]]
        );
    }
}
