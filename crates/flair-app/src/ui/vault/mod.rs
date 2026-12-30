//! The password vault in the interface: opening and creating it (`gate`),
//! and using its accounts from the list. The rows come from
//! `flair_providers::vault`.
//!
//! Privacy: neither the name of an account, nor an identifier, a site, a
//! query or the path of the vault is ever logged. Secrets travel in
//! `SecretText`, whose `Debug` shows nothing.

mod gate;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use iced::Task;
use iced::widget::{Id, operation};

use flair_core::ResultItem;
use flair_core::result::{Action, VaultScreen, VaultUse};
use flair_providers::vault::Vault;
use flair_vault::{AccountId, SecretText, Session, VaultError};

use super::{FAVORITE_FLASH, FavoriteFlash, Flair, INPUT_ID, Message, Which, after};
pub use gate::Gate;

/// Folder dialogs only show these files.
const EXTENSION: &str = "kdbx";

/// Everything the interface knows about the vault.
pub struct State {
    pub vault: Vault,
    /// The screen asking for the master password, instead of the search.
    pub gate: Option<Box<Gate>>,
    /// The file was looked at since Flair was shown.
    looked: bool,
    /// UI tests: what was copied, instead of the clipboard.
    #[cfg(test)]
    pub copied: Vec<String>,
}

impl State {
    pub fn new(vault: Vault) -> Self {
        Self {
            vault,
            gate: None,
            looked: false,
            #[cfg(test)]
            copied: Vec::new(),
        }
    }
}

/// Why something did not work: the id of its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Failure(pub &'static str);

impl From<VaultError> for Failure {
    fn from(error: VaultError) -> Self {
        tracing::warn!("vault: {error}");
        Self(match error {
            VaultError::NotFound => "vault-not-found",
            VaultError::AlreadyExists => "vault-already-exists",
            VaultError::NotAVault => "vault-not-a-vault",
            VaultError::OldFormat => "vault-old-format",
            VaultError::TooRecent => "vault-too-recent",
            VaultError::Damaged => "vault-damaged",
            VaultError::WrongPassword => "vault-wrong-password",
            VaultError::TooCostly => "vault-too-costly",
            VaultError::AccountGone => "vault-account-gone",
            VaultError::KeyChanged => "vault-key-changed",
            VaultError::Busy => "vault-busy",
            VaultError::Unverified => "vault-unverified",
            VaultError::InvalidField(_) => "vault-invalid-field",
            VaultError::MasterTooShort => "vault-too-short",
            VaultError::NoRandomness => "vault-no-randomness",
            VaultError::NoMemory => "vault-no-memory",
            VaultError::Io(_) => "vault-io",
        })
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// A field of the gate changed.
    Input(usize, SecretText),
    /// The row under the pointer.
    Hover(Option<usize>),
    /// The vault was opened or created.
    Opened(Result<Session, Failure>),
    /// The file was read again, or was the same.
    Reread(Result<bool, Failure>),
    FilePicked(Option<PathBuf>),
}

/// Runs `work` on its own thread; the answer comes back as a message.
fn work<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    done: fn(T) -> Msg,
) -> Task<Message> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    Task::perform(rx, move |answer| match answer {
        Ok(value) => Message::Vault(done(value)),
        Err(_) => Message::DevRedraw,
    })
}

impl Flair {
    pub(super) fn on_vault(&mut self, message: Msg) -> Task<Message> {
        match message {
            Msg::Input(index, text) => self.gate_input(index, text),
            Msg::Hover(row) => {
                if let Some(gate) = self.vault.gate.as_deref_mut() {
                    gate.hovered = row;
                }
                Task::none()
            }
            Msg::Opened(result) => self.gate_opened(result),
            Msg::Reread(Ok(true)) => {
                tracing::info!("vault changed elsewhere, read again");
                self.refresh_accounts()
            }
            Msg::Reread(Ok(false)) => Task::none(),
            // The list stays as it was; saving will say more.
            Msg::Reread(Err(_)) => Task::none(),
            Msg::FilePicked(path) => self.vault_file_picked(path),
        }
    }

    /// The list again when it shows the accounts.
    fn refresh_accounts(&mut self) -> Task<Message> {
        if self.is_vault_query() {
            self.search(self.input.clone())
        } else {
            Task::none()
        }
    }

    /// The field searches the vault (`* google`).
    pub(super) fn is_vault_query(&self) -> bool {
        self.query(&self.input).filter == Some(flair_core::ProviderKind::Vault)
    }

    /// The first search in the vault since Flair was shown: another program
    /// may have changed the file.
    pub(super) fn look_at_vault(&mut self) -> Task<Message> {
        if std::mem::replace(&mut self.vault.looked, true) {
            return Task::none();
        }
        let Some(session) = self.vault.vault.session() else {
            return Task::none();
        };
        work(
            move || {
                if session.changed_elsewhere() {
                    session.reload().map(|()| true).map_err(Failure::from)
                } else {
                    Ok(false)
                }
            },
            Msg::Reread,
        )
    }

    /// Flair hides: nothing typed is kept, and the file is looked at again
    /// next time.
    pub(super) fn vault_hidden(&mut self) {
        self.vault.gate = None;
        self.vault.looked = false;
    }

    /// `Enter`, `Ctrl+Enter` or `Alt+Enter` on a row of the vault.
    pub(super) fn activate_vault(&mut self, item: &ResultItem, which: Which) -> Task<Message> {
        self.pending_confirm = None;
        self.pending_delete = None;
        let Some(primary) = item.primary_action() else {
            return Task::none();
        };
        if let Action::VaultScreen(screen) = primary {
            return self.vault_screen(*screen);
        }
        let wanted = match which {
            Which::Primary => {
                let Action::Vault { what, .. } = primary else {
                    return Task::none();
                };
                *what
            }
            Which::Secondary => VaultUse::CopyUser,
            Which::Raw => VaultUse::OpenSite,
        };
        let Some(id) = usable(item, wanted) else {
            // Said rather than doing something else.
            return self.flash_row(
                &item.id,
                match wanted {
                    VaultUse::CopyUser => "vault-no-user",
                    _ => "vault-no-site",
                },
            );
        };
        match wanted {
            VaultUse::CopyPassword => {
                if self.copy_password(id) {
                    self.hide()
                } else {
                    self.flash_row(&item.id, "vault-copy-failed")
                }
            }
            VaultUse::CopyUser => {
                let Some(user) = self.account(id).map(|a| a.user) else {
                    return self.refresh_accounts();
                };
                tracing::info!("identifier copied");
                Task::batch([iced::clipboard::write(user), self.hide()])
            }
            VaultUse::OpenSite => {
                let Some(url) = self.account(id).map(|a| a.url) else {
                    return self.refresh_accounts();
                };
                // An account may have a site and no password.
                if usable(item, VaultUse::CopyPassword).is_some() && !self.copy_password(id) {
                    return self.flash_row(&item.id, "vault-copy-failed");
                }
                open_site(&url);
                self.hide()
            }
            VaultUse::Type | VaultUse::TypePassword | VaultUse::Edit => Task::none(),
        }
    }

    /// `Ctrl+C` on an account: its password, Flair stays.
    pub(super) fn copy_account(&mut self, item: &ResultItem) -> Task<Message> {
        let Some(id) = usable(item, VaultUse::CopyPassword) else {
            return Task::none();
        };
        if !self.copy_password(id) {
            return self.flash_row(&item.id, "vault-copy-failed");
        }
        let seconds = self.config.vault.clipboard_clear.to_string();
        let message = self.i18n.t_args("vault-copied", &[("seconds", &seconds)]);
        self.flash_message(&item.id, message)
    }

    fn account(&self, id: AccountId) -> Option<flair_vault::AccountInfo> {
        let session = self.vault.vault.session()?;
        session.accounts().iter().find(|a| a.id == id).cloned()
    }

    /// Copies the password of an account; false when it did not work.
    fn copy_password(&mut self, id: AccountId) -> bool {
        let Some(password) = self
            .vault
            .vault
            .session()
            .and_then(|session| session.password(id))
        else {
            return false;
        };
        self.copy_secret(password)
    }

    /// The only way a secret goes to the clipboard: out of the histories,
    /// and cleared after a while.
    pub(super) fn copy_secret(&mut self, secret: SecretText) -> bool {
        #[cfg(test)]
        {
            self.vault.copied.push(secret.expose().to_owned());
            true
        }
        #[cfg(not(test))]
        {
            let after =
                std::time::Duration::from_secs(u64::from(self.config.vault.clipboard_clear));
            let copied = flair_platform::clipboard::set_secret(secret.into_zeroizing(), after);
            tracing::info!(copied, "password copied");
            copied
        }
    }

    /// A short message on a row, in accent.
    fn flash_row(&mut self, row: &str, text: &str) -> Task<Message> {
        let message = self.i18n.t(text);
        self.flash_message(row, message)
    }

    fn flash_message(&mut self, row: &str, message: String) -> Task<Message> {
        self.flash_seq += 1;
        let seq = self.flash_seq;
        self.favorite_flash = Some(FavoriteFlash {
            id: row.to_owned(),
            added: true,
            snippet: true,
            message: Some(message),
            seq,
        });
        after(FAVORITE_FLASH, Message::FavoriteFlashEnd(seq))
    }

    fn vault_screen(&mut self, screen: VaultScreen) -> Task<Message> {
        match screen {
            VaultScreen::Unlock => self.open_gate(gate::Kind::Unlock),
            VaultScreen::Create => self.open_gate(gate::Kind::Create),
            VaultScreen::ChooseFile => self.pick_vault(),
            VaultScreen::NewAccount => Task::none(),
        }
    }

    /// Chooses an existing `.kdbx` file.
    pub(super) fn pick_vault(&mut self) -> Task<Message> {
        self.dialog_open = true;
        let title = self.i18n.t("vault-choose-file");
        let filter = flair_platform::dialog::Filter {
            name: self.i18n.t("vault-files"),
            extensions: vec![EXTENSION.into()],
        };
        work(
            move || {
                let documents = directories::UserDirs::new()
                    .and_then(|u| u.document_dir().map(std::path::Path::to_path_buf));
                flair_platform::dialog::open_file(&title, documents.as_deref(), &filter)
            },
            Msg::FilePicked,
        )
    }

    fn vault_file_picked(&mut self, path: Option<PathBuf>) -> Task<Message> {
        self.dialog_open = false;
        let refocus = self.refocus();
        let Some(path) = path else {
            return refocus;
        };
        // Refused now rather than after the password was typed.
        if let Err(error) = flair_vault::check(&path) {
            let Failure(text) = error.into();
            return Task::batch([refocus, self.say(self.i18n.t(text))]);
        }
        let value = toml::Value::String(path.to_string_lossy().into_owned());
        if let Err(e) =
            flair_core::settings::edit::set_in_file(&self.config_path, "vault.file", &value)
        {
            tracing::error!("cannot save the vault file: {e}");
            return Task::batch([refocus, self.say(e.to_string())]);
        }
        self.reload_config();
        self.vault.vault.set_file(&path);
        Task::batch([refocus, self.open_gate(gate::Kind::Unlock)])
    }

    /// Back to the search after a screen of the vault.
    fn back_to_search(&mut self) -> Task<Message> {
        Task::batch([
            self.search(self.input.clone()),
            operation::focus(Id::new(INPUT_ID)),
        ])
    }
}

/// The account of a row, if it can be used that way.
fn usable(item: &ResultItem, wanted: VaultUse) -> Option<AccountId> {
    item.actions.iter().find_map(|action| match action {
        Action::Vault { id, what } if *what == wanted => id.parse().ok(),
        _ => None,
    })
}

/// Opens the site in the browser; its address is not logged.
fn open_site(url: &str) {
    if !flair_providers::vault::is_web(url) {
        return;
    }
    if let Err(e) = flair_platform::open::open_path(std::path::Path::new(url)) {
        tracing::error!(kind = %e.kind(), "cannot open the site");
    }
}
