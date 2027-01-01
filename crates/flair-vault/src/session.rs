//! An opened vault: the list in clear, and the secrets encrypted again under
//! a random key that only lives in memory, in a locked page.
//!
//! A vault stays open for hours. Its passwords are only in clear while one
//! is copied, typed or shown.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};
use flair_platform::secret_memory::{self, KeyError, LockedKey};
use keepass::PasswordComponent;
use keepass::db::{AutoType, Database, EntryId, GroupId, Times, fields};
use zeroize::Zeroizing;

use crate::entry::host;
use crate::file::{self, Cost, Stamp};
use crate::{
    AccountId, AccountInfo, Draft, Field, MIN_MASTER_LEN, SecretText, Sequence, VaultError,
};

/// Name and icon KeePass gives to its recycle bin.
const RECYCLE_BIN: &str = "Recycle Bin";
const RECYCLE_BIN_ICON: usize = 43;

/// What to save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Add(Draft),
    /// Only the fields that differ between the two drafts are written: the
    /// others may have been changed in KeePassXC meanwhile.
    Edit {
        id: AccountId,
        before: Draft,
        after: Draft,
    },
    /// Moves the account to the recycle bin of the vault.
    Recycle(AccountId),
    /// Takes it out, back to its group.
    Restore {
        id: AccountId,
        group: RestoreGroup,
    },
}

/// Where an account was before the recycle bin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreGroup(GroupId);

#[derive(Debug, Clone)]
pub struct Saved {
    pub id: AccountId,
    /// The change that takes this one back, when there is one.
    pub undo: Option<Box<Change>>,
}

/// Shared by its clones; the last one dropped closes the vault. No method
/// needs exclusive access: a save, about a second long, runs on its own
/// thread while the list still answers.
#[derive(Clone)]
pub struct Session(Arc<Inner>);

struct Inner {
    path: PathBuf,
    key: LockedKey,
    /// Number of texts encrypted with `key`: never twice the same nonce.
    sealed: AtomicU64,
    /// What opens the file: as secret as the master password.
    master: RwLock<Sealed>,
    index: RwLock<Arc<Index>>,
    /// One save at a time.
    saving: Mutex<()>,
}

/// The content of the vault, replaced as a whole.
struct Index {
    accounts: Arc<[AccountInfo]>,
    secrets: HashMap<AccountId, Secrets>,
    stamp: Stamp,
    weak: bool,
}

struct Secrets {
    password: Sealed,
    notes: Sealed,
}

/// A text encrypted with the key of the session.
struct Sealed {
    nonce: u64,
    data: Vec<u8>,
}

/// What a sealed text is, authenticated with it: one cannot stand for
/// another.
#[derive(Clone, Copy)]
enum Label {
    Master,
    Password(AccountId),
    Notes(AccountId),
}

impl Label {
    fn bytes(self) -> [u8; 17] {
        let (kind, id) = match self {
            Self::Master => (0, [0; 16]),
            Self::Password(id) => (1, id.0.into_bytes()),
            Self::Notes(id) => (2, id.0.into_bytes()),
        };
        let mut bytes = [kind; 17];
        bytes[1..].copy_from_slice(&id);
        bytes
    }
}

/// Never shows the content.
impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Session([…])")
    }
}

/// Another thread can only leave these locks poisoned by a panic, which
/// closes Flair in release builds.
fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>, value: T) {
    *lock.write().unwrap_or_else(PoisonError::into_inner) = value;
}

impl Session {
    /// Makes a new vault. About a second.
    pub fn create(path: &Path, master: &SecretText) -> Result<Self, VaultError> {
        Self::create_at_cost(path, master, Cost::Normal)
    }

    /// A vault that opens at once, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn create_for_tests(path: &Path, master: &SecretText) -> Result<Self, VaultError> {
        Self::create_at_cost(path, master, Cost::Test)
    }

    fn create_at_cost(path: &Path, master: &SecretText, cost: Cost) -> Result<Self, VaultError> {
        check_master(master)?;
        let master = PasswordComponent::from_password(master.expose());
        let mut db = Database::with_config(file::config(cost));
        db.meta.generator = Some("Flair".into());
        db.meta.database_name = Some("Flair".into());
        db.meta.recyclebin_enabled = Some(true);
        db.root_mut().name = "Flair".into();
        let stamp = file::create(path, &db, &master)?;
        tracing::info!("vault created");
        Self::new(path.to_owned(), &master, &db, stamp)
    }

    /// Opens a vault. About a third of a second for one made by Flair.
    pub fn open(path: &Path, master: &SecretText) -> Result<Self, VaultError> {
        let path = file::resolve(path);
        let master = PasswordComponent::from_password(master.expose());
        let stamp = Stamp::of(&path)?;
        let db = file::parse(&file::read(&path)?, &master)?;
        tracing::info!("vault opened");
        Self::new(path, &master, &db, stamp)
    }

    fn new(
        path: PathBuf,
        master: &PasswordComponent,
        db: &Database,
        stamp: Stamp,
    ) -> Result<Self, VaultError> {
        secret_memory::no_crash_dumps();
        let key = LockedKey::new(|bytes| getrandom::fill(bytes)).map_err(|e| match e {
            KeyError::Memory => VaultError::NoMemory,
            KeyError::Fill(_) => VaultError::NoRandomness,
        })?;
        let sealed = AtomicU64::new(0);
        let master = seal(&key, &sealed, Label::Master, master.as_bytes())?;
        let index = Index::build(&key, &sealed, db, stamp)?;
        Ok(Self(Arc::new(Inner {
            path,
            key,
            sealed,
            master: RwLock::new(master),
            index: RwLock::new(Arc::new(index)),
            saving: Mutex::new(()),
        })))
    }

    pub fn path(&self) -> &Path {
        &self.0.path
    }

    fn index(&self) -> Arc<Index> {
        read(&self.0.index).clone()
    }

    /// Sorted by name, without the recycle bin.
    pub fn accounts(&self) -> Arc<[AccountInfo]> {
        self.index().accounts.clone()
    }

    pub fn password(&self, id: AccountId) -> Option<SecretText> {
        let index = self.index();
        self.unseal(Label::Password(id), &index.secrets.get(&id)?.password)
    }

    pub fn notes(&self, id: AccountId) -> Option<SecretText> {
        let index = self.index();
        self.unseal(Label::Notes(id), &index.secrets.get(&id)?.notes)
    }

    /// Everything about an account, for the editor.
    pub fn draft(&self, id: AccountId) -> Option<Draft> {
        let accounts = self.accounts();
        let info = accounts.iter().find(|a| a.id == id)?;
        Some(Draft {
            name: info.name.clone(),
            user: info.user.clone(),
            password: self.password(id)?,
            url: info.url.clone(),
            notes: self.notes(id)?,
            sequence: info.sequence.clone(),
        })
    }

    /// The key derivation is weaker than the one of a new vault:
    /// [`Self::strengthen`] can fix it.
    pub fn is_weak(&self) -> bool {
        self.index().weak
    }

    /// Another program wrote the file: [`Self::reload`] reads it again.
    /// Cheap, only looks at its date and size.
    pub fn changed_elsewhere(&self) -> bool {
        Stamp::of(&self.0.path).is_ok_and(|stamp| stamp != self.index().stamp)
    }

    /// Reads the file again.
    pub fn reload(&self) -> Result<(), VaultError> {
        let _saving = self.saving();
        let stamp = Stamp::of(&self.0.path)?;
        let data = file::read(&self.0.path)?;
        let db = file::parse(&data, &self.master()?).map_err(key_changed)?;
        self.replace_index(&db, stamp)
    }

    /// Writes a change to the file. About a second, never on the thread of
    /// the interface. On an error, the file is as it was.
    pub fn save(&self, change: &Change) -> Result<Saved, VaultError> {
        match change {
            Change::Add(draft) => draft.checked(None)?,
            Change::Edit { before, after, .. } => after.checked(Some(before))?,
            Change::Recycle(_) | Change::Restore { .. } => {}
        }
        self.update(None, |db| apply(db, change))
    }

    /// Many accounts in one writing.
    #[cfg(feature = "test-support")]
    pub fn add_for_tests(&self, drafts: Vec<Draft>) -> Result<(), VaultError> {
        let changes: Vec<Change> = drafts.into_iter().map(Change::Add).collect();
        self.update(None, |db| {
            changes.iter().try_for_each(|c| apply(db, c).map(|_| ()))
        })
    }

    /// Replaces the master password. The backups still open with the old
    /// one: see [`Self::delete_backups`].
    pub fn change_master(&self, old: &SecretText, new: &SecretText) -> Result<(), VaultError> {
        check_master(new)?;
        let old = PasswordComponent::from_password(old.expose());
        if old != self.master()? {
            return Err(VaultError::WrongPassword);
        }
        let new = PasswordComponent::from_password(new.expose());
        self.update(Some(&new), |db| {
            db.meta.master_key_changed = Some(Times::now());
            Ok(())
        })
    }

    /// Gives an old vault the key derivation and the cipher of a new one.
    pub fn strengthen(&self) -> Result<(), VaultError> {
        self.update(None, |db| {
            let new = file::config(Cost::Normal);
            db.config.outer_cipher_config = new.outer_cipher_config;
            db.config.inner_cipher_config = new.inner_cipher_config;
            // A stronger one is kept.
            if file::is_weak(&db.config) {
                db.config.kdf_config = new.kdf_config;
            }
            Ok(())
        })
    }

    /// Removes the previous versions kept next to the vault; the number of
    /// those that could not be.
    pub fn delete_backups(&self) -> usize {
        let _saving = self.saving();
        file::delete_backups(&self.0.path)
    }

    fn update<T>(
        &self,
        new_master: Option<&PasswordComponent>,
        change: impl FnMut(&mut Database) -> Result<T, VaultError>,
    ) -> Result<T, VaultError> {
        let _saving = self.saving();
        let master = self.master()?;
        let new = new_master.unwrap_or(&master);
        // Sealed before the file changes: a failure here must not leave a
        // file this session could no longer write.
        let sealed = seal(&self.0.key, &self.0.sealed, Label::Master, new.as_bytes())?;
        let (db, stamp, result) =
            file::update(&self.0.path, &master, new, change).map_err(key_changed)?;
        write(&self.0.master, sealed);
        self.replace_index(&db, stamp)?;
        tracing::info!("vault saved");
        Ok(result)
    }

    fn replace_index(&self, db: &Database, stamp: Stamp) -> Result<(), VaultError> {
        let index = Index::build(&self.0.key, &self.0.sealed, db, stamp)?;
        write(&self.0.index, Arc::new(index));
        Ok(())
    }

    fn saving(&self) -> MutexGuard<'_, ()> {
        self.0.saving.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn master(&self) -> Result<PasswordComponent, VaultError> {
        let bytes = open(&self.0.key, Label::Master, &read(&self.0.master))?;
        let bytes: &[u8; 32] = bytes
            .as_slice()
            .try_into()
            .map_err(|_| VaultError::Damaged)?;
        Ok(PasswordComponent::from_bytes(*bytes))
    }

    fn unseal(&self, label: Label, text: &Sealed) -> Option<SecretText> {
        let mut bytes = open(&self.0.key, label, text).ok()?;
        // The buffer becomes the text: no other copy is left behind.
        String::from_utf8(std::mem::take(&mut *bytes))
            .ok()
            .map(SecretText::new)
    }
}

fn check_master(master: &SecretText) -> Result<(), VaultError> {
    match master.expose().chars().count() {
        n if n < MIN_MASTER_LEN => Err(VaultError::MasterTooShort),
        _ => Ok(()),
    }
}

/// The key of an open vault was right: it was changed elsewhere.
fn key_changed(error: VaultError) -> VaultError {
    match error {
        VaultError::WrongPassword => VaultError::KeyChanged,
        e => e,
    }
}

fn nonce(number: u64) -> Nonce {
    let mut bytes = [0; 12];
    bytes[..8].copy_from_slice(&number.to_le_bytes());
    bytes.into()
}

fn seal(
    key: &LockedKey,
    count: &AtomicU64,
    label: Label,
    text: &[u8],
) -> Result<Sealed, VaultError> {
    let number = count.fetch_add(1, Ordering::Relaxed);
    let payload = Payload {
        msg: text,
        aad: &label.bytes(),
    };
    let data = ChaCha20Poly1305::new(key.bytes().into())
        .encrypt(&nonce(number), payload)
        .map_err(|_| VaultError::NoMemory)?;
    Ok(Sealed {
        nonce: number,
        data,
    })
}

fn open(key: &LockedKey, label: Label, text: &Sealed) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let payload = Payload {
        msg: &text.data,
        aad: &label.bytes(),
    };
    ChaCha20Poly1305::new(key.bytes().into())
        .decrypt(&nonce(text.nonce), payload)
        .map(Zeroizing::new)
        .map_err(|_| VaultError::Damaged)
}

impl Index {
    fn build(
        key: &LockedKey,
        count: &AtomicU64,
        db: &Database,
        stamp: Stamp,
    ) -> Result<Self, VaultError> {
        let binned = recycled_groups(db);
        let mut accounts = Vec::with_capacity(db.num_entries());
        let mut secrets = HashMap::with_capacity(db.num_entries());
        for entry in db.iter_all_entries() {
            if binned.contains(&entry.parent().id()) {
                continue;
            }
            let id = AccountId(entry.id().uuid());
            let text = |field| resolve(db, entry.get(field).unwrap_or_default());
            let password = text(fields::PASSWORD);
            let url = text(fields::URL).expose().to_owned();
            let sequence = entry.autotype.as_ref();
            accounts.push(AccountInfo {
                id,
                name: text(fields::TITLE).expose().to_owned(),
                user: text(fields::USERNAME).expose().to_owned(),
                host: host(&url),
                url,
                tags: entry.tags.clone(),
                has_password: !password.is_empty(),
                sequence: Sequence::from_field(
                    sequence.and_then(|a| a.default_sequence.as_deref()),
                ),
            });
            let seal = |label, text: SecretText| seal(key, count, label, text.expose().as_bytes());
            secrets.insert(
                id,
                Secrets {
                    password: seal(Label::Password(id), password)?,
                    notes: seal(Label::Notes(id), text(fields::NOTES))?,
                },
            );
        }
        accounts.sort_by_cached_key(|a| {
            let fold = flair_core::lexicon::fold;
            (fold(&a.name), fold(&a.user), a.id)
        });
        Ok(Self {
            accounts: accounts.into(),
            secrets,
            stamp,
            weak: file::is_weak(&db.config),
        })
    }
}

/// The recycle bin and the groups inside it.
fn recycled_groups(db: &Database) -> HashSet<GroupId> {
    let mut found = HashSet::new();
    let mut left: Vec<GroupId> = db.recycle_bin().map(|g| g.id()).into_iter().collect();
    while let Some(id) = left.pop() {
        if found.insert(id)
            && let Some(group) = db.group(id)
        {
            left.extend(group.group_ids());
        }
    }
    found
}

/// Follows a reference to a field of another account, as KeePassXC writes
/// them when an account is cloned (`{REF:P@I:<uuid>}`). Any other text, and a
/// reference to a reference, is returned as it is.
fn resolve(db: &Database, text: &str) -> SecretText {
    let target = || {
        let inside = text.strip_prefix("{REF:")?.strip_suffix('}')?;
        let (field, id) = inside.split_once("@I:")?;
        let field = match field {
            "T" => fields::TITLE,
            "U" => fields::USERNAME,
            "P" => fields::PASSWORD,
            "A" => fields::URL,
            "N" => fields::NOTES,
            _ => return None,
        };
        let entry = db.entry(uuid::Uuid::try_parse(id).ok()?.into())?;
        Some(entry.get(field).unwrap_or_default().into())
    };
    target().unwrap_or_else(|| text.into())
}

/// Makes a change in the content of the file. Runs again when the file
/// changed meanwhile: nothing outside `db` may be touched.
fn apply(db: &mut Database, change: &Change) -> Result<Saved, VaultError> {
    match change {
        Change::Add(draft) => {
            let mut draft = draft.clone();
            draft.normalize();
            let mut root = db.root_mut();
            let mut entry = root.add_entry();
            // All five, as KeePassXC does.
            for (field, text) in draft.fields() {
                match field {
                    Field::Password => entry.set_protected(key_of(field), text),
                    _ => entry.set_unprotected(key_of(field), text),
                }
            }
            entry.autotype = Some(AutoType {
                enabled: true,
                default_sequence: draft.sequence.to_field(),
                ..Default::default()
            });
            let id = AccountId(entry.id().uuid());
            Ok(Saved { id, undo: None })
        }
        Change::Edit { id, before, after } => {
            let mut after = after.clone();
            after.normalize();
            let mut entry = db
                .entry_mut(EntryId::from(id.0))
                .ok_or(VaultError::AccountGone)?;
            let old = before.fields();
            // The version before the change goes to the history: a site may
            // refuse the new password.
            entry.edit_tracking(|entry| {
                for (i, (field, text)) in after.fields().into_iter().enumerate() {
                    if text == old[i].1 {
                        continue;
                    }
                    let key = key_of(field);
                    let protected = entry.fields.get(key).is_some_and(|v| v.is_protected());
                    match protected || field == Field::Password {
                        true => entry.set_protected(key, text),
                        false => entry.set_unprotected(key, text),
                    }
                }
                if after.sequence != before.sequence {
                    let autotype = entry.autotype.get_or_insert_with(|| AutoType {
                        enabled: true,
                        ..Default::default()
                    });
                    autotype.default_sequence = after.sequence.to_field();
                }
                entry.times.last_modification = Some(Times::now());
            });
            Ok(Saved {
                id: *id,
                undo: None,
            })
        }
        Change::Recycle(id) => {
            let entry = db
                .entry(EntryId::from(id.0))
                .ok_or(VaultError::AccountGone)?;
            let group = entry.parent().id();
            if recycled_groups(db).contains(&group) {
                return Err(VaultError::AccountGone);
            }
            let bin = recycle_bin(db);
            move_to(db, *id, bin)?;
            let group = RestoreGroup(group);
            Ok(Saved {
                id: *id,
                undo: Some(Box::new(Change::Restore { id: *id, group })),
            })
        }
        Change::Restore { id, group } => {
            // Its group may be gone, or in the recycle bin too.
            let kept = db.group(group.0).is_some() && !recycled_groups(db).contains(&group.0);
            let group = if kept { group.0 } else { db.root().id() };
            move_to(db, *id, group)?;
            Ok(Saved {
                id: *id,
                undo: None,
            })
        }
    }
}

fn key_of(field: Field) -> &'static str {
    match field {
        Field::Name => fields::TITLE,
        Field::User => fields::USERNAME,
        Field::Password => fields::PASSWORD,
        Field::Url => fields::URL,
        Field::Notes => fields::NOTES,
    }
}

fn move_to(db: &mut Database, id: AccountId, group: GroupId) -> Result<(), VaultError> {
    let mut entry = db
        .entry_mut(EntryId::from(id.0))
        .ok_or(VaultError::AccountGone)?;
    entry.move_to(group).map_err(|_| VaultError::AccountGone)?;
    entry.times.location_changed = Some(Times::now());
    Ok(())
}

/// The recycle bin, made when the vault has none.
fn recycle_bin(db: &mut Database) -> GroupId {
    if let Some(bin) = db.recycle_bin() {
        return bin.id();
    }
    let mut root = db.root_mut();
    let mut bin = root.add_group();
    bin.name = RECYCLE_BIN.into();
    bin.set_icon_builtin(RECYCLE_BIN_ICON);
    bin.enable_searching = Some(false);
    bin.enable_autotype = Some(false);
    let id = bin.id();
    db.meta.recyclebin_enabled = Some(true);
    db.meta.recyclebin_uuid = Some(id.uuid());
    db.meta.recyclebin_changed = Some(Times::now());
    id
}
