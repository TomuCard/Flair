//! Development captures (`--dev-editor vault:…`): the screens of the vault
//! on made-up accounts, in a vault of their own.

use std::path::PathBuf;

use iced::Task;
use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{Key, Modifiers};

use flair_vault::{Change, Draft, SecretText, Session};

use super::super::{Flair, Message};
use super::{editor, gate, generator};

impl Flair {
    /// `unlock`, `create`, `change`, `generator`, `words`, `new`, `edit` or `list`,
    /// then `+eye`, `+tab`, `+down`, `+right`, `+copy`.
    pub(in crate::ui) fn dev_vault<'a>(
        &mut self,
        screen: &str,
        parts: impl Iterator<Item = &'a str>,
    ) -> Task<Message> {
        let mut task = match screen {
            "unlock" => self.open_gate(gate::Kind::Unlock),
            "create" => self.open_gate(gate::Kind::Create),
            "change" => self.open_gate(gate::Kind::Change),
            "generator" => self.open_generator(true),
            "words" => {
                let open = self.open_generator(true);
                let words =
                    generator::Setting::Mode(flair_core::settings::config::GeneratorMode::Words);
                Task::batch([open, self.on_generator(generator::Msg::Set(words))])
            }
            "new" | "edit" | "list" => match demo() {
                Ok(session) => {
                    self.vault.vault.set_file(session.path());
                    self.vault.vault.open(session);
                    let results = self
                        .provider
                        .query(&self.query("*"), &flair_core::CancellationToken::new());
                    // After « Add an account ».
                    let first = results.get(1).cloned();
                    let list = self.search("*".into());
                    match (screen, first) {
                        ("new", _) => self.new_account("GitHub".into(), SecretText::default()),
                        ("edit", Some(item)) => self.edit_account(&item, false),
                        _ => list,
                    }
                }
                Err(e) => {
                    tracing::error!("no vault to show: {e}");
                    Task::none()
                }
            },
            _ => Task::none(),
        };
        for part in parts {
            let next = match part {
                "eye" => self.on_account(editor::Msg::Eye),
                "copy" => self.on_generator(generator::Msg::Copy),
                "tab" => self.dev_key(Named::Tab, Code::Tab),
                "down" => self.dev_key(Named::ArrowDown, Code::ArrowDown),
                "right" => self.dev_key(Named::ArrowRight, Code::ArrowRight),
                _ => Task::none(),
            };
            task = Task::batch([task, next]);
        }
        task
    }

    fn dev_key(&mut self, key: Named, code: Code) -> Task<Message> {
        self.on_key(&Key::Named(key), Physical::Code(code), Modifiers::empty())
    }
}

/// A vault in the temporary folder, with a random master password.
fn demo() -> Result<Session, flair_vault::VaultError> {
    let folder: PathBuf =
        std::env::temp_dir().join(format!("flair-dev-vault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let master = flair_vault::generate::password(&flair_vault::generate::Characters::default())?;
    let session = Session::create(&folder.join("demo.kdbx"), &master)?;
    for (name, user, url) in [
        (
            "Google perso",
            "moi@exemple.fr",
            "https://accounts.google.com",
        ),
        (
            "Google travail",
            "prenom.nom@exemple.com",
            "https://google.com",
        ),
        ("Messagerie", "moi", "https://mail.exemple.fr"),
        ("Wi-Fi maison", "", ""),
    ] {
        let draft = Draft {
            name: name.into(),
            user: user.into(),
            url: url.into(),
            password: "maw^cw^XKk6VQ8vd%V8M*6NG".into(),
            ..Draft::default()
        };
        session.save(&Change::Add(draft))?;
    }
    Ok(session)
}
