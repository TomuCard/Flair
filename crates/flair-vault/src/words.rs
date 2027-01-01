//! The word lists of the passphrases, [`LIST_LEN`] words each. Their sources
//! and licenses are in `words/LICENSE.txt`.

use crate::generate::LIST_LEN;

const FRENCH: &str = include_str!("words/fr.txt");
const ENGLISH: &str = include_str!("words/en.txt");

/// The words in French, or in English.
pub fn list(french: bool) -> Vec<&'static str> {
    let mut words = Vec::with_capacity(LIST_LEN);
    words.extend(if french { FRENCH } else { ENGLISH }.lines());
    words
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn as_many_different_words_as_announced() {
        for french in [true, false] {
            let words = list(french);
            assert_eq!(words.len(), LIST_LEN);
            assert_eq!(words.iter().collect::<HashSet<_>>().len(), LIST_LEN);
            for word in words {
                // Easy to type on any keyboard, and to read.
                assert!(
                    (3..=14).contains(&word.len())
                        && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'),
                    "{word}"
                );
            }
        }
    }
}
