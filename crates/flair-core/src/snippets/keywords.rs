//! Recognition of the keywords typed in other applications
//! (`snippets.expansion`): pure logic, fed one character at a time.
//!
//! Privacy: only the last characters are kept (the longest keyword and two
//! more), in memory, overwritten as typing goes on. Nothing here is logged,
//! and `Debug` shows no text.

use crate::settings::config::ExpansionMode;

/// The keywords and when they expand.
#[derive(Clone, PartialEq, Eq)]
pub struct Rules {
    /// `(keyword, snippet id)`.
    pub keywords: Vec<(String, String)>,
    pub mode: ExpansionMode,
    /// Also in the middle of a word.
    pub within_words: bool,
}

impl std::fmt::Debug for Rules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rules")
            .field("keywords", &self.keywords.len())
            .field("mode", &self.mode)
            .field("within_words", &self.within_words)
            .finish()
    }
}

/// A keyword just typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found<'a> {
    /// The snippet.
    pub id: &'a str,
    /// Characters to erase before the cursor (or before the delimiter, when
    /// it is kept).
    pub erase: usize,
    /// The cursor is after a delimiter that stays.
    pub delimiter_kept: bool,
}

/// Ends a keyword in the "after a delimiter" modes. Not `Enter` nor `Tab`:
/// they already sent the message or changed the field.
pub fn is_delimiter(c: char) -> bool {
    matches!(
        c,
        ' ' | '\u{A0}' | '\u{202F}' | '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}'
    )
}

pub struct Matcher {
    rules: Rules,
    /// Characters of each keyword.
    keywords: Vec<Vec<char>>,
    buffer: Vec<char>,
    capacity: usize,
}

impl Matcher {
    pub fn new(rules: Rules) -> Self {
        let keywords: Vec<Vec<char>> = rules
            .keywords
            .iter()
            .map(|(k, _)| k.chars().collect())
            .collect();
        // The character before the keyword, and the delimiter after it.
        let capacity = keywords.iter().map(Vec::len).max().unwrap_or(0) + 2;
        Self {
            rules,
            keywords,
            buffer: Vec::with_capacity(capacity),
            capacity,
        }
    }

    /// The text before the cursor is no longer known (click, arrow, other
    /// window…).
    pub fn clear(&mut self) {
        self.buffer.fill('\0');
        self.buffer.clear();
    }

    pub fn backspace(&mut self) {
        self.buffer.pop();
    }

    /// A character was typed; the keyword it completes, if any. No
    /// allocation.
    pub fn push(&mut self, c: char) -> Option<Found<'_>> {
        if self.buffer.len() == self.capacity {
            self.buffer.copy_within(1.., 0);
            self.buffer.pop();
        }
        self.buffer.push(c);
        let (typed, kept, discarded) = match self.rules.mode {
            ExpansionMode::Immediate => (self.buffer.as_slice(), false, 0),
            _ if !is_delimiter(c) => return None,
            ExpansionMode::AfterDelimiter => (&self.buffer[..self.buffer.len() - 1], true, 0),
            ExpansionMode::AfterDelimiterDiscard => {
                (&self.buffer[..self.buffer.len() - 1], false, 1)
            }
        };
        let mut best: Option<usize> = None;
        for (i, keyword) in self.keywords.iter().enumerate() {
            if keyword.is_empty()
                || typed.last() != keyword.last()
                || !typed.ends_with(keyword)
                || best.is_some_and(|b| self.keywords[b].len() >= keyword.len())
            {
                continue;
            }
            let before = typed[..typed.len() - keyword.len()].last();
            if self.rules.within_words || before.is_none_or(|b| !b.is_alphanumeric() && *b != '_') {
                best = Some(i);
            }
        }
        let best = best?;
        let erase = self.keywords[best].len() + discarded;
        self.clear();
        Some(Found {
            id: &self.rules.keywords[best].1,
            erase,
            delimiter_kept: kept,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matcher(keywords: &[&str], mode: ExpansionMode, within_words: bool) -> Matcher {
        Matcher::new(Rules {
            keywords: keywords
                .iter()
                .map(|k| ((*k).to_owned(), format!("id{k}")))
                .collect(),
            mode,
            within_words,
        })
    }

    /// `<` is a backspace, `|` clears. Every keyword found.
    fn typed(m: &mut Matcher, text: &str) -> Vec<(String, usize, bool)> {
        m.clear();
        let mut found = Vec::new();
        for c in text.chars() {
            match c {
                '<' => m.backspace(),
                '|' => m.clear(),
                c => {
                    if let Some(f) = m.push(c) {
                        found.push((f.id.to_owned(), f.erase, f.delimiter_kept));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn immediate_expansion_at_the_start_of_a_word() {
        let mut m = matcher(&[";adr", "mél"], ExpansionMode::Immediate, false);
        let adr = vec![("id;adr".to_owned(), 4, false)];
        assert_eq!(typed(&mut m, ";adr"), adr);
        assert_eq!(typed(&mut m, "Voici un long texte puis ;adr"), adr);
        assert_eq!(typed(&mut m, "(;adr"), adr);
        assert_eq!(typed(&mut m, "mot;adr"), []);
        assert_eq!(typed(&mut m, ";Adr"), []);
        assert_eq!(typed(&mut m, ";ad|r"), []);
        assert_eq!(typed(&mut m, ";adx<r"), adr);
        assert_eq!(typed(&mut m, "mél"), [("idmél".to_owned(), 3, false)]);
        assert_eq!(typed(&mut m, "camél"), []);
        // Twice in a row: the text before the second is a snippet.
        assert_eq!(typed(&mut m, ";adr;adr").len(), 2);
    }

    #[test]
    fn within_words_and_the_longest_keyword() {
        let mut m = matcher(&["adr", ";adr"], ExpansionMode::Immediate, true);
        assert_eq!(typed(&mut m, "motadr")[0].0, "idadr");
        assert_eq!(typed(&mut m, "mot;adr")[0].0, "id;adr");
    }

    #[test]
    fn after_a_delimiter() {
        let mut kept = matcher(&["adr"], ExpansionMode::AfterDelimiter, false);
        assert_eq!(typed(&mut kept, "adr"), []);
        assert_eq!(typed(&mut kept, "adr "), [("idadr".to_owned(), 3, true)]);
        assert_eq!(typed(&mut kept, "un adr)"), [("idadr".to_owned(), 3, true)]);
        assert_eq!(typed(&mut kept, "adresse "), []);
        assert_eq!(typed(&mut kept, "cadr "), []);
        // Enter and Tab are not delimiters.
        assert_eq!(typed(&mut kept, "adr\n"), []);
        let mut discard = matcher(&["adr"], ExpansionMode::AfterDelimiterDiscard, false);
        assert_eq!(
            typed(&mut discard, "adr,"),
            [("idadr".to_owned(), 4, false)]
        );
    }

    #[test]
    fn debug_shows_no_keyword() {
        let m = matcher(&["secret"], ExpansionMode::Immediate, false);
        assert!(!format!("{:?}", m.rules).contains("secret"));
    }
}
