//! The password vault: a KeePass file (KDBX 4) that KeePassXC opens too.
//!
//! This crate is the only one that reads and writes the file. The rest of
//! Flair sees names, identifiers and sites ([`AccountInfo`]), and receives a
//! password only to copy, type or show it. No cryptography is written here:
//! it all comes from the `keepass` and `chacha20poly1305` crates.

pub mod autotype;
mod entry;
mod file;
pub mod generate;
mod header;
mod secret;
mod session;
pub mod words;

pub use autotype::{Sequence, Step};
pub use entry::{AccountId, AccountInfo, Draft, Field};
pub use file::BACKUPS_DIR;
pub use secret::SecretText;
pub use session::{Change, Saved, Session};

/// Shortest master password accepted for a new vault.
pub const MIN_MASTER_LEN: usize = 12;

/// Checks that a file is a vault Flair can open, without its password.
pub fn check(path: &std::path::Path) -> Result<(), VaultError> {
    header::check(&file::read(path)?).map(|_| ())
}

/// Never holds a path, an account or a password: these messages are logged.
#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("the vault file does not exist")]
    NotFound,
    #[error("a file already exists there")]
    AlreadyExists,
    #[error("not a KeePass file")]
    NotAVault,
    /// KDB or KDBX 3: `keepass` cannot write them.
    #[error("old KeePass format")]
    OldFormat,
    #[error("KeePass format newer than KDBX 4")]
    TooRecent,
    #[error("the vault file is damaged")]
    Damaged,
    /// Also a vault that needs a key file: nothing in the file tells.
    #[error("wrong master password")]
    WrongPassword,
    #[error("the key derivation asks for too much memory or time")]
    TooCostly,
    #[error("the account is no longer in the vault")]
    AccountGone,
    /// The master password was changed elsewhere while the vault was open.
    #[error("the vault no longer opens with the same key")]
    KeyChanged,
    #[error("the file keeps changing")]
    Busy,
    /// What was about to be written did not read back the same. The file was
    /// left as it was.
    #[error("the new vault did not read back the same, nothing was written")]
    Unverified,
    #[error("invalid field: {0:?}")]
    InvalidField(Field),
    #[error("master password too short")]
    MasterTooShort,
    #[error("no randomness from the system")]
    NoRandomness,
    #[error("not enough memory")]
    NoMemory,
    #[error("{0}")]
    Io(std::io::Error),
}

impl From<std::io::Error> for VaultError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound,
            _ => Self::Io(error),
        }
    }
}
