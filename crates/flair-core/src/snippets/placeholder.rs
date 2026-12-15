//! Placeholders (`{date}`, `{clipboard | trim}`, `{argument name="nom"}`):
//! where they are in a snippet text.
//!
//! This module only finds their extent, so that formatting never looks
//! inside them (a `{clipboard}` holding `**` makes nothing bold) and a
//! placeholder can sit in a link address. Their names, options and values
//! are checked and evaluated elsewhere: a span found here may still be an
//! unknown placeholder, which is then kept as typed.
//!
//! Syntax: `{` and a lowercase name (`[a-z][a-z0-9-]*`), then anything up to
//! the closing `}` on the same line; quoted values (`"…"`, `\"` inside) may
//! hold braces. `\{` is a literal brace.

/// Length in bytes of the placeholder starting at `text[0]` (which must be
/// `{`), `None` when no placeholder starts there.
pub fn span_at(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&b'{') {
        return None;
    }
    // Name: a lowercase letter, then lowercase letters, digits or dashes.
    let name_len = bytes[1..]
        .iter()
        .take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || **b == b'-')
        .count();
    if name_len == 0 || !bytes[1].is_ascii_lowercase() {
        return None;
    }
    let mut i = 1 + name_len;
    match bytes.get(i) {
        Some(b'}') => return Some(i + 1),
        Some(b' ' | b'|') => {}
        _ => return None,
    }
    let mut quoted = false;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\n' | b'\r' => return None,
            b'\\' if quoted => i += 1,
            b'"' => quoted = !quoted,
            b'{' if !quoted => return None,
            b'}' if !quoted => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Whether the placeholder source has the `raw` modifier
/// (`{argument name="q" | raw}`): its value is not encoded in a link
/// address.
pub fn is_raw(source: &str) -> bool {
    let inner = source.trim_start_matches('{').trim_end_matches('}');
    let mut quoted = false;
    let mut escaped = false;
    let mut outside = String::new();
    for c in inner.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if !quoted => outside.push(c),
            _ => {}
        }
    }
    outside.split('|').skip(1).any(|m| m.trim() == "raw")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(text: &str) -> Option<&str> {
        span_at(text).map(|n| &text[..n])
    }

    #[test]
    fn placeholders_are_found_with_their_options() {
        assert_eq!(span("{date} suite"), Some("{date}"));
        assert_eq!(span("{clipboard | trim}x"), Some("{clipboard | trim}"));
        assert_eq!(
            span(r#"{argument name="prénom" default="Camille"}"#),
            Some(r#"{argument name="prénom" default="Camille"}"#)
        );
        assert_eq!(
            span(r#"{calculator expression="{argument name=HT} * 1,2"} TTC"#),
            Some(r#"{calculator expression="{argument name=HT} * 1,2"}"#)
        );
        assert_eq!(
            span(r#"{date format="d 'à' HH\"h\"" }"#),
            Some(r#"{date format="d 'à' HH\"h\"" }"#)
        );
        assert_eq!(span("{browser-tab}"), Some("{browser-tab}"));
    }

    #[test]
    fn other_braces_stay_text() {
        for text in [
            "{}", "{ date}", "{Date}", "{1x}", "{date", "{date\n}", "{a {b}}", "x{date}",
            "{date:x}",
        ] {
            assert_eq!(span(text), None, "{text}");
        }
    }

    #[test]
    fn raw_modifier() {
        assert!(is_raw(r#"{argument name="q" | raw}"#));
        assert!(is_raw("{clipboard | trim | raw}"));
        assert!(!is_raw(r#"{argument name="a | raw"}"#));
        assert!(!is_raw("{clipboard}"));
    }
}
