//! KeePassXC and Flair read each other's vaults, and Flair loses nothing of
//! what it does not show. Needs `keepassxc-cli`: skipped without it, except
//! in the CI under Linux, which installs it.

#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flair_vault::{Change, Draft, Sequence, Session};

const MASTER: &str = "correct horse battery";

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `None`: KeePassXC is not installed.
fn folder() -> Option<Folder> {
    let found = Command::new("keepassxc-cli")
        .arg("--version")
        .output()
        .is_ok();
    if !found {
        assert!(
            !(cfg!(target_os = "linux") && std::env::var_os("CI").is_some()),
            "keepassxc-cli is missing"
        );
        eprintln!("skipped: keepassxc-cli is missing");
        return None;
    }
    let path = std::env::temp_dir().join(format!("flair-kpxc-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&path).unwrap();
    Some(Folder(path))
}

/// Runs `keepassxc-cli` with these lines as its input; what it prints.
fn cli(args: &[&str], input: &[&str]) -> String {
    let mut child = Command::new("keepassxc-cli")
        .args(args)
        .env("QT_QPA_PLATFORM", "offscreen")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all((input.join("\n") + "\n").as_bytes())
        .unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{args:?}: {error}");
    String::from_utf8(output.stdout).unwrap()
}

/// Everything in the vault, but the date Flair is meant to change.
fn export(vault: &str) -> Vec<String> {
    comparable(&cli(&["export", "-q", "-f", "xml", vault], &[MASTER]))
}

/// Without the two dates that change by themselves: the one of the master
/// password, and `_LAST_MODIFIED`. KeePassXC 2.7.10 gives this last one the
/// time it is reading the file (`CustomData::set`), whoever wrote it: two
/// exports of the same file differ.
fn comparable(xml: &str) -> Vec<String> {
    let mut now = false;
    xml.lines()
        .filter(|line| {
            let time_of_reading = now && line.contains("<Value>");
            now = line.contains("<Key>_LAST_MODIFIED</Key>");
            !time_of_reading && !line.contains("<MasterKeyChanged>")
        })
        .map(str::to_owned)
        .collect()
}

fn open(path: &Path) -> Session {
    Session::open(path, &MASTER.into()).unwrap()
}

#[test]
fn only_the_time_of_reading_is_left_out_of_the_comparison() {
    let export = |time: &str, slug: &str| {
        comparable(&format!(
            "<Item>\n<Key>_LAST_MODIFIED</Key>\n<Value>{time}</Value>\n</Item>\n\
             <Item>\n<Key>KPXC_RANDOM_SLUG</Key>\n<Value>{slug}</Value>\n</Item>"
        ))
    };
    assert_eq!(export("14:42:40", "a"), export("14:42:42", "a"));
    assert_ne!(export("14:42:40", "a"), export("14:42:40", "b"));
}

#[test]
fn a_vault_of_keepassxc_keeps_everything() {
    let Some(folder) = folder() else { return };
    let path = folder.0.join("mine.kdbx");
    let vault = path.to_str().unwrap();
    let file = folder.0.join("key.bin");
    std::fs::write(&file, [0, 1, 2, 255, b'\n']).unwrap();

    cli(
        &["db-create", "-q", "-p", "-t", "100", vault],
        &[MASTER, MASTER],
    );
    cli(&["mkdir", "-q", vault, "Work"], &[MASTER]);
    let add = |entry: &str, password: &str| {
        let args = [
            "add",
            "-q",
            "-u",
            "me",
            "--url",
            "https://a.example",
            "--notes",
            "l1\\nl2 é",
            "-p",
            vault,
            entry,
        ];
        cli(&args, &[MASTER, password]);
    };
    add("Work/Google", " p&<é> ");
    add("Old", "x");
    cli(
        &[
            "attachment-import",
            "-q",
            vault,
            "Work/Google",
            "key",
            file.to_str().unwrap(),
        ],
        &[MASTER],
    );
    // A version in the history, and an account in the recycle bin.
    cli(
        &["edit", "-q", "-p", vault, "Work/Google"],
        &[MASTER, "newer"],
    );
    cli(&["rm", "-q", vault, "Old"], &[MASTER]);

    let before = export(vault);
    let session = open(&path);
    assert!(session.is_weak(), "KeePassXC aims at a time, 100 ms here");
    let accounts = session.accounts();
    assert_eq!(accounts.len(), 1, "without the recycle bin");
    assert_eq!(accounts[0].name, "Google");
    assert_eq!(session.password(accounts[0].id).unwrap().expose(), "newer");

    // Rewrites the whole file and changes nothing in it.
    session
        .change_master(&MASTER.into(), &MASTER.into())
        .unwrap();
    assert_eq!(export(vault), before);

    // Its recycle bin is used, not a second one.
    session.save(&Change::Recycle(accounts[0].id)).unwrap();
    let groups = cli(&["ls", "-q", "-R", "-f", vault], &[MASTER]);
    assert!(groups.contains("Recycle Bin/Google"), "{groups}");
    assert_eq!(groups.matches("Recycle Bin/\n").count(), 1, "{groups}");
}

#[test]
fn keepassxc_opens_a_vault_of_flair() {
    let Some(folder) = folder() else { return };
    let path = folder.0.join("flair.kdbx");
    let vault = path.to_str().unwrap();
    let session = Session::create_for_tests(&path, &MASTER.into()).unwrap();
    let draft = Draft {
        name: "Google perso".into(),
        user: "moi@example.org".into(),
        password: " é€😀 <&> ".into(),
        url: "https://accounts.google.com".into(),
        notes: "une\ndeux".into(),
        sequence: Sequence::TwoPages,
    };
    let id = session.save(&Change::Add(draft.clone())).unwrap().id;
    let show = |field: &str| {
        let args = ["show", "-q", "-s", "-a", field, vault, "Google perso"];
        cli(&args, &[MASTER]).trim_end_matches('\n').to_owned()
    };
    assert_eq!(show("Password"), draft.password.expose());
    assert_eq!(show("UserName"), draft.user);
    assert_eq!(show("URL"), draft.url);
    assert_eq!(show("Notes"), draft.notes.expose());

    cli(
        &["edit", "-q", "-p", vault, "Google perso"],
        &[MASTER, "from KeePassXC"],
    );
    assert!(session.changed_elsewhere());
    session.reload().unwrap();
    assert_eq!(session.password(id).unwrap().expose(), "from KeePassXC");
    assert_eq!(session.draft(id).unwrap().sequence, Sequence::TwoPages);

    let undo = session.save(&Change::Recycle(id)).unwrap().undo.unwrap();
    let list = cli(&["ls", "-q", "-R", "-f", vault], &[MASTER]);
    assert!(list.contains("Recycle Bin/Google perso"), "{list}");
    session.save(&undo).unwrap();
    assert_eq!(show("Password"), "from KeePassXC");
}
