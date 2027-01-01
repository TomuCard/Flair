//! The single settings registry.
//!
//! Each setting is described **once**, here. The default config file, value
//! validation, `> config`, `> help` and the settings table of `docs/GUIDE.md` are
//! all generated from this list. Adding a setting = adding a `Config` field and
//! one entry below (a test checks both sides stay in sync).

use super::config::Config;
use super::hotkey::Hotkey;
use crate::i18n::Lang;

/// A text in both interface languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Localized {
    pub fr: &'static str,
    pub en: &'static str,
}

impl Localized {
    pub const fn new(fr: &'static str, en: &'static str) -> Self {
        Self { fr, en }
    }

    pub fn get(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Fr => self.fr,
            Lang::En => self.en,
        }
    }
}

/// Type of the items of a [`SettingKind::List`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListItem {
    Text,
    Path,
    /// Input language code (`fr`, `en`…).
    Language,
}

/// Value type of a setting, with its constraints.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingKind {
    Bool,
    Integer {
        min: i64,
        max: i64,
    },
    Float {
        min: f64,
        max: f64,
    },
    Text,
    Choice(&'static [&'static str]),
    List {
        item: ListItem,
        non_empty: bool,
    },
    Hotkey,
    /// A key, its modifiers optional ([`Hotkey::parse_single`]).
    Key,
    Color,
    Path,
    /// `[[web]]` blocks: keyword, name and URL template.
    WebEngines,
}

/// Description of one setting.
#[derive(Debug, Clone, Copy)]
pub struct SettingDescriptor {
    /// Dotted TOML key (`theme.opacity`).
    pub key: &'static str,
    pub kind: SettingKind,
    pub name: Localized,
    pub description: Localized,
    pub aliases_fr: &'static [&'static str],
    pub aliases_en: &'static [&'static str],
    pub requires_restart: bool,
}

/// Why a value was rejected. Rendered to text by the UI through i18n.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ValueError {
    #[error("expected a boolean")]
    NotABool,
    #[error("expected an integer")]
    NotAnInteger,
    #[error("expected a number")]
    NotANumber,
    #[error("must be between {min} and {max}")]
    OutOfRange { min: String, max: String },
    #[error("expected a text")]
    NotAText,
    #[error("must be one of: {}", allowed.join(", "))]
    NotAChoice { allowed: Vec<&'static str> },
    #[error("expected a list")]
    NotAList,
    #[error("the list must not be empty")]
    EmptyList,
    #[error("invalid language code: {0}")]
    InvalidLanguage(String),
    #[error("invalid keyboard shortcut: {0}")]
    InvalidHotkey(String),
    #[error("invalid color: {0}")]
    InvalidColor(String),
    #[error("invalid web search engine: {0}")]
    InvalidWebEngine(String),
}

impl SettingDescriptor {
    /// Section of the key (`theme` for `theme.opacity`), `None` at top level.
    pub fn section(&self) -> Option<&'static str> {
        self.key.rsplit_once('.').map(|(section, _)| section)
    }

    /// Key inside its section (`opacity` for `theme.opacity`).
    pub fn leaf(&self) -> &'static str {
        self.key.rsplit_once('.').map_or(self.key, |(_, leaf)| leaf)
    }

    /// Default value, read from [`Config::default`] (single source of truth).
    pub fn default_value(&self) -> Option<toml::Value> {
        let defaults = toml::Value::try_from(Config::default()).ok()?;
        lookup(&defaults, self.key).cloned()
    }

    /// Allowed values, for `Choice` settings.
    pub fn choices(&self) -> &'static [&'static str] {
        match self.kind {
            SettingKind::Choice(choices) => choices,
            _ => &[],
        }
    }

    /// Checks a value with the same rules as the TOML file and `> config`.
    pub fn validate(&self, value: &toml::Value) -> Result<(), ValueError> {
        use toml::Value as V;
        match (self.kind, value) {
            (SettingKind::Bool, V::Boolean(_)) => Ok(()),
            (SettingKind::Bool, _) => Err(ValueError::NotABool),
            (SettingKind::Integer { min, max }, V::Integer(n)) => {
                if (min..=max).contains(n) {
                    Ok(())
                } else {
                    Err(ValueError::OutOfRange {
                        min: min.to_string(),
                        max: max.to_string(),
                    })
                }
            }
            (SettingKind::Integer { .. }, _) => Err(ValueError::NotAnInteger),
            (SettingKind::Float { min, max }, V::Float(_) | V::Integer(_)) => {
                let n = match value {
                    V::Float(f) => *f,
                    #[allow(clippy::cast_precision_loss)]
                    V::Integer(i) => *i as f64,
                    _ => unreachable!(),
                };
                if n.is_finite() && (min..=max).contains(&n) {
                    Ok(())
                } else {
                    Err(ValueError::OutOfRange {
                        min: min.to_string(),
                        max: max.to_string(),
                    })
                }
            }
            (SettingKind::Float { .. }, _) => Err(ValueError::NotANumber),
            (SettingKind::Text | SettingKind::Path, V::String(_)) => Ok(()),
            (SettingKind::Text | SettingKind::Path, _) => Err(ValueError::NotAText),
            (SettingKind::Choice(allowed), V::String(s)) => {
                if allowed.contains(&s.as_str()) {
                    Ok(())
                } else {
                    Err(ValueError::NotAChoice {
                        allowed: allowed.to_vec(),
                    })
                }
            }
            (SettingKind::Choice(allowed), _) => Err(ValueError::NotAChoice {
                allowed: allowed.to_vec(),
            }),
            (SettingKind::List { item, non_empty }, V::Array(items)) => {
                if non_empty && items.is_empty() {
                    return Err(ValueError::EmptyList);
                }
                for v in items {
                    let V::String(s) = v else {
                        return Err(ValueError::NotAText);
                    };
                    if item == ListItem::Language && !is_language_code(s) {
                        return Err(ValueError::InvalidLanguage(s.clone()));
                    }
                }
                Ok(())
            }
            (SettingKind::List { .. }, _) => Err(ValueError::NotAList),
            (SettingKind::Hotkey, V::String(s)) => Hotkey::parse(s)
                .map(|_| ())
                .map_err(|_| ValueError::InvalidHotkey(s.clone())),
            (SettingKind::Key, V::String(s)) => Hotkey::parse_single(s)
                .map(|_| ())
                .map_err(|_| ValueError::InvalidHotkey(s.clone())),
            (SettingKind::Hotkey | SettingKind::Key, _) => {
                Err(ValueError::InvalidHotkey(value.to_string()))
            }
            (SettingKind::Color, V::String(s)) => crate::theme::Color::from_hex(s)
                .map(|_| ())
                .map_err(|_| ValueError::InvalidColor(s.clone())),
            (SettingKind::Color, _) => Err(ValueError::InvalidColor(value.to_string())),
            (SettingKind::WebEngines, V::Array(items)) => {
                for item in items {
                    validate_web_engine(item)?;
                }
                Ok(())
            }
            (SettingKind::WebEngines, _) => Err(ValueError::NotAList),
        }
    }
}

fn validate_web_engine(item: &toml::Value) -> Result<(), ValueError> {
    let table = item
        .as_table()
        .ok_or_else(|| ValueError::InvalidWebEngine(item.to_string()))?;
    let field = |name: &str| table.get(name).and_then(toml::Value::as_str);
    match (field("keyword"), field("name"), field("url")) {
        (Some(k), Some(_), Some(url))
            if !k.trim().is_empty()
                && !k.contains(char::is_whitespace)
                && url.contains("{query}") =>
        {
            Ok(())
        }
        _ => Err(ValueError::InvalidWebEngine(item.to_string())),
    }
}

/// Input language codes: 2 or 3 lowercase ASCII letters (ISO 639).
fn is_language_code(code: &str) -> bool {
    (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_lowercase())
}

/// Reads a dotted key in a TOML value.
pub fn lookup<'a>(root: &'a toml::Value, key: &str) -> Option<&'a toml::Value> {
    key.split('.').try_fold(root, |v, part| v.get(part))
}

/// Finds a setting by exact key.
pub fn find(key: &str) -> Option<&'static SettingDescriptor> {
    REGISTRY.iter().find(|d| d.key == key)
}

macro_rules! setting {
    ($key:literal, $kind:expr, ($nfr:literal, $nen:literal), ($dfr:literal, $den:literal),
     fr: [$($afr:literal),*], en: [$($aen:literal),*] $(, restart: $restart:literal)?) => {
        SettingDescriptor {
            key: $key,
            kind: $kind,
            name: Localized::new($nfr, $nen),
            description: Localized::new($dfr, $den),
            aliases_fr: &[$($afr),*],
            aliases_en: &[$($aen),*],
            requires_restart: false $(|| $restart)?,
        }
    };
}

/// All user settings (everything in `config.toml` except `config_version`).
pub static REGISTRY: &[SettingDescriptor] = &[
    setting!("hotkey", SettingKind::Hotkey,
        ("Raccourci global", "Global shortcut"),
        ("Raccourci qui affiche ou cache Flair", "Shortcut that shows or hides Flair"),
        fr: ["raccourci", "touche"], en: ["shortcut", "key"]),
    setting!("ui_language", SettingKind::Choice(&["system", "fr", "en"]),
        ("Langue de l'interface", "Interface language"),
        ("Langue de l'interface et des résultats", "Language of the interface and results"),
        fr: ["langue interface"], en: ["interface language"]),
    setting!("input_languages", SettingKind::List { item: ListItem::Language, non_empty: true },
        ("Langues de saisie", "Input languages"),
        ("Langues de saisie actives, dans l'ordre de préférence", "Active input languages, in order of preference"),
        fr: ["langues", "langue"], en: ["languages", "language"]),
    setting!("decimal_separator", SettingKind::Choice(&["auto", ",", "."]),
        ("Séparateur décimal", "Decimal separator"),
        ("Virgule ou point pour les nombres décimaux", "Comma or dot for decimal numbers"),
        fr: ["virgule", "décimale"], en: ["decimal", "comma"]),
    setting!("date_format", SettingKind::Choice(&["auto", "dmy", "mdy", "ymd"]),
        ("Format des dates", "Date format"),
        ("Ordre jour, mois, année des dates numériques", "Day, month, year order of numeric dates"),
        fr: ["date"], en: ["date"]),
    setting!("max_results", SettingKind::Integer { min: 1, max: 20 },
        ("Nombre de résultats", "Number of results"),
        ("Nombre maximal de résultats affichés", "Maximum number of results shown"),
        fr: ["résultats"], en: ["results"]),
    setting!("keep_last_query", SettingKind::Bool,
        ("Garder la dernière recherche", "Keep last query"),
        ("Garder la dernière recherche quand Flair réapparaît", "Keep the last query when Flair shows up again"),
        fr: ["garder recherche"], en: ["keep query"]),
    setting!("autostart", SettingKind::Bool,
        ("Lancement au démarrage", "Launch at startup"),
        ("Lancer Flair à l'ouverture de la session", "Start Flair when the session opens"),
        fr: ["démarrage"], en: ["startup"]),
    setting!("log_level", SettingKind::Choice(&["error", "warn", "info", "debug", "trace"]),
        ("Niveau des logs", "Log level"),
        ("Détail des journaux (FLAIR_LOG est prioritaire)", "Log verbosity (FLAIR_LOG takes precedence)"),
        fr: ["logs", "journaux"], en: ["logs"], restart: true),
    // [calc]
    setting!("calc.angle_unit", SettingKind::Choice(&["deg", "rad"]),
        ("Unité d'angle", "Angle unit"),
        ("Unité par défaut des fonctions trigonométriques", "Default unit of trigonometric functions"),
        fr: ["angle", "degrés", "radians"], en: ["angle", "degrees", "radians"]),
    setting!("calc.significant_digits", SettingKind::Integer { min: 1, max: 100 },
        ("Chiffres significatifs", "Significant digits"),
        ("Chiffres significatifs affichés", "Significant digits shown"),
        fr: ["chiffres", "précision"], en: ["digits", "precision"]),
    setting!("calc.binary_prefixes", SettingKind::Bool,
        ("Préfixes binaires", "Binary prefixes"),
        ("Ko/Mo/Go en 1024 (comme l'Explorateur Windows) au lieu de 1000", "KB/MB/GB as 1024 (like Windows Explorer) instead of 1000"),
        fr: ["octets binaire"], en: ["binary bytes"]),
    setting!("calc.currency", SettingKind::Bool,
        ("Devises", "Currencies"),
        ("Conversions de devises (taux téléchargés et mis en cache)", "Currency conversions (rates downloaded and cached)"),
        fr: ["devises", "monnaie"], en: ["currency", "money"]),
    setting!("calc.history_size", SettingKind::Integer { min: 0, max: 1000 },
        ("Taille de l'historique", "History size"),
        ("Nombre de calculs gardés dans l'historique", "Number of calculations kept in history"),
        fr: ["historique"], en: ["history"]),
    // [theme]
    setting!("theme.mode", SettingKind::Choice(&["system", "light", "dark"]),
        ("Mode du thème", "Theme mode"),
        ("Suivre le système, ou forcer le thème clair ou sombre", "Follow the system, or force the light or dark theme"),
        fr: ["mode", "clair", "sombre"], en: ["mode", "light", "dark"]),
    setting!("theme.light", SettingKind::Text,
        ("Thème clair", "Light theme"),
        ("Thème utilisé en mode clair", "Theme used in light mode"),
        fr: ["thème clair"], en: ["light theme"]),
    setting!("theme.dark", SettingKind::Text,
        ("Thème sombre", "Dark theme"),
        ("Thème utilisé en mode sombre", "Theme used in dark mode"),
        fr: ["thème sombre"], en: ["dark theme"]),
    setting!("theme.opacity", SettingKind::Float { min: 0.85, max: 1.0 },
        ("Opacité", "Opacity"),
        ("Transparence du fond, si la plateforme le permet", "Background transparency, if the platform allows it"),
        fr: ["transparence", "opacité"], en: ["opacity", "transparency"]),
    setting!("theme.icons", SettingKind::Choice(&["color", "mono"]),
        ("Icônes", "Icons"),
        ("Icônes d'applications en couleur ou monochromes", "Application icons in color or monochrome"),
        fr: ["icônes"], en: ["icons"]),
    setting!("theme.font", SettingKind::Text,
        ("Police", "Font"),
        ("inter, system, ou le nom d'une police installée", "inter, system, or the name of an installed font"),
        fr: ["police"], en: ["font"]),
    setting!("theme.tray_icon", SettingKind::Choice(&["auto", "accent"]),
        ("Icône de notification", "Tray icon"),
        ("Couleur de l'icône : suit la barre des tâches, ou couleur d'accent", "Icon color: follows the taskbar, or accent color"),
        fr: ["icône notification"], en: ["tray"]),
    // [files]
    setting!("files.enabled", SettingKind::Bool,
        ("Recherche de fichiers", "File search"),
        ("Indexer et rechercher les fichiers", "Index and search files"),
        fr: ["fichiers"], en: ["files"]),
    setting!("files.roots", SettingKind::List { item: ListItem::Path, non_empty: false },
        ("Dossiers indexés", "Indexed folders"),
        ("Dossiers racines de l'index de fichiers", "Root folders of the file index"),
        fr: ["dossiers", "racines"], en: ["folders", "roots"]),
    setting!("files.exclude", SettingKind::List { item: ListItem::Text, non_empty: false },
        ("Exclusions", "Exclusions"),
        ("Noms de dossiers ou motifs ignorés par l'index", "Folder names or patterns ignored by the index"),
        fr: ["exclure", "exclusions"], en: ["exclude"]),
    setting!("files.include_hidden", SettingKind::Bool,
        ("Fichiers cachés", "Hidden files"),
        ("Indexer aussi les fichiers et dossiers cachés", "Also index hidden files and folders"),
        fr: ["cachés"], en: ["hidden"]),
    setting!("files.other_drives", SettingKind::Bool,
        ("Autres disques", "Other drives"),
        ("Windows : indexer aussi les autres disques (D:\\, E:\\…)", "Windows: also index other drives (D:\\, E:\\…)"),
        fr: ["disques"], en: ["drives"]),
    // [resources]
    setting!("resources.renderer", SettingKind::Choice(&["auto", "gpu", "cpu"]),
        ("Moteur de rendu", "Renderer"),
        ("Rendu GPU, ou logiciel (cpu) sans mémoire vidéo", "GPU rendering, or software (cpu) without video memory"),
        fr: ["rendu"], en: ["renderer", "rendering"], restart: true),
    setting!("resources.pause_on_battery", SettingKind::Bool,
        ("Pause sur batterie", "Pause on battery"),
        ("Suspendre la surveillance et l'indexation sur batterie", "Suspend watching and indexing on battery"),
        fr: ["batterie"], en: ["battery"]),
    setting!("resources.trim_memory_after", SettingKind::Integer { min: 0, max: 3600 },
        ("Libérer la mémoire après", "Trim memory after"),
        ("Secondes après le masquage avant de libérer la mémoire (0 = jamais)", "Seconds after hiding before freeing memory (0 = never)"),
        fr: ["mémoire"], en: ["memory"]),
    setting!("resources.efficiency_mode", SettingKind::Bool,
        ("Mode efficacité", "Efficiency mode"),
        ("Windows : mode efficacité (EcoQoS) quand Flair est caché", "Windows: efficiency mode (EcoQoS) when Flair is hidden"),
        fr: ["efficacité", "ecoqos"], en: ["efficiency", "ecoqos"]),
    // [providers]
    setting!("providers.apps", SettingKind::Bool,
        ("Applications", "Applications"),
        ("Rechercher les applications installées", "Search installed applications"),
        fr: ["applications", "apps"], en: ["applications", "apps"]),
    setting!("providers.calculator", SettingKind::Bool,
        ("Calculatrice", "Calculator"),
        ("Calculs et conversions", "Calculations and conversions"),
        fr: ["calculatrice", "calcul"], en: ["calculator", "calc"]),
    setting!("providers.web", SettingKind::Bool,
        ("Recherche web", "Web search"),
        ("Mots-clés de recherche web", "Web search keywords"),
        fr: ["web"], en: ["web"]),
    setting!("providers.system", SettingKind::Bool,
        ("Commandes système", "System commands"),
        ("Verrouiller, éteindre, redémarrer…", "Lock, shut down, restart…"),
        fr: ["système"], en: ["system"]),
    setting!("providers.snippets", SettingKind::Bool,
        ("Snippets", "Snippets"),
        ("Rechercher dans les snippets", "Search the snippets"),
        fr: ["snippets", "extraits"], en: ["snippets"]),
    setting!("providers.macros", SettingKind::Bool,
        ("Macros", "Macros"),
        ("Rechercher dans les macros", "Search the macros"),
        fr: ["macros"], en: ["macros"]),
    setting!("providers.vault", SettingKind::Bool,
        ("Coffre", "Vault"),
        ("Rechercher dans le coffre de mots de passe avec *", "Search the password vault with *"),
        fr: ["coffre"], en: ["vault"]),
    // [snippets]
    setting!("snippets.primary_action", SettingKind::Choice(&["paste", "copy"]),
        ("Action des snippets", "Snippet action"),
        ("Ce que fait Entrée sur un snippet : coller ou copier (copier sous Wayland)", "What Enter does on a snippet: paste or copy (copy on Wayland)"),
        fr: ["coller", "action snippet"], en: ["paste", "snippet action"]),
    setting!("snippets.restore_clipboard", SettingKind::Bool,
        ("Restaurer le presse-papier", "Restore the clipboard"),
        ("Remettre l'ancien texte du presse-papier après un collage", "Put the previous clipboard text back after pasting"),
        fr: ["presse-papier"], en: ["clipboard"]),
    setting!("snippets.paste_delay", SettingKind::Integer { min: 0, max: 1000 },
        ("Délai de collage", "Paste delay"),
        ("Millisecondes entre le retour du focus et Ctrl+V", "Milliseconds between giving the focus back and Ctrl+V"),
        fr: ["délai collage"], en: ["paste delay"]),
    setting!("snippets.expansion", SettingKind::Bool,
        ("Expansion des mots-clés", "Keyword expansion"),
        ("Remplacer les mots-clés tapés dans les autres applications", "Replace keywords typed in other applications"),
        fr: ["expansion"], en: ["expansion"]),
    setting!("snippets.expansion_mode", SettingKind::Choice(&["immediate", "after_delimiter", "after_delimiter_discard"]),
        ("Moment de l'expansion", "Expansion timing"),
        ("Dès le mot-clé tapé, ou après un délimiteur (gardé ou retiré)", "As soon as the keyword is typed, or after a delimiter (kept or removed)"),
        fr: ["mode expansion"], en: ["expansion mode"]),
    setting!("snippets.expand_within_words", SettingKind::Bool,
        ("Expansion dans les mots", "Expand within words"),
        ("Déclencher aussi un mot-clé au milieu d'un mot", "Also trigger a keyword in the middle of a word"),
        fr: ["dans les mots"], en: ["within words"]),
    setting!("snippets.excluded_apps", SettingKind::List { item: ListItem::Text, non_empty: false },
        ("Applications exclues", "Excluded applications"),
        ("Pas d'expansion dans ces applications (processus ou WM_CLASS)", "No expansion in these applications (process or WM_CLASS)"),
        fr: ["applications exclues"], en: ["excluded apps"]),
    // [macros]
    setting!("macros.start_delay", SettingKind::Integer { min: 0, max: 1000 },
        ("Délai de départ des macros", "Macro start delay"),
        ("Millisecondes entre le retour du focus et le début du script", "Milliseconds between giving the focus back and the start of the script"),
        fr: ["départ macro"], en: ["macro start"]),
    setting!("macros.key_delay", SettingKind::Integer { min: 0, max: 1000 },
        ("Délai entre les touches", "Key delay"),
        ("Millisecondes après chaque key() et entre deux répétitions", "Milliseconds after each key() and between two repetitions"),
        fr: ["délai touches"], en: ["key delay"]),
    setting!("macros.type_delay", SettingKind::Integer { min: 0, max: 200 },
        ("Délai entre les caractères", "Typing delay"),
        ("Millisecondes entre deux caractères de type_text()", "Milliseconds between two characters of type_text()"),
        fr: ["délai frappe"], en: ["typing delay"]),
    setting!("macros.launch_timeout", SettingKind::Integer { min: 1, max: 60 },
        ("Attente d'une application", "Application timeout"),
        ("Secondes d'attente par défaut de launch() et open()", "Seconds launch() and open() wait by default"),
        fr: ["attente application"], en: ["launch timeout"]),
    setting!("macros.launch_settle", SettingKind::Integer { min: 0, max: 5000 },
        ("Pause après un lancement", "Pause after a launch"),
        ("Millisecondes après l'arrivée de la fenêtre, avant la suite", "Milliseconds after the window arrives, before going on"),
        fr: ["pause lancement"], en: ["launch pause"]),
    setting!("macros.stop_key", SettingKind::Key,
        ("Touche d'arrêt des macros", "Macro stop key"),
        ("Touche qui arrête la macro en cours (Escape, Pause, Ctrl+Escape…)", "Key that stops the running macro (Escape, Pause, Ctrl+Escape…)"),
        fr: ["arrêt macro"], en: ["stop key"]),
    setting!("macros.launch_blind_wait", SettingKind::Integer { min: 0, max: 60_000 },
        ("Attente sans voir les fenêtres", "Wait without seeing windows"),
        ("Millisecondes d'attente de launch() quand Flair ne voit pas les fenêtres (Wayland sans l'extension)", "Milliseconds launch() waits when Flair cannot see the windows (Wayland without the extension)"),
        fr: ["attente wayland"], en: ["blind wait"]),
    setting!("macros.restore_clipboard", SettingKind::Bool,
        ("Presse-papier après une macro", "Clipboard after a macro"),
        ("Remettre le texte du presse-papier après la macro", "Put the clipboard text back after the macro"),
        fr: ["presse-papier macro"], en: ["macro clipboard"]),
    // [vault]
    setting!("vault.file", SettingKind::Path,
        ("Fichier du coffre", "Vault file"),
        ("Fichier KeePass (.kdbx) du coffre ; vide : le coffre du dossier de données", "KeePass file (.kdbx) of the vault; empty: the vault of the data folder"),
        fr: ["fichier du coffre"], en: ["vault file"]),
    setting!("vault.clipboard_clear", SettingKind::Integer { min: 10, max: 300 },
        ("Effacement du presse-papier", "Clipboard clearing"),
        ("Secondes avant d'effacer un mot de passe copié", "Seconds before a copied password is cleared"),
        fr: ["effacer mot de passe"], en: ["clear password"]),
    setting!("vault.type_enter", SettingKind::Bool,
        ("Entrée après Ctrl+V", "Enter after Ctrl+V"),
        ("Ctrl+V appuie aussi sur Entrée après avoir écrit le mot de passe", "Ctrl+V also presses Enter after typing the password"),
        fr: ["entrée après le mot de passe"], en: ["enter after password"]),
    setting!("vault.lock_with_session", SettingKind::Bool,
        ("Fermer le coffre avec la session", "Close the vault with the session"),
        ("Fermer le coffre quand la session se verrouille ou que l'ordinateur se met en veille", "Close the vault when the session locks or the computer sleeps"),
        fr: ["verrouiller avec la session"], en: ["lock with session"]),
    setting!("vault.lock_after", SettingKind::Integer { min: 0, max: 1440 },
        ("Fermer le coffre après", "Close the vault after"),
        ("Minutes sans utilisation avant de fermer le coffre ; 0 : jamais", "Minutes without use before closing the vault; 0: never"),
        fr: ["délai du coffre"], en: ["vault delay"]),
    // [vault.generator]
    setting!("vault.generator.mode", SettingKind::Choice(&["characters", "words"]),
        ("Onglet du générateur", "Generator tab"),
        ("Dernier onglet du générateur : caractères ou mots", "Last tab of the generator: characters or words"),
        fr: ["générateur"], en: ["generator"]),
    setting!("vault.generator.length", SettingKind::Integer { min: 8, max: 64 },
        ("Longueur générée", "Generated length"),
        ("Nombre de caractères d'un mot de passe généré", "Characters of a generated password"),
        fr: ["longueur du mot de passe"], en: ["password length"]),
    setting!("vault.generator.symbols", SettingKind::Bool,
        ("Symboles", "Symbols"),
        ("Mettre des symboles dans un mot de passe généré", "Put symbols in a generated password"),
        fr: ["symboles"], en: ["symbols"]),
    setting!("vault.generator.uppercase", SettingKind::Bool,
        ("Majuscules", "Upper case"),
        ("Mettre des majuscules dans un mot de passe généré", "Put upper case letters in a generated password"),
        fr: ["majuscules"], en: ["upper case"]),
    setting!("vault.generator.digits", SettingKind::Bool,
        ("Chiffres", "Digits"),
        ("Mettre des chiffres dans un mot de passe généré", "Put digits in a generated password"),
        fr: ["chiffres"], en: ["digits"]),
    setting!("vault.generator.avoid_ambiguous", SettingKind::Bool,
        ("Éviter les caractères ambigus", "Avoid ambiguous characters"),
        ("Ne jamais tirer 0 O o 1 l I, faciles à confondre", "Never draw 0 O o 1 l I, easily mistaken"),
        fr: ["ambigus"], en: ["ambiguous"]),
    setting!("vault.generator.words", SettingKind::Integer { min: 3, max: 12 },
        ("Nombre de mots", "Number of words"),
        ("Nombre de mots d'une phrase générée", "Words of a generated passphrase"),
        fr: ["nombre de mots"], en: ["number of words"]),
    setting!("vault.generator.separator", SettingKind::Choice(&["dash", "dot", "underscore", "space"]),
        ("Séparateur des mots", "Word separator"),
        ("Entre les mots d'une phrase générée : tiret, point, tiret bas ou espace", "Between the words of a generated passphrase: dash, dot, underscore or space"),
        fr: ["séparateur"], en: ["separator"]),
    setting!("vault.generator.capitalize", SettingKind::Bool,
        ("Majuscule à chaque mot", "Capitalize each word"),
        ("Commencer chaque mot d'une phrase générée par une majuscule", "Start each word of a generated passphrase with an upper case letter"),
        fr: ["majuscule à chaque mot"], en: ["capitalize"]),
    setting!("vault.generator.add_digit", SettingKind::Bool,
        ("Ajouter un chiffre", "Add a digit"),
        ("Ajouter un chiffre à un mot de la phrase, pour les sites qui l'exigent", "Add a digit to a word of the passphrase, for the sites that want one"),
        fr: ["ajouter un chiffre"], en: ["add a digit"]),
    // [notifications]
    setting!("notifications.enabled", SettingKind::Bool,
        ("Notifications", "Notifications"),
        ("Notifier les problèmes quand Flair est caché", "Notify problems while Flair is hidden"),
        fr: ["notifications"], en: ["notifications"]),
    // [update]
    setting!("update.channel", SettingKind::Choice(&["beta", "stable"]),
        ("Canal de mise à jour", "Update channel"),
        ("beta : pré-versions, à chaque nouveauté ; stable : versions taguées", "beta: pre-releases, at every change; stable: tagged versions"),
        fr: ["canal"], en: ["channel"]),
    setting!("update.auto_check", SettingKind::Bool,
        ("Vérifier les mises à jour", "Check for updates"),
        ("Vérifier au plus une fois par jour, à l'ouverture de Flair", "Check at most once a day, when Flair opens"),
        fr: ["mise à jour auto"], en: ["auto update"]),
    // [[web]]
    setting!("web", SettingKind::WebEngines,
        ("Moteurs de recherche web", "Web search engines"),
        ("Mots-clés et adresses des moteurs de recherche ({query} = la recherche)", "Keywords and URLs of search engines ({query} = the search)"),
        fr: ["moteurs", "recherche web"], en: ["engines", "web search"]),
];

/// Reads a dotted key in a TOML table.
pub(crate) fn lookup_table<'a>(table: &'a toml::Table, key: &str) -> Option<&'a toml::Value> {
    let (first, rest) = key.split_once('.').unwrap_or((key, ""));
    let value = table.get(first)?;
    if rest.is_empty() {
        Some(value)
    } else {
        lookup(value, rest)
    }
}

/// Removes a dotted key from a TOML table (no-op if absent).
pub(crate) fn remove_key(table: &mut toml::Table, key: &str) {
    match key.split_once('.') {
        None => {
            table.remove(key);
        }
        Some((section, rest)) => {
            if let Some(toml::Value::Table(sub)) = table.get_mut(section) {
                remove_key(sub, rest);
            }
        }
    }
}

/// Keys present in `table` that are neither settings, sections, nor `config_version`.
pub(crate) fn unknown_keys(table: &toml::Table) -> Vec<String> {
    fn walk(prefix: &str, table: &toml::Table, unknown: &mut Vec<String>) {
        for (k, v) in table {
            let key = if prefix.is_empty() {
                k.clone()
            } else {
                format!("{prefix}.{k}")
            };
            if key == "config_version" || find(&key).is_some() {
                continue;
            }
            // A section, or the parent of one.
            let is_section = REGISTRY.iter().any(|d| {
                d.key
                    .strip_prefix(key.as_str())
                    .is_some_and(|rest| rest.starts_with('.'))
            });
            match v {
                toml::Value::Table(sub) if is_section => walk(&key, sub, unknown),
                _ => unknown.push(key),
            }
        }
    }
    let mut unknown = Vec::new();
    walk("", table, &mut unknown);
    unknown.sort();
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Collects the leaf keys of the default config (tables are walked, arrays are leaves).
    fn config_keys() -> BTreeSet<String> {
        fn walk(prefix: &str, value: &toml::Value, out: &mut BTreeSet<String>) {
            match value {
                toml::Value::Table(table) => {
                    for (k, v) in table {
                        let key = if prefix.is_empty() {
                            k.clone()
                        } else {
                            format!("{prefix}.{k}")
                        };
                        walk(&key, v, out);
                    }
                }
                _ => {
                    out.insert(prefix.to_owned());
                }
            }
        }
        let mut keys = BTreeSet::new();
        let defaults = toml::Value::try_from(Config::default()).expect("serializable");
        walk("", &defaults, &mut keys);
        keys.remove("config_version");
        keys
    }

    #[test]
    fn every_config_field_has_a_registry_entry_and_vice_versa() {
        let config = config_keys();
        let registry: BTreeSet<String> = REGISTRY.iter().map(|d| d.key.to_owned()).collect();
        let missing: Vec<_> = config.difference(&registry).collect();
        let extra: Vec<_> = registry.difference(&config).collect();
        assert!(
            missing.is_empty(),
            "config fields missing from the registry: {missing:?}"
        );
        assert!(
            extra.is_empty(),
            "registry entries without a config field: {extra:?}"
        );
        assert_eq!(registry.len(), REGISTRY.len(), "duplicate registry keys");
    }

    #[test]
    fn every_setting_is_described_in_both_languages() {
        for d in REGISTRY {
            for text in [d.name.fr, d.name.en, d.description.fr, d.description.en] {
                assert!(
                    !text.trim().is_empty(),
                    "{}: empty name or description",
                    d.key
                );
            }
            assert!(
                !d.aliases_fr.is_empty() && !d.aliases_en.is_empty(),
                "{}: aliases",
                d.key
            );
        }
    }

    #[test]
    fn every_default_value_is_valid() {
        for d in REGISTRY {
            let value = d
                .default_value()
                .unwrap_or_else(|| panic!("{}: no default", d.key));
            assert_eq!(d.validate(&value), Ok(()), "{}: invalid default", d.key);
        }
    }

    #[test]
    fn every_choice_deserializes_into_the_config() {
        for d in REGISTRY.iter().filter(|d| !d.choices().is_empty()) {
            for choice in d.choices() {
                let mut table = toml::Value::try_from(Config::default()).expect("serializable");
                set(&mut table, d.key, toml::Value::String((*choice).into()));
                let parsed: Result<Config, _> = table.try_into();
                assert!(
                    parsed.is_ok(),
                    "{} = {choice:?} does not deserialize",
                    d.key
                );
            }
        }
    }

    fn set(root: &mut toml::Value, key: &str, value: toml::Value) {
        let mut parts: Vec<&str> = key.split('.').collect();
        let last = parts.pop().expect("non-empty key");
        let mut cur = root;
        for p in parts {
            cur = cur.get_mut(p).expect("section exists");
        }
        cur.as_table_mut()
            .expect("table")
            .insert(last.into(), value);
    }

    #[test]
    fn validation_rules() {
        let max_results = find("max_results").expect("exists");
        assert!(max_results.validate(&toml::Value::Integer(10)).is_ok());
        assert!(matches!(
            max_results.validate(&toml::Value::Integer(99)),
            Err(ValueError::OutOfRange { .. })
        ));
        let opacity = find("theme.opacity").expect("exists");
        assert!(opacity.validate(&toml::Value::Float(0.9)).is_ok());
        assert!(opacity.validate(&toml::Value::Integer(1)).is_ok());
        assert!(opacity.validate(&toml::Value::Float(0.5)).is_err());
        let langs = find("input_languages").expect("exists");
        assert_eq!(
            langs.validate(&toml::Value::Array(vec![])),
            Err(ValueError::EmptyList)
        );
        assert!(
            langs
                .validate(&toml::Value::Array(vec!["FR!".into()]))
                .is_err()
        );
        let hotkey = find("hotkey").expect("exists");
        assert!(hotkey.validate(&"Ctrl+Space".into()).is_ok());
        assert!(hotkey.validate(&"Space".into()).is_err());
        let mode = find("theme.mode").expect("exists");
        assert!(mode.validate(&"dark".into()).is_ok());
        assert!(mode.validate(&"purple".into()).is_err());
    }
}
