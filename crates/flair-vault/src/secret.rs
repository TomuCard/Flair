//! A text that must not leak: erased from memory when dropped, never shown
//! by `Debug` (messages of the interface are logged with it), and with
//! neither `Display` nor `Serialize`.

use zeroize::Zeroizing;

#[derive(Clone, Default, PartialEq, Eq)]
pub struct SecretText(Zeroizing<String>);

impl SecretText {
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// The text itself. Copies made from it are not erased: keep them short
    /// lived.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The text itself, still erased when dropped.
    pub fn into_zeroizing(self) -> Zeroizing<String> {
        self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<String> for SecretText {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for SecretText {
    fn from(text: &str) -> Self {
        Self::new(text.to_owned())
    }
}

/// Neither the text nor its length.
impl std::fmt::Debug for SecretText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[…]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_shown() {
        let secret = SecretText::from("hunter2");
        assert_eq!(
            format!("{secret:?} {:#?}", Some(&secret)),
            "[…] Some(\n    […],\n)"
        );
        assert_eq!(secret.expose(), "hunter2");
    }
}
