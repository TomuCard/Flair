//! Random passwords and passphrases.
//!
//! The strength shown is the one of the draw, not a guess from the result:
//! every valid result is as likely as any other.

use zeroize::Zeroizing;

use crate::{SecretText, VaultError};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
/// Accepted by most sites.
const SYMBOLS: &str = "!@#$%^&*-_=+?";
/// Mistaken for one another when read or copied by hand.
const AMBIGUOUS: &str = "0Oo1lI";

pub const LENGTHS: std::ops::RangeInclusive<u8> = 8..=64;
pub const WORDS: std::ops::RangeInclusive<u8> = 3..=12;
/// Words of a list.
pub const LIST_LEN: usize = 7776;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Characters {
    pub length: u8,
    pub symbols: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub avoid_ambiguous: bool,
}

impl Default for Characters {
    fn default() -> Self {
        Self {
            length: 24,
            symbols: true,
            uppercase: true,
            digits: true,
            avoid_ambiguous: true,
        }
    }
}

impl Characters {
    /// The families in use; lower case always is.
    fn families(&self) -> Vec<Vec<u8>> {
        [
            (LOWER, true),
            (UPPER, self.uppercase),
            (DIGITS, self.digits),
            (SYMBOLS, self.symbols),
        ]
        .into_iter()
        .filter(|(_, on)| *on)
        .map(|(family, _)| {
            family
                .bytes()
                .filter(|&b| !self.avoid_ambiguous || !AMBIGUOUS.as_bytes().contains(&b))
                .collect()
        })
        .collect()
    }

    fn length(&self) -> u8 {
        self.length.clamp(*LENGTHS.start(), *LENGTHS.end())
    }

    pub fn bits(&self) -> f64 {
        let alphabet: usize = self.families().iter().map(Vec::len).sum();
        f64::from(self.length()) * (alphabet as f64).log2()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passphrase {
    pub words: u8,
    pub separator: String,
    /// Upper case at the start of each word.
    pub capitalize: bool,
    /// A digit after one of the words, for the sites that want one.
    pub add_digit: bool,
}

impl Default for Passphrase {
    fn default() -> Self {
        Self {
            words: 6,
            separator: "-".into(),
            capitalize: false,
            add_digit: false,
        }
    }
}

impl Passphrase {
    fn count(&self) -> u8 {
        self.words.clamp(*WORDS.start(), *WORDS.end())
    }

    /// The digit is left out: it only adds a few bits.
    pub fn bits(&self) -> f64 {
        f64::from(self.count()) * (LIST_LEN as f64).log2()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    Weak,
    Fair,
    Strong,
    VeryStrong,
}

impl Strength {
    pub fn of(bits: f64) -> Self {
        match bits {
            b if b < 50.0 => Self::Weak,
            b if b < 65.0 => Self::Fair,
            b if b < 100.0 => Self::Strong,
            _ => Self::VeryStrong,
        }
    }
}

/// Where random bytes come from.
trait Source {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), VaultError>;
}

/// The randomness of the system.
struct System;

impl Source for System {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), VaultError> {
        getrandom::fill(buffer).map_err(|_| VaultError::NoRandomness)
    }
}

/// A number below `n`, all equally likely: draws past the last whole
/// multiple of `n` are thrown away, a remainder would favour the first ones.
fn below(source: &mut impl Source, n: usize) -> Result<usize, VaultError> {
    let n = u32::try_from(n).ok().filter(|n| *n > 0);
    let n = n.ok_or(VaultError::NoRandomness)?;
    let limit = u32::MAX - u32::MAX % n;
    loop {
        let mut bytes = Zeroizing::new([0; 4]);
        source.fill(bytes.as_mut())?;
        let x = u32::from_le_bytes(*bytes);
        if x < limit {
            return Ok((x % n) as usize);
        }
    }
}

pub fn password(options: &Characters) -> Result<SecretText, VaultError> {
    draw_password(&mut System, options)
}

fn draw_password(source: &mut impl Source, options: &Characters) -> Result<SecretText, VaultError> {
    let families = options.families();
    let alphabet = families.concat();
    loop {
        // Reserved once: growing would leave copies behind.
        let mut text = Zeroizing::new(String::with_capacity(options.length().into()));
        for _ in 0..options.length() {
            text.push(char::from(alphabet[below(source, alphabet.len())?]));
        }
        // A family is missing: everything is drawn again. Forcing a
        // character into a place would make some results more likely.
        if families
            .iter()
            .all(|family| text.bytes().any(|b| family.contains(&b)))
        {
            return Ok(SecretText::new(std::mem::take(&mut *text)));
        }
    }
}

/// Words drawn from `list`, which must hold [`LIST_LEN`] different words.
pub fn passphrase(options: &Passphrase, list: &[&str]) -> Result<SecretText, VaultError> {
    draw_passphrase(&mut System, options, list)
}

fn draw_passphrase(
    source: &mut impl Source,
    options: &Passphrase,
    list: &[&str],
) -> Result<SecretText, VaultError> {
    let count = usize::from(options.count());
    let digit_after = match options.add_digit {
        true => Some(below(source, count)?),
        false => None,
    };
    let longest = list.iter().map(|w| w.len()).max().unwrap_or(0);
    let mut text = Zeroizing::new(String::with_capacity(
        count * (longest + options.separator.len()) + 1,
    ));
    for i in 0..count {
        if i > 0 {
            text.push_str(&options.separator);
        }
        let word = list[below(source, list.len())?];
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if options.capitalize => {
                text.push(first.to_ascii_uppercase());
                text.push_str(letters.as_str());
            }
            _ => text.push_str(word),
        }
        if digit_after == Some(i) {
            text.push(char::from(b'0' + below(source, 10)? as u8));
        }
    }
    Ok(SecretText::new(std::mem::take(&mut *text)))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn list() -> Vec<String> {
        // Different words, letters only.
        let letter = |n: usize| char::from(b'a' + (n % 26) as u8);
        (0..LIST_LEN)
            .map(|n| {
                [letter(n), letter(n / 26), letter(n / 676)]
                    .iter()
                    .collect()
            })
            .collect()
    }

    proptest! {
        #[test]
        fn every_choice_is_kept(
            length in 0u8..=80, symbols: bool, uppercase: bool, digits: bool, avoid_ambiguous: bool,
        ) {
            let options = Characters { length, symbols, uppercase, digits, avoid_ambiguous };
            let text = password(&options).unwrap();
            let text = text.expose();
            prop_assert_eq!(text.len(), usize::from(length.clamp(8, 64)));
            let has = |family: &str| text.chars().any(|c| family.contains(c));
            prop_assert!(has(LOWER));
            prop_assert_eq!(has(UPPER), uppercase);
            prop_assert_eq!(has(DIGITS), digits);
            prop_assert_eq!(has(SYMBOLS), symbols);
            prop_assert!(!avoid_ambiguous || !has(AMBIGUOUS));
        }

        #[test]
        fn passphrases_have_their_shape(
            words in 0u8..=20,
            separator in prop::sample::select(vec!["-", ".", "_", " "]),
            capitalize: bool,
            add_digit: bool,
        ) {
            let list = list();
            let list: Vec<&str> = list.iter().map(String::as_str).collect();
            let options = Passphrase { words, separator: separator.into(), capitalize, add_digit };
            let text = passphrase(&options, &list).unwrap();
            let parts: Vec<&str> = text.expose().split(separator).collect();
            prop_assert_eq!(parts.len(), usize::from(words.clamp(3, 12)));
            let digits = text.expose().chars().filter(char::is_ascii_digit).count();
            prop_assert_eq!(digits, usize::from(add_digit));
            for part in parts {
                let word = part.trim_end_matches(|c: char| c.is_ascii_digit());
                prop_assert_eq!(word.starts_with(|c: char| c.is_ascii_uppercase()), capitalize);
                prop_assert!(list.contains(&word.to_ascii_lowercase().as_str()));
            }
        }
    }

    /// Far from the average by more than 6 standard deviations: about one
    /// chance in a hundred million for each value.
    fn assert_even(counts: &[u32], what: &str) {
        let total: u32 = counts.iter().sum();
        let mean = f64::from(total) / counts.len() as f64;
        for (i, &n) in counts.iter().enumerate() {
            assert!(
                (f64::from(n) - mean).abs() < 6.0 * mean.sqrt(),
                "{what} {i}: {n} instead of about {mean}"
            );
        }
    }

    #[test]
    fn draws_are_even() {
        let mut counts = [0; 69];
        for _ in 0..200_000 {
            counts[below(&mut System, 69).unwrap()] += 1;
        }
        assert_even(&counts, "number");

        let list = list();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        let index: std::collections::HashMap<&str, usize> =
            list.iter().enumerate().map(|(i, w)| (*w, i)).collect();
        assert_eq!(index.len(), LIST_LEN);
        let mut counts = vec![0; LIST_LEN];
        let options = Passphrase {
            words: 12,
            ..Default::default()
        };
        for _ in 0..40_000 {
            for word in passphrase(&options, &list).unwrap().expose().split('-') {
                counts[index[word]] += 1;
            }
        }
        assert_even(&counts, "word");
    }

    /// Bytes chosen in advance.
    struct Fixed(Vec<u32>);

    impl Source for Fixed {
        fn fill(&mut self, buffer: &mut [u8]) -> Result<(), VaultError> {
            buffer.copy_from_slice(&self.0.remove(0).to_le_bytes());
            Ok(())
        }
    }

    #[test]
    fn biased_draws_are_thrown_away() {
        // The last whole multiple of 10 below 2^32 is 4 294 967 290.
        let mut source = Fixed(vec![4_294_967_295, 4_294_967_290, 4_294_967_289]);
        assert_eq!(below(&mut source, 10).unwrap(), 9);
        assert!(source.0.is_empty());
    }

    #[test]
    fn a_missing_family_draws_again() {
        // 8 times "a", then "a" and a digit.
        let options = Characters {
            length: 8,
            symbols: false,
            uppercase: false,
            digits: true,
            avoid_ambiguous: false,
        };
        let mut source = Fixed([vec![0; 8], vec![0, 0, 0, 0, 0, 0, 0, 26]].concat());
        let text = draw_password(&mut source, &options).unwrap();
        assert_eq!(text.expose(), "aaaaaaa0");
    }

    #[test]
    fn strengths_of_the_guide() {
        let all = Characters::default();
        assert_eq!(all.bits().round(), 147.0);
        assert_eq!(Strength::of(all.bits()), Strength::VeryStrong);
        let short = Characters { length: 8, ..all };
        assert_eq!(short.bits().round(), 49.0);
        assert_eq!(Strength::of(short.bits()), Strength::Weak);
        let phrase = Passphrase::default();
        assert_eq!(phrase.bits().floor(), 77.0);
        assert_eq!(Strength::of(phrase.bits()), Strength::Strong);
        assert_eq!(Strength::of(50.0), Strength::Fair);
        assert_eq!(Strength::of(65.0), Strength::Strong);
        assert_eq!(Strength::of(100.0), Strength::VeryStrong);
    }
}
