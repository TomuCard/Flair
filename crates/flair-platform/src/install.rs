//! Self-installation, uninstallation and where Flair runs from.
//!
//! - Windows: `%LocalAppData%\Programs\Flair\flair.exe` (no administrator
//!   rights), Start menu shortcut (with the identity needed by the
//!   notifications), "Installed apps" entry, `.flair` association, `flair:`
//!   protocol (click on a notification).
//! - Linux: `~/.local/bin/flair`, `.desktop` entry, scalable icon, MIME type.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use directories::BaseDirs;

/// Where the running executable is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    /// In the installation folder.
    Installed,
    /// Anywhere else (downloads folder, USB key…): portable mode.
    Portable,
    /// Installed by a package manager (`/usr/...`): updates are its job.
    PackageManaged,
    /// A `cargo` build (`target/` folder): never installs nor updates.
    Development,
}

pub fn exe_name() -> &'static str {
    if cfg!(windows) { "flair.exe" } else { "flair" }
}

/// Installation folder.
pub fn install_dir() -> Option<PathBuf> {
    let base = BaseDirs::new()?;
    Some(if cfg!(windows) {
        base.data_local_dir().join("Programs").join("Flair")
    } else {
        base.home_dir().join(".local").join("bin")
    })
}

/// Installed executable path.
pub fn installed_exe() -> Option<PathBuf> {
    install_dir().map(|d| d.join(exe_name()))
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn location(exe: &Path) -> Location {
    if exe.components().any(|c| c.as_os_str() == "target") {
        return Location::Development;
    }
    if cfg!(not(windows)) && exe.starts_with("/usr") {
        return Location::PackageManaged;
    }
    match installed_exe() {
        Some(installed) if same_file(exe, &installed) => Location::Installed,
        _ => Location::Portable,
    }
}

/// True when Flair can replace its own executable (updates).
pub fn can_self_update(exe: &Path) -> bool {
    if matches!(
        location(exe),
        Location::PackageManaged | Location::Development
    ) {
        return false;
    }
    let Some(dir) = exe.parent() else {
        return false;
    };
    let probe = dir.join(".flair-write-test");
    let writable = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(probe);
    writable
}

/// Copies `src` to `dest` through a temporary file in the same folder, then
/// renames it into place. A running `dest` is first renamed to
/// `flair.previous[.exe]` (allowed on Windows for a running executable).
pub fn replace_file(src: &Path, dest: &Path) -> io::Result<()> {
    let dir = dest
        .parent()
        .ok_or_else(|| io::Error::other("no parent folder"))?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{}.new", exe_name()));
    fs::copy(src, &tmp)?;
    if dest.exists() {
        let previous = previous_exe(dest);
        let _ = fs::remove_file(&previous);
        fs::rename(dest, &previous)?;
    }
    fs::rename(&tmp, dest)
}

/// Gives a downloaded binary the execute permission (Unix; nothing to do on
/// Windows).
pub fn make_executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Runs `binary --version` before it replaces the installed one; the error
/// is the reason it cannot start. The startup health check cannot catch a
/// binary that fails before `main`: built against a newer glibc, it stops in
/// the dynamic loader (`GLIBC_2.43' not found`), so it is refused here and
/// nothing is replaced.
#[cfg(target_os = "linux")]
pub fn check_starts(binary: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut child = Command::new(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("no answer to --version".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if status.success() {
        return Ok(());
    }
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = std::io::Read::read_to_string(&mut pipe, &mut stderr);
    }
    let reason = stderr
        .lines()
        .find(|l| !l.trim().is_empty())
        .map_or_else(|| status.to_string(), |l| l.trim().to_owned());
    Err(reason)
}

/// Windows: nothing to check, a Windows binary has no such dependency.
#[cfg(not(target_os = "linux"))]
pub fn check_starts(_binary: &Path) -> Result<(), String> {
    Ok(())
}

/// `flair.previous.exe` next to `exe`: the version before the last update.
pub fn previous_exe(exe: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "flair.previous.exe"
    } else {
        "flair.previous"
    };
    exe.with_file_name(name)
}

/// Options chosen on the installation screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub autostart: bool,
}

/// Installs `src` (the running executable); returns the installed path.
/// `icon_svg`: the logo, already in its fixed application color.
pub fn install(src: &Path, options: Options, version: &str, icon_svg: &str) -> io::Result<PathBuf> {
    let target = installed_exe().ok_or_else(|| io::Error::other("no home directory"))?;
    if !same_file(src, &target) {
        replace_file(src, &target)?;
    }
    imp::register(&target, version, icon_svg)?;
    crate::autostart::set(options.autostart, &target)?;
    tracing::info!(path = %target.display(), "installed");
    Ok(target)
}

/// First start of another version: an update only replaces the executable, so
/// the registrations (shortcut, protocol, `.desktop` file…) are written again.
/// Nothing is done when Flair is not installed, or when the user removed its
/// shortcut. `marker` keeps the last `build` registered.
pub fn refresh(
    exe: &Path,
    version: &str,
    build: &str,
    icon_svg: &str,
    marker: &Path,
) -> io::Result<()> {
    if location(exe) != Location::Installed
        || !imp::is_registered()
        || fs::read_to_string(marker).is_ok_and(|v| v == build)
    {
        return Ok(());
    }
    imp::register(exe, version, icon_svg)?;
    fs::write(marker, build)?;
    tracing::info!("registrations refreshed");
    Ok(())
}

/// Identity of Flair for Windows (taskbar, notifications).
#[cfg(windows)]
pub(crate) const APP_USER_MODEL_ID: &str = "Flair";

/// Gives the process Flair's identity. Before any window, and on Linux
/// before any portal call (its systemd scope names it for the portals).
pub fn identify_process() {
    #[cfg(windows)]
    imp::identify_process();
    #[cfg(target_os = "linux")]
    crate::portal::enter_app_scope();
}

/// The Start menu shortcut carries Flair's identity.
#[cfg(windows)]
pub(crate) fn has_identity() -> bool {
    imp::has_identity()
}

/// Removes shortcuts, registrations and the executable (deleted after exit
/// on Windows). `data_dirs`: also removed when the user does not keep them,
/// except the files and folders of `kept` (the password vault).
pub fn uninstall(exe: &Path, data_dirs: &[PathBuf], kept: &[PathBuf]) -> io::Result<()> {
    crate::autostart::set(false, exe)?;
    imp::unregister()?;
    crate::hotkey::forget_desktop_shortcut();
    crate::hotkey::forget_macro_shortcuts();
    // Compared as the system knows them: `..`, links, short names.
    let kept: Vec<PathBuf> = kept
        .iter()
        .filter_map(|path| path.canonicalize().ok())
        .collect();
    for dir in data_dirs {
        match remove_except(dir, &kept) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(dir = %dir.display(), "cannot remove: {e}");
            }
            _ => {}
        }
    }
    let _ = fs::remove_file(previous_exe(exe));
    let dir = (location(exe) == Location::Installed && cfg!(windows))
        .then(|| exe.parent())
        .flatten();
    crate::process::delete_after_exit(exe, dir)?;
    tracing::info!(path = %exe.display(), "uninstalled");
    Ok(())
}

/// Removes a folder but the `kept` paths in it (canonical), and the folders
/// that lead to them.
fn remove_except(dir: &Path, kept: &[PathBuf]) -> io::Result<()> {
    let real = dir.canonicalize()?;
    if kept.iter().any(|k| real.starts_with(k)) {
        return Ok(());
    }
    if !kept.iter().any(|k| k.starts_with(&real)) {
        return fs::remove_dir_all(dir);
    }
    let mut result = Ok(());
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        // A link is removed, never followed.
        let removed = if entry.file_type()?.is_dir() {
            remove_except(&path, kept)
        } else if path.canonicalize().is_ok_and(|p| kept.contains(&p)) {
            Ok(())
        } else {
            fs::remove_file(&path)
        };
        // The rest is removed all the same.
        if removed.is_err() {
            result = removed;
        }
    }
    result
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::{
        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0, PropVariantToStringAlloc,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHStrDupW,
        SetCurrentProcessExplicitAppUserModelID, ShellLink,
    };
    use windows::core::{HSTRING, Interface, PCWSTR};

    const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Flair";
    const EXT_KEY: &str = r"Software\Classes\.flair";
    const PROGID_KEY: &str = r"Software\Classes\Flair.Export";
    const PROTOCOL_KEY: &str = r"Software\Classes\flair";

    fn io(e: windows::core::Error) -> io::Error {
        io::Error::other(e)
    }

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(Some(0))
            .collect()
    }

    /// Opens (creating) `HKCU\<path>`, writes the values, closes it.
    fn write_key(path: &str, strings: &[(&str, &str)], dwords: &[(&str, u32)]) -> io::Result<()> {
        let mut key = HKEY::default();
        // SAFETY: valid NUL-terminated path and out parameter.
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
        }
        .ok()
        .map_err(io)?;
        let mut result = Ok(());
        for (name, value) in strings {
            let data = wide(value);
            // SAFETY: the byte view covers exactly the live `data` buffer.
            let bytes =
                unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
            let name = (!name.is_empty()).then(|| HSTRING::from(*name));
            let name_ptr = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
            // SAFETY: open key, valid name (or null for the default value) and data.
            let r = unsafe { RegSetValueExW(key, name_ptr, None, REG_SZ, Some(bytes)) };
            if result.is_ok() {
                result = r.ok().map_err(io);
            }
        }
        for (name, value) in dwords {
            let bytes = value.to_le_bytes();
            // SAFETY: open key, valid name and 4 bytes of data.
            let r = unsafe {
                RegSetValueExW(key, &HSTRING::from(*name), None, REG_DWORD, Some(&bytes))
            };
            if result.is_ok() {
                result = r.ok().map_err(io);
            }
        }
        // SAFETY: closing the key opened above.
        let _ = unsafe { RegCloseKey(key) };
        result
    }

    fn delete_tree(path: &str) {
        // SAFETY: constant root and valid path; a missing key is fine.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path)) };
    }

    fn start_menu_shortcut() -> Option<std::path::PathBuf> {
        directories::BaseDirs::new().map(|b| {
            b.config_dir()
                .join(r"Microsoft\Windows\Start Menu\Programs\Flair.lnk")
        })
    }

    pub fn is_registered() -> bool {
        start_menu_shortcut().is_some_and(|link| link.exists())
    }

    pub fn identify_process() {
        // SAFETY: valid NUL-terminated string.
        let set = unsafe {
            SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(super::APP_USER_MODEL_ID))
        };
        if let Err(error) = set {
            tracing::warn!(%error, "no application identity");
        }
    }

    pub fn has_identity() -> bool {
        start_menu_shortcut()
            .filter(|link| link.exists())
            .and_then(|link| identity(&link).ok())
            .is_some_and(|id| id == super::APP_USER_MODEL_ID)
    }

    /// Runs `f` with COM initialized on this thread.
    fn with_com<T>(f: impl FnOnce() -> windows::core::Result<T>) -> io::Result<T> {
        // SAFETY: uninitialized below if it succeeded, after `f` dropped its
        // objects.
        let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let result = f();
        if init.is_ok() {
            // SAFETY: balances the successful initialization above.
            unsafe { CoUninitialize() };
        }
        result.map_err(io)
    }

    /// The identity (AUMID) carried by a shortcut.
    fn identity(link: &Path) -> io::Result<String> {
        with_com(|| {
            // SAFETY: COM is initialized; the strings outlive the calls, and
            // the one returned is copied, then freed as documented.
            unsafe {
                let file: IPersistFile = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                file.Load(&HSTRING::from(link.as_os_str()), STGM_READ)?;
                let store: IPropertyStore = file.cast()?;
                let value = store.GetValue(&PKEY_AppUserModel_ID)?;
                let text = PropVariantToStringAlloc(&value)?;
                let id = text.to_string();
                CoTaskMemFree(Some(text.as_ptr().cast()));
                Ok(id.unwrap_or_default())
            }
        })
    }

    /// A string property (`VT_LPWSTR`, the type of the identity).
    fn string_property(text: &str) -> windows::core::Result<PROPVARIANT> {
        // SAFETY: the copy is allocated by COM; `PROPVARIANT` owns it and
        // frees it when dropped.
        let copy = unsafe { SHStrDupW(&HSTRING::from(text)) }?;
        Ok(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_LPWSTR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: PROPVARIANT_0_0_0 { pwszVal: copy },
                }),
            },
        })
    }

    fn create_shortcut(target: &Path, link: &Path) -> io::Result<()> {
        with_com(|| {
            // SAFETY: COM is initialized; the strings and the property outlive
            // the calls.
            unsafe {
                let shell_link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell_link.SetPath(&HSTRING::from(target.as_os_str()))?;
                if let Some(dir) = target.parent() {
                    shell_link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
                }
                shell_link.SetDescription(&HSTRING::from("Flair"))?;
                shell_link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
                // Windows only shows the notifications of an application
                // whose shortcut has its identity.
                let store: IPropertyStore = shell_link.cast()?;
                store.SetValue(
                    &PKEY_AppUserModel_ID,
                    &string_property(super::APP_USER_MODEL_ID)?,
                )?;
                store.Commit()?;
                let file: IPersistFile = shell_link.cast()?;
                file.Save(&HSTRING::from(link.as_os_str()), true)
            }
        })
    }

    pub fn register(target: &Path, version: &str, _icon_svg: &str) -> io::Result<()> {
        let exe = target.display().to_string();
        let dir = target
            .parent()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        if let Some(link) = start_menu_shortcut() {
            create_shortcut(target, &link)?;
        }
        let size_kb = std::fs::metadata(target)
            .map_or(0, |m| u32::try_from(m.len() / 1024).unwrap_or(u32::MAX));
        write_key(
            UNINSTALL_KEY,
            &[
                ("DisplayName", "Flair"),
                ("DisplayVersion", version),
                ("Publisher", "Flair"),
                ("DisplayIcon", &format!("{exe},0")),
                ("InstallLocation", &dir),
                ("UninstallString", &format!("\"{exe}\" --uninstall")),
                (
                    "URLInfoAbout",
                    &format!("https://github.com/{}", flair_core::update::REPOSITORY),
                ),
            ],
            &[("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", size_kb)],
        )?;
        // Double-click on a `.flair` file opens Flair on the import summary.
        write_key(
            EXT_KEY,
            &[
                ("", "Flair.Export"),
                ("Content Type", "application/x-flair"),
            ],
            &[],
        )?;
        write_key(PROGID_KEY, &[("", "Flair")], &[])?;
        write_key(
            &format!(r"{PROGID_KEY}\DefaultIcon"),
            &[("", &format!("{exe},0"))],
            &[],
        )?;
        write_key(
            &format!(r"{PROGID_KEY}\shell\open\command"),
            &[("", &format!("\"{exe}\" \"%1\""))],
            &[],
        )?;
        // Click on a notification: `flair:notice/<n>`.
        write_key(
            PROTOCOL_KEY,
            &[("", "URL:Flair"), ("URL Protocol", "")],
            &[],
        )?;
        write_key(
            &format!(r"{PROTOCOL_KEY}\shell\open\command"),
            &[("", &format!("\"{exe}\" --notice \"%1\""))],
            &[],
        )?;
        // SAFETY: documented notification without item arguments.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        Ok(())
    }

    pub fn unregister() -> io::Result<()> {
        if let Some(link) = start_menu_shortcut() {
            let _ = std::fs::remove_file(link);
        }
        delete_tree(UNINSTALL_KEY);
        delete_tree(EXT_KEY);
        delete_tree(PROGID_KEY);
        delete_tree(PROTOCOL_KEY);
        // SAFETY: documented notification without item arguments.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_shortcut_carries_the_identity() {
            let dir = std::env::temp_dir().join(format!("flair-link-{}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("dir");
            let link = dir.join("Flair.lnk");
            let exe = std::env::current_exe().expect("exe");
            create_shortcut(&exe, &link).expect("shortcut");
            let id = identity(&link);
            let _ = std::fs::remove_dir_all(dir);
            assert_eq!(id.expect("identity"), super::super::APP_USER_MODEL_ID);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    fn share_dir() -> io::Result<PathBuf> {
        directories::BaseDirs::new()
            .map(|b| b.data_dir().to_path_buf())
            .ok_or_else(|| io::Error::other("no home directory"))
    }

    fn files() -> io::Result<[PathBuf; 3]> {
        let share = share_dir()?;
        Ok([
            share.join("applications/flair.desktop"),
            share.join("icons/hicolor/scalable/apps/flair.svg"),
            share.join("mime/packages/flair.xml"),
        ])
    }

    pub fn is_registered() -> bool {
        files().is_ok_and(|[desktop, ..]| desktop.exists())
    }

    fn write(path: &Path, data: &str) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, data)
    }

    fn refresh_databases() {
        // Best effort: the desktop picks the files up at next login anyway.
        if let Ok(share) = share_dir() {
            let _ = std::process::Command::new("update-mime-database")
                .arg(share.join("mime"))
                .output();
            let _ = std::process::Command::new("update-desktop-database")
                .arg(share.join("applications"))
                .output();
        }
    }

    pub fn register(target: &Path, version: &str, icon_svg: &str) -> io::Result<()> {
        // The windows of the macros on Wayland (GNOME only).
        if let Err(error) = crate::gnome_shell::install(target, version) {
            tracing::warn!(%error, "GNOME Shell extension not written");
        }
        let [desktop, icon, mime] = files()?;
        let exec = target.display().to_string().replace('"', "\\\"");
        write(
            &desktop,
            &format!(
                "[Desktop Entry]\nType=Application\nName=Flair\nComment=Keyboard launcher\n\
                 Exec=\"{exec}\" %f\nIcon=flair\nTerminal=false\nCategories=Utility;\n\
                 MimeType=application/x-flair;\nStartupNotify=false\n\
                 X-GNOME-UsesNotifications=true\n"
            ),
        )?;
        write(&icon, icon_svg)?;
        write(
            &mime,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n\
             \x20 <mime-type type=\"application/x-flair\">\n\
             \x20   <comment>Flair export</comment>\n\
             \x20   <glob pattern=\"*.flair\"/>\n\
             \x20 </mime-type>\n</mime-info>\n",
        )?;
        refresh_databases();
        Ok(())
    }

    pub fn unregister() -> io::Result<()> {
        crate::gnome_shell::uninstall();
        for file in files()? {
            let _ = fs::remove_file(file);
        }
        refresh_databases();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_builds_are_recognized() {
        assert_eq!(
            location(Path::new("/home/u/code/flair/target/release/flair")),
            Location::Development
        );
        assert!(!can_self_update(Path::new(
            "/home/u/code/flair/target/release/flair"
        )));
        if cfg!(not(windows)) {
            assert_eq!(
                location(Path::new("/usr/bin/flair")),
                Location::PackageManaged
            );
        }
        assert_eq!(
            location(Path::new("/tmp/Downloads/flair")),
            Location::Portable
        );
    }

    #[test]
    fn the_kept_files_survive_the_removal_of_everything_else() {
        let root = std::env::temp_dir().join(format!("flair-kept-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            fs::write(path, b"x").expect("write");
        };
        for path in [
            "data/frecency.json",
            "data/backups/a.flair",
            "data/vault/flair.kdbx",
            "data/vault/backups/1.kdbx",
            "data/safe/mine.kdbx",
            "data/safe/other.txt",
            "config/config.toml",
        ] {
            write(path);
        }
        let kept: Vec<PathBuf> = ["data/vault", "data/safe/mine.kdbx"]
            .iter()
            .map(|p| root.join(p).canonicalize().expect("path"))
            .collect();
        remove_except(&root.join("data"), &kept).expect("data");
        remove_except(&root.join("config"), &kept).expect("config");
        let left = |path: &str| root.join(path).exists();
        assert!(left("data/vault/flair.kdbx") && left("data/vault/backups/1.kdbx"));
        assert!(left("data/safe/mine.kdbx") && !left("data/safe/other.txt"));
        assert!(!left("data/frecency.json") && !left("data/backups"));
        assert!(!left("config"));
        // A folder in a kept one stays whole.
        remove_except(&root.join("data/vault/backups"), &kept).expect("inside");
        assert!(left("data/vault/backups/1.kdbx"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn replace_keeps_the_previous_version() {
        let dir = std::env::temp_dir().join(format!("flair-replace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        let (new, dest) = (dir.join("download"), dir.join(exe_name()));
        fs::write(&dest, b"v1").expect("v1");
        fs::write(&new, b"v2").expect("v2");
        replace_file(&new, &dest).expect("replaced");
        assert_eq!(fs::read(&dest).expect("dest"), b"v2");
        assert_eq!(fs::read(previous_exe(&dest)).expect("previous"), b"v1");
        let _ = fs::remove_dir_all(dir);
    }
}
