//! Benchmarks of the hot paths: one keystroke must answer within 16 ms for
//! apps and calculations, 50 ms for files (spec, section 3); 2 ms for 5 000
//! snippets (`PROMPT_SNIPPET.md`, section 3.1), for 2 000 macros
//! (`PROMPT-MACRO.md`, section 5.5) and for 2 000 accounts of the vault
//! (`PROMPT-MOTS-DE-PASSE.md`, section 3).
//!
//! `cargo bench -p flair-providers`

// Benchmark setup: panicking on a broken fixture is fine.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use flair_core::CancellationToken;
use flair_core::rank::{Prepared, Ranker};
use flair_providers::calc::{Calculator, Settings};
use flair_providers::files::index::{Builder, NO_PARENT, Needle, search, to_bytes, view};

fn calculator(c: &mut Criterion) {
    let calc = Calculator::new(&Settings::default(), &[]);
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("calculator");
    for input in [
        "15% de 240",
        "5 km en miles",
        "1 Gio en Mo",
        "5h36 + 65min",
        "26/11/2026 + 45 jours",
        "heure à Tokyo en Paris",
        "sin(pi/6) + sqrt(2)",
        "firefox",
    ] {
        group.bench_function(input, |b| {
            b.iter(|| calc.calculate(black_box(input), &cancel))
        });
    }
    group.finish();
}

/// One million entries, half of the names accented, in 100 000 folders.
fn million() -> rkyv::util::AlignedVec {
    let mut b = Builder::default();
    let root = b.push(NO_PARENT, "/home/me", true).unwrap();
    let mut dirs = vec![root];
    for i in 0..1_000_000u32 {
        let parent = dirs[(i as usize * 7919) % dirs.len()];
        let dir = i % 10 == 0;
        let name = match (dir, i % 2) {
            (true, _) => format!("Dossier {i}"),
            (false, 0) => format!("document_{i}_rapport été.pdf"),
            (false, _) => format!("document_{i}_rapport.pdf"),
        };
        let id = b.push(parent, &name, dir).unwrap();
        if dir {
            dirs.push(id);
        }
    }
    to_bytes(&b.finish(String::new())).unwrap()
}

fn files(c: &mut Criterion) {
    let bytes = million();
    let index = view(&bytes).unwrap();
    let mut group = c.benchmark_group("files_1m");
    group.sample_size(20);
    for query in ["rapport", "document_99999", "ete", "zzz"] {
        let needle = Needle::new(query);
        group.bench_function(query, |b| {
            b.iter(|| search(index, black_box(&needle), 64, &|| false))
        });
    }
    group.finish();
}

fn apps(c: &mut Criterion) {
    let names: Vec<String> = (0..500)
        .map(|i| format!("Application {i} Studio Code Manager"))
        .collect();
    c.bench_function("apps_500_rank", |b| {
        b.iter(|| {
            let prepared = Prepared::new(black_box("vsc"));
            let mut ranker = Ranker::new();
            names
                .iter()
                .filter_map(|n| ranker.match_text(&prepared, n))
                .count()
        });
    });
}

fn snippets(c: &mut Criterion) {
    use flair_core::Provider;
    use flair_core::Query;
    use flair_core::frecency::Frecency;
    use flair_core::snippets::Snippet;
    use flair_core::snippets::store::SnippetStore;
    use flair_providers::snippets::{Snippets, SnippetsProvider};
    use std::sync::{Arc, Mutex};

    let snippets: Vec<Snippet> = (0..5000)
        .map(|i| Snippet {
            keyword: Some(format!(";s{i}x")),
            tags: vec![["travail", "perso", "mail"][i % 3].to_owned()],
            ..Snippet::new(
                &format!("Modèle de réponse {i}"),
                &format!(
                    "Bonjour {{argument name=\"prénom\"}},\n\nMerci pour votre message du {{date}}. \
                     Voici le **compte rendu** numéro {i}, avec les points abordés en réunion.\n\
                     Cordialement,\nJeanne Martin"
                ),
            )
        })
        .collect();
    let provider = SnippetsProvider::new(
        Snippets::new(SnippetStore::in_memory(snippets)),
        Arc::new(Mutex::new(Frecency::in_memory())),
        flair_core::result::SnippetMode::Paste,
        Arc::default(),
    );
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("snippets_5000");
    for input in ["adr", "réponse 42", ";s42x", "#mail compte", "zzz"] {
        let query = Query::parse(input);
        group.bench_function(input, |b| {
            b.iter(|| provider.query(black_box(&query), &cancel))
        });
    }
    group.finish();
}

fn macros(c: &mut Criterion) {
    use flair_core::Provider;
    use flair_core::Query;
    use flair_core::frecency::Frecency;
    use flair_core::macros::Macro;
    use flair_core::macros::store::MacroStore;
    use flair_providers::macros::{Macros, MacrosProvider, Texts};
    use std::sync::{Arc, Mutex};

    let macros: Vec<Macro> = (0..2000)
        .map(|i| Macro {
            keyword: Some(format!("!m{i}")),
            tags: vec![["travail", "perso", "mail"][i % 3].to_owned()],
            ..Macro::new(
                &format!("Nouveau ticket {i}"),
                &format!(
                    "// Ouvre le ticket {i} d'un client\nlet client = arg(\"client\");\n\
                     launch(\"Firefox\");\nkey(\"ctrl+t\");\n\
                     paste(`suivi.exemple.fr/new?client=${{url_encode(client)}}`);\n\
                     key(\"enter\");\nwait(1500);\nfor i in 0..3 {{ key(\"tab\"); }}"
                ),
            )
        })
        .collect();
    let shared = Macros::new(MacroStore::in_memory(macros));
    let provider = MacrosProvider::new(
        Arc::clone(&shared),
        flair_providers::snippets::SharedSnippets::default(),
        Arc::new(Mutex::new(Frecency::in_memory())),
        None,
        Texts::default(),
    );
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("macros_2000");
    for input in ["tic", "ticket 42", "!m42", "#mail client", "zzz"] {
        let query = Query::parse(input);
        group.bench_function(input, |b| {
            b.iter(|| provider.query(black_box(&query), &cancel))
        });
    }
    // The first query after a change checks every script.
    let query = Query::parse("tic");
    let id = shared.store().unwrap().items()[0].id.clone();
    group.sample_size(20);
    group.bench_function("after a change", |b| {
        b.iter(|| {
            shared.store().unwrap().toggle_pin(&id);
            provider.query(black_box(&query), &cancel)
        })
    });
    group.finish();
}

fn vault(c: &mut Criterion) {
    use flair_core::Query;
    use flair_core::i18n::{I18n, Lang};
    use flair_core::provider::Provider;
    use flair_providers::vault::{Texts, Vault, VaultProvider};
    use flair_vault::{Draft, Session};

    let dir = std::env::temp_dir().join(format!("flair-bench-vault-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bench.kdbx");
    let session = Session::create_for_tests(&path, &"correct horse battery".into()).unwrap();
    let drafts = (0..2000)
        .map(|i| Draft {
            name: format!("Compte numéro {i} de démonstration"),
            user: format!("jeanne.martin{i}@exemple.fr"),
            url: format!("https://connexion.site{i}.exemple.fr/compte"),
            password: "correct horse battery".into(),
            ..Draft::default()
        })
        .collect();
    session.add_for_tests(drafts).unwrap();
    let vault = Vault::new(path);
    vault.open(session);
    let provider = VaultProvider::new(vault, Texts::new(&I18n::new(Lang::Fr)), false);
    let cancel = CancellationToken::new();
    let mut group = c.benchmark_group("vault_2000");
    for input in ["*", "* compte", "* site42", "* jeanne démo", "* zzz"] {
        let query = Query::parse(input);
        group.bench_function(input, |b| {
            b.iter(|| provider.query(black_box(&query), &cancel))
        });
    }
    group.finish();
    std::fs::remove_dir_all(&dir).unwrap();
}

criterion_group!(benches, calculator, files, apps, snippets, macros, vault);
criterion_main!(benches);
