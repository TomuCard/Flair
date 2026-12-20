//! GNOME without the GlobalShortcuts portal (GNOME 46 and 47, Ubuntu 24.04):
//! Flair writes a GNOME custom shortcut that runs `flair --toggle`. GNOME
//! Settings shows it under Keyboard › Custom Shortcuts, and it keeps working
//! while Flair is not running (`--toggle` starts it).
//!
//! The macros' shortcuts are custom shortcuts too, one per macro
//! (`flair-macro-<id>`), running `flair --macro <id>`.
//!
//! When GNOME already uses the key (`Alt+Space` opens the window menu by
//! default), nothing is changed: the caller gets `DesktopConflict` and frees
//! the key with `free_conflict` only once the user agrees.

use std::process::Command;

use flair_core::settings::Hotkey;

use super::{HotkeyError, keysym};

const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
/// Flair's custom shortcut (the same path as the manual instructions).
const FLAIR_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/flair/";
/// The custom shortcuts of the macros: this, the macro's id, `/`.
const MACRO_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/flair-macro-";
/// Schemas holding GNOME's own shortcuts.
const SCHEMAS: &[&str] = &[
    "org.gnome.desktop.wm.keybindings",
    "org.gnome.shell.keybindings",
    "org.gnome.mutter.keybindings",
    "org.gnome.mutter.wayland.keybindings",
    MEDIA_KEYS,
];

/// The binding stays in GNOME's settings after Flair exits: nothing to undo.
pub struct Registration;

/// True on a GNOME session with the custom shortcuts schema.
pub fn available() -> bool {
    let gnome = std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case("gnome")));
    gnome && gsettings(&["get", MEDIA_KEYS, "custom-keybindings"]).is_some()
}

/// GNOME's key repeat settings; `None` outside GNOME or when unreadable.
pub fn key_repeat() -> Option<KeyRepeat> {
    let gnome = std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|d| d.split(':').any(|part| part.eq_ignore_ascii_case("gnome")));
    if !gnome {
        return None;
    }
    parse_key_repeat(&gsettings(&[
        "list-recursively",
        "org.gnome.desktop.peripherals.keyboard",
    ])?)
}

/// Key repeat of the desktop: the first repeat comes `delay` after the press,
/// the next ones every `interval`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRepeat {
    Off,
    On {
        delay: std::time::Duration,
        interval: std::time::Duration,
    },
}

/// `gsettings list-recursively org.gnome.desktop.peripherals.keyboard`.
fn parse_key_repeat(listing: &str) -> Option<KeyRepeat> {
    // Lines like `org.gnome.desktop.peripherals.keyboard delay uint32 500`.
    let value = |key: &str| {
        listing.lines().find_map(|line| {
            let mut parts = line.split_whitespace().skip(1);
            if parts.next()? == key {
                parts.last()
            } else {
                None
            }
        })
    };
    if value("repeat")? == "false" {
        return Some(KeyRepeat::Off);
    }
    let ms = |key: &str| {
        value(key)?
            .parse::<u64>()
            .ok()
            .map(std::time::Duration::from_millis)
    };
    Some(KeyRepeat::On {
        delay: ms("delay")?,
        interval: ms("repeat-interval")?,
    })
}

/// `Alt+Space` → `<Alt>space`.
pub fn accelerator(hotkey: &Hotkey) -> String {
    let mut accel = String::new();
    for (on, name) in [
        (hotkey.ctrl, "<Control>"),
        (hotkey.alt, "<Alt>"),
        (hotkey.shift, "<Shift>"),
        (hotkey.super_key, "<Super>"),
    ] {
        if on {
            accel.push_str(name);
        }
    }
    accel.push_str(&keysym(&hotkey.key));
    accel
}

pub fn register(hotkey: &Hotkey) -> Result<Registration, HotkeyError> {
    bind(FLAIR_PATH, "Flair", hotkey, &command(&["--toggle"]))?;
    Ok(Registration)
}

/// The custom shortcut of a macro: `flair --macro <id>`, named after it.
pub fn register_macro(id: &str, hotkey: &Hotkey, name: &str) -> Result<(), HotkeyError> {
    let id = clean_id(id);
    let path = format!("{MACRO_PATH}{id}/");
    bind(
        &path,
        &format!("Flair – {name}"),
        hotkey,
        &command(&["--macro", &id]),
    )
}

/// Removes the custom shortcuts of the macros not in `kept` (ids).
pub fn keep_macros(kept: &[String]) {
    let paths = custom_paths();
    let gone: Vec<&String> = paths
        .iter()
        .filter(|p| {
            p.strip_prefix(MACRO_PATH)
                .and_then(|rest| rest.strip_suffix('/'))
                .is_some_and(|id| !kept.iter().any(|k| clean_id(k) == id))
        })
        .collect();
    if gone.is_empty() {
        return;
    }
    for path in &gone {
        reset(path);
    }
    let left: Vec<String> = paths
        .iter()
        .filter(|p| !gone.contains(p))
        .map(|p| quote(p))
        .collect();
    match set(
        MEDIA_KEYS,
        "custom-keybindings",
        &format!("[{}]", left.join(", ")),
    ) {
        Ok(()) => tracing::info!(count = gone.len(), "GNOME macro shortcuts removed"),
        Err(e) => tracing::warn!("cannot remove GNOME macro shortcuts: {e}"),
    }
}

/// Whether GNOME leaves `hotkey` to the macro `id` (its own shortcut aside).
pub fn check_macro(id: &str, hotkey: &Hotkey) -> Result<(), HotkeyError> {
    let path = format!("{MACRO_PATH}{}/", clean_id(id));
    match find_conflict(&accelerator(hotkey), &path) {
        Some(conflict) => Err(HotkeyError::DesktopConflict {
            hotkey: hotkey.to_string(),
            owner: conflict.label,
        }),
        None => Ok(()),
    }
}

/// An id usable in a settings path and a command line.
fn clean_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

/// Writes the custom shortcut at `path`, unless GNOME uses the key.
fn bind(path: &str, name: &str, hotkey: &Hotkey, command: &str) -> Result<(), HotkeyError> {
    let accel = accelerator(hotkey);
    // Already bound as wanted (every start after the first): no scan.
    if custom_get(path, "binding").is_some_and(|b| same_accel(&b, &accel))
        && custom_get(path, "command").as_deref() == Some(command)
        && custom_get(path, "name").as_deref() == Some(name)
        && custom_paths().iter().any(|p| p == path)
    {
        return Ok(());
    }
    if let Some(conflict) = find_conflict(&accel, path) {
        return Err(HotkeyError::DesktopConflict {
            hotkey: hotkey.to_string(),
            owner: conflict.label,
        });
    }
    write_binding(path, name, &accel, command)
        .map_err(|e| HotkeyError::Failed(hotkey.to_string(), e))?;
    tracing::info!("GNOME custom shortcut written");
    Ok(())
}

/// Removes `hotkey` from the GNOME shortcut using it (after the user agreed).
pub fn free_conflict(hotkey: &Hotkey) -> Result<(), String> {
    let accel = accelerator(hotkey);
    let Some(conflict) = find_conflict(&accel, FLAIR_PATH) else {
        return Ok(());
    };
    let value = match conflict.value {
        Value::List(items) => {
            let kept: Vec<String> = items
                .into_iter()
                .filter(|a| !same_accel(a, &accel))
                .map(|a| quote(&a))
                .collect();
            format!("[{}]", kept.join(", "))
        }
        Value::Single(_) => "''".to_owned(),
    };
    set(&conflict.schema, &conflict.key, &value)?;
    tracing::info!(schema = %conflict.schema, key = %conflict.key, %accel, "GNOME shortcut freed");
    Ok(())
}

/// Removes Flair's custom shortcut (uninstallation, portal now available).
pub fn remove() {
    let paths = custom_paths();
    if !paths.iter().any(|p| p == FLAIR_PATH) {
        return;
    }
    reset(FLAIR_PATH);
    let kept: Vec<String> = paths
        .iter()
        .filter(|p| *p != FLAIR_PATH)
        .map(|p| quote(p))
        .collect();
    if let Err(e) = set(
        MEDIA_KEYS,
        "custom-keybindings",
        &format!("[{}]", kept.join(", ")),
    ) {
        tracing::warn!("cannot remove the GNOME custom shortcut: {e}");
    } else {
        tracing::info!("GNOME custom shortcut removed");
    }
}

/// Forgets the settings of the custom shortcut at `path`.
fn reset(path: &str) {
    let schema = format!("{CUSTOM}:{path}");
    for key in ["name", "command", "binding"] {
        let _ = gsettings(&["reset", &schema, key]);
    }
}

fn write_binding(path: &str, name: &str, accel: &str, command: &str) -> Result<(), String> {
    let schema = format!("{CUSTOM}:{path}");
    set(&schema, "name", &quote(name))?;
    set(&schema, "command", &quote(command))?;
    set(&schema, "binding", &quote(accel))?;
    let mut paths = custom_paths();
    if !paths.iter().any(|p| p == path) {
        paths.push(path.to_owned());
        let list: Vec<String> = paths.iter().map(|p| quote(p)).collect();
        set(
            MEDIA_KEYS,
            "custom-keybindings",
            &format!("[{}]", list.join(", ")),
        )?;
    }
    Ok(())
}

/// `<path to flair> <args>`, quoted for GNOME (it splits like a shell).
fn command(args: &[&str]) -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "flair".into());
    let exe = if exe
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        exe
    } else {
        format!("'{}'", exe.replace('\'', r"'\''"))
    };
    std::iter::once(exe)
        .chain(args.iter().map(|a| (*a).to_owned()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Debug, PartialEq)]
enum Value {
    List(Vec<String>),
    Single(String),
}

struct Conflict {
    schema: String,
    key: String,
    value: Value,
    /// Shown to the user: GNOME's summary of the setting, or the custom
    /// shortcut's name.
    label: String,
}

/// The GNOME shortcut (built-in or another custom one than `own`) using
/// `accel`.
fn find_conflict(accel: &str, own: &str) -> Option<Conflict> {
    for schema in SCHEMAS {
        let Some(listing) = gsettings(&["list-recursively", schema]) else {
            continue;
        };
        for line in listing.lines() {
            let mut parts = line.splitn(3, ' ');
            let (Some(schema), Some(key), Some(raw)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let value = parse_value(raw);
            let used = match &value {
                Value::List(items) => items.iter().any(|a| same_accel(a, accel)),
                Value::Single(a) => same_accel(a, accel),
            };
            if used {
                let label = gsettings(&["describe", schema, key])
                    .and_then(|s| {
                        s.lines()
                            .next()
                            .map(|l| l.trim().trim_end_matches('.').to_owned())
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| key.to_owned());
                return Some(Conflict {
                    schema: schema.to_owned(),
                    key: key.to_owned(),
                    value,
                    label,
                });
            }
        }
    }
    for path in custom_paths().into_iter().filter(|p| p != own) {
        let schema = format!("{CUSTOM}:{path}");
        let binding = gsettings(&["get", &schema, "binding"]).map(|v| parse_value(&v));
        if let Some(Value::Single(b)) = binding
            && same_accel(&b, accel)
        {
            let label = gsettings(&["get", &schema, "name"])
                .and_then(|v| match parse_value(&v) {
                    Value::Single(name) if !name.is_empty() => Some(name),
                    _ => None,
                })
                .unwrap_or_else(|| path.clone());
            return Some(Conflict {
                schema,
                key: "binding".into(),
                value: Value::Single(b),
                label,
            });
        }
    }
    None
}

fn custom_paths() -> Vec<String> {
    match gsettings(&["get", MEDIA_KEYS, "custom-keybindings"]).map(|v| parse_value(&v)) {
        Some(Value::List(paths)) => paths,
        _ => Vec::new(),
    }
}

fn custom_get(path: &str, key: &str) -> Option<String> {
    let schema = format!("{CUSTOM}:{path}");
    match parse_value(&gsettings(&["get", &schema, key])?) {
        Value::Single(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}

/// GVariant text of a setting: `['<Alt>space']`, `@as []`, `'<Super>l'`.
fn parse_value(raw: &str) -> Value {
    let raw = raw.trim();
    let raw = raw.strip_prefix("@as").map_or(raw, str::trim);
    let list = raw.starts_with('[');
    let mut items = Vec::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\'' && c != '"' {
            continue;
        }
        let mut item = String::new();
        while let Some(d) = chars.next() {
            match d {
                '\\' => item.extend(chars.next()),
                d if d == c => break,
                d => item.push(d),
            }
        }
        items.push(item);
    }
    if list {
        Value::List(items)
    } else {
        Value::Single(items.into_iter().next().unwrap_or_default())
    }
}

/// Compares two GTK accelerators: same modifiers, same key (any case).
fn same_accel(a: &str, b: &str) -> bool {
    match (split_accel(a), split_accel(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// `<Primary><Alt>Space` → (`[alt, control]`, `space`).
fn split_accel(accel: &str) -> Option<(Vec<&'static str>, String)> {
    let mut mods = Vec::new();
    let mut rest = accel.trim();
    while let Some(after) = rest.strip_prefix('<') {
        let (name, tail) = after.split_once('>')?;
        mods.push(match name.to_ascii_lowercase().as_str() {
            "control" | "ctrl" | "primary" | "ctl" => "control",
            "alt" | "mod1" => "alt",
            "shift" | "shft" => "shift",
            "super" | "mod4" | "meta" | "hyper" => "super",
            _ => "other",
        });
        rest = tail;
    }
    if rest.is_empty() {
        return None;
    }
    mods.sort_unstable();
    mods.dedup();
    Some((mods, rest.to_ascii_lowercase()))
}

/// A GVariant string literal.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', r"\\").replace('\'', r"\'"))
}

fn set(schema: &str, key: &str, value: &str) -> Result<(), String> {
    let output = Command::new("gsettings")
        .args(["set", schema, key, value])
        .output()
        .map_err(|e| format!("gsettings: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "gsettings set {schema} {key}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Runs `gsettings`; `None` when it is missing or fails (unknown schema).
fn gsettings(args: &[&str]) -> Option<String> {
    let output = Command::new("gsettings").args(args).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accelerators_follow_gtk() {
        let a = |s: &str| accelerator(&Hotkey::parse(s).expect("hotkey"));
        assert_eq!(a("Alt+Space"), "<Alt>space");
        assert_eq!(a("Ctrl+Shift+K"), "<Control><Shift>k");
        assert_eq!(a("Super+Enter"), "<Super>Return");
    }

    #[test]
    fn key_repeat_is_read() {
        let schema = "org.gnome.desktop.peripherals.keyboard";
        let listing = format!(
            "{schema} delay uint32 500\n{schema} numlock-state false\n\
             {schema} repeat true\n{schema} repeat-interval uint32 30\n"
        );
        assert_eq!(
            parse_key_repeat(&listing),
            Some(KeyRepeat::On {
                delay: std::time::Duration::from_millis(500),
                interval: std::time::Duration::from_millis(30),
            })
        );
        let off = listing.replace("repeat true", "repeat false");
        assert_eq!(parse_key_repeat(&off), Some(KeyRepeat::Off));
        assert_eq!(parse_key_repeat(""), None);
    }

    #[test]
    fn accelerators_compare_loosely() {
        assert!(same_accel("<Alt>space", "<Alt>Space"));
        assert!(same_accel("<Primary><Shift>k", "<Shift><Control>K"));
        assert!(!same_accel("<Alt>space", "<Super>space"));
        assert!(!same_accel("", "<Alt>space"));
    }

    #[test]
    fn values_are_parsed() {
        assert_eq!(
            parse_value("['<Alt>space', '<Alt>F3']"),
            Value::List(vec!["<Alt>space".into(), "<Alt>F3".into()])
        );
        assert_eq!(parse_value("@as []"), Value::List(vec![]));
        assert_eq!(parse_value("'<Super>l'"), Value::Single("<Super>l".into()));
        assert_eq!(parse_value("'it\\'s'"), Value::Single("it's".into()));
        assert_eq!(quote("it's"), r"'it\'s'");
    }
}
