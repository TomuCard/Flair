//! Nothing of the vault goes out of it: a whole session with made-up values,
//! the logs at their most talkative, then a look in everything Flair writes.

use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, Modifiers};

use flair_core::i18n::{I18n, Lang};
use flair_core::settings::Config;
use flair_platform::paths::Paths;
use flair_vault::{SecretText, Session, VaultError};

use super::super::tests::{ctrl, init, named, press, type_text};
use super::super::{Flair, Init, Message};
use super::{Failure, Msg, editor};
use crate::services::Services;

/// In every made-up value, and nowhere else in the tests.
const MARK: &str = "zqrepere";

/// Log lines with a made-up value, and how many were looked at.
#[derive(Default)]
struct Seen {
    leaks: Vec<String>,
    lines: usize,
}

fn seen() -> &'static Mutex<Seen> {
    static SEEN: OnceLock<Mutex<Seen>> = OnceLock::new();
    SEEN.get_or_init(Mutex::default)
}

/// Looks at the lines of every thread of the tests, without keeping them.
struct Watcher;

impl std::io::Write for Watcher {
    fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
        let mut seen = seen().lock().expect("seen");
        seen.lines += 1;
        let text = String::from_utf8_lossy(line);
        if text.to_lowercase().contains(MARK) {
            seen.leaks.push(text.into_owned());
        }
        Ok(line.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn secret(name: &str) -> String {
    format!("{MARK} {name}, 100% ça")
}

/// The interface with its real files, in a folder of its own.
fn start(root: &Path) -> Flair {
    let paths = Paths::rooted(root);
    std::fs::create_dir_all(&paths.config_dir).expect("folder");
    std::fs::create_dir_all(&paths.data_dir).expect("folder");
    let file = root.join(format!("{MARK}-dossier")).join("coffre.kdbx");
    let mut config = Config::default();
    config.files.enabled = false;
    config.calc.currency = false;
    config.vault.file = file.display().to_string();
    let config_path = paths.config_dir.join("config.toml");
    // Read again when a setting changes: no files to index, no network.
    let text = flair_core::settings::generate::default_config_text(Lang::Fr)
        .replace("enabled = true", "enabled = false")
        .replace("currency = true", "currency = false");
    let read = flair_core::settings::parse_config(&text).config;
    assert!(!read.files.enabled && !read.calc.currency);
    std::fs::write(&config_path, text).expect("config");
    let i18n = Arc::new(I18n::new(Lang::Fr));
    let sources = crate::sources::Sources::start(&paths, &config, &i18n, false);
    let provider = sources.providers(&i18n, &config);
    let init = Init {
        config,
        config_path,
        paths,
        provider,
        sources: Some(sources),
        ..init()
    };
    Flair::new(init, Services::none()).0
}

fn send(app: &mut Flair, message: Msg) {
    // Iced may log the messages.
    let shown = format!("{message:?}").to_lowercase();
    assert!(!shown.contains(MARK), "{shown}");
    let _ = app.update(Message::Vault(message));
}

/// Types in the fields of the screen of the master password, then `Enter`
/// until the work starts.
fn submit(app: &mut Flair, values: &[&str]) {
    for (i, value) in values.iter().enumerate() {
        send(app, Msg::Input(i, (*value).into()));
    }
    named(app, Named::Enter, Code::Enter);
    if values.len() > 1 {
        named(app, Named::Enter, Code::Enter);
    }
}

/// The answer of a thread.
fn eventually<T>(mut answer: impl FnMut() -> Option<T>) -> T {
    (0..500)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            answer()
        })
        .expect("never came")
}

/// Everything under `folder` but the vault, archives unpacked.
fn look_in(folder: &Path, found: &mut Vec<String>) -> usize {
    let mut count = 0;
    for entry in std::fs::read_dir(folder).expect("folder").flatten() {
        let path = entry.path();
        if path.to_string_lossy().ends_with("-dossier") {
            continue;
        }
        if path.is_dir() {
            count += look_in(&path, found);
            continue;
        }
        count += 1;
        let mut contents = vec![std::fs::read(&path).expect("file")];
        if let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(contents[0].clone())) {
            for i in 0..zip.len() {
                let mut data = Vec::new();
                let mut entry = zip.by_index(i).expect("entry");
                entry.read_to_end(&mut data).expect("data");
                contents.push(data);
            }
        }
        let leaked = |data: &Vec<u8>| String::from_utf8_lossy(data).to_lowercase().contains(MARK);
        if contents.iter().any(leaked) {
            found.push(path.display().to_string());
        }
    }
    count
}

#[test]
fn nothing_of_the_vault_is_written_elsewhere() {
    let watching = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(|| Watcher)
        .try_init();
    assert!(watching.is_ok(), "another test took the logs");
    let root = std::env::temp_dir().join(format!("flair-leaks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let master = secret("maître");
    let mut app = start(&root);
    let file = app.vault.vault.file();

    // Create the vault, close it, a wrong password, then the right one.
    type_text(&mut app, &format!("* {MARK}"));
    named(&mut app, Named::Enter, Code::Enter);
    submit(&mut app, &[&master, &master]);
    let open = |password: &str| Session::open(&file, &password.into());
    let session = eventually(|| open(&master).ok());
    send(&mut app, Msg::Opened((0, Ok(session))));
    assert!(app.vault.vault.is_open());
    let _ = app.run_command("vault_lock");
    type_text(&mut app, &format!("* {MARK}"));
    named(&mut app, Named::Enter, Code::Enter);
    submit(&mut app, &[&secret("faux")]);
    let wrong = open(&secret("faux")).map_err(Failure::from);
    let closings = app.vault.closings;
    send(&mut app, Msg::Opened((closings, wrong)));
    submit(&mut app, &[&master]);
    send(
        &mut app,
        Msg::Opened((closings, open(&master).map_err(Failure::from))),
    );
    let session = app.vault.vault.session().expect("open");

    // A new account, with a generated password then another.
    let _ = app.run_command("vault:new");
    for (row, value) in [
        (0, secret("nom")),
        (1, secret("identifiant")),
        (2, secret("mot de passe")),
        (3, format!("https://{MARK}.example/chemin")),
    ] {
        send(
            &mut app,
            Msg::Account(editor::Msg::Input(row, value.into())),
        );
    }
    let notes = iced::widget::text_editor::Action::Edit(iced::widget::text_editor::Edit::Paste(
        Arc::new(secret("notes")),
    ));
    send(
        &mut app,
        Msg::Account(editor::Msg::Notes(editor::Typed(notes))),
    );
    send(&mut app, Msg::Account(editor::Msg::Eye));
    press(
        &mut app,
        Key::Named(Named::Enter),
        Code::Enter,
        Modifiers::CTRL,
    );
    eventually(|| (session.accounts().len() == 1).then_some(()));
    app.vault.editor = None;

    // Find it, copy, show, copy its identifier, type it, delete it.
    for query in [format!("* {MARK}"), format!("*{}", secret("nom"))] {
        type_text(&mut app, &query);
        assert!(!app.results.is_empty(), "{query}");
    }
    ctrl(&mut app, "c", Code::KeyC);
    assert!(app.vault.copied[0].contains(MARK), "the values are used");
    let mut window = flair_platform::focus::ActiveWindow::default();
    window.title = secret("fenêtre");
    app.vault.window = Some(window);
    ctrl(&mut app, "v", Code::KeyV);
    let _ = app.update(Message::ShortcutKeyReleased);
    std::thread::sleep(std::time::Duration::from_millis(700));
    let _ = app.typing_done(Err(super::TypingError::WindowChanged));
    let _ = app.show();
    let item = app.vault.vault.session().map(|s| s.accounts()[0].clone());
    assert!(item.is_some_and(|a| a.name.contains(MARK)));
    type_text(&mut app, &format!("* {MARK}"));
    named(&mut app, Named::Enter, Code::Enter);
    let _ = app.show();
    type_text(&mut app, &format!("* {MARK}"));
    for _ in 0..2 {
        press(
            &mut app,
            Key::Named(Named::Delete),
            Code::Delete,
            Modifiers::CTRL,
        );
    }
    eventually(|| session.accounts().is_empty().then_some(()));

    // Another master password; a file that cannot be read; the commands.
    let _ = app.run_command("vault:master");
    let new = secret("nouveau maître");
    submit(&mut app, &[&master, &new, &new]);
    let changed = eventually(|| open(&new).ok());
    let closings = app.vault.closings;
    send(&mut app, Msg::Changed((closings, Ok(changed))));
    let _ = app.update(Message::InputChanged("> coffre".into()));
    assert!(
        app.results[0]
            .subtitle
            .as_deref()
            .is_some_and(|s| s.contains(MARK)),
        "the path is shown"
    );
    let missing: Failure = VaultError::Io(std::io::Error::other(secret("chemin"))).into();
    send(&mut app, Msg::Strengthened(Err(missing)));
    let elsewhere = toml::Value::String(file.with_file_name("autre.kdbx").display().to_string());
    let command = format!(
        "set:vault.file{}{elsewhere}",
        crate::commands::SET_SEPARATOR
    );
    let _ = app.run_command(&command);
    assert_ne!(app.vault.vault.file(), file, "another file");
    assert!(!app.vault.vault.is_open());

    // What is written next to it: exports, history, usage, settings.
    let layout = app.layout();
    let origin = flair_core::archive::Origin::current("0");
    for (name, settings_only) in [("tout.flair", false), ("réglages.flair", true)] {
        flair_core::archive::export(&layout, &root.join(name), settings_only, &origin)
            .expect("export");
    }
    // The setting itself holds the path: it is the one place where it goes.
    let config = std::fs::read_to_string(&app.config_path).expect("config");
    let holding: Vec<&str> = config
        .lines()
        .filter(|l| l.to_lowercase().contains(MARK))
        .collect();
    assert!(
        holding.len() == 1 && holding[0].starts_with("file = "),
        "{holding:?}"
    );
    std::fs::remove_file(&app.config_path).expect("config");
    drop(app);
    let mut found = Vec::new();
    assert!(look_in(&root, &mut found) >= 2);
    assert!(found.is_empty(), "{found:?}");

    let seen = seen().lock().expect("seen");
    assert!(seen.lines > 20, "the logs were watched");
    assert!(seen.leaks.is_empty(), "{:#?}", seen.leaks);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_secret_is_never_in_a_message() {
    let texts: SecretText = secret("x").as_str().into();
    for message in [
        Msg::Input(0, texts.clone()),
        Msg::Account(editor::Msg::Input(0, texts)),
    ] {
        assert!(!format!("{message:?}").contains(MARK));
    }
}
