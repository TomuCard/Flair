//! Checking a file before the `keepass` crate reads it.
//!
//! The crate panics on some damaged headers (an integer of the wrong
//! length), and Flair aborts on a panic: a damaged vault would close it.
//! It also accepts a file cut just before its last, empty block. Everything
//! read here is outside the encryption, so no password is needed.

use sha2::{Digest, Sha256};

use crate::VaultError;

const SIGNATURE: [u8; 4] = [0x03, 0xd9, 0xa2, 0x9a];
/// Second signature of KeePass 2 files.
const KDBX: [u8; 4] = [0x67, 0xfb, 0x4b, 0xb5];
const VERSION_LEN: usize = 12;
const SHA256_LEN: usize = 32;
const HMAC_LEN: usize = 32;

/// Outer header fields.
mod field {
    pub const END: u8 = 0;
    pub const COMMENT: u8 = 1;
    pub const CIPHER: u8 = 2;
    pub const COMPRESSION: u8 = 3;
    pub const MASTER_SEED: u8 = 4;
    pub const IV: u8 = 7;
    pub const KDF: u8 = 11;
    pub const PUBLIC_DATA: u8 = 12;
}

/// Most a file may ask for its key derivation: more would only be a way to
/// freeze Flair or to fill the memory. A vault from KeePassXC takes about a
/// second to open, thousands of times less.
const MAX_MEMORY: u64 = 4 << 30;
/// Memory times passes.
const MAX_WORK: u64 = 100 * MAX_MEMORY;
const MAX_LANES: u32 = 64;
const MAX_AES_ROUNDS: u64 = 1_000_000_000;

fn u32_at(data: &[u8], pos: usize) -> Option<u32> {
    let bytes = data.get(pos..pos.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// `len` bytes at `pos`, and the position after them.
fn take(data: &[u8], pos: usize, len: usize) -> Option<(&[u8], usize)> {
    let end = pos.checked_add(len)?;
    Some((data.get(pos..end)?, end))
}

/// Refuses a file the crate cannot read safely. A file accepted here is well
/// formed; only its key tells whether it is authentic. Returns the memory
/// its key derivation needs.
pub fn check(data: &[u8]) -> Result<u64, VaultError> {
    let version = data.get(..VERSION_LEN).ok_or(VaultError::NotAVault)?;
    if version[..4] != SIGNATURE {
        return Err(VaultError::NotAVault);
    }
    // KeePass 1 (`.kdb`), KeePass 2 before 2.35 (KDBX 3).
    let major = u16::from_le_bytes([version[10], version[11]]);
    if version[4..8] != KDBX || major < 4 {
        return Err(VaultError::OldFormat);
    }
    if major > 4 {
        return Err(VaultError::TooRecent);
    }
    let (end, kdf) = outer_header(data).ok_or(VaultError::Damaged)?;
    let (sum, pos) = take(data, end, SHA256_LEN).ok_or(VaultError::Damaged)?;
    if Sha256::digest(&data[..end]).as_slice() != sum {
        return Err(VaultError::Damaged);
    }
    if !kdf.is_affordable() {
        return Err(VaultError::TooCostly);
    }
    let pos = pos.checked_add(HMAC_LEN).ok_or(VaultError::Damaged)?;
    blocks(data, pos).ok_or(VaultError::Damaged)?;
    Ok(kdf.memory.unwrap_or(0))
}

/// Walks the fields; the position after the header and what it asks for, or
/// `None` when it is damaged.
fn outer_header(data: &[u8]) -> Option<(usize, Kdf)> {
    let mut pos = VERSION_LEN;
    let mut kdf = None;
    loop {
        let id = *data.get(pos)?;
        let len = usize::try_from(u32_at(data, pos + 1)?).ok()?;
        let (value, next) = take(data, pos + 5, len)?;
        pos = next;
        match id {
            field::END => return kdf.map(|kdf| (pos, kdf)),
            field::COMMENT => {}
            field::CIPHER if value.len() == 16 => {}
            field::COMPRESSION if value.len() == 4 => {}
            field::MASTER_SEED if value.len() == 32 => {}
            field::IV if matches!(value.len(), 12 | 16) => {}
            field::KDF => {
                let mut read = Kdf::default();
                dictionary(value, |key, kind, bytes| read.set(key, kind, bytes))?;
                kdf = Some(read);
            }
            field::PUBLIC_DATA => dictionary(value, |_, _, _| Some(()))?,
            _ => return None,
        }
    }
}

/// What the key derivation asks for.
#[derive(Default)]
struct Kdf {
    memory: Option<u64>,
    iterations: Option<u64>,
    lanes: Option<u32>,
    rounds: Option<u64>,
}

impl Kdf {
    fn set(&mut self, key: &[u8], kind: u8, bytes: &[u8]) -> Option<()> {
        let long = || (kind == kind::U64).then(|| Some(u64::from_le_bytes(bytes.try_into().ok()?)));
        match key {
            b"M" => self.memory = long()?,
            b"I" => self.iterations = long()?,
            b"R" => self.rounds = long()?,
            b"P" if kind == kind::U32 => {
                self.lanes = Some(u32::from_le_bytes(bytes.try_into().ok()?));
            }
            b"P" => return None,
            _ => {}
        }
        Some(())
    }

    fn is_affordable(&self) -> bool {
        let memory = self.memory.unwrap_or(0);
        let work = memory.checked_mul(self.iterations.unwrap_or(0));
        memory <= MAX_MEMORY
            && work.is_some_and(|w| w <= MAX_WORK)
            && self.lanes.unwrap_or(0) <= MAX_LANES
            && self.rounds.unwrap_or(0) <= MAX_AES_ROUNDS
    }
}

/// Types of the values of a dictionary.
mod kind {
    pub const END: u8 = 0;
    pub const U32: u8 = 0x04;
    pub const U64: u8 = 0x05;
    pub const BOOL: u8 = 0x08;
    pub const I32: u8 = 0x0c;
    pub const I64: u8 = 0x0d;
    pub const TEXT: u8 = 0x18;
    pub const BYTES: u8 = 0x42;
}

/// Walks a "variant dictionary": every value has the length of its type, and
/// the end mark is the last byte.
fn dictionary(data: &[u8], mut value: impl FnMut(&[u8], u8, &[u8]) -> Option<()>) -> Option<()> {
    let version = data.get(..2)?;
    if version[1] != 1 {
        return None;
    }
    let mut pos = 2;
    loop {
        let kind = *data.get(pos)?;
        if kind == kind::END {
            return (pos + 1 == data.len()).then_some(());
        }
        let len = usize::try_from(u32_at(data, pos + 1)?).ok()?;
        let (key, next) = take(data, pos + 5, len)?;
        let len = usize::try_from(u32_at(data, next)?).ok()?;
        let (bytes, next) = take(data, next + 4, len)?;
        let expected = match kind {
            kind::U32 | kind::I32 => Some(4),
            kind::U64 | kind::I64 => Some(8),
            kind::BOOL => Some(1),
            kind::TEXT | kind::BYTES => None,
            _ => return None,
        };
        if expected.is_some_and(|len| len != bytes.len()) {
            return None;
        }
        value(key, kind, bytes)?;
        pos = next;
    }
}

/// Encrypted blocks, up to the empty one that ends the file.
fn blocks(data: &[u8], mut pos: usize) -> Option<()> {
    loop {
        let (_hmac, next) = take(data, pos, HMAC_LEN)?;
        let len = usize::try_from(u32_at(data, next)?).ok()?;
        let (_block, next) = take(data, next + 4, len)?;
        pos = next;
        if len == 0 {
            return (pos == data.len()).then_some(());
        }
    }
}

#[cfg(test)]
mod tests {
    use keepass::PasswordComponent;
    use proptest::prelude::*;

    use super::*;
    use crate::file::{self, Cost};

    fn small_vault() -> (Vec<u8>, PasswordComponent) {
        let key = PasswordComponent::from_password("correct horse");
        let mut db = keepass::Database::with_config(file::config(Cost::Test));
        db.root_mut().add_entry().edit(|e| {
            e.set_unprotected("Title", "Google");
            e.set_protected("Password", "hunter2");
        });
        let data = file::serialize(&db, &key).unwrap();
        (data, key)
    }

    /// Two bits of every byte, in turn.
    #[test]
    fn every_altered_byte_is_refused() {
        let (data, key) = small_vault();
        for i in 0..data.len() {
            for bit in [0x01, 0x80] {
                let mut data = data.clone();
                data[i] ^= bit;
                assert!(file::parse(&data, &key).is_err(), "byte {i}, bit {bit:#x}");
            }
        }
    }

    #[test]
    fn every_other_length_is_refused() {
        let (data, key) = small_vault();
        for len in 0..data.len() {
            assert!(file::parse(&data[..len], &key).is_err(), "{len} bytes");
        }
        let longer = [data, vec![0]].concat();
        assert!(matches!(
            file::parse(&longer, &key),
            Err(VaultError::Damaged)
        ));
    }

    /// A header with its fingerprint, then no data but the final block.
    fn with_header(fields: &[(u8, &[u8])]) -> Vec<u8> {
        let mut data = [&SIGNATURE[..], &KDBX, &[1, 0, 4, 0]].concat();
        for (id, value) in fields {
            data.push(*id);
            data.extend((value.len() as u32).to_le_bytes());
            data.extend(*value);
        }
        data.extend([field::END, 0, 0, 0, 0]);
        data.extend(Sha256::digest(&data));
        data.extend([0; HMAC_LEN]);
        data.extend([0; HMAC_LEN + 4]);
        data
    }

    fn dictionary_of(values: &[(u8, &str, &[u8])]) -> Vec<u8> {
        let mut data = vec![0, 1];
        for (kind, key, value) in values {
            data.push(*kind);
            data.extend((key.len() as u32).to_le_bytes());
            data.extend(key.as_bytes());
            data.extend((value.len() as u32).to_le_bytes());
            data.extend(*value);
        }
        data.push(0);
        data
    }

    fn kdf(memory: u64, passes: u64, lanes: u32) -> Vec<u8> {
        let kdf = dictionary_of(&[
            (kind::U64, "M", &memory.to_le_bytes()),
            (kind::U64, "I", &passes.to_le_bytes()),
            (kind::U32, "P", &lanes.to_le_bytes()),
        ]);
        with_header(&[(field::KDF, &kdf)])
    }

    #[test]
    fn costs_have_a_limit() {
        const GIB: u64 = 1 << 30;
        for (file, affordable) in [
            (kdf(256 << 20, 3, 4), true),
            (kdf(4 * GIB, 100, 64), true),
            // KeePassXC allows little memory and many passes.
            (kdf(1 << 20, 2000, 2), true),
            (kdf(4 * GIB + 1, 1, 1), false),
            (kdf(4 * GIB, 101, 1), false),
            (kdf(GIB, 1, 65), false),
            (kdf(u64::MAX, u64::MAX, 1), false),
        ] {
            match check(&file) {
                Ok(_) => assert!(affordable),
                Err(VaultError::TooCostly) => assert!(!affordable),
                Err(e) => panic!("{e}"),
            }
        }
    }

    /// The crate would panic on these.
    #[test]
    fn integers_of_the_wrong_length_are_refused() {
        for bad in [
            dictionary_of(&[(kind::U64, "M", &[0; 4])]),
            dictionary_of(&[(kind::U64, "other", &[0; 7])]),
            dictionary_of(&[(kind::U32, "P", &[])]),
            dictionary_of(&[(kind::BOOL, "x", &[])]),
            dictionary_of(&[(0x99, "x", &[])]),
            vec![0, 1],
            vec![],
        ] {
            for id in [field::KDF, field::PUBLIC_DATA] {
                let good = dictionary_of(&[]);
                let data = with_header(&[(field::KDF, &good), (id, &bad)]);
                assert!(
                    matches!(check(&data), Err(VaultError::Damaged)),
                    "{id} {bad:?}"
                );
            }
        }
        // A name the crate knows, with another type.
        let bad = dictionary_of(&[(kind::U32, "M", &[0; 4])]);
        let good = dictionary_of(&[]);
        for data in [
            with_header(&[(field::KDF, &bad)]),
            with_header(&[(field::KDF, &good), (field::COMPRESSION, &[1])]),
        ] {
            assert!(matches!(check(&data), Err(VaultError::Damaged)));
        }
    }

    #[test]
    fn other_formats_are_named() {
        let start = |second: [u8; 4], major: u8| {
            [&SIGNATURE[..], &second, &[0, 0, major, 0], &[0; 100]].concat()
        };
        for (data, expected) in [
            (b"PK\x03\x04 not a vault".to_vec(), "NotAVault"),
            (Vec::new(), "NotAVault"),
            (start([0x65, 0xfb, 0x4b, 0xb5], 3), "OldFormat"),
            (start(KDBX, 3), "OldFormat"),
            (start(KDBX, 5), "TooRecent"),
            (start(KDBX, 4), "Damaged"),
        ] {
            assert_eq!(format!("{:?}", check(&data).unwrap_err()), expected);
        }
    }

    proptest! {
        #[test]
        fn any_bytes_are_refused(data in prop::collection::vec(any::<u8>(), 0..600)) {
            let key = PasswordComponent::from_password("x");
            prop_assert!(file::parse(&data, &key).is_err());
            let start = [&SIGNATURE[..], &KDBX, &[1, 0, 4, 0], &data].concat();
            prop_assert!(file::parse(&start, &key).is_err());
        }

        /// Fields of any content behind a right fingerprint: no panic, and
        /// an error since nothing is authentic.
        #[test]
        fn any_field_is_refused(
            fields in prop::collection::vec(
                (0u8..14, prop::collection::vec(any::<u8>(), 0..40)), 0..12),
        ) {
            let fields: Vec<_> = fields.iter().map(|(id, v)| (*id, v.as_slice())).collect();
            let key = PasswordComponent::from_password("x");
            prop_assert!(file::parse(&with_header(&fields), &key).is_err());
        }

        /// A header made of plausible fields, one of them altered.
        #[test]
        fn altered_headers_are_refused(at in 12usize..260, value: u8) {
            let (mut data, key) = small_vault();
            let (end, _) = outer_header(&data).unwrap();
            let at = 12 + (at - 12) % (end - 12);
            prop_assume!(data[at] != value);
            data[at] = value;
            let sum = Sha256::digest(&data[..end]);
            data[end..end + SHA256_LEN].copy_from_slice(&sum);
            // Allowed, but the key derivation would last minutes.
            if let Some((_, kdf)) = outer_header(&data) {
                let work = kdf.memory.unwrap_or(0).saturating_mul(kdf.iterations.unwrap_or(0));
                prop_assume!(work < 1 << 24);
            }
            prop_assert!(file::parse(&data, &key).is_err());
        }
    }
}
