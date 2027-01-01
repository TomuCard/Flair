use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use iced::keyboard::key::{Code, Named};
use iced::keyboard::{Key, Modifiers};

use flair_core::ProviderKind;
use flair_core::i18n::{I18n, Lang};
use flair_providers::Providers;
use flair_providers::vault::{Texts, VaultProvider};
use flair_vault::{Change, Draft, SecretText, Session};

use super::super::Undo;
use super::super::tests::{app, ctrl, named, press, type_text};
use super::super::{Flair, Message, Which};
use super::{Editor, Failure, Generator, Msg, editor};

const MASTER: &str = "correct horse battery staple";

/// The interface on an empty folder of its own.
pub struct Trial {
    pub app: Flair,
    folder: PathBuf,
}

impl Drop for Trial {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

impl Trial {
    /// No vault yet.
    pub fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("flair-ui-vault-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let mut app = app();
        app.vault.vault.set_file(&folder.join("flair.kdbx"));
        let texts = Texts::new(&I18n::new(Lang::Fr));
        app.provider = Arc::new(Providers::new(
            vec![Arc::new(VaultProvider::new(
                app.vault.vault.clone(),
                texts,
                false,
            ))],
            8,
            None,
        ));
        Self { app, folder }
    }

    /// A vault with three accounts, closed.
    pub fn with_vault() -> Self {
        let trial = Self::new();
        let session = Session::create_for_tests(&trial.app.vault.vault.file(), &MASTER.into())
            .expect("created");
        for (name, user, url, password) in [
            ("Banque", "tomu", "", "PASS-banque"),
            (
                "Google",
                "moi@gmail.com",
                "https://google.com",
                "PASS-google",
            ),
            ("Vide", "", "", ""),
        ] {
            let draft = Draft {
                name: name.into(),
                user: user.into(),
                url: url.into(),
                password: password.into(),
                ..Draft::default()
            };
            session.save(&Change::Add(draft)).expect("saved");
        }
        trial
    }

    /// The same, open.
    pub fn open() -> Self {
        let trial = Self::with_vault();
        let file = trial.app.vault.vault.file();
        let session = Session::open(&file, &MASTER.into()).expect("opened");
        trial.app.vault.vault.open(session);
        trial
    }

    pub fn titles(&self) -> Vec<&str> {
        self.app.results.iter().map(|r| r.title.as_str()).collect()
    }

    pub fn enter(&mut self) {
        named(&mut self.app, Named::Enter, Code::Enter);
    }

    fn fill(&mut self, index: usize, text: &str) {
        let _ = self
            .app
            .update(Message::Vault(Msg::Input(index, text.into())));
    }

    fn notes(&self) -> Vec<String> {
        let gate = self.app.vault.gate.as_deref().expect("gate");
        self.app.gate_lines_text(gate)
    }

    fn editor(&self) -> &Editor {
        self.app.vault.editor.as_deref().expect("editor")
    }

    fn page(&self) -> &Generator {
        self.app.vault.generator.as_deref().expect("page")
    }

    fn account(&mut self, message: editor::Msg) {
        let _ = self.app.update(Message::Vault(Msg::Account(message)));
    }

    /// Types in a field of the editor.
    fn edit(&mut self, row: usize, text: &str) {
        self.account(editor::Msg::Input(row, text.into()));
    }

    fn save(&mut self) {
        ctrl_named(self, Named::Enter, Code::Enter);
    }

    /// The change being written by a thread, and its answer.
    fn wait_for(&mut self, done: impl Fn(&Session) -> bool) {
        let session = self.app.vault.vault.session().expect("open");
        for _ in 0..200 {
            if done(&session) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never written");
    }

    /// What the vault holds under a name.
    fn saved(&self, name: &str) -> Option<Draft> {
        let session = self.app.vault.vault.session().expect("open");
        let id = session.accounts().iter().find(|a| a.name == name)?.id;
        session.draft(id)
    }

    fn says(&self, id: &str) -> bool {
        let text = self.app.i18n.t(id);
        self.notes().contains(&text)
    }
}

#[test]
fn a_closed_vault_asks_for_its_password_then_lists() {
    let mut t = Trial::with_vault();
    type_text(&mut t.app, "* google");
    assert_eq!(t.titles(), ["Coffre fermé"]);
    t.enter();
    assert!(t.app.vault.gate.is_some());
    // Empty: nothing to try.
    t.enter();
    assert!(!t.says("vault-opening"));
    t.fill(0, "wrong");
    t.enter();
    assert!(t.says("vault-opening"));
    // One attempt at a time: the field is ignored meanwhile.
    t.fill(0, "other");
    assert!(t.says("vault-opening"));
    let wrong = Msg::Opened((0, Err(Failure("vault-wrong-password"))));
    let _ = t.app.update(Message::Vault(wrong));
    assert!(t.says("vault-wrong-password"));
    assert!(!t.app.vault.vault.is_open());
    t.fill(0, MASTER);
    assert!(t.notes().is_empty(), "typing again clears the error");
    t.enter();
    let session = Session::open(&t.app.vault.vault.file(), &MASTER.into()).expect("opened");
    let _ = t.app.update(Message::Vault(Msg::Opened((0, Ok(session)))));
    assert!(t.app.vault.gate.is_none() && t.app.vault.vault.is_open());
    // Back on the same search.
    assert_eq!(t.app.input, "* google");
    type_text(&mut t.app, "* google");
    assert_eq!(t.titles(), ["Google"]);
}

#[test]
fn a_damaged_vault_offers_its_backups() {
    let mut t = Trial::with_vault();
    type_text(&mut t.app, "*");
    t.enter();
    t.fill(0, "x");
    let damaged = Msg::Opened((0, Err(Failure("vault-damaged"))));
    let _ = t.app.update(Message::Vault(damaged));
    assert!(t.says("vault-damaged"));
    assert!(t.notes()[1].contains(&t.app.i18n.t("vault-see-backups")));
}

#[test]
fn a_new_vault_is_confirmed_twice() {
    let mut t = Trial::new();
    type_text(&mut t.app, "*");
    assert_eq!(
        t.titles(),
        ["Créer un coffre", "Ouvrir un coffre KeePass existant"]
    );
    t.enter();
    t.fill(0, "too short");
    press(
        &mut t.app,
        Key::Named(Named::Enter),
        Code::Enter,
        Modifiers::CTRL,
    );
    assert_eq!(t.notes()[0], "12 caractères au moins");
    t.fill(0, MASTER);
    t.fill(1, "something else");
    t.enter();
    assert!(t.says("vault-mismatch"));
    t.fill(1, MASTER);
    t.enter();
    assert!(t.says("vault-create-warning"), "{:?}", t.notes());
    // Changing something asks again.
    t.fill(1, MASTER);
    assert!(!t.says("vault-create-warning"));
    t.enter();
    t.enter();
    assert!(t.says("vault-creating"));
    // Written by a thread.
    let file = t.app.vault.vault.file();
    let session = (0..200)
        .find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            Session::open(&file, &MASTER.into()).ok()
        })
        .expect("created");
    let _ = t.app.update(Message::Vault(Msg::Opened((0, Ok(session)))));
    type_text(&mut t.app, "*");
    assert_eq!(t.titles(), ["Ajouter un compte"]);
}

#[test]
fn a_short_password_is_warned_about_but_a_phrase_is_not() {
    let mut t = Trial::new();
    type_text(&mut t.app, "*");
    t.enter();
    t.fill(0, "fourteen chars");
    assert!(t.says("vault-short-warning"));
    t.fill(0, "twenty characters and");
    assert!(!t.says("vault-short-warning"));
    ctrl(&mut t.app, "g", Code::KeyG);
    let phrase = t.notes()[0].clone();
    assert_eq!(phrase.split('-').filter(|w| !w.is_empty()).count(), 6);
    let gate = t.app.vault.gate.as_deref().expect("gate");
    assert_eq!(gate.values_len(), [0, 0], "to be typed again");
    ctrl(&mut t.app, "g", Code::KeyG);
    assert_ne!(t.notes()[0], phrase);
}

#[test]
fn leaving_forgets_what_was_typed() {
    let mut t = Trial::with_vault();
    type_text(&mut t.app, "* google");
    t.enter();
    t.fill(0, "secret");
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(t.app.vault.gate.is_none());
    assert_eq!(t.app.input, "* google");
    t.app.config.keep_last_query = true;
    t.enter();
    let _ = t.app.hide();
    assert!(t.app.vault.gate.is_none());
    // Not shown again to whoever is there next.
    assert!(t.app.input.is_empty() && t.app.results.is_empty());
}

#[test]
fn enter_copies_the_password_and_hides() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    t.enter();
    assert_eq!(t.app.vault.copied, ["PASS-google"]);
    assert!(!t.app.visible);
}

#[test]
fn ctrl_c_copies_without_hiding() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "c", Code::KeyC);
    assert_eq!(t.app.vault.copied, ["PASS-google"]);
    assert!(t.app.visible);
    let flash = t.app.favorite_flash.clone().expect("said");
    assert!(flash.message.expect("text").contains("30 s"));
}

#[test]
fn the_identifier_is_copied_apart() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    let _ = t.app.activate(0, Which::Secondary);
    assert!(!t.app.visible && t.app.vault.copied.is_empty());
    let _ = t.app.show();
    // Neither an identifier nor a site: said, and nothing else is done.
    type_text(&mut t.app, "* vide");
    let _ = t.app.activate(0, Which::Secondary);
    assert!(t.app.visible);
    let _ = t.app.activate(0, Which::Raw);
    assert!(t.app.visible && t.app.vault.copied.is_empty());
}

#[test]
fn ctrl_f_and_tab_do_nothing_wrong() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* goo");
    ctrl(&mut t.app, "f", Code::KeyF);
    assert!(t.app.favorites.ids().is_empty());
    named(&mut t.app, Named::Tab, Code::Tab);
    assert_eq!(t.app.input, "* Google", "the prefix stays");
}

#[test]
fn without_the_setting_a_star_is_a_character() {
    let mut t = Trial::open();
    t.app.config.providers.vault = false;
    let query = t.app.query("* google");
    assert_eq!((query.filter, query.text.as_str()), (None, "* google"));
}

#[test]
fn a_change_made_elsewhere_is_read_once_per_show() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* github");
    assert_eq!(t.titles(), ["Ajouter un compte « github »"]);
    let file = t.app.vault.vault.file();
    let other = Session::open(&file, &MASTER.into()).expect("opened");
    let draft = Draft {
        name: "GitHub".into(),
        ..Draft::default()
    };
    other.save(&Change::Add(draft)).expect("saved");
    let session = t.app.vault.vault.session().expect("open");
    assert!(session.changed_elsewhere());
    let _ = t.app.hide();
    let _ = t.app.show();
    // The search starts the reading.
    type_text(&mut t.app, "* github");
    for _ in 0..200 {
        if !session.changed_elsewhere() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let _ = t.app.update(Message::Vault(Msg::Reread(Ok(true))));
    type_text(&mut t.app, "* github");
    assert_eq!(t.titles(), ["GitHub"]);
    assert!(
        t.app
            .results
            .iter()
            .all(|r| r.provider == ProviderKind::Vault)
    );
}

#[test]
fn messages_never_show_a_secret() {
    let message = Message::Vault(Msg::Input(0, SecretText::from("MARKER-secret")));
    assert!(!format!("{message:?}").contains("MARKER"));
    let t = Trial::open();
    let session = t.app.vault.vault.session().expect("open");
    let message = format!("{:?}", Message::Vault(Msg::Opened((0, Ok(session)))));
    assert!(!message.contains("Google") && !message.contains("kdbx"));
}

fn ctrl_named(t: &mut Trial, key: Named, code: Code) {
    press(&mut t.app, Key::Named(key), code, Modifiers::CTRL);
}

fn ctrl_shift(t: &mut Trial, key: &str, code: Code) {
    let modifiers = Modifiers::CTRL | Modifiers::SHIFT;
    press(&mut t.app, Key::Character(key.into()), code, modifiers);
}

const NAME: usize = 0;
const USER: usize = 1;
const PASSWORD: usize = 2;
const SEQUENCE: usize = 4;

#[test]
fn ctrl_e_edits_and_saves_once_written() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "e", Code::KeyE);
    assert_eq!(t.editor().draft_now().password.expose(), "PASS-google");
    assert!(!t.editor().is_shown() && !t.editor().is_new());
    assert_eq!(t.editor().row(), NAME);
    t.edit(USER, "  autre@gmail.com ");
    t.edit(PASSWORD, "PASS-new");
    t.save();
    // Still there until the file is written and read again.
    assert!(t.editor().is_saving());
    t.edit(NAME, "ignored");
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(t.editor().is_saving());
    t.wait_for(|s| s.accounts().iter().any(|a| a.user == "autre@gmail.com"));
    let saved = t.saved("Google").expect("kept");
    assert_eq!(saved.password.expose(), "PASS-new");
    let id = t.app.vault.vault.session().expect("open").accounts()[1].id;
    let done = flair_vault::Saved { id, undo: None };
    t.account(editor::Msg::Saved(Ok(done)));
    assert!(t.app.vault.editor.is_none());
    assert_eq!(t.app.input, "* google");
}

#[test]
fn a_failed_save_keeps_the_draft() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "e", Code::KeyE);
    t.edit(NAME, " ");
    t.save();
    assert_eq!(t.editor().footer(), Some("Donnez un nom au compte"));
    assert_eq!(t.editor().row(), NAME);
    t.edit(NAME, "Google perso");
    t.save();
    assert!(t.editor().is_saving());
    t.account(editor::Msg::Saved(Err(Failure("vault-busy"))));
    assert!(!t.editor().is_saving());
    let busy = t.app.i18n.t("vault-busy");
    assert_eq!(t.editor().footer(), Some(busy.as_str()));
    assert_eq!(t.editor().draft_now().name, "Google perso");
}

#[test]
fn the_password_is_hidden_again_each_time() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "e", Code::KeyE);
    ctrl(&mut t.app, "r", Code::KeyR);
    assert!(t.editor().is_shown());
    t.edit(PASSWORD, "PASS-draft");
    let _ = t.app.hide();
    let _ = t.app.show();
    // The draft is still there, hidden.
    assert!(!t.editor().is_shown());
    assert_eq!(t.editor().draft_now().password.expose(), "PASS-draft");
    ctrl_shift(&mut t, "c", Code::KeyC);
    assert_eq!(t.app.vault.copied, ["PASS-draft"]);
    assert!(t.editor().footer().expect("said").contains("30 s"));
    // Changed: Escape asks once more.
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(t.app.vault.editor.is_some());
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(t.app.vault.editor.is_none());
    assert_eq!(
        t.saved("Google").expect("kept").password.expose(),
        "PASS-google"
    );
}

#[test]
fn a_copy_of_an_account_has_no_password() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "d", Code::KeyD);
    let draft = t.editor().draft_now();
    assert!(t.editor().is_new() && draft.password.is_empty());
    assert_eq!(
        (draft.name.as_str(), draft.user.as_str(), draft.url.as_str()),
        ("Google (copie)", "moi@gmail.com", "https://google.com")
    );
    assert_eq!(t.editor().row(), PASSWORD);
}

#[test]
fn a_new_account_is_named_after_the_search() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* GitHub");
    t.enter();
    assert!(t.editor().is_new());
    assert_eq!(t.editor().draft_now().name, "GitHub");
    assert_eq!(t.editor().row(), USER);
    // Nothing typed yet: nothing to lose.
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(t.app.vault.editor.is_none());
    type_text(&mut t.app, "* GitHub");
    t.enter();
    t.edit(PASSWORD, "PASS-hub");
    t.save();
    t.wait_for(|s| s.accounts().iter().any(|a| a.name == "GitHub"));
    assert_eq!(
        t.saved("GitHub").expect("saved").password.expose(),
        "PASS-hub"
    );
}

#[test]
fn enter_without_a_password_goes_to_its_field() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* vide");
    t.enter();
    assert!(!t.editor().is_new() && t.app.visible);
    assert_eq!(t.editor().row(), PASSWORD);
}

#[test]
fn the_sequence_goes_round_and_keeps_an_unknown_one() {
    use flair_vault::Sequence;
    let mut t = Trial::open();
    let session = t.app.vault.vault.session().expect("open");
    let other = Sequence::Other("{PASSWORD}{F5}".into());
    let draft = Draft {
        name: "Vieux".into(),
        password: "x".into(),
        sequence: other.clone(),
        ..Draft::default()
    };
    session.save(&Change::Add(draft)).expect("saved");
    type_text(&mut t.app, "* vieux");
    ctrl(&mut t.app, "e", Code::KeyE);
    for _ in 0..SEQUENCE {
        named(&mut t.app, Named::Tab, Code::Tab);
    }
    assert_eq!(t.editor().row(), SEQUENCE);
    let mut seen = Vec::new();
    for _ in 0..4 {
        named(&mut t.app, Named::ArrowRight, Code::ArrowRight);
        seen.push(t.editor().draft_now().sequence);
    }
    assert_eq!(
        seen,
        [
            Sequence::Default,
            Sequence::TwoPages,
            Sequence::PasswordOnly,
            other
        ]
    );
    named(&mut t.app, Named::ArrowLeft, Code::ArrowLeft);
    assert_eq!(t.editor().draft_now().sequence, Sequence::PasswordOnly);
}

/// Cut, the row would say « puis mot de passe » without its « copié ».
#[test]
fn what_ctrl_v_types_is_said_whole() {
    use super::super::fit::width;
    use super::super::view::INTER;
    use crate::design;
    let arrows = width("← →", INTER, design::HINT_SIZE);
    let room = design::WINDOW_WIDTH
        - 2.0 * (design::BORDER_WIDTH + design::LIST_PADDING + design::ROW_PADDING)
        - design::ARGS_LABEL_WIDTH
        - 2.0 * design::ROW_GAP
        - arrows;
    for lang in [Lang::Fr, Lang::En] {
        let i18n = I18n::new(lang);
        for id in [
            "vault-sequence-default",
            "vault-sequence-two-pages",
            "vault-sequence-password",
        ] {
            let text = width(&i18n.t(id), INTER, design::TITLE_SIZE);
            assert!(text <= room, "{lang:?} {id}: {text} > {room}");
        }
    }
}

#[test]
fn copying_the_notes_is_protected_too() {
    use iced::widget::text_editor::{Action, Edit};
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "e", Code::KeyE);
    let paste = Action::Edit(Edit::Paste(Arc::new("code 1234".to_owned())));
    t.account(editor::Msg::Notes(editor::Typed(paste)));
    t.account(editor::Msg::Notes(editor::Typed(Action::SelectAll)));
    t.account(editor::Msg::CopyNotes(false));
    assert_eq!(t.app.vault.copied, ["code 1234"]);
    assert_eq!(t.editor().draft_now().notes.expose(), "code 1234");
    t.account(editor::Msg::CopyNotes(true));
    assert!(t.editor().draft_now().notes.is_empty());
}

#[test]
fn deleting_asks_twice_and_undo_restores() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl_named(&mut t, Named::Delete, Code::Delete);
    assert!(
        t.app.results[0]
            .subtitle
            .as_deref()
            .is_some_and(|s| s.contains("à nouveau"))
    );
    assert!(t.saved("Google").is_some());
    ctrl_named(&mut t, Named::Delete, Code::Delete);
    t.wait_for(|s| s.accounts().iter().all(|a| a.name != "Google"));
    // The answer of the thread is dropped by the tests: the same again.
    let session = t.app.vault.vault.session().expect("open");
    let id = session.accounts()[0].id;
    let saved = session.save(&Change::Recycle(id)).expect("recycled");
    t.account(editor::Msg::Recycled(Ok(saved)));
    let Some(Undo::Vault(change)) = t.app.undo.last().cloned() else {
        panic!("nothing to undo");
    };
    let _ = t.app.restore_account(*change);
    t.wait_for(|s| s.accounts().iter().any(|a| a.name == "Banque"));
    let done = flair_vault::Saved { id, undo: None };
    t.account(editor::Msg::Restored(Ok(done)));
    assert_eq!(t.app.screen_rows[0].title, "Compte restauré");
}

#[test]
fn the_generator_fills_the_password_of_the_account() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "e", Code::KeyE);
    ctrl(&mut t.app, "g", Code::KeyG);
    let first = t.page().result().to_owned();
    assert_eq!(first.chars().count(), 24);
    ctrl(&mut t.app, "g", Code::KeyG);
    assert_ne!(t.page().result(), first);
    // Back without using it.
    named(&mut t.app, Named::Escape, Code::Escape);
    assert_eq!(t.editor().draft_now().password.expose(), "PASS-google");
    ctrl(&mut t.app, "g", Code::KeyG);
    let chosen = t.page().result().to_owned();
    t.enter();
    assert!(t.app.vault.generator.is_none());
    assert_eq!(t.editor().draft_now().password.expose(), chosen);
    assert!(!t.editor().is_shown());
}

#[test]
fn the_page_erases_its_result_when_flair_hides() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    ctrl(&mut t.app, "e", Code::KeyE);
    ctrl(&mut t.app, "g", Code::KeyG);
    let first = t.page().result().to_owned();
    let _ = t.app.hide();
    assert!(t.page().result().is_empty());
    let _ = t.app.show();
    assert!(!t.page().result().is_empty() && t.page().result() != first);
}

#[test]
fn the_keys_change_the_settings_of_the_page() {
    use flair_core::settings::config::{GeneratorMode, Separator};
    let mut t = Trial::new();
    let _ = t.app.open_generator(true);
    let key = |t: &mut Trial, name: Named, code: Code| named(&mut t.app, name, code);
    // The length first.
    key(&mut t, Named::ArrowRight, Code::ArrowRight);
    assert_eq!(t.page().result().chars().count(), 25);
    press(
        &mut t.app,
        Key::Named(Named::ArrowLeft),
        Code::ArrowLeft,
        Modifiers::SHIFT,
    );
    assert_eq!(t.page().result().chars().count(), 20);
    // Without symbols.
    key(&mut t, Named::ArrowDown, Code::ArrowDown);
    let before = t.page().result().to_owned();
    key(&mut t, Named::Space, Code::Space);
    assert!(!t.page().config().symbols);
    assert_ne!(t.page().result(), before);
    assert!(t.page().result().bytes().all(|b| b.is_ascii_alphanumeric()));
    // The words.
    key(&mut t, Named::ArrowUp, Code::ArrowUp);
    key(&mut t, Named::ArrowUp, Code::ArrowUp);
    assert_eq!(t.page().active(), 0);
    key(&mut t, Named::ArrowRight, Code::ArrowRight);
    assert_eq!(t.page().config().mode, GeneratorMode::Words);
    key(&mut t, Named::ArrowDown, Code::ArrowDown);
    key(&mut t, Named::ArrowDown, Code::ArrowDown);
    key(&mut t, Named::ArrowRight, Code::ArrowRight);
    assert_eq!(t.page().config().separator, Separator::Dot);
    assert_eq!(t.page().result().split('.').count(), 6);
    // `Tab` goes round.
    for _ in 0..3 {
        key(&mut t, Named::Tab, Code::Tab);
    }
    assert_eq!(t.page().active(), 0);
}

#[test]
fn the_settings_of_the_page_are_written_when_leaving() {
    let mut t = Trial::new();
    t.app.config_path = t.folder.join("config.toml");
    std::fs::write(&t.app.config_path, "# à moi\nlanguage = \"fr\"\n").expect("written");
    let _ = t.app.open_generator(true);
    named(&mut t.app, Named::ArrowRight, Code::ArrowRight);
    let read = |t: &Trial| std::fs::read_to_string(&t.app.config_path).expect("read");
    assert!(!read(&t).contains("generator"), "not before leaving");
    let result = t.page().result().to_owned();
    named(&mut t.app, Named::Escape, Code::Escape);
    let text = read(&t);
    assert!(
        text.contains("# à moi") && text.contains("length = 25"),
        "{text}"
    );
    assert!(
        !text.contains(&result) && !text.contains("symbols"),
        "{text}"
    );
    let _ = t.app.open_generator(true);
    assert_eq!(t.page().config().length, 25);
}

#[test]
fn the_page_alone_copies_or_makes_an_account() {
    let mut t = Trial::open();
    let _ = t.app.open_generator(true);
    ctrl(&mut t.app, "c", Code::KeyC);
    assert!(t.page().message().expect("said").contains("30 s"));
    let result = t.page().result().to_owned();
    t.enter();
    assert_eq!(t.app.vault.copied, [result.clone(), result]);
    assert!(!t.app.visible && t.app.vault.generator.is_none());
    let _ = t.app.show();
    let _ = t.app.open_generator(true);
    let result = t.page().result().to_owned();
    ctrl_named(&mut t, Named::Enter, Code::Enter);
    assert!(t.editor().is_new() && t.app.vault.generator.is_none());
    assert_eq!(t.editor().draft_now().password.expose(), result);
}

#[test]
fn a_generated_password_waits_for_the_vault_to_open() {
    let mut t = Trial::with_vault();
    let _ = t.app.open_generator(true);
    let result = t.page().result().to_owned();
    ctrl_named(&mut t, Named::Enter, Code::Enter);
    assert!(t.app.vault.gate.is_some());
    let session = Session::open(&t.app.vault.vault.file(), &MASTER.into()).expect("opened");
    let _ = t.app.update(Message::Vault(Msg::Opened((0, Ok(session)))));
    assert_eq!(t.editor().draft_now().password.expose(), result);
}

/// A window of an application, used before Flair.
fn browser(title: &str) -> flair_platform::focus::ActiveWindow {
    let mut window = flair_platform::focus::ActiveWindow::default();
    window.title = title.into();
    window.fallback_name = "Navigateur".into();
    window
}

fn ctrl_v(t: &mut Trial, shift: bool) {
    let modifiers = if shift {
        Modifiers::CTRL | Modifiers::SHIFT
    } else {
        Modifiers::CTRL
    };
    press(
        &mut t.app,
        Key::Character("v".into()),
        Code::KeyV,
        modifiers,
    );
}

fn flashed(t: &Trial) -> Option<String> {
    t.app.favorite_flash.as_ref()?.message.clone()
}

#[test]
fn ctrl_v_types_once_v_is_released() {
    let mut t = Trial::open();
    t.app.vault.window = Some(browser("Connexion"));
    type_text(&mut t.app, "* google");
    ctrl_v(&mut t, false);
    // Held: it repeats, and nothing starts.
    ctrl_v(&mut t, false);
    assert!(t.app.visible && t.app.running.is_none() && t.app.vault.typing.is_some());
    let _ = t.app.update(Message::ShortcutKeyReleased);
    assert!(!t.app.visible && t.app.running.is_some());
    assert!(t.app.vault.copied.is_empty(), "not through the clipboard");
    // The end: another one can start.
    let _ = t
        .app
        .update(Message::External(crate::external::External::Typed(Ok(()))));
    assert!(t.app.running.is_none());
}

#[test]
fn ctrl_v_says_why_it_does_not_type() {
    let mut t = Trial::open();
    let text = |t: &Trial, id: &str| Some(t.app.i18n.t(id));
    type_text(&mut t.app, "* google");
    // The desktop, or nothing.
    ctrl_v(&mut t, false);
    assert_eq!(flashed(&t), text(&t, "vault-type-nowhere"));
    let mut desktop = browser("Program Manager");
    desktop.is_shell = true;
    t.app.vault.window = Some(desktop);
    ctrl_v(&mut t, false);
    assert_eq!(flashed(&t), text(&t, "vault-type-nowhere"));
    let mut admin = browser("Admin");
    admin.elevated = true;
    t.app.vault.window = Some(admin);
    ctrl_v(&mut t, true);
    assert_eq!(flashed(&t), text(&t, "vault-type-elevated"));
    t.app.vault.window = Some(browser("Connexion"));
    t.app.running = Some(super::super::macro_run::Running::for_tests("m"));
    ctrl_v(&mut t, false);
    assert_eq!(flashed(&t), text(&t, "vault-type-busy"));
    t.app.running = None;
    type_text(&mut t.app, "* vide");
    ctrl_v(&mut t, false);
    assert_eq!(flashed(&t), text(&t, "vault-type-no-password"));
    assert!(t.app.vault.typing.is_none() && t.app.visible);
}

#[test]
fn an_unknown_sequence_types_nothing() {
    let mut t = Trial::open();
    t.app.vault.window = Some(browser("Connexion"));
    let session = t.app.vault.vault.session().expect("open");
    let draft = Draft {
        name: "Vieux".into(),
        password: "x".into(),
        sequence: flair_vault::Sequence::Other("{PASSWORD}{F5}".into()),
        ..Draft::default()
    };
    session.save(&Change::Add(draft)).expect("saved");
    type_text(&mut t.app, "* vieux");
    ctrl_v(&mut t, false);
    assert_eq!(flashed(&t), Some("Séquence non prise en charge".into()));
    // The password alone does not follow it.
    ctrl_v(&mut t, true);
    assert!(t.app.vault.typing.is_some());
}

/// The next page may not come: the password is copied, never typed in the
/// identifier field.
#[test]
fn sign_in_on_two_pages_copies_the_password_once_the_identifier_is_typed() {
    let mut t = Trial::open();
    t.app.vault.window = Some(browser("Connexion"));
    let session = t.app.vault.vault.session().expect("open");
    let draft = Draft {
        name: "Deux pages".into(),
        user: "moi".into(),
        password: "secret-deux".into(),
        sequence: flair_vault::Sequence::TwoPages,
        ..Draft::default()
    };
    session.save(&Change::Add(draft)).expect("saved");
    let typed = |t: &mut Trial, result| {
        t.app.vault.window = Some(browser("Connexion"));
        type_text(&mut t.app, "* deux");
        ctrl_v(t, false);
        let _ = t.app.update(Message::ShortcutKeyReleased);
        assert!(t.app.vault.copied.is_empty(), "not before the end");
        let done = crate::external::External::Typed(result);
        let _ = t.app.update(Message::External(done));
    };
    // Cut short: nothing copied.
    typed(&mut t, Err(super::TypingError::WindowChanged));
    assert!(t.app.vault.copied.is_empty());
    t.app.waiting.notice = None;
    typed(&mut t, Ok(()));
    assert_eq!(t.app.vault.copied, ["secret-deux"]);
    // Sent, and not kept: it would be wrong once the clipboard is cleared.
    assert!(t.app.waiting.notice.is_none());
    // The password alone is still typed.
    t.app.vault.copied.clear();
    t.app.vault.window = Some(browser("Connexion"));
    type_text(&mut t.app, "* deux");
    ctrl_v(&mut t, true);
    assert!(t.app.vault.typing.is_some());
    let _ = t.app.update(Message::ShortcutKeyReleased);
    let done = crate::external::External::Typed(Ok(()));
    let _ = t.app.update(Message::External(done));
    assert!(t.app.vault.copied.is_empty());
}

#[test]
fn the_row_says_where_it_types() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* google");
    let item = t.app.results[0].clone();
    assert_eq!(t.app.typing_hint(&item), None);
    t.app.vault.window = Some(browser("Connexion"));
    let hint = t.app.typing_hint(&item).expect("hint");
    assert!(
        hint.starts_with('V') && hint.contains("Connexion"),
        "{hint}"
    );
    t.app.vault.window = Some(browser(""));
    assert!(
        t.app
            .typing_hint(&item)
            .expect("hint")
            .contains("Navigateur")
    );
    let _ = t.app.hide();
    assert!(t.app.vault.window.is_none(), "the title is not kept");
}

#[test]
fn another_key_or_hiding_cancels_the_typing() {
    let mut t = Trial::open();
    t.app.vault.window = Some(browser("Connexion"));
    type_text(&mut t.app, "* google");
    ctrl_v(&mut t, false);
    named(&mut t.app, Named::ArrowDown, Code::ArrowDown);
    assert!(t.app.vault.typing.is_none());
    ctrl_v(&mut t, false);
    let _ = t.app.hide();
    let _ = t.app.update(Message::ShortcutKeyReleased);
    assert!(t.app.running.is_none());
}

#[test]
fn only_an_account_takes_ctrl_v() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* nouveau");
    assert!(!t.app.account_selected());
    type_text(&mut t.app, "* google");
    assert!(t.app.account_selected());
}

#[test]
fn a_typing_cut_short_is_said_without_a_name() {
    use super::TypingError;
    let mut t = Trial::open();
    let end = |t: &mut Trial, error| {
        let done = crate::external::External::Typed(Err(error));
        let _ = t.app.update(Message::External(done));
    };
    end(&mut t, TypingError::WindowChanged);
    let title = &t.app.info_rows[0].title;
    assert_eq!(title, "Saisie arrêtée : la fenêtre a changé");
    // The stop key: the user just pressed it.
    let stopped = flair_providers::macros::runtime::StopCause::StopKey;
    t.app.info_rows.clear();
    end(&mut t, TypingError::Stopped(stopped));
    assert!(t.app.info_rows.is_empty());
}

/// Runs a command as the rows of `> coffre` do.
fn run(t: &mut Trial, command: &str) {
    let _ = t.app.run_command(command);
}

fn screen(t: &Trial) -> Vec<String> {
    t.app.screen_rows.iter().map(|r| r.title.clone()).collect()
}

#[test]
fn closing_leaves_nothing_of_the_vault() {
    let mut t = Trial::open();
    type_text(&mut t.app, "* ban");
    let account = t.app.results[0].clone();
    // An account deleted, that `> undo` could bring back.
    let session = t.app.vault.vault.session().expect("open");
    let id = account.id.trim_start_matches("vault:").parse().expect("id");
    let saved = session.save(&Change::Recycle(id)).map_err(Failure::from);
    t.account(editor::Msg::Recycled(saved));
    assert!(matches!(t.app.undo.last(), Some(Undo::Vault(_))));
    type_text(&mut t.app, "* goo");
    ctrl(&mut t.app, "e", Code::KeyE);
    t.edit(PASSWORD, "MARKER-draft");
    assert!(t.app.vault.editor.is_some());

    run(&mut t, "vault_lock");
    assert!(!t.app.vault.vault.is_open());
    assert!(t.app.vault.editor.is_none() && t.app.vault.generator.is_none());
    assert!(t.app.vault.gate.is_none() && t.app.vault.typing.is_none());
    assert!(t.app.results.is_empty());
    assert!(!t.app.undo.iter().any(|u| matches!(u, Undo::Vault(_))));
    assert_eq!(screen(&t), [t.app.i18n.t("vault-closed-now")]);
    // The search asks for the password again.
    type_text(&mut t.app, "* goo");
    assert_eq!(t.titles(), [t.app.i18n.t("vault-closed")]);
}

#[test]
fn closing_leaves_the_generator_opened_alone() {
    let mut t = Trial::open();
    run(&mut t, "vault:generate");
    assert!(t.page().alone());
    t.app.close_vault();
    assert!(t.app.vault.generator.is_some());
}

#[test]
fn a_vault_closed_while_it_opens_stays_closed() {
    let mut t = Trial::with_vault();
    let session = Session::open(&t.app.vault.vault.file(), &MASTER.into()).expect("opened");
    t.app.close_vault();
    let _ = t.app.update(Message::Vault(Msg::Opened((0, Ok(session)))));
    assert!(!t.app.vault.vault.is_open());
}

#[test]
fn nothing_is_watched_unless_asked_and_open() {
    let mut t = Trial::open();
    t.app.guard_vault();
    assert_eq!(t.app.vault.guard.watching(), (false, false));
    t.app.config.vault.lock_after = 5;
    t.app.guard_vault();
    assert_eq!(t.app.vault.guard.watching(), (true, false));
    t.app.close_vault();
    assert_eq!(t.app.vault.guard.watching(), (false, false));
    t.app.guard_vault();
    assert_eq!(t.app.vault.guard.watching(), (false, false));
}

#[test]
fn the_vault_closes_when_it_was_not_used() {
    let ago = |minutes: u64| {
        std::time::SystemTime::now() - std::time::Duration::from_secs(minutes * 60 + 1)
    };
    let mut t = Trial::open();
    // Without the setting, never.
    t.app.vault.guard.set_used(ago(600));
    let _ = t.app.vault_idle();
    assert!(t.app.vault.vault.is_open());

    t.app.config.vault.lock_after = 5;
    t.app.vault.guard.set_used(ago(3));
    let _ = t.app.vault_idle();
    assert!(t.app.vault.vault.is_open(), "used three minutes ago");
    assert_eq!(t.app.vault.guard.watching(), (true, false), "asked later");
    // A search counts as a use.
    t.app.vault.guard.set_used(ago(5));
    type_text(&mut t.app, "* goo");
    let _ = t.app.vault_idle();
    assert!(t.app.vault.vault.is_open());

    t.app.vault.guard.set_used(ago(5));
    let _ = t.app.vault_idle();
    assert!(!t.app.vault.vault.is_open());
}

#[test]
fn a_late_timer_does_not_leave_the_vault_open() {
    let mut t = Trial::open();
    t.app.config.vault.lock_after = 5;
    let _ = t.app.hide();
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    t.app.vault.guard.set_used(long_ago);
    let _ = t.app.show();
    assert!(!t.app.vault.vault.is_open());
}

#[test]
fn leaving_the_session_closes_it_only_with_the_setting() {
    let mut t = Trial::open();
    let _ = t.app.session_left();
    assert!(t.app.vault.vault.is_open());
    t.app.config.vault.lock_with_session = true;
    let _ = t.app.session_left();
    assert!(!t.app.vault.vault.is_open());
}

#[test]
fn the_captures_lose_flair_while_a_secret_shows() {
    let hidden = |t: &Trial| t.app.vault.guard.hidden;
    let mut t = Trial::open();
    type_text(&mut t.app, "* goo");
    ctrl(&mut t.app, "e", Code::KeyE);
    assert!(!hidden(&t), "the password is masked");
    t.account(editor::Msg::Eye);
    assert!(hidden(&t));
    t.account(editor::Msg::Eye);
    assert!(!hidden(&t));
    ctrl(&mut t.app, "g", Code::KeyG);
    assert!(hidden(&t), "the generator shows its result");
    named(&mut t.app, Named::Escape, Code::Escape);
    assert!(!hidden(&t));

    // The phrase of a new vault too.
    let mut t = Trial::new();
    type_text(&mut t.app, "*");
    t.enter();
    assert!(!hidden(&t));
    ctrl(&mut t.app, "g", Code::KeyG);
    assert!(hidden(&t));
    let _ = t.app.update(Message::CloseRequested);
    assert!(hidden(&t), "nothing changes on a hidden window");
    let _ = t
        .app
        .update(Message::External(crate::external::External::Show));
    assert!(!hidden(&t), "back in the captures once shown");
}

/// The gate's answer comes from a thread: redone here, the same way.
#[test]
fn changing_the_master_password_asks_for_the_old_one_then_about_the_copies() {
    const NEW: &str = "another horse battery staple";
    for open in [true, false] {
        let mut t = if open {
            Trial::open()
        } else {
            Trial::with_vault()
        };
        run(&mut t, "vault:master");
        assert_eq!(
            t.app.vault.gate.as_deref().map(|g| g.values_len().len()),
            Some(3)
        );
        t.fill(0, MASTER);
        t.fill(1, NEW);
        t.fill(2, "something else, longer");
        t.enter();
        assert!(t.says("vault-mismatch"));
        t.fill(2, NEW);
        t.enter();
        assert!(t.says("vault-change-confirm"));
        t.enter();
        assert!(t.says("vault-changing"));
        let file = t.app.vault.vault.file();
        let session = (0..200)
            .find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(20));
                Session::open(&file, &NEW.into()).ok()
            })
            .expect("never changed");
        let _ = t.app.update(Message::Vault(Msg::Changed((0, Ok(session)))));
        assert!(t.app.vault.vault.is_open());
        assert!(t.app.vault.vault.has_old_copies());
        let copies = file.with_file_name(flair_vault::BACKUPS_DIR);
        assert!(std::fs::read_dir(&copies).expect("copies").count() > 0);
        assert_eq!(
            screen(&t)[..2],
            [
                t.app.i18n.t("vault-changed"),
                t.app.i18n.t("vault-copies-delete")
            ]
        );

        // Removed after a second `Enter` only.
        named(&mut t.app, Named::ArrowDown, Code::ArrowDown);
        t.enter();
        assert!(std::fs::read_dir(&copies).expect("copies").count() > 0);
        assert_eq!(
            t.app.pending_confirm.as_deref(),
            Some("cmd:vault:delete-copies")
        );
        t.enter();
        for _ in 0..200 {
            if std::fs::read_dir(&copies).map_or(0, Iterator::count) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(std::fs::read_dir(&copies).map_or(0, Iterator::count), 0);
        let _ = t.app.update(Message::Vault(Msg::CopiesDeleted(0)));
        assert!(!t.app.vault.vault.has_old_copies());
        assert!(Session::open(&file, &MASTER.into()).is_err());
    }
}

#[test]
fn a_wrong_current_password_goes_back_to_its_field() {
    let mut t = Trial::open();
    run(&mut t, "vault:master");
    t.fill(0, "not the right one");
    t.fill(1, "another horse battery staple");
    t.fill(2, "another horse battery staple");
    t.enter();
    t.enter();
    let wrong = Err(Failure("vault-wrong-password"));
    let _ = t.app.update(Message::Vault(Msg::Changed((0, wrong))));
    assert!(t.says("vault-wrong-password"));
    assert_eq!(
        t.app.vault.gate.as_deref().map(super::Gate::focused_index),
        Some(0)
    );
    assert!(t.app.vault.vault.is_open());
}

#[test]
fn a_new_account_from_the_commands_opens_the_vault_first() {
    let mut t = Trial::with_vault();
    run(&mut t, "vault:new");
    assert!(t.app.vault.gate.is_some());
    let session = Session::open(&t.app.vault.vault.file(), &MASTER.into()).expect("opened");
    let _ = t.app.update(Message::Vault(Msg::Opened((0, Ok(session)))));
    assert!(t.app.vault.editor.is_some());
}
