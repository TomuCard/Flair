//! The launcher window: Elm architecture (state, messages, update, view).
//!
//! Searches run as asynchronous tasks on Iced's thread pool, never on the UI
//! thread. Each query has a sequence number; late answers to an older query
//! are dropped, and starting a new query cancels the previous one.

mod editor;
mod fit;
mod key_guard;
mod macro_run;
mod notices;
mod screens;
mod snippet_args;
mod snippet_expand;
mod snippet_paste;
mod vault;
mod view;

pub use macro_run::MacroDone;
pub use vault::TypingError;
mod macro_hotkeys;
pub use notices::{BrokenFile, broken_files};
pub use screens::{bytes, should_offer_install};

pub use view::INTER;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use flair_core::favorites::{Favorites, MAX_FAVORITES, Toggled};
use flair_core::i18n::I18n;
use flair_core::result::SnippetMode;
use flair_core::settings::{Config, ConfigIssue};
use flair_core::theme::Tokens;
use flair_core::{Action, CancellationToken, Provider, ProviderKind, Query, ResultItem};
use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::{Id, operation};
use iced::{Event, Point, Size, Subscription, Task, event, mouse, window};

use flair_core::IconSource;
use flair_core::result::BuiltinIcon;
use flair_platform::hotkey::HotkeyError;
use flair_platform::tray::TrayAction;

use crate::design;
use crate::external::{self, External};
use crate::services::Services;
use crate::style::Palette;
use crate::updater;
use screens::{Done, Screen};

/// Id of the search field.
const INPUT_ID: &str = "search";
/// Id of the result list.
const LIST_ID: &str = "results";
/// How long the confirmation of `Ctrl+F` stays on the row.
const FAVORITE_FLASH: std::time::Duration = std::time::Duration::from_millis(1500);

/// Short confirmation on a row after `Ctrl+F`, replacing `↵ Ouvrir`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FavoriteFlash {
    /// Result id of the row.
    id: String,
    added: bool,
    /// A snippet or macro pinned or unpinned (not a favorite app).
    snippet: bool,
    /// Another confirmation (a snippet saved), in accent.
    message: Option<String>,
    /// Tells a late end of an older confirmation from the current one.
    seq: u64,
}

/// A change that `> undo` can revert.
#[derive(Debug, Clone, PartialEq)]
enum Undo {
    /// A setting changed by a command, with its previous value.
    Setting(String, Option<toml::Value>),
    /// An import, with the backup made before it.
    Import(PathBuf),
    /// A deleted snippet (kept by the store).
    Snippet,
    /// A deleted macro (kept by the store).
    Macro,
    /// An account in the recycle bin, and how to take it out.
    Vault(Box<flair_vault::Change>),
}

pub struct Flair {
    /// The launcher window. Kept alive (hidden) between uses, except where it
    /// cannot be hidden (Wayland): it is then closed and reopened.
    window: Option<window::Id>,
    /// Whether the user sees the window.
    visible: bool,
    services: Services,
    config: Config,
    config_path: PathBuf,
    paths: flair_platform::paths::Paths,
    update_files: updater::Files,
    /// Special list (installation, update, export…) replacing the results.
    screen: Option<Screen>,
    screen_rows: Vec<ResultItem>,
    /// A native dialog is open: losing the focus must not hide Flair.
    dialog_open: bool,
    /// Newer version found by the automatic check.
    update_available: Option<String>,
    /// What `> undo` reverts, the last change at the end.
    undo: Vec<Undo>,
    /// Words of the `>` commands, from the active languages.
    words: flair_core::command_words::CommandWords,
    /// Input languages available (`> langue`).
    languages: Vec<crate::commands::Language>,
    /// What `Tab` writes for each command result.
    completions: Vec<Option<String>>,
    /// Id of the row waiting for a second `Enter` (shut down, restart…).
    pending_confirm: Option<String>,
    /// Id of the snippet or macro row waiting for a second `Ctrl+Delete`.
    pending_delete: Option<String>,
    /// The search a screen of rows was opened from (`Enter` on a row of the
    /// guide): still shown in the field, `←` or `Escape` comes back to it.
    back: Option<Back>,
    /// The snippet editor, replacing the field and the list. Kept when the
    /// window hides (the draft is not lost).
    editor: Option<Box<editor::Editor>>,
    /// The password vault (see `vault`).
    vault: vault::State,
    /// The arguments screen of a snippet being used.
    args: Option<Box<snippet_args::Args>>,
    /// Window that had the focus when Flair was shown (`None`: nowhere to
    /// paste).
    paste_target: Option<flair_platform::paste::Target>,
    /// The same for a macro: the desktop and the taskbar count.
    macro_target: Option<flair_platform::focus::Target>,
    /// The macro being played.
    running: Option<macro_run::Running>,
    /// Observes the keywords typed elsewhere (`snippets.expansion`).
    observer: Option<flair_platform::expansion::Observer>,
    /// The global shortcuts of the macros.
    macro_hotkeys: macro_hotkeys::MacroHotkeys,
    /// The snippet being used is copied, not pasted: say why.
    explain_copy: bool,
    /// The snippets (the search's, or in memory in UI tests).
    snippets: flair_providers::snippets::SharedSnippets,
    /// The macros (idem).
    macros: flair_providers::macros::SharedMacros,
    /// Row to select once listed (back from the editor).
    select_after: Option<String>,
    /// A setting is previewed (the look differs from the configuration).
    previewing: bool,
    /// Counts hides: a memory release only applies to the latest one.
    hides: u64,
    i18n: Arc<I18n>,
    tokens: Tokens,
    opacity: f32,
    provider: Arc<dyn Provider>,
    /// Real result sources (`None` in UI tests, which use mock results).
    sources: Option<crate::sources::Sources>,
    /// Image handles of the app icons shown, keyed by their pixel buffer, so
    /// each icon is uploaded to the renderer once.
    icon_handles: view::IconHandles,

    input: String,
    results: Vec<ResultItem>,
    /// Last calculation shown and its input, kept greyed while typing on.
    last_calc: Option<(String, ResultItem)>,
    selected: usize,
    hovered: Option<usize>,
    ctrl_held: bool,
    /// Apps of the favorites bar (ids, saved in `favorites.json`).
    favorites: Favorites,
    /// Their rows (title, icon, launch), resolved when the bar may show.
    favorite_items: Vec<ResultItem>,
    /// The pointer is over the window: the bar shows when nothing is listed.
    pointer_inside: bool,
    /// Opened with the keyboard (`↓` when nothing is listed): the selected
    /// favorite.
    favorite_selected: Option<usize>,
    /// Favorite under the pointer.
    favorite_hovered: Option<usize>,
    favorite_flash: Option<FavoriteFlash>,
    flash_seq: u64,
    /// Key of the global shortcut that just showed the window, ignored until
    /// released (see `key_guard`).
    held_key: Option<Key>,
    /// Configuration and shortcut problems, shown when the field is empty.
    notices: Vec<ResultItem>,
    /// The configuration problems among them, summed up (see `notices`).
    problems: Vec<String>,
    /// Information rows (statistics), shown instead of the notices until hidden.
    info_rows: Vec<ResultItem>,
    /// The notice not read yet (see `notices`).
    waiting: notices::Waiting,
    /// When the last show was requested, until its first frame is drawn.
    show_requested: Option<Instant>,

    query_seq: u64,
    cancel: CancellationToken,
    /// Vertical scroll offset of the list and height of its viewport.
    scroll_offset: f32,
    was_focused: bool,
    started: Instant,
    dev: Dev,
}

#[derive(Debug, Clone)]
pub enum Message {
    WindowOpened(window::Id),
    /// Native handle of a new window (HWND on Windows), once known.
    WindowReady(window::Id, u64),
    InputChanged(String),
    Results(u64, Vec<ResultItem>),
    Key(Key, Physical, Modifiers),
    ModifiersChanged(Modifiers),
    /// The shortcut's key, held since the show, was released.
    ShortcutKeyReleased,
    WindowFocused,
    WindowUnfocused,
    Scrolled(f32),
    Hover(Option<usize>),
    Activate(usize),
    /// The pointer entered or left the window.
    Pointer(bool),
    FavoriteHover(Option<usize>),
    /// Click on a favorite of the bar.
    LaunchFavorite(usize),
    /// End of the confirmation of `Ctrl+F` number `n`.
    FavoriteFlashEnd(u64),
    Frame,
    Screenshot(window::Screenshot),
    /// Shortcut, tray menu or another `flair` process.
    External(External),
    /// The window manager asked to close the window (Alt+F4): hide it.
    CloseRequested,
    /// Background work finished (update, export, import…).
    Done(Done),
    Editor(editor::Msg),
    /// A mouse button was pressed (the editor follows the focus).
    MousePressed,
    /// Development: open the editor (`--dev-editor`).
    DevEditor(String),
    /// Development: nothing, but the window is drawn again.
    DevRedraw,
    /// The arguments screen of a snippet.
    Args(snippet_args::ArgsMsg),
    Vault(vault::Msg),
    /// A snippet expanded off the interface thread, to paste or copy.
    SnippetReady(Box<snippet_args::Ready>),
}

/// Which action of a result to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Primary,
    Secondary,
    /// `Alt+Enter`: raw value (calculator).
    Raw,
}

/// Development options (hidden command line flags).
#[derive(Debug, Clone, Default)]
pub struct Dev {
    pub query: Option<String>,
    pub screenshot: Option<std::path::PathBuf>,
    /// Open the favorites bar (as with `↓`) once shown.
    pub favorites: bool,
    /// Open the snippet editor once shown (`--dev-editor`).
    pub editor: Option<String>,
    /// A screenshot will be taken at the next frame.
    pub shot_pending: bool,
    /// The query searches the sources: the screenshot waits for its results.
    pub awaiting_results: bool,
    /// The window is shown: a screenshot can be taken.
    pub ready: bool,
}

/// What the list shows first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Initial {
    /// The search field.
    Search,
    /// First launch of a portable executable: offer to install.
    Install,
    /// `flair --uninstall` (Windows "Installed apps").
    Uninstall,
    /// `flair file.flair` (double-click): import summary.
    Import(PathBuf),
}

#[derive(Clone)]
pub struct Init {
    pub dev: Dev,
    pub config: Config,
    pub config_path: PathBuf,
    /// Show the window at startup (`--show`, `--toggle`, or a notice to read).
    pub start_visible: bool,
    /// First start on Wayland: explain how to bind a desktop shortcut.
    pub wayland_hint: bool,
    pub paths: flair_platform::paths::Paths,
    /// What to show first.
    pub initial: Initial,
    /// One-off messages (updated, installed…), shown at startup.
    pub messages: Vec<String>,
    /// The last update did not start and was undone.
    pub rolled_back: Option<updater::RolledBack>,
    pub issues: Vec<ConfigIssue>,
    /// Themes and language files ignored.
    pub broken_files: Vec<BrokenFile>,
    pub i18n: Arc<I18n>,
    pub tokens: Tokens,
    pub provider: Arc<dyn Provider>,
    pub sources: Option<crate::sources::Sources>,
    pub started: Instant,
}

impl Flair {
    pub fn new(init: Init, services: Services) -> (Self, Task<Message>) {
        // One-off messages (installed, updated…): shown once, gone when hidden.
        let messages: Vec<ResultItem> = init
            .messages
            .iter()
            .map(|m| crate::commands::info(m.clone(), None))
            .collect();
        // Lasting problems: shown whenever the field is empty, until fixed.
        let problems = notices::problems(&init.i18n, &init.issues, &init.broken_files);
        let mut notices: Vec<ResultItem> = problems.iter().map(|p| p.row.clone()).collect();
        let hotkey_row = hotkey_notice(
            &init.i18n,
            &init.config,
            &init.config_path,
            init.wayland_hint,
            services.hotkey_error.as_ref(),
        );
        // The first start on Wayland: explained in the window.
        let wayland_help =
            hotkey_row.is_some() && matches!(services.hotkey_error, Some(HotkeyError::Unsupported));
        notices.extend(hotkey_row);
        let asked = init.start_visible
            || wayland_help
            || !messages.is_empty()
            || init.initial != Initial::Search;
        let update_files = updater::Files::new(&init.paths.data_dir);
        let data_dir = init.paths.data_dir.clone();
        let lexicon_dir = init.paths.lexicon_dir();
        let words = crate::commands::words(&init.config, &lexicon_dir, init.i18n.lang());
        let languages = crate::commands::languages(&lexicon_dir);
        // UI tests (no real sources) never touch the user's file.
        let favorites = if init.sources.is_some() {
            Favorites::load(&init.paths.data_dir.join("favorites.json"))
        } else {
            Favorites::in_memory()
        };
        let mut state = Self {
            window: None,
            visible: false,
            services,
            config_path: init.config_path,
            paths: init.paths,
            update_files,
            screen: None,
            screen_rows: Vec::new(),
            dialog_open: false,
            update_available: None,
            undo: Vec::new(),
            words,
            languages,
            completions: Vec::new(),
            pending_confirm: None,
            pending_delete: None,
            back: None,
            editor: None,
            vault: vault::State::new(init.sources.as_ref().map_or_else(
                || {
                    let file = crate::sources::vault_file(&init.config, &data_dir);
                    flair_providers::vault::Vault::new(file)
                },
                |s| s.vault.clone(),
            )),
            args: None,
            paste_target: None,
            macro_target: None,
            running: None,
            observer: None,
            macro_hotkeys: macro_hotkeys::MacroHotkeys::default(),
            explain_copy: false,
            snippets: init.sources.as_ref().map_or_else(
                || {
                    flair_providers::snippets::Snippets::new(
                        flair_core::snippets::store::SnippetStore::in_memory(Vec::new()),
                    )
                },
                |s| Arc::clone(&s.snippets),
            ),
            macros: init.sources.as_ref().map_or_else(
                || {
                    flair_providers::macros::Macros::new(
                        flair_core::macros::store::MacroStore::in_memory(Vec::new()),
                    )
                },
                |s| Arc::clone(&s.macros),
            ),
            select_after: None,
            previewing: false,
            hides: 0,
            i18n: init.i18n,
            tokens: init.tokens,
            #[allow(clippy::cast_possible_truncation)]
            opacity: init.config.theme.opacity as f32,
            config: init.config,
            provider: init.provider,
            sources: init.sources,
            icon_handles: view::IconHandles::default(),
            input: String::new(),
            results: Vec::new(),
            last_calc: None,
            selected: 0,
            hovered: None,
            ctrl_held: false,
            favorites,
            favorite_items: Vec::new(),
            pointer_inside: false,
            favorite_selected: None,
            favorite_hovered: None,
            favorite_flash: None,
            flash_seq: 0,
            held_key: None,
            notices,
            problems: problems.into_iter().map(|p| p.summary).collect(),
            info_rows: messages,
            waiting: notices::Waiting::new(),
            show_requested: None,
            query_seq: 0,
            cancel: CancellationToken::new(),
            scroll_offset: 0.0,
            was_focused: false,
            started: init.started,
            dev: init.dev,
        };
        state.sync_expansion();
        // Before the notices of the startup, which matter more.
        let _ = state.sync_macro_hotkeys();
        let start_visible = asked | state.startup_notice(asked, init.rolled_back.as_ref());
        // Development: the bar is open before the window is created at its size.
        if state.dev.favorites {
            state.refresh_favorites();
            state.favorite_selected = Some(0);
        }
        let initial = match init.initial {
            Initial::Search => Task::none(),
            Initial::Install => state.set_screen(Some(Screen::Install { autostart: true })),
            Initial::Uninstall => state.set_screen(Some(Screen::Uninstall)),
            Initial::Import(path) => state.read_import(path),
        };
        let task = if start_visible {
            Task::batch([initial, state.show()])
        } else if crate::platform_window::can_hide() {
            // Create the window hidden now, so showing it later is instant.
            state.open_window()
        } else {
            // Nothing to wait for: the startup is complete.
            updater::confirm_started(&state.update_files);
            Task::none()
        };
        (state, task)
    }

    pub fn title(&self, _window: window::Id) -> String {
        self.i18n.t("window-title")
    }

    pub fn theme(&self, _window: window::Id) -> iced::Theme {
        Palette::iced_theme(&self.tokens)
    }

    /// Transparent window background: the rounded frame is drawn by the view.
    pub fn style(&self, theme: &iced::Theme) -> iced::theme::Style {
        iced::theme::Style {
            background_color: iced::Color::TRANSPARENT,
            text_color: theme.palette().text,
        }
    }

    /// Rows currently displayed: results, or screen / information / notices
    /// when the field is empty.
    fn rows(&self) -> &[ResultItem] {
        if self.back.is_some() && !self.screen_rows.is_empty() {
            &self.screen_rows
        } else if !self.input.trim().is_empty() {
            &self.results
        } else if !self.screen_rows.is_empty() {
            &self.screen_rows
        } else if !self.info_rows.is_empty() {
            &self.info_rows
        } else {
            &self.notices
        }
    }

    pub fn palette(&self) -> Palette {
        Palette::new(&self.tokens, self.opacity)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        // Before the view that shows or masks a secret is drawn.
        match self.sync_captures() {
            Some(later) => Task::batch([task, later]),
            None => task,
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            // Windows are always created hidden: first disable the OS open and
            // close animations, then show the window if it is wanted.
            Message::WindowOpened(id) => {
                if self.window != Some(id) {
                    return Task::none();
                }
                window::raw_id::<Message>(id).map(move |raw| Message::WindowReady(id, raw))
            }
            Message::WindowReady(id, raw) => {
                flair_platform::window::disable_animations(raw);
                self.vault_window(raw);
                // Window ready and shortcut registered: a fresh update works.
                updater::confirm_started(&self.update_files);
                if !self.visible || self.window != Some(id) {
                    return Task::none(); // kept hidden and warm
                }
                tracing::info!(
                    since_start_ms = self.started.elapsed().as_millis(),
                    "window opened"
                );
                self.dev.ready = true;
                // Development: the editor opens a moment later, as it would
                // (Iced loads its fonts first); the screenshot waits for it.
                let dev_editor = match self.dev.editor.take() {
                    Some(spec) => {
                        after(std::time::Duration::from_secs(1), Message::DevEditor(spec))
                    }
                    None => {
                        if self.dev.screenshot.is_some() && !self.dev.awaiting_results {
                            self.dev.shot_pending = true;
                        }
                        Task::none()
                    }
                };
                Task::batch([
                    window::set_mode(id, window::Mode::Windowed),
                    window::gain_focus(id),
                    self.focus_main(),
                    dev_editor,
                ])
            }
            // Iced's field sends its text on `Delete` even when nothing was
            // deleted (`Ctrl+Delete` at the end): that is no new search, and
            // must not cancel a pending deletion.
            Message::InputChanged(value) if value == self.input => Task::none(),
            Message::InputChanged(value) => self.search(value),
            Message::Results(seq, results) => {
                tracing::debug!(seq, count = results.len(), "results");
                if seq != self.query_seq {
                    return Task::none(); // obsolete answer
                }
                self.results = results;
                self.keep_last_calc();
                self.update_icon_handles();
                self.selected = 0;
                self.hovered = None;
                self.dev.awaiting_results = false;
                self.dev.shot_pending = self.dev.screenshot.is_some() && self.dev.ready;
                let selected = self.apply_select_after();
                Task::batch([self.resize(), self.scroll_to(0.0), selected])
            }
            Message::Key(key, physical, modifiers) => {
                if let Some(held) = &self.held_key {
                    if key_guard::same_key(&key, held) {
                        return Task::none(); // repeat of the shortcut's key
                    }
                    // Another key: X only repeats the last key pressed.
                    if !key_guard::is_modifier(&key) {
                        self.held_key = None;
                        self.vault.typing = None;
                    }
                }
                self.on_key(&key, physical, modifiers)
            }
            Message::ShortcutKeyReleased => {
                self.held_key = None;
                self.start_typing()
            }
            Message::ModifiersChanged(modifiers) => {
                self.ctrl_held = modifiers.control();
                Task::none()
            }
            Message::WindowFocused => {
                tracing::debug!("focused");
                self.was_focused = true;
                Task::none()
            }
            Message::WindowUnfocused => {
                tracing::debug!("unfocused");
                // Only after a first focus: some compositors send a spurious
                // unfocus while the window is being mapped. A development
                // screenshot is taken anyway (WSLg moves the focus away).
                if self.was_focused && !self.dialog_open && self.dev.screenshot.is_none() {
                    self.hide()
                } else {
                    Task::none()
                }
            }
            Message::Scrolled(offset) => {
                self.scroll_offset = offset;
                Task::none()
            }
            Message::Hover(index) => {
                self.hovered = index;
                Task::none()
            }
            Message::Activate(index) => self.activate(index, Which::Primary),
            Message::Pointer(inside) => {
                let shown = self.favorites_shown();
                self.pointer_inside = inside;
                if inside {
                    self.refresh_favorites();
                } else {
                    self.favorite_hovered = None;
                }
                if self.favorites_shown() == shown {
                    Task::none()
                } else {
                    self.resize()
                }
            }
            Message::FavoriteHover(index) => {
                self.favorite_hovered = index;
                Task::none()
            }
            Message::LaunchFavorite(index) => self.launch_favorite(index, Which::Primary),
            Message::FavoriteFlashEnd(seq) => {
                if self.favorite_flash.as_ref().is_some_and(|f| f.seq == seq) {
                    self.favorite_flash = None;
                }
                Task::none()
            }
            Message::Screenshot(shot) => {
                tracing::debug!(size = ?shot.size, "screenshot");
                if let Some(path) = &self.dev.screenshot {
                    let png =
                        crate::png::encode_rgba(shot.size.width, shot.size.height, &shot.rgba);
                    if let Err(e) = std::fs::write(path, png) {
                        tracing::error!(path = %path.display(), "screenshot: {e}");
                    }
                }
                self.hide()
            }
            Message::Frame if self.dev.shot_pending => {
                self.dev.shot_pending = false;
                match self.window {
                    // A screenshot asked by a message is taken before the
                    // next drawing, and the text editor only shows its text
                    // in the drawing that follows its layout: the editor is
                    // drawn again first.
                    Some(id) if self.editor.is_some() || self.vault.vault.is_open() => {
                        after(std::time::Duration::from_millis(300), Message::DevRedraw)
                            .chain(window::screenshot(id).map(Message::Screenshot))
                    }
                    Some(id) => window::screenshot(id).map(Message::Screenshot),
                    None => Task::none(),
                }
            }
            Message::Frame => {
                if let Some(requested) = self.show_requested.take() {
                    let elapsed = requested.elapsed();
                    crate::stats::record_show(elapsed);
                    tracing::debug!(ms = elapsed.as_secs_f64() * 1000.0, "shown");
                }
                Task::none()
            }
            Message::External(event) => self.on_external(event),
            // `Alt+F4` recorded in the macro editor is not a close.
            Message::CloseRequested if self.close_while_listening() => Task::none(),
            Message::CloseRequested => self.hide(),
            Message::Done(done) => self.on_done(done),
            Message::Editor(message) => self.on_editor(message),
            Message::Args(message) => self.on_args(message),
            Message::Vault(message) => self.on_vault(message),
            Message::SnippetReady(ready) => self.snippet_ready(*ready),
            Message::DevRedraw => Task::none(),
            Message::DevEditor(spec) => {
                let task = self.dev_editor(&spec);
                self.dev.shot_pending = self.dev.screenshot.is_some();
                task
            }
            Message::MousePressed if self.args.is_some() => self.args_clicked(),
            Message::MousePressed if self.vault.gate.is_some() => self.gate_clicked(),
            Message::MousePressed if self.vault.generator.is_some() => self.generator_clicked(),
            Message::MousePressed if self.vault.editor.is_some() => self.account_clicked(),
            Message::MousePressed => self.editor_clicked(),
        }
    }

    fn on_external(&mut self, event: External) -> Task<Message> {
        // Rare events, worth a line in the log (helps diagnosing the tray
        // and the global shortcut on a user's machine).
        tracing::info!(?event, visible = self.visible, "external event");
        match event {
            External::Show => self.show(),
            // Flair's shortcut stops the macro being played and shows Flair,
            // which says where it stopped.
            External::Toggle if self.running.is_some() => {
                self.stop_macro(flair_providers::macros::runtime::StopCause::FlairHotkey);
                self.held_key = key_guard::shortcut_key(&self.config.hotkey);
                self.show()
            }
            External::Toggle => {
                if self.visible {
                    self.hide()
                } else {
                    // Shortcut (directly or through `flair --toggle`): its key
                    // is probably still down.
                    self.held_key = key_guard::shortcut_key(&self.config.hotkey);
                    self.show()
                }
            }
            External::Quit => iced::exit(),
            External::Uninstall => {
                Task::batch([self.set_screen(Some(Screen::Uninstall)), self.show()])
            }
            External::Reload => {
                self.reload_config();
                Task::none()
            }
            External::Open(path) => Task::batch([self.read_import(path), self.show()]),
            External::Tray(action) => self.on_tray(action),
            External::Release(hide) => {
                if !self.visible && hide == self.hides {
                    self.release_memory();
                }
                Task::none()
            }
            External::Keyword(typed) => self.keyword_typed(typed),
            External::PasteFailed(error) => self.paste_failed(error),
            External::NoticeClicked(n) => self.notice_clicked(n),
            External::NoticeUnsent(n) => self.notice_unsent(n),
            External::NoticeTest => self.notify(self.trial_notice()),
            External::MacroDone(done) => self.macro_done(*done),
            External::Typed(result) => self.typing_done(result),
            External::MacroHotkey(id) => self.macro_hotkey_pressed(&id),
            External::SessionLeft => self.session_left(),
            External::VaultIdle => self.vault_idle(),
            External::SystemTheme(dark) => {
                tracing::info!(dark, "system theme changed");
                crate::themes::set_system_dark(Some(dark));
                self.apply_look();
                Task::none()
            }
        }
    }

    fn on_tray(&mut self, action: TrayAction) -> Task<Message> {
        match action {
            TrayAction::Toggle if self.visible => self.hide(),
            TrayAction::Toggle => self.show(),
            TrayAction::Show => self.show(),
            TrayAction::OpenConfig => {
                open(&self.config_path);
                Task::none()
            }
            TrayAction::Autostart => {
                self.toggle_autostart();
                Task::none()
            }
            TrayAction::Stats => {
                let snapshot = crate::stats::snapshot();
                self.info_rows = stats_rows(&self.i18n, &snapshot);
                self.input.clear();
                self.results.clear();
                Task::batch([self.show(), self.resize()])
            }
            TrayAction::Quit => iced::exit(),
            TrayAction::CheckUpdate => Task::batch([self.show(), self.run_command("update")]),
            TrayAction::Reindex => {
                if let Some(sources) = &self.sources {
                    sources.apps.refresh();
                    sources.files.reindex();
                }
                Task::none()
            }
        }
    }

    /// Tray "Launch at startup": register with the OS, then save the setting.
    fn toggle_autostart(&mut self) {
        let enabled = !self.config.autostart;
        let result =
            std::env::current_exe().and_then(|exe| flair_platform::autostart::set(enabled, &exe));
        match result.map_err(|e| e.to_string()).and_then(|()| {
            flair_core::settings::edit::set_in_file(
                &self.config_path,
                "autostart",
                &toml::Value::Boolean(enabled),
            )
            .map_err(|e| e.to_string())
        }) {
            Ok(()) => {
                self.config.autostart = enabled;
                tracing::info!(enabled, "launch at startup changed");
            }
            Err(e) => tracing::error!("cannot change launch at startup: {e}"),
        }
        if let Some(tray) = &mut self.services.tray {
            tray.set_autostart_checked(self.config.autostart);
        }
    }

    /// Shows the window on the screen under the mouse, field focused.
    fn show(&mut self) -> Task<Message> {
        if self.visible {
            return match self.window {
                Some(id) => Task::batch([window::gain_focus(id), self.focus_main()]),
                None => Task::none(),
            };
        }
        let previous_target = self.paste_target;
        self.note_paste_target();
        self.vault_shown();
        self.visible = true;
        crate::stats::set_visible(true);
        // A pending memory release is dropped; the efficiency mode ends.
        self.hides += 1;
        if self.config.resources.efficiency_mode {
            flair_platform::memory::wake();
        }
        if let Some(sources) = &self.sources {
            sources.files.on_show();
        }
        self.show_requested = Some(Instant::now());
        self.was_focused = false;
        let auto_check = self.maybe_auto_check();
        let keep = self.config.keep_last_query && !self.input.is_empty();
        if !keep && self.screen.is_none() {
            self.input.clear();
            self.results.clear();
            self.selected = 0;
        }
        self.read_notice();
        // The rows kept say "Paste" or "Copy" for the previous window.
        let kept = if keep && self.paste_target != previous_target {
            self.search(self.input.clone())
        } else {
            Task::none()
        };
        // Icons loaded or apps (un)installed since the last show.
        self.refresh_favorites();
        // Development: the query is typed before the window opens, so that
        // it opens at the height of its rows.
        let dev_query = match self.dev.query.take() {
            Some(query) => {
                self.dev.awaiting_results =
                    self.query(&query).filter != Some(ProviderKind::Command);
                self.search(query)
            }
            None => Task::none(),
        };

        let Some(id) = self.window else {
            return Task::batch([dev_query, kept, self.open_window(), auto_check]);
        };
        let mut tasks = Vec::new();
        if let Some(position) = position_under_mouse() {
            tasks.push(window::move_to(id, position));
        }
        tasks.push(self.resize());
        tasks.push(window::set_mode(id, window::Mode::Windowed));
        tasks.push(window::gain_focus(id));
        tasks.push(self.focus_main());
        if keep && self.editor.is_none() && !self.vault_covers() {
            tasks.push(operation::select_all(Id::new(INPUT_ID)));
        }
        tasks.push(auto_check);
        tasks.push(dev_query);
        tasks.push(kept);
        Task::batch(tasks)
    }

    /// Gives the focus back to the window (after a native dialog).
    fn refocus(&self) -> Task<Message> {
        match self.window {
            Some(id) => Task::batch([window::gain_focus(id), self.focus_main()]),
            None => Task::none(),
        }
    }

    /// Re-reads `config.toml` and applies it (after an import or undo).
    fn reload_config(&mut self) {
        let vault_open = self.vault.vault.is_open();
        let text = std::fs::read_to_string(&self.config_path).unwrap_or_default();
        let loaded = flair_core::settings::parse_config(&text);
        let broken = broken_files(&self.paths);
        // A file that cannot be read keeps the last valid configuration.
        let config = if loaded.is_syntax_error() {
            self.config.clone()
        } else {
            loaded.config
        };
        if config.hotkey != self.config.hotkey {
            self.services.reregister_hotkey(&config.hotkey);
        }
        let lang = flair_core::i18n::Lang::resolve(config.ui_language);
        if lang != self.i18n.lang() {
            self.i18n = Arc::new(I18n::new(lang));
        }
        if let Some(sources) = &self.sources {
            sources.reload(&config, &self.i18n);
            self.provider = sources.providers(&self.i18n, &config);
        }
        let problems = notices::problems(&self.i18n, &loaded.issues, &broken);
        self.notices = problems.iter().map(|p| p.row.clone()).collect();
        let lexicon_dir = self.paths.lexicon_dir();
        self.words = crate::commands::words(&config, &lexicon_dir, self.i18n.lang());
        self.languages = crate::commands::languages(&lexicon_dir);
        self.config = config;
        // Still without a shortcut.
        self.notices.extend(hotkey_notice(
            &self.i18n,
            &self.config,
            &self.config_path,
            false,
            self.services.hotkey_error.as_ref(),
        ));
        self.config_problems(problems.into_iter().map(|p| p.summary).collect());
        self.apply_look();
        // An import may have replaced the favorites.
        self.favorites.reload();
        self.refresh_favorites();
        self.sync_expansion();
        let _ = self.sync_macro_hotkeys();
        if vault_open && !self.vault.vault.is_open() {
            // Another file: nothing of the previous one stays.
            self.close_vault();
        }
        self.guard_vault();
        tracing::info!("configuration reloaded");
    }

    fn open_window(&mut self) -> Task<Message> {
        let height = if crate::platform_window::can_resize() {
            self.frame_height()
        } else {
            design::max_window_height()
        };
        let (id, open) = window::open(window_settings(height));
        self.window = Some(id);
        open.map(Message::WindowOpened)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // Both sleep until an event arrives: no wake-up while hidden.
        let mut subscriptions = vec![
            event::listen_with(on_event),
            external::subscription().map(Message::External),
        ];
        // A frame is only requested right after a show (to measure it), never
        // at rest.
        if self.show_requested.is_some() {
            subscriptions.push(window::frames().map(|_| Message::Frame));
        }
        // Development screenshots wait for the next frame, so the view is up to date.
        if self.dev.shot_pending {
            subscriptions.push(window::frames().map(|_| Message::Frame));
        }
        Subscription::batch(subscriptions)
    }

    fn search(&mut self, value: String) -> Task<Message> {
        if !value.is_empty() {
            // Typing leaves any screen.
            self.screen = None;
            self.screen_rows.clear();
        }
        self.back = None;
        self.input = value;
        self.pending_confirm = None;
        self.pending_delete = None;
        self.favorite_selected = None;
        self.favorite_flash = None;
        self.completions.clear();
        self.cancel.cancel();
        self.cancel = CancellationToken::new();
        self.query_seq += 1;

        let query = self.query(&self.input);
        if query.filter == Some(ProviderKind::Command) {
            // Flair's own commands: computed at once, no search needed.
            let portable = std::env::current_exe().is_ok_and(|exe| {
                flair_platform::install::location(&exe)
                    == flair_platform::install::Location::Portable
            });
            let snippets = self
                .sources
                .as_ref()
                .map(|s| s.snippets_provider(&self.config));
            let macros = self
                .sources
                .as_ref()
                .map(|s| s.macros_provider(&self.i18n, &self.config));
            let vault = self.vault_state();
            let cx = crate::commands::Context {
                i18n: &self.i18n,
                words: &self.words,
                config: &self.config,
                languages: &self.languages,
                portable,
                update_available: self.update_available.as_deref(),
                snippets: snippets.as_ref(),
                macros: macros.as_ref(),
                vault: Some(&vault),
                example: None,
            };
            let rows = crate::commands::rows(&query.text, &cx);
            self.completions = rows.iter().map(|r| r.completion.clone()).collect();
            self.results = rows.into_iter().map(|r| r.item).collect();
            self.selected = 0;
            self.update_preview();
            self.dev.shot_pending = self.dev.screenshot.is_some() && self.dev.ready;
            return Task::batch([self.resize(), self.scroll_to(0.0)]);
        }
        self.end_preview();
        // `=` alone shows the calculation history, `*` alone the accounts;
        // otherwise nothing to search.
        let lists = matches!(
            query.filter,
            Some(ProviderKind::Calculator | ProviderKind::Vault)
        );
        if query.is_empty() && !lists {
            self.results.clear();
            self.last_calc = None;
            self.selected = 0;
            self.read_notice();
            return self.resize();
        }
        let reread = if query.filter == Some(ProviderKind::Vault) {
            self.look_at_vault()
        } else {
            Task::none()
        };
        let provider = Arc::clone(&self.provider);
        let token = self.cancel.clone();
        let seq = self.query_seq;
        let results = Task::perform(
            async move { provider.query(&query, &token) },
            move |results| Message::Results(seq, results),
        );
        Task::batch([results, reread])
    }

    /// What a text searches, with the prefixes of the configuration.
    fn query(&self, text: &str) -> Query {
        Query::parse_with(text, self.config.providers.vault)
    }

    fn on_key(&mut self, key: &Key, physical: Physical, modifiers: Modifiers) -> Task<Message> {
        if self.args.is_some() {
            return self.args_key(key, modifiers);
        }
        if self.vault.gate.is_some() {
            return self.gate_key(key, modifiers);
        }
        if self.vault.generator.is_some() {
            return self.generator_key(key, physical, modifiers);
        }
        if self.vault.editor.is_some() {
            return self.account_key(key, physical, modifiers);
        }
        let back_key = matches!(key.as_ref(), Key::Named(Named::Escape | Named::ArrowLeft))
            && !modifiers.control()
            && !modifiers.shift()
            && !modifiers.alt();
        if back_key && self.back.is_some() {
            return self.go_back();
        }
        if let Some(e) = self.editor.as_deref() {
            if !e.guide {
                return self.editor_key(key, physical, modifiers);
            }
            // The guide, opened from the editor: `Escape` or `←` goes back
            // to it.
            if back_key {
                return self.close_guide();
            }
        }
        if let Some(task) = self.on_favorites_key(key, physical, modifiers) {
            return task;
        }
        let ctrl = modifiers.control();
        let len = self.rows().len();
        if vault::is_paste(key, physical, modifiers) && self.account_selected() {
            let item = self.rows()[self.selected].clone();
            return self.type_account(&item, key, modifiers.shift());
        }
        match key.as_ref() {
            Key::Named(Named::ArrowDown) => self.select(self.selected.saturating_add(1)),
            Key::Named(Named::ArrowUp) => self.select(self.selected.saturating_sub(1)),
            Key::Character("n") if ctrl => self.select(self.selected.saturating_add(1)),
            Key::Character("p") if ctrl => self.select(self.selected.saturating_sub(1)),
            Key::Named(Named::Enter) if len > 0 => self.activate(self.selected, which(modifiers)),
            Key::Character("f" | "F") if ctrl && len > 0 => self.toggle_favorite(self.selected),
            Key::Named(Named::Tab) => self.complete(),
            Key::Named(Named::Delete) if ctrl && len > 0 => self.delete_saved(self.selected),
            Key::Character("e" | "E") if ctrl && len > 0 => self.edit_snippet(self.selected, false),
            Key::Character("d" | "D") if ctrl && len > 0 => self.edit_snippet(self.selected, true),
            Key::Character("c") if ctrl && len > 0 => {
                let item = &self.rows()[self.selected];
                if item.provider == ProviderKind::Vault {
                    let item = item.clone();
                    return self.copy_account(&item);
                }
                // A snippet is evaluated when used: same path as its copy.
                if item.provider == ProviderKind::Snippet
                    && let Some(id) = flair_providers::snippets::snippet_id(&item.id)
                {
                    let (row, id) = (item.id.clone(), id.to_owned());
                    self.explain_copy = false;
                    return self.use_snippet(&row, &id, SnippetMode::Copy);
                }
                iced::clipboard::write(item.copy_text())
            }
            Key::Named(Named::Escape) => {
                if self.input.is_empty() && self.screen.is_some() {
                    self.set_screen(None)
                } else if self.input.is_empty() {
                    self.hide()
                } else {
                    // The text field drops its focus on Escape: take it back.
                    Task::batch([
                        self.search(String::new()),
                        operation::focus(Id::new(INPUT_ID)),
                    ])
                }
            }
            // Ctrl+1…9 by physical key, so it works on AZERTY keyboards too
            // (where the digit row types & é " ' ( - è _ ç).
            _ if ctrl => match digit(physical) {
                Some(n) if n <= len => self.activate(n - 1, Which::Primary),
                _ => Task::none(),
            },
            _ => Task::none(),
        }
    }

    /// Back to the search a screen was opened from, on the same row.
    fn go_back(&mut self) -> Task<Message> {
        // A download is not left half-way.
        if matches!(self.screen, Some(Screen::Downloading { .. })) {
            return Task::none();
        }
        let Some(back) = self.back.take() else {
            return Task::none();
        };
        self.screen = None;
        self.screen_rows.clear();
        let searched = self.search(back.query);
        let selected = self.select(back.selected);
        Task::batch([searched, selected, operation::focus(Id::new(INPUT_ID))])
    }

    fn select(&mut self, index: usize) -> Task<Message> {
        let len = self.rows().len();
        if len == 0 {
            return Task::none();
        }
        self.selected = index.min(len - 1);
        self.pending_confirm = None;
        self.pending_delete = None;
        self.favorite_flash = None;
        self.update_preview();
        self.ensure_visible()
    }

    /// Keys of the favorites bar, while nothing is listed. `None`: not for
    /// the bar (typing goes on in the field).
    fn on_favorites_key(
        &mut self,
        key: &Key,
        physical: Physical,
        modifiers: Modifiers,
    ) -> Option<Task<Message>> {
        if !self.rows().is_empty() || self.screen.is_some() {
            return None;
        }
        let ctrl = modifiers.control();
        // `Ctrl+1…9` launch a favorite whenever the bar is shown.
        if ctrl
            && self.favorites_shown()
            && let Some(n) = digit(physical)
        {
            return Some(self.launch_favorite(n - 1, Which::Primary));
        }
        let Some(selected) = self.favorite_selected else {
            // Closed (or only shown under the pointer): an arrow opens it.
            // `←` and `→` only in an empty field, where they move nothing.
            let empty = self.input.is_empty();
            let last = match key.as_ref() {
                Key::Named(Named::ArrowDown) => false,
                Key::Named(Named::ArrowRight) if empty => false,
                Key::Named(Named::ArrowLeft) if empty => true,
                _ => return None,
            };
            self.refresh_favorites();
            let len = self.favorite_items.len();
            self.favorite_selected = Some(if last { len.saturating_sub(1) } else { 0 });
            return Some(self.resize());
        };
        let len = self.favorite_items.len();
        let task = match key.as_ref() {
            // `Ctrl+←` / `Ctrl+→` move the selected favorite in the bar.
            Key::Named(Named::ArrowLeft) if ctrl => self.move_favorite(selected, false),
            Key::Named(Named::ArrowRight) if ctrl => self.move_favorite(selected, true),
            Key::Named(Named::ArrowLeft) => {
                self.favorite_selected = Some(selected.saturating_sub(1));
                Task::none()
            }
            Key::Named(Named::ArrowRight) => {
                self.favorite_selected = Some((selected + 1).min(len.saturating_sub(1)));
                Task::none()
            }
            Key::Named(Named::ArrowDown) => Task::none(),
            Key::Named(Named::ArrowUp | Named::Escape) => {
                self.favorite_selected = None;
                // The text field drops its focus on Escape: take it back.
                Task::batch([self.resize(), operation::focus(Id::new(INPUT_ID))])
            }
            Key::Named(Named::Enter) => self.launch_favorite(selected, which(modifiers)),
            Key::Character("f" | "F") if ctrl => self.remove_favorite(selected),
            _ => return None,
        };
        Some(task)
    }

    /// The favorites bar shows under the field when nothing is listed:
    /// opened with the keyboard, or while the pointer is over the window
    /// (if there are favorites).
    fn favorites_shown(&self) -> bool {
        self.screen.is_none()
            && self.rows().is_empty()
            && (self.favorite_selected.is_some()
                || (self.pointer_inside && !self.favorite_items.is_empty()))
    }

    /// Resolves the favorite ids into rows (apps uninstalled are skipped),
    /// keeping the keyboard selection on an existing one.
    fn refresh_favorites(&mut self) {
        self.favorite_items = self.provider.items(self.favorites.ids());
        let last = self.favorite_items.len().saturating_sub(1);
        if let Some(selected) = &mut self.favorite_selected {
            *selected = (*selected).min(last);
        }
        if self.favorite_hovered.is_some_and(|h| h > last) {
            self.favorite_hovered = None;
        }
        self.update_icon_handles();
    }

    /// Renderer handles for the app icons of the results and the bar.
    /// Monochrome icons: no handle, the generic tinted icon is drawn.
    pub(super) fn update_icon_handles(&mut self) {
        if self.config.theme.icons == flair_core::settings::config::IconStyle::Color {
            let apps = self
                .editor
                .as_deref()
                .and_then(|e| e.macro_part.as_ref())
                .and_then(|m| m.apps.as_ref())
                .map(|a| a.items.as_slice())
                .unwrap_or_default();
            self.icon_handles
                .update(self.results.iter().chain(&self.favorite_items).chain(apps));
        } else {
            self.icon_handles.update([]);
        }
    }

    fn launch_favorite(&mut self, index: usize, which: Which) -> Task<Message> {
        match self.favorite_items.get(index).cloned() {
            Some(item) => self.activate_item(item, which),
            None => Task::none(),
        }
    }

    /// `Ctrl+F` on an app row: adds it to the bar or removes it.
    fn toggle_favorite(&mut self, index: usize) -> Task<Message> {
        let showing_results = std::ptr::eq(self.rows().as_ptr(), self.results.as_ptr());
        if showing_results
            && let Some(item) = self.rows().get(index)
            && matches!(item.provider, ProviderKind::Snippet | ProviderKind::Macro)
        {
            let id = item.id.clone();
            return self.toggle_pin(id);
        }
        let Some(item) = self
            .rows()
            .get(index)
            .filter(|item| showing_results && item.provider == ProviderKind::App)
        else {
            return Task::none();
        };
        let id = item.id.clone();
        let toggled = self.favorites.toggle(&id);
        tracing::info!(%id, ?toggled, "favorite");
        self.refresh_favorites();
        if toggled == Toggled::Full {
            let hint = self
                .i18n
                .t_args("favorites-full", &[("max", &MAX_FAVORITES.to_string())]);
            if let Some(row) = self.results.get_mut(index) {
                row.subtitle = Some(hint);
            }
            return Task::none();
        }
        // A short confirmation on the row, gone after a moment.
        self.flash_seq += 1;
        let seq = self.flash_seq;
        self.favorite_flash = Some(FavoriteFlash {
            id,
            added: toggled == Toggled::Added,
            snippet: false,
            message: None,
            seq,
        });
        after(FAVORITE_FLASH, Message::FavoriteFlashEnd(seq))
    }

    /// `Ctrl+F` on a snippet or a macro: pins it (first in `> snippets` or
    /// `> macros`) or unpins it.
    fn toggle_pin(&mut self, row_id: String) -> Task<Message> {
        let pinned = if let Some(id) = flair_providers::snippets::snippet_id(&row_id) {
            self.snippets
                .store()
                .and_then(|mut store| store.toggle_pin(id))
        } else if let Some(id) = flair_providers::macros::macro_id(&row_id) {
            self.macros
                .store()
                .and_then(|mut store| store.toggle_pin(id))
        } else {
            None
        };
        let Some(pinned) = pinned else {
            return Task::none();
        };
        tracing::info!(id = %row_id, pinned, "pin");
        self.flash_seq += 1;
        let seq = self.flash_seq;
        self.favorite_flash = Some(FavoriteFlash {
            id: row_id,
            added: pinned,
            snippet: true,
            message: None,
            seq,
        });
        after(FAVORITE_FLASH, Message::FavoriteFlashEnd(seq))
    }

    /// `Ctrl+Delete` on a snippet or a macro, twice: deletes it (`> undo`
    /// restores it).
    fn delete_saved(&mut self, index: usize) -> Task<Message> {
        let Some(item) = self.rows().get(index) else {
            return Task::none();
        };
        let hint = match item.provider {
            ProviderKind::Snippet => "snippet-delete-again",
            ProviderKind::Macro => "macro-delete-again",
            ProviderKind::Vault => {
                let item = item.clone();
                return self.recycle_account(&item);
            }
            _ => return Task::none(),
        };
        let row_id = item.id.clone();
        if self.pending_delete.as_deref() != Some(row_id.as_str()) {
            let hint = self.i18n.t(hint);
            if let Some(row) = self.results.iter_mut().find(|r| r.id == row_id) {
                row.subtitle = Some(hint);
            }
            self.pending_delete = Some(row_id);
            return Task::none();
        }
        self.pending_delete = None;
        if let Some(id) = flair_providers::snippets::snippet_id(&row_id) {
            let removed = self.snippets.store().and_then(|mut store| store.remove(id));
            if removed.is_some() {
                tracing::info!(%id, "snippet deleted");
                self.record_undo(Undo::Snippet);
                self.sync_expansion();
            }
        } else if let Some(id) = flair_providers::macros::macro_id(&row_id) {
            let removed = self.macros.store().and_then(|mut store| store.remove(id));
            if removed.is_some() {
                tracing::info!(%id, "macro deleted");
                self.record_undo(Undo::Macro);
                let hotkeys = self.sync_macro_hotkeys();
                return Task::batch([hotkeys, self.search(self.input.clone())]);
            }
        }
        // The list again, without it.
        self.search(self.input.clone())
    }

    /// Remembers a change for `> undo`: the last one of each kind, most
    /// recent last.
    fn record_undo(&mut self, change: Undo) {
        self.undo.retain(|u| {
            // Reading the files again forgets the deleted snippet or macro.
            !matches!(u, Undo::Snippet | Undo::Macro)
                && std::mem::discriminant(u) != std::mem::discriminant(&change)
        });
        self.undo.push(change);
    }

    /// `> undo` after deleting a snippet.
    fn undo_delete_snippet(&mut self) -> Option<String> {
        let name = {
            let mut store = self.snippets.store()?;
            let id = store.undo_remove()?;
            tracing::info!(%id, "snippet restored");
            store.get(&id)?.name.clone()
        };
        self.sync_expansion();
        Some(name)
    }

    /// `> undo` after deleting a macro.
    fn undo_delete_macro(&mut self) -> Option<String> {
        let name = {
            let mut store = self.macros.store()?;
            let id = store.undo_remove()?;
            tracing::info!(%id, "macro restored");
            store.get(&id)?.name.clone()
        };
        // A refusal is said by its row and notified.
        let _ = self.sync_macro_hotkeys();
        Some(name)
    }

    /// Swaps the favorite at `index` with its neighbor; the selection follows.
    fn move_favorite(&mut self, index: usize, right: bool) -> Task<Message> {
        let target = if right {
            index + 1
        } else if let Some(target) = index.checked_sub(1) {
            target
        } else {
            return Task::none();
        };
        let (Some(a), Some(b)) = (
            self.favorite_items.get(index),
            self.favorite_items.get(target),
        ) else {
            return Task::none();
        };
        let (a, b) = (a.id.clone(), b.id.clone());
        if self.favorites.swap(&a, &b) {
            self.favorite_items.swap(index, target);
            self.favorite_selected = Some(target);
            self.favorite_hovered = None;
        }
        Task::none()
    }

    /// `Ctrl+F` on a favorite of the bar.
    fn remove_favorite(&mut self, index: usize) -> Task<Message> {
        if let Some(item) = self.favorite_items.get(index) {
            let id = item.id.clone();
            self.favorites.remove(&id);
            tracing::info!(%id, "favorite removed");
        }
        self.refresh_favorites();
        self.resize()
    }

    /// Scrolls the list so the selected row is visible.
    fn ensure_visible(&self) -> Task<Message> {
        let heights: Vec<f32> = self.rows().iter().map(view::row_height).collect();
        let top: f32 = heights[..self.selected].iter().sum();
        let bottom = top + heights[self.selected];
        let viewport =
            design::list_viewport_height(heights.iter().copied()) - 2.0 * design::LIST_PADDING;
        if top < self.scroll_offset {
            self.scroll_to(top)
        } else if bottom > self.scroll_offset + viewport {
            self.scroll_to(bottom - viewport)
        } else {
            Task::none()
        }
    }

    fn scroll_to(&self, y: f32) -> Task<Message> {
        operation::scroll_to(
            Id::new(LIST_ID),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
        )
    }

    /// `Tab`: fills the field with the selected result (its path for files).
    fn complete(&mut self) -> Task<Message> {
        let Some(item) = self.rows().get(self.selected) else {
            return Task::none();
        };
        let showing_results = std::ptr::eq(self.rows().as_ptr(), self.results.as_ptr());
        let command_completion = showing_results
            .then(|| self.completions.get(self.selected).cloned().flatten())
            .flatten();
        let text = match (item.provider, item.primary_action()) {
            (ProviderKind::File, _) => file_completion(&item.copy_text(), &self.input),
            // Commands keep their `>` prefix: `> ver` + Tab gives `> version`.
            // `> snippets #tr` + Tab completes the tag.
            (
                ProviderKind::Command
                | ProviderKind::System
                | ProviderKind::Snippet
                | ProviderKind::Macro,
                _,
            ) if command_completion.is_some() => command_completion.unwrap_or_default(),
            // Information rows (notices, statistics) cannot be completed.
            (ProviderKind::Command, None) => return Task::none(),
            // The accounts keep their prefix.
            (ProviderKind::Vault, Some(Action::Vault { .. })) => format!("* {}", item.title),
            (ProviderKind::Vault, _) => return Task::none(),
            _ => item.title.clone(),
        };
        Task::batch([
            self.search(text),
            operation::move_cursor_to_end(Id::new(INPUT_ID)),
        ])
    }

    fn activate(&mut self, index: usize, which: Which) -> Task<Message> {
        match self.rows().get(index).cloned() {
            Some(item) => self.activate_item(item, which),
            None => Task::none(),
        }
    }

    fn activate_item(&mut self, item: ResultItem, which: Which) -> Task<Message> {
        // Apart: neither logged nor counted.
        if item.provider == ProviderKind::Vault {
            return self.activate_vault(&item, which);
        }
        let action = match which {
            Which::Primary => item.primary_action(),
            Which::Secondary => item.secondary_action().or(item.primary_action()),
            // `Alt+Enter`: the raw value (calculator: third action).
            Which::Raw => item.actions.get(2).or(item.primary_action()),
        };
        let Some(action) = action.cloned() else {
            return Task::none();
        };
        // Shut down, restart, log out, empty the trash, clear the history:
        // a second `Enter` confirms.
        if crate::commands::needs_confirmation(&action)
            && self.pending_confirm.as_deref() != Some(item.id.as_str())
        {
            let id = item.id.clone();
            let hint = self.i18n.t("confirm-again");
            if let Some(row) = self.results.iter_mut().find(|r| r.id == id) {
                row.subtitle = Some(hint);
            }
            self.pending_confirm = Some(id);
            return Task::none();
        }
        self.pending_confirm = None;
        self.pending_delete = None;
        tracing::info!(id = %item.id, ?action, "activate");
        // Copied calculations go to the history (`=` alone lists them).
        if item.provider == ProviderKind::Calculator
            && matches!(action, Action::CopyToClipboard { .. })
            && let Some(sources) = &self.sources
        {
            let typed = self.query(&self.input).text;
            let input = if typed.is_empty() {
                item.subtitle.clone().unwrap_or_default()
            } else {
                typed
            };
            sources.record_calculation(&input);
        }
        if matches!(
            action,
            Action::Launch { .. } | Action::LaunchAsAdmin { .. } | Action::Open { .. }
        ) && let Some(sources) = &self.sources
        {
            sources.record_launch(&item.id);
        }
        match action {
            Action::CopyToClipboard { text } => {
                let text = if which == Which::Raw {
                    text.replace(',', ".")
                } else {
                    text
                };
                Task::batch([iced::clipboard::write(text), self.hide()])
            }
            Action::Open { path } => {
                open(&path);
                self.hide()
            }
            Action::RevealInFolder { path } => {
                if let Err(e) = flair_platform::open::reveal_path(&path) {
                    tracing::error!(path = %path.display(), "cannot show in its folder: {e}");
                }
                self.hide()
            }
            Action::OpenUrl { url } => {
                open(std::path::Path::new(&url));
                self.hide()
            }
            Action::Internal { command } => self.run_command(&command),
            Action::Snippet { id, mode } => {
                self.explain_copy = self.explains_copy(which);
                self.use_snippet(&item.id, &id, mode)
            }
            Action::Macro { id } => self.run_macro(&id),
            // Only in the rows of the vault, above.
            Action::Vault { .. } | Action::VaultScreen(_) => Task::none(),
            Action::Launch { target } => {
                launch(target, false);
                self.hide()
            }
            Action::LaunchAsAdmin { target } => {
                launch(target, true);
                self.hide()
            }
            Action::SystemCommand(command) => {
                // Off the interface thread: logind or the shell may take time.
                std::thread::spawn(move || {
                    if let Err(e) = flair_platform::system::run(command) {
                        tracing::error!(?command, "system command failed: {e}");
                    }
                });
                self.hide()
            }
        }
    }

    /// While a calculation is being typed (`5h36 + 6`), an input that does
    /// not compute yet keeps the last valid result, greyed.
    fn keep_last_calc(&mut self) {
        let text = self.query(&self.input).text;
        let main = flair_providers::calc::MAIN_ID;
        if let Some(item) = self.results.iter().find(|r| r.id == main) {
            // An error (`Cannot divide by zero`) is shown, never kept.
            if !item.actions.is_empty() {
                self.last_calc = Some((text, item.clone()));
            }
            return;
        }
        let continues = self.last_calc.as_ref().is_some_and(|(previous, _)| {
            text.starts_with(previous.as_str()) && text.len() > previous.len()
        });
        if continues && flair_providers::calc::looks_like_calculation(&text) {
            if let Some((_, item)) = &self.last_calc {
                let mut stale = item.clone();
                stale.id = flair_providers::calc::STALE_ID.into();
                self.results.insert(0, stale);
            }
        } else {
            self.last_calc = None;
        }
    }

    /// Hides the window. Flair keeps running in the background.
    fn hide(&mut self) -> Task<Message> {
        if !self.visible {
            return Task::none();
        }
        tracing::debug!("hide");
        self.visible = false;
        crate::stats::set_visible(false);
        self.cancel.cancel();
        self.show_requested = None;
        self.info_rows.clear();
        // Results of actions are not shown again; ongoing ones keep their screen.
        if matches!(self.screen, Some(Screen::Rows(_))) {
            self.screen = None;
            self.screen_rows.clear();
        }
        self.back = None;
        self.hovered = None;
        self.ctrl_held = false;
        self.held_key = None;
        self.pending_confirm = None;
        self.pending_delete = None;
        self.pointer_inside = false;
        self.favorite_selected = None;
        self.favorite_hovered = None;
        self.favorite_flash = None;
        self.args = None;
        // The accounts are not shown again to whoever looks at the screen.
        let accounts = self.is_vault_query();
        self.vault_hidden();
        if let Some(e) = self.editor.as_deref_mut() {
            e.guide = false;
            e.picker = None;
        }
        self.end_preview();
        self.schedule_release();
        if !self.config.keep_last_query || accounts {
            self.input.clear();
            self.results.clear();
            self.last_calc = None;
        }
        // Development screenshots: one capture, then quit.
        if self.dev.screenshot.is_some() {
            return iced::exit();
        }
        let Some(id) = self.window else {
            return Task::none();
        };
        if crate::platform_window::can_hide() {
            window::set_mode(id, window::Mode::Hidden)
        } else {
            self.window = None;
            window::close(id)
        }
    }

    /// Height of the visible frame for the current rows.
    /// Previews the setting of the selected row when it only changes the
    /// look (`> config theme.mode dark`); `Enter` keeps it, anything else
    /// goes back.
    fn update_preview(&mut self) {
        let command = std::ptr::eq(self.rows().as_ptr(), self.results.as_ptr())
            .then(|| self.results.get(self.selected))
            .flatten()
            .and_then(|row| match row.primary_action() {
                Some(Action::Internal { command }) => Some(command.clone()),
                _ => None,
            });
        // A theme of `> thème`, listed or being created.
        if let Some(theme) = command
            .as_deref()
            .and_then(crate::commands::theme::previewed)
        {
            self.tokens = theme.tokens();
            self.previewing = true;
            return;
        }
        let preview = command
            .as_deref()
            .and_then(crate::commands::settings::decode_set)
            .filter(|(key, _)| crate::commands::settings::PREVIEWED.contains(&key.as_str()))
            .and_then(|(key, value)| {
                crate::commands::settings::with_value(&self.config, &key, &value)
            });
        match preview {
            Some(config) => {
                self.tokens = crate::themes::active(&config).tokens();
                #[allow(clippy::cast_possible_truncation)]
                {
                    self.opacity = config.theme.opacity as f32;
                }
                self.previewing = true;
            }
            None => self.end_preview(),
        }
    }

    /// The look of the configuration (theme, system preference, opacity),
    /// and the tray icon in its color.
    fn apply_look(&mut self) {
        self.previewing = false;
        self.tokens = crate::themes::active(&self.config).tokens();
        #[allow(clippy::cast_possible_truncation)]
        {
            self.opacity = self.config.theme.opacity as f32;
        }
        if let Some(tray) = &mut self.services.tray
            && let Ok(icon) = crate::services::tray_icon(&self.config, &self.tokens)
        {
            tray.set_icon(icon);
        }
    }

    /// One wake-up, `trim_memory_after` seconds after hiding (0: never).
    fn schedule_release(&mut self) {
        self.hides += 1;
        let delay = self.config.resources.trim_memory_after;
        if delay == 0 || self.dev.screenshot.is_some() {
            return;
        }
        let hide = self.hides;
        let spawned = std::thread::Builder::new()
            .name("release-memory".into())
            .spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(u64::from(delay)));
                crate::external::send(External::Release(hide));
            });
        if let Err(e) = spawned {
            tracing::debug!(error = %e, "cannot schedule the memory release");
        }
    }

    /// Hidden for a while: caches emptied, memory given back to the system.
    fn release_memory(&mut self) {
        let before = flair_platform::memory::resident_bytes();
        self.icon_handles = view::IconHandles::default();
        if !self.config.keep_last_query {
            self.results = Vec::new();
            self.completions = Vec::new();
        }
        self.screen_rows.shrink_to_fit();
        flair_platform::memory::release(self.config.resources.efficiency_mode);
        let after = flair_platform::memory::resident_bytes();
        tracing::info!(
            before_mb = before.map(|b| b / 1_048_576),
            after_mb = after.map(|b| b / 1_048_576),
            "memory released"
        );
    }

    /// Back to the look of the configuration.
    fn end_preview(&mut self) {
        if self.previewing {
            self.tokens = crate::themes::active(&self.config).tokens();
            #[allow(clippy::cast_possible_truncation)]
            {
                self.opacity = self.config.theme.opacity as f32;
            }
            self.previewing = false;
        }
    }

    fn frame_height(&self) -> f32 {
        if self.args.is_some() {
            self.args_height()
        } else if let Some(gate) = self.vault.gate.as_deref() {
            self.gate_height(gate)
        } else if let Some(page) = self.vault.generator.as_deref() {
            self.generator_height(page)
        } else if self.vault.editor.is_some() {
            design::max_window_height()
        } else if self.editor.as_deref().is_some_and(|e| !e.guide) {
            // Fixed: the window does not jump while typing.
            design::max_window_height()
        } else if self.favorites_shown() {
            design::favorites_window_height()
        } else {
            design::window_height(self.rows().iter().map(view::row_height))
        }
    }

    fn resize(&self) -> Task<Message> {
        let Some(id) = self.window else {
            return Task::none();
        };
        if !crate::platform_window::can_resize() {
            // Fixed-size window: the view draws the frame at the right height.
            return Task::none();
        }
        window::resize(id, Size::new(design::WINDOW_WIDTH, self.frame_height()))
    }
}

/// Keyboard and window events, filtered without capturing state.
fn on_event(event: Event, _status: event::Status, _window: window::Id) -> Option<Message> {
    crate::stats::count_wakeup();
    match event {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) => Some(Message::Key(key, physical_key, modifiers)),
        Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
            Some(Message::ModifiersChanged(modifiers))
        }
        Event::Window(window::Event::Focused) => Some(Message::WindowFocused),
        Event::Window(window::Event::Unfocused) => Some(Message::WindowUnfocused),
        Event::Window(window::Event::CloseRequested) => Some(Message::CloseRequested),
        Event::Mouse(mouse::Event::CursorEntered) => Some(Message::Pointer(true)),
        Event::Mouse(mouse::Event::CursorLeft) => Some(Message::Pointer(false)),
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            Some(Message::MousePressed)
        }
        _ => None,
    }
}

/// `message` after `delay`, from a short-lived thread: nothing wakes up
/// later than that, and no timer runs at rest.
fn after(delay: std::time::Duration, message: Message) -> Task<Message> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("delay".into())
        .spawn(move || {
            std::thread::sleep(delay);
            let _ = tx.send(());
        });
    match spawned {
        Ok(_) => Task::perform(rx, move |_| message),
        Err(e) => {
            tracing::debug!(error = %e, "cannot start a delay");
            Task::none()
        }
    }
}

/// A search to come back to (see `Flair::back`).
#[derive(Debug, Clone)]
struct Back {
    query: String,
    selected: usize,
}

/// Which action `Enter` runs: `Ctrl` the secondary one, `Alt` the raw value.
fn which(modifiers: Modifiers) -> Which {
    if modifiers.control() {
        Which::Secondary
    } else if modifiers.alt() {
        Which::Raw
    } else {
        Which::Primary
    }
}

/// Digit 1–9 of a physical key (main row or numeric keypad).
fn digit(physical: Physical) -> Option<usize> {
    let Physical::Code(code) = physical else {
        return None;
    };
    Some(match code {
        Code::Digit1 | Code::Numpad1 => 1,
        Code::Digit2 | Code::Numpad2 => 2,
        Code::Digit3 | Code::Numpad3 => 3,
        Code::Digit4 | Code::Numpad4 => 4,
        Code::Digit5 | Code::Numpad5 => 5,
        Code::Digit6 | Code::Numpad6 => 6,
        Code::Digit7 | Code::Numpad7 => 7,
        Code::Digit8 | Code::Numpad8 => 8,
        Code::Digit9 | Code::Numpad9 => 9,
        _ => return None,
    })
}

/// Rows explaining configuration problems (shown while the field is empty).
fn notices_for(i18n: &I18n, issues: &[ConfigIssue]) -> Vec<ResultItem> {
    issues
        .iter()
        .enumerate()
        .map(|(i, issue)| {
            let detail = match issue {
                ConfigIssue::Io(e) => i18n.t_args("config-error-io", &[("error", e)]),
                ConfigIssue::Syntax {
                    line: Some(line),
                    message,
                } => i18n.t_args(
                    "config-error-syntax-line",
                    &[("line", &line.to_string()), ("error", message)],
                ),
                ConfigIssue::Syntax { message, .. } => {
                    i18n.t_args("config-error-syntax", &[("error", message)])
                }
                ConfigIssue::InvalidValue { key, error } => i18n.t_args(
                    "config-error-invalid",
                    &[("key", key), ("error", &i18n.value_error(error))],
                ),
                ConfigIssue::UnknownKey(key) => {
                    i18n.t_args("config-error-unknown", &[("key", key)])
                }
            };
            ResultItem {
                id: format!("notice:{i}"),
                title: i18n.t("config-error-title"),
                subtitle: Some(detail),
                icon: IconSource::Builtin(BuiltinIcon::Settings),
                score: 0.0,
                match_indices: vec![],
                actions: vec![],
                provider: ProviderKind::Command,
            }
        })
        .collect()
}

/// Starts an application off the UI thread (the elevation prompt of Windows
/// may take a while); errors are logged.
fn launch(target: flair_core::LaunchTarget, elevated: bool) {
    let spawned = std::thread::Builder::new()
        .name("launch".into())
        .spawn(move || {
            if let Err(e) = flair_platform::apps::launch(&target, elevated) {
                tracing::error!(?target, elevated, "cannot launch: {e}");
            }
        });
    if let Err(e) = spawned {
        tracing::error!("cannot start a launch thread: {e}");
    }
}

/// Opens a file, folder or URL with the default application; errors are logged.
/// `Tab` on a file: its path, with `~` kept when typed, and a separator after
/// a folder so that the next `Tab` goes inside.
fn file_completion(path: &str, typed: &str) -> String {
    let mut text = path.to_owned();
    if typed.trim_start().starts_with('~')
        && let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_owned())
        && let Ok(rest) = std::path::Path::new(path).strip_prefix(&home)
    {
        text = if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
        };
    }
    if std::path::Path::new(path).is_dir() && !text.ends_with(['/', '\\']) {
        text.push(std::path::MAIN_SEPARATOR);
    }
    text
}

fn open(path: &std::path::Path) {
    if let Err(e) = flair_platform::open::open_path(path) {
        tracing::error!(path = %path.display(), "cannot open: {e}");
    }
}

/// Top-left corner placing the window centered, at 25 % of the height of the
/// screen under the mouse (logical coordinates). `None` where unknown.
fn position_under_mouse() -> Option<Point> {
    let area = flair_platform::window::cursor_work_area()?;
    #[allow(clippy::cast_precision_loss)]
    let (x, y, w, h) = (
        area.x as f32,
        area.y as f32,
        area.width as f32,
        area.height as f32,
    );
    let width = design::WINDOW_WIDTH * area.scale;
    Some(Point::new(
        (x + (w - width) / 2.0) / area.scale,
        (y + h * design::WINDOW_TOP_FRACTION) / area.scale,
    ))
}

/// Row explaining why the global shortcut is not available, if needed.
fn hotkey_notice(
    i18n: &I18n,
    config: &Config,
    config_path: &std::path::Path,
    wayland_hint: bool,
    error: Option<&HotkeyError>,
) -> Option<ResultItem> {
    let hotkey = config.hotkey.as_str();
    let open_config = Action::Open {
        path: config_path.to_owned(),
    };
    let (title, subtitle, action) = match error? {
        HotkeyError::Taken(_) => (
            i18n.t_args("hotkey-taken-title", &[("hotkey", hotkey)]),
            i18n.t("hotkey-taken-detail"),
            open_config,
        ),
        HotkeyError::Failed(_, e) => (
            i18n.t_args("hotkey-failed-title", &[("hotkey", hotkey)]),
            i18n.t_args("hotkey-failed-detail", &[("error", e)]),
            open_config,
        ),
        HotkeyError::DesktopConflict { hotkey, owner } => {
            return Some(desktop_conflict_row(i18n, hotkey, owner));
        }
        HotkeyError::Unsupported if wayland_hint => (
            i18n.t("hotkey-wayland-title"),
            i18n.t("hotkey-wayland-detail"),
            Action::CopyToClipboard {
                text: toggle_command(),
            },
        ),
        HotkeyError::Unsupported => return None,
    };
    Some(ResultItem {
        id: "notice:hotkey".into(),
        title,
        subtitle: Some(subtitle),
        icon: IconSource::Builtin(BuiltinIcon::Settings),
        score: 0.0,
        match_indices: vec![],
        actions: vec![action],
        provider: ProviderKind::Command,
    })
}

/// GNOME uses the key: offers to free it (nothing changes without Enter).
pub(crate) fn desktop_conflict_row(i18n: &I18n, hotkey: &str, owner: &str) -> ResultItem {
    ResultItem {
        id: "notice:hotkey".into(),
        title: i18n.t_args("hotkey-desktop-title", &[("hotkey", hotkey)]),
        subtitle: Some(i18n.t_args("hotkey-desktop-detail", &[("owner", owner)])),
        icon: IconSource::Builtin(BuiltinIcon::Settings),
        score: 0.0,
        match_indices: vec![],
        actions: vec![Action::Internal {
            command: format!("hotkey:free:{hotkey}"),
        }],
        provider: ProviderKind::Command,
    }
}

/// Command to bind to a desktop shortcut: `<path to flair> --toggle`.
fn toggle_command() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "flair".into());
    if exe.contains(' ') {
        format!("\"{exe}\" --toggle")
    } else {
        format!("{exe} --toggle")
    }
}

/// Statistics as information rows (title = value, subtitle = label).
fn stats_rows(i18n: &I18n, snapshot: &crate::stats::Snapshot) -> Vec<ResultItem> {
    crate::stats::lines(snapshot, i18n)
        .into_iter()
        .enumerate()
        .map(|(i, (label, value))| ResultItem {
            id: format!("stats:{i}"),
            title: value.clone(),
            subtitle: Some(label),
            icon: IconSource::Builtin(BuiltinIcon::Settings),
            score: 0.0,
            match_indices: vec![],
            actions: vec![Action::CopyToClipboard { text: value }],
            provider: ProviderKind::Command,
        })
        .collect()
}

fn window_settings(height: f32) -> window::Settings {
    window::Settings {
        size: Size::new(design::WINDOW_WIDTH, height),
        // Centered horizontally, at 25 % of the height of the primary screen.
        // Moved to the screen under the mouse when shown (where supported).
        position: window::Position::SpecificWith(|window, monitor| {
            Point::new(
                ((monitor.width - window.width) / 2.0).max(0.0),
                monitor.height * design::WINDOW_TOP_FRACTION,
            )
        }),
        // Shown once the OS animations are disabled (see `WindowReady`).
        visible: false,
        resizable: crate::platform_window::RESIZABLE,
        minimizable: false,
        decorations: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        platform_specific: crate::platform_window::settings(),
        ..window::Settings::default()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::mock::MockProvider;
    use flair_core::i18n::Lang;
    use flair_core::theme::builtin;

    pub fn init() -> Init {
        let i18n = Arc::new(I18n::new(Lang::Fr));
        Init {
            dev: Dev::default(),
            config: Config::default(),
            config_path: PathBuf::from("config.toml"),
            start_visible: true,
            wayland_hint: false,
            paths: flair_platform::paths::Paths::rooted(
                &std::env::temp_dir().join("flair-ui-tests"),
            ),
            initial: Initial::Search,
            messages: vec![],
            rolled_back: None,
            issues: vec![],
            broken_files: vec![],
            i18n: Arc::clone(&i18n),
            tokens: builtin::dark().tokens(),
            provider: Arc::new(MockProvider::new(i18n, 8)),
            sources: None,
            started: Instant::now(),
        }
    }

    pub fn app() -> Flair {
        let app = Flair::new(init(), Services::none()).0;
        assert!(app.visible);
        app
    }

    /// Types `text` and delivers the results synchronously.
    pub fn type_text(app: &mut Flair, text: &str) {
        let _ = app.update(Message::InputChanged(text.into()));
        let results = app
            .provider
            .query(&Query::parse(text), &CancellationToken::new());
        let _ = app.update(Message::Results(app.query_seq, results));
    }

    pub fn press(app: &mut Flair, key: Key, code: Code, modifiers: Modifiers) {
        let _ = app.update(Message::Key(key, Physical::Code(code), modifiers));
    }

    pub fn named(app: &mut Flair, named: Named, code: Code) {
        press(app, Key::Named(named), code, Modifiers::empty());
    }

    #[test]
    fn last_calculation_stays_greyed_while_typing() {
        let mut app = app();
        type_text(&mut app, "15% de 240");
        assert_eq!(app.results[0].id, flair_providers::calc::MAIN_ID);
        // Not a calculation yet: the last result stays, greyed.
        type_text(&mut app, "15% de 240 +");
        assert_eq!(app.results[0].id, flair_providers::calc::STALE_ID);
        assert_eq!(app.results[0].title, "36");
        // Another input: gone.
        type_text(&mut app, "firefox");
        assert!(
            app.results
                .iter()
                .all(|r| r.id != flair_providers::calc::STALE_ID)
        );
    }

    #[test]
    fn obsolete_results_are_ignored() {
        let mut app = app();
        let _ = app.update(Message::InputChanged("v".into()));
        let old_seq = app.query_seq;
        let _ = app.update(Message::InputChanged("vsc".into()));
        let stale = app
            .provider
            .query(&Query::parse("v"), &CancellationToken::new());
        let _ = app.update(Message::Results(old_seq, stale));
        assert!(app.results.is_empty(), "stale answer displayed");
        let fresh = app
            .provider
            .query(&Query::parse("vsc"), &CancellationToken::new());
        let _ = app.update(Message::Results(app.query_seq, fresh));
        assert_eq!(app.results[0].title, "Visual Studio Code");
    }

    #[test]
    fn new_query_cancels_the_previous_one() {
        let mut app = app();
        let _ = app.update(Message::InputChanged("v".into()));
        let first = app.cancel.clone();
        let _ = app.update(Message::InputChanged("vs".into()));
        assert!(first.is_cancelled());
        assert!(!app.cancel.is_cancelled());
    }

    #[test]
    fn arrows_and_ctrl_n_p_move_the_selection_within_bounds() {
        let mut app = app();
        type_text(&mut app, "vsc"); // app, file, web
        assert_eq!(app.results.len(), 3);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert_eq!(app.selected, 1);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert_eq!(app.selected, 2, "stops at the last row");
        press(
            &mut app,
            Key::Character("p".into()),
            Code::KeyP,
            Modifiers::CTRL,
        );
        assert_eq!(app.selected, 1);
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        assert_eq!(app.selected, 0, "stops at the first row");
        press(
            &mut app,
            Key::Character("n".into()),
            Code::KeyN,
            Modifiers::CTRL,
        );
        assert_eq!(app.selected, 1);
    }

    #[test]
    fn escape_clears_then_hides() {
        let mut app = app();
        type_text(&mut app, "vsc");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.input.is_empty());
        assert!(app.results.is_empty());
        assert!(app.visible, "first Escape only clears");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(!app.visible, "second Escape hides");
    }

    #[test]
    fn ctrl_digit_uses_the_physical_key_and_checks_bounds() {
        let mut app = app();
        type_text(&mut app, "vsc");
        // AZERTY: Ctrl + the "é" key is Ctrl+2.
        press(
            &mut app,
            Key::Character("é".into()),
            Code::Digit9,
            Modifiers::CTRL,
        );
        assert!(app.visible, "no 9th result: nothing happens");
        press(
            &mut app,
            Key::Character("é".into()),
            Code::Digit2,
            Modifiers::CTRL,
        );
        assert!(!app.visible, "2nd result launched, window hidden");
    }

    pub fn ctrl(app: &mut Flair, c: &str, code: Code) {
        press(app, Key::Character(c.into()), code, Modifiers::CTRL);
    }

    /// Adds the first result of `text` to the favorites with `Ctrl+F`.
    fn add_favorite(app: &mut Flair, text: &str) {
        type_text(app, text);
        ctrl(app, "f", Code::KeyF);
    }

    #[test]
    fn ctrl_f_toggles_the_selected_app_only() {
        let mut app = app();
        add_favorite(&mut app, "vsc");
        assert_eq!(app.favorites.ids(), ["app:Visual Studio Code"]);
        ctrl(&mut app, "f", Code::KeyF);
        assert!(app.favorites.ids().is_empty(), "a second Ctrl+F removes it");
        // A file is not an app: nothing happens.
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert_eq!(app.results[app.selected].provider, ProviderKind::File);
        ctrl(&mut app, "f", Code::KeyF);
        assert!(app.favorites.ids().is_empty());
    }

    #[test]
    fn ctrl_f_shows_a_short_confirmation_on_the_row() {
        let mut app = app();
        add_favorite(&mut app, "vsc");
        let flash = app.favorite_flash.clone().expect("confirmation");
        assert_eq!(flash.id, "app:Visual Studio Code");
        assert!(flash.added);
        ctrl(&mut app, "f", Code::KeyF);
        let removed = app.favorite_flash.clone().expect("confirmation");
        assert!(!removed.added);
        // The end of the first one does not hide the second one.
        let _ = app.update(Message::FavoriteFlashEnd(flash.seq));
        assert!(app.favorite_flash.is_some());
        let _ = app.update(Message::FavoriteFlashEnd(removed.seq));
        assert!(app.favorite_flash.is_none());
        // Moving or typing ends it at once.
        ctrl(&mut app, "f", Code::KeyF);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert!(app.favorite_flash.is_none());
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        ctrl(&mut app, "f", Code::KeyF);
        type_text(&mut app, "vs");
        assert!(app.favorite_flash.is_none());
    }

    #[test]
    fn arrows_open_and_drive_the_favorites_bar() {
        let mut app = app();
        add_favorite(&mut app, "vsc");
        add_favorite(&mut app, "firefox");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(
            app.input.is_empty() && !app.favorites_shown(),
            "hidden by default"
        );
        assert_eq!(app.frame_height(), design::window_height([]));

        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert!(app.favorites_shown());
        assert_eq!(app.favorite_selected, Some(0));
        assert_eq!(app.frame_height(), design::favorites_window_height());
        named(&mut app, Named::ArrowRight, Code::ArrowRight);
        named(&mut app, Named::ArrowRight, Code::ArrowRight);
        assert_eq!(app.favorite_selected, Some(1), "stops at the last one");
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert_eq!(app.favorite_selected, Some(0));

        // Escape closes the bar first, then hides the window.
        named(&mut app, Named::Escape, Code::Escape);
        assert!(!app.favorites_shown());
        assert!(app.visible);
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert_eq!(app.favorite_selected, Some(1), "← opens on the last one");
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        assert!(!app.favorites_shown(), "↑ closes it too");

        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::Enter, Code::Enter);
        assert!(!app.visible, "Enter launches the favorite and hides Flair");
    }

    #[test]
    fn typing_leaves_the_bar_and_ctrl_digit_launches_a_favorite() {
        let mut app = app();
        add_favorite(&mut app, "vsc");
        named(&mut app, Named::Escape, Code::Escape);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        type_text(&mut app, "fire");
        assert_eq!(app.favorite_selected, None);
        assert!(!app.favorites_shown());
        // Nothing found (web search disabled): the arrows open the bar again
        // (`←`/`→` only move the cursor of a non-empty field).
        let _ = app.update(Message::InputChanged("zzzz".into()));
        let _ = app.update(Message::Results(app.query_seq, vec![]));
        named(&mut app, Named::ArrowRight, Code::ArrowRight);
        assert!(!app.favorites_shown());
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert!(app.favorites_shown());
        ctrl(&mut app, "&", Code::Digit1);
        assert!(!app.visible, "Ctrl+1 launches the first favorite");
    }

    #[test]
    fn the_pointer_shows_the_bar_when_there_are_favorites() {
        let mut app = app();
        let _ = app.update(Message::Pointer(true));
        assert!(!app.favorites_shown(), "no favorites: nothing to show");
        add_favorite(&mut app, "vsc");
        assert!(!app.favorites_shown(), "results listed");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.favorites_shown());
        let _ = app.update(Message::Pointer(false));
        assert!(!app.favorites_shown());
        let _ = app.update(Message::Pointer(true));
        let _ = app.update(Message::LaunchFavorite(0));
        assert!(!app.visible, "a click launches it");
    }

    #[test]
    fn the_bar_without_favorites_explains_how_to_add_one() {
        let mut app = app();
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert!(app.favorites_shown());
        assert!(app.favorite_items.is_empty());
        named(&mut app, Named::Enter, Code::Enter);
        assert!(app.visible, "nothing to launch");
    }

    #[test]
    fn ctrl_arrows_move_the_selected_favorite() {
        let mut app = app();
        for name in ["vsc", "firefox", "terminal"] {
            add_favorite(&mut app, name);
        }
        named(&mut app, Named::Escape, Code::Escape);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        let ctrl_arrow = |app: &mut Flair, named: Named, code: Code| {
            press(app, Key::Named(named), code, Modifiers::CTRL);
        };
        ctrl_arrow(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert_eq!(app.favorite_selected, Some(0), "already the first one");
        ctrl_arrow(&mut app, Named::ArrowRight, Code::ArrowRight);
        ctrl_arrow(&mut app, Named::ArrowRight, Code::ArrowRight);
        ctrl_arrow(&mut app, Named::ArrowRight, Code::ArrowRight);
        assert_eq!(app.favorite_selected, Some(2), "the selection follows");
        assert_eq!(
            app.favorites.ids(),
            ["app:Firefox", "app:Terminal", "app:Visual Studio Code"]
        );
        let titles: Vec<&str> = app
            .favorite_items
            .iter()
            .map(|i| i.title.as_str())
            .collect();
        assert_eq!(titles, ["Firefox", "Terminal", "Visual Studio Code"]);
        ctrl_arrow(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert_eq!(app.favorite_selected, Some(1));
        assert_eq!(app.favorites.ids()[1], "app:Visual Studio Code");
    }

    #[test]
    fn ctrl_f_in_the_bar_removes_the_favorite() {
        let mut app = app();
        add_favorite(&mut app, "vsc");
        add_favorite(&mut app, "firefox");
        named(&mut app, Named::Escape, Code::Escape);
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        ctrl(&mut app, "f", Code::KeyF);
        assert_eq!(app.favorites.ids(), ["app:Visual Studio Code"]);
        assert_eq!(app.favorite_selected, Some(0), "selection kept in the bar");
        assert!(app.favorites_shown());
    }

    #[test]
    fn a_full_bar_refuses_with_a_message() {
        let mut app = app();
        for name in ["vsc", "fichiers", "terminal", "calculatrice", "paramètres"] {
            add_favorite(&mut app, name);
        }
        for name in ["explorateur", "gestionnaire", "spotify", "discord", "gimp"] {
            add_favorite(&mut app, name);
        }
        assert_eq!(app.favorites.ids().len(), MAX_FAVORITES);
        add_favorite(&mut app, "firefox");
        assert!(!app.favorites.contains("app:Firefox"));
        let subtitle = app.results[0].subtitle.clone().unwrap_or_default();
        assert!(subtitle.contains("pleine"), "{subtitle}");
    }

    #[test]
    fn tab_completes_title_or_path() {
        let mut app = app();
        type_text(&mut app, "vsc");
        named(&mut app, Named::Tab, Code::Tab);
        assert_eq!(app.input, "Visual Studio Code");

        type_text(&mut app, "vsc");
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::Tab, Code::Tab);
        assert!(app.input.ends_with("vsc-backup.zip"), "{}", app.input);
        assert!(
            app.input.starts_with("~/Documents/archives"),
            "{}",
            app.input
        );
    }

    /// An app writing its configuration in a fresh temporary file.
    fn app_with_config(tag: &str) -> (Flair, PathBuf) {
        let mut app = app();
        let dir =
            std::env::temp_dir().join(format!("flair-ui-config-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("config.toml");
        std::fs::write(&path, "# mine\nmax_results = 8 # kept\n").expect("write");
        app.config_path = path.clone();
        (app, dir)
    }

    #[test]
    fn config_commands_write_apply_and_undo() {
        let (mut app, dir) = app_with_config("set");
        let _ = app.update(Message::InputChanged("> config max_results 12".into()));
        assert!(
            app.results[0].title.contains("12"),
            "{:?}",
            app.results[0].title
        );
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.config.max_results, 12);
        let text = std::fs::read_to_string(app.config_path.clone()).expect("read");
        assert_eq!(text, "# mine\nmax_results = 12 # kept\n");
        // Invalid: a message, nothing written.
        let _ = app.update(Message::InputChanged("> config max_results 99".into()));
        assert!(app.results[0].actions.is_empty());
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.config.max_results, 12);
        // `> annuler` restores the previous value.
        let _ = app.update(Message::InputChanged("> annuler".into()));
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.config.max_results, 8);
        assert!(
            std::fs::read_to_string(app.config_path.clone())
                .expect("read")
                .contains("max_results = 8 # kept")
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn undo_reverts_the_last_change_first() {
        let (mut app, dir) = app_with_config("undo-order");
        let backup = dir.join("backup.flair");
        let _ = app.update(Message::InputChanged("> config max_results 12".into()));
        named(&mut app, Named::Enter, Code::Enter);
        let imported = |path: &PathBuf| {
            Message::Done(Done::Imported(Ok((
                flair_core::archive::Applied::default(),
                Some(path.clone()),
            ))))
        };
        let undo = |app: &mut Flair| {
            let _ = app.update(Message::InputChanged("> annuler".into()));
            named(app, Named::Enter, Code::Enter);
        };
        // An import after a setting: the import goes first.
        let _ = app.update(imported(&backup));
        undo(&mut app);
        assert_eq!(app.config.max_results, 12);
        assert!(matches!(app.undo[..], [Undo::Setting(..)]));
        undo(&mut app);
        assert_eq!(app.config.max_results, 8);
        // A setting after an import: the setting goes first.
        let _ = app.update(imported(&backup));
        let _ = app.update(Message::InputChanged("> config max_results 10".into()));
        named(&mut app, Named::Enter, Code::Enter);
        undo(&mut app);
        assert_eq!(app.config.max_results, 8);
        assert_eq!(app.undo, [Undo::Import(backup)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn looks_are_previewed_then_restored() {
        let (mut app, dir) = app_with_config("preview");
        let before = app.opacity;
        let _ = app.update(Message::InputChanged("> transparence 0.9".into()));
        assert!((app.opacity - 0.9).abs() < 1e-6, "previewed");
        // Escape clears the field: back to the configured look.
        named(&mut app, Named::Escape, Code::Escape);
        assert!((app.opacity - before).abs() < 1e-6, "restored");
        // Browsing the choices previews each; another command ends it.
        let _ = app.update(Message::InputChanged("> config theme.mode ".into()));
        assert!(!app.previewing, "first row: the setting itself");
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert!(app.previewing);
        let _ = app.update(Message::InputChanged("> stats".into()));
        assert!(!app.previewing);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn themes_are_created_previewed_and_applied() {
        let (mut app, dir) = app_with_config("theme");
        app.paths = flair_platform::paths::Paths::rooted(&dir);
        let before = app.tokens;
        let _ = app.update(Message::InputChanged(
            "> thème 1E1B2E E6E1F5 B79CFF lavande".into(),
        ));
        assert!(app.previewing);
        assert_ne!(app.tokens, before, "previewed at once");
        named(&mut app, Named::Enter, Code::Enter);
        let file = dir.join("config/themes/lavande.toml");
        assert!(
            std::fs::read_to_string(&file)
                .expect("saved")
                .contains("#1E1B2E")
        );
        assert_eq!(app.config.theme.dark, "lavande");
        let text = std::fs::read_to_string(app.config_path.clone()).expect("config");
        assert!(text.contains("dark = \"lavande\""), "{text}");
        // Undo goes back to the previous dark theme.
        let _ = app.update(Message::InputChanged("> annuler".into()));
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.config.theme.dark, "Flair sombre");
        crate::themes::reload(std::path::Path::new("/nonexistent"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn destructive_commands_need_a_second_enter() {
        let mut app = app();
        let _ = app.update(Message::InputChanged("> historique effacer".into()));
        assert_eq!(app.results[0].id, "cmd:history_clear");
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.pending_confirm.as_deref(), Some("cmd:history_clear"));
        assert_eq!(
            app.results[0].subtitle.as_deref(),
            Some("Entrée à nouveau pour confirmer")
        );
        // Moving away cancels the confirmation.
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert_eq!(app.pending_confirm, None);
        named(&mut app, Named::Enter, Code::Enter);
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.pending_confirm, None, "confirmed and run");
    }

    #[test]
    fn tab_on_a_command_keeps_the_prefix() {
        let mut app = app();
        // `> ver` also finds `verrouiller`; `> versi` only the version.
        let _ = app.update(Message::InputChanged("> ver".into()));
        assert_eq!(app.results.len(), 2);
        let _ = app.update(Message::InputChanged("> versi".into()));
        assert_eq!(app.results.len(), 1);
        named(&mut app, Named::Tab, Code::Tab);
        assert_eq!(app.input, "> version");
        // Still a command search: the same command is listed.
        assert_eq!(app.results.len(), 1);
        assert!(
            matches!(&app.results[0].actions[0], Action::Internal { command } if command == "version")
        );
    }

    #[test]
    fn startup_messages_are_shown_once() {
        let i18n = Arc::new(I18n::new(Lang::En));
        let init = Init {
            dev: Dev::default(),
            config: Config::default(),
            config_path: PathBuf::from("config.toml"),
            start_visible: false,
            wayland_hint: false,
            paths: flair_platform::paths::Paths::rooted(
                &std::env::temp_dir().join("flair-ui-tests"),
            ),
            initial: Initial::Search,
            messages: vec!["Flair is installed".into()],
            rolled_back: None,
            issues: vec![],
            broken_files: vec![],
            i18n: Arc::clone(&i18n),
            tokens: builtin::dark().tokens(),
            provider: Arc::new(MockProvider::new(i18n, 8)),
            sources: None,
            started: Instant::now(),
        };
        let mut app = Flair::new(init, Services::none()).0;
        assert!(app.visible, "a message opens the window");
        assert_eq!(app.rows()[0].title, "Flair is installed");
        let _ = app.update(Message::CloseRequested);
        let _ = app.update(Message::External(External::Show));
        assert!(app.rows().is_empty(), "not shown again");
    }

    #[test]
    fn ctrl_numbers_follow_the_ctrl_key() {
        let mut app = app();
        let _ = app.update(Message::ModifiersChanged(Modifiers::CTRL));
        assert!(app.ctrl_held);
        let _ = app.update(Message::ModifiersChanged(Modifiers::empty()));
        assert!(!app.ctrl_held);
    }

    #[test]
    fn config_issues_are_shown_only_when_the_field_is_empty() {
        let i18n = Arc::new(I18n::new(Lang::Fr));
        let issues = vec![ConfigIssue::UnknownKey("foo".into())];
        let rows = notices_for(&i18n, &issues);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].subtitle.as_deref(), Some("réglage inconnu : foo"));
    }

    #[test]
    fn toggle_shows_and_hides_without_quitting() {
        let mut app = app();
        type_text(&mut app, "vsc");
        let _ = app.update(Message::External(External::Toggle));
        assert!(!app.visible);
        assert!(app.input.is_empty(), "field emptied for the next show");
        let _ = app.update(Message::External(External::Toggle));
        assert!(app.visible);
        let _ = app.update(Message::External(External::Show));
        assert!(app.visible, "show on a visible window keeps it");
    }

    #[test]
    fn the_shortcut_key_is_ignored_until_released() {
        let space = || Key::Named(Named::Space);
        let mut app = app();
        app.config.hotkey = "Alt+Space".into();
        let _ = app.update(Message::External(External::Toggle));
        let _ = app.update(Message::External(External::Toggle));
        assert!(app.visible);
        assert_eq!(app.held_key, Some(space()), "shown by the shortcut");

        // Its repeats and the modifiers still down keep it ignored.
        named(&mut app, Named::Space, Code::Space);
        named(&mut app, Named::Alt, Code::AltLeft);
        assert_eq!(app.held_key, Some(space()));
        let _ = app.update(Message::ShortcutKeyReleased);
        assert_eq!(app.held_key, None);

        // Another key ends it too (X only repeats the last key pressed).
        let _ = app.update(Message::External(External::Toggle));
        let _ = app.update(Message::External(External::Toggle));
        press(
            &mut app,
            Key::Character("f".into()),
            Code::KeyF,
            Modifiers::empty(),
        );
        assert_eq!(app.held_key, None);

        // Hiding ends it; the tray menu holds no key.
        let _ = app.update(Message::External(External::Toggle));
        let _ = app.update(Message::External(External::Toggle));
        let _ = app.update(Message::External(External::Toggle));
        assert_eq!(app.held_key, None);
        let _ = app.update(Message::External(External::Tray(TrayAction::Toggle)));
        assert!(app.visible);
        assert_eq!(app.held_key, None);
    }

    #[test]
    fn keep_last_query_survives_hiding() {
        let mut app = app();
        app.config.keep_last_query = true;
        type_text(&mut app, "vsc");
        let _ = app.update(Message::CloseRequested);
        assert!(!app.visible);
        let _ = app.update(Message::External(External::Show));
        assert_eq!(app.input, "vsc");
    }

    #[test]
    fn focus_loss_hides_only_after_a_first_focus() {
        let mut app = app();
        let _ = app.update(Message::WindowUnfocused);
        assert!(app.visible, "spurious unfocus while mapping");
        let _ = app.update(Message::WindowFocused);
        let _ = app.update(Message::WindowUnfocused);
        assert!(!app.visible);
    }

    #[test]
    fn tray_statistics_show_information_rows() {
        let mut app = app();
        let _ = app.update(Message::External(External::Tray(TrayAction::Stats)));
        assert!(app.visible);
        assert!(
            app.rows()
                .iter()
                .any(|r| r.subtitle.as_deref() == Some("Réveils depuis le démarrage"))
        );
        let _ = app.update(Message::CloseRequested);
        assert!(app.info_rows.is_empty(), "cleared when hidden");
    }

    #[test]
    fn hotkey_problems_become_notices() {
        let i18n = Arc::new(I18n::new(Lang::Fr));
        let init = Init {
            dev: Dev::default(),
            config: Config::default(),
            config_path: PathBuf::from("config.toml"),
            start_visible: false,
            wayland_hint: false,
            paths: flair_platform::paths::Paths::rooted(
                &std::env::temp_dir().join("flair-ui-tests"),
            ),
            initial: Initial::Search,
            messages: vec![],
            rolled_back: None,
            issues: vec![],
            broken_files: vec![],
            i18n: Arc::clone(&i18n),
            tokens: builtin::dark().tokens(),
            provider: Arc::new(MockProvider::new(i18n, 8)),
            sources: None,
            started: Instant::now(),
        };
        let mut services = Services::none();
        services.hotkey_error = Some(HotkeyError::Taken("Alt+Space".into()));
        let app = Flair::new(init.clone(), services).0;
        assert!(!app.visible, "told by a notification");
        assert_eq!(app.notices.len(), 1);
        assert_eq!(app.notices[0].title, "Raccourci Alt+Space indisponible");
        assert!(matches!(app.notices[0].actions[0], Action::Open { .. }));

        // Wayland without the first-start hint: nothing to show, stays hidden.
        let mut services = Services::none();
        services.hotkey_error = Some(HotkeyError::Unsupported);
        let app = Flair::new(init.clone(), services).0;
        assert!(!app.visible);
        assert!(app.notices.is_empty());

        // GNOME uses the key: Enter frees it, nothing is changed before.
        let mut services = Services::none();
        services.hotkey_error = Some(HotkeyError::DesktopConflict {
            hotkey: "Alt+Space".into(),
            owner: "Activate the window menu".into(),
        });
        let app = Flair::new(init, services).0;
        assert_eq!(app.notices[0].title, "Alt+Space est utilisé par GNOME");
        assert!(matches!(
            &app.notices[0].actions[0],
            Action::Internal { command } if command == "hotkey:free:Alt+Space"
        ));
    }

    /// Lists the snippets of the app as `> snippets` would (no real sources
    /// in UI tests), as search results.
    fn list_snippets(app: &mut Flair) {
        let provider = flair_providers::snippets::SnippetsProvider::new(
            Arc::clone(&app.snippets),
            Arc::new(std::sync::Mutex::new(
                flair_core::frecency::Frecency::in_memory(),
            )),
            SnippetMode::Paste,
            Arc::default(),
        );
        app.input = "> snippets".into();
        app.results = provider.list("");
    }

    fn add_macro(app: &Flair, name: &str, script: &str, keyword: Option<&str>) -> String {
        let item = flair_core::macros::Macro {
            keyword: keyword.map(str::to_owned),
            ..flair_core::macros::Macro::new(name, script)
        };
        app.macros.store().expect("store").add(item).expect("valid")
    }

    /// Lists the macros of the app as `> macros` would.
    fn list_macros(app: &mut Flair) {
        let provider = flair_providers::macros::MacrosProvider::new(
            Arc::clone(&app.macros),
            Arc::clone(&app.snippets),
            Arc::new(std::sync::Mutex::new(
                flair_core::frecency::Frecency::in_memory(),
            )),
            crate::sources::flair_combo(&app.config),
            flair_providers::macros::Texts::new(&app.i18n),
        );
        app.input = "> macros".into();
        app.results = provider.list("");
    }

    #[test]
    fn enter_on_a_macro_says_what_is_wrong_in_it() {
        let mut app = app();
        let id = add_macro(
            &app,
            "Ticket",
            "let c = arg(\"client\");\nkey(\"alt+space\");\nkeys(\"tab\");",
            None,
        );
        list_macros(&mut app);
        press(
            &mut app,
            Key::Named(Named::Enter),
            Code::Enter,
            Modifiers::empty(),
        );
        let titles: Vec<&str> = app.rows().iter().map(|r| r.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Macro « Ticket » non jouée",
                "Ligne 2 : « alt+space » est le raccourci de Flair, il arrêterait la macro",
            ]
        );
        // Without an error: its argument is asked, then it is played.
        let mut item = app
            .macros
            .store()
            .expect("store")
            .get(&id)
            .cloned()
            .expect("macro");
        item.script = "// Ticket\npaste(arg(\"client\"));".into();
        let saved = app.macros.store().expect("store").update(item, |_, _, _| 0);
        assert_eq!(saved, Ok(Some(0)));
        let _ = app.run_macro(&id);
        assert_eq!(snippet_args_values(&app), [""]);
        let _ = app.update(Message::Args(snippet_args::ArgsMsg::Input(
            0,
            "ACME".into(),
        )));
        press(
            &mut app,
            Key::Named(Named::Enter),
            Code::Enter,
            Modifiers::empty(),
        );
        // Played (not in UI tests, which never type): Flair hides.
        assert!(app.args.is_none());
        assert!(!app.visible);
    }

    fn snippet_args_values(app: &Flair) -> Vec<String> {
        app.args.as_deref().expect("arguments").values().to_vec()
    }

    #[test]
    fn the_end_of_a_macro_is_told_when_needed() {
        use flair_providers::macros::runtime::{Outcome, RunError, StopCause};
        let mut app = app();
        let id = add_macro(&app, "Ticket", "key(\"tab\");", None);
        // Played while Flair is hidden.
        let _ = app.hide();
        let done = |outcome| MacroDone {
            id: id.clone(),
            name: "Ticket".into(),
            outcome,
            took: std::time::Duration::from_secs(1),
            console: Vec::new(),
            needs_new_session: false,
        };
        // Silent: finished, stop() without a message, the stop key.
        for outcome in [
            Outcome::Finished,
            Outcome::Halted {
                message: None,
                line: Some(2),
            },
            Outcome::Stopped {
                cause: StopCause::StopKey,
                line: Some(1),
            },
        ] {
            let _ = app.macro_done(done(outcome));
            assert!(app.waiting.notice.is_none());
        }
        let _ = app.macro_done(done(Outcome::Failed {
            error: RunError::AppNotFound("Firefox".into()),
            line: Some(3),
            function: Some("launch"),
        }));
        let (_, notice) = app.waiting.notice.clone().expect("notice");
        assert_eq!(notice.title, "Macro « Ticket » arrêtée ligne 3");
        assert_eq!(
            notice.body.as_deref(),
            Some("« Firefox » est introuvable sur ce PC")
        );
        assert_eq!(
            notice.target,
            Some(flair_core::notice::NoticeTarget::Macro {
                id: id.clone(),
                line: Some(3)
            })
        );
        let _ = app.macro_done(done(Outcome::Halted {
            message: Some("Rien à coller".into()),
            line: Some(1),
        }));
        let (_, notice) = app.waiting.notice.clone().expect("notice");
        assert_eq!(
            (notice.title.as_str(), notice.body.as_deref()),
            ("Ticket", Some("Rien à coller"))
        );
        // Stopped by Flair's shortcut: Flair is shown and says it.
        let _ = app.update(Message::External(External::Show));
        let _ = app.macro_done(done(Outcome::Stopped {
            cause: StopCause::FlairHotkey,
            line: Some(7),
        }));
        assert_eq!(app.rows()[0].title, "Macro « Ticket » arrêtée ligne 7");
    }

    #[test]
    fn a_macro_shortcut_plays_or_says_why_not() {
        let mut app = app();
        let broken = add_macro(&app, "Cassée", "key(\"tab\");\nkey(\"ctlr+c\");", None);
        let asks = add_macro(&app, "Ticket", "paste(arg(\"client\"));", None);
        let _ = app.hide();

        // An error: not played, notified with its line.
        let _ = app.update(Message::External(External::MacroHotkey(broken.clone())));
        let (_, notice) = app.waiting.notice.clone().expect("notice");
        assert_eq!(notice.title, "Macro « Cassée » non jouée");
        assert!(
            notice
                .body
                .as_deref()
                .is_some_and(|b| b.starts_with("Ligne 2 : ")),
            "{:?}",
            notice.body
        );
        assert_eq!(
            notice.target,
            Some(flair_core::notice::NoticeTarget::Macro {
                id: broken,
                line: Some(2)
            })
        );
        assert!(!app.visible);

        // Arguments: asked in Flair, shown.
        let _ = app.update(Message::External(External::MacroHotkey(asks.clone())));
        assert!(app.visible);
        assert_eq!(snippet_args_values(&app), [""]);

        // While a macro plays, another shortcut does nothing.
        app.args = None;
        let _ = app.hide();
        app.running = Some(macro_run::Running::for_tests(&asks));
        let _ = app.update(Message::External(External::MacroHotkey(asks)));
        assert!(!app.visible);
        assert!(app.args.is_none());
    }

    #[test]
    fn a_refused_macro_shortcut_is_said() {
        let mut app = app();
        let id = add_macro(&app, "Ticket", "key(\"tab\");", None);
        let other = add_macro(&app, "Autre", "key(\"tab\");", None);
        let hotkey = flair_core::settings::Hotkey::parse("Ctrl+Alt+T").expect("valid");
        app.macro_hotkeys.asked.insert(id.clone(), hotkey);
        let taken = flair_platform::hotkey::HotkeyError::Taken("Ctrl+Alt+T".into());
        let notice = app
            .hotkey_refused_notice(&[(id.clone(), taken.clone())])
            .expect("notice");
        assert_eq!(notice.title, "Raccourci Ctrl+Alt+T indisponible");
        assert_eq!(
            notice.body.as_deref(),
            Some(
                "Pris par une autre application : « Ticket » ne peut pas être lancée par ce raccourci"
            )
        );
        let notice = app
            .hotkey_refused_notice(&[(id.clone(), taken.clone()), (other, taken)])
            .expect("notice");
        assert_eq!(notice.title, "2 raccourcis de macros indisponibles");
        assert_eq!(
            notice.body.as_deref(),
            Some("Pris par d'autres applications : « Ticket », « Autre »")
        );

        // Its row says it.
        app.macros.set_unavailable_hotkeys(vec![id]);
        list_macros(&mut app);
        let ticket = app
            .rows()
            .iter()
            .find(|r| r.title == "Ticket")
            .cloned()
            .expect("row");
        assert!(
            ticket
                .subtitle
                .as_deref()
                .is_some_and(|s| s.starts_with("Raccourci indisponible")),
            "{:?}",
            ticket.subtitle
        );
    }

    /// Types in the code of the editor; `\n` is `Enter`.
    fn type_code(app: &mut Flair, code: &str) {
        use iced::widget::text_editor::{Action, Edit};
        for c in code.chars() {
            let edit = if c == '\n' {
                Edit::Enter
            } else {
                Edit::Insert(c)
            };
            let _ = app.update(Message::Editor(editor::Msg::Text(Action::Edit(edit))));
        }
    }

    /// The problems drawn on the lines of the code.
    fn marks(app: &Flair) -> Vec<editor::Mark> {
        app.editor
            .as_deref()
            .and_then(|e| e.macro_part.as_ref())
            .map(|m| m.marks.clone())
            .unwrap_or_default()
    }

    /// The `!` on a field, and its message.
    fn field_problem(app: &Flair) -> Option<(flair_core::macros::Field, String)> {
        app.editor
            .as_deref()
            .and_then(|e| e.macro_part.as_ref())
            .and_then(|m| m.field_problem.clone())
    }

    #[test]
    fn a_new_macro_is_written_checked_and_saved() {
        let mut app = app();
        let _ = app.new_macro();
        let _ = app.update(Message::Editor(editor::Msg::Name("Ticket".into())));
        // Indentation follows the braces, closed as they open.
        type_code(&mut app, "for i in 0..2 {\nkey(\"tab\");");
        let e = app.editor.as_deref().expect("editor");
        assert_eq!(e.text(), "for i in 0..2 {\n    key(\"tab\");\n}");
        assert_eq!(marks(&app), []);
        assert_eq!(field_problem(&app), None);
        // After the block, closed with it.
        edit(
            &mut app,
            editor::Msg::Text(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentEnd,
            )),
        );
        type_code(&mut app, "\nlet c = arg(\"client\");");
        assert_eq!(marks(&app), [], "the arguments are not a problem");
        let _ = app.update(Message::Editor(editor::Msg::Keyword("!t".into())));

        // The shortcut field records the keys; `Backspace` empties it.
        let _ = app.update(Message::Editor(editor::Msg::Focused(
            iced::widget::Id::new(editor::HOTKEY_ID),
        )));
        let ctrl_alt = Modifiers::CTRL | Modifiers::ALT;
        press(&mut app, Key::Character("t".into()), Code::KeyT, ctrl_alt);
        assert_eq!(
            editor(&app).hotkey().map(ToString::to_string).as_deref(),
            Some("Ctrl+Alt+T")
        );
        named(&mut app, Named::Backspace, Code::Backspace);
        assert_eq!(editor(&app).hotkey(), None);
        // Flair's shortcut: said at once.
        press(
            &mut app,
            Key::Named(Named::Space),
            Code::Space,
            Modifiers::ALT,
        );
        assert_eq!(
            field_problem(&app),
            Some((
                flair_core::macros::Field::Hotkey,
                "C'est le raccourci de Flair".to_owned()
            ))
        );
        press(&mut app, Key::Character("t".into()), Code::KeyT, ctrl_alt);
        // `Tab` keeps its role in this field.
        named(&mut app, Named::Tab, Code::Tab);
        assert!(editor(&app).hotkey().is_some());

        save(&mut app);
        assert!(app.editor.is_none());
        let saved = app.macros.store().expect("store").items()[0].clone();
        assert_eq!(saved.name, "Ticket");
        assert_eq!(saved.keyword.as_deref(), Some("!t"));
        assert_eq!(
            saved.hotkey.map(|h| h.to_string()).as_deref(),
            Some("Ctrl+Alt+T")
        );
        assert!(saved.script.ends_with("let c = arg(\"client\");"));
    }

    #[test]
    fn the_macro_editor_refuses_errors_and_goes_to_them() {
        let mut app = app();
        let _ = app.new_macro();
        let _ = app.update(Message::Editor(editor::Msg::Name("Copie".into())));
        type_code(&mut app, "key(\"ctrl+c\");\nkey(\"ctlr+v\");");
        let problems = marks(&app);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let problem = &problems[0];
        assert!(problem.error);
        assert_eq!(problem.line, 2);
        // Elsewhere, then saved: refused, the cursor on the line.
        let _ = app.update(Message::Editor(editor::Msg::Text(
            iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentStart,
            ),
        )));
        save(&mut app);
        let e = editor(&app);
        assert_eq!(
            e.footer.clone(),
            Some(format!("Ligne 2 : {}", problem.text))
        );
        assert_eq!(e.content.cursor().position.line, 1);
        assert!(app.macros.store().expect("store").items().is_empty());

        // A name already taken: a `!` on the name.
        add_macro(&app, "Autre", "key(\"tab\");", None);
        let _ = app.update(Message::Editor(editor::Msg::Name("autre".into())));
        let _ = app.update(Message::Editor(editor::Msg::Text(
            iced::widget::text_editor::Action::SelectAll,
        )));
        type_code(&mut app, "key(\"ctrl+v\");");
        assert_eq!(
            field_problem(&app),
            Some((
                flair_core::macros::Field::Name,
                "Une macro s'appelle déjà « Autre »".to_owned()
            ))
        );
        assert_eq!(marks(&app), []);
    }

    #[test]
    fn a_click_on_the_shortcut_field_gives_it_the_keys() {
        use iced::widget::Id;
        let mut app = app();
        let _ = app.new_macro();
        // The code had the focus and still thinks so: the field clicked
        // is the other one.
        let id = |name: &'static str| Id::new(name);
        edit(
            &mut app,
            editor::Msg::Clicked(
                vec![id(editor::HOTKEY_ID), id(editor::TEXT_ID)],
                Some(id(editor::TEXT_ID)),
            ),
        );
        assert!(editor(&app).has_focus(editor::HOTKEY_ID));
        press(
            &mut app,
            Key::Character("e".into()),
            Code::KeyE,
            Modifiers::CTRL,
        );
        assert_eq!(
            editor(&app).hotkey().map(ToString::to_string).as_deref(),
            Some("Ctrl+E")
        );
        // A click on the same field again keeps it.
        edit(
            &mut app,
            editor::Msg::Clicked(vec![id(editor::HOTKEY_ID)], Some(id(editor::HOTKEY_ID))),
        );
        assert!(editor(&app).has_focus(editor::HOTKEY_ID));
    }

    #[test]
    fn the_wheel_scrolls_the_code() {
        use iced::widget::text_editor::Action;
        let mut app = app();
        let _ = app.new_macro();
        let script: Vec<String> = (0..60).map(|i| format!("wait({i});")).collect();
        type_code(&mut app, &script.join("\n"));
        let scroll = |app: &Flair| editor(app).macro_part.as_ref().map_or(0.0, |m| m.scroll);
        // At the end of the script: scrolled to its bottom.
        let bottom = scroll(&app);
        assert!(bottom > 0.0);
        edit(&mut app, editor::Msg::Text(Action::Scroll { lines: -4 }));
        let up = scroll(&app);
        assert!((bottom - up - 4.0 * crate::design::MACRO_CODE_LINE).abs() < 0.01);
        // Never above the top nor under the bottom.
        edit(&mut app, editor::Msg::Text(Action::Scroll { lines: -1000 }));
        assert!(scroll(&app).abs() < f32::EPSILON);
        edit(&mut app, editor::Msg::Text(Action::Scroll { lines: 1000 }));
        assert!((scroll(&app) - bottom).abs() < 0.01);
    }

    #[test]
    fn brackets_and_quotes_are_typed_in_pairs() {
        let mut app = app();
        let _ = app.new_macro();
        type_code(&mut app, "key(\"tab");
        assert_eq!(editor(&app).text(), "key(\"tab\")");
        // The closing chars typed step over the ones already there.
        type_code(&mut app, "\");");
        assert_eq!(editor(&app).text(), "key(\"tab\");");
        // `Backspace` in an empty pair takes both.
        type_code(&mut app, " wait(");
        edit(
            &mut app,
            editor::Msg::Text(iced::widget::text_editor::Action::Edit(
                iced::widget::text_editor::Edit::Backspace,
            )),
        );
        assert_eq!(editor(&app).text(), "key(\"tab\"); wait");
        // Undone in one step.
        type_code(&mut app, "(");
        edit(&mut app, editor::Msg::Undo);
        assert_eq!(editor(&app).text(), "key(\"tab\"); wait");
    }

    #[test]
    fn ctrl_g_goes_from_problem_to_problem() {
        let mut app = app();
        let _ = app.new_macro();
        type_code(&mut app, "key(\"ctlr+v\");\nwait(10);\nkeys(\"tab\");");
        let lines: Vec<usize> = marks(&app).iter().map(|m| m.line).collect();
        assert_eq!(lines, [1, 3]);
        let line = |app: &Flair| editor(app).content.cursor().position.line + 1;
        // From the last line: back to the first problem, then the next.
        edit(&mut app, editor::Msg::GoToProblem);
        assert_eq!(line(&app), 1);
        edit(&mut app, editor::Msg::GoToProblem);
        assert_eq!(line(&app), 3);
    }

    #[test]
    fn the_code_is_indented_and_commented_by_lines() {
        let mut app = app();
        let _ = app.new_macro();
        type_code(&mut app, "key(\"a\");\nkey(\"b\");");
        let _ = app.update(Message::Editor(editor::Msg::Text(
            iced::widget::text_editor::Action::SelectAll,
        )));
        edit(&mut app, editor::Msg::Indent(false));
        assert_eq!(editor(&app).text(), "    key(\"a\");\n    key(\"b\");");
        edit(&mut app, editor::Msg::Comment);
        assert_eq!(
            editor(&app).text(),
            "    // key(\"a\");\n    // key(\"b\");"
        );
        edit(&mut app, editor::Msg::Indent(true));
        assert_eq!(editor(&app).text(), "// key(\"a\");\n// key(\"b\");");
        edit(&mut app, editor::Msg::Undo);
        edit(&mut app, editor::Msg::Undo);
        assert_eq!(editor(&app).text(), "    key(\"a\");\n    key(\"b\");");
        // `Tab` in the code stays there (the field indents).
        named(&mut app, Named::Tab, Code::Tab);
        assert!(editor(&app).has_focus(editor::TEXT_ID));
    }

    fn completion_labels(app: &Flair) -> Vec<String> {
        app.editor
            .as_deref()
            .and_then(|e| e.macro_part.as_ref())
            .and_then(|m| m.completion.as_ref())
            .map(|c| c.items.iter().map(|i| i.label.clone()).collect())
            .unwrap_or_default()
    }

    #[test]
    fn the_completion_follows_what_is_typed() {
        let mut app = app();
        let _ = app.new_macro();
        // One letter: not yet; two: the functions.
        type_code(&mut app, "k");
        assert!(completion_labels(&app).is_empty());
        type_code(&mut app, "e");
        assert_eq!(completion_labels(&app)[0], "key");
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(editor(&app).text(), "key()");
        assert!(completion_labels(&app).is_empty());
        // In the string of `key`: the key names, after the `+` too.
        type_code(&mut app, "\"ctrl+sh");
        assert_eq!(completion_labels(&app), ["shift"]);
        named(&mut app, Named::Tab, Code::Tab);
        assert_eq!(editor(&app).text(), "key(\"ctrl+shift\")");
        // `Ctrl+Space`: everything, with nothing typed; `Escape` closes it
        // and keeps the editor.
        let _ = app.update(Message::Editor(editor::Msg::Text(
            iced::widget::text_editor::Action::Move(iced::widget::text_editor::Motion::DocumentEnd),
        )));
        type_code(&mut app, "\n");
        press(
            &mut app,
            Key::Named(Named::Space),
            Code::Space,
            Modifiers::CTRL,
        );
        assert!(completion_labels(&app).len() > 20);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::Escape, Code::Escape);
        assert!(completion_labels(&app).is_empty());
        assert!(app.editor.is_some());
        // A name of the script, and snippets in `paste_snippet("`.
        type_code(&mut app, "let client = 1;\ncl");
        assert!(completion_labels(&app).contains(&"client".to_owned()));
        app.snippets
            .store()
            .expect("store")
            .add(flair_core::snippets::Snippet::new("Adresse", "1 rue X"))
            .expect("valid");
        named(&mut app, Named::Escape, Code::Escape);
        type_code(&mut app, "ient;\npaste_snippet(\"");
        assert_eq!(completion_labels(&app), ["Adresse"]);
    }

    #[test]
    fn a_click_outside_a_popup_closes_it() {
        use editor::{Msg, Popup};
        let mut app = app();
        let _ = app.new_macro();
        let apps_open = |app: &Flair| {
            editor(app)
                .macro_part
                .as_ref()
                .is_some_and(|m| m.apps.is_some())
        };
        let _ = app.open_apps();
        let _ = app.update(Message::Editor(Msg::ToggleIcons));
        assert!(apps_open(&app) && editor(&app).icons.is_some());
        // A click on the list keeps it; the other popup closes.
        let _ = app.update(Message::Editor(Msg::PointerIn(Some(Popup::Apps))));
        let _ = app.update(Message::MousePressed);
        assert!(apps_open(&app), "the list under the pointer stays");
        assert!(editor(&app).icons.is_none(), "the icons close");
        // The button that opens a popup counts as the popup.
        let _ = app.update(Message::Editor(Msg::PointerIn(Some(Popup::Icons))));
        let _ = app.update(Message::Editor(Msg::ToggleIcons));
        let _ = app.update(Message::MousePressed);
        assert!(editor(&app).icons.is_some(), "the toggle opened the icons");
        // Anywhere else: every popup closes.
        let _ = app.update(Message::Editor(Msg::PointerIn(None)));
        let _ = app.update(Message::MousePressed);
        assert!(!apps_open(&app) && editor(&app).icons.is_none());
    }

    #[test]
    fn a_combination_is_recorded_as_a_key_call() {
        let mut app = app();
        let _ = app.new_macro();
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        let listen = |app: &mut Flair| {
            press(app, Key::Character("k".into()), Code::KeyK, ctrl_shift);
            assert_eq!(
                status_listening(app),
                editor::Listening::On,
                "listening after Ctrl+Shift+K"
            );
        };
        listen(&mut app);
        // A modifier alone waits; the next key ends the combination.
        press(
            &mut app,
            Key::Named(Named::Control),
            Code::ControlLeft,
            Modifiers::CTRL,
        );
        press(&mut app, Key::Character("t".into()), Code::KeyT, ctrl_shift);
        assert_eq!(editor(&app).text(), "key(\"ctrl+shift+t\");");
        // `Tab` and `Escape` are recorded too.
        listen(&mut app);
        named(&mut app, Named::Tab, Code::Tab);
        listen(&mut app);
        named(&mut app, Named::Escape, Code::Escape);
        assert_eq!(
            editor(&app).text(),
            "key(\"ctrl+shift+t\");key(\"tab\");key(\"escape\");"
        );
        // The close request of `Alt+F4`: recorded, the window stays.
        listen(&mut app);
        let _ = app.update(Message::CloseRequested);
        assert!(editor(&app).text().ends_with("key(\"alt+f4\");"));
        assert!(app.editor.is_some());
        assert_eq!(status_listening(&app), editor::Listening::Off);
    }

    fn status_listening(app: &Flair) -> editor::Listening {
        app.editor
            .as_deref()
            .and_then(|e| e.macro_part.as_ref())
            .map_or(editor::Listening::Off, |m| m.listening)
    }

    #[test]
    fn a_trial_says_how_it_ended_and_what_it_printed() {
        use flair_providers::macros::runtime::{Outcome, RunError};
        let mut trial = self::app();
        let _ = trial.new_macro();
        type_code(&mut trial, "print(\"a\");\nkey(\"tab\");");
        // A trial with an argument asks it first, over the editor.
        let mut with_argument = self::app();
        let _ = with_argument.new_macro();
        type_code(&mut with_argument, "let c = arg(\"client\");");
        press(
            &mut with_argument,
            Key::Named(Named::Enter),
            Code::Enter,
            Modifiers::CTRL | Modifiers::SHIFT,
        );
        assert!(with_argument.args.is_some());
        assert!(with_argument.editor.is_some());

        let done = |outcome, console: Vec<String>| MacroDone {
            id: macro_run::TRIAL_ID.into(),
            name: "Essai".into(),
            outcome,
            took: std::time::Duration::from_millis(3200),
            console,
            needs_new_session: false,
        };
        let _ = trial.update(Message::External(External::MacroDone(Box::new(done(
            Outcome::Finished,
            vec!["a".into()],
        )))));
        assert_eq!(
            editor(&trial).footer.as_deref(),
            Some("Essai terminé en 3,2 s")
        );
        let part = editor(&trial).macro_part.as_ref().expect("macro");
        assert_eq!(part.console, ["a"]);
        assert!(part.console_open);
        press(
            &mut trial,
            Key::Character("o".into()),
            Code::KeyO,
            Modifiers::CTRL | Modifiers::SHIFT,
        );
        assert!(
            !editor(&trial)
                .macro_part
                .as_ref()
                .expect("macro")
                .console_open
        );

        // An error: in the footer and on its line, the cursor there.
        let _ = trial.update(Message::External(External::MacroDone(Box::new(done(
            Outcome::Failed {
                error: RunError::EndlessLoop,
                line: Some(2),
                function: None,
            },
            (0..30).map(|i| i.to_string()).collect(),
        )))));
        let e = editor(&trial);
        let part = e.macro_part.as_ref().expect("macro");
        let footer = e.footer.clone().unwrap_or_default();
        assert!(footer.starts_with("Ligne 2 : "), "{footer}");
        let mark = part.trial_mark.clone().expect("mark");
        assert!(mark.error && mark.line == 2);
        assert!(footer.ends_with(&mark.text));
        assert_eq!(e.content.cursor().position.line, 1);
        assert_eq!(part.console.len(), editor::CONSOLE_LINES);
        assert_eq!(part.console[0], "10");
        // The next edit: the check again.
        type_code(&mut trial, " ");
        assert_eq!(
            editor(&trial)
                .macro_part
                .as_ref()
                .and_then(|m| m.trial_mark.clone()),
            None
        );
    }

    #[test]
    fn a_macro_is_edited_from_its_row_or_its_notice() {
        let mut app = app();
        let id = add_macro(
            &app,
            "Ticket",
            "key(\"tab\");\nkey(\"ctrl+v\");\nstop();",
            None,
        );
        list_macros(&mut app);
        ctrl(&mut app, "e", Code::KeyE);
        assert_eq!(
            editor(&app).text(),
            "key(\"tab\");\nkey(\"ctrl+v\");\nstop();"
        );
        assert!(
            editor(&app)
                .macro_part
                .as_ref()
                .is_some_and(|m| m.original.is_some())
        );
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.editor.is_none());

        // The notice of an error: its editor on the line.
        let _ = app.hide();
        let n = app.waiting.put(flair_core::notice::Notice {
            kind: flair_core::notice::NoticeKind::MacroFailed,
            title: "Macro « Ticket » arrêtée ligne 3".into(),
            body: None,
            target: Some(flair_core::notice::NoticeTarget::Macro { id, line: Some(3) }),
        });
        let _ = app.notice_clicked(n);
        assert_eq!(editor(&app).content.cursor().position.line, 2);
    }

    #[test]
    fn a_macro_is_pinned_then_deleted_and_restored() {
        let mut app = app();
        let id = add_macro(&app, "Ticket", "key(\"tab\");", None);
        list_macros(&mut app);
        press(
            &mut app,
            Key::Character("f".into()),
            Code::KeyF,
            Modifiers::CTRL,
        );
        assert!(app.macros.store().expect("store").items()[0].pinned);
        let delete = |app: &mut Flair| {
            press(
                app,
                Key::Named(Named::Delete),
                Code::Delete,
                Modifiers::CTRL,
            );
        };
        delete(&mut app);
        // The field sends its unchanged text on `Delete`.
        let _ = app.update(Message::InputChanged(app.input.clone()));
        assert_eq!(
            app.rows()[0].subtitle,
            Some(app.i18n.t("macro-delete-again"))
        );
        assert_eq!(app.macros.store().expect("store").items().len(), 1);
        delete(&mut app);
        assert!(app.macros.store().expect("store").items().is_empty());
        let _ = app.run_command("undo");
        assert_eq!(app.macros.store().expect("store").items()[0].id, id);
        assert_eq!(app.rows()[0].title, "Macro « Ticket » restaurée");
    }

    #[test]
    fn a_snippet_cannot_take_the_keyword_of_a_macro() {
        let mut app = app();
        add_macro(&app, "Ticket", "key(\"tab\");", Some("!ticket"));
        let _ = app.new_snippet();
        type_in_text(&mut app, "x");
        edit(&mut app, editor::Msg::Name("Mail".into()));
        edit(&mut app, editor::Msg::Keyword("!Ticket".into()));
        let message = "Mot-clé déjà utilisé par la macro « Ticket »";
        save(&mut app);
        assert!(app.snippets.store().expect("store").snippets().is_empty());
        assert_eq!(editor(&app).footer.as_deref(), Some(message));
    }

    fn editor(app: &Flair) -> &editor::Editor {
        app.editor.as_deref().expect("editor open")
    }

    fn edit(app: &mut Flair, message: editor::Msg) {
        let _ = app.update(Message::Editor(message));
    }

    fn type_in_text(app: &mut Flair, text: &str) {
        use iced::widget::text_editor::{Action, Edit};
        for c in text.chars() {
            edit(app, editor::Msg::Text(Action::Edit(Edit::Insert(c))));
        }
    }

    fn save(app: &mut Flair) {
        press(app, Key::Named(Named::Enter), Code::Enter, Modifiers::CTRL);
    }

    #[test]
    fn a_new_snippet_is_written_and_selected_in_its_list() {
        let mut app = app();
        list_snippets(&mut app);
        let _ = app.new_snippet();
        assert_eq!(app.frame_height(), design::max_window_height());
        type_in_text(&mut app, "12 rue des Lilas");
        edit(&mut app, editor::Msg::Name("Adresse".into()));
        edit(&mut app, editor::Msg::Keyword(";adr".into()));
        save(&mut app);
        assert!(app.editor.is_none());
        let saved = app.snippets.store().expect("store").snippets().to_vec();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            (
                saved[0].name.as_str(),
                saved[0].text.as_str(),
                saved[0].keyword.as_deref()
            ),
            ("Adresse", "12 rue des Lilas", Some(";adr"))
        );
        // Back to `> snippets`, the new snippet selected and confirmed.
        assert_eq!(app.input, "> snippets");
        let row = format!("snippet:{}", saved[0].id);
        assert!(app.favorite_flash.as_ref().is_some_and(|f| f.id == row));
    }

    #[test]
    fn saving_an_invalid_snippet_says_why_and_keeps_the_editor() {
        let mut app = app();
        let _ = app.new_snippet();
        type_in_text(&mut app, "texte");
        save(&mut app);
        assert!(app.snippets.store().expect("store").snippets().is_empty());
        assert_eq!(
            editor(&app).footer.as_deref(),
            Some(app.i18n.t("snippet-invalid-no-name").as_str())
        );
        assert!(editor(&app).has_focus(editor::NAME_ID));
        // A keyword with a space is reported while typing.
        edit(&mut app, editor::Msg::Keyword("a b".into()));
        assert_eq!(
            editor(&app).warning.as_deref(),
            Some(app.i18n.t("snippet-invalid-keyword-space").as_str())
        );
    }

    #[test]
    fn escape_twice_abandons_changes_and_the_draft_survives_hiding() {
        let mut app = app();
        let _ = app.new_snippet();
        type_in_text(&mut app, "brouillon");
        let _ = app.hide();
        let _ = app.show();
        assert_eq!(editor(&app).text(), "brouillon");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.editor.is_some(), "a first Escape only warns");
        assert!(editor(&app).footer.is_some());
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.editor.is_none());
        // Without changes, one Escape leaves.
        let _ = app.new_snippet();
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.editor.is_none());
    }

    #[test]
    fn escape_closes_the_icon_grid_first() {
        let mut app = app();
        let _ = app.new_snippet();
        edit(&mut app, editor::Msg::ToggleIcons);
        press(
            &mut app,
            Key::Named(Named::ArrowRight),
            Code::ArrowRight,
            Modifiers::empty(),
        );
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(editor(&app).icon, flair_core::snippets::SnippetIcon::ALL[1]);
        assert!(editor(&app).icons.is_none());
        edit(&mut app, editor::Msg::ToggleIcons);
        named(&mut app, Named::Escape, Code::Escape);
        assert!(editor(&app).icons.is_none());
        assert!(app.editor.is_some());
    }

    #[test]
    fn tags_are_added_from_their_list_and_removed_with_backspace() {
        let mut app = app();
        let _ = app.new_snippet();
        edit(&mut app, editor::Msg::Focused(Id::new(editor::TAGS_ID)));
        edit(&mut app, editor::Msg::TagInput("travail".into()));
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(editor(&app).tags, ["travail"]);
        // The Backspace that empties the field removes no tag…
        edit(&mut app, editor::Msg::TagInput("x".into()));
        edit(&mut app, editor::Msg::TagInput(String::new()));
        named(&mut app, Named::Backspace, Code::Backspace);
        assert_eq!(editor(&app).tags, ["travail"]);
        // …the next one does.
        named(&mut app, Named::Backspace, Code::Backspace);
        assert!(editor(&app).tags.is_empty());
    }

    #[test]
    fn ctrl_e_edits_and_renaming_updates_the_citing_snippets() {
        let mut app = app();
        {
            let mut store = app.snippets.store().expect("store");
            let mut signature = flair_core::snippets::Snippet::new("Signature", "Jeanne");
            signature.pinned = true;
            store.add(signature).expect("valid");
            store
                .add(flair_core::snippets::Snippet::new(
                    "Mail",
                    "Merci {snippet name=\"Signature\"}",
                ))
                .expect("valid");
        }
        list_snippets(&mut app);
        app.selected = 0; // pinned first: Signature
        ctrl(&mut app, "e", Code::KeyE);
        assert_eq!(editor(&app).name, "Signature");
        edit(&mut app, editor::Msg::Name("Signature pro".into()));
        save(&mut app);
        let mut store = app.snippets.store().expect("store");
        let texts: Vec<_> = store.snippets().iter().map(|s| s.text.clone()).collect();
        assert_eq!(texts[1], "Merci {snippet name=\"Signature pro\"}");
        drop(store);
        let flash = app.favorite_flash.as_ref().and_then(|f| f.message.clone());
        assert_eq!(
            flash,
            Some(app.i18n.t_args("snippet-saved-cited", &[("count", "1")]))
        );
    }

    #[test]
    fn ctrl_d_duplicates_without_keyword() {
        let mut app = app();
        {
            let mut store = app.snippets.store().expect("store");
            let mut s = flair_core::snippets::Snippet::new("Adresse", "x");
            s.keyword = Some(";adr".into());
            store.add(s).expect("valid");
        }
        list_snippets(&mut app);
        ctrl(&mut app, "d", Code::KeyD);
        assert!(editor(&app).original.is_none());
        assert_eq!(editor(&app).name, "Adresse (copie)");
        assert!(editor(&app).keyword.is_empty());
        save(&mut app);
        assert_eq!(app.snippets.store().expect("store").snippets().len(), 2);
    }

    fn add(app: &Flair, name: &str, text: &str) -> String {
        let snippet = flair_core::snippets::Snippet::new(name, text);
        let id = snippet.id.clone();
        app.snippets
            .store()
            .expect("store")
            .add(snippet)
            .expect("valid");
        id
    }

    fn args(app: &Flair) -> &snippet_args::Args {
        app.args.as_deref().expect("arguments screen open")
    }

    #[test]
    fn a_snippet_with_arguments_asks_them_before_copying() {
        let mut app = app();
        let id = add(
            &app,
            "Mail",
            "Bonjour {argument name=client}, {argument options=\"poli, neutre\"}",
        );
        let row = format!("snippet:{id}");
        let _ = app.use_snippet(&row, &id, SnippetMode::Copy);
        assert!(app.args.is_some());
        // One row per argument, the preview under them, as tall as its lines.
        let _ = app.update(Message::Args(snippet_args::ArgsMsg::Preview(
            1,
            "Bonjour ,\n\nligne".into(),
        )));
        let single = design::ROW_HEIGHT_SINGLE;
        assert_eq!(
            app.frame_height(),
            design::args_window_height([single, single], Some(3))
        );
        // A required argument left empty: the screen stays, on it.
        press(
            &mut app,
            Key::Named(Named::Enter),
            Code::Enter,
            Modifiers::CTRL,
        );
        assert!(app.args.is_some());
        assert_eq!(args(&app).missing(), Some(0));
        let _ = app.update(Message::Args(snippet_args::ArgsMsg::Input(
            0,
            "Durand".into(),
        )));
        assert_eq!(args(&app).missing(), None);
        // `Enter` goes on to the second one: its choices under it.
        named(&mut app, Named::Enter, Code::Enter);
        assert!(app.args.is_some());
        assert_eq!(args(&app).focus(), 1);
        let choice = design::ARGS_CHOICE_HEIGHT;
        assert_eq!(
            app.frame_height(),
            design::args_window_height([single, single, choice, choice], Some(3))
        );
        // The arrows go through the choices, then stop at the last row.
        for _ in 0..3 {
            named(&mut app, Named::ArrowDown, Code::ArrowDown);
        }
        assert_eq!(args(&app).choice(), Some(1));
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        assert_eq!(args(&app).choice(), None);
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        assert_eq!(args(&app).focus(), 0);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert_eq!((args(&app).focus(), args(&app).choice()), (1, Some(1)));
        // `Enter` on the last argument picks and uses.
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(args(&app).values(), ["Durand", "neutre"]);
        assert_eq!(args(&app).missing(), None);
        // Expanded off the interface thread, then copied and hidden.
        let _ = app.update(Message::SnippetReady(Box::new(snippet_args::Ready {
            expanded: flair_providers::snippets::expand::Expanded::default(),
            row,
            id,
            mode: SnippetMode::Copy,
            typed: None,
        })));
        assert!(app.args.is_none());
        assert!(!app.visible);
    }

    #[test]
    fn a_macro_asks_any_number_of_arguments_one_per_row() {
        let mut app = app();
        let id = add_macro(
            &app,
            "Fiche",
            "for n in [arg(\"a\"), arg(\"b\"), arg(\"c\"), arg(\"d\"), arg(\"e\", \"5\")] { paste(n); }",
            None,
        );
        let _ = app.run_macro(&id);
        assert_eq!(snippet_args_values(&app).len(), 5);
        // No preview for a macro.
        assert_eq!(
            app.frame_height(),
            design::args_window_height([design::ROW_HEIGHT_SINGLE; 5], None)
        );
        // `Tab` and the arrows move between them; `Enter` goes on.
        named(&mut app, Named::Tab, Code::Tab);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        assert_eq!(args(&app).focus(), 2);
        named(&mut app, Named::ArrowUp, Code::ArrowUp);
        assert_eq!(args(&app).focus(), 1);
        for (i, value) in ["A", "B", "C", "D"].into_iter().enumerate() {
            let _ = app.update(Message::Args(snippet_args::ArgsMsg::Input(i, value.into())));
            named(&mut app, Named::Enter, Code::Enter);
        }
        assert_eq!(args(&app).focus(), 4);
        // A click on the row of an argument focuses it.
        let _ = app.update(Message::Args(snippet_args::ArgsMsg::Hover(Some(0))));
        let _ = app.update(Message::MousePressed);
        assert_eq!(args(&app).focus(), 0);
        // The last one has a default: `Ctrl+Enter` plays from anywhere.
        press(
            &mut app,
            Key::Named(Named::Enter),
            Code::Enter,
            Modifiers::CTRL,
        );
        assert!(app.args.is_none());
        assert!(!app.visible);
    }

    #[test]
    fn a_copy_instead_of_a_paste_is_explained_at_the_next_show() {
        let mut app = app();
        app.paste_target = Some(flair_platform::paste::Target::Elevated);
        assert!(app.explains_copy(Which::Primary));
        assert!(!app.explains_copy(Which::Secondary)); // a copy was asked
        app.paste_target = None;
        assert!(!app.explains_copy(Which::Primary));

        let _ = app.update(Message::CloseRequested);
        let _ = app.update(Message::External(External::PasteFailed(
            flair_platform::paste::PasteError::NotFocused,
        )));
        let _ = app.update(Message::External(External::Show));
        assert_eq!(app.rows().len(), 1);
        assert_eq!(app.rows()[0].title, app.i18n.t("notice-not-pasted"));
        let _ = app.update(Message::CloseRequested);
        assert!(app.info_rows.is_empty());
    }

    #[test]
    fn the_first_keyword_advises_the_expansion() {
        let mut app = app();
        assert!(app.observer.is_none());
        if !flair_platform::expansion::is_supported() {
            assert_eq!(app.expansion_hint(), None);
            return;
        }
        let hint = app.expansion_hint().expect("advice");
        assert!(hint.contains("> snippets expansion"), "{hint}");
        app.config.snippets.expansion = true;
        assert_eq!(app.expansion_hint(), None);
        // UI tests never observe the keyboard.
        app.sync_expansion();
        assert!(app.observer.is_none());
    }

    #[test]
    fn escape_leaves_the_arguments_screen_for_the_search() {
        let mut app = app();
        let id = add(&app, "Mail", "Bonjour {argument}");
        app.input = "mail".into();
        let _ = app.use_snippet(&format!("snippet:{id}"), &id, SnippetMode::Copy);
        assert!(app.args.is_some());
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.args.is_none());
        assert!(app.visible);
        assert_eq!(app.input, "mail");
    }

    #[test]
    fn typing_a_brace_proposes_the_placeholders() {
        let mut app = app();
        let _ = app.new_snippet();
        type_in_text(&mut app, "Le {da");
        assert!(editor(&app).picker.is_some());
        let items = editor(&app).picker_items(&[]);
        assert!(matches!(&items[0], editor::PickerItem::Placeholder(e) if e.name == "date"));
        // `Tab`: the form with its options, the value selected.
        named(&mut app, Named::Tab, Code::Tab);
        assert!(editor(&app).picker.is_none());
        let s = editor(&app).snapshot();
        assert_eq!(s.text, "Le {date format=\"yyyy-MM-dd\"}");
        assert_eq!(&s.text[s.range()], "yyyy-MM-dd");
        // `Enter`: the simple form.
        let _ = app.update(Message::Editor(editor::Msg::Text(
            iced::widget::text_editor::Action::Move(iced::widget::text_editor::Motion::DocumentEnd),
        )));
        type_in_text(&mut app, " {cur");
        named(&mut app, Named::Enter, Code::Enter);
        assert!(editor(&app).text().ends_with(" {cursor}"));
        // `Escape` closes it, nothing inserted.
        type_in_text(&mut app, " {");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(editor(&app).picker.is_none());
        assert!(editor(&app).text().ends_with(" {"));
        assert!(app.editor.is_some());
        // A space after the brace: no longer a placeholder.
        type_in_text(&mut app, " {");
        assert!(editor(&app).picker.is_some());
        type_in_text(&mut app, " ");
        assert!(editor(&app).picker.is_none());
    }

    #[test]
    fn the_picker_proposes_the_other_snippets() {
        let mut app = app();
        add(&app, "Signature", "Jeanne");
        let _ = app.new_snippet();
        edit(&mut app, editor::Msg::Placeholders);
        let names = vec!["Signature".to_owned()];
        let items = editor(&app).picker_items(&names);
        let index = items
            .iter()
            .position(|i| *i == editor::PickerItem::Snippet("Signature".into()))
            .expect("listed");
        edit(&mut app, editor::Msg::PickPlaceholder(index));
        assert_eq!(editor(&app).text(), "{snippet name=\"Signature\"}");
    }

    #[test]
    fn placeholder_warnings_are_shown_under_the_fields() {
        let mut app = app();
        let _ = app.new_snippet();
        edit(&mut app, editor::Msg::Name("Test".into()));
        type_in_text(
            &mut app,
            "{foo} {cursor}{cursor} {snippet name=Inconnu} {date}",
        );
        let warning = editor(&app).warning.clone().unwrap_or_default();
        assert!(
            warning.contains("1 placeholder non reconnu : {foo}"),
            "{warning}"
        );
        assert!(
            warning.contains("2 {cursor} : seul le premier compte"),
            "{warning}"
        );
        assert!(
            warning.contains("{snippet name=Inconnu} : ce snippet n'existe pas"),
            "{warning}"
        );
        assert!(!warning.contains("{date}"), "{warning}");
    }

    #[test]
    fn the_guide_opens_from_the_editor_and_escape_comes_back() {
        let mut app = app();
        let _ = app.new_snippet();
        type_in_text(&mut app, "brouillon");
        edit(&mut app, editor::Msg::Guide);
        assert!(editor(&app).guide);
        assert_eq!(app.input, "> aide snippets");
        assert!(app.results.iter().any(|r| r.title == "{date}"));
        named(&mut app, Named::Escape, Code::Escape);
        assert!(!editor(&app).guide);
        assert_eq!(editor(&app).text(), "brouillon");
    }

    #[test]
    fn left_or_escape_comes_back_from_the_details_to_the_search() {
        let mut app = app();
        let _ = app.update(Message::InputChanged("> aide macros".into()));
        let list = app.rows().len();
        assert!(list > 10);
        named(&mut app, Named::ArrowDown, Code::ArrowDown);
        named(&mut app, Named::Enter, Code::Enter);
        // The details, the search still in the field.
        assert_eq!(app.input, "> aide macros");
        assert_eq!(app.rows()[0].title, "Conditions");
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert_eq!(app.rows().len(), list);
        assert_eq!(app.selected, 1);
        // Escape too; then it clears the search as before.
        named(&mut app, Named::Enter, Code::Enter);
        named(&mut app, Named::Escape, Code::Escape);
        assert_eq!(app.rows().len(), list);
        assert_eq!(app.input, "> aide macros");
        named(&mut app, Named::Escape, Code::Escape);
        assert!(app.input.is_empty());
    }

    #[test]
    fn the_macro_guide_comes_back_to_the_draft_step_by_step() {
        let mut app = app();
        let _ = app.new_macro();
        type_code(&mut app, "key(\"enter\");");
        edit(&mut app, editor::Msg::Guide);
        assert_eq!(app.input, "> aide macros");
        named(&mut app, Named::Enter, Code::Enter);
        assert_eq!(app.rows()[0].title, "Variables");
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert!(editor(&app).guide);
        assert!(app.rows().len() > 10);
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert!(!editor(&app).guide);
        assert_eq!(editor(&app).text(), "key(\"enter\");");
    }

    #[test]
    fn a_menu_opened_from_a_command_comes_back_to_it() {
        let mut app = app();
        let _ = app.update(Message::InputChanged("> exporter".into()));
        named(&mut app, Named::Enter, Code::Enter);
        assert!(matches!(app.screen, Some(Screen::Export)));
        assert_eq!(app.input, "> exporter");
        named(&mut app, Named::ArrowLeft, Code::ArrowLeft);
        assert!(app.screen.is_none());
        assert_eq!(app.input, "> exporter");
        assert!(!app.rows().is_empty());
    }
}
