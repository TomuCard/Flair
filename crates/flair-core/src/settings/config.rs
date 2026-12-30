//! Typed configuration, as stored in `config.toml`.
//!
//! Every field (except `config_version`) has exactly one entry in the
//! [registry](super::registry). Default values live here, in the `Default`
//! impls, and nowhere else: the registry reads them back from
//! [`Config::default`].

use serde::{Deserialize, Serialize};

/// Current version of the configuration format (see migrations, spec section 11).
pub const CONFIG_VERSION: u32 = 3;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub config_version: u32,
    pub hotkey: String,
    pub ui_language: UiLanguageSetting,
    pub input_languages: Vec<String>,
    pub decimal_separator: DecimalSeparator,
    pub date_format: DateFormat,
    pub max_results: u32,
    pub keep_last_query: bool,
    pub autostart: bool,
    pub log_level: LogLevel,
    pub calc: CalcConfig,
    pub theme: ThemeConfig,
    pub files: FilesConfig,
    pub resources: ResourcesConfig,
    pub providers: ProvidersConfig,
    pub snippets: SnippetsConfig,
    pub macros: MacrosConfig,
    pub vault: VaultConfig,
    pub notifications: NotificationsConfig,
    pub update: UpdateConfig,
    pub web: Vec<WebEngine>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            hotkey: "Alt+Space".into(),
            ui_language: UiLanguageSetting::System,
            input_languages: vec!["fr".into(), "en".into()],
            decimal_separator: DecimalSeparator::Auto,
            date_format: DateFormat::Auto,
            max_results: 8,
            keep_last_query: false,
            autostart: false,
            log_level: LogLevel::Info,
            calc: CalcConfig::default(),
            theme: ThemeConfig::default(),
            files: FilesConfig::default(),
            resources: ResourcesConfig::default(),
            providers: ProvidersConfig::default(),
            snippets: SnippetsConfig::default(),
            macros: MacrosConfig::default(),
            vault: VaultConfig::default(),
            notifications: NotificationsConfig::default(),
            update: UpdateConfig::default(),
            web: WebEngine::defaults(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLanguageSetting {
    System,
    Fr,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecimalSeparator {
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = ",")]
    Comma,
    #[serde(rename = ".")]
    Dot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DateFormat {
    Auto,
    Dmy,
    Mdy,
    Ymd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AngleUnit {
    Deg,
    Rad,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcConfig {
    pub angle_unit: AngleUnit,
    pub significant_digits: u32,
    pub binary_prefixes: bool,
    pub currency: bool,
    pub history_size: u32,
}

impl Default for CalcConfig {
    fn default() -> Self {
        Self {
            angle_unit: AngleUnit::Deg,
            significant_digits: 10,
            binary_prefixes: false,
            currency: true,
            history_size: 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    Color,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrayIconStyle {
    Auto,
    Accent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub mode: ThemeMode,
    pub light: String,
    pub dark: String,
    pub opacity: f64,
    pub icons: IconStyle,
    pub font: String,
    pub tray_icon: TrayIconStyle,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            light: crate::theme::builtin::LIGHT_NAME.into(),
            dark: crate::theme::builtin::DARK_NAME.into(),
            opacity: 1.0,
            icons: IconStyle::Color,
            font: "inter".into(),
            tray_icon: TrayIconStyle::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesConfig {
    pub enabled: bool,
    pub roots: Vec<String>,
    pub exclude: Vec<String>,
    pub include_hidden: bool,
    pub other_drives: bool,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            roots: vec!["~".into()],
            exclude: ["node_modules", ".git", "target", ".cache", "__pycache__"]
                .map(String::from)
                .to_vec(),
            include_hidden: false,
            other_drives: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RendererSetting {
    Auto,
    Gpu,
    Cpu,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResourcesConfig {
    pub renderer: RendererSetting,
    pub pause_on_battery: bool,
    pub trim_memory_after: u32,
    pub efficiency_mode: bool,
}

impl Default for ResourcesConfig {
    fn default() -> Self {
        Self {
            renderer: RendererSetting::Auto,
            pause_on_battery: true,
            trim_memory_after: 5,
            efficiency_mode: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProvidersConfig {
    pub apps: bool,
    pub calculator: bool,
    pub web: bool,
    pub system: bool,
    pub snippets: bool,
    pub macros: bool,
    pub vault: bool,
}

impl Default for ProvidersConfig {
    fn default() -> Self {
        Self {
            apps: true,
            calculator: true,
            web: true,
            system: true,
            snippets: true,
            macros: true,
            vault: true,
        }
    }
}

/// What `Enter` does on a snippet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SnippetAction {
    Paste,
    Copy,
}

/// When a keyword typed in another application is replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpansionMode {
    /// As soon as its last character is typed.
    Immediate,
    /// After a delimiter (space, punctuation…), which is kept.
    AfterDelimiter,
    /// After a delimiter, which is removed.
    AfterDelimiterDiscard,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnippetsConfig {
    pub primary_action: SnippetAction,
    pub restore_clipboard: bool,
    /// Milliseconds between giving the focus back and `Ctrl+V`.
    pub paste_delay: u32,
    pub expansion: bool,
    pub expansion_mode: ExpansionMode,
    pub expand_within_words: bool,
    /// Process names (Windows, without `.exe`) or `WM_CLASS` (X11).
    pub excluded_apps: Vec<String>,
}

impl Default for SnippetsConfig {
    fn default() -> Self {
        Self {
            primary_action: SnippetAction::Paste,
            restore_clipboard: true,
            paste_delay: 50,
            expansion: false,
            expansion_mode: ExpansionMode::Immediate,
            expand_within_words: false,
            excluded_apps: ["keepassxc", "keepass", "1password", "bitwarden"]
                .map(String::from)
                .to_vec(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacrosConfig {
    /// Milliseconds between giving the focus back and the script.
    pub start_delay: u32,
    /// Milliseconds after each `key()` and between two repetitions.
    pub key_delay: u32,
    /// Milliseconds between two characters of `type_text()`.
    pub type_delay: u32,
    /// Seconds `launch()` and `open()` wait by default.
    pub launch_timeout: u32,
    /// Milliseconds after the window arrives.
    pub launch_settle: u32,
    /// Stops the running macro.
    pub stop_key: String,
    /// Milliseconds `launch()` waits when windows cannot be seen.
    pub launch_blind_wait: u32,
    pub restore_clipboard: bool,
}

impl Default for MacrosConfig {
    fn default() -> Self {
        Self {
            start_delay: 50,
            key_delay: 20,
            type_delay: 5,
            launch_timeout: 10,
            launch_settle: 300,
            stop_key: "Escape".into(),
            launch_blind_wait: 2000,
            restore_clipboard: true,
        }
    }
}

/// The password vault.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultConfig {
    /// Path of the vault; empty: `vault/flair.kdbx` of the data folder.
    pub file: String,
    /// Seconds before a copied password is cleared.
    pub clipboard_clear: u32,
    /// Ctrl+V also presses Enter at the end.
    pub type_enter: bool,
    /// Closes the vault with the session or when the computer sleeps.
    pub lock_with_session: bool,
    /// Minutes without use before closing the vault; 0: never.
    pub lock_after: u32,
    /// The last choices of the generator page.
    pub generator: GeneratorConfig,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            file: String::new(),
            clipboard_clear: 30,
            type_enter: false,
            lock_with_session: false,
            lock_after: 0,
            generator: GeneratorConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneratorConfig {
    pub mode: GeneratorMode,
    pub length: u8,
    pub symbols: bool,
    pub uppercase: bool,
    pub digits: bool,
    /// Without `0 O o 1 l I`.
    pub avoid_ambiguous: bool,
    pub words: u8,
    pub separator: Separator,
    pub capitalize: bool,
    pub add_digit: bool,
}

impl Default for GeneratorConfig {
    fn default() -> Self {
        Self {
            mode: GeneratorMode::Characters,
            length: 24,
            symbols: true,
            uppercase: true,
            digits: true,
            avoid_ambiguous: true,
            words: 6,
            separator: Separator::Dash,
            capitalize: false,
            add_digit: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeneratorMode {
    Characters,
    Words,
}

/// Between the words of a passphrase. Named, so that `> config` can show and
/// read a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Separator {
    Dash,
    Dot,
    Underscore,
    Space,
}

impl Separator {
    pub const ALL: [Self; 4] = [Self::Dash, Self::Dot, Self::Underscore, Self::Space];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dash => "-",
            Self::Dot => ".",
            Self::Underscore => "_",
            Self::Space => " ",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationsConfig {
    /// Problems are notified while Flair is hidden.
    pub enabled: bool,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    /// Pre-releases, published at every change merged into `main`
    /// (`1.1.1-beta.14`); called `main` before configuration version 3.
    Beta,
    Stable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    pub channel: UpdateChannel,
    pub auto_check: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            auto_check: true,
        }
    }
}

/// A web search engine bound to a keyword (`g rust iced`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebEngine {
    pub keyword: String,
    pub name: String,
    /// URL template; `{query}` is replaced by the URL-encoded query.
    pub url: String,
}

impl WebEngine {
    pub fn defaults() -> Vec<Self> {
        [
            ("g", "Google", "https://www.google.com/search?q={query}"),
            ("ddg", "DuckDuckGo", "https://duckduckgo.com/?q={query}"),
            (
                "wiki",
                "Wikipedia",
                "https://fr.wikipedia.org/w/index.php?search={query}",
            ),
            (
                "yt",
                "YouTube",
                "https://www.youtube.com/results?search_query={query}",
            ),
        ]
        .map(|(keyword, name, url)| Self {
            keyword: keyword.into(),
            name: name.into(),
            url: url.into(),
        })
        .to_vec()
    }
}
