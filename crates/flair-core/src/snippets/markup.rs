//! The light formatting of snippets, a subset of Markdown proper to Flair:
//!
//! | Style | Source | HTML |
//! |---|---|---|
//! | bold | `**text**` | `<b>` |
//! | italic | `*text*` | `<i>` |
//! | underline | `++text++` | `<u>` |
//! | strikethrough | `~~text~~` | `<s>` |
//! | link | `[text](https://example.org)` | `<a href="…">` |
//! | literal char | `\*`, `\{`, `\\`… | the char |
//!
//! Placeholders are cut out first and kept whole: their value is always
//! literal text, and they may sit in a link, address included. Styles nest
//! (`**bold *and italic***`); a marker without partner stays text. Links
//! only accept `http://`, `https://` and `mailto:`. No headings, lists,
//! code nor images; line breaks are kept.
//!
//! Emphasis follows the delimiter algorithm of CommonMark, simplified: a
//! marker opens when followed by a non-space, closes when preceded by one,
//! and closes the nearest opener of its kind; markers between them that
//! found no partner become text. Linear in practice, never recursive on the
//! input size except for link labels (links do not nest).

use std::ops::Range;

use super::placeholder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
}

/// The parsed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Text(String),
    /// Source of a placeholder, braces included (`{date format="d MMMM"}`).
    Placeholder(String),
    Styled(Style, Vec<Node>),
    Link {
        label: Vec<Node>,
        /// Text and placeholders only.
        url: Vec<Node>,
    },
}

/// Where a style or a link is in the source, for the editor (highlighting,
/// removing formatting). Byte ranges; the formatted part is
/// `open.end..close.start`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// `None` for a link: `open` is its `[`, `close` its `](address)`.
    pub style: Option<Style>,
    pub open: Range<usize>,
    pub close: Range<usize>,
}

impl Mark {
    /// The formatted part, markers excluded.
    pub fn inner(&self) -> Range<usize> {
        self.open.end..self.close.start
    }
}

/// Value of a placeholder, from its source; `None` keeps it as typed.
pub type Resolve<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Keeps every placeholder as typed.
pub fn keep(_: &str) -> Option<String> {
    None
}

/// Accepted link schemes.
pub(super) const SCHEMES: [&str; 3] = ["http://", "https://", "mailto:"];

/// What the lexer found.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Node(Node),
    /// A run of `*`, `+` or `~`, starting at byte `at` of the source.
    Delim {
        ch: char,
        len: usize,
        open: bool,
        close: bool,
        at: usize,
    },
    LinkOpen {
        at: usize,
    },
    /// `](address)`, with the address parsed and its source.
    LinkEnd {
        url: Vec<Node>,
        source: String,
        at: usize,
    },
}

fn push_text(items: &mut Vec<Item>, text: &str) {
    if let Some(Item::Node(Node::Text(last))) = items.last_mut() {
        last.push_str(text);
    } else {
        items.push(Item::Node(Node::Text(text.to_owned())));
    }
}

/// `](…)` at `rest` (which starts with `]`): the address and the length of
/// the whole, when the scheme is accepted.
fn link_end(rest: &str) -> Option<(Vec<Node>, usize)> {
    let after = rest.strip_prefix("](")?;
    let mut url: Vec<Node> = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    loop {
        let tail = &after[i..];
        let c = tail.chars().next()?;
        match c {
            ')' => break,
            '\n' | '\r' | ' ' | '\t' => return None,
            '{' if let Some(len) = placeholder::span_at(tail) => {
                if !text.is_empty() {
                    url.push(Node::Text(std::mem::take(&mut text)));
                }
                url.push(Node::Placeholder(tail[..len].to_owned()));
                i += len;
            }
            _ => {
                text.push(c);
                i += c.len_utf8();
            }
        }
    }
    if !text.is_empty() {
        url.push(Node::Text(text));
    }
    let scheme_ok = match url.first() {
        Some(Node::Text(t)) => SCHEMES.iter().any(|s| {
            t.get(..s.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(s))
        }),
        _ => false,
    };
    // `](` + address + `)`
    scheme_ok.then_some((url, 2 + i + 1))
}

fn lex(source: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut prev: Option<char> = None;
    let mut i = 0;
    while i < source.len() {
        let rest = &source[i..];
        let Some(c) = rest.chars().next() else { break };
        match c {
            '\\' => {
                let next = rest[1..].chars().next();
                match next {
                    Some(n) if n.is_ascii_punctuation() => {
                        push_text(&mut items, n.encode_utf8(&mut [0; 4]));
                        i += 1 + n.len_utf8();
                        prev = Some(n);
                        continue;
                    }
                    _ => push_text(&mut items, "\\"),
                }
            }
            '{' if let Some(len) = placeholder::span_at(rest) => {
                items.push(Item::Node(Node::Placeholder(rest[..len].to_owned())));
                i += len;
                prev = Some('}');
                continue;
            }
            '*' | '+' | '~' => {
                let len = rest.chars().take_while(|&x| x == c).count();
                let next = rest[len..].chars().next();
                // `+` and `~` only count by pairs: a single one is text.
                if c != '*' && len < 2 {
                    push_text(&mut items, &rest[..len]);
                } else {
                    let open = next.is_some_and(|n| !n.is_whitespace());
                    let close = prev.is_some_and(|p| !p.is_whitespace());
                    if open || close {
                        items.push(Item::Delim {
                            ch: c,
                            len,
                            open,
                            close,
                            at: i,
                        });
                    } else {
                        push_text(&mut items, &rest[..len]);
                    }
                }
                i += len;
                prev = Some(c);
                continue;
            }
            '[' => items.push(Item::LinkOpen { at: i }),
            ']' if let Some((url, len)) = link_end(rest) => {
                items.push(Item::LinkEnd {
                    url,
                    source: rest[..len].to_owned(),
                    at: i,
                });
                i += len;
                prev = Some(')');
                continue;
            }
            _ => push_text(&mut items, c.encode_utf8(&mut [0; 4])),
        }
        i += c.len_utf8();
        prev = Some(c);
    }
    items
}

/// Pairs `[` with `](…)`: the nearest `[` wins, links do not nest.
fn links(items: Vec<Item>, marks: &mut Vec<Mark>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let mut opened: Option<usize> = None;
    for item in items {
        match item {
            Item::LinkOpen { .. } => {
                if let Some(old) = opened {
                    out[old] = Item::Node(Node::Text("[".into()));
                }
                opened = Some(out.len());
                out.push(item);
            }
            Item::LinkEnd { url, source, at } => match opened.take() {
                Some(start) => {
                    let label = out.split_off(start + 1);
                    if let Some(Item::LinkOpen { at: open }) = out.pop() {
                        marks.push(Mark {
                            style: None,
                            open: open..open + 1,
                            close: at..at + source.len(),
                        });
                    }
                    out.push(Item::Node(Node::Link {
                        label: emphasis(label, marks),
                        url,
                    }));
                }
                None => push_text(&mut out, &source),
            },
            other => out.push(other),
        }
    }
    if let Some(start) = opened {
        out[start] = Item::Node(Node::Text("[".into()));
    }
    out
}

/// Pairs the style markers of one level (the text, or a link label).
fn emphasis(mut items: Vec<Item>, marks: &mut Vec<Mark>) -> Vec<Node> {
    let mut openers: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let Item::Delim {
            ch,
            len,
            open,
            close,
            at,
        } = items[i]
        else {
            i += 1;
            continue;
        };
        // `+` and `~` only pair by twos, on both sides: what is left of a
        // `~~~` closer (one `~`) closes nothing.
        let found = (close && (ch == '*' || len >= 2))
            .then(|| {
                openers.iter().rposition(|&o| {
                    matches!(items[o], Item::Delim { ch: c, len: l, .. }
                        if c == ch && (ch == '*' || l >= 2))
                })
            })
            .flatten();
        let Some(slot) = found else {
            if open {
                openers.push(i);
            }
            i += 1;
            continue;
        };
        let o = openers[slot];
        let Item::Delim {
            len: olen, at: oat, ..
        } = items[o]
        else {
            i += 1;
            continue;
        };
        let used = if ch == '*' && (olen < 2 || len < 2) {
            1
        } else {
            2
        };
        let style = match (ch, used) {
            ('*', 1) => Style::Italic,
            ('*', _) => Style::Bold,
            ('+', _) => Style::Underline,
            _ => Style::Strike,
        };
        // The opener gives its last chars, the closer its first ones.
        marks.push(Mark {
            style: Some(style),
            open: oat + olen - used..oat + olen,
            close: at..at + used,
        });
        // Openers inside the styled part found no partner: text.
        openers.truncate(slot);
        let inner: Vec<Item> = items.drain(o + 1..i).collect();
        items.insert(o + 1, Item::Node(Node::Styled(style, finish(inner))));
        let mut closer = o + 2;
        if let Item::Delim { len: l, at: a, .. } = &mut items[closer] {
            *l -= used;
            *a += used;
        }
        if let Item::Delim { len: l, .. } = &mut items[o] {
            *l -= used;
        }
        if matches!(items[o], Item::Delim { len: 0, .. }) {
            items.remove(o);
            closer -= 1;
        } else {
            openers.push(o);
        }
        if matches!(items[closer], Item::Delim { len: 0, .. }) {
            items.remove(closer);
            i = closer;
        } else {
            // What is left of the closer may close an older opener.
            i = closer;
        }
    }
    finish(items)
}

/// Remaining markers become text; neighbor texts are merged.
fn finish(items: Vec<Item>) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::new();
    for item in items {
        let node = match item {
            Item::Node(node) => node,
            Item::Delim { ch, len, .. } => Node::Text(ch.to_string().repeat(len)),
            Item::LinkOpen { .. } => Node::Text("[".into()),
            Item::LinkEnd { source, .. } => Node::Text(source),
        };
        match (out.last_mut(), node) {
            (Some(Node::Text(last)), Node::Text(text)) => last.push_str(&text),
            (_, node) => out.push(node),
        }
    }
    out
}

/// Parses a snippet source. Never fails: what is not formatting is text.
pub fn parse(source: &str) -> Vec<Node> {
    parse_marked(source).0
}

/// The styles and links of a source and where their markers are, in no
/// particular order.
pub fn marks(source: &str) -> Vec<Mark> {
    parse_marked(source).1
}

fn parse_marked(source: &str) -> (Vec<Node>, Vec<Mark>) {
    let mut marks = Vec::new();
    let items = links(lex(source), &mut marks);
    let nodes = emphasis(items, &mut marks);
    (nodes, marks)
}

/// Whether the text has any formatting (then it is copied as HTML too).
pub fn has_formatting(nodes: &[Node]) -> bool {
    nodes
        .iter()
        .any(|n| matches!(n, Node::Styled(..) | Node::Link { .. }))
}

fn value(source: &str, resolve: Resolve<'_>) -> String {
    resolve(source).unwrap_or_else(|| source.to_owned())
}

/// Plain text: markers removed; a link gives `text (address)`, or the
/// address alone when it is its text.
pub fn plain(nodes: &[Node], resolve: Resolve<'_>) -> String {
    let mut out = String::new();
    plain_into(nodes, resolve, &mut out);
    out
}

fn plain_into(nodes: &[Node], resolve: Resolve<'_>, out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Placeholder(p) => out.push_str(&value(p, resolve)),
            Node::Styled(_, children) => plain_into(children, resolve, out),
            Node::Link { label, url } => {
                let label = plain(label, resolve);
                let url = plain(url, resolve);
                if label == url || label.is_empty() {
                    out.push_str(&url);
                } else {
                    out.push_str(&label);
                    out.push_str(" (");
                    out.push_str(&url);
                    out.push(')');
                }
            }
        }
    }
}

fn escape_into(text: &str, out: &mut String, line_breaks: bool) {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\r' if line_breaks && chars.peek() == Some(&'\n') => {}
            '\n' | '\r' if line_breaks => out.push_str("<br>"),
            _ => out.push(c),
        }
    }
}

/// Percent-encoding of a value put in a link address (UTF-8, `%20` for a
/// space).
pub fn percent_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Minimal HTML fragment: every text escaped, line breaks as `<br>`. A
/// placeholder value in a link address is percent-encoded, unless it has
/// the `raw` modifier (or is kept as typed).
pub fn html(nodes: &[Node], resolve: Resolve<'_>) -> String {
    let mut out = String::new();
    html_into(nodes, resolve, &mut out);
    out
}

fn html_into(nodes: &[Node], resolve: Resolve<'_>, out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => escape_into(t, out, true),
            Node::Placeholder(p) => escape_into(&value(p, resolve), out, true),
            Node::Styled(style, children) => {
                let tag = match style {
                    Style::Bold => "b",
                    Style::Italic => "i",
                    Style::Underline => "u",
                    Style::Strike => "s",
                };
                out.push('<');
                out.push_str(tag);
                out.push('>');
                html_into(children, resolve, out);
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
            Node::Link { label, url } => {
                let mut address = String::new();
                for part in url {
                    match part {
                        Node::Placeholder(p) => match resolve(p) {
                            Some(v) if placeholder::is_raw(p) => address.push_str(&v),
                            Some(v) => address.push_str(&percent_encode(&v)),
                            None => address.push_str(p),
                        },
                        other => plain_into(std::slice::from_ref(other), resolve, &mut address),
                    }
                }
                out.push_str("<a href=\"");
                escape_into(&address, out, false);
                out.push_str("\">");
                if label.is_empty() {
                    escape_into(&address, out, false);
                } else {
                    html_into(label, resolve, out);
                }
                out.push_str("</a>");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain_of(source: &str) -> String {
        plain(&parse(source), &keep)
    }

    fn html_of(source: &str) -> String {
        html(&parse(source), &keep)
    }

    #[test]
    fn a_single_tilde_left_of_a_closer_closes_nothing() {
        // Found by proptest: used to subtract with overflow.
        // The nearest opener is closed; the `~` left is text.
        assert_eq!(html_of("~~( ~~/~~~"), "~~( <s>/</s>~");
        assert_eq!(html_of("++a ++b+++"), "++a <u>b</u>+");
    }

    /// `source → plain text / HTML`.
    const CASES: &[(&str, &str, &str)] = &[
        ("Bonjour", "Bonjour", "Bonjour"),
        ("**gras**", "gras", "<b>gras</b>"),
        ("*italique*", "italique", "<i>italique</i>"),
        ("++souligné++", "souligné", "<u>souligné</u>"),
        ("~~barré~~", "barré", "<s>barré</s>"),
        (
            "**gras *et italique***",
            "gras et italique",
            "<b>gras <i>et italique</i></b>",
        ),
        ("***les deux***", "les deux", "<i><b>les deux</b></i>"),
        ("*a **b** c*", "a b c", "<i>a <b>b</b> c</i>"),
        ("un**mot**ici", "unmotici", "un<b>mot</b>ici"),
        (
            "~~**barré gras**~~ et ++*souligné italique*++",
            "barré gras et souligné italique",
            "<s><b>barré gras</b></s> et <u><i>souligné italique</i></u>",
        ),
        // Orphans and spaces: text.
        ("**pas fermé", "**pas fermé", "**pas fermé"),
        ("pas ouvert**", "pas ouvert**", "pas ouvert**"),
        ("2 * 3 * 4", "2 * 3 * 4", "2 * 3 * 4"),
        ("a + b ++ c", "a + b ++ c", "a + b ++ c"),
        ("~ et ~~", "~ et ~~", "~ et ~~"),
        ("** espace**", "** espace**", "** espace**"),
        ("*", "*", "*"),
        ("C++ et C++", "C++ et C++", "C++ et C++"),
        // Escapes.
        (r"\*pas italique\*", "*pas italique*", "*pas italique*"),
        (r"\{date\}", "{date}", "{date}"),
        (r"a\\b", r"a\b", r"a\b"),
        (r"a\b", r"a\b", r"a\b"),
        (r"fin\", r"fin\", r"fin\"),
        // Links.
        (
            "[site](https://exemple.fr)",
            "site (https://exemple.fr)",
            "<a href=\"https://exemple.fr\">site</a>",
        ),
        (
            "[https://exemple.fr](https://exemple.fr)",
            "https://exemple.fr",
            "<a href=\"https://exemple.fr\">https://exemple.fr</a>",
        ),
        (
            "[écrire](mailto:a@b.fr)",
            "écrire (mailto:a@b.fr)",
            "<a href=\"mailto:a@b.fr\">écrire</a>",
        ),
        (
            "[**gras** lien](http://x.fr/a?b=1&c=2)",
            "gras lien (http://x.fr/a?b=1&c=2)",
            "<a href=\"http://x.fr/a?b=1&amp;c=2\"><b>gras</b> lien</a>",
        ),
        (
            "[](https://x.fr)",
            "https://x.fr",
            "<a href=\"https://x.fr\">https://x.fr</a>",
        ),
        // Refused schemes stay text.
        (
            "[clic](javascript:alert(1))",
            "[clic](javascript:alert(1))",
            "[clic](javascript:alert(1))",
        ),
        ("[f](file:///etc)", "[f](file:///etc)", "[f](file:///etc)"),
        ("[pas de lien]", "[pas de lien]", "[pas de lien]"),
        ("[a](https://x y)", "[a](https://x y)", "[a](https://x y)"),
        (
            "[a [b](https://b.fr) c]",
            "[a b (https://b.fr) c]",
            "[a <a href=\"https://b.fr\">b</a> c]",
        ),
        (
            "**gras [lien](https://x.fr)**",
            "gras lien (https://x.fr)",
            "<b>gras <a href=\"https://x.fr\">lien</a></b>",
        ),
        // A link does not take the marker of the outside.
        (
            "*a [b*](https://x.fr)",
            "*a b* (https://x.fr)",
            "*a <a href=\"https://x.fr\">b*</a>",
        ),
        // HTML is escaped, line breaks kept.
        (
            "<b>\"a\" & b</b>\nligne 2\r\nligne 3",
            "<b>\"a\" & b</b>\nligne 2\r\nligne 3",
            "&lt;b&gt;&quot;a&quot; &amp; b&lt;/b&gt;<br>ligne 2<br>ligne 3",
        ),
        // Placeholders are opaque.
        (
            r#"{date format="**d**"} et **{clipboard}**"#,
            r#"{date format="**d**"} et {clipboard}"#,
            r#"{date format=&quot;**d**&quot;} et <b>{clipboard}</b>"#,
        ),
        ("{date*} *x*", "{date*} x", "{date*} <i>x</i>"),
    ];

    #[test]
    fn marks_locate_the_markers() {
        let source = "a ***b*** [**c**](https://x.org) 2 * 3";
        let mut found = marks(source);
        found.sort_by_key(|m| m.open.start);
        let found: Vec<_> = found
            .iter()
            .map(|m| (m.style, &source[m.inner()]))
            .collect();
        assert_eq!(
            found,
            [
                // As CommonMark: `<em><strong>b</strong></em>`.
                (Some(Style::Italic), "**b**"),
                (Some(Style::Bold), "b"),
                (None, "**c**"),
                (Some(Style::Bold), "c"),
            ]
        );
    }

    #[test]
    fn source_to_plain_and_html() {
        for (source, expected_plain, expected_html) in CASES {
            assert_eq!(plain_of(source), *expected_plain, "plain: {source}");
            assert_eq!(html_of(source), *expected_html, "html: {source}");
        }
    }

    #[test]
    fn formatting_is_detected() {
        assert!(!has_formatting(&parse("texte {date} *seul")));
        assert!(has_formatting(&parse("**gras**")));
        assert!(has_formatting(&parse("[a](https://a.fr)")));
    }

    #[test]
    fn placeholder_values_are_literal_and_encoded_in_addresses() {
        let resolve = |source: &str| -> Option<String> {
            match source {
                "{clipboard}" => Some("**pas gras** <b>".into()),
                r#"{argument name="n°"}"# => Some("12 34/é".into()),
                r#"{argument name="q" | raw}"# => Some("a b".into()),
                _ => None,
            }
        };
        let nodes = parse("**{clipboard}**");
        assert_eq!(plain(&nodes, &resolve), "**pas gras** <b>");
        assert_eq!(html(&nodes, &resolve), "<b>**pas gras** &lt;b&gt;</b>");

        let nodes = parse(r#"[ticket](https://suivi.exemple.fr/{argument name="n°"})"#);
        assert_eq!(
            html(&nodes, &resolve),
            "<a href=\"https://suivi.exemple.fr/12%2034%2F%C3%A9\">ticket</a>"
        );
        assert_eq!(
            plain(&nodes, &resolve),
            "ticket (https://suivi.exemple.fr/12 34/é)"
        );
        let nodes = parse(r#"[q](https://x.fr/?q={argument name="q" | raw})"#);
        assert_eq!(
            html(&nodes, &resolve),
            "<a href=\"https://x.fr/?q=a b\">q</a>"
        );
        // A placeholder cannot be the scheme.
        assert!(!has_formatting(&parse("[a]({clipboard})")));
    }

    mod props {
        use super::super::*;
        use proptest::prelude::*;

        /// Words with no marker char, joined with markers around some.
        fn styled() -> impl Strategy<Value = (String, String)> {
            let word = "[a-zA-Zéà0-9]{1,8}";
            let marker = prop::sample::select(vec!["", "**", "*", "++", "~~"]);
            prop::collection::vec((word, marker), 1..12).prop_map(|parts| {
                let mut source = Vec::new();
                let mut text = Vec::new();
                for (word, marker) in parts {
                    source.push(format!("{marker}{word}{marker}"));
                    text.push(word);
                }
                (source.join(" "), text.join(" "))
            })
        }

        proptest! {
            #[test]
            fn parsing_never_panics(source in "\\PC{0,200}") {
                let nodes = parse(&source);
                let _ = plain(&nodes, &keep);
                let _ = html(&nodes, &keep);
            }

            #[test]
            fn parsing_never_panics_on_markers(source in "[*+~\\[\\]()\\\\{}a h:/ \n]{0,120}") {
                let nodes = parse(&source);
                let _ = plain(&nodes, &keep);
                let _ = html(&nodes, &keep);
            }

            #[test]
            fn plain_text_has_no_recognized_marker((source, text) in styled()) {
                prop_assert_eq!(plain(&parse(&source), &keep), text);
            }

            #[test]
            fn removing_the_marks_gives_the_plain_text((source, text) in styled()) {
                // Styles only here: removing their markers is the plain text.
                let mut ranges: Vec<_> = marks(&source)
                    .into_iter()
                    .flat_map(|m| [m.open, m.close])
                    .collect();
                ranges.sort_by_key(|r| std::cmp::Reverse(r.start));
                let mut stripped = source.clone();
                for r in ranges {
                    stripped.replace_range(r, "");
                }
                prop_assert_eq!(stripped, text);
            }

            #[test]
            fn marks_are_on_markers(source in "[*+~\\[\\]()a h:/ \n]{0,120}") {
                for m in marks(&source) {
                    let open = &source[m.open.clone()];
                    let close = &source[m.close.clone()];
                    match m.style {
                        None => {
                            prop_assert_eq!(open, "[");
                            prop_assert!(close.starts_with("]("));
                        }
                        Some(style) => {
                            let marker = match style {
                                Style::Bold => "**",
                                Style::Italic => "*",
                                Style::Underline => "++",
                                Style::Strike => "~~",
                            };
                            prop_assert_eq!(open, marker);
                            prop_assert_eq!(close, marker);
                        }
                    }
                    prop_assert!(m.open.end <= m.close.start);
                }
            }
        }
    }
}
