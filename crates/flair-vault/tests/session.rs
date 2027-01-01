//! A vault from its creation to its last backup, through the public API.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use flair_vault::{AccountId, BACKUPS_DIR, Change, Draft, Sequence, Session, VaultError};

const MASTER: &str = "correct horse battery";

/// A folder removed at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("flair-vault-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn vault(&self) -> PathBuf {
        self.0.join("vault").join("flair.kdbx")
    }

    fn create(&self) -> Session {
        Session::create_for_tests(&self.vault(), &MASTER.into()).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn draft(name: &str, password: &str) -> Draft {
    Draft {
        name: name.into(),
        user: format!("{name}@example.org"),
        password: password.into(),
        url: format!("https://{name}.example.org/login"),
        notes: "one\ntwo".into(),
        sequence: Sequence::Default,
    }
}

fn add(session: &Session, name: &str, password: &str) -> AccountId {
    session
        .save(&Change::Add(draft(name, password)))
        .unwrap()
        .id
}

fn edit(session: &Session, id: AccountId, f: impl FnOnce(&mut Draft)) -> Result<(), VaultError> {
    let before = session.draft(id).unwrap();
    let mut after = before.clone();
    f(&mut after);
    session
        .save(&Change::Edit { id, before, after })
        .map(|_| ())
}

fn names(session: &Session) -> Vec<String> {
    session.accounts().iter().map(|a| a.name.clone()).collect()
}

fn password(session: &Session, id: AccountId) -> String {
    session.password(id).unwrap().expose().to_owned()
}

fn open(path: &Path) -> Result<Session, VaultError> {
    Session::open(path, &MASTER.into())
}

fn backups(folder: &Folder) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder.0.join("vault").join(BACKUPS_DIR)) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    files.sort();
    files
}

#[test]
fn accounts_survive_the_file() {
    let folder = Folder::new();
    let session = folder.create();
    assert!(names(&session).is_empty());
    let zoe = add(&session, "zoé", "é€😀 <&>\"' ");
    let google = add(&session, "Google", "");
    assert_eq!(names(&session), ["Google", "zoé"]);

    let session = open(&folder.vault()).unwrap();
    assert_eq!(names(&session), ["Google", "zoé"]);
    assert_eq!(password(&session, zoe), "é€😀 <&>\"' ");
    assert_eq!(session.notes(zoe).unwrap().expose(), "one\ntwo");
    assert_eq!(session.draft(zoe), Some(draft("zoé", "é€😀 <&>\"' ")));
    let accounts = session.accounts();
    assert_eq!(accounts[0].id, google);
    assert_eq!(accounts[0].host, "google.example.org");
    assert!(!accounts[0].has_password && accounts[1].has_password);
}

#[test]
fn an_edit_only_writes_what_changed() {
    let folder = Folder::new();
    let session = folder.create();
    let id = add(&session, "Google", "old");

    // The same vault, opened by another program that changes the password
    // while the editor is open here.
    let before = session.draft(id).unwrap();
    let elsewhere = open(&folder.vault()).unwrap();
    edit(&elsewhere, id, |d| d.password = "new".into()).unwrap();
    assert!(session.changed_elsewhere());

    let after = Draft {
        user: " me ".into(),
        sequence: Sequence::TwoPages,
        ..before.clone()
    };
    session.save(&Change::Edit { id, before, after }).unwrap();
    assert!(!session.changed_elsewhere());
    let draft = session.draft(id).unwrap();
    assert_eq!(draft.password.expose(), "new");
    assert_eq!(draft.user, "me");
    assert_eq!(draft.sequence, Sequence::TwoPages);

    elsewhere.reload().unwrap();
    assert_eq!(elsewhere.draft(id), Some(draft));
}

#[test]
fn recycled_then_restored() {
    let folder = Folder::new();
    let session = folder.create();
    let (a, b) = (add(&session, "a", "1"), add(&session, "b", "2"));
    let saved = session.save(&Change::Recycle(a)).unwrap();
    assert_eq!(names(&session), ["b"]);
    assert!(session.password(a).is_none());
    assert!(matches!(
        session.save(&Change::Recycle(a)),
        Err(VaultError::AccountGone)
    ));
    // The recycle bin is made once.
    session.save(&Change::Recycle(b)).unwrap();
    let session = open(&folder.vault()).unwrap();
    assert!(names(&session).is_empty());
    session.save(&saved.undo.unwrap()).unwrap();
    assert_eq!(names(&session), ["a"]);
    assert_eq!(password(&session, a), "1");
}

#[test]
fn errors_leave_the_file_alone() {
    let folder = Folder::new();
    let session = folder.create();
    let id = add(&session, "a", "1");
    let content = std::fs::read(folder.vault()).unwrap();
    assert!(matches!(
        edit(&session, id, |d| d.name = " ".into()),
        Err(VaultError::InvalidField(flair_vault::Field::Name))
    ));
    assert!(matches!(
        Session::create_for_tests(&folder.vault(), &MASTER.into()),
        Err(VaultError::AlreadyExists)
    ));
    assert_eq!(std::fs::read(folder.vault()).unwrap(), content);
    let other = folder.0.join("other.kdbx");
    assert!(matches!(
        Session::create_for_tests(&other, &"short".into()),
        Err(VaultError::MasterTooShort)
    ));
    assert!(!other.exists());
    assert!(matches!(open(&other), Err(VaultError::NotFound)));
}

#[test]
fn the_master_password_changes() {
    let folder = Folder::new();
    let session = folder.create();
    let id = add(&session, "a", "1");
    let other = open(&folder.vault()).unwrap();
    let new = "another long password";
    assert!(matches!(
        session.change_master(&"wrong wrong wrong".into(), &new.into()),
        Err(VaultError::WrongPassword)
    ));
    session.change_master(&MASTER.into(), &new.into()).unwrap();
    assert!(matches!(
        open(&folder.vault()),
        Err(VaultError::WrongPassword)
    ));
    // This session goes on with the new key, the other one is out of date.
    edit(&session, id, |d| d.password = "2".into()).unwrap();
    assert!(matches!(other.reload(), Err(VaultError::KeyChanged)));
    assert!(matches!(
        edit(&other, id, |d| d.password = "3".into()),
        Err(VaultError::KeyChanged)
    ));
    let session = Session::open(&folder.vault(), &new.into()).unwrap();
    assert_eq!(password(&session, id), "2");

    assert!(!backups(&folder).is_empty());
    assert_eq!(session.delete_backups(), 0);
    assert!(backups(&folder).is_empty());
}

#[test]
fn ten_backups_are_kept_and_open() {
    let folder = Folder::new();
    let session = folder.create();
    let backups_dir = folder.0.join("vault").join(BACKUPS_DIR);
    let id = add(&session, "a", "0");
    // Not made by Flair: kept.
    let mine = backups_dir.join("flair-before-holidays.kdbx");
    std::fs::write(&mine, "x").unwrap();
    for i in 1..=12 {
        edit(&session, id, |d| d.password = i.to_string().as_str().into()).unwrap();
    }
    let files: Vec<_> = backups(&folder)
        .into_iter()
        .filter(|f| *f != mine)
        .collect();
    assert_eq!(files.len(), 10);
    let passwords: Vec<_> = files
        .iter()
        .map(|f| password(&open(f).unwrap(), id))
        .collect();
    let expected: Vec<_> = (2..=11).map(|i| i.to_string()).collect();
    assert_eq!(passwords, expected);
    session.delete_backups();
    assert_eq!(backups(&folder), [mine]);
}

/// Saves asked for at the same time follow one another, and the list still
/// answers meanwhile.
#[test]
fn saves_from_several_threads() {
    let folder = Folder::new();
    let session = folder.create();
    std::thread::scope(|scope| {
        for i in 0..8 {
            let session = session.clone();
            scope.spawn(move || {
                let id = add(&session, &format!("account {i}"), "x");
                assert!(session.accounts().iter().any(|a| a.id == id));
            });
        }
    });
    assert_eq!(open(&folder.vault()).unwrap().accounts().len(), 8);
}

#[cfg(unix)]
#[test]
fn private_files_and_links() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let session = folder.create();
    add(&session, "a", "1");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&folder.vault()), 0o600);
    assert_eq!(mode(folder.vault().parent().unwrap()), 0o700);
    assert_eq!(mode(&backups(&folder)[0]), 0o600);

    let link = folder.0.join("link.kdbx");
    std::os::unix::fs::symlink(folder.vault(), &link).unwrap();
    add(&open(&link).unwrap(), "b", "2");
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(names(&open(&folder.vault()).unwrap()), ["a", "b"]);
}

#[test]
fn a_folder_that_cannot_be_written() {
    let folder = Folder::new();
    let session = folder.create();
    add(&session, "a", "1");
    let content = std::fs::read(folder.vault()).unwrap();
    // A file where the backups go: works for an administrator too, unlike a
    // read-only folder.
    let dir = folder.0.join("vault").join(BACKUPS_DIR);
    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::write(&dir, "").unwrap();
    assert!(matches!(
        session.save(&Change::Add(draft("b", "2"))),
        Err(VaultError::Io(_))
    ));
    assert_eq!(std::fs::read(folder.vault()).unwrap(), content);
    assert_eq!(names(&session), ["a"]);
    // Nothing left behind.
    let files = std::fs::read_dir(folder.0.join("vault")).unwrap().count();
    assert_eq!(files, 2);
}

/// The real cost of a new vault, once.
#[test]
fn new_vaults_are_strong() {
    let folder = Folder::new();
    let session = Session::create(&folder.vault(), &MASTER.into()).unwrap();
    assert!(!session.is_weak());
    drop(session);

    let weak = folder.0.join("weak.kdbx");
    let session = Session::create_for_tests(&weak, &MASTER.into()).unwrap();
    let id = add(&session, "a", "1");
    assert!(session.is_weak());
    session.strengthen().unwrap();
    assert!(!session.is_weak());
    let start = std::time::Instant::now();
    let session = open(&weak).unwrap();
    eprintln!("opened in {:?}", start.elapsed());
    assert!(!session.is_weak());
    assert_eq!(password(&session, id), "1");
}

/// A save killed halfway leaves its temporary file: the next one removes
/// it, once it is old enough not to belong to a save still running.
#[test]
fn files_left_by_an_unfinished_save_are_removed() {
    let folder = Folder::new();
    let session = folder.create();
    add(&session, "a", "1");
    let vault = folder.0.join("vault");
    let backups = vault.join(BACKUPS_DIR);
    let hex = "0123456789abcdef0123456789abcdef";
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let put = |path: PathBuf, age: Option<std::time::SystemTime>| {
        let file = std::fs::File::create(&path).unwrap();
        if let Some(time) = age {
            file.set_modified(time).unwrap();
        }
        path
    };
    let left = [
        put(vault.join(format!("flair.kdbx.{hex}.tmp")), Some(old)),
        put(
            backups.join(format!("flair-20261230-170414.kdbx.{hex}.tmp")),
            Some(old),
        ),
    ];
    let kept = [
        // Another save may be writing it.
        put(
            vault.join("flair.kdbx.fedcba9876543210fedcba9876543210.tmp"),
            None,
        ),
        // Not a name Flair gives, or not this vault's.
        put(vault.join("flair.kdbx.notes.tmp"), Some(old)),
        put(vault.join(format!("other.kdbx.{hex}.tmp")), Some(old)),
    ];
    add(&session, "b", "2");
    for path in left {
        assert!(!path.exists(), "{}", path.display());
    }
    for path in kept {
        assert!(path.exists(), "{}", path.display());
    }
}
