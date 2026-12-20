//! Editing a macro script, for the editor: indentation, line breaks,
//! comments. Pure functions on the text and its selection in byte offsets,
//! like [`crate::snippets::editing`]; the editor records them for undo.

use crate::snippets::editing::Snapshot;

/// One level of indentation.
pub const INDENT: &str = "    ";

/// Start of the line holding `offset`.
fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

/// End of the line holding `offset` (before its `\n`).
fn line_end(text: &str, offset: usize) -> usize {
    text[offset..].find('\n').map_or(text.len(), |i| offset + i)
}

/// Starts of the lines the selection touches; a selection ending at the
/// start of a line leaves that line out.
fn selected_lines(s: &Snapshot) -> Vec<usize> {
    let range = s.range();
    let mut end = range.end;
    if end > range.start && line_start(&s.text, end) == end {
        end -= 1;
    }
    let mut starts = vec![line_start(&s.text, range.start)];
    let mut at = starts[0];
    while let Some(i) = s.text[at..end].find('\n') {
        at += i + 1;
        starts.push(at);
    }
    starts
}

/// The spaces at the start of the line holding `offset`.
fn indentation(text: &str, offset: usize) -> &str {
    let start = line_start(text, offset);
    let line = &text[start..line_end(text, start)];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// Applies edits (byte position, removed length, inserted text), sorted by
/// position, moving the selection with them.
fn apply(s: &Snapshot, edits: &[(usize, usize, String)]) -> Snapshot {
    let mut text = String::with_capacity(s.text.len() + 16);
    let mut last = 0;
    for (at, removed, inserted) in edits {
        text.push_str(&s.text[last..*at]);
        text.push_str(inserted);
        last = at + removed;
    }
    text.push_str(&s.text[last..]);
    let map = |offset: usize| {
        let mut moved = offset;
        for (at, removed, inserted) in edits {
            if *at < offset {
                let cut = (*removed).min(offset - at);
                moved = moved + inserted.len() - cut;
            }
        }
        moved
    };
    Snapshot::new(text, map(s.anchor), map(s.cursor))
}

/// `Tab`: spaces up to the next level at the cursor; with a selection, one
/// level more on each line.
pub fn indent(s: &Snapshot) -> Snapshot {
    if s.range().is_empty() {
        let column = s.cursor - line_start(&s.text, s.cursor);
        let spaces = INDENT.len() - column % INDENT.len();
        let mut text = s.text.clone();
        text.insert_str(s.cursor, &INDENT[..spaces]);
        let cursor = s.cursor + spaces;
        return Snapshot::new(text, cursor, cursor);
    }
    let edits: Vec<_> = selected_lines(s)
        .into_iter()
        .filter(|&start| start < line_end(&s.text, start))
        .map(|start| (start, 0, INDENT.to_owned()))
        .collect();
    // A selection starting at a line start stays there.
    apply(s, &edits)
}

/// `Shift+Tab`: one level less on each line of the selection (or the line
/// of the cursor).
pub fn unindent(s: &Snapshot) -> Snapshot {
    let edits: Vec<_> = selected_lines(s)
        .into_iter()
        .filter_map(|start| {
            let spaces = s.text[start..]
                .bytes()
                .take(INDENT.len())
                .take_while(|b| *b == b' ')
                .count();
            let removed = if spaces == 0 && s.text[start..].starts_with('\t') {
                1
            } else {
                spaces
            };
            (removed > 0).then(|| (start, removed, String::new()))
        })
        .collect();
    apply(s, &edits)
}

/// `Enter`: what replaces the selection, the cursor after it: a line break
/// with the indentation of the line, one level more after `{`. Between `{`
/// and `}`, the second part puts the `}` on its own line (the cursor stays
/// before it, on the line of the first part).
pub fn line_break(s: &Snapshot) -> (String, Option<String>) {
    let range = s.range();
    let base = indentation(&s.text, range.start).to_owned();
    let before = s.text[line_start(&s.text, range.start)..range.start].trim_end();
    let after = s.text[range.end..line_end(&s.text, range.end)].trim_start();
    let opens = before.ends_with('{') || before.ends_with('(') || before.ends_with('[');
    let mut first = format!("\n{base}");
    if opens {
        first.push_str(INDENT);
    }
    let closes = after.starts_with('}') || after.starts_with(')') || after.starts_with(']');
    let second = (opens && closes).then(|| format!("\n{base}"));
    (first, second)
}

/// [`line_break`] applied.
pub fn new_line(s: &Snapshot) -> Snapshot {
    let range = s.range();
    let (first, second) = line_break(s);
    let cursor = range.start + first.len();
    let mut text = s.text.clone();
    text.replace_range(range, &format!("{first}{}", second.unwrap_or_default()));
    Snapshot::new(text, cursor, cursor)
}

/// Spaces to remove before a `}` (or `)`, `]`) typed at the start of a
/// line, after its spaces only: one level.
pub fn closing_spaces(s: &Snapshot, c: char) -> Option<usize> {
    if !matches!(c, '}' | ')' | ']') || !s.range().is_empty() {
        return None;
    }
    let start = line_start(&s.text, s.cursor);
    let before = &s.text[start..s.cursor];
    if before.is_empty() || !before.bytes().all(|b| b == b' ') {
        return None;
    }
    Some(before.len().min(INDENT.len()))
}

/// Typing `}` (or `)`, `]`) at the start of a line, after its spaces only:
/// one level less. `None` when the char is typed as is.
pub fn closing(s: &Snapshot, c: char) -> Option<Snapshot> {
    let removed = closing_spaces(s, c)?;
    let mut text = s.text.clone();
    text.replace_range(s.cursor - removed..s.cursor, &c.to_string());
    let cursor = s.cursor - removed + 1;
    Some(Snapshot::new(text, cursor, cursor))
}

/// What typing a bracket or a quote does, as in code editors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pairing {
    /// Typed with its closing char after it, the cursor between them.
    Open(char),
    /// The selection put between the char and its closing one, still
    /// selected.
    Wrap(Snapshot),
    /// The same closing char is right after the cursor: the cursor steps
    /// over it.
    Skip,
    /// Typed as is.
    Plain,
}

/// The closing char of an opening one.
fn closer(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' | '\'' => Some(c),
        _ => None,
    }
}

/// In a comment or a string at `offset`, on its line: no pairs there.
/// Strings are counted by their quotes (`\` escapes the next char).
fn in_text(text: &str, offset: usize) -> Option<char> {
    let mut quote: Option<char> = None;
    let mut chars = text[line_start(text, offset)..offset].chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(_) if c == '\\' => {
                chars.next();
            }
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '/' && chars.peek() == Some(&'/') => return Some('/'),
            None if c == '"' || c == '\'' || c == '`' => quote = Some(c),
            None => {}
        }
    }
    quote
}

/// Typing `c`: an opening bracket or a quote closes itself when nothing
/// sticks after the cursor, and wraps a selection; a closing one steps
/// over the same char. Nothing in comments, nor in strings but their end.
pub fn pairing(s: &Snapshot, c: char) -> Pairing {
    let range = s.range();
    let next = s.text[range.end..].chars().next();
    let previous = s.text[..range.start].chars().next_back();
    let inside = in_text(&s.text, range.start);
    if inside == Some('/') {
        return Pairing::Plain;
    }
    if range.is_empty() && next == Some(c) && matches!(c, ')' | ']' | '}' | '"' | '\'') {
        // A quote steps over the end of its own string only.
        let quote = matches!(c, '"' | '\'');
        if !quote || inside == Some(c) {
            return Pairing::Skip;
        }
    }
    let Some(close) = closer(c) else {
        return Pairing::Plain;
    };
    let quote = close == c;
    if !range.is_empty() {
        if inside.is_some() {
            return Pairing::Plain;
        }
        let mut text = s.text.clone();
        text.insert(range.end, close);
        text.insert(range.start, c);
        let shift = |offset: usize| offset + c.len_utf8();
        return Pairing::Wrap(Snapshot::new(text, shift(s.anchor), shift(s.cursor)));
    }
    if inside.is_some() {
        return Pairing::Plain;
    }
    let free_after =
        next.is_none_or(|n| n.is_whitespace() || matches!(n, ')' | ']' | '}' | ';' | ','));
    // `it's`, `x"`: a quote after a word is typed alone.
    let free_before = !quote || previous.is_none_or(|p| !(p.is_alphanumeric() || p == '_'));
    if free_after && free_before {
        Pairing::Open(close)
    } else {
        Pairing::Plain
    }
}

/// `Backspace` between an opening char and its closing one, nothing
/// between them: both go.
pub fn deletes_pair(s: &Snapshot) -> bool {
    if !s.range().is_empty() {
        return false;
    }
    let previous = s.text[..s.cursor].chars().next_back();
    let next = s.text[s.cursor..].chars().next();
    previous
        .and_then(closer)
        .is_some_and(|close| next == Some(close))
}

/// `Ctrl+/`: comments the lines of the selection out with `// `, at their
/// smallest indentation; when all of them are comments, uncomments them.
pub fn toggle_comment(s: &Snapshot) -> Snapshot {
    let lines: Vec<(usize, &str)> = selected_lines(s)
        .into_iter()
        .map(|start| (start, &s.text[start..line_end(&s.text, start)]))
        .collect();
    let filled: Vec<&(usize, &str)> = lines.iter().filter(|(_, l)| !l.trim().is_empty()).collect();
    if filled.is_empty() {
        return s.clone();
    }
    let commented = filled.iter().all(|(_, l)| l.trim_start().starts_with("//"));
    let edits: Vec<_> = if commented {
        filled
            .iter()
            .map(|(start, l)| {
                let spaces = l.len() - l.trim_start().len();
                let rest = &l[spaces + 2..];
                let removed = if rest.starts_with(' ') { 3 } else { 2 };
                (start + spaces, removed, String::new())
            })
            .collect()
    } else {
        let column = filled
            .iter()
            .map(|(_, l)| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        filled
            .iter()
            .map(|(start, _)| (start + column, 0, "// ".to_owned()))
            .collect()
    };
    apply(s, &edits)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks the cursor, `[` and `]` the selection (anchor, cursor).
    fn snap(marked: &str) -> Snapshot {
        let mut text = String::new();
        let (mut anchor, mut cursor) = (None, None);
        for c in marked.chars() {
            match c {
                '|' => cursor = Some(text.len()),
                '«' => anchor = Some(text.len()),
                '»' => cursor = Some(text.len()),
                _ => text.push(c),
            }
        }
        let cursor = cursor.unwrap_or(text.len());
        Snapshot::new(text, anchor.unwrap_or(cursor), cursor)
    }

    fn show(s: &Snapshot) -> String {
        let mut out = s.text.clone();
        if s.anchor == s.cursor {
            out.insert(s.cursor, '|');
        } else {
            let (a, c) = (s.anchor, s.cursor);
            // The later mark first, so the earlier offset stays valid.
            if a < c {
                out.insert(c, '»');
                out.insert(a, '«');
            } else {
                out.insert(a, '«');
                out.insert(c, '»');
            }
        }
        out
    }

    #[test]
    fn brackets_and_quotes_close_themselves() {
        let typed = |marked: &str, c| pairing(&snap(marked), c);
        assert_eq!(typed("key|", '('), Pairing::Open(')'));
        assert_eq!(typed("key(|)", '"'), Pairing::Open('"'));
        assert_eq!(typed("if x |", '{'), Pairing::Open('}'));
        assert_eq!(typed("let a = |;", '['), Pairing::Open(']'));
        // Something sticks after the cursor: typed alone.
        assert_eq!(typed("|key()", '('), Pairing::Plain);
        // A quote after a word, in a string, in a comment: alone.
        assert_eq!(typed("print(\"it|", '\''), Pairing::Plain);
        assert_eq!(typed("x|", '"'), Pairing::Plain);
        assert_eq!(typed("key(\"a |", '('), Pairing::Plain);
        assert_eq!(typed("// note |", '('), Pairing::Plain);
        assert_eq!(typed("key(\"tab\"); // |", '"'), Pairing::Plain);
    }

    #[test]
    fn a_closing_char_steps_over_the_same_one() {
        let typed = |marked: &str, c| pairing(&snap(marked), c);
        assert_eq!(typed("key(|)", ')'), Pairing::Skip);
        assert_eq!(typed("key(\"tab|\")", '"'), Pairing::Skip);
        assert_eq!(typed("{|}", '}'), Pairing::Skip);
        // Before another char, or a quote opening a string: typed.
        assert_eq!(typed("key(|", ')'), Pairing::Plain);
        assert_eq!(typed("key(|\"a\")", '"'), Pairing::Plain);
    }

    #[test]
    fn a_selection_is_wrapped() {
        let Pairing::Wrap(after) = pairing(&snap("key(«tab»)"), '"') else {
            panic!("wrap");
        };
        assert_eq!(show(&after), "key(\"«tab»\")");
        let Pairing::Wrap(after) = pairing(&snap("»a+b«"), '(') else {
            panic!("wrap");
        };
        assert_eq!(show(&after), "(»a+b«)");
    }

    #[test]
    fn backspace_takes_an_empty_pair() {
        assert!(deletes_pair(&snap("key(|)")));
        assert!(deletes_pair(&snap("\"|\"")));
        assert!(!deletes_pair(&snap("key(|a)")));
        assert!(!deletes_pair(&snap("key|()")));
        assert!(!deletes_pair(&snap("«()»")));
    }

    #[test]
    fn tab_goes_to_the_next_level_or_indents_the_lines() {
        assert_eq!(show(&indent(&snap("ab|c"))), "ab  |c");
        assert_eq!(show(&indent(&snap("|key"))), "    |key");
        assert_eq!(show(&indent(&snap("«a\n\nb»\nc"))), "«    a\n\n    b»\nc");
    }

    #[test]
    fn shift_tab_removes_a_level() {
        assert_eq!(show(&unindent(&snap("      a|"))), "  a|");
        assert_eq!(show(&unindent(&snap("«    a\n  b»"))), "«a\nb»");
        assert_eq!(show(&unindent(&snap("a|"))), "a|");
    }

    #[test]
    fn enter_keeps_the_indentation() {
        assert_eq!(
            show(&new_line(&snap("    key(\"a\");|"))),
            "    key(\"a\");\n    |"
        );
        assert_eq!(
            show(&new_line(&snap("for i in 0..3 {|"))),
            "for i in 0..3 {\n    |"
        );
        assert_eq!(show(&new_line(&snap("if x {|}"))), "if x {\n    |\n}");
        assert_eq!(show(&new_line(&snap("a«bc»d"))), "a\n|d");
    }

    #[test]
    fn a_closing_brace_comes_back_a_level() {
        assert_eq!(
            closing(&snap("    |"), '}').map(|s| show(&s)),
            Some("}|".into())
        );
        assert_eq!(
            closing(&snap("if x {\n        |"), '}').map(|s| show(&s)),
            Some("if x {\n    }|".into())
        );
        assert_eq!(closing(&snap("    a|"), '}'), None);
        assert_eq!(closing(&snap("    |"), 'a'), None);
    }

    #[test]
    fn comments_are_toggled_on_the_lines() {
        assert_eq!(
            show(&toggle_comment(&snap(
                "if x {\n    «key(\"a\");\n\n    stop();»\n}"
            ))),
            "if x {\n    «// key(\"a\");\n\n    // stop();»\n}"
        );
        assert_eq!(
            show(&toggle_comment(&snap("    // key(\"a\");|"))),
            "    key(\"a\");|"
        );
        assert_eq!(show(&toggle_comment(&snap("//x|"))), "x|");
        assert_eq!(show(&toggle_comment(&snap("|"))), "|");
    }
}
