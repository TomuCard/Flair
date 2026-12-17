//! The README settings table is generated from the registry. This test fails
//! when it is out of date; run `UPDATE_README=1 cargo test -p flair-core --test readme`
//! to regenerate it.

use flair_core::i18n::Lang;
use flair_core::settings::generate::settings_markdown;

const START: &str = "<!-- settings:start -->";
const END: &str = "<!-- settings:end -->";

#[test]
fn readme_settings_table_is_up_to_date() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    // Line endings may be CRLF on a Windows checkout: compare text only.
    let readme = std::fs::read_to_string(&path)
        .expect("README.md is readable")
        .replace("\r\n", "\n");
    let (Some(start), Some(end)) = (readme.find(START), readme.find(END)) else {
        panic!("README.md must contain {START} and {END}");
    };
    let expected = format!("{START}\n{}{END}", settings_markdown(Lang::Fr));
    let current = &readme[start..end + END.len()];
    if current == expected {
        return;
    }
    if std::env::var_os("UPDATE_README").is_some() {
        let updated = format!(
            "{}{expected}{}",
            &readme[..start],
            &readme[end + END.len()..]
        );
        std::fs::write(&path, updated).expect("README.md is writable");
    } else {
        panic!(
            "README settings table is out of date: run UPDATE_README=1 cargo test -p flair-core --test readme"
        );
    }
}

const PLACEHOLDERS_START: &str = "<!-- placeholders:start -->";
const PLACEHOLDERS_END: &str = "<!-- placeholders:end -->";

/// The placeholders table, generated from the catalog.
#[test]
fn readme_placeholders_table_is_up_to_date() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    let readme = std::fs::read_to_string(&path)
        .expect("README.md is readable")
        .replace("\r\n", "\n");
    let (Some(start), Some(end)) = (
        readme.find(PLACEHOLDERS_START),
        readme.find(PLACEHOLDERS_END),
    ) else {
        panic!("README.md must contain {PLACEHOLDERS_START} and {PLACEHOLDERS_END}");
    };
    let i18n = flair_core::i18n::I18n::new(Lang::Fr);
    let expected = format!(
        "{PLACEHOLDERS_START}\n{}{PLACEHOLDERS_END}",
        flair_core::snippets::catalog::markdown(&i18n)
    );
    let current = &readme[start..end + PLACEHOLDERS_END.len()];
    if current == expected {
        return;
    }
    if std::env::var_os("UPDATE_README").is_some() {
        let updated = format!(
            "{}{expected}{}",
            &readme[..start],
            &readme[end + PLACEHOLDERS_END.len()..]
        );
        std::fs::write(&path, updated).expect("README.md is writable");
    } else {
        panic!(
            "README placeholders table is out of date: run UPDATE_README=1 cargo test -p flair-core --test readme"
        );
    }
}

const FUNCTIONS_START: &str = "<!-- macro-functions:start -->";
const FUNCTIONS_END: &str = "<!-- macro-functions:end -->";

/// The table of the macro functions, generated from their catalog.
#[test]
fn readme_macro_functions_table_is_up_to_date() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    let readme = std::fs::read_to_string(&path)
        .expect("README.md is readable")
        .replace("\r\n", "\n");
    let (Some(start), Some(end)) = (readme.find(FUNCTIONS_START), readme.find(FUNCTIONS_END))
    else {
        panic!("README.md must contain {FUNCTIONS_START} and {FUNCTIONS_END}");
    };
    let i18n = flair_core::i18n::I18n::new(Lang::Fr);
    let expected = format!(
        "{FUNCTIONS_START}\n{}{FUNCTIONS_END}",
        flair_core::macros::catalog::markdown(&i18n)
    );
    if readme[start..end + FUNCTIONS_END.len()] == expected {
        return;
    }
    if std::env::var_os("UPDATE_README").is_some() {
        let updated = format!(
            "{}{expected}{}",
            &readme[..start],
            &readme[end + FUNCTIONS_END.len()..]
        );
        std::fs::write(&path, updated).expect("README.md is writable");
    } else {
        panic!(
            "README macro functions table is out of date: run UPDATE_README=1 cargo test -p flair-core --test readme"
        );
    }
}
