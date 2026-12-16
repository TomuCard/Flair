//! Date patterns of the `format` option (`{date format="EEEE d MMMM"}`), in
//! the Unicode style Raycast uses: letters are fields, case-sensitive;
//! literal text goes between apostrophes (`''` for an apostrophe); other
//! characters are kept. A letter outside the supported set makes the
//! pattern invalid.
//!
//! This module reads and checks patterns; rendering a date needs a clock
//! and lives with the evaluation.

/// One field of a pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    /// `yyyy`.
    Year,
    /// `yy`.
    YearShort,
    /// `M`, `MM`: number; `MMM`, `MMMM`: abbreviated or full name.
    Month(u8),
    /// `d`, `dd`.
    Day(u8),
    /// `E`, `EEE`: abbreviated name; `EEEE`: full name.
    Weekday(u8),
    /// `H`, `HH`: 0-23.
    Hour24(u8),
    /// `h`, `hh`: 1-12.
    Hour12(u8),
    /// `m`, `mm`.
    Minute(u8),
    /// `s`, `ss`.
    Second(u8),
    /// `S`, `SS`, `SSS`: tenths, hundredths, milliseconds.
    Fraction(u8),
    /// `a`: AM / PM.
    AmPm,
    /// `Z`: `+0100`.
    Offset,
    /// `ZZZZZ`: `+01:00`.
    OffsetColon,
    Literal(String),
}

/// Whether `len` repetitions of `letter` form a supported field.
fn field(letter: char, len: usize) -> Option<Field> {
    let n = u8::try_from(len).ok()?;
    Some(match (letter, len) {
        ('y', 4) => Field::Year,
        ('y', 2) => Field::YearShort,
        ('M', 1..=4) => Field::Month(n),
        ('d', 1..=2) => Field::Day(n),
        ('E', 1 | 3 | 4) => Field::Weekday(n),
        ('H', 1..=2) => Field::Hour24(n),
        ('h', 1..=2) => Field::Hour12(n),
        ('m', 1..=2) => Field::Minute(n),
        ('s', 1..=2) => Field::Second(n),
        ('S', 1..=3) => Field::Fraction(n),
        ('a', 1) => Field::AmPm,
        ('Z', 1) => Field::Offset,
        ('Z', 5) => Field::OffsetColon,
        _ => return None,
    })
}

fn push_literal(fields: &mut Vec<Field>, text: &str) {
    if let Some(Field::Literal(last)) = fields.last_mut() {
        last.push_str(text);
    } else {
        fields.push(Field::Literal(text.to_owned()));
    }
}

/// The fields of a pattern; `None` when a letter is not supported or a
/// quote is not closed.
pub fn parse(pattern: &str) -> Option<Vec<Field>> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut fields = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                push_literal(&mut fields, "'");
                i += 2;
                continue;
            }
            // Quoted text up to the next lone apostrophe.
            let mut text = String::new();
            i += 1;
            loop {
                match chars.get(i) {
                    None => return None,
                    Some('\'') if chars.get(i + 1) == Some(&'\'') => {
                        text.push('\'');
                        i += 2;
                    }
                    Some('\'') => {
                        i += 1;
                        break;
                    }
                    Some(&x) => {
                        text.push(x);
                        i += 1;
                    }
                }
            }
            push_literal(&mut fields, &text);
        } else if c.is_ascii_alphabetic() {
            let len = chars[i..].iter().take_while(|&&x| x == c).count();
            fields.push(field(c, len)?);
            i += len;
        } else {
            push_literal(&mut fields, c.encode_utf8(&mut [0; 4]));
            i += 1;
        }
    }
    Some(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_are_read() {
        assert_eq!(
            parse("yyyy-MM-dd"),
            Some(vec![
                Field::Year,
                Field::Literal("-".into()),
                Field::Month(2),
                Field::Literal("-".into()),
                Field::Day(2),
            ])
        );
        assert_eq!(
            parse("EEEE d MMMM 'à' HH'h'mm"),
            Some(vec![
                Field::Weekday(4),
                Field::Literal(" ".into()),
                Field::Day(1),
                Field::Literal(" ".into()),
                Field::Month(4),
                Field::Literal(" à ".into()),
                Field::Hour24(2),
                Field::Literal("h".into()),
                Field::Minute(2),
            ])
        );
        assert_eq!(
            parse("h 'o''clock' a"),
            Some(vec![
                Field::Hour12(1),
                Field::Literal(" o'clock ".into()),
                Field::AmPm,
            ])
        );
        assert_eq!(parse("''"), Some(vec![Field::Literal("'".into())]));
    }

    #[test]
    fn unsupported_letters_and_open_quotes_are_invalid() {
        for p in ["yyy", "y", "MMMMM", "EE", "Q", "dd/MM/yyyy G", "'à", "ZZ"] {
            assert_eq!(parse(p), None, "{p}");
        }
    }
}
