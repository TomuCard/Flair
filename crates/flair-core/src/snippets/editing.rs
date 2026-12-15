//! Editing a snippet source, for the editor: formatting buttons, undo,
//! renaming references. Pure functions on the text and its selection, in
//! byte offsets; the editor converts them to and from the line and column
//! of its text widget ([`offset`], [`position`]).

use std::ops::Range;

use super::markup::{self, Mark, Style};
use super::{placeholder, same_name};

/// Undo steps kept.
pub const MAX_UNDO: usize = 100;

/// A text and its selection. `cursor` is the moving end, `anchor` the other
/// one (equal when nothing is selected).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

impl Snapshot {
    pub fn new(text: impl Into<String>, anchor: usize, cursor: usize) -> Self {
        Self {
            text: text.into(),
            cursor,
            anchor,
        }
    }

    /// The selected bytes, in order.
    pub fn range(&self) -> Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    fn selecting(text: String, range: Range<usize>) -> Self {
        Self {
            text,
            anchor: range.start,
            cursor: range.end,
        }
    }
}

/// The marker of a style in the source.
pub fn marker(style: Style) -> &'static str {
    match style {
        Style::Bold => "**",
        Style::Italic => "*",
        Style::Underline => "++",
        Style::Strike => "~~",
    }
}

/// Adds a style to the selection, or removes it when the selection is
/// already exactly in that style (markers selected or not). Without
/// selection, inserts the pair of markers with the cursor between them.
/// Spaces at the ends of the selection stay outside the markers, where
/// they would prevent the style.
pub fn toggle(s: &Snapshot, style: Style) -> Snapshot {
    let m = marker(style);
    let r = s.range();
    let selected = &s.text[r.clone()];
    let start = r.start + (selected.len() - selected.trim_start().len());
    let end = (r.end - (selected.len() - selected.trim_end().len())).max(start);
    let trimmed = start..end;

    // Ranges standing for the selection: itself, and the styles wrapping
    // exactly it, markers included or not (`***b***`: `b`, `**b**`…).
    let marks = markup::marks(&s.text);
    let whole = |k: &Mark| k.open.start..k.close.end;
    let mut same = vec![r.clone(), trimmed.clone()];
    loop {
        let grown = marks
            .iter()
            .filter(|k| same.contains(&k.inner()) || same.contains(&whole(k)))
            .flat_map(|k| [k.inner(), whole(k)])
            .filter(|range| !same.contains(range))
            .collect::<Vec<_>>();
        if grown.is_empty() {
            break;
        }
        same.extend(grown);
    }
    let styled = marks
        .iter()
        .find(|k| k.style == Some(style) && same.contains(&k.inner()))
        .cloned();
    if let Some(k) = styled {
        let mut text = s.text.clone();
        text.replace_range(k.close.clone(), "");
        text.replace_range(k.open.clone(), "");
        // The selection loses the removed opener when it was after it.
        let shift = |pos: usize| {
            if pos >= k.open.end {
                pos - k.open.len()
            } else {
                pos
            }
        };
        let end = if trimmed.end >= k.close.end {
            trimmed.end - k.open.len() - k.close.len()
        } else {
            shift(trimmed.end)
        };
        return Snapshot::selecting(text, shift(trimmed.start)..end);
    }

    let mut text = String::with_capacity(s.text.len() + 2 * m.len());
    text.push_str(&s.text[..trimmed.start]);
    text.push_str(m);
    text.push_str(&s.text[trimmed.clone()]);
    text.push_str(m);
    text.push_str(&s.text[trimmed.end..]);
    Snapshot::selecting(text, trimmed.start + m.len()..trimmed.end + m.len())
}

/// Whether `text` is a whole link address (`https://…`, `mailto:…`).
fn is_address(text: &str) -> bool {
    !text.chars().any(char::is_whitespace)
        && markup::SCHEMES.iter().any(|scheme| {
            text.len() > scheme.len()
                && text
                    .get(..scheme.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        })
}

/// Makes a link of the selection: an address gives `[address](address)`
/// with the cursor after it; other text gives `[text]()` with the cursor
/// between the parentheses, where the address goes.
pub fn link(s: &Snapshot) -> Snapshot {
    let r = s.range();
    let selected = &s.text[r.clone()];
    let (inserted, cursor) = if is_address(selected) {
        let inserted = format!("[{selected}]({selected})");
        let len = inserted.len();
        (inserted, len)
    } else {
        (format!("[{selected}]()"), selected.len() + 3)
    };
    let mut text = s.text.clone();
    text.replace_range(r.clone(), &inserted);
    let cursor = r.start + cursor;
    Snapshot::selecting(text, cursor..cursor)
}

/// Removes every style and link touching the selection, markers included
/// even outside it, as Word does; placeholders and escapes stay. Without
/// selection, the styles around the cursor. A style only partly selected
/// is removed whole.
pub fn clear_formatting(s: &Snapshot) -> Snapshot {
    let r = s.range();
    let touches = |m: &Mark| {
        let whole = m.open.start..m.close.end;
        if r.is_empty() {
            whole.start < r.start && r.start < whole.end
        } else {
            whole.start < r.end && r.start < whole.end
        }
    };
    let mut removed: Vec<Range<usize>> = markup::marks(&s.text)
        .into_iter()
        .filter(touches)
        .flat_map(|m| [m.open, m.close])
        .collect();
    removed.sort_by_key(|range| std::cmp::Reverse(range.start));
    let mut text = s.text.clone();
    for range in &removed {
        text.replace_range(range.clone(), "");
    }
    let map = |pos: usize| {
        pos - removed
            .iter()
            .map(|range| pos.clamp(range.start, range.end) - range.start)
            .sum::<usize>()
    };
    Snapshot {
        text,
        cursor: map(s.cursor),
        anchor: map(s.anchor),
    }
}

/// Byte offset of a line and column (bytes in the line) of `text`, lines
/// split on `\n`. Out of range values are clamped.
pub fn offset(text: &str, line: usize, column: usize) -> usize {
    let mut start = 0;
    for (i, l) in text.split('\n').enumerate() {
        if i == line {
            let mut column = column.min(l.len());
            while !l.is_char_boundary(column) {
                column -= 1;
            }
            return start + column;
        }
        start += l.len() + 1;
    }
    text.len()
}

/// Line and column (bytes in the line) of a byte offset of `text`.
pub fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count();
    let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1);
    (line, column)
}

/// What an edit did, for grouping undo steps by word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// One char typed.
    Insert(char),
    /// One char deleted (`Backspace`, `Delete`).
    Delete,
    /// Anything else (paste, line break, formatting): its own step.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Word,
    Space,
    Delete,
}

/// Undo and redo for the editor (the text widget of Iced has none). Typing
/// is grouped by word: a space and the word after it are one step.
#[derive(Debug, Clone, Default)]
pub struct Undo {
    past: Vec<Snapshot>,
    future: Vec<Snapshot>,
    group: Option<Group>,
}

impl Undo {
    /// Records the state `before` an edit that changed the text.
    pub fn record(&mut self, before: &Snapshot, change: Change) {
        let group = match change {
            Change::Insert('\n') | Change::Other => None,
            Change::Insert(c) if c.is_whitespace() => Some(Group::Space),
            Change::Insert(_) => Some(Group::Word),
            Change::Delete => Some(Group::Delete),
        };
        let continues = match (self.group, group) {
            (Some(previous), Some(next)) => {
                previous == next || (previous == Group::Space && next == Group::Word)
            }
            _ => false,
        };
        self.future.clear();
        self.group = group;
        if continues {
            return;
        }
        if self.past.len() == MAX_UNDO {
            self.past.remove(0);
        }
        self.past.push(before.clone());
    }

    /// The next edit starts a new step (the cursor moved).
    pub fn cut(&mut self) {
        self.group = None;
    }

    /// The state before the last step; `current` can be redone.
    pub fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let previous = self.past.pop()?;
        self.future.push(current);
        self.group = None;
        Some(previous)
    }

    /// The state undone last; `current` can be undone again.
    pub fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let next = self.future.pop()?;
        self.past.push(current);
        self.group = None;
        Some(next)
    }
}

/// Where the value of option `key` is in a placeholder source, quotes
/// excluded, and the value (escapes removed).
fn option_value(source: &str, key: &str) -> Option<(Range<usize>, String)> {
    let bytes = source.as_bytes();
    let mut quoted = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if quoted => i += 1,
            b'"' => quoted = !quoted,
            // Modifiers come after the options.
            b'|' if !quoted => return None,
            b' ' if !quoted => {
                let rest = &source[i + 1..];
                if let Some(after) = rest.strip_prefix(key).and_then(|r| r.strip_prefix('=')) {
                    let start = source.len() - after.len();
                    return Some(read_value(source, start));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The value starting at `start`: quoted (escapes honored) or up to a
/// space, `|` or `}`.
fn read_value(source: &str, start: usize) -> (Range<usize>, String) {
    let rest = &source[start..];
    if let Some(inner) = rest.strip_prefix('"') {
        let mut value = String::new();
        let mut chars = inner.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, next)) = chars.next() {
                        value.push(next);
                    }
                }
                '"' => return (start + 1..start + 1 + i, value),
                _ => value.push(c),
            }
        }
        (start + 1..source.len(), value)
    } else {
        let len = rest.find([' ', '|', '}']).unwrap_or(rest.len());
        (start..start + len, rest[..len].to_owned())
    }
}

/// `text` with its `{snippet name="old"}` placeholders citing `new`
/// instead (names compared as snippet names are); `None` when none cites
/// `old`.
pub fn rename_references(text: &str, old: &str, new: &str) -> Option<String> {
    let quoted = format!("\"{}\"", new.replace('\\', "\\\\").replace('"', "\\\""));
    let mut out = String::with_capacity(text.len());
    let mut changed = false;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let Some(c) = rest.chars().next() else { break };
        if c == '\\' {
            // An escaped char (`\{`) is never a placeholder.
            let len = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            out.push_str(&rest[..len]);
            i += len;
            continue;
        }
        if c == '{'
            && let Some(len) = placeholder::span_at(rest)
        {
            let source = &rest[..len];
            let is_snippet = source
                .strip_prefix("{snippet")
                .is_some_and(|r| r.starts_with([' ', '|', '}']));
            if is_snippet
                && let Some((range, value)) = option_value(source, "name")
                && same_name(&value, old)
            {
                // Replace the value, quotes included when there are.
                let quoted_range =
                    if source.as_bytes().get(range.start.wrapping_sub(1)) == Some(&b'"') {
                        range.start - 1..(range.end + 1).min(source.len())
                    } else {
                        range
                    };
                out.push_str(&source[..quoted_range.start]);
                out.push_str(&quoted);
                out.push_str(&source[quoted_range.end..]);
                changed = true;
                i += len;
                continue;
            }
            out.push_str(source);
            i += len;
            continue;
        }
        out.push(c);
        i += c.len_utf8();
    }
    changed.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A snapshot from a text where `[` and `]` mark the selection and `|`
    /// the cursor without selection.
    fn snap(marked: &str) -> Snapshot {
        if let Some(at) = marked.find('|') {
            let text = marked.replacen('|', "", 1);
            return Snapshot::new(text, at, at);
        }
        let start = marked.find('[').expect("selection");
        let text = marked.replacen('[', "", 1);
        let end = text.rfind(']').expect("selection end");
        let text = format!("{}{}", &text[..end], &text[end + 1..]);
        Snapshot::new(text, start, end)
    }

    /// The text with its selection marked as in [`snap`].
    fn show(s: &Snapshot) -> String {
        let r = s.range();
        if r.is_empty() {
            return format!("{}|{}", &s.text[..r.start], &s.text[r.start..]);
        }
        format!(
            "{}[{}]{}",
            &s.text[..r.start],
            &s.text[r.clone()],
            &s.text[r.end..]
        )
    }

    #[test]
    fn styles_wrap_the_selection() {
        let cases = [
            ("un [mot] ici", Style::Bold, "un **[mot]** ici"),
            ("un [mot ]ici", Style::Bold, "un **[mot]** ici"),
            ("un |", Style::Italic, "un *|*"),
            ("[x]", Style::Underline, "++[x]++"),
            ("[x]", Style::Strike, "~~[x]~~"),
            ("[   ]", Style::Bold, "   **|**"),
        ];
        for (before, style, after) in cases {
            assert_eq!(show(&toggle(&snap(before), style)), after, "{before}");
        }
    }

    #[test]
    fn styles_are_removed_when_already_there() {
        let cases = [
            ("un **[mot]** ici", Style::Bold, "un [mot] ici"),
            ("un [**mot**] ici", Style::Bold, "un [mot] ici"),
            ("***[b]***", Style::Bold, "*[b]*"),
            ("***[b]***", Style::Italic, "**[b]**"),
            ("**[b]**", Style::Italic, "***[b]***"),
            ("++[u]++", Style::Underline, "[u]"),
        ];
        for (before, style, after) in cases {
            assert_eq!(show(&toggle(&snap(before), style)), after, "{before}");
        }
    }

    #[test]
    fn toggling_twice_gives_the_text_back() {
        for style in [Style::Bold, Style::Italic, Style::Underline, Style::Strike] {
            let before = snap("Bonjour [Jeanne Martin], merci");
            let twice = toggle(&toggle(&before, style), style);
            assert_eq!(twice, before, "{style:?}");
        }
    }

    #[test]
    fn links() {
        let cases = [
            (
                "voir [https://x.org]",
                "voir [https://x.org](https://x.org)|",
            ),
            ("[le site]", "[le site](|)"),
            ("a |", "a [](|)"),
            ("[mailto:a@b.fr]", "[mailto:a@b.fr](mailto:a@b.fr)|"),
            ("[https://]", "[https://](|)"),
        ];
        for (before, after) in cases {
            assert_eq!(show(&link(&snap(before))), after, "{before}");
        }
    }

    #[test]
    fn clearing_formatting() {
        let cases = [
            ("**[gras]** et *it*", "[gras] et *it*"),
            ("[**gras** et *it*]", "[gras et it]"),
            ("**gr[as** et *i]t*", "gr[as et i]t"),
            ("**g|ras**", "g|ras"),
            ("[[site](https://x.org)]", "[site]"),
            ("[**{date}** \\*]", "[{date} \\*]"),
            ("a **b** [c]", "a **b** [c]"),
        ];
        for (before, after) in cases {
            assert_eq!(show(&clear_formatting(&snap(before))), after, "{before}");
        }
    }

    #[test]
    fn offsets_and_positions() {
        let text = "ab\nçé\n\nz";
        for (offset_, line, column) in [
            (0, 0, 0),
            (2, 0, 2),
            (3, 1, 0),
            (5, 1, 2),
            (7, 1, 4),
            (8, 2, 0),
            (9, 3, 0),
            (10, 3, 1),
        ] {
            assert_eq!(position(text, offset_), (line, column), "{offset_}");
            assert_eq!(offset(text, line, column), offset_, "{line}:{column}");
        }
        // Clamped, on char boundaries.
        assert_eq!(offset(text, 1, 3), 5);
        assert_eq!(offset(text, 0, 99), 2);
        assert_eq!(offset(text, 99, 0), text.len());
    }

    #[test]
    fn undo_groups_typing_by_word() {
        let mut undo = Undo::default();
        let mut text = String::new();
        let mut states = vec![];
        for c in "un mot".chars() {
            let before = Snapshot::new(text.clone(), text.len(), text.len());
            text.push(c);
            undo.record(&before, Change::Insert(c));
            states.push(text.clone());
        }
        let current = Snapshot::new(text.clone(), 6, 6);
        let back = undo.undo(current.clone()).expect("a step");
        assert_eq!(back.text, "un");
        let back = undo.undo(back).expect("a step");
        assert_eq!(back.text, "");
        assert!(undo.undo(back.clone()).is_none());
        let again = undo.redo(back).expect("redo");
        assert_eq!(again.text, "un");
        let again = undo.redo(again).expect("redo");
        assert_eq!(again, current);
        assert!(undo.redo(again).is_none());
    }

    #[test]
    fn undo_steps() {
        let mut undo = Undo::default();
        let a = Snapshot::new("a", 1, 1);
        undo.record(&a, Change::Insert('b'));
        undo.cut();
        undo.record(&Snapshot::new("ab", 2, 2), Change::Insert('c'));
        undo.record(&Snapshot::new("abc", 3, 3), Change::Other);
        undo.record(&Snapshot::new("abc!", 4, 4), Change::Delete);
        undo.record(&Snapshot::new("abc", 3, 3), Change::Delete);
        let texts: Vec<_> = std::iter::successors(undo.undo(Snapshot::new("ab", 2, 2)), |s| {
            undo.undo(s.clone())
        })
        .map(|s| s.text)
        .collect();
        assert_eq!(texts, ["abc!", "abc", "ab", "a"]);
    }

    #[test]
    fn undo_keeps_a_hundred_steps() {
        let mut undo = Undo::default();
        for i in 0..150 {
            undo.record(&Snapshot::new(i.to_string(), 0, 0), Change::Other);
        }
        let mut last = Snapshot::default();
        let mut count = 0;
        while let Some(s) = undo.undo(last.clone()) {
            last = s;
            count += 1;
        }
        assert_eq!(count, MAX_UNDO);
        assert_eq!(last.text, "50");
    }

    #[test]
    fn renaming_updates_the_references() {
        let text = r#"Merci, {snippet name="signature pro"} et {snippet name=Ancien} {date} \{snippet name="Signature pro"}"#;
        assert_eq!(
            rename_references(text, "Signature pro", "Signature \"2\"").as_deref(),
            Some(
                r#"Merci, {snippet name="Signature \"2\""} et {snippet name=Ancien} {date} \{snippet name="Signature pro"}"#
            )
        );
        assert_eq!(
            rename_references(text, "Ancien", "Nouveau").as_deref(),
            Some(
                r#"Merci, {snippet name="signature pro"} et {snippet name="Nouveau"} {date} \{snippet name="Signature pro"}"#
            )
        );
        assert_eq!(rename_references(text, "Autre", "X"), None);
        assert_eq!(
            rename_references(
                r#"{snippet | trim name="A"}{snippet name="A" | trim}"#,
                "a",
                "B"
            )
            .as_deref(),
            Some(r#"{snippet | trim name="A"}{snippet name="B" | trim}"#)
        );
    }
}
