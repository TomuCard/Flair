//! Completion in the code of a macro (macros spec, section 4.3): what is
//! being typed at the cursor, and what can complete it. Pure: the editor
//! gives the names it knows (applications, snippets).

use super::lexer::{self, Kind, Token};
use super::{catalog, keys};

/// Where the cursor is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    /// A name in the code: functions, keywords, names of the script.
    Code,
    /// In the string of `key("…")`, after the last `+`.
    Key,
    /// In the string of `launch`, `focus`, `wait_window`.
    App,
    /// In the string of `snippet`, `paste_snippet`.
    Snippet,
}

/// What the completion replaces: `start..cursor` holds `typed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub context: Context,
    pub start: usize,
    pub typed: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A function of Flair: its description is `macro-fn-<label>`.
    Function,
    Keyword,
    /// A variable or a function of the script.
    Name,
    Key,
    App,
    Snippet,
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub kind: ItemKind,
    /// What replaces the typed text.
    pub insert: String,
    /// Where the cursor goes, in bytes from the end of `insert` back
    /// (inside the parentheses of a function).
    pub back: usize,
}

/// Functions whose first argument is an application.
const APP_FUNCTIONS: &[&str] = &["launch", "focus", "wait_window"];
const SNIPPET_FUNCTIONS: &[&str] = &["snippet", "paste_snippet"];

fn is_name_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// What can be completed at `cursor` (a byte offset on a char boundary);
/// `None` in a comment, in another string, or after `let` (a new name).
pub fn request(text: &str, cursor: usize) -> Option<Request> {
    if cursor > text.len() || !text.is_char_boundary(cursor) {
        return None;
    }
    let tokens = lexer::tokens(text);
    let inside = |t: &Token| {
        t.range.start < cursor
            && (cursor < t.range.end || (cursor == t.range.end && !lexer::closed(text, t)))
    };
    if let Some(i) = tokens.iter().position(inside) {
        let t = &tokens[i];
        return match t.kind {
            Kind::Text => in_string(text, &tokens, i, cursor),
            Kind::Comment => None,
            _ => in_code(text, &tokens, cursor),
        };
    }
    in_code(text, &tokens, cursor)
}

fn in_code(text: &str, tokens: &[Token], cursor: usize) -> Option<Request> {
    let before = &text[..cursor];
    let start = before
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_name_char(*c))
        .last()
        .map_or(cursor, |(i, _)| i);
    let typed = &text[start..cursor];
    if typed.starts_with(|c: char| c.is_ascii_digit()) || before[..start].ends_with('.') {
        return None;
    }
    // A name being declared is new: nothing to propose.
    let previous = tokens.iter().rev().find(|t| t.range.end <= start);
    if previous.is_some_and(|t| {
        t.kind == Kind::Keyword && matches!(&text[t.range.clone()], "let" | "const" | "fn" | "for")
    }) {
        return None;
    }
    Some(Request {
        context: Context::Code,
        start,
        typed: typed.to_owned(),
    })
}

fn in_string(text: &str, tokens: &[Token], index: usize, cursor: usize) -> Option<Request> {
    let string = &tokens[index];
    if !text[string.range.clone()].starts_with('"') {
        return None;
    }
    // `name(` just before: the first argument of a function.
    let open = tokens.get(index.checked_sub(1)?)?;
    let name = tokens.get(index.checked_sub(2)?)?;
    if &text[open.range.clone()] != "(" {
        return None;
    }
    let function = &text[name.range.clone()];
    let context = match function {
        "key" => Context::Key,
        f if APP_FUNCTIONS.contains(&f) => Context::App,
        f if SNIPPET_FUNCTIONS.contains(&f) => Context::Snippet,
        _ => return None,
    };
    let inner = string.range.start + 1;
    let start = if context == Context::Key {
        text[inner..cursor]
            .rfind('+')
            .map_or(inner, |i| inner + i + 1)
    } else {
        inner
    };
    let typed = &text[start..cursor];
    if typed.contains(['"', '\\', '\n']) {
        return None;
    }
    let typed = if context == Context::Key {
        typed.trim_start()
    } else {
        typed
    };
    Some(Request {
        context,
        start: cursor - typed.len(),
        typed: typed.to_owned(),
    })
}

/// The lines for a request: those starting with what is typed first, then
/// those containing it (case and accents ignored). `names` are the
/// applications or snippets, for those contexts.
pub fn items(text: &str, request: &Request, names: &[String]) -> Vec<Item> {
    let candidates: Vec<Item> = match request.context {
        Context::Code => code_candidates(text, request),
        Context::Key => key_candidates(),
        Context::App | Context::Snippet => {
            let kind = if request.context == Context::App {
                ItemKind::App
            } else {
                ItemKind::Snippet
            };
            names
                .iter()
                .map(|n| Item {
                    label: n.clone(),
                    kind,
                    insert: n.clone(),
                    back: 0,
                })
                .collect()
        }
    };
    let typed = crate::rank::fold_text(&request.typed);
    let mut starts = Vec::new();
    let mut contains = Vec::new();
    for item in candidates {
        let label = crate::rank::fold_text(&item.label);
        // Nothing to complete when the word is already whole (a function
        // still adds its parentheses).
        if label == typed && item.kind != ItemKind::Function {
            continue;
        }
        if label.starts_with(&typed) {
            starts.push(item);
        } else if !typed.is_empty() && label.contains(&typed) {
            contains.push(item);
        }
    }
    starts.extend(contains);
    starts
}

fn code_candidates(text: &str, request: &Request) -> Vec<Item> {
    let mut out: Vec<Item> = catalog::FUNCTIONS
        .iter()
        .map(|f| {
            let takes = f.forms.iter().any(|form| !form.is_empty());
            Item {
                label: f.name.to_owned(),
                kind: ItemKind::Function,
                insert: format!("{}()", f.name),
                back: usize::from(takes),
            }
        })
        .collect();
    out.extend(lexer::KEYWORDS.iter().map(|k| Item {
        label: (*k).to_owned(),
        kind: ItemKind::Keyword,
        insert: (*k).to_owned(),
        back: 0,
    }));
    for name in script_names(text, request.start) {
        if !out.iter().any(|i| i.label == name) {
            out.push(Item {
                insert: name.clone(),
                label: name,
                kind: ItemKind::Name,
                back: 0,
            });
        }
    }
    out
}

/// Variables (`let`, `const`, `for`) and functions (`fn`) of the script,
/// once, in order; not the one being typed at `start`.
fn script_names(text: &str, start: usize) -> Vec<String> {
    let tokens = lexer::tokens(text);
    let mut names: Vec<String> = Vec::new();
    for pair in tokens.windows(2) {
        let [keyword, name] = pair else { continue };
        let declares = keyword.kind == Kind::Keyword
            && matches!(&text[keyword.range.clone()], "let" | "const" | "fn" | "for");
        if declares && name.kind == Kind::Name && name.range.start != start {
            let name = &text[name.range.clone()];
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

fn key_candidates() -> Vec<Item> {
    let item = |name: String| Item {
        insert: name.clone(),
        label: name,
        kind: ItemKind::Key,
        back: 0,
    };
    keys::names()
        .map(|n| item(n.to_owned()))
        .chain((1..=24).map(|n| item(format!("f{n}"))))
        .collect()
}

/// `name` as the content of a string between `"`.
pub fn quoted(name: &str) -> String {
    name.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The request at the `|` of `marked`.
    fn at(marked: &str) -> (String, Option<Request>) {
        let cursor = marked.find('|').expect("cursor");
        let text = marked.replacen('|', "", 1);
        let request = request(&text, cursor);
        (text, request)
    }

    fn labels(marked: &str, names: &[&str]) -> Vec<String> {
        let (text, request) = at(marked);
        let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
        items(&text, &request.expect("request"), &names)
            .into_iter()
            .map(|i| i.label)
            .collect()
    }

    #[test]
    fn names_of_the_code() {
        let (_, r) = at("let client = 1;\nke|");
        let r = r.expect("request");
        assert_eq!(
            (r.context, r.start, r.typed.as_str()),
            (Context::Code, 16, "ke")
        );
        assert_eq!(labels("ke|", &[]), ["key", "can_send_keys"]);
        // Starting first, then containing.
        assert_eq!(labels("cli|", &[]), ["clipboard", "set_clipboard"]);
        assert_eq!(
            labels("let client = 1;\ncl|", &[]),
            ["clipboard", "client", "set_clipboard"]
        );
        assert!(labels("le|", &[]).contains(&"let".to_owned()));
        // A whole keyword: nothing; a whole function: its parentheses.
        assert!(labels("let|", &[]).is_empty());
        let (text, r) = at("key|");
        let key = &items(&text, &r.expect("request"), &[])[0];
        assert_eq!((key.insert.as_str(), key.back), ("key()", 1));
        let (text, r) = at("uu|");
        let uuid = &items(&text, &r.expect("request"), &[])[0];
        assert_eq!((uuid.insert.as_str(), uuid.back), ("uuid()", 0));
    }

    #[test]
    fn nothing_in_comments_strings_or_new_names() {
        assert_eq!(at("// ke|").1, None);
        assert_eq!(at("paste(\"ke|\");").1, None);
        assert_eq!(at("let ke|").1, None);
        assert_eq!(at("fn ma|").1, None);
        assert_eq!(at("x.le|").1, None);
        assert_eq!(at("3|").1, None);
        // After a finished string: the code again.
        assert_eq!(
            at("paste(\"a\") |").1.map(|r| r.context),
            Some(Context::Code)
        );
    }

    #[test]
    fn strings_of_flair_functions() {
        let (_, r) = at("key(\"ctrl+sh|");
        let r = r.expect("request");
        assert_eq!((r.context, r.typed.as_str()), (Context::Key, "sh"));
        assert_eq!(r.start, 10);
        assert_eq!(labels("key(\"ctrl+sh|", &[]), ["shift"]);
        assert!(labels("key(\"f1|\")", &[]).contains(&"f12".to_owned()));
        let (_, r) = at("launch(\"Fi|\");");
        assert_eq!(
            r.map(|r| (r.context, r.typed)),
            Some((Context::App, "Fi".to_owned()))
        );
        assert_eq!(
            labels("launch(\"fi|", &["Firefox", "Fichiers", "Notepad"]),
            ["Firefox", "Fichiers"]
        );
        assert_eq!(labels("focus(\"|", &["A", "B"]), ["A", "B"]);
        assert_eq!(
            labels("paste_snippet(\"adr|", &["Adresse", "Mon adresse"]),
            ["Adresse", "Mon adresse"]
        );
        // Not the second argument.
        assert_eq!(at("launch(\"a\", \"|").1, None);
    }

    #[test]
    fn names_are_quoted() {
        assert_eq!(quoted(r#"Le "bon""#), r#"Le \"bon\""#);
    }

    proptest! {
        #[test]
        fn never_panics(text in "\\PC{0,80}", at in 0usize..100) {
            let at = at.min(text.len());
            if let Some(r) = request(&text, at) {
                prop_assert!(r.start <= at);
                let _ = items(&text, &r, &["x".to_owned()]);
            }
        }
    }
}
