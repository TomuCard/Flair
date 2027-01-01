//! `> coffre`: the state of the password vault and what can be done with it.
//! Never the name of an account: those only appear after `*`. Whatever
//! follows chooses a command (`> coffre verrouiller`); a name typed there
//! searches nothing.

use flair_core::rank::fold_text;
use flair_core::result::{Action, BuiltinIcon};

use super::{Context, Row, fill, info, item, row};

/// What the rows say of the vault.
#[derive(Clone, Default)]
pub struct Vault {
    /// Where it is, to be shown. Never in the id of a row.
    pub file: String,
    pub exists: bool,
    pub open: bool,
    /// Its key derivation is weaker than the one of a new vault.
    pub weak: bool,
    /// Copies that still open with the previous master password.
    pub old_copies: bool,
}

/// A command: the argument typed (`[arguments]`), what it runs, its texts.
struct Command {
    argument: &'static str,
    action: &'static str,
    title: &'static str,
    hint: &'static str,
    /// Why it cannot be used now: said instead.
    refused: Option<&'static str>,
}

/// Every command, those that cannot be used now included.
fn commands(vault: &Vault) -> Vec<Command> {
    let command = |argument, action, title, hint| Command {
        argument,
        action,
        title,
        hint,
        refused: None,
    };
    let missing = (!vault.exists).then_some("vault-state-none");
    let closed = missing.or((!vault.open).then_some("vault-closed"));
    vec![
        command("new", "vault:new", "vault-add", "vault-add-desc"),
        command(
            "generate",
            "vault:generate",
            "vault-cmd-generate",
            "vault-cmd-generate-desc",
        ),
        Command {
            refused: closed,
            ..command(
                "lock",
                "vault:lock",
                "cmd-vault_lock",
                "cmd-vault_lock-desc",
            )
        },
        Command {
            refused: missing,
            ..command(
                "master",
                "vault:master",
                "vault-cmd-master",
                "vault-cmd-master-desc",
            )
        },
        Command {
            refused: closed.or((!vault.weak).then_some("vault-not-weak")),
            ..command(
                "strengthen",
                "vault:strengthen",
                "vault-cmd-strengthen",
                "vault-cmd-strengthen-desc",
            )
        },
        command(
            "open",
            "vault:open",
            "vault-choose-file",
            "vault-choose-file-desc",
        ),
        Command {
            refused: missing,
            ..command(
                "folder",
                "vault:folder",
                "vault-cmd-folder",
                "vault-cmd-folder-desc",
            )
        },
    ]
}

/// `> coffre` and what follows.
pub fn rows(rest: &str, cx: &Context<'_>) -> Vec<Row> {
    let Some(vault) = cx.vault else {
        return Vec::new();
    };
    let typed = cx.typed("vault").unwrap_or_default();
    let shown = |c: &Command| Row {
        item: row(c.action, cx.t(c.title), Some(cx.t(c.hint)), icon(c)),
        completion: cx
            .words
            .argument_shown(c.argument)
            .map(|word| format!("{typed} {word}")),
    };
    let commands = commands(vault);
    let rest = rest.trim();
    if let Some((id, after)) = cx.words.argument(rest)
        && after.is_empty()
    {
        let id = if id == "add" { "new" } else { id };
        if let Some(command) = commands.iter().find(|c| c.argument == id) {
            return vec![match command.refused {
                Some(why) => Row {
                    item: info(cx.t(why), None),
                    completion: None,
                },
                None => shown(command),
            }];
        }
    }
    let usable = || commands.iter().filter(|c| c.refused.is_none());
    if !rest.is_empty() {
        let start = fold_text(rest);
        let found: Vec<Row> = usable()
            .filter(|c| {
                cx.words
                    .argument_shown(c.argument)
                    .is_some_and(|word| fold_text(word).starts_with(&start))
            })
            .map(shown)
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    let mut out = vec![Row {
        item: state(vault, cx),
        completion: None,
    }];
    if vault.old_copies {
        out.push(Row {
            item: delete_copies(cx),
            completion: None,
        });
    }
    out.extend(usable().map(shown));
    if let Some(help) = cx.typed("help") {
        let guide = format!("{help} {}", cx.words.shown("vault").unwrap_or_default());
        out.push(Row {
            item: item(
                "vault:guide".into(),
                cx.t("vault-cmd-guide"),
                Some(cx.t("vault-cmd-guide-desc")),
                BuiltinIcon::Command,
                Some(fill(&guide)),
            ),
            completion: Some(guide),
        });
    }
    out
}

fn icon(command: &Command) -> BuiltinIcon {
    match command.argument {
        "folder" => BuiltinIcon::Folder,
        _ => BuiltinIcon::Key,
    }
}

/// Open or closed, and where. `Enter` opens it.
fn state(vault: &Vault, cx: &Context<'_>) -> flair_core::ResultItem {
    let (title, hint, action) = if vault.open {
        ("vault-state-open", vault.file.clone(), None)
    } else if vault.exists {
        let hint = cx.ta("vault-state-closed-desc", &[("path", &vault.file)]);
        ("vault-closed", hint, Some("vault:unlock"))
    } else {
        let hint = cx.t("vault-state-none-desc");
        ("vault-state-none", hint, Some("vault:create"))
    };
    item(
        "vault:state".into(),
        cx.t(title),
        Some(hint),
        BuiltinIcon::Key,
        action.map(|command| Action::Internal {
            command: command.into(),
        }),
    )
}

/// The row that removes the backup copies, after a second `Enter`.
pub fn delete_copies(cx: &Context<'_>) -> flair_core::ResultItem {
    row(
        DELETE_COPIES,
        cx.t("vault-copies-delete"),
        Some(cx.t("vault-copies-delete-desc")),
        BuiltinIcon::Trash,
    )
}

pub const DELETE_COPIES: &str = "vault:delete-copies";

/// The guide (`> aide coffre`): how to use it, then what it protects from
/// and what it does not.
const GUIDE: &[&str] = &[
    "search",
    "stolen",
    "changed",
    "clipboard",
    "typing",
    "phishing",
    "session",
    "malware",
    "sleep",
    "forgotten",
    "quantum",
    "format",
];

pub fn guide(cx: &Context<'_>) -> Vec<Row> {
    let seconds = cx.config.vault.clipboard_clear.to_string();
    GUIDE
        .iter()
        .map(|id| Row {
            item: item(
                format!("vault:guide:{id}"),
                cx.t(&format!("vault-guide-{id}")),
                Some(cx.ta(&format!("vault-guide-{id}-desc"), &[("seconds", &seconds)])),
                BuiltinIcon::Key,
                None,
            ),
            completion: None,
        })
        .collect()
}

/// `> aide coffre`, in the active languages.
pub fn is_guide(rest: &str, cx: &Context<'_>) -> bool {
    cx.words
        .parse(rest)
        .is_some_and(|(id, after)| id == "vault" && after.is_empty())
}

#[cfg(test)]
mod tests {
    use flair_core::i18n::Lang;

    use super::super::tests::with;
    use super::super::{Context, Row, rows};
    use super::*;

    fn in_state<R>(vault: &Vault, ui: Lang, f: impl FnOnce(&Context<'_>) -> R) -> R {
        with(&["fr", "en"], ui, |cx| {
            f(&Context {
                vault: Some(vault),
                ..*cx
            })
        })
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter()
            .map(|r| r.item.id.trim_start_matches("cmd:"))
            .collect()
    }

    fn closed() -> Vault {
        Vault {
            file: "/ici/flair.kdbx".into(),
            exists: true,
            ..Vault::default()
        }
    }

    #[test]
    fn every_word_gives_its_command_in_both_languages() {
        let open = Vault {
            open: true,
            weak: true,
            ..closed()
        };
        for (text, id) in [
            ("coffre nouveau", "vault:new"),
            ("vault new", "vault:new"),
            ("coffre ajouter", "vault:new"),
            ("coffre générer", "vault:generate"),
            ("vault generate", "vault:generate"),
            ("mdp générer", "vault:generate"),
            ("coffre verrouiller", "vault:lock"),
            ("vault lock", "vault:lock"),
            ("coffre mot de passe", "vault:master"),
            ("vault password", "vault:master"),
            ("coffre renforcer", "vault:strengthen"),
            ("vault strengthen", "vault:strengthen"),
            ("coffre ouvrir", "vault:open"),
            ("vault open", "vault:open"),
            ("coffre dossier", "vault:folder"),
            ("vault folder", "vault:folder"),
            ("verrouiller coffre", "vault_lock"),
            ("lock vault", "vault_lock"),
        ] {
            in_state(&open, Lang::Fr, |cx| {
                assert_eq!(ids(&rows(text, cx))[0], id, "{text}");
            });
        }
        // The session stays what `> verrouiller` locks.
        for (state, expected) in [(&open, &["lock", "vault_lock"][..]), (&closed(), &["lock"])] {
            in_state(state, Lang::Fr, |cx| {
                assert_eq!(ids(&rows("verrouiller", cx)), expected);
                assert_eq!(ids(&rows("verrouiller coffre", cx)), ["vault_lock"]);
            });
        }
    }

    #[test]
    fn what_cannot_be_done_now_is_said() {
        let none = Vault::default();
        in_state(&none, Lang::Fr, |cx| {
            for text in [
                "coffre verrouiller",
                "coffre dossier",
                "coffre mot de passe",
            ] {
                let rows = rows(text, cx);
                assert_eq!(rows[0].item.title, cx.t("vault-state-none"), "{text}");
                assert!(rows[0].item.actions.is_empty(), "{text}");
            }
            let all = rows("coffre", cx);
            assert_eq!(
                ids(&all),
                [
                    "vault:state",
                    "vault:new",
                    "vault:generate",
                    "vault:open",
                    "vault:guide"
                ]
            );
        });
        in_state(&closed(), Lang::Fr, |cx| {
            let lock = rows("coffre verrouiller", cx);
            assert_eq!(lock[0].item.title, cx.t("vault-closed"));
            assert!(ids(&rows("coffre", cx)).contains(&"vault:master"));
        });
    }

    #[test]
    fn the_start_of_a_word_completes_it() {
        in_state(&closed(), Lang::Fr, |cx| {
            let found = rows("coffre gé", cx);
            assert_eq!(ids(&found), ["vault:generate"]);
            assert_eq!(found[0].completion.as_deref(), Some("> coffre générer"));
        });
    }

    #[test]
    fn a_name_typed_there_searches_nothing() {
        in_state(&closed(), Lang::Fr, |cx| {
            assert_eq!(ids(&rows("coffre google", cx))[0], "vault:state");
        });
    }

    #[test]
    fn the_path_is_shown_but_never_in_an_id() {
        for open in [false, true] {
            let vault = Vault { open, ..closed() };
            in_state(&vault, Lang::En, |cx| {
                let all = rows("vault", cx);
                let state = &all[0].item;
                assert!(
                    state
                        .subtitle
                        .as_deref()
                        .is_some_and(|s| s.contains("/ici"))
                );
                assert!(all.iter().all(|r| !r.item.id.contains("/ici")));
            });
        }
    }

    #[test]
    fn the_guide_tells_the_limits_in_both_languages() {
        for (text, ui) in [("aide coffre", Lang::Fr), ("help vault", Lang::En)] {
            in_state(&closed(), ui, |cx| {
                let guide = rows(text, cx);
                assert_eq!(guide.len(), GUIDE.len());
                for row in &guide {
                    let hint = row.item.subtitle.as_deref().expect("subtitle");
                    assert!(!row.item.title.starts_with("vault-guide"), "{text}");
                    assert!(!hint.starts_with("vault-guide"), "{text}");
                }
            });
        }
    }
}
