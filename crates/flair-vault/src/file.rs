//! Reading and writing the file, without ever losing it.
//!
//! The `keepass` crate calls its writing "experimental": what it wrote is
//! read back and compared before the file on the disk is replaced, and the
//! previous versions are kept in `backups/`, next to the vault.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use flair_core::time::UtcDateTime;
use keepass::config::{DatabaseConfig, InnerCipherConfig, KdfConfig, OuterCipherConfig};
use keepass::db::{Database, DatabaseOpenError, EntryRef, GroupRef};
use keepass::{DatabaseKey, PasswordComponent};
use sha2::{Digest, Sha256};

use crate::{VaultError, header};

/// Folder of the previous versions, next to the vault.
pub const BACKUPS_DIR: &str = "backups";
const KEPT_BACKUPS: usize = 10;
/// Times a save starts again when the file changes under it.
const ATTEMPTS: usize = 3;
/// A temporary file older than this was left by a save that never ended
/// (Flair killed, power cut): a save takes about a second.
const STALE_TEMP: std::time::Duration = std::time::Duration::from_secs(60);
/// Larger files are not vaults Flair can keep in memory.
const MAX_FILE: u64 = 256 << 20;

const MIB: u64 = 1 << 20;
/// Between the two profiles of RFC 9106 (64 MiB and 2 GiB).
const MEMORY: u64 = 256 * MIB;
const PASSES: u64 = 3;
const LANES: u32 = 4;

/// Cost of the key derivation of a new vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cost {
    Normal,
    /// Opens at once, protects nothing.
    #[cfg(any(test, feature = "test-support"))]
    Test,
}

/// The configuration of new vaults, spelled out: the default of the crate is
/// Argon2d with 1 MiB.
pub(crate) fn config(cost: Cost) -> DatabaseConfig {
    let (memory, iterations, parallelism) = match cost {
        Cost::Normal => (MEMORY, PASSES, LANES),
        #[cfg(any(test, feature = "test-support"))]
        Cost::Test => (64 << 10, 1, 1),
    };
    let mut config = DatabaseConfig::default();
    config.outer_cipher_config = OuterCipherConfig::ChaCha20;
    config.inner_cipher_config = InnerCipherConfig::ChaCha20;
    config.kdf_config = KdfConfig::Argon2id {
        memory,
        iterations,
        parallelism,
        version: argon2::Version::Version13,
    };
    config
}

/// Key derivation weaker than the one of new vaults.
pub(crate) fn is_weak(config: &DatabaseConfig) -> bool {
    match config.kdf_config {
        KdfConfig::Argon2 {
            memory, iterations, ..
        }
        | KdfConfig::Argon2id {
            memory, iterations, ..
        } => memory < MEMORY || iterations < PASSES,
        _ => true,
    }
}

/// Tells whether the file was changed by another program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    pub fn of(path: &Path) -> Result<Self, VaultError> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            modified: metadata.modified().ok(),
            len: metadata.len(),
        })
    }
}

/// The file itself when `path` is a symbolic link: replacing the link would
/// leave the real vault behind, out of date.
pub(crate) fn resolve(path: &Path) -> PathBuf {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_symlink() => fs::canonicalize(path).unwrap_or_else(|_| path.to_owned()),
        _ => path.to_owned(),
    }
}

pub(crate) fn read(path: &Path) -> Result<Vec<u8>, VaultError> {
    if fs::metadata(path)?.len() > MAX_FILE {
        return Err(VaultError::TooCostly);
    }
    Ok(fs::read(path)?)
}

/// Opens the content of a file. Takes the time of the key derivation.
pub(crate) fn parse(data: &[u8], key: &PasswordComponent) -> Result<Database, VaultError> {
    let memory = header::check(data)?;
    // A failed allocation inside the crate would close Flair.
    let mut room = Vec::<u8>::new();
    let memory = usize::try_from(memory).map_err(|_| VaultError::TooCostly)?;
    room.try_reserve_exact(memory)
        .map_err(|_| VaultError::NoMemory)?;
    drop(room);
    let key = DatabaseKey::new().with_password_component(key.clone());
    Database::parse(data, key).map_err(|e| match e {
        DatabaseOpenError::Key(_) => VaultError::WrongPassword,
        DatabaseOpenError::Io(e) => VaultError::Io(e),
        // The other errors may quote the content.
        _ => VaultError::Damaged,
    })
}

/// The bytes of the new file, already read back and compared with `db`.
pub(crate) fn serialize(db: &Database, key: &PasswordComponent) -> Result<Vec<u8>, VaultError> {
    let mut data = Vec::new();
    let new_key = DatabaseKey::new().with_password_component(key.clone());
    db.save(&mut data, new_key)
        .map_err(|_| VaultError::Unverified)?;
    let written = parse(&data, key).map_err(|_| VaultError::Unverified)?;
    if !same(db, &written) {
        return Err(VaultError::Unverified);
    }
    Ok(data)
}

/// Writes a new vault. Never replaces a file.
pub(crate) fn create(
    path: &Path,
    db: &Database,
    key: &PasswordComponent,
) -> Result<Stamp, VaultError> {
    if fs::symlink_metadata(path).is_ok() {
        return Err(VaultError::AlreadyExists);
    }
    if let Some(folder) = path.parent() {
        create_folder(folder)?;
    }
    write(path, &serialize(db, key)?)
}

/// Changes the file: always from its present content, never from a copy in
/// memory, so that a change made in KeePassXC is kept. `change` runs again
/// if the file changes meanwhile.
pub(crate) fn update<T>(
    path: &Path,
    key: &PasswordComponent,
    new_key: &PasswordComponent,
    mut change: impl FnMut(&mut Database) -> Result<T, VaultError>,
) -> Result<(Database, Stamp, T), VaultError> {
    remove_stale_temps(path);
    for _ in 0..ATTEMPTS {
        let before = read(path)?;
        let fingerprint = Sha256::digest(&before);
        let mut db = parse(&before, key)?;
        let result = change(&mut db)?;
        // KDBX 4.0, from older versions of KeePass.
        db.upgrade().map_err(|_| VaultError::OldFormat)?;
        let after = serialize(&db, new_key)?;
        if Sha256::digest(read(path)?) != fingerprint {
            tracing::info!("the vault changed during the save, starting again");
            continue;
        }
        back_up(path, &before)?;
        let stamp = write(path, &after)?;
        return Ok((db, stamp, result));
    }
    Err(VaultError::Busy)
}

/// Replaces `path` in one step: whatever happens, power cut included, it
/// holds the old content or the new one.
fn write(path: &Path, data: &[u8]) -> Result<Stamp, VaultError> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.tmp", uuid::Uuid::new_v4().simple()));
    let temp = path.with_file_name(name);
    let result = write_new(&temp, data).and_then(|()| {
        let stamp = Stamp::of(&temp)?;
        replace(&temp, path)?;
        Ok(stamp)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Temporary files of `write` left by a save that never ended, next to the
/// vault and among its backups. Only the names `write` gives.
fn remove_stale_temps(path: &Path) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let vault = format!("{name}.");
    let backups = backup_prefix(path);
    for (folder, prefix) in [
        (path.parent(), vault.as_str()),
        (Some(&*path.with_file_name(BACKUPS_DIR)), backups.as_str()),
    ] {
        let Some(Ok(entries)) = folder.map(fs::read_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file = entry.file_name();
            let is_ours = file
                .to_str()
                .is_some_and(|file| file.starts_with(prefix) && is_temp_name(file));
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > STALE_TEMP));
            if is_ours && old {
                match fs::remove_file(entry.path()) {
                    Ok(()) => tracing::info!("vault: removed a file left by an unfinished save"),
                    Err(e) => {
                        tracing::warn!(error = %e, "vault: cannot remove a file left by an unfinished save")
                    }
                }
            }
        }
    }
}

/// `<file>.<32 hex digits>.tmp`, as `write` names them.
fn is_temp_name(name: &str) -> bool {
    let Some((_, hex)) = name
        .strip_suffix(".tmp")
        .and_then(|rest| rest.rsplit_once('.'))
    else {
        return false;
    };
    hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn write_new(path: &Path, data: &[u8]) -> Result<(), VaultError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(data)?;
    // On the disk before the rename: a power cut could otherwise leave the
    // new name on an empty file.
    file.sync_all()?;
    Ok(())
}

fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut result = fs::rename(from, to);
    // Windows: an antivirus or a synchronized folder may hold the file.
    for _ in 0..5 {
        match &result {
            Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(100));
                result = fs::rename(from, to);
            }
            _ => break,
        }
    }
    result?;
    // Makes the rename itself last through a power cut.
    #[cfg(unix)]
    if let Some(folder) = to.parent()
        && let Ok(folder) = fs::File::open(folder)
    {
        let _ = folder.sync_all();
    }
    Ok(())
}

fn create_folder(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Start of the names of the backups of `path`: two vaults may share a
/// folder.
fn backup_prefix(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default();
    format!("{}-", stem.to_string_lossy())
}

/// Backups of this vault, oldest first. Only the names Flair gives: a file
/// put there by hand is never deleted.
pub(crate) fn backups(path: &Path) -> Vec<PathBuf> {
    let prefix = backup_prefix(path);
    let is_ours = |name: &str| {
        let date = name
            .strip_prefix(&prefix)
            .and_then(|n| n.strip_suffix(".kdbx"));
        date.is_some_and(|date| is_date(date.as_bytes()))
    };
    let Ok(entries) = fs::read_dir(path.with_file_name(BACKUPS_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(is_ours))
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

/// `YYYYMMDD-HHMMSS`, then `_NNN` for the next saves of the same second.
fn is_date(name: &[u8]) -> bool {
    let digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
    match name {
        [date @ .., b'_', _, _, _] if date.len() == 15 => digits(&name[16..]) && is_date(date),
        _ => name.len() == 15 && name[8] == b'-' && digits(&name[..8]) && digits(&name[9..]),
    }
}

/// Keeps the file about to be replaced. As encrypted as the vault itself.
fn back_up(path: &Path, data: &[u8]) -> Result<(), VaultError> {
    let folder = path.with_file_name(BACKUPS_DIR);
    create_folder(&folder)?;
    let name = format!("{}{}", backup_prefix(path), UtcDateTime::now().compact());
    // Several saves in one second: numbered after the last one, a free
    // earlier number would make this copy pass for the oldest.
    let last = backups(path).pop();
    let last = last.as_deref().and_then(Path::file_stem);
    let number = last.and_then(|last| {
        let rest = last.to_str()?.strip_prefix(&name)?;
        Some(rest.strip_prefix('_').map_or(0, |n| n.parse().unwrap_or(0)) + 1)
    });
    let file = folder.join(match number {
        None => format!("{name}.kdbx"),
        Some(n) => format!("{name}_{n:03}.kdbx"),
    });
    write(&file, data)?;
    let files = backups(path);
    for old in &files[..files.len().saturating_sub(KEPT_BACKUPS)] {
        if let Err(e) = fs::remove_file(old) {
            tracing::warn!(error = %e, "cannot remove an old backup of the vault");
        }
    }
    Ok(())
}

/// Removes the backups: after a change of master password, they still open
/// with the old one. The number of files left behind.
pub(crate) fn delete_backups(path: &Path) -> usize {
    let files = backups(path);
    files.iter().filter(|f| fs::remove_file(f).is_err()).count()
}

/// The two databases hold the same things. Spelled out rather than `==`: the
/// crate gives numbers to attachments, and does not tell a missing field
/// from an empty one.
fn same(a: &Database, b: &Database) -> bool {
    a.config == b.config
        && a.meta == b.meta
        && a.deleted_objects == b.deleted_objects
        && a.root().id() == b.root().id()
        && a.num_groups() == b.num_groups()
        && a.num_entries() == b.num_entries()
        && a.num_custom_icons() == b.num_custom_icons()
        && a.iter_all_custom_icons()
            .all(|x| b.custom_icon(x.id()).is_some_and(|y| *x == *y))
        && a.iter_all_groups()
            .all(|x| b.group(x.id()).is_some_and(|y| same_group(&x, &y)))
        && a.iter_all_entries()
            .all(|x| b.entry(x.id()).is_some_and(|y| same_entry(&x, &y)))
}

fn same_group(a: &GroupRef<'_>, b: &GroupRef<'_>) -> bool {
    let parent = |g: &GroupRef<'_>| g.parent().map(|p| p.id());
    parent(a) == parent(b)
        && a.group_ids().eq(b.group_ids())
        && a.entry_ids().eq(b.entry_ids())
        && (&a.name, &a.tags, &a.times, &a.custom_data)
            == (&b.name, &b.tags, &b.times, &b.custom_data)
        && a.icon() == b.icon()
        && a.notes.as_deref().unwrap_or("") == b.notes.as_deref().unwrap_or("")
        && a.default_autotype_sequence.as_deref().unwrap_or("")
            == b.default_autotype_sequence.as_deref().unwrap_or("")
        && (a.enable_autotype, a.enable_searching) == (b.enable_autotype, b.enable_searching)
}

fn same_entry(a: &EntryRef<'_>, b: &EntryRef<'_>) -> bool {
    a.parent().id() == b.parent().id()
        && same_version(a, b)
        && (0..)
            .map(|i| (a.historical(i), b.historical(i)))
            .take_while(|(x, y)| x.is_some() || y.is_some())
            .all(|versions| match versions {
                (Some(x), Some(y)) => same_version(&x, &y),
                _ => false,
            })
}

/// An entry, or one of its earlier versions.
fn same_version(a: &EntryRef<'_>, b: &EntryRef<'_>) -> bool {
    let holds = |a: &EntryRef<'_>, b: &EntryRef<'_>| {
        a.fields
            .iter()
            .all(|(name, value)| match b.fields.get(name) {
                Some(other) => value == other,
                None => value.get().is_empty(),
            })
    };
    let attached = |a: &EntryRef<'_>, b: &EntryRef<'_>| {
        a.attachments_named().all(|(name, file)| {
            b.attachment_by_name(name)
                .is_some_and(|other| other.data.get() == file.data.get())
        })
    };
    holds(a, b)
        && holds(b, a)
        && attached(a, b)
        && attached(b, a)
        && a.autotype.clone().unwrap_or_default() == b.autotype.clone().unwrap_or_default()
        && (&a.tags, &a.times, &a.custom_data) == (&b.tags, &b.times, &b.custom_data)
        && a.icon() == b.icon()
        && (&a.foreground_color, &a.background_color) == (&b.foreground_color, &b.background_color)
        && a.override_url.as_deref().unwrap_or("") == b.override_url.as_deref().unwrap_or("")
        && a.quality_check == b.quality_check
}
