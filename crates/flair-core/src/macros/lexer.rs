//! A small lexer of macro scripts, for the editor (highlighter, completion
//! context, comments): not Rhai's tokenizer, which stops at the first
//! error. It accepts any text, unfinished included (a string or comment
//! left open runs to the end), and never panics.

use std::ops::Range;

use super::catalog;

/// Keywords of Rhai shown in accent.
pub const KEYWORDS: &[&str] = &[
    "let", "const", "if", "else", "while", "loop", "for", "in", "break", "continue", "fn",
    "return", "switch", "try", "catch", "throw", "true", "false",
];

/// What a piece of a script is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    /// A function of Flair (`key`, `paste`…).
    Function,
    /// Another name: variable, function of the script or of Rhai.
    Name,
    /// A string or a character, quotes included.
    Text,
    /// `${…}` in a backtick string, delimiters included.
    Interpolation,
    Comment,
    Number,
    /// Operators, punctuation.
    Symbol,
}

/// A piece of the script: its byte range and kind. Spaces are in none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: Kind,
}

fn is_name_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_name_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    tokens: Vec<Token>,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.pos..].chars().next()
    }

    fn peek2(&self) -> Option<char> {
        let mut chars = self.text[self.pos..].chars();
        chars.next();
        chars.next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn push(&mut self, start: usize, kind: Kind) {
        if self.pos > start {
            self.tokens.push(Token {
                range: start..self.pos,
                kind,
            });
        }
    }

    /// Tokens until the end, or until a `}` closing an interpolation
    /// (`depth` braces deep) when `in_interpolation`.
    fn run(&mut self, in_interpolation: bool) {
        let mut depth = 0usize;
        while let Some(c) = self.peek() {
            let start = self.pos;
            if c.is_whitespace() {
                self.bump();
            } else if c == '/' && self.peek2() == Some('/') {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.bump();
                }
                self.push(start, Kind::Comment);
            } else if c == '/' && self.peek2() == Some('*') {
                self.block_comment();
                self.push(start, Kind::Comment);
            } else if c == '"' || c == '\'' {
                self.quoted(c);
                self.push(start, Kind::Text);
            } else if c == '`' {
                self.backtick();
            } else if c.is_ascii_digit() {
                while self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                {
                    // `0..3` is a range: the number stops before it.
                    if self.peek() == Some('.') && self.peek2() == Some('.') {
                        break;
                    }
                    self.bump();
                }
                self.push(start, Kind::Number);
            } else if is_name_start(c) {
                while self.peek().is_some_and(is_name_char) {
                    self.bump();
                }
                let word = &self.text[start..self.pos];
                let kind = if KEYWORDS.contains(&word) {
                    Kind::Keyword
                } else if catalog::get(word).is_some() {
                    Kind::Function
                } else {
                    Kind::Name
                };
                self.push(start, kind);
            } else {
                if in_interpolation {
                    if c == '{' {
                        depth += 1;
                    } else if c == '}' {
                        if depth == 0 {
                            return;
                        }
                        depth -= 1;
                    }
                }
                self.bump();
                self.push(start, Kind::Symbol);
            }
        }
    }

    /// `/* … */`, nested as in Rhai.
    fn block_comment(&mut self) {
        self.pos += 2;
        let mut depth = 1;
        while let Some(c) = self.bump() {
            if c == '/' && self.peek() == Some('*') {
                self.bump();
                depth += 1;
            } else if c == '*' && self.peek() == Some('/') {
                self.bump();
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
        }
    }

    /// `"…"` or `'…'`, `\` escaping the next char; a line break ends an
    /// unfinished one (the rest of the script stays readable).
    fn quoted(&mut self, quote: char) {
        self.bump();
        while let Some(c) = self.peek() {
            if c == '\n' {
                return;
            }
            self.bump();
            if c == '\\' {
                self.bump();
            } else if c == quote {
                return;
            }
        }
    }

    /// `` `…${expr}…` ``: the text parts as text, each interpolation as its
    /// delimiters and the tokens of its expression.
    fn backtick(&mut self) {
        let mut start = self.pos;
        self.bump();
        while let Some(c) = self.peek() {
            if c == '`' {
                self.bump();
                self.push(start, Kind::Text);
                return;
            }
            if c == '$' && self.peek2() == Some('{') {
                self.push(start, Kind::Text);
                let open = self.pos;
                self.pos += 2;
                self.push(open, Kind::Interpolation);
                self.run(true);
                let close = self.pos;
                if self.peek() == Some('}') {
                    self.bump();
                    self.push(close, Kind::Interpolation);
                }
                start = self.pos;
                continue;
            }
            self.bump();
            if c == '\\' {
                self.bump();
            }
        }
        self.push(start, Kind::Text);
    }
}

/// The tokens of `text`, in order, without overlap.
pub fn tokens(text: &str) -> Vec<Token> {
    let mut lexer = Lexer {
        text,
        pos: 0,
        tokens: Vec::new(),
    };
    lexer.run(false);
    lexer.tokens
}

/// Whether the byte `offset` is inside a comment or a string (not in an
/// interpolation): no completion of names there.
pub fn in_text_or_comment(text: &str, offset: usize) -> bool {
    tokens(text).iter().any(|t| {
        matches!(t.kind, Kind::Text | Kind::Comment)
            && t.range.start < offset
            && (offset < t.range.end || (offset == t.range.end && !closed(text, t)))
    })
}

/// Whether a string or comment token is finished.
pub(crate) fn closed(text: &str, token: &Token) -> bool {
    let s = &text[token.range.clone()];
    match token.kind {
        Kind::Comment if s.starts_with("//") => false,
        Kind::Comment => s.len() >= 4 && s.ends_with("*/"),
        Kind::Text => {
            let mut chars = s.chars();
            let first = chars.next();
            s.len() >= 2 && first == s.chars().last() && !s.ends_with("\\\"")
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, Kind)> {
        tokens(text)
            .into_iter()
            .map(|t| (&text[t.range], t.kind))
            .collect()
    }

    #[test]
    fn a_script_in_pieces() {
        assert_eq!(
            kinds("let n = 3; // trois\nkey(\"ctrl+t\");"),
            [
                ("let", Kind::Keyword),
                ("n", Kind::Name),
                ("=", Kind::Symbol),
                ("3", Kind::Number),
                (";", Kind::Symbol),
                ("// trois", Kind::Comment),
                ("key", Kind::Function),
                ("(", Kind::Symbol),
                ("\"ctrl+t\"", Kind::Text),
                (")", Kind::Symbol),
                (";", Kind::Symbol),
            ]
        );
    }

    #[test]
    fn interpolations_are_told_apart() {
        assert_eq!(
            kinds("`a ${url_encode(c)} b`"),
            [
                ("`a ", Kind::Text),
                ("${", Kind::Interpolation),
                ("url_encode", Kind::Function),
                ("(", Kind::Symbol),
                ("c", Kind::Name),
                (")", Kind::Symbol),
                ("}", Kind::Interpolation),
                (" b`", Kind::Text),
            ]
        );
        // Braces inside the expression do not close it.
        assert_eq!(
            kinds("`${#{a: 1}.a}`")
                .iter()
                .filter(|(_, k)| *k == Kind::Interpolation)
                .count(),
            2
        );
    }

    #[test]
    fn unfinished_pieces_run_to_their_end() {
        assert_eq!(kinds("/* a /* b */ c"), [("/* a /* b */ c", Kind::Comment)]);
        assert_eq!(
            kinds("paste(\"abc\nkey"),
            [
                ("paste", Kind::Function),
                ("(", Kind::Symbol),
                ("\"abc", Kind::Text),
                ("key", Kind::Function),
            ]
        );
        assert_eq!(
            kinds("`abc ${x"),
            [
                ("`abc ", Kind::Text),
                ("${", Kind::Interpolation),
                ("x", Kind::Name)
            ]
        );
        assert_eq!(
            kinds("for i in 0..3"),
            [
                ("for", Kind::Keyword),
                ("i", Kind::Name),
                ("in", Kind::Keyword),
                ("0", Kind::Number),
                (".", Kind::Symbol),
                (".", Kind::Symbol),
                ("3", Kind::Number),
            ]
        );
        assert_eq!(
            kinds("let été = \"\\\"\";"),
            [
                ("let", Kind::Keyword),
                ("été", Kind::Name),
                ("=", Kind::Symbol),
                ("\"\\\"\"", Kind::Text),
                (";", Kind::Symbol),
            ]
        );
    }

    #[test]
    fn strings_and_comments_hide_names() {
        let text = "key(\"ta // x\nlet a = 1; // b";
        assert!(in_text_or_comment(text, 6));
        assert!(in_text_or_comment(text, text.len()));
        assert!(!in_text_or_comment(
            text,
            text.find("let").expect("let") + 2
        ));
        assert!(!in_text_or_comment("key(\"a\") ", 9));
        // A line comment ends with its line.
        assert!(!in_text_or_comment("// a\nke", 7));
    }

    proptest::proptest! {
        /// Any text: no panic, tokens in order, on char boundaries.
        #[test]
        fn never_panics(text in "\\PC{0,64}|[`$\\{\\}\"'/*\\\\a-z0-9 \n.]{0,64}") {
            let found = tokens(&text);
            let mut end = 0;
            for t in &found {
                proptest::prop_assert!(t.range.start >= end);
                proptest::prop_assert!(t.range.start < t.range.end);
                proptest::prop_assert!(text.is_char_boundary(t.range.start));
                proptest::prop_assert!(text.is_char_boundary(t.range.end));
                end = t.range.end;
            }
            proptest::prop_assert!(end <= text.len());
            for i in 0..=text.len() {
                let _ = in_text_or_comment(&text, i);
            }
        }
    }
}
