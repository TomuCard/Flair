# Flair

Launcher clavier façon Spotlight / Raycast / PowerToys Run, en Rust, pour **Windows 10/11** et **Linux** (X11 et Wayland). Un raccourci global (`Alt+Espace`) fait apparaître une barre de recherche ; on tape, on choisit au clavier, `Entrée`.

| Sombre, interface en anglais | Calcul | Clair, interface en français |
|---|---|---|
| ![](docs/screenshots/dark-en-apps.png) | ![](docs/screenshots/dark-en-calc.png) | ![](docs/screenshots/light-fr-apps.png) |

Cette page est une vue d'ensemble. Tout le détail est dans le **[guide complet](docs/GUIDE.md)**.

## Ce que fait Flair

| | On tape | Détails |
|---|---|---|
| **Applications** | `vsc` pour Visual Studio Code ; jusqu'à 10 favoris dans une barre | [Applications](docs/GUIDE.md#applications) |
| **Fichiers** | `facture 2025`, `~/Documents` | [Fichiers](docs/GUIDE.md#fichiers) |
| **Calculs** | `15% de 240`, `5 km to miles`, `100 € en $`, `jours jusqu'à noël`, `heure à Tokyo` | [Calculatrice](docs/GUIDE.md#calculatrice) |
| **Snippets** | Le nom, le mot-clé (`;adr`) ou le tag d'un texte enregistré : `Entrée` le colle | [Snippets](docs/GUIDE.md#snippets) |
| **Macros** | Le nom d'un petit script qui presse des touches, colle, lance des applications | [Macros](docs/GUIDE.md#macros) |
| **Web** | `g rust iced`, `yt lofi`, `? rust` | [Commandes](docs/GUIDE.md#commandes-) |
| **Commandes** | `> thème`, `> config`, `> verrouiller`, `> mise à jour` | [Commandes](docs/GUIDE.md#commandes-) |

- **Français et anglais à la fois** : les deux langues sont comprises en même temps, sans rien régler.
- **Sobre** : affichage en moins de 50 ms, moins de 40 Mo de mémoire et aucun réveil quand la fenêtre est cachée ([mesures](docs/GUIDE.md#sobriété--mesures)).
- **Thèmes** : 3 couleurs suffisent, les autres en sont déduites avec un contraste garanti ([thèmes](docs/GUIDE.md#thèmes)).
- **Un seul fichier `.flair`** pour sauvegarder ou déplacer ses réglages et ses données ([exports](docs/GUIDE.md#exporter-et-importer--fichiers-flair)).
- **Mises à jour signées**, jamais installées sans demande ([mises à jour](docs/GUIDE.md#mises-à-jour)).

## Installer

Télécharger `flair-windows-x86_64.exe` ou `flair-linux-x86_64` depuis la [page des versions](https://github.com/TomuCard/Flair/releases) et le lancer : Flair propose de s'installer, sans droits administrateur, ou de rester portable. Au premier lancement, Windows peut afficher un avertissement SmartScreen : [pourquoi, et que faire](docs/GUIDE.md#installer).

## Premiers pas

| Touche | Effet |
|---|---|
| `Alt+Espace` | Afficher ou cacher Flair |
| `↑` `↓`, `Entrée` | Choisir un résultat, l'ouvrir |
| `Ctrl+Entrée` | Action secondaire (ouvrir le dossier d'un fichier, lancer en administrateur…) |
| `Tab` | Compléter |
| `Échap` | Vider le champ, puis cacher Flair |

`> aide` liste toutes les commandes et `> raccourcis` toutes les touches. Tous les réglages se changent avec `> config` ou dans `config.toml` ([configuration](docs/GUIDE.md#configuration)).

## Compiler

```bash
cargo run -p flair-app -- --show   # lancer
cargo test --workspace             # tester
cargo build --release              # binaire optimisé
```

Il faut Rust stable. Pour Windows, WSL et les tests d'intégration : [compiler et lancer](docs/GUIDE.md#compiler-et-lancer), [développement](docs/GUIDE.md#développement).

## Le dépôt

| Dossier | Contenu |
|---|---|
| `crates/flair-core` | Types, réglages, thèmes, traductions, snippets et macros, sans interface |
| `crates/flair-providers` | Les sources de résultats : applications, fichiers, calculatrice, web… |
| `crates/flair-platform` | Le code propre à Windows et à Linux |
| `crates/flair-app` | Le programme `flair` et son interface (Iced) |
| `lexicon/` | Les mots compris par la calculatrice et les commandes ([format](lexicon/README.md)) |
| `docs/` | Le [guide complet](docs/GUIDE.md) et les [notes de version](docs/releases) |
| `prompts/` | Les cahiers des charges, écrits pour Claude Code |

**Cahiers des charges** : [Flair](prompts/PROMPT.md), [snippets](prompts/PROMPT_SNIPPET.md), [macros](prompts/PROMPT-MACRO.md), [notifications](prompts/PROMPT-NOTIFICATIONS.md), [coffre de mots de passe](prompts/PROMPT-MOTS-DE-PASSE.md) (codé, pas encore dans une version : [essais à faire](prompts/TESTS-MOTS-DE-PASSE.md)).

## Limitations connues

Sous Linux, la fenêtre s'ouvre sur l'écran principal et apparaît dans la barre des tâches. Sous Wayland, les snippets sont copiés au lieu d'être collés, et leurs mots-clés ne sont pas remplacés pendant la frappe. La [liste complète](docs/GUIDE.md#limitations-connues) est dans le guide.

## Licence

MIT ou Apache 2.0, au choix ([`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE)). Polices et icônes : [licences des ressources](docs/GUIDE.md#licences-des-ressources).
