//! The result sources of the application and their shared state (launch
//! history), built once at startup and kept across configuration reloads.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use flair_core::Provider;
use flair_core::frecency::Frecency;
use flair_core::history::History;
use flair_core::i18n::{I18n, Lang};
use flair_core::lexicon;
use flair_core::macros::keys::KeyCombo;
use flair_core::result::SnippetMode;
use flair_core::settings::Config;
use flair_core::settings::config::SnippetAction;
use flair_core::settings::hotkey::Hotkey;
use flair_platform::paths::Paths;
use flair_providers::Providers;
use flair_providers::apps::{AppsProvider, Texts};
use flair_providers::calc::currency::{Rates, SharedRates};
use flair_providers::calc::{self, CalcProvider, Calculator};
use flair_providers::files::{self, FilesProvider};
use flair_providers::macros::{self, MacrosProvider, SharedMacros};
use flair_providers::snippets::{self as snippets, SharedSnippets, SnippetsProvider};
use flair_providers::system::{self, SystemProvider};
use flair_providers::vault::{self, Vault, VaultProvider};
use flair_providers::web::{self, Engine, WebProvider};

#[derive(Clone)]
pub struct Sources {
    pub apps: AppsProvider,
    pub calc: Arc<CalcProvider>,
    pub files: FilesProvider,
    pub frecency: Arc<Mutex<Frecency>>,
    pub history: Arc<Mutex<History>>,
    /// The user's snippets, read at the first use.
    pub snippets: SharedSnippets,
    /// The user's macros, read at the first use.
    pub macros: SharedMacros,
    /// The password vault, open or closed.
    pub vault: Vault,
    /// Snippets can be pasted into the window used before Flair (updated at
    /// each show).
    pub can_paste: Arc<AtomicBool>,
    rates: Arc<RatesStore>,
    lexicon_dir: PathBuf,
    data_dir: PathBuf,
}

/// Exchange rates older than this are fetched again (the ECB publishes
/// once a working day).
const RATES_MAX_AGE: Duration = Duration::from_secs(6 * 3600);

/// After a failed fetch (offline), the next one waits this long.
const RATES_RETRY: Duration = Duration::from_secs(60);

/// Where the fetch of the exchange rates stands.
#[derive(Debug, Default)]
struct RatesState {
    /// When the rates in memory were fetched (date of the cache file for
    /// those read from it).
    fetched: Option<SystemTime>,
    /// A fetch is running: no second one.
    fetching: bool,
    /// When the last fetch failed.
    failed: Option<Instant>,
}

impl RatesState {
    /// True when new rates are to be fetched now: none or old ones in
    /// memory, no fetch running, and no failure a moment ago.
    fn wants_fetch(&self) -> bool {
        let fresh = self
            .fetched
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < RATES_MAX_AGE);
        let just_failed = self.failed.is_some_and(|t| t.elapsed() < RATES_RETRY);
        !self.fetching && !fresh && !just_failed
    }
}

/// The exchange rates, their cache file and their fetch. Rates are fetched
/// in the background, at startup and then when a calculation uses a rate
/// while they are missing or old: typing never waits for the network, and
/// nothing runs when no currency is typed.
struct RatesStore {
    shared: SharedRates,
    file: PathBuf,
    state: Mutex<RatesState>,
}

impl RatesStore {
    fn new(file: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            shared: Arc::new(std::sync::RwLock::new(None)),
            file,
            state: Mutex::new(RatesState::default()),
        })
    }

    /// Currency conversions are enabled: the cached rates, then new ones
    /// when the cache is missing or old.
    fn enable(self: &Arc<Self>) {
        self.load_cache();
        self.refresh();
    }

    /// Reads the cache file, unless rates are already in memory or on
    /// their way (never older rates over newer ones).
    fn load_cache(&self) {
        if self
            .state
            .lock()
            .map_or(true, |s| s.fetched.is_some() || s.fetching)
        {
            return;
        }
        let Some(cached) = Rates::load(&self.file) else {
            return;
        };
        let written = std::fs::metadata(&self.file)
            .and_then(|m| m.modified())
            .ok();
        if let Ok(mut r) = self.shared.write() {
            *r = Some(cached);
        }
        if let Ok(mut state) = self.state.lock() {
            state.fetched = written;
        }
    }

    /// Fetches new rates in the background when they are wanted (see
    /// `RatesState::wants_fetch`). Returns at once: called each time a
    /// calculation asks for a rate.
    fn refresh(self: &Arc<Self>) {
        match self.state.lock() {
            Ok(mut state) if state.wants_fetch() => state.fetching = true,
            _ => return,
        }
        let store = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("rates".into())
            .spawn(move || {
                let fetched = store.fetch();
                store.fetch_ended(fetched);
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "cannot start the exchange rates fetch");
            self.fetch_ended(false);
        }
    }

    /// Downloads the rates, caches them and shares them. False on failure
    /// (the rates in memory stay).
    fn fetch(&self) -> bool {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(15)))
            // Generic name: no user or machine information is sent.
            .user_agent("flair")
            .build()
            .into();
        let text = agent
            .get(calc::currency::URL)
            .call()
            .and_then(|mut r| r.body_mut().read_to_string());
        let Some(new) = text.ok().as_deref().and_then(Rates::parse) else {
            tracing::warn!("cannot fetch the exchange rates (offline?): using the cache");
            return false;
        };
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&self.file, new.to_json()) {
            tracing::warn!(error = %e, "cannot cache the exchange rates");
        }
        tracing::info!(date = %new.date, "exchange rates updated");
        if let Ok(mut r) = self.shared.write() {
            *r = Some(new);
        }
        true
    }

    fn fetch_ended(&self, fetched: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.fetching = false;
            if fetched {
                state.fetched = Some(SystemTime::now());
                state.failed = None;
            } else {
                state.failed = Some(Instant::now());
            }
        }
    }
}

/// The file of the vault: the setting, or the one of the data folder.
pub fn vault_file(config: &Config, data_dir: &std::path::Path) -> PathBuf {
    let file = config.vault.file.trim();
    if file.is_empty() {
        data_dir.join(VAULT_DIR).join(VAULT_NAME)
    } else {
        // An absolute path stays as it is.
        data_dir.join(file)
    }
}

/// What must stay on the disk when Flair and its data are removed: the
/// vault, the one of the data folder even when another file is used, and
/// their backup copies.
pub fn vault_paths(file: &std::path::Path, data_dir: &std::path::Path) -> Vec<PathBuf> {
    let folder = data_dir.join(VAULT_DIR);
    let used = std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some());
    let mut paths = vec![
        file.to_owned(),
        file.with_file_name(flair_vault::BACKUPS_DIR),
    ];
    if used {
        paths.push(folder);
    }
    paths
}

/// Folder of the vault in the data folder, and its name there.
pub const VAULT_DIR: &str = "vault";
const VAULT_NAME: &str = "flair.kdbx";

/// Flair's global shortcut, which no macro may press.
pub fn flair_combo(config: &Config) -> Option<KeyCombo> {
    Hotkey::parse(&config.hotkey)
        .ok()
        .and_then(|hotkey| KeyCombo::from_hotkey(&hotkey))
}

fn home() -> Option<std::path::PathBuf> {
    directories::BaseDirs::new().map(|b| b.home_dir().to_owned())
}

/// The files settings of a configuration.
fn files_settings(config: &Config) -> files::Settings {
    let f = &config.files;
    files::Settings::new(
        f.enabled,
        &f.roots,
        &f.exclude,
        f.include_hidden,
        f.other_drives,
        config.resources.pause_on_battery,
        home().as_deref(),
    )
}

fn texts(i18n: &I18n) -> Texts {
    Texts {
        lang: match i18n.lang() {
            Lang::Fr => "fr",
            Lang::En => "en",
        }
        .into(),
        subtitle: i18n.t("kind-application"),
    }
}

/// The calculator for a configuration, with the user's language files
/// (invalid ones are ignored and logged).
fn calculator(
    config: &Config,
    i18n: &I18n,
    lexicon_dir: &std::path::Path,
    rates: &Arc<RatesStore>,
) -> Calculator {
    let (user, invalid) = lexicon::load_dir(lexicon_dir);
    for (path, reason) in invalid {
        tracing::warn!(file = %path.display(), "language file ignored: {reason}");
    }
    let settings = calc::Settings {
        input_languages: config.input_languages.clone(),
        decimal_separator: config.decimal_separator,
        system_language: Lang::system_language(),
        french_interface: i18n.lang() == Lang::Fr,
        angle_unit: config.calc.angle_unit,
        significant_digits: config.calc.significant_digits as usize,
        binary_prefixes: config.calc.binary_prefixes,
        date_format: config.date_format,
        labels: calc::Labels::new(i18n),
    };
    let calculator = Calculator::new(&settings, &user);
    if config.calc.currency {
        let store = Arc::clone(rates);
        calculator
            .with_rates(Arc::clone(&rates.shared))
            .on_rates_use(Arc::new(move || store.refresh()))
    } else {
        calculator
    }
}

impl Sources {
    /// Loads the launch history and starts indexing the applications in the
    /// background. `watch`: follow changes of the app folders; without it
    /// (one-off runs like development screenshots), indexing is synchronous.
    pub fn start(paths: &Paths, config: &Config, i18n: &I18n, watch: bool) -> Self {
        let frecency = Arc::new(Mutex::new(Frecency::load(
            &paths.data_dir.join("frecency.json"),
        )));
        let icon_cache = flair_platform::apps::icon_cache_dir(&paths.cache_dir);
        let apps = AppsProvider::new(texts(i18n), Arc::clone(&frecency), icon_cache);
        if watch {
            apps.refresh();
            apps.watch();
        } else {
            // One-off run (development screenshot): results must be complete
            // before the first query.
            apps.scan_blocking();
        }
        let files = FilesProvider::new(
            paths.data_dir.join("index"),
            home(),
            Arc::clone(&frecency),
            files_settings(config),
        );
        files.start(watch);
        crate::stats::set_files(files.clone());
        let lexicon_dir = paths.lexicon_dir();
        let history = Arc::new(Mutex::new(History::load(
            &paths.data_dir.join("history.json"),
            config.calc.history_size as usize,
        )));
        let rates = RatesStore::new(paths.cache_dir.join("rates.json"));
        if config.calc.currency {
            rates.enable();
        }
        let calc = Arc::new(
            CalcProvider::new(
                calculator(config, i18n, &lexicon_dir, &rates),
                calc::Texts::new(i18n),
            )
            .with_history(Arc::clone(&history)),
        );
        let snippets = snippets::Snippets::new(flair_core::snippets::store::SnippetStore::new(
            paths.data_dir.join(flair_core::snippets::store::FILE_NAME),
        ));
        let macros = macros::Macros::new(flair_core::macros::store::MacroStore::new(
            paths.data_dir.join(flair_core::macros::store::FILE_NAME),
        ));
        Self {
            apps,
            calc,
            files,
            frecency,
            history,
            snippets,
            macros,
            vault: Vault::new(vault_file(config, &paths.data_dir)),
            can_paste: Arc::default(),
            rates,
            lexicon_dir,
            data_dir: paths.data_dir.clone(),
        }
    }

    /// The merged provider for the current configuration (enabled sources,
    /// language, list size).
    pub fn providers(&self, i18n: &I18n, config: &Config) -> Arc<dyn Provider> {
        let mut sources: Vec<Arc<dyn Provider>> = Vec::new();
        if config.providers.calculator {
            sources.push(Arc::clone(&self.calc) as Arc<dyn Provider>);
        }
        if config.providers.apps {
            sources.push(Arc::new(self.apps.clone()));
        }
        if config.files.enabled {
            sources.push(Arc::new(self.files.clone()));
        }
        if config.providers.snippets {
            sources.push(Arc::new(self.snippets_provider(config)));
        }
        if config.providers.macros {
            sources.push(Arc::new(self.macros_provider(i18n, config)));
        }
        if config.providers.vault {
            sources.push(Arc::new(VaultProvider::new(
                self.vault.clone(),
                vault::Texts::new(i18n),
                !config.vault.file.trim().is_empty(),
            )));
        }
        if config.providers.system {
            sources.push(Arc::new(SystemProvider::new(
                self.system_entries(i18n, config),
            )));
        }
        let web = config.providers.web.then(|| {
            Arc::new(WebProvider::new(
                config
                    .web
                    .iter()
                    .map(|e| Engine {
                        keyword: e.keyword.clone(),
                        name: e.name.clone(),
                        url: e.url.clone(),
                    })
                    .collect(),
                web::Texts {
                    search_with: i18n
                        .t_args("web-search-with", &[("query", "%q"), ("engine", "%e")]),
                    search_web: i18n.t_args("web-search", &[("query", "%q")]),
                },
            ))
        });
        Arc::new(Providers::new(sources, config.max_results as usize, web))
    }

    /// The snippets as results, with the actions of the configuration.
    pub fn snippets_provider(&self, config: &Config) -> SnippetsProvider {
        let primary = match config.snippets.primary_action {
            SnippetAction::Paste => SnippetMode::Paste,
            SnippetAction::Copy => SnippetMode::Copy,
        };
        SnippetsProvider::new(
            Arc::clone(&self.snippets),
            Arc::clone(&self.frecency),
            primary,
            Arc::clone(&self.can_paste),
        )
    }

    /// The macros as results.
    pub fn macros_provider(&self, i18n: &I18n, config: &Config) -> MacrosProvider {
        MacrosProvider::new(
            Arc::clone(&self.macros),
            Arc::clone(&self.snippets),
            Arc::clone(&self.frecency),
            flair_combo(config),
            macros::Texts::new(i18n),
        )
    }

    /// System commands found without `>`, with the words of the active
    /// languages.
    fn system_entries(&self, i18n: &I18n, config: &Config) -> Vec<system::Entry> {
        let words = crate::commands::words(config, &self.lexicon_dir, i18n.lang());
        crate::commands::CATALOG
            .iter()
            .filter_map(|c| match c.run {
                crate::commands::Run::System(command) => Some(system::Entry {
                    command,
                    title: i18n.t(&format!("cmd-{}", c.id)),
                    subtitle: i18n.t("kind-system"),
                    words: words
                        .all_forms(c.id)
                        .iter()
                        .map(|w| (*w).to_owned())
                        .collect(),
                }),
                _ => None,
            })
            .filter(|e| !e.words.is_empty())
            .collect()
    }

    /// Configuration reloaded: new language and settings, language files and
    /// launch history maybe imported.
    pub fn reload(&self, config: &Config, i18n: &I18n) {
        self.apps.set_texts(texts(i18n));
        self.files.reconfigure(files_settings(config));
        if self.vault.set_file(&vault_file(config, &self.data_dir)) {
            tracing::info!("vault closed: another file");
        }
        if config.calc.currency {
            self.rates.enable();
        }
        self.calc.replace(
            calculator(config, i18n, &self.lexicon_dir, &self.rates),
            calc::Texts::new(i18n),
        );
        if let Ok(mut f) = self.frecency.lock() {
            f.reload();
        }
        if let Ok(mut h) = self.history.lock() {
            h.set_max(config.calc.history_size as usize);
            h.reload();
        }
        // An import may have replaced them: read again at the next use.
        if let Some(mut store) = self.snippets.store() {
            store.reload();
        }
        if let Some(mut store) = self.macros.store() {
            store.reload();
        }
    }

    /// Records a copied calculation (`=` alone lists them).
    pub fn record_calculation(&self, input: &str) {
        if let Ok(mut h) = self.history.lock() {
            h.record(input);
        }
    }

    /// Records the launch of a result (frecency).
    pub fn record_launch(&self, id: &str) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(mut f) = self.frecency.lock() {
            f.record(id, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_are_fetched_when_missing_or_old_one_fetch_at_a_time() {
        let now = SystemTime::now();
        let state = |fetched: Option<Duration>, fetching, failed: Option<Instant>| RatesState {
            fetched: fetched.map(|age| now - age),
            fetching,
            failed,
        };
        // Nothing in memory, old rates: fetch.
        assert!(state(None, false, None).wants_fetch());
        assert!(state(Some(RATES_MAX_AGE + Duration::from_secs(60)), false, None).wants_fetch());
        // Recent rates: nothing to do.
        assert!(!state(Some(Duration::from_secs(3600)), false, None).wants_fetch());
        // A fetch already runs (two reloads in a row, a rate asked at each
        // keystroke): no second one.
        assert!(!state(None, true, None).wants_fetch());
        // Offline a moment ago: wait before the next try.
        assert!(!state(None, false, Some(Instant::now())).wants_fetch());
    }

    #[test]
    fn a_failed_fetch_is_tried_again_later_and_a_success_lasts() {
        let dir = std::env::temp_dir().join(format!("flair-rates-{}", std::process::id()));
        let store = RatesStore::new(dir.join("rates.json"));
        if let Ok(mut state) = store.state.lock() {
            state.fetching = true;
        }
        store.fetch_ended(false);
        let state = store.state.lock().expect("state");
        assert!(!state.fetching && state.failed.is_some() && state.fetched.is_none());
        assert!(!state.wants_fetch());
        drop(state);
        store.fetch_ended(true);
        let state = store.state.lock().expect("state");
        assert!(state.failed.is_none() && state.fetched.is_some());
        assert!(!state.wants_fetch());
    }

    #[test]
    fn the_cache_file_is_read_once_with_its_date() {
        let dir = std::env::temp_dir().join(format!("flair-rates-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temporary folder");
        let file = dir.join("rates.json");
        std::fs::write(
            &file,
            r#"{"base":"EUR","date":"2026-11-26","rates":{"USD":1.1}}"#,
        )
        .expect("cache file");
        let store = RatesStore::new(file);
        store.load_cache();
        let date = |store: &RatesStore| {
            store
                .shared
                .read()
                .ok()
                .and_then(|r| r.as_ref().map(|r| r.date.clone()))
        };
        assert_eq!(date(&store).as_deref(), Some("2026-11-26"));
        // Just written: recent, no fetch.
        assert!(!store.state.lock().expect("state").wants_fetch());
        // Rates in memory are never replaced by the file again.
        std::fs::write(&store.file, "oops").expect("cache file");
        store.load_cache();
        assert_eq!(date(&store).as_deref(), Some("2026-11-26"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
