//! What the rows of `> coffre` do (`crate::commands::vault`).

use iced::Task;

use flair_core::result::BuiltinIcon;
use flair_vault::SecretText;

use super::super::{Flair, Message};
use super::{Failure, Msg, gate, work};
use crate::commands::{self, info, row, vault::Vault};

/// Why the backup copies are worth removing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outdated {
    /// They open with the previous master password.
    Master,
    /// They keep the previous encryption.
    Encryption,
}

impl Flair {
    /// What `> coffre` says of the vault.
    pub(in crate::ui) fn vault_state(&self) -> Vault {
        let vault = &self.vault.vault;
        let file = vault.file();
        Vault {
            exists: file.exists(),
            open: vault.is_open(),
            weak: vault.session().is_some_and(|s| s.is_weak()),
            old_copies: vault.has_old_copies(),
            file: file.display().to_string(),
        }
    }

    pub(in crate::ui) fn vault_command(&mut self, name: &str) -> Task<Message> {
        let exists = self.vault.vault.file().exists();
        match name {
            "unlock" | "create" | "master" if !exists => self.open_gate(gate::Kind::Create),
            "unlock" => self.open_gate(gate::Kind::Unlock),
            "master" => self.open_gate(gate::Kind::Change),
            "new" => self.new_account(String::new(), SecretText::default()),
            "generate" => self.open_generator(true),
            "lock" => {
                self.close_vault();
                self.say(self.i18n.t("vault-closed-now"))
            }
            "open" => self.pick_vault(),
            "folder" => {
                if let Err(e) = flair_platform::open::reveal_path(&self.vault.vault.file()) {
                    tracing::error!(kind = %e.kind(), "cannot show the vault file");
                }
                self.hide()
            }
            "strengthen" => {
                let Some(session) = self.vault.vault.session() else {
                    return self.open_gate(gate::Kind::Unlock);
                };
                self.vault_used();
                let saving = self.say(self.i18n.t("vault-saving"));
                let work = work(
                    move || session.strengthen().map_err(Failure::from),
                    Msg::Strengthened,
                );
                Task::batch([saving, work])
            }
            "delete-copies" => {
                let Some(session) = self.vault.vault.session() else {
                    return self.open_gate(gate::Kind::Unlock);
                };
                work(move || session.delete_backups(), Msg::CopiesDeleted)
            }
            "keep-copies" => self.back_to_search(),
            _ => {
                tracing::warn!("unknown command of the vault");
                Task::none()
            }
        }
    }

    pub(super) fn vault_strengthened(&mut self, result: Result<(), Failure>) -> Task<Message> {
        match result {
            Ok(()) => {
                tracing::info!("vault strengthened");
                self.ask_about_copies(Outdated::Encryption)
            }
            Err(failure) => {
                let message = self.failure(failure);
                self.say(message)
            }
        }
    }

    /// After a change that the backup copies do not have: they are removed
    /// only if the user says so.
    pub(super) fn ask_about_copies(&mut self, why: Outdated) -> Task<Message> {
        self.vault.vault.set_old_copies(true);
        if !self.visible {
            // `> coffre` still offers it.
            return Task::none();
        }
        let t = |id: &str| self.i18n.t(id);
        let (title, hint) = match why {
            Outdated::Master => ("vault-changed", "vault-changed-desc"),
            Outdated::Encryption => ("vault-strengthened", "vault-strengthened-desc"),
        };
        let rows = vec![
            info(t(title), Some(t(hint))),
            self.with_command_context(commands::vault::delete_copies),
            row(
                "vault:keep-copies",
                t("vault-copies-keep"),
                Some(t("vault-copies-keep-desc")),
                BuiltinIcon::Key,
            ),
            info(
                t("vault-copies-elsewhere"),
                Some(t("vault-copies-elsewhere-desc")),
            ),
        ];
        self.message(rows)
    }

    /// `left`: how many copies could not be removed.
    pub(super) fn copies_deleted(&mut self, left: usize) -> Task<Message> {
        self.vault.vault.set_old_copies(left > 0);
        tracing::info!(left, "backup copies of the vault removed");
        let message = if left == 0 {
            self.i18n.t("vault-copies-deleted")
        } else {
            self.i18n
                .t_args("vault-copies-left", &[("count", &left.to_string())])
        };
        self.say(message)
    }
}
