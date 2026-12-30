//! KeePassXC and Flair read each other's vaults, and Flair loses nothing of
//! what it does not show. Needs `keepassxc-cli`: skipped without it, except
//! in the CI under Linux, which installs it.

#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

/// What KeePassXC 2.7.10 says, and writes nothing, when a vault encrypted
/// with ChaCha20 takes an exact multiple of 1024 bytes once compressed. It
/// adds a random text of another length each time: the next try works.
const EMPTY_BLOCK: &str = "Cannot process 0 length data";

/// Runs `keepassxc-cli` with these lines as its input; what it prints.
fn cli(args: &[&str], input: &[&str]) -> String {
    let input = input.join("\n") + "\n";
    for _ in 0..5 {
        let output = run(args, &input);
        if output.status.success() {
            return String::from_utf8(output.stdout).unwrap();
        }
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(EMPTY_BLOCK), "{args:?}: {error}");
    }
    panic!("{args:?}: {EMPTY_BLOCK}, five times");
}

fn run(args: &[&str], input: &str) -> Output {
    let mut child = Command::new("keepassxc-cli")
        .args(args)
        .env("QT_QPA_PLATFORM", "offscreen")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

/// Everything in the vault, but the date Flair is meant to change.
fn export(vault: &str) -> Vec<String> {
    comparable(&cli(&["export", "-q", "-f", "xml", vault], &[MASTER]))
}

/// Without what changes from one export to the next of the same file: the
/// date of the master password, which Flair is meant to change, and what
/// KeePassXC 2.7.10 does to the custom data when it reads them. It gives
/// `_LAST_MODIFIED` the time of the reading, whoever wrote it, and lists the
/// items in the order of a hash table, another one each time it runs.
fn comparable(xml: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut items: Vec<Vec<String>> = Vec::new();
    let mut item: Option<Vec<String>> = None;
    for line in xml.lines().map(str::to_owned) {
        match line.trim() {
            "<Item>" => item = Some(vec![line]),
            "</Item>" => {
                let mut whole = item.take().unwrap();
                whole.push(line);
                if !whole.iter().any(|l| l.contains("<Key>_LAST_MODIFIED<")) {
                    items.push(whole);
                }
            }
            "</CustomData>" => {
                items.sort();
                lines.extend(items.drain(..).flatten());
                lines.push(line);
            }
            text if text.starts_with("<MasterKeyChanged>") => {}
            _ => item.as_mut().unwrap_or(&mut lines).push(line),
        }
    }
    assert!(
        item.is_none() && items.is_empty(),
        "an item out of its place"
    );
    lines
}

fn open(path: &Path) -> Session {
    Session::open(path, &MASTER.into()).unwrap()
}

#[test]
fn the_comparison_only_leaves_out_what_changes_by_itself() {
    let item = |key: &str, value: &str| {
        format!("<Item>\n<Key>{key}</Key>\n<Value>{value}</Value>\n</Item>\n")
    };
    let export = |items: &[String]| {
        let items = items.concat();
        comparable(&format!(
            "<Meta>\n<CustomData>\n{items}</CustomData>\n</Meta>"
        ))
    };
    let (now, later) = (
        item("_LAST_MODIFIED", "14:42:40"),
        item("_LAST_MODIFIED", "14:42:42"),
    );
    let (a, b) = (item("a", "1"), item("b", "2"));
    let before = export(&[now.clone(), a.clone(), b.clone()]);
    assert_eq!(before, export(&[b.clone(), later, a.clone()]));
    // A value changed, exchanged or lost is seen.
    assert_ne!(before, export(&[now.clone(), a.clone(), item("b", "3")]));
    assert_ne!(
        before,
        export(&[now.clone(), item("a", "2"), item("b", "1")])
    );
    assert_ne!(before, export(&[now, a]));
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
