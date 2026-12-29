# Flair — Macros (petits scripts rejouables), cahier des charges pour Claude Code

## Rôle

Tu es le développeur Rust senior qui a construit **Flair** (voir [`PROMPT.md`](PROMPT.md), [`PROMPT_SNIPPET.md`](PROMPT_SNIPPET.md) et [`README.md`](../README.md)). Flair est en version 1.2.0 : les snippets sont faits (données, éditeur, placeholders, collage, expansion). Tu ajoutes maintenant une nouvelle source : les **macros**. Une macro est un **petit script** qu'on écrit une fois dans Flair, avec des combinaisons de touches, des attentes, des lancements d'applications, du texte, des **conditions** et des **boucles**. On la retrouve ensuite dans la barre de Flair comme un snippet, et `Entrée` la **joue**.

```rhai
// Ouvre un nouveau ticket pour un client
let client = arg("client");
launch("Firefox");
key("ctrl+t");
paste(`suivi.exemple.fr/new?client=${url_encode(client)}`);
key("enter");
wait(1500);
for i in 0..3 {
    key("tab");
}
```

**Toutes les règles de `PROMPT.md` et de `PROMPT_SNIPPET.md` restent valables** et priment en cas de doute : sobriété (aucun réveil au repos), 3 couleurs et jetons dérivés, dimensions dans `design.rs`, aucun texte d'interface en dur (Fluent, FR et EN), mots des commandes dans les fichiers de langue, registre unique des réglages, `.flair`, vie privée des logs, qualité du code. Ce document ne liste que ce qui est **nouveau** ou **différent**. Quand il s'écarte d'une règle, il le dit et explique pourquoi.

**Le langage des macros n'est pas traduit** : mots-clés, fonctions et noms de touches sont en anglais, comme du code (`key("ctrl+t")`, jamais `touche("ctrl+t")` ni `"maj"`). Tout le reste de l'interface (éditeur, messages d'erreur, guide, descriptions des fonctions) reste en français et en anglais, comme partout dans Flair.

**Prérequis : les notifications** ([`PROMPT-NOTIFICATIONS.md`](PROMPT-NOTIFICATIONS.md)) sont faites avant les macros. Tous les messages d'une macro qui arrivent pendant que Flair est caché passent par `Flair::notify` : une notification tout de suite, et la ligne au prochain affichage si elle n'a pas été lue.

Les macros **réutilisent** le plus possible ce que les snippets ont apporté : stockage JSON tolérant, provider, liste `> …`, cadre de l'éditeur (en-tête, pied, nom et icône, mot-clé, tags, brouillon, double `Échap`, annulation), placeholders et écran des arguments, collage (`flair-platform/src/paste/`), observation du clavier (`flair-platform/src/expansion/`). Quand un morceau doit servir aux deux, **factorise-le** plutôt que de le copier, sans changer le comportement des snippets (leurs tests doivent passer sans modification).

Avant d'écrire du code, **lis le code existant** concerné, au minimum : `flair-core/src/{result,provider,archive}.rs`, `flair-core/src/snippets/{mod,store,placeholder,editing}.rs`, `flair-core/src/settings/{hotkey,registry,config}.rs`, `flair-providers/src/{apps.rs,snippets/mod.rs,snippets/expand.rs,calc/mod.rs}`, `flair-platform/src/{paste/,expansion/,apps/,clipboard.rs,window.rs,open.rs}`, `flair-core/src/notice.rs`, `flair-app/src/ui/{mod,screens,view,notices,snippet_paste,snippet_args,key_guard}.rs`, `flair-app/src/ui/editor/`, `flair-app/src/commands/{mod,snippets,shortcuts,help}.rs`, `flair-app/src/{design,sources,stats}.rs`.

---

## 1. Le produit

Une **macro** a :
- un **nom** (obligatoire, unique parmi les macros), par exemple « Nouveau ticket » ;
- un **script** (section 2), 65 535 caractères au plus (comme le texte d'un snippet) ;
- une **icône** (même jeu que les snippets, `zap` par défaut) ;
- un **mot-clé** facultatif (`!ticket`), unique parmi les macros **et** les snippets : tapé exactement dans Flair, il met la macro en premier ;
- des **tags** facultatifs, partagés avec les snippets (`#travail` filtre les deux) ;
- un **raccourci global** facultatif (`Ctrl+Alt+T`) qui la joue de n'importe où, sans ouvrir Flair (section 6.8).

### Parcours

1. **Créer** : `> macro nouvelle` / `> macro new` (ou la ligne « Créer une macro » en tête de `> macros`) ouvre l'**éditeur** (section 4) : un éditeur de code, avec le nom, l'icône, le mot-clé, le raccourci et les tags au-dessus. `Ctrl+Entrée` enregistre, `Ctrl+Maj+Entrée` essaie sans enregistrer.
2. **Retrouver** : on tape le nom, le mot-clé ou un tag dans la barre de Flair, sans préfixe ; les macros sont mélangées aux autres résultats. `> macros` les liste toutes.
3. **Jouer** : `Entrée` cache Flair, rend le focus à la fenêtre utilisée juste avant Flair et exécute le script. Si le script demande des arguments (`arg("client")`), Flair demande d'abord leurs valeurs, avec l'écran des arguments des snippets (section 5.4). Son raccourci global, s'il en a un, la joue directement dans la fenêtre active.
4. **Arrêter** : `Échap` (touche réglable avec `macros.stop_key`) ou le raccourci global de Flair arrête la macro en cours (section 6.5).

### Actions sur une macro de la liste

| Touche | Action |
|---|---|
| `Entrée` | **Jouer** |
| `Ctrl+Entrée`, `Ctrl+E` | Modifier (ouvre l'éditeur) |
| `Ctrl+D` | Dupliquer (« Nom (copie) », sans mot-clé) |
| `Ctrl+Suppr` | Supprimer, avec un **second `Ctrl+Suppr`** pour confirmer. `> annuler` / `> undo` juste après la restaure |
| `Ctrl+F` | Épingler / désépingler en tête de `> macros` |

La ligne sélectionnée affiche `↵ Jouer` (`↵ Run`). Une macro dont le script ne compile pas affiche « Erreur ligne 4 » en sous-titre, et `Entrée` ouvre l'éditeur sur l'erreur au lieu de la jouer.

Ajoute ces touches à un groupe « Macros » de `> raccourcis` / `> shortcuts`.

---

## 2. Le langage : Rhai

### 2.1 Pourquoi Rhai

On n'écrit **pas** de langage maison. Les macros sont écrites en **[Rhai](https://rhai.rs)** (crate `rhai`, 1.27.0 au 16/12/2026 : vérifie la dernière sur crates.io), un langage de script embarqué pour Rust :
- syntaxe proche de Rust et JavaScript : `let`, `const`, `if` / `else`, `while`, `loop`, `for x in 0..3`, `for x in tableau`, `break`, `continue`, `fn`, `return`, `switch`, `try` / `catch`, `throw`, chaînes interpolées `` `Bonjour ${nom}` ``, tableaux, maps ;
- licence **MIT OU Apache-2.0**, comme Flair ; peu de dépendances ;
- conçu pour exécuter des scripts non fiables : pas d'accès aux fichiers, au réseau ni aux processus sauf ce que l'application expose ; limites de profondeur, de taille des chaînes et des tableaux ; **arrêt possible à tout moment** depuis l'application (`Engine::on_progress`) ;
- « ne panique jamais » (une panique est un bogue de Rhai) ;
- un AST qu'on peut parcourir (fonctionnalité `internals`, `AST::walk`) pour les vérifications de l'éditeur (section 3).

Si une contrainte de cette spec se révèle impossible avec Rhai, **arrête-toi et explique-le** avant de partir sur autre chose.

### 2.2 Configuration du moteur

- Fonctionnalités : `sync` (le moteur va sur le thread de la macro), `no_module` (pas d'`import`, donc aucune lecture de fichier), `internals` (parcours de l'AST). Pas de `debugging`, pas de `serde` si tu n'en as pas besoin. **Mesure** le poids ajouté au binaire et note-le dans le README.
- `Engine::new_raw()` puis seulement les paquets utiles (cœur, logique, arithmétique, chaînes, tableaux, maps, itérateurs, maths de base) et l'API de Flair (section 2.3). `eval` désactivé (`disable_symbol`).
- `print` et `debug` ne vont **jamais** dans la sortie standard ni dans les logs : ils alimentent seulement la console d'un essai depuis l'éditeur (section 4.4), et sont ignorés sinon.
- Limites : 32 niveaux d'appels, chaînes de 1 Mo, tableaux de 100 000 éléments, maps de 10 000 entrées.
- **Boucle sans fin** : `on_progress` compte les opérations depuis la dernière **action** (touche, texte, attente, lancement, ouverture). Au-delà de 50 millions (de l'ordre de quelques secondes de calcul pur, à ajuster en mesurant), la macro s'arrête : « Arrêtée ligne 7 : boucle sans fin ? ». Une boucle qui fait des actions peut tourner aussi longtemps qu'on veut : `Échap` l'arrête.
- Le moteur est créé au début d'une exécution (ou d'une vérification dans l'éditeur) et **libéré à la fin** : rien ne reste en mémoire quand Flair est caché.

### 2.3 L'API de Flair

Toutes les fonctions sont décrites **une seule fois** dans un catalogue (nom, paramètres, description FR/EN, exemple), comme les placeholders des snippets. En sont générés : la complétion de l'éditeur, le surligneur, le guide et la section du README. Un test vérifie que chaque fonction a une description et un exemple dans les deux langues.

**Actions**

| Fonction | Effet | Exemple |
|---|---|---|
| `key(combo)`, `key(combo, n)` | Appuie sur une combinaison, `n` fois (1 à 100) | `key("ctrl+shift+t")`, `key("tab", 3)` |
| `paste(text)` | Colle un texte brut (presse-papier + `Ctrl+V`) | `` paste(`Bonjour ${nom},`) `` |
| `paste_snippet(name)` | Colle un snippet existant, **mise en forme comprise**, placeholders évalués | `paste_snippet("Signature")` |
| `type_text(text)` | Tape le texte caractère par caractère (là où coller est refusé) | `type_text("Pâte à crêpes — 3 €")` |
| `wait(ms)` | Attend (10 ms à 5 min) | `wait(1500)` |
| `launch(app)`, `launch(app, s)` | Lance une application installée (par son nom, ou son identifiant Flair) et attend que sa fenêtre ait le focus, au plus `s` secondes (`macros.launch_timeout` par défaut ; 0 = ne pas attendre). **Erreur** si l'application est introuvable ou si sa fenêtre n'arrive pas : la macro s'arrête, sauf dans un `try` | `launch("Firefox")` |
| `open(target)` | Ouvre une adresse (`http`, `https`, `mailto`), un fichier ou un dossier avec l'application par défaut ; attend que la fenêtre active change, au plus `macros.launch_timeout`, puis continue dans tous les cas | `open("~/Documents/devis.ods")` |
| `focus(app)` → `bool` | Met au premier plan une fenêtre déjà ouverte de l'application ; `false` s'il n'y en a pas | `if !focus("Spotify") { launch("Spotify"); }` |
| `wait_window(app, s)` → `bool` | Attend au plus `s` secondes que la fenêtre active soit à l'application | `if !wait_window("Teams", 5) { stop("Teams absent"); }` |
| `set_clipboard(text)` | Met un texte dans le presse-papier (sans coller) | `set_clipboard(uuid())` |
| `stop()`, `stop(message)` | Termine la macro ; avec un message, Flair le notifie (section 6.7) | `stop("Rien à coller")` |

**Informations** (pour les conditions)

| Fonction | Valeur | Exemple |
|---|---|---|
| `active_app()` | Nom de l'application de la fenêtre active (nom affiché par Flair s'il la connaît, sinon nom du processus ou `WM_CLASS`) ; `""` si inconnue | `if active_app() == "Visual Studio Code" { … }` |
| `active_title()` | Titre de la fenêtre active | `active_title().contains("Gmail")` |
| `clipboard()` | Texte du presse-papier **à cet instant** ; `""` s'il n'y a pas de texte | `for line in clipboard().split("\n") { … }` |
| `os()` | `"windows"` ou `"linux"` | `if os() == "windows" { key("super+e"); }` |
| `can_send_keys()` | `false` quand Flair ne peut pas envoyer de touches (Wayland sans autorisation, section 6.9) | |
| `date(format)`, `date(format, offset)` | Date et heure, **mêmes formats et décalages** que le placeholder `{date}` des snippets | `date("yyyy-MM-dd", "+1d")` |
| `hour()`, `minute()`, `weekday()` | Entiers ; `weekday()` : 1 = lundi … 7 = dimanche | `if hour() < 18 { … }` |
| `uuid()` | UUID v4 | |
| `calc(expression)` | Résultat principal de la calculatrice de Flair, tel qu'il s'affiche ; `""` si pas de résultat | `calc("15% de 240")` → `"36"` |
| `snippet(name)` | Texte brut d'un snippet, placeholders évalués | `snippet("Adresse pro")` |
| `expand(text)` | Évalue les placeholders de snippet d'un texte | `expand("{date format=\"d MMMM\"}")` |
| `url_encode(text)` | Encodé pour une URL (comme `percent-encode`) | |
| `arg(name)`, `arg(name, default)`, `arg(name, options)` | Valeur d'un **argument** demandé avant de jouer (section 5.4) | `arg("ton", ["poli", "neutre"])` |

Le reste vient de Rhai : opérations sur les chaînes (`contains`, `starts_with`, `split`, `replace`, `to_upper`, `len`…), tableaux, maps, nombres. Attention, certaines méthodes de Rhai modifient la variable **sur place** et ne renvoient rien (`trim`, `make_upper`, `make_lower`, `pad`…), d'autres renvoient une nouvelle valeur (`to_upper`, `to_lower`, `sub_string`) : le guide et les exemples doivent le montrer correctement (`line.trim();` sur une ligne à part, mais `paste(texte.to_upper())`).

### 2.4 Noms de touches

`key("…")` prend une combinaison en anglais, casse ignorée, éléments séparés par `+` : des modificateurs (`ctrl`, `alt`, `shift`, `super` ou son alias `win`) et **au plus une** touche. Une touche seule (`"tab"`, `"enter"`, `"f5"`) ou un modificateur seul (`"super"` : ouvre le menu Démarrer) sont permis, contrairement au raccourci global.

- Touches : `a`–`z`, `0`–`9`, `f1`–`f24`, `enter`, `tab`, `escape` (`esc`), `space`, `backspace`, `delete` (`del`), `insert`, `home`, `end`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `menu`, `printscreen`, la ponctuation par son caractère (`, ; . / - = [ ] ' \` et l'accent grave), et les touches multimédia `volume_up`, `volume_down`, `volume_mute`, `media_play_pause`, `media_next`, `media_previous`, `media_stop`. Pas de pavé numérique, de `capslock` ni d'`altgr` : pour écrire un caractère, `paste` et `type_text` sont faits pour ça.
- **Touches logiques** : `"ctrl+z"` est la touche où le Z est imprimé, en AZERTY comme en QWERTY (section 6.2).
- **Interdites** : `ctrl+alt+delete` et `super+l` (Windows ne laisse aucune application les simuler), et le **raccourci global de Flair** (il arrêterait la macro).
- L'analyse est dans `flair-core/src/macros/keys.rs` (`KeyCombo`, testée). Réutilise la table des touches de `settings::hotkey` si c'est possible sans changer ce que le raccourci global accepte ; sinon garde une table à part.

### 2.5 Exemples (à mettre dans le guide et dans les tests)

```rhai
// Colle chaque ligne du presse-papier dans un champ, puis passe au suivant
for line in clipboard().split("\n") {
    line.trim();
    if line == "" { continue; }
    paste(line);
    key("tab");
}
```

```rhai
// Lecture / pause de Spotify, lancé s'il n'est pas ouvert
if !focus("Spotify") {
    launch("Spotify");
    wait(2000);
}
key("media_play_pause");
```

```rhai
// Salutation selon l'heure, puis la signature
let salut = if hour() < 18 { "Bonjour" } else { "Bonsoir" };
paste(`${salut} ${arg("prénom")},`);
key("enter", 2);
paste_snippet("Signature");
```

```rhai
// Copie la sélection et la colle en majuscules dans un nouvel onglet
key("ctrl+c");
wait(100);
let texte = clipboard();
if texte == "" { stop("Rien de sélectionné"); }
try {
    launch("Firefox", 5);
} catch {
    stop("Firefox ne répond pas");
}
key("ctrl+t");
paste(texte.to_upper());
```

---

## 3. Vérifier un script sans l'exécuter

`flair-core/src/macros/check.rs`, utilisé par l'éditeur (à chaque modification), par l'enregistrement, par la lecture de `macros.json` et par l'import `.flair`. Il ne lance jamais rien.

1. **Compilation** Rhai. Une erreur de syntaxe donne sa ligne, sa colonne et un message **traduit** pour les erreurs courantes (parenthèse ou accolade manquante, chaîne non fermée, mot réservé, variable non déclarée…), le texte anglais de Rhai sinon.
2. **Parcours de l'AST** :
   - fonction inconnue (ni l'API, ni Rhai, ni une fonction `fn` du script) : avertissement avec une suggestion (« `keys` n'existe pas, voulez-vous dire `key` ? ») ;
   - premier argument **littéral** de `key` : combinaison analysée (section 2.4) ; inconnue ou interdite = **erreur** ;
   - `launch`, `focus`, `wait_window` avec un nom littéral d'application introuvable sur ce PC : avertissement ;
   - `paste_snippet`, `snippet` avec un nom littéral de snippet inexistant : avertissement ;
   - `arg` : le nom **doit** être une chaîne littérale (erreur sinon : « Le nom d'un argument s'écrit entre guillemets ») ; mêmes valeurs par défaut et options partout pour un même nom ; **3 arguments au plus** par macro, en comptant ceux des snippets collés par un `paste_snippet` littéral ;
   - `wait` avec une durée littérale hors de 10 ms à 5 min, `key` avec un nombre de répétitions littéral hors de 1 à 100 : erreur.
3. Ce qui ne peut être vu qu'à l'exécution (valeur calculée) est vérifié à l'exécution, avec la même règle et un message qui donne la ligne.

**Enregistrer est refusé** tant qu'il y a une erreur (le brouillon, lui, est toujours gardé). Les avertissements n'empêchent pas d'enregistrer.

---

## 4. L'éditeur

Même cadre que l'éditeur des snippets (`ui/editor/`) : il remplace la barre et la liste, à hauteur fixe, avec le même en-tête, le même pied, le même brouillon gardé quand Flair se cache et le même double `Échap`. **Factorise** ces parties communes au lieu de les recopier. La différence : le code a besoin de largeur, donc les champs passent **en une ligne au-dessus** et le code prend toute la largeur.

### 4.1 Maquette (680 px)

```
╭────────────────────────────────────────────────────────────────────╮
│  ←                                                Guide des macros │  en-tête, 56 px
├────────────────────────────────────────────────────────────────────┤
│ ╭─────────────────┬─────╮ ╭──────────╮ ╭────────────╮ ╭──────────╮ │
│ │ Nouveau ticket  │ ↯ ⌄ │ │ !ticket  │ │ Ctrl Alt T │ │ travail ⌄│ │  champs, 36 px
│ ╰─────────────────┴─────╯ ╰──────────╯ ╰────────────╯ ╰──────────╯ │
│ ╭────────────────────────────────────────────────────────────────╮ │
│ │ // Ouvre un nouveau ticket pour un client                      │ │
│ │ let client = arg("client");                                    │ │
│ │ launch("Firefox");                                             │ │
│ │ key("ctrl+t");                                                 │ │
│ │ paste(`suivi.exemple.fr/new?client=${url_encode(client)}`);    │ │
│ │ key("enter");                                                  │ │
│ │ wait(1500);                                                    │ │
│ │ for i in 0..3 {                                                │ │
│ │     key("tab");                                                │ │
│ │ }                                                              │ │
│ ╰────────────────────────────────────────────────────────────────╯ │
│  1 argument : client                                               │
├────────────────────────────────────────────────────────────────────┤
│  ↯  Créer une macro      Essayer Ctrl Maj ↵    Enregistrer Ctrl ↵  │  pied, 40 px
╰────────────────────────────────────────────────────────────────────╯
```

- **Ligne des champs** : nom et icône (avec la grille d'icônes des snippets), mot-clé, **raccourci global** (section 4.3), tags (pastilles et liste floue des snippets). Pas de libellé au-dessus : les textes d'exemple des champs vides (« Nom de la macro », « Mot-clé », « Raccourci », « Tags ») en `texte discret` suffisent. Le raccourci s'affiche en petites touches.
- **Code** : `iced::widget::text_editor` en **JetBrains Mono** (déjà intégrée), toute la largeur, hauteur restante. Champ vide : en `texte discret`, « Ctrl+Espace : fonctions · Ctrl+Maj+K : enregistrer une combinaison · Ctrl+Maj+L : choisir une application ».
- **Sous le code**, une ligne en `texte secondaire` : la première erreur (« Ligne 4 : parenthèse fermante manquante ») en `accent`, sinon le premier avertissement, sinon les arguments trouvés (« 1 argument : client »). `Ctrl+G` (ou un clic) met le curseur sur la ligne en cause.
- **Pied** : comme les snippets, plus **« Essayer »** et ses touches à gauche d'« Enregistrer ».
- Nouvelles icônes Lucide dans `assets/ui-icons/` : `zap`, `play`, `rocket`, et d'autres si tu en as besoin. Ajoute `zap`, `play`, `rocket` à la grille d'icônes partagée.
- Toutes les nouvelles valeurs dans `design.rs`, sur la grille de 4 px, ajoutées au test `dimensions_follow_the_4px_grid`. L'écart avec `PROMPT.md` section 7 (boutons et pied visibles) est celui déjà assumé pour l'éditeur des snippets.

### 4.2 Surligneur

Un petit analyseur lexical **à nous** (`flair-core/src/macros/lexer.rs`), tolérant au code incomplet, qui ne panique jamais (`proptest`) ; pas le tokenizer interne de Rhai. Avec `Format` d'Iced (couleur et police seulement) :
- mots-clés de Rhai (`let`, `const`, `if`, `else`, `while`, `loop`, `for`, `in`, `break`, `continue`, `fn`, `return`, `switch`, `try`, `catch`, `throw`, `true`, `false`) en `accent` ;
- fonctions de l'API de Flair en semi-gras ;
- chaînes en `texte` (les `${…}` d'une chaîne interpolée en `accent`) ; commentaires en `texte discret` ; le reste en `texte`.

Pas de rouge (règle des 3 couleurs) : une erreur se voit dans la ligne sous le code, pas par une couleur dans le code.

### 4.3 Clavier

Dans le code :

| Touche | Effet |
|---|---|
| `Tab` / `Maj+Tab` | Indenter / désindenter la ligne ou la sélection (4 espaces) |
| `Entrée` | Nouvelle ligne avec l'indentation de la précédente, + 4 après `{` ; taper `}` en début de ligne la désindente |
| `Ctrl+Espace` | Complétion (aussi d'elle-même après 2 lettres d'un identifiant) : fonctions de l'API avec leurs paramètres et leur description courte, mots-clés, variables et fonctions du script. **Selon le contexte** : dans `key("`, les noms de touches ; dans `launch("`, `focus("`, `wait_window("`, les applications installées ; dans `snippet("`, `paste_snippet("`, les snippets. `Entrée` ou `Tab` insère, `Échap` ferme. Si le raccourci global de Flair est `Ctrl+Espace`, seule la complétion automatique marche |
| `Ctrl+Maj+K` | **Enregistrer une combinaison** : au relâchement de ce raccourci, Flair écoute (« Appuyez sur la combinaison… » sous le code) ; la combinaison complète suivante, **quelle qu'elle soit** (`Tab`, `Entrée`, `Échap` compris), est insérée au curseur sous la forme `key("ctrl+shift+t");`. Les combinaisons que le système garde pour lui (`Alt+Tab`, `Win+D`) ne parviennent pas à Flair : on les écrit à la main. Pendant l'écoute, une demande de fermeture de la fenêtre (`Alt+F4`) est enregistrée, pas exécutée |
| `Ctrl+Maj+L` | **Choisir une application** dans la liste des applications installées (recherche floue, icônes) ; insère `launch("Firefox");` |
| `Ctrl+/` | Commenter / décommenter la ligne ou la sélection |
| `Ctrl+Z` / `Ctrl+Y` | Annuler / rétablir (la pile d'états de l'éditeur des snippets, `editing::Undo`). Rétablir est `Ctrl+Y` partout, à la demande de Tomu : c'est la touche affichée dans l'aide, `> raccourcis` et le README. `Ctrl+Maj+Z` reste accepté sans être affiché |
| `Ctrl+G` | Aller à la ligne de l'erreur affichée |

Partout dans l'éditeur :

| Touche | Effet |
|---|---|
| `Ctrl+Tab` / `Ctrl+Maj+Tab` | Champ suivant / précédent : code → nom → icône → mot-clé → raccourci → tags. Dans les champs de la ligne du haut, `Tab` marche aussi |
| `Ctrl+Entrée` | Enregistrer (refusé s'il y a une erreur : le message est sous le code et le curseur va dessus), puis revenir à la liste, la macro sélectionnée |
| `Ctrl+Maj+Entrée` | **Essayer** (section 4.4) |
| `Échap` | Ferme d'abord ce qui est ouvert (complétion, liste d'applications, grille d'icônes, écoute). Sinon revient en arrière, avec un **second `Échap`** s'il y a des modifications |

Les lettres des raccourcis sont des touches logiques, comme dans l'éditeur des snippets.

**Champ du raccourci global** (facultatif) : quand il a le focus, il **enregistre** la combinaison pressée, comme le réglage du raccourci de Flair. Une combinaison avec au moins un modificateur (ou une touche `F1`–`F24` seule) remplace la valeur ; `Tab`, `Maj+Tab` et `Échap` sans modificateur gardent leur rôle ; `Retour arrière` ou `Suppr` vident le champ. La combinaison est vérifiée tout de suite (section 5.1) et, si le système la refuse à l'enregistrement de la macro, l'erreur s'affiche sous le code (« Ctrl+Alt+T est déjà pris par une autre application »).

### 4.4 Essayer

`Ctrl+Maj+Entrée` joue le brouillon **sans l'enregistrer**, dans la fenêtre utilisée avant Flair, exactement comme `Entrée` sur une macro (arguments compris). Au prochain affichage, Flair rouvre l'éditeur sur le brouillon. Sous le code : « Essai terminé en 3,2 s » ou l'erreur avec sa ligne (curseur placé dessus). Une erreur pendant l'essai est aussi notifiée (section 6.7) ; un clic rouvre l'éditeur sur la ligne. Une petite **console** repliable sous le code montre les 20 dernières lignes de `print` de l'essai ; `Ctrl+Maj+O` l'ouvre ou la ferme. Ces lignes ne sont gardées qu'en mémoire, jusqu'au prochain essai.

### 4.5 Guide

« Guide des macros » (en-tête de l'éditeur) et `> aide macros` : les bases du langage (variables, `if`, boucles, fonctions, `try`, chaînes interpolées) avec un exemple chacune, une ligne par fonction de l'API, une ligne pour les noms de touches, une pour l'arrêt d'une macro, et les exemples de la section 2.5. `Entrée` affiche le détail. Généré depuis le catalogue (section 2.3). Le README renvoie au [livre de Rhai](https://rhai.rs/book/) pour le reste du langage.

---

## 5. Données, recherche et commandes

### 5.1 Modèle

```rust
// flair-core/src/macros/mod.rs
pub struct Macro {
    pub id: String,              // UUID v4 (frecency : `macro:<uuid>`)
    pub name: String,            // unique parmi les macros, casse et accents ignorés
    pub script: String,          // source Rhai, 65 535 caractères au plus
    pub keyword: Option<String>, // unique parmi les macros et les snippets
    pub hotkey: Option<Hotkey>,  // raccourci global facultatif (`settings::Hotkey`), section 6.8
    pub tags: Vec<String>,
    pub icon: SnippetIcon,       // jeu d'icônes partagé (renomme-le `UserIcon` si c'est plus clair)
    pub pinned: bool,
    pub created: i64,
    pub updated: i64,
}
```

| Champ | Règle | Message (exemples FR) |
|---|---|---|
| `name` | comme les snippets (1 à 100 caractères, unique parmi les macros) | « Donnez un nom à la macro », « Une macro s'appelle déjà « Nouveau ticket » » |
| `script` | non vide hors commentaires ; 65 535 caractères au plus ; **sans erreur** (section 3) | « Le script est vide », « Ligne 4 : parenthèse fermante manquante » |
| `keyword`, `tags` | règles des snippets ; mot-clé unique parmi les macros **et** les snippets. La règle « début d'un autre mot-clé » ne vaut qu'entre snippets (les macros ne passent pas par l'expansion) | « Mot-clé déjà utilisé par le snippet « Signature » » |
| `hotkey` | mêmes règles que le raccourci de Flair (`Hotkey::parse` : au moins un modificateur, sauf `F1`–`F24`) ; unique parmi les macros ; différent du raccourci de Flair et de `macros.stop_key` | « Ctrl+Alt+T est déjà le raccourci de « Nouveau ticket » », « C'est le raccourci de Flair » |

### 5.2 Fichier

- `macros.json` dans le dossier de données, à côté de `snippets.json`, écrit avec `archive::write_atomic`. Mêmes règles que `snippets.json` : format versionné, lecture tolérante (une macro invalide est ignorée et signalée dans les logs **sans son contenu** ; une macro dont le script ne compile plus est gardée, et sa ligne le dit), fichier d'un format plus récent mis de côté en `macros.json.newer`, chargé à la **première utilisation** (sauf s'il faut enregistrer des raccourcis, section 6.8), relu après un import `.flair`. Si le magasin des snippets se généralise sans peine (`JsonStore<T>` ou un trait), fais-le ; sinon garde deux magasins parallèles.

```json
{
  "format": 1,
  "macros": [
    {
      "id": "6a1f…",
      "name": "Nouveau ticket",
      "script": "// Ouvre un nouveau ticket pour un client\nlet client = arg(\"client\");\nlaunch(\"Firefox\");\nkey(\"ctrl+t\");\n…",
      "keyword": "!ticket",
      "hotkey": "Ctrl+Alt+T",
      "tags": ["travail"],
      "icon": "zap",
      "pinned": false,
      "created": 1765900000,
      "updated": 1765900000
    }
  ]
}
```

`keyword` et `hotkey` sont omis quand ils sont vides. Le raccourci est écrit sous sa forme canonique (comme `hotkey` dans `config.toml`).

- **Vie privée** : un script peut taper des données personnelles, voire un mot de passe. Jamais de script, de valeur d'argument, de texte collé ou tapé, de combinaison, de titre de fenêtre ni de contenu du presse-papier dans les logs : seulement l'identifiant de la macro, la ligne en cause, le **nom** de la fonction appelée, des durées et des tailles.

### 5.3 Où mettre le code

```
flair-core/src/macros/
├── mod.rs        Macro, validation
├── keys.rs       KeyCombo : analyse, forme canonique, touches interdites
├── lexer.rs      analyseur lexical du surligneur
├── catalog.rs    l'API (noms, paramètres, descriptions FR/EN, exemples)
├── check.rs      compilation et vérifications (section 3)
└── store.rs      macros.json (ou magasin générique partagé avec les snippets)
flair-providers/src/macros/
├── mod.rs        MacrosProvider (trait Provider)
└── runtime.rs    moteur Rhai, API enregistrée, arrêt, limites ; parle à la plateforme par un trait `Host`
flair-platform/src/
├── input/        combinaisons et frappe de texte : mod.rs, windows.rs, x11.rs
│                 (paste/ s'en sert pour Ctrl+V, ← et Retour arrière : aucun changement de comportement)
└── focus/        fenêtre active, attendre une fenêtre, ramener une fenêtre au premier plan
flair-app/src/
├── ui/macro_editor/   l'éditeur (section 4)
├── ui/macro_run.rs    `Host` réel, thread d'exécution, arrêt, avis (comme snippet_paste.rs)
└── commands/macros.rs `> macros` et ses sous-commandes
```

`flair-core` reste sans dépendance UI ni OS (Rhai n'est ni l'un ni l'autre). Le moteur va dans `flair-providers` parce que `date`, `calc`, `snippet` et `expand` ont besoin de l'évaluateur des snippets et de la calculatrice, qui y sont déjà.

### 5.4 Arguments

- Les `arg("…")` du script (et les `{argument}` des snippets collés par un `paste_snippet` littéral) forment une seule liste, trouvée par la vérification (section 3), sans limite de nombre ; un même nom = une seule question. Ils sont demandés sur l'écran des arguments des snippets (une ligne par argument), sans aperçu.
- Ils sont demandés **avant** de jouer, avec l'écran des arguments des snippets (`ui/snippet_args.rs`, à généraliser) : la ligne du champ montre l'icône et le nom de la macro et jusqu'à 3 petits champs ; la liste dessous montre le début du script. `arg(name, default)` est facultatif, `arg(name, ["a", "b"])` propose une liste. `Entrée` joue, `Échap` revient sans rien jouer.
- Dans le script, `arg("client")` renvoie la valeur saisie.

### 5.5 Recherche

- Nouveau `ProviderKind::Macro`, même `rank_bonus` que `Snippet` (1.5). Réglage `providers.macros = true`.
- `id` des résultats : `macro:<uuid>` (chaque exécution compte dans la frecency).
- **Titre** : le nom. **Sous-titre** : le mot-clé (s'il existe), puis la **première ligne de commentaire** du script (`// Ouvre un nouveau ticket pour un client`), qui sert de description ; à défaut, la première ligne de code, coupée proprement. « Erreur ligne 4 » ou « Raccourci indisponible » passent avant ; le raccourci de la macro s'affiche en petites touches à droite de la ligne sélectionnée, à gauche de `↵ Jouer`.
- **Icône** : celle de la macro, teintée en `texte secondaire`.
- **Correspondance** : `nucleo-matcher` sur le nom (poids fort), le mot-clé, les tags, et la description (poids faible : jamais devant une application au nom exact). Mot-clé tapé exactement : la macro passe en premier. `#tag` filtre (snippets et macros ensemble).
- Pas de résultat sur une requête vide. Objectif : **< 2 ms pour 2 000 macros** (bench à ajouter à `benches/search.rs`).
- Action : `Action::Macro { id: String }`, `label_id` `action-run` (« Jouer » / « Run »). L'action porte l'identifiant : le script est relu et vérifié au moment de jouer.

### 5.6 `> macros`

Mots dans `[commands]` (`macros = ["macros", "macro"]` en français et en anglais). Dans `[arguments]`, ajoute à `new` les formes féminines françaises (`nouvelle`, `ajouter une`), et un argument `allow` (`autoriser` / `allow`). Nouvelle catégorie d'aide **Macros** (`help-cat-macros`).

| Commande (FR / EN) | Effet |
|---|---|
| `> macros` | Toutes les macros : épinglées d'abord, puis par frecency, puis par nom. Première ligne : « Créer une macro ». Filtre flou en tapant, filtre par tag, `Tab` complète un tag |
| `> macro nouvelle` / `> macro new` | Ouvre l'éditeur vide |
| `> aide macros` / `> help macros` | Le guide des macros (section 4.5) |
| `> macros autoriser` / `> macros allow` | Linux sous Wayland : redemande l'autorisation d'utiliser le clavier (section 6.9). Ailleurs, une ligne dit qu'il n'y a rien à autoriser |

---

## 6. Exécution

### 6.1 Principe

- Une seule macro à la fois, sur un thread `macro` créé pour l'exécution et terminé avec elle : **rien ne tourne quand aucune macro n'est jouée** (`PROMPT.md` section 3).
- `runtime.rs` enregistre l'API dans le moteur et appelle la plateforme à travers un trait `Host` (touches, frappe, collage, lancement, ouverture, fenêtre active, attente d'une fenêtre, presse-papier, horloge). Les tests utilisent un `Host` simulé qui enregistre les opérations : un **tableau d'au moins 60 cas** (`script → opérations attendues ou erreur`) dans un fichier TOML, comme `placeholders.toml` : boucles, conditions sur `active_app()` et `clipboard()`, `try` autour de `launch`, arguments, `stop`, arrêt pendant `wait`, boucle sans fin, limites, touches interdites calculées à l'exécution, presse-papier restauré.
- Les attentes (`wait`, `launch`, `open`, `wait_window`) sont **interruptibles** (condition avec délai), jamais une boucle de scrutation : un arrêt est pris en compte immédiatement.

### 6.2 Déroulé

1. **Fenêtre cible** : celle notée quand Flair s'est affiché (ou la fenêtre active, pour un raccourci de macro, section 6.8). Contrairement aux snippets, le bureau et la barre des tâches comptent comme cible (`super+d`, `super+e` y ont un sens) ; seule Flair elle-même est exclue.
2. **Vérification** (section 3) : une erreur empêche de jouer (Flair ouvre l'éditeur dessus).
3. **Arguments** (section 5.4).
4. Flair se cache et rend le focus à la cible (`paste::focus`, appelé pendant que Flair est encore au premier plan, comme pour les snippets).
5. Après `macros.start_delay`, les modificateurs encore enfoncés (le `Ctrl` de `Ctrl+Entrée`) sont relâchés virtuellement, comme dans `paste/`.
6. Le script s'exécute. Pendant tout envoi de touches, l'observation de l'expansion des snippets est **suspendue** (`expansion::suspend()`), pour qu'un texte tapé par une macro ne déclenche pas un mot-clé.
7. À la fin, à l'arrêt ou sur une erreur : touches relâchées, presse-papier restauré (section 6.3), compteurs de `--stats`, moteur libéré.

**`key`** : modificateurs enfoncés dans l'ordre, touche, relâchement dans l'ordre inverse, en **un seul envoi** (`SendInput` avec tout le tableau ; XTEST puis un aller-retour). `macros.key_delay` entre deux répétitions et après l'appel.

**Touches logiques.** Windows : les codes virtuels des lettres suivent déjà la disposition (`VK_Z` est la touche Z, en AZERTY comme en QWERTY) ; la ponctuation passe par `VkKeyScanExW` avec la disposition du thread de la fenêtre active. X11 : `keycode_for` (keysym → keycode, déjà dans `hotkey/x11.rs`), avec repli sur la position latine si la disposition n'a pas la lettre (comme le `v` de `paste/x11.rs`). Touches étendues (`KEYEVENTF_EXTENDEDKEY`) pour les flèches, `insert`, `delete`, `home`, `end`, `pageup`, `pagedown`, `Ctrl` et `Alt` de droite, `super`, `menu`. Multimédia : `VK_VOLUME_*`, `VK_MEDIA_*` ; keysyms `XF86Audio*`.

### 6.3 Texte : coller ou taper

- **`paste` / `paste_snippet`** : réutilisent `paste/` (texte brut, et HTML pour un snippet mis en forme ; `Ctrl+Maj+V` dans les terminaux connus). Le presse-papier de l'utilisateur est sauvegardé **une fois**, avant le premier collage de la macro, et restauré **une fois**, 500 ms après la fin de la macro, seulement s'il contenait du texte et s'il contient toujours ce que la macro y a mis (`macros.restore_clipboard`). Dans xterm et urxvt (pas de raccourci de collage), le texte est **tapé** à la place.
- **`clipboard()`** lit le presse-papier au moment de l'appel. Si le presse-papier contient encore ce qu'un `paste` de la macro y a mis, `clipboard()` renvoie le contenu **sauvegardé de l'utilisateur**, pas celui de la macro. Un `key("ctrl+c")` suivi de `clipboard()` renvoie bien ce qui vient d'être copié (le guide conseille un petit `wait` entre les deux).
- **`set_clipboard`** écrit le presse-papier ; ce texte n'est **pas** remplacé par la restauration de fin.
- **`type_text`** : caractère par caractère, `macros.type_delay` entre deux caractères, texte brut ; `\n` = `Entrée`, `\t` = `Tab`.
  - Windows : `SendInput` avec `KEYEVENTF_UNICODE` (paires de substitution comprises).
  - X11 : keysym du caractère, keycode et niveau (`Maj`, `AltGr`) lus dans la disposition courante ; un caractère absent de la disposition est tapé en associant **temporairement** un keycode libre à son keysym (`ChangeKeyboardMapping`), rendu à la fin de l'appel, comme le fait `xdotool` (sans copier son code).

### 6.4 Lancer, ouvrir, fenêtre active

- **`launch`** : l'application est cherchée par identifiant Flair (`app:firefox.desktop`, `app:lnk:…`, `app:uwp:…`), sinon par **nom** (casse et accents ignorés, noms traduits compris) : un script reste valable d'un PC ou d'un système à l'autre. Lancée par `apps::launch`, **jamais en administrateur** (Windows bloquerait ensuite les touches). Puis, si le délai n'est pas 0, attente que **sa fenêtre ait le focus**, sans scrutation :
  - Windows : `SetWinEventHook` (`EVENT_SYSTEM_FOREGROUND`, et `EVENT_OBJECT_SHOW` pour les fenêtres de premier niveau) sur le thread de la macro, avec une boucle de messages limitée par le délai (`MsgWaitForMultipleObjects`) ;
  - X11 : `PropertyNotify` sur `_NET_ACTIVE_WINDOW` de la fenêtre racine (comme l'observation de l'expansion), sur une connexion dédiée ;
  - « fenêtre de l'application » : Windows : le chemin de l'exécutable du processus de la fenêtre est la cible du raccourci, ou l'AppUserModelID du processus est celui de l'application du Store ; X11 : `_NET_WM_PID` du processus lancé, ou `WM_CLASS` égal au `StartupWMClass` du `.desktop` ou au nom de l'exécutable de sa ligne `Exec` ;
  - si la fenêtre apparaît **sans** prendre le focus (Windows refuse souvent le premier plan à un processus lancé par une application qui n'y est plus), Flair la ramène au premier plan (Windows : `SetForegroundWindow`, avec la touche `Alt` simulée juste avant si Windows refuse, la technique connue d'AutoHotkey ; X11 : `_NET_ACTIVE_WINDOW` comme `paste::focus`). **À vérifier sur un vrai Windows**, en particulier avec une application déjà ouverte (Spotify, Teams) qui ne crée pas de nouvelle fenêtre ;
  - une fois la fenêtre au premier plan : `macros.launch_settle`, puis la suite du script ;
  - délai dépassé : si la fenêtre active appartient quand même à l'application (instance unique déjà au premier plan), on continue ; sinon **erreur** (« Ligne 3 : aucune fenêtre de Firefox après 10 s »), que le script peut rattraper avec `try`.
- **`open`** : `open::open_path` ou l'ouverture d'adresse existante. L'application qui va s'ouvrir est inconnue : on attend seulement que la fenêtre active change (au plus `macros.launch_timeout`), puis `launch_settle`, et on continue dans tous les cas.
- **`focus`**, **`wait_window`**, **`active_app`** : mêmes notions de « fenêtre de l'application » et de premier plan.

### 6.5 Arrêter une macro

- La **touche d'arrêt** (`macros.stop_key`, `Escape` par défaut ; une autre touche ou combinaison au choix, par exemple `Pause` ou `Ctrl+Escape`) pressée par l'utilisateur arrête la macro. Seule cette touche compte : les autres touches et les clics de l'utilisateur ne font rien.
- Flair la guette **seulement pendant l'exécution**. Sous Windows et X11, avec les mécanismes de l'expansion (Raw Input, RECORD), qui regardent sans bloquer : la touche arrive aussi à l'application active. Les touches que Flair envoie lui-même sont ignorées (suspension), donc un `key("escape")` du script n'arrête pas la macro. Sous Wayland, voir section 6.9.
- Le **raccourci global de Flair** arrête aussi la macro et affiche Flair, qui le dit (« Macro « Nouveau ticket » arrêtée ligne 7 »). Il marche partout, même là où la touche d'arrêt ne peut pas être guettée.
- L'arrêt passe par `on_progress` (entre deux opérations du script) et réveille l'attente en cours.
- À l'arrêt, quelle qu'en soit la cause (y compris une erreur ou une panique du thread, avec un garde `Drop`), **toutes les touches enfoncées par la macro sont relâchées** : jamais de `Ctrl` resté coincé.

### 6.6 Garde-fous

- **Wayland** : section 6.9.
- **Fenêtre en administrateur** (Windows) : avant chaque envoi de touches, la fenêtre active est comparée à Flair (niveau d'intégrité, comme `paste/windows.rs`). Plus élevée : erreur (« Ligne 5 : la fenêtre active est lancée en administrateur, Windows bloque les touches simulées »).
- **Fenêtre active = Flair** avant un envoi de touches : erreur.
- Pas de limite de durée : une macro peut attendre ou boucler longtemps, la touche d'arrêt et le raccourci de Flair marchent toujours.
- Une macro ne peut pas en jouer une autre, ni être lancée pendant qu'une autre tourne.

### 6.7 Messages

Par les **notifications** (`Flair::notify`, `PROMPT-NOTIFICATIONS.md`), avec la **ligne** du script :

| Cas | Avis (FR) | Clic / `Entrée` sur la ligne |
|---|---|---|
| Erreur pendant l'exécution | « Macro « Nouveau ticket » arrêtée ligne 1 » / « Firefox est introuvable sur ce PC » | l'éditeur de la macro, curseur sur la ligne |
| Erreur de vérification au moment de jouer (raccourci de la macro) | « Macro « Nouveau ticket » non jouée » / « Ligne 9 : `key` attend une combinaison, pas un nombre » | l'éditeur, sur la ligne |
| `stop("…")` avec un message | « Nouveau ticket » / le message | l'éditeur de la macro |
| Raccourci d'une macro indisponible au démarrage (section 6.8) | « Raccourci Ctrl+Alt+T indisponible » / « Pris par une autre application : « Nouveau ticket » ne peut pas être lancée par ce raccourci » | l'éditeur, champ du raccourci |
| Wayland : autorisation du clavier refusée (section 6.9) | « Flair n'a pas accès au clavier » / « Cliquez pour redemander l'autorisation » | `> macros autoriser` |

Ajoute à `NoticeTarget` une variante pour l'éditeur d'une macro (identifiant, ligne ou champ). Sont **silencieux** : une macro qui se termine normalement, `stop()` sans message, et l'arrêt par la touche d'arrêt (l'utilisateur vient de le faire). Arrêtée par le raccourci de Flair, la macro affiche Flair, qui le dit en ligne (« Macro « Nouveau ticket » arrêtée ligne 7 ») : pas de notification, Flair est affiché.

### 6.8 Raccourci global d'une macro

- Facultatif, choisi dans l'éditeur (section 4.3), avec les règles de la section 5.1.
- **Enregistrement** avec ce qui sert déjà au raccourci de Flair (`flair-platform/src/hotkey/`), généralisé à plusieurs raccourcis : Windows `RegisterHotKey` (crate `global-hotkey`), X11 `XGrabKey` (`hotkey/x11.rs`), Wayland : le portail GlobalShortcuts (GNOME 48+, KDE), un raccourci par macro (identifiant `macro-<uuid>`, description = nom de la macro), et sous GNOME 46 et 47 un raccourci personnalisé de GNOME qui lance `flair --macro <uuid>` (nouvelle option, transmise à l'instance en cours par IPC comme `--toggle`).
- **Au démarrage** : si `macros.json` contient au moins un raccourci, il est lu pour les enregistrer (une lecture d'un petit fichier). C'est la seule exception au chargement à la première utilisation ; le README la mentionne. Enregistrer, supprimer, importer ou `> annuler` mettent les raccourcis à jour aussitôt.
- **Refus du système** (raccourci déjà pris par une autre application, ou par GNOME : `HotkeyError::Taken`, `DesktopConflict`) : l'éditeur refuse d'enregistrer la macro et le dit. Au démarrage, une macro dont le raccourci ne peut plus être enregistré le garde, sa ligne dit « Raccourci indisponible », et Flair le notifie (section 6.7).
- **Appui** : la macro se joue **directement dans la fenêtre active**, sans afficher Flair. Si Flair est affiché, il se cache et la macro va dans la fenêtre d'avant. Si la macro a des arguments, Flair affiche d'abord leur écran, puis la joue dans la fenêtre qui était active. Les modificateurs du raccourci encore tenus sont relâchés virtuellement avant la première touche (section 6.2, étape 5).
- Appuyé pendant qu'une macro tourne : ignoré.
- Comme le raccourci de Flair, un raccourci enregistré ne réveille Flair que quand on l'appuie.

### 6.9 Linux sous Wayland (Ubuntu)

Ubuntu n'a plus de session GNOME sur Xorg depuis la 25.10, et la 24.04 LTS est sous Wayland par défaut. **Les macros doivent marcher sous Ubuntu** (GNOME 46 et plus : 24.04, 25.10, 26.04). Si c'est impossible, elles sont **retirées de la version Linux**, même sous X11 (décision de Tomu du 16/12/2026) : dans ce cas, arrête-toi et explique pourquoi avant de les retirer.

**Touches : le portail XDG RemoteDesktop**
- Par D-Bus avec `zbus` (déjà utilisé par `hotkey/portal.rs`) : `CreateSession`, `SelectDevices` (clavier seulement, `persist_mode = 2`, avec le jeton de restauration enregistré), `Start`, puis `NotifyKeyboardKeysym` / `NotifyKeyboardKeycode`. Si ces appels ne suffisent pas (disposition du clavier), passe par `ConnectToEIS` et libei (crate `reis`), en le justifiant.
- La **première fois**, GNOME demande « Autoriser l'interaction à distance ? ». Avec la version 2 du portail (GNOME 46+), le **jeton de restauration** évite de redemander ensuite, y compris après un redémarrage (à vérifier et à noter dans le README). Le jeton est rangé dans le dossier de données, jamais exporté dans un `.flair` ni écrit dans les logs. Autorisation refusée ou retirée : erreur « Ligne 2 : Flair n'a pas l'autorisation d'utiliser le clavier » et `can_send_keys()` vaut `false` ; `> macros autoriser` / `> macros allow` oublie le jeton pour redemander.
- La session est ouverte au premier envoi de touches d'une macro et **fermée à la fin** : rien d'ouvert au repos. Si GNOME affiche un indicateur pendant la session, le noter dans le README.
- **Jamais XTEST par Xwayland** sous Wayland : Xwayland transmet au même portail, mais redemande régulièrement l'autorisation, sans jeton (constaté par d'autres projets).
- `key` : les keysyms de la combinaison (le compositeur trouve la touche selon la disposition). `type_text` : un keysym par caractère (keysyms Unicode) ; à vérifier avec des caractères absents de la disposition, et s'ils sont refusés, ces caractères sont collés. `paste` : presse-papier (par Xwayland, comme les snippets aujourd'hui ; vérifier que les applications Wayland natives le reçoivent) puis `ctrl+v` par le portail, `ctrl+shift+v` si l'extension (ci-dessous) dit que la fenêtre active est un terminal connu.

**Fenêtres : une petite extension GNOME Shell**
- GNOME ne donne la fenêtre active à aucune application ordinaire (`org.gnome.Shell.Introspect` est réservé, `Eval` est désactivé). Flair fournit donc une **petite extension GNOME Shell** (JavaScript, sous la licence de Flair, GNOME 46+), intégrée au binaire (`assets/gnome-extension/`), installée dans `~/.local/share/gnome-shell/extensions/` par `flair --install` et les mises à jour, activée avec `gnome-extensions enable`, retirée par `flair --uninstall`. GNOME ne charge une extension nouvellement installée qu'à la session suivante : Flair le dit une fois (« Déconnectez-vous puis reconnectez-vous pour activer les fenêtres dans les macros »).
- Elle expose sur le bus de session : la fenêtre active (identifiant d'application `.desktop`, `WM_CLASS`, titre, pid) et un signal quand elle change, **émis seulement pendant une macro** (Flair demande à suivre au début et arrête à la fin) ; activer une fenêtre d'une application ; prendre la touche d'arrêt pendant une macro (raccourci ajouté au début, retiré à la fin, signal quand elle est pressée ; elle n'arrive alors pas à l'application). Elle **n'envoie jamais de touches** : c'est le rôle du portail, avec son autorisation. Quand le script envoie lui-même la touche d'arrêt (`key("escape")`), Flair lève la prise le temps de l'envoi.
- **Seul Flair** peut l'appeler : l'extension vérifie l'appelant (`GetConnectionUnixProcessID`, puis `/proc/<pid>/exe` égal au binaire de Flair installé) et refuse les autres.
- Une extension d'une autre version que Flair (mise à jour faite, session pas encore relancée) est traitée comme absente jusqu'à la session suivante.
- **Avec l'extension** : `launch` attend la fenêtre (son identifiant d'application est le `.desktop` lancé), `focus`, `wait_window`, `active_app`, `active_title` et la touche d'arrêt marchent.
- **Sans l'extension** (pas encore active, désactivée, autre bureau) : les touches marchent quand même (portail), mais `active_app()` et `active_title()` valent `""`, `focus()` et `wait_window()` `false`, `launch()` attend simplement `macros.launch_blind_wait`, et seul le raccourci de Flair arrête une macro. Le guide l'explique.

**Autres bureaux Wayland** : KDE Plasma 6 a le même portail (touches) ; les fonctions de fenêtre y viendront plus tard (script KWin). Bureaux wlroots (Sway, Hyprland) : plus tard (protocole `virtual-keyboard`). Sur ces bureaux, `can_send_keys()` dit si le portail est là.

**Tests** : sur de vraies sessions Ubuntu 24.04 et 26.04 (machine virtuelle). Pas sous WSLg : son compositeur Wayland n'a ni les portails ni GNOME Shell. Tests d'intégration marqués `#[ignore]`, procédure décrite dans le README.

---

## 7. Sobriété et statistiques

- Aucune macro en cours : aucun thread, aucune observation, aucun minuteur, aucun moteur Rhai en mémoire, aucune session de portail, aucun signal de l'extension GNOME, aucun réveil. `macros.json` n'est lu qu'à la première utilisation, sauf pour enregistrer les raccourcis (section 6.8).
- Pendant une macro : un thread, la surveillance de la touche d'arrêt, un réveil par attente. Ces frappes observées ne comptent pas dans le compteur de réveils (comme l'expansion).
- Éditeur : la vérification (section 3) tourne **hors du thread de l'interface**, sur la dernière version du texte ; une vérification dépassée est abandonnée (comme une requête obsolète).
- `flair --stats` : « Macros : 14 jouées, 2 arrêtées, 1 erreur ».

---

## 8. Import, export et `.flair`

- `data/macros.json` dans l'export **Tout**, pas dans « Réglages seulement ». Nouveau `Slot::Macros`, validé comme à la main (avec la vérification de la section 3). `FORMAT` reste à `1` ; un test vérifie qu'une archive qui contient `data/macros.json` se lit avec le lecteur actuel.
- Résumé d'import : « … 24 snippets, 5 macros ».
- « Tout remplacer » remplace les macros ; « Ajouter » les fusionne avec les règles des snippets (identique ignorée, même nom → `Nom (2)`, mot-clé pris retiré, et raccourci déjà pris par une autre macro ou refusé par le système retiré). Le résumé dit ce qui a été retiré. Renomme l'option « Ajouter les thèmes, lexiques, snippets et macros ».
- **Écart assumé avec `PROMPT.md` section 8** (« un `.flair` ne contient jamais de code ») : une macro est un script. Rhai l'empêche de lire des fichiers ou d'accéder au réseau, mais elle peut lancer des applications et taper ce qu'elle veut. Décision de Tomu (16/12/2026) : **pas de vérification particulière à l'import**, on importe surtout ses propres exports. Le README le dit en une phrase.
- Le jeton du portail Wayland (section 6.9) n'est jamais exporté.
- Pas d'export séparé : `.flair` suffit (comme décidé pour les snippets).

---

## 9. Hors périmètre

À ne **pas** faire dans ces jalons (l'architecture doit les garder possibles) :
- **enregistreur** global (regarder l'utilisateur travailler et en faire un script) ;
- clics et déplacements de la **souris** ;
- déclenchement d'une macro par un mot-clé tapé dans une autre application ;
- lancer une **commande** shell, lire ou écrire des **fichiers**, accéder au **réseau**, `import` de modules ;
- **questions pendant l'exécution** (`ask()`, `choose()` qui réafficheraient Flair au milieu d'un script) : seuls les arguments demandés avant ;
- appeler une autre macro, ou une commande de Flair (`> verrouiller`) ;
- éditer les macros dans un éditeur externe (fichiers `.rhai` dans un dossier, avec rechargement à chaud) ;
- traduire le langage (décision du 16/12/2026 : il reste en anglais) ;
- **KDE Plasma et bureaux wlroots** sous Wayland : fonctions de fenêtre (script KWin, `foreign-toplevel`) et touches par le protocole `virtual-keyboard` pour wlroots ;
- coller les **snippets** sous Wayland par le même portail (il serait facile de le faire ensuite) ;
- lancer une application en administrateur.

---

## 10. Réglages

À ajouter au **registre** (`settings/registry.rs`) et à `Config`, avec noms, descriptions et alias FR/EN. Pas de migration de config (nouvelle section avec valeurs par défaut) : vérifie-le avec les tests de migration avant de toucher à `CONFIG_VERSION`.

```toml
[providers]
macros = true                  # rechercher dans les macros

[macros]
start_delay = 50               # ms entre le retour du focus et le début du script (0 à 1000)
key_delay = 20                 # ms après chaque key() et entre deux répétitions (0 à 1000)
type_delay = 5                 # ms entre deux caractères de type_text() (0 à 200)
launch_timeout = 10            # s : attente par défaut de launch() et open() (1 à 60)
launch_settle = 300            # ms après l'arrivée de la fenêtre, avant la suite (0 à 5000)
stop_key = "Escape"            # touche qui arrête une macro en cours (même syntaxe que hotkey, modificateur facultatif)
launch_blind_wait = 2000       # ms : attente de launch() quand Flair ne voit pas les fenêtres (Wayland sans l'extension)
restore_clipboard = true       # remettre le texte du presse-papier après la macro
```

---

## 11. Dépendances

- **`rhai`** (dernière version, fonctionnalités `sync`, `no_module`, `internals`) : le langage des macros (section 2.1). Justifie le poids ajouté au binaire, mesuré ;
- `windows` : les fonctionnalités de `SetWinEventHook` (`Win32_UI_Accessibility`), `VkKeyScanExW`, `GetKeyboardLayout`, `QueryFullProcessImageNameW`, `GetApplicationUserModelId`, `GetWindowTextW` (selon ce qui manque) ;
- `x11rb` : rien de nouveau (`xtest`, `record` et `xkb` sont déjà là) ;
- Linux Wayland : `zbus` est déjà là (portails) ; `reis` (libei) seulement si les appels D-Bus du portail ne suffisent pas ; l'extension GNOME est faite de fichiers JavaScript intégrés au binaire ;
- icônes Lucide supplémentaires (SVG, licence ISC déjà présente).

Toute autre crate doit être justifiée dans le résumé du jalon, avec sa version.

---

## 12. Jalons

Chaque jalon se termine comme dans `PROMPT.md` : compilation sur les deux cibles, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `README` à jour (nouvelle section « Macros »), court résumé de ce qui est fait et de ce qui reste.

1. **M1 — Données, langage et recherche** : `Macro`, validation, `macros.json`, `KeyCombo`, catalogue de l'API, `check.rs` (compilation Rhai, parcours de l'AST, arguments), `MacrosProvider` (classement, mot-clé exact, `#tag`), `ProviderKind::Macro`, `Action::Macro` (pas encore jouée : une ligne le dit), `> macros` (liste, filtres, épingler, supprimer avec confirmation et `> annuler`), réglages, traductions, mots des commandes, `.flair` (`data/macros.json`), champ `hotkey` (données et validation). Pour tester sans éditeur : un `macros.json` écrit à la main.
2. **M2 — Exécution** : `runtime.rs` (moteur, API, limites, arrêt, boucle sans fin) et son tableau de cas avec `Host` simulé ; `flair-platform/src/input/` (combinaisons, frappe Unicode, touches logiques ; `paste/` passe par lui sans changer de comportement) ; `focus/` (fenêtre active, attente, premier plan) ; thread d'exécution, arguments, arrêt (touche d'arrêt, raccourci de Flair), garde-fous, presse-papier, messages avec la ligne, `--stats`, raccourcis globaux des macros sous Windows et X11 (section 6.8). Tests d'intégration X11 marqués `#[ignore]` (comme `x11_paste`) : une fenêtre de test reçoit une combinaison et un texte tapé (accents et caractère absent de la disposition compris), puis on relit son contenu.
3. **M3 — Éditeur** : section 4 complète (ligne des champs avec le raccourci, code, surligneur, indentation, complétion selon le contexte, écoute des combinaisons, choix d'une application, commentaires, annulation, ligne des erreurs, « Essayer » et sa console), parties communes factorisées avec l'éditeur des snippets. Captures avec `--dev-screenshot` en clair et sombre, FR et EN (étends les options de développement : éditeur vide, macro existante, complétion ouverte, erreur affichée).
4. **M4 — Ubuntu (Wayland)** : section 6.9 (portail RemoteDesktop avec jeton, extension GNOME Shell et son installation, fonctions sans extension, `> macros autoriser`) et raccourcis des macros sous Wayland (portail GlobalShortcuts, raccourcis GNOME et `flair --macro`). Testé sur Ubuntu 24.04 et 26.04. Si c'est impossible, arrête-toi et explique-le : les macros seraient alors retirées de la version Linux.
5. **M5 — Guide et version** : guide (`> aide macros`, « Guide des macros »), groupe « Macros » de `> raccourcis`, section du README, version `1.3.0` dans `Cargo.toml` et `docs/releases/1.3.0.md` en suivant « Publier une version stable » du README. **Ne pose pas le tag toi-même** : c'est à Tomu de le faire.

---

## 13. Critères d'acceptation

- [ ] `> macro nouvelle` ouvre l'éditeur, fidèle à la maquette 4.1 en thème clair et sombre, sans couleur écrite en dur ; mots-clés en `accent`, fonctions de l'API en semi-gras, commentaires en `texte discret`.
- [ ] `Ctrl+Maj+K` puis `Ctrl+Maj+T` insère `key("ctrl+shift+t");` (en AZERTY comme en QWERTY) ; `Tab` et `Entrée` peuvent aussi être enregistrés ; `Ctrl+Maj+L` puis « fire » + `Entrée` insère `launch("Firefox");`.
- [ ] `key("ctlr+t")`, `key("super+l")` et `key("alt+space")` (si c'est le raccourci de Flair) sont des erreurs qui empêchent d'enregistrer, avec la ligne ; une parenthèse manquante aussi ; `keys("tab")` est un avertissement qui propose `key`.
- [ ] Enregistrer « Nouveau ticket » (section Rôle) avec le mot-clé `!ticket` et le tag `travail` : elle est dans `macros.json` et sélectionnée dans la liste.
- [ ] Taper `ticket`, `!ticket` ou `#travail` dans Flair la trouve ; `!ticket` exact la met en premier ; taper `firefox` met toujours l'application Firefox devant la macro.
- [ ] `Entrée` sur la macro demande `client`, puis : Firefox s'ouvre (ou passe au premier plan), un onglet s'ouvre, l'adresse est collée avec le client encodé, la page se charge, le focus avance de 3 champs. Le presse-papier d'avant est restauré.
- [ ] Les 4 exemples de la section 2.5 font ce que dit leur commentaire, sous Windows et X11.
- [ ] `type_text("Pâte à crêpes — 3 €")` écrit le texte correctement sous Windows et X11, y compris en disposition US.
- [ ] `loop { wait(1000); key("f5"); }` tourne jusqu'à `Échap`, qui l'arrête immédiatement ; une autre touche ou un clic ne l'arrête pas ; avec `macros.stop_key = "Pause"`, c'est `Pause` qui l'arrête ; aucun modificateur ne reste enfoncé ; `loop { }` sans action s'arrête seul avec « boucle sans fin ? ».
- [ ] Le raccourci global de Flair pendant une macro l'arrête et affiche Flair avec la ligne atteinte.
- [ ] `launch("Inexistant")` arrête la macro avec un message qui donne la ligne ; dans un `try`, le `catch` s'exécute.
- [ ] Sous Windows, `key(…)` vers une fenêtre lancée en administrateur arrête la macro avec l'explication.
- [ ] Le raccourci `Ctrl+Alt+T` de « Nouveau ticket », pressé dans n'importe quelle application, affiche l'écran de l'argument puis joue la macro dans cette application ; une macro sans argument se joue sans afficher Flair ; un raccourci déjà pris par une autre macro, par Flair ou par une autre application est refusé dans l'éditeur.
- [ ] Sous Ubuntu 24.04 et 26.04 (GNOME, Wayland) : la première macro qui envoie des touches demande l'autorisation une fois, puis plus jamais, même après un redémarrage ; avec l'extension, les exemples de la section 2.5 marchent et `Échap` arrête ; sans l'extension, `key` et `paste` marchent et `active_app()` vaut `""` ; les raccourcis des macros marchent ; aucune session de portail n'est ouverte au repos.
- [ ] « Essayer » joue le brouillon sans l'enregistrer, rouvre l'éditeur dessus et montre les `print` dans la console.
- [ ] `Ctrl+Suppr` deux fois supprime une macro, `> annuler` la restaure ; `Ctrl+D` la duplique sans mot-clé.
- [ ] `> export` « Tout » contient `data/macros.json`, « Réglages seulement » non ; un import la restaure à l'identique, raccourci compris.
- [ ] Sans macro en cours, après 1 h fenêtre cachée, le compteur de réveils de `flair --stats` n'a pas bougé, et aucun moteur Rhai n'est en mémoire.
- [ ] Les logs ne contiennent ni script, ni texte collé ou tapé, ni combinaison, ni valeur d'argument, ni titre de fenêtre, ni contenu du presse-papier, ni sortie de `print`.
- [ ] Les tests des snippets passent sans modification après la factorisation de `paste/`, de l'éditeur et de l'écran des arguments.
- [ ] Recherche dans 2 000 macros en moins de 2 ms ; vérification d'un script de 65 535 caractères en moins de 50 ms.

---

## Instructions de travail

- Travaille sur la branche `dev`, un jalon à la fois, en commençant par **M1**, une fois les notifications (`PROMPT-NOTIFICATIONS.md`) terminées. Avant d'écrire beaucoup de code, montre l'arborescence prévue, les types principaux, la configuration du moteur Rhai, ce que tu factorises avec les snippets et les dépendances ajoutées (avec leurs versions).
- Si une contrainte est irréalisable (Rhai, premier plan sous Windows, frappe Unicode sous X11, portail ou extension GNOME sous Wayland…), **signale-le et propose une alternative** au lieu de la contourner en silence.
- Tomu développe sous Windows avec WSL : le chemin Wayland (M4) se teste dans une vraie session Ubuntu, pas sous WSLg.
- Garde la langue des commentaires et des messages de commit déjà utilisée dans le dépôt.
- **Petit changement dans l'éditeur des snippets** (à faire en M3) : il accepte déjà `Ctrl+Y` pour rétablir, mais l'affiche comme `Ctrl+Maj+Z`. Affiche `Ctrl+Y` à la place (`keys-snippet-undo` dans `fr.ftl` et `en.ftl` : « Ctrl+Z, Ctrl+Y » ; la phrase de l'éditeur dans le README), sans retirer `Ctrl+Maj+Z`.
