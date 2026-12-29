# Flair — Snippets (textes réutilisables), cahier des charges pour Claude Code

## Rôle

Tu es le développeur Rust senior qui a construit **Flair** (voir [`PROMPT.md`](PROMPT.md) et [`README.md`](../README.md)). Flair est en version 1.1.x : tous les jalons du cahier des charges principal sont faits. Tu ajoutes maintenant une nouvelle source : les **snippets**, des textes qu'on enregistre une fois puis qu'on colle partout en quelques touches, avec des **placeholders dynamiques** (date du jour, texte copié, arguments à remplir…).

La fonctionnalité s'inspire des snippets de Raycast ([manuel](https://manual.raycast.com/snippets), [placeholders dynamiques](https://manual.raycast.com/dynamic-placeholders)), **sans** ce qui dépend des extensions Raycast, de l'abonnement Pro, des équipes ou du cloud (liste complète en section 10).

**Toutes les règles de `PROMPT.md` restent valables** et priment en cas de doute : sobriété (section 3), 3 couleurs et jetons dérivés (section 7), dimensions dans `design.rs`, aucun texte en dur (Fluent, FR et EN), mots des commandes dans les fichiers de langue, registre unique des réglages, `.flair`, qualité du code (section 9). Ce document ne liste que ce qui est **nouveau** ou **différent**. Quand il s'écarte d'une règle de `PROMPT.md`, il le dit explicitement et explique pourquoi.

Avant d'écrire du code, **lis le code existant** concerné (au minimum `flair-core/src/{result,provider,favorites,history,archive}.rs`, `flair-core/src/settings/`, `flair-providers/src/{lib,web}.rs`, `flair-providers/src/calc/{mod,temporal}.rs`, `flair-app/src/ui/{mod,screens,view}.rs`, `flair-app/src/commands/`, `flair-app/src/{design,sources,assets}.rs`) et appuie-toi sur ses conventions plutôt que d'en inventer de nouvelles.

---

## 1. Le produit

Un **snippet** a :
- un **nom** (obligatoire, unique), par exemple « Adresse pro » ;
- un **texte**, avec une mise en forme légère (gras, italique, souligné, barré, liens) et des **placeholders dynamiques** (`{date}`, `{clipboard}`, `{cursor}`…) ;
- une **icône** choisie dans un petit jeu d'icônes intégré ;
- un **mot-clé** facultatif et unique (`;adr`, `!mail`) ;
- des **tags** facultatifs (`perso`, `travail`) pour filtrer.

### Parcours

1. **Créer** : `> snippet nouveau` / `> snippet new` (ou la ligne « Créer un snippet » de `> snippets`) ouvre l'**éditeur** (section 4), qui reprend la capture de référence : le texte à gauche avec sa barre de mise en forme, nom et icône, mot-clé et tags à droite, `Ctrl+Entrée` pour enregistrer.
2. **Retrouver** : on tape le nom, le mot-clé, un tag ou un morceau du texte dans la barre de Flair, sans préfixe ; les snippets sont mélangés aux autres résultats et classés comme eux. `> snippets` les liste tous.
3. **Utiliser** : `Entrée` **colle** le snippet dans l'application qui avait le focus avant Flair, placeholders remplacés. Si le snippet contient des `{argument}`, Flair demande d'abord leurs valeurs (section 6.4).
4. **Expansion par mot-clé** (facultative, désactivée par défaut, section 8) : taper `;adr` dans n'importe quelle application le remplace par le snippet.

### Actions sur un snippet de la liste

| Touche | Action |
|---|---|
| `Entrée` | Action principale : **coller** dans l'application active (réglage `snippets.primary_action`, `copy` pour copier à la place) |
| `Ctrl+Entrée` | Action secondaire : l'autre (copier si l'action principale colle, et inversement) |
| `Alt+Entrée` | Coller **sans mise en forme** (texte brut), comme `Alt+Entrée` donne la valeur brute d'un calcul |
| `Ctrl+C` | Copier le texte développé (placeholders remplacés) et cacher Flair |
| `Ctrl+E` | Modifier (ouvre l'éditeur) |
| `Ctrl+D` | Dupliquer (ouvre l'éditeur sur une copie « Nom (copie) », sans mot-clé) |
| `Ctrl+Suppr` | Supprimer, avec **un second `Ctrl+Suppr`** pour confirmer (même mécanisme que `> éteindre`). `> annuler` / `> undo` juste après restaure le snippet supprimé |
| `Ctrl+F` | Épingler / désépingler : un snippet épinglé passe en tête de `> snippets`. La barre de favoris reste réservée aux applications |

La ligne sélectionnée affiche l'action de `Entrée` à droite : `↵ Coller` (ou `↵ Copier`). Quand coller est impossible sur la plateforme (section 7.4), l'action principale devient d'elle-même `↵ Copier`, pour que le libellé dise vrai.

Ajoute ces touches au groupe « Snippets » de `> raccourcis` / `> shortcuts`.

---

## 2. Données et stockage

### 2.1 Modèle

```rust
// flair-core/src/snippets/mod.rs
pub struct Snippet {
    pub id: String,            // UUID v4, stable (frecency, références, import)
    pub name: String,          // unique, sans tenir compte de la casse ni des accents
    pub text: String,          // source : sous-ensemble Markdown (section 5) + placeholders (section 6)
    pub keyword: Option<String>,
    pub tags: Vec<String>,     // sans doublon (casse ignorée), dans l'ordre de saisie
    pub icon: SnippetIcon,     // nom Lucide stable, `file-text` par défaut
    pub pinned: bool,
    pub created: i64,          // secondes Unix
    pub updated: i64,
}
```

**Règles de validation** (dans `flair-core`, testées, réutilisées par l'éditeur, l'import et `.flair`) :

| Champ | Règle | Message (exemples FR) |
|---|---|---|
| `name` | 1 à 100 caractères après `trim` ; unique (casse et accents ignorés) | « Donnez un nom au snippet », « Un snippet s'appelle déjà « Adresse pro » » |
| `text` | non vide après `trim` ; **65 535 caractères au plus** (comme Raycast) | « Le snippet est vide », « Texte trop long (70 012 / 65 535 caractères) » |
| `keyword` | 1 à 32 caractères ; ni espace, ni guillemet (`"` `'`), ni accent grave (`` ` ``) ; unique (casse ignorée) ; un mot-clé ne peut pas être le **début** d'un autre (sinon `;a` se déclencherait toujours avant `;adr` en mode immédiat) | « Pas d'espace dans un mot-clé », « Mot-clé déjà utilisé par « Signature » », « ;a est le début de ;adr (Signature) » |
| `tags` | 1 à 32 caractères chacun, sans `#` ni virgule ; 10 au plus | « 10 tags au plus » |

Les placeholders inconnus ou mal formés **n'empêchent pas** l'enregistrement (comme chez Raycast) : l'éditeur les signale (section 4.3) et ils restent du texte tel quel à l'utilisation.

### 2.2 Fichier

- `snippets.json` dans le **dossier de données** (à côté de `favorites.json`), écrit avec `archive::write_atomic`.
- Format versionné, lu de façon tolérante (un snippet invalide est ignoré avec un message dans les logs, sans son texte ; les autres restent) :

```json
{
  "format": 1,
  "snippets": [
    {
      "id": "3f2b9c1e-6d0a-4c1b-9a51-0d6c2f7e8a42",
      "name": "Adresse pro",
      "text": "**Jeanne Martin**\n12 rue des Lilas\n69003 Lyon",
      "keyword": ";adr",
      "tags": ["travail"],
      "icon": "map-pin",
      "pinned": false,
      "created": 1765807200,
      "updated": 1765807200
    }
  ]
}
```

- Un numéro `format` plus récent que celui connu : le fichier n'est **pas** écrasé (on le renomme `snippets.json.newer` avant d'écrire, et on le dit dans les logs), pour ne jamais perdre les snippets d'une version plus récente après un retour arrière.
- Chargé **à la première utilisation** (première requête, `> snippets`, ou démarrage de l'expansion), pas au démarrage de Flair (`PROMPT.md` 3.7). Relu après un import `.flair`.
- **Vie privée** : les snippets contiennent souvent des données personnelles. Jamais de texte de snippet, de valeur du presse-papier ni de frappe clavier dans les logs : seulement des identifiants et des tailles.

### 2.3 Où mettre le code

```
flair-core/src/snippets/
├── mod.rs          Snippet, SnippetIcon, validation
├── store.rs        lecture/écriture de snippets.json, ajout, modification, suppression (+ annulation)
├── markup.rs       sous-ensemble Markdown → arbre → texte brut / HTML (section 5)
├── placeholder.rs  analyse des placeholders → arbre (section 6), sans les évaluer
└── import.rs       JSON compatible Raycast (section 9)
flair-providers/src/snippets/
├── mod.rs          SnippetsProvider (trait Provider)
└── expand.rs       évaluation des placeholders (dates avec `jiff`, `{calculator}` avec le moteur de calcul, horloge injectée)
flair-platform/src/
├── paste.rs        fenêtre cible, retour du focus, Ctrl+V simulé, presse-papier HTML (section 7)
└── expansion/      observation du clavier pour les mots-clés (section 8) : mod.rs, windows.rs, x11.rs
flair-app/src/
├── ui/snippet_editor.rs   l'éditeur (section 4)
├── ui/snippet_args.rs     la saisie des arguments (section 6.4)
└── commands/snippets.rs   `> snippets` et ses sous-commandes
```

`flair-core` reste sans dépendance UI ni OS. L'évaluation des placeholders va dans `flair-providers` parce qu'elle a besoin de `jiff` et du moteur de calcul, qui y sont déjà.

---

## 3. Recherche et commandes

### 3.1 Le provider

- Nouveau `ProviderKind::Snippet`. `rank_bonus` entre `Command` et `App` (par exemple `1.5`) ; ajuste si les tests de classement existants le demandent.
- `id` des résultats : `snippet:<uuid>` (frecency : chaque utilisation est enregistrée comme un lancement).
- **Titre** : le nom. **Sous-titre** : le mot-clé (s'il existe), puis la première ligne non vide du texte **source**, marqueurs de mise en forme retirés, placeholders laissés tels quels, coupée proprement. On **n'évalue pas** les placeholders pendant la frappe (pas de lecture du presse-papier à chaque touche, pas d'UUID gaspillé).
- **Icône** : l'icône du snippet (`IconSource::Builtin`), teintée en `texte secondaire` comme les autres icônes de l'interface.
- **Correspondance** : `nucleo-matcher` sur le nom (poids fort), le mot-clé, les tags et le texte (poids faible : un mot du texte ne doit pas passer devant une application au nom exact). Mot-clé tapé **exactement** : le snippet passe en premier. `#travail` dans la requête filtre sur le tag (`#travail adr`).
- Pas de résultat sur une requête vide (comme les autres sources). Objectif : **< 2 ms pour 5 000 snippets** (bench `criterion` à ajouter à `benches/search.rs`).
- Réglage `providers.snippets = true`.

### 3.2 Actions

Ajoute à `Action` une variante qui porte l'identifiant, pas le texte, car les placeholders s'évaluent **au moment de l'utilisation** :

```rust
Action::Snippet { id: String, mode: SnippetMode } // Paste | Copy | PastePlain
```

`label_id` : `action-paste` / `action-copy`. `ResultItem::copy_text` ne peut pas évaluer le snippet : `Ctrl+C` sur un snippet passe par le même chemin que `SnippetMode::Copy`.

### 3.3 `> snippets`

Mots dans `[commands]` des fichiers de langue (`snippets = ["snippets", "snippet", "extraits"]` en français, `["snippets", "snippet"]` en anglais) et sous-commandes dans `[arguments]` (`new` = `nouveau`, `créer` ; `import`/`export` = `importer`/`exporter` ; `expansion`). Nouvelle catégorie d'aide **Snippets** (`help-cat-snippets`).

| Commande (FR / EN) | Effet |
|---|---|
| `> snippets` | Tous les snippets : épinglés d'abord, puis par frecency, puis par nom. Première ligne : « Créer un snippet ». Filtre flou en tapant (`> snippets adr`), filtre par tag (`> snippets #travail`), `Tab` complète un tag |
| `> snippet nouveau` / `> snippet new` | Ouvre l'éditeur vide |
| `> snippets importer` / `import`, `> snippets exporter` / `export` | Section 9 |
| `> snippets expansion on` / `off` | Raccourci vers `snippets.expansion` (section 8) |
| `> aide snippets` / `> help snippets` | Le guide des placeholders (section 6.6) |

---

## 4. L'éditeur

C'est le premier écran de Flair qui n'est pas une liste de lignes. Il remplace le champ de recherche et la liste, dans la même fenêtre.

### 4.1 Maquette (680 px, comme la fenêtre)

```
╭────────────────────────────────────────────────────────────────────╮
│  ←                                              Guide des snippets │  en-tête, 56 px
├────────────────────────────────────────────────────────────────────┤
│  Snippet                             Nom et icône                  │
│ ╭────────────────────────────────╮  ╭──────────────────────┬─────╮ │
│ │ Bonjour {argument name="nom"}, │  │ Nom du snippet       │ ▤ ⌄ │ │
│ │                                │  ╰──────────────────────┴─────╯ │
│ │ Voici le **compte rendu** du   │  Mot-clé                        │
│ │ {date format="d MMMM"}.        │  ╭────────────────────────────╮ │
│ │ {cursor}                       │  │ Mot-clé                    │ │
│ │                                │  ╰────────────────────────────╯ │
│ │                                │  Tags                           │
│ │ ────────────────────────────── │  ╭────────────────────────────╮ │
│ │ B  I  U  S  ⛓  │  Tx       {}  │  │ Tags                     ⌄ │ │
│ ╰────────────────────────────────╯  ╰────────────────────────────╯ │
│  Ajoutez des {placeholders dynamiques} pour le texte              │
│  copié, la date du jour…                                           │
├────────────────────────────────────────────────────────────────────┤
│  ▤  Créer un snippet                         Enregistrer  Ctrl  ↵  │  pied, 40 px
╰────────────────────────────────────────────────────────────────────╯
```

- **Hauteur fixe** : `design::max_window_height()`, pour que la fenêtre ne saute pas pendant la saisie. L'en-tête a la hauteur du champ de recherche (`INPUT_HEIGHT`), à la même place.
- **Deux colonnes** : texte à gauche (un peu plus large), champs à droite. Toutes les valeurs (marges, écart entre colonnes, hauteur des champs, rayon des champs, hauteur de la barre d'outils, hauteur du pied) sont des constantes **dans `design.rs`**, sur la grille de 4 px, ajoutées au test `dimensions_follow_the_4px_grid`.
- Libellés des champs (`Snippet`, `Nom et icône`, `Mot-clé`, `Tags`) en `texte secondaire`, 12 px, poids moyen. Textes d'exemple des champs vides en `texte discret`. Champs : fond `survol`, bordure `bordure`, bordure `accent` quand le champ a le focus.
- **En-tête** : flèche retour (Lucide `arrow-left`) à gauche ; à droite « Guide des snippets », souligné, en `texte secondaire`, qui ouvre le guide des placeholders (section 6.6) **dans Flair**, sans site web.
- **Sous le texte** : « Ajoutez des {placeholders dynamiques} pour le texte copié, la date du jour… » en `texte secondaire` ; `{placeholders dynamiques}` est en `accent` et ouvre le sélecteur de placeholders (section 4.4).
- **Pied** : à gauche l'icône du snippet et « Créer un snippet » (ou « Modifier le snippet ») ; à droite « Enregistrer » suivi des touches `Ctrl` `↵` dessinées comme de petites touches (bordure `bordure`, texte `texte secondaire`). Les messages d'erreur et de confirmation s'affichent à la place du texte de gauche, en `accent` (« Échap à nouveau pour abandonner les modifications »).
- Au titre « Snippet » de la capture correspond le libellé de la colonne de gauche ; le violet de Raycast devient la couleur `accent` du thème.

**Écarts assumés avec `PROMPT.md` section 7** (« pas de bouton visible, pas de barre de statut ») : l'éditeur est un formulaire, pas la barre de recherche. La flèche retour, la barre de mise en forme, le lien du guide et le pied sont visibles, comme sur la capture de référence. Tout le reste de la règle tient : 3 couleurs et jetons uniquement, icônes Lucide au trait, pas de rouge ni de vert, et **tout est faisable au clavier** (chaque bouton a son raccourci).

### 4.2 Le champ de texte

- Widget `iced::widget::text_editor` (Iced 0.14). Il n'affiche que du texte : **pas d'édition WYSIWYG**. Le texte est édité sous sa forme source (section 5), et un **surligneur** (`highlight_with` + un `text::Highlighter` maison) le rend lisible :
  - marqueurs de mise en forme (`**`, `*`, `++`, `~~`, `[`, `](…)`) en `texte discret` ;
  - texte en gras en Inter semi-gras ; les autres styles ne peuvent pas être rendus par `Format` d'Iced 0.14 (couleur et police seulement) : leurs marqueurs suffisent ;
  - **placeholders valides en `accent`**, accolades comprises ; un placeholder invalide reste en couleur de texte normale (comme Raycast, qui ne colore que les placeholders valides).
- Raccourcis interceptés avec `key_binding` (`Binding::Custom`) :

| Touche | Bouton | Effet |
|---|---|---|
| `Ctrl+B` | **B** | Gras : entoure la sélection de `**` (ou les retire si elle est déjà en gras) |
| `Ctrl+I` | *I* | Italique, `*` |
| `Ctrl+U` | U | Souligné, `++` |
| `Ctrl+Maj+X` | S | Barré, `~~` |
| `Ctrl+K` | lien | Sélection = adresse (`https://…`) : `[adresse](adresse)` ; sinon `[sélection]()` avec le curseur entre les parenthèses |
| `Ctrl+Espace` | Tx | Retire toute la mise en forme de la sélection, comme dans Word (garde les placeholders). Si le raccourci global de Flair est lui-même `Ctrl+Espace`, seul le bouton marche |
| `Ctrl+Maj+P` | `{}` | Ouvre le sélecteur de placeholders (section 4.4) |
| `Ctrl+Z` / `Ctrl+Maj+Z` | | Annuler / rétablir |

  Les lettres sont lues comme **touches logiques** (comme `Ctrl+F` aujourd'hui) : `Ctrl+Z` marche là où le Z est imprimé, en AZERTY comme en QWERTY. Sans sélection, un bouton de style insère la paire de marqueurs et place le curseur au milieu. Le `text_editor` d'Iced 0.14 **n'a pas d'annulation** : garde une pile d'états (100 au plus, un état par groupe de frappes, regroupées par mot) dans l'état de l'éditeur.
- Icônes de la barre : Lucide `bold`, `italic`, `underline`, `strikethrough`, `link`, `remove-formatting`, `braces`, ajoutées à `assets/ui-icons/` (licence ISC déjà en place), en `texte secondaire`, `texte` au survol. Un séparateur vertical `bordure` entre le lien et « effacer la mise en forme », comme sur la capture.
- Taper `{` propose les placeholders (même liste que le sélecteur, filtrée par ce qui suit l'accolade) ; `Échap` ferme la proposition sans rien insérer.
- Un compteur discret « 70 012 / 65 535 » n'apparaît qu'au-delà de 90 % de la limite.

### 4.3 Les champs de droite

- **Nom et icône** : champ texte et, à droite dans le même cadre, l'icône choisie et un chevron. Le bouton (ou `Alt+↓` dans le champ du nom) ouvre une **grille d'icônes** sous le champ, par-dessus la colonne : environ 30 icônes Lucide choisies (`file-text` par défaut, `mail`, `at-sign`, `phone`, `map-pin`, `user`, `building-2`, `calendar`, `clock`, `code`, `terminal`, `link`, `globe`, `message-square`, `pen-line`, `hash`, `briefcase`, `house`, `heart`, `star`, `smile`, `clipboard`, `braces`, `sparkles`, `list-checks`, `quote`, `languages`, `receipt`, `bug`, `book-open`). Flèches pour naviguer, `Entrée` pour choisir, `Échap` pour fermer ; on peut filtrer en tapant le nom de l'icône (noms FR et EN dans les traductions). Les SVG sont intégrés au binaire comme les icônes actuelles (`assets.rs`).
- **Mot-clé** : champ texte, validé à la frappe (section 2.1).
- **Tags** : champ à sélection multiple. Les tags choisis s'affichent en petites pastilles (fond `sélection`, texte `texte`) dans le champ ; s'ils débordent, « +2 ». En tapant, une liste des tags existants filtrée par recherche floue s'ouvre sous le champ, avec en dernier « Créer le tag « xyz » » ; `Entrée` ajoute, `Retour arrière` dans le champ vide retire le dernier tag, `Échap` ferme la liste.
- Sous les champs, en `texte secondaire`, les avertissements qui n'empêchent pas d'enregistrer : « 2 placeholders non reconnus : {foo}, {date locale="xx"} », « 2 {cursor} : seul le premier compte », « {snippet name="Signature"} : ce snippet n'existe pas ».

### 4.4 Sélecteur de placeholders

Liste flottante au-dessus du champ de texte (même style que la liste de résultats : 40 px par ligne, sélection `sélection`), une ligne par placeholder du catalogue (section 6.6) avec son nom, une description courte et un exemple de valeur calculé à l'instant (`{date}` → `15/12/2026`). `Entrée` insère la forme de base au curseur (`{date}`), `Tab` insère une forme avec ses options courantes (`{date format="yyyy-MM-dd"}`) et sélectionne la valeur à remplacer. Pour `{snippet}`, la liste propose les autres snippets par nom.

### 4.5 Clavier et comportement de la fenêtre

| Touche | Effet |
|---|---|
| `Ctrl+Entrée` | Enregistrer. Valide d'abord : la première erreur s'affiche dans le pied (en `accent`), le focus va au champ fautif, rien n'est écrit. Sinon : écrit, puis revient à la liste d'où on venait (`> snippets` ou la recherche) avec le snippet sélectionné |
| `Tab` / `Maj+Tab` | Champ suivant / précédent : texte → nom → icône → mot-clé → tags. `Tab` n'insère donc pas de tabulation dans le texte (on peut en coller une) |
| `Échap` | Ferme d'abord ce qui est ouvert (liste de tags, grille d'icônes, sélecteur). Sinon revient en arrière ; s'il y a des modifications, il faut un **second `Échap`** (« Échap à nouveau pour abandonner les modifications ») |
| Clic sur `←` | Comme `Échap` |

- **Perte du focus** : Flair se cache comme d'habitude, mais le **brouillon est gardé en mémoire**. Au prochain affichage, Flair rouvre l'éditeur sur le brouillon, curseur et sélection compris. Le brouillon est perdu seulement si on l'abandonne, si on enregistre, ou si Flair quitte.
- La libération de la mémoire après masquage (`resources.trim_memory_after`) ne doit pas jeter le brouillon.
- Modifier (`Ctrl+E`) ouvre l'éditeur pré-rempli ; le pied dit « Modifier le snippet » et `updated` change à l'enregistrement. Si le nom change, les `{snippet name="…"}` des autres snippets qui le citaient sont mis à jour **dans la même écriture** (et le pied le dit : « 2 snippets mis à jour »).

---

## 5. Mise en forme

### 5.1 Syntaxe (sous-ensemble Markdown propre à Flair)

| Style | Source | HTML collé |
|---|---|---|
| Gras | `**texte**` | `<b>` |
| Italique | `*texte*` | `<i>` |
| Souligné | `++texte++` | `<u>` |
| Barré | `~~texte~~` | `<s>` |
| Lien | `[texte](https://exemple.fr)` | `<a href="…">` |
| Caractère littéral | `\*`, `\{`, `\\` … | le caractère |

- Les styles peuvent s'imbriquer (`**gras *et italique***`). Un marqueur sans partenaire reste du texte.
- Liens : seuls `http://`, `https://` et `mailto:` sont acceptés. Autre schéma (`javascript:`, `file:`…) : le lien n'est pas reconnu, le texte reste tel quel.
- Pas de titres, de listes, de code ni d'images : ce n'est pas un éditeur de documents. Les sauts de ligne sont gardés tels quels.

### 5.2 Analyse et rendu

- `markup.rs` découpe d'abord les **placeholders** (section 6), traités comme des éléments opaques, puis la mise en forme autour. Conséquences voulues : la valeur d'un placeholder est toujours du **texte littéral** (un `{clipboard}` qui contient `**` ne met rien en gras) ; un placeholder peut être dans un lien, y compris dans son adresse (`[ticket](https://suivi.exemple.fr/{argument name="n°"})`).
- Deux rendus :
  - **texte brut** : marqueurs retirés ; un lien donne `texte (adresse)`, ou l'adresse seule si le texte est l'adresse ;
  - **HTML** : fragment minimal, tout le texte échappé (`<`, `>`, `&`, `"`), sauts de ligne en `<br>`. Un placeholder dans l'adresse d'un lien est **encodé pour une URL** (`percent-encode`) sauf avec le modificateur `raw`.
- Un snippet **sans mise en forme** est collé en texte seul. Avec mise en forme : le presse-papier reçoit **à la fois** le HTML et le texte brut ; l'application cible prend ce qu'elle sait lire.
- Tests : tableau `source → texte brut / HTML`, imbrications, marqueurs orphelins, échappements, liens refusés ; `proptest` : l'analyse ne panique jamais et `rendu brut` ne contient jamais de marqueur reconnu.

---

## 6. Placeholders dynamiques

### 6.1 Syntaxe

```
{nom}
{nom option="valeur" option=valeur}
{nom option="valeur" | modificateur | modificateur}
```

- Noms et options en minuscules, sensibles à la casse. Valeurs entre guillemets droits (`\"` pour un guillemet) ou sans guillemets si elles n'ont pas d'espace.
- Une accolade qui ne forme pas un placeholder valide reste du texte. `\{` écrit une accolade littérale.
- L'analyse (`flair-core/src/snippets/placeholder.rs`) produit un arbre et la liste des problèmes (inconnu, option inconnue, valeur invalide, modificateur inconnu), avec leur position, pour le surligneur et les avertissements de l'éditeur. Elle ne panique jamais (`proptest`).

### 6.2 Placeholders pris en charge

Exemples calculés avec l'horloge fixée au **mardi 15 décembre 2026, 14h05, Europe/Paris**, `date_format = dmy`, interface en français (puis en anglais).

| Placeholder | Valeur | Exemple |
|---|---|---|
| `{clipboard}` | Dernier **texte** copié ; vide si le presse-papier est vide ou ne contient pas de texte | `{clipboard \| trim}` |
| `{snippet name="…"}` | Le contenu d'un autre snippet (nom, casse ignorée), **mise en forme comprise**, ses placeholders évalués. Un seul niveau : un `{snippet}` dans le snippet cité donne une chaîne vide (et un avertissement dans l'éditeur). Son `{cursor}` est ignoré | `{snippet name="Signature"}` |
| `{cursor}` | Position du curseur après le collage (section 7.3). Un seul par snippet, les suivants sont ignorés. Retiré sans effet pour une copie | `Bonjour {cursor},` |
| `{date}` | Date | `15/12/2026` · EN `15/12/2026` (suit `date_format`) |
| `{time}` | Heure, au format des résultats de Flair | `14h05` · EN `14:05` |
| `{datetime}` | Date et heure | `15/12/2026 14h05` · EN `15/12/2026 14:05` |
| `{day}` | Jour de la semaine | `mardi` · EN `Tuesday` |
| `{uuid}` | UUID v4 aléatoire, en minuscules, nouveau à chaque utilisation | `9b2e…` |
| `{argument}` | Valeur demandée avant le collage (section 6.4) | `{argument name="prénom" default="Camille"}` |
| `{calculator expression="…"}` | Résultat principal de la calculatrice de Flair, tel qu'il s'affiche (langue de l'interface). L'expression peut contenir d'autres placeholders, évalués d'abord (`{calculator expression="{argument name=HT} * 1,2"}`). Expression sans résultat : chaîne vide | `{calculator expression="15% de 240"}` → `36` |

La documentation de Raycast ne donne pas la syntaxe exacte de `{calculator}` : la forme `expression="…"` est un choix de Flair, cohérent avec les autres options.

**Options des dates** (`{date}`, `{time}`, `{datetime}`, `{day}`) :

- `offset` : décalages signés séparés par des espaces, sans espace après le signe. Unités **sensibles à la casse** : `m` minutes, `h` heures, `d` jours, `M` mois, `y` années. `{date offset="+2y +5M"}`, `{time offset="+3h +30m"}`, `{day offset=-3d}`. Calcul calendaire avec `jiff` dans le fuseau local (31 janvier `+1M` = 28 février, passage à l'heure d'été correct).
- `format` : motif Unicode (le même style que Raycast), lettres sensibles à la casse, texte littéral entre apostrophes (`''` pour une apostrophe). Lettres prises en charge : `yyyy` `yy` `M` `MM` `MMM` `MMMM` `d` `dd` `E` `EEE` `EEEE` `H` `HH` `h` `hh` `m` `mm` `s` `ss` `S` `SS` `SSS` `a` `Z` `ZZZZZ`. Une autre lettre rend le placeholder invalide. Noms des mois et des jours : ceux de la calculatrice dans la langue de l'interface (`calc::temporal::Names`). `{date format="yyyy-MM-dd" offset="+3M -5d"}`, `{date format="EEEE d MMMM 'à' HH'h'mm"}` → `mardi 15 décembre à 14h05`.
- `locale` : `fr` et `en` seulement (les langues d'interface de Flair), avec région facultative (`fr-FR`, `fr-CA`, `en-US`, `en-GB`) et l'extension `-u-hc-h23` / `-u-hc-h12` pour le format de l'heure. `en-US` : `12/15/2026`, `2:05 PM`. Une autre langue rend le placeholder invalide. `format` et `locale` ensemble : invalide (comme Raycast).

### 6.3 Modificateurs

Chaînés de gauche à droite avec `|`, sur tous les placeholders : `{clipboard | trim | uppercase}`.

| Modificateur | Effet |
|---|---|
| `uppercase`, `lowercase` | Casse (Unicode, `é` → `É`) |
| `trim` | Retire les espaces et sauts de ligne au début et à la fin |
| `percent-encode` | Encode pour une URL (UTF-8, comme la recherche web de Flair) |
| `json-stringify` | Rend la valeur sûre dans une chaîne JSON (guillemets, `\n`, caractères de contrôle échappés, sans les guillemets extérieurs) |
| `raw` | Désactive la mise en forme par défaut : dans un snippet, seulement l'encodage automatique dans l'adresse d'un lien (section 5.2) ; sinon sans effet |

### 6.4 Arguments

- Chaque `{argument}` demande une valeur avant le collage. Pas de limite au nombre d'arguments distincts : l'écran de saisie en fait une liste qui défile.
- `name` partage la valeur entre plusieurs placeholders (`{argument name="client"}` deux fois = une seule question). Sans `name`, chaque `{argument}` est une question à part (« Argument 1 », « Argument 2 »).
- `default` rend l'argument facultatif. Sans `default`, il est obligatoire.
- `options="poli, neutre, familier"` : choix dans une liste fermée (virgules, espaces autour retirés).
- **Écran de saisie** (`ui/snippet_args.rs`) : quand on active un snippet qui a des arguments, il se présente comme la recherche : l'en-tête (à la place du champ) montre l'icône et le nom du snippet, et `Ctrl+↵` avec l'action ; la liste a **une ligne par argument** (son nom à gauche, son champ à droite, la valeur par défaut en `texte discret`), au-delà de 6 lignes elle défile. Les choix d'un argument à `options` s'affichent en lignes plus basses sous lui quand il a le focus (en tapant, on les filtre). Sous la liste, l'**aperçu en direct** du texte développé (texte brut, premières lignes). `↑` / `↓` passent d'une ligne à l'autre, choix compris ; `Tab` / `Maj+Tab` d'un argument à l'autre. `Entrée` prend le choix sélectionné et passe à l'argument suivant ; sur le dernier, il colle (ou copie, selon l'action qui a ouvert l'écran). `Ctrl+Entrée` colle depuis n'importe quelle ligne. Un argument obligatoire vide garde l'écran ouvert, met le focus dessus et l'indique en `accent`. `Échap` revient à la recherche.
- Les arguments sont évalués **en premier**, puis les autres placeholders, puis le texte est rendu.

### 6.5 Ordre d'évaluation et sécurité

1. Analyse (une fois, mise en cache par snippet et invalidée à la modification).
2. Arguments (écran 6.4, ou valeurs par défaut).
3. `{snippet}` (un niveau), puis les autres placeholders, puis les modificateurs.
4. Rendu brut et HTML (section 5), position du `{cursor}`.

L'évaluation tourne **hors du thread de l'interface**, avec un délai maximal (50 ms, comme la calculatrice) ; au-delà, l'élément en cause donne une chaîne vide et un message dans les logs. Taille du texte développé bornée (1 Mo) : un `{clipboard}` énorme est tronqué, pas collé en entier. Aucun placeholder n'exécute de commande, ne lit de fichier ni n'accède au réseau, sauf `{calculator}` qui peut utiliser les taux de change en cache comme la calculatrice.

**Horloge injectée** : réutilise le trait `Clock` de `calc` pour que les tests soient déterministes.

### 6.6 Catalogue et guide

Les placeholders, leurs options, modificateurs, descriptions FR/EN et exemples sont décrits **une seule fois**, dans un catalogue (comme le registre des réglages). En sont générés : le sélecteur de l'éditeur, la proposition après `{`, le surligneur, le **guide** (« Guide des snippets » et `> aide snippets` : une ligne par placeholder, `Entrée` affiche la syntaxe complète et les exemples) et la section du `README`. Un test vérifie que chaque placeholder a une description et un exemple dans les deux langues.

---

## 7. Coller dans l'application active

### 7.1 La fenêtre cible

Au moment où Flair s'affiche (raccourci, `--toggle`, icône de notification), il note la fenêtre qui avait le focus :
- Windows : `GetForegroundWindow()` **avant** de prendre le premier plan ;
- X11 : `_NET_ACTIVE_WINDOW` de la fenêtre racine.

### 7.2 Séquence de collage

1. Évaluer le snippet (section 6.5).
2. Sauvegarder le contenu **texte** actuel du presse-papier, si `snippets.restore_clipboard` (défaut `true`).
3. Écrire le snippet dans le presse-papier : texte brut, et HTML s'il a une mise en forme. Iced n'écrit que du texte : ajoute la crate **`arboard`** (`set_html(html, Some(texte_brut))`). Sous Linux, le presse-papier X11 n'existe que tant que son propriétaire répond : garde **une seule** instance `arboard::Clipboard`, vivante pendant toute la vie de Flair, sur un thread dédié. Dans une session Wayland, passe par XWayland comme la fenêtre de Flair (XWayland synchronise les deux presse-papiers).
4. Cacher Flair et rendre le focus à la fenêtre cible (Windows : `SetForegroundWindow`, autorisé puisque Flair est au premier plan ; X11 : `_NET_ACTIVE_WINDOW` en message client).
5. Après `snippets.paste_delay` millisecondes (**un seul** réveil différé, comme `trim_memory_after`, jamais une boucle d'attente), simuler `Ctrl+V` :
   - Windows : `SendInput` (fonctionnalité `Win32_UI_Input_KeyboardAndMouse` déjà activée) ;
   - X11 : extension XTEST par `x11rb` (passer la fonctionnalité `xtest` des dépendances de développement aux dépendances normales de `flair-platform`). Les terminaux X11 connus (`WM_CLASS` : gnome-terminal, konsole, xfce4-terminal, tilix, terminator, alacritty, kitty, wezterm…) reçoivent `Ctrl+Maj+V`. xterm n'a pas de raccourci de collage du presse-papier par défaut : copier seulement.
   - Les modificateurs encore enfoncés (le `Ctrl` de `Ctrl+Entrée`) sont relâchés virtuellement avant, sinon l'application recevrait `Ctrl+Maj+V` par erreur.
6. `{cursor}` : envoyer `←` autant de fois qu'il y a de caractères (au sens du texte collé, un saut de ligne compte pour un) entre le `{cursor}` et la fin. Au-delà de 2 000, on ne déplace pas le curseur (et on le note dans les logs).
7. Restaurer l'ancien presse-papier environ 500 ms plus tard (second et dernier réveil différé), **seulement** s'il contenait du texte et si le presse-papier contient toujours le snippet (Windows : `GetClipboardSequenceNumber` ; X11 : comparer le contenu). Sinon, ne rien toucher.

`Copier` (`SnippetMode::Copy`) fait les étapes 1, 3 et 4 seulement, sans restauration, `{cursor}` retiré. `Coller sans mise en forme` écrit seulement le texte brut.

### 7.3 Garde-fous

- La fenêtre cible a disparu, ou c'est Flair lui-même : copier seulement, et l'action affichée était déjà `↵ Copier`.
- Fenêtre cible élevée (administrateur) et Flair non élevé : Windows bloque `SendInput` (UIPI) **sans le signaler** (ni la valeur de retour ni `GetLastError` ne l'indiquent). Vérifier **avant** : ouvrir le processus de la fenêtre cible (`PROCESS_QUERY_LIMITED_INFORMATION`) et comparer son niveau d'intégrité (`TokenIntegrityLevel`) à celui de Flair. S'il est plus haut : copier seulement, sans restauration, et le dire dans une ligne de Flair au prochain affichage (« Collage impossible dans une application lancée en administrateur : le snippet est copié »).
- Un snippet développé est toujours **aussi** utilisable en copie : en cas d'échec du collage, l'utilisateur peut faire `Ctrl+V` lui-même.

### 7.4 Wayland

Wayland ne permet pas à une application de simuler des touches ni de connaître la fenêtre active. Dans une session Wayland (`flair_platform::window::is_wayland_session()`, y compris quand la fenêtre de Flair passe par XWayland, puisque l'application cible est souvent native Wayland) :
- l'action principale devient **Copier** (`↵ Copier`), et le guide l'explique en une ligne ;
- ne pas essayer XTEST à l'aveugle.

**Plus tard, en option** (à ne pas faire dans ces jalons, mais à garder possible) : le portail XDG **RemoteDesktop** (`NotifyKeyboardKeycode`) permet de simuler `Ctrl+V` sous GNOME et KDE après une autorisation (persistante avec un jeton de restauration).

---

## 8. Expansion par mot-clé (facultative)

Taper le mot-clé d'un snippet dans n'importe quelle application le remplace par le snippet développé.

### 8.1 Pourquoi elle est désactivée par défaut

Pour reconnaître un mot-clé, Flair doit **voir chaque frappe** du système, même caché. C'est contraire à l'objectif « aucun réveil sans événement extérieur » de `PROMPT.md` section 3 : chaque touche tapée ailleurs réveille un thread de Flair. Donc :
- `snippets.expansion = false` par défaut. Au premier enregistrement d'un snippet avec mot-clé, le pied de l'éditeur propose une fois « Expansion des mots-clés désactivée : > snippets expansion on » ;
- l'observation du clavier ne démarre que si `snippets.expansion = true` **et** qu'au moins un snippet a un mot-clé. Elle s'arrête dès que ce n'est plus le cas ;
- les frappes observées ont **leur propre compteur** dans `flair --stats` (« Expansion : 12 840 frappes observées, 3 expansions »). Le compteur de réveils existant ne les compte pas, pour que le critère « 0 réveil fenêtre cachée » reste vérifiable quand l'expansion est désactivée ; le README explique la différence ;
- traitement d'une frappe : **< 20 µs** (mesuré avec `criterion` sur l'automate de reconnaissance), aucune allocation dans le cas courant.

### 8.2 Reconnaissance

- Tampon circulaire des derniers caractères tapés, de la longueur du plus long mot-clé, **jamais écrit nulle part ni journalisé**. Il est vidé à chaque changement de fenêtre active, clic de souris, touche de navigation (flèches, `Origine`, `Fin`, `Page`), `Échap`, `Entrée` et raccourci avec `Ctrl`, `Alt` ou `Win`.
- `Retour arrière` retire le dernier caractère du tampon.
- Correspondance avec un automate construit à partir des mots-clés (recherche de suffixe), reconstruit quand les snippets changent.
- `snippets.expansion_mode` :
  - `immediate` (défaut) : dès que le dernier caractère du mot-clé est tapé ;
  - `after_delimiter` : après un délimiteur (espace, tabulation, `Entrée`, ponctuation `. , ; : ! ? ) ] }`), qui est **gardé** après le snippet ;
  - `after_delimiter_discard` : pareil, mais le délimiteur est supprimé.
- `snippets.expand_within_words = false` : le mot-clé ne se déclenche que s'il est en début de mot (précédé d'un délimiteur, ou tampon vide).
- Casse : le mot-clé doit correspondre exactement à la casse (`;Adr` ne déclenche pas `;adr`). Simple et prévisible ; à revoir seulement si c'est demandé.
- Applications exclues : `snippets.excluded_apps` (noms de processus sous Windows sans `.exe`, `WM_CLASS` sous X11, casse ignorée). Par défaut : `["keepassxc", "keepass", "1password", "bitwarden"]` (gestionnaires de mots de passe, comme l'exclusion de 1Password par défaut chez Raycast). Ajouter ou retirer avec `> config snippets.excluded_apps ajouter …` (liste du registre).

### 8.3 Remplacement

1. Suspendre l'observation (nos propres touches simulées ne doivent pas être relues).
2. Envoyer `Retour arrière` × longueur du mot-clé (+ 1 pour le délimiteur en mode `after_delimiter_discard`).
3. Si le snippet a des arguments sans valeur par défaut : afficher Flair sur l'écran de saisie (section 6.4), puis coller dans l'application d'où vient le mot-clé. Sinon, coller directement (section 7.2, étapes 1 à 7, sans cacher ni afficher Flair).
4. Remettre l'observation en route, tampon vide.

### 8.4 Plateformes

- **Windows** : **Raw Input** (`RegisterRawInputDevices` avec `RIDEV_INPUTSINK` sur une fenêtre message-only, thread dédié bloqué sur `GetMessageW`). Contrairement à un hook `WH_KEYBOARD_LL`, Raw Input n'est pas dans la chaîne des frappes : Flair ne peut ni ralentir ni bloquer la saisie du système, et Windows ne le retire pas silencieusement en cas de lenteur. Traduction en caractères avec `ToUnicodeEx` et la disposition du clavier de la fenêtre active (`GetKeyboardLayout` de son thread), en passant le drapeau qui **ne modifie pas l'état des touches mortes** (bit 2 de `wFlags`, Windows 10 1607 et plus), sinon `^` puis `e` ne donnerait plus `ê` dans l'application. Les entrées simulées (`hDevice` nul) sont ignorées : à vérifier sur un vrai Windows.
- **X11** : extension **RECORD** (`x11rb`, fonctionnalité `record`) sur une connexion dédiée, thread bloqué sur la réception ; traduction avec l'état XKB (fonctionnalité `xkb` déjà utilisée). Fenêtre active et `WM_CLASS` lus à chaque changement de focus (événement `PropertyNotify` sur `_NET_ACTIVE_WINDOW`), pas à chaque frappe.
- **Wayland** : **pas d'expansion**. Aucun protocole ne permet à une application ordinaire de voir les frappes des autres (il faudrait lire `/dev/input` avec des droits élevés : refusé pour Flair). Sous GNOME avec XWayland, RECORD ne verrait que les applications X11 : ne pas le proposer non plus. `> snippets expansion on` dans une session Wayland répond par une ligne qui l'explique et n'active rien.

[espanso](https://github.com/espanso/espanso) (expanseur de texte en Rust) suit la même approche (Raw Input sous Windows, RECORD sous X11) et peut servir de référence pour les cas limites, **sans copier son code** : il est sous GPL-3.0, Flair sous MIT / Apache-2.0.

---

## 9. Import, export et `.flair`

### 9.1 Fichier `.flair`

- Nouveau fichier `data/snippets.json` (même contenu que le fichier du dossier de données) dans l'export **Tout**. **Pas** dans « Réglages seulement », qui sert à partager : les snippets contiennent souvent des données personnelles (adresses, numéros).
- `archive.rs` : nouveau `Slot::Snippets`, validé comme à la main (section 2.1). Les anciennes versions de Flair ignorent déjà les chemins inconnus d'une archive avec un avertissement : `FORMAT` reste à `1`. Vérifie-le avec un test qui lit une archive contenant `data/snippets.json` avec le lecteur actuel.
- Résumé d'import : « … favoris, 24 snippets ».
- Import **Tout remplacer** : les snippets du fichier remplacent les actuels. Import **Ajouter** (aujourd'hui « Ajouter les thèmes et lexiques seulement », à renommer « Ajouter les thèmes, lexiques et snippets ») : fusion selon les règles de 9.2.
- Tests : aller-retour export/import identique ; « Réglages seulement » sans snippets ; snippet invalide ignoré et signalé.

### 9.2 JSON compatible Raycast

> **Non fait** (décision du 16/12/2026) : `> export` « Tout » contient déjà tous les snippets, avec leurs tags et icônes. À reprendre si l'échange avec Raycast est demandé. Les règles de fusion ci-dessous servent à l'import `.flair` « Ajouter ».

- `> snippets importer` : boîte native « Ouvrir » (`rfd`, filtre `*.json`), même gestion de la boîte de dialogue que `> import` (Flair ne se cache pas, `dialog_open`). Format Raycast : un tableau d'objets `name` (obligatoire), `text` (obligatoire), `keyword` (facultatif). Les champs `tags` (tableau de textes) et `icon` sont aussi lus s'ils existent ; tout autre champ est ignoré.
- Avant d'écrire, un résumé (« 32 snippets à importer : 3 déjà présents ignorés, 2 mots-clés déjà pris retirés ») et `Entrée` pour confirmer. Règles (celles de Raycast) : un snippet identique (même nom et même texte) est ignoré ; même nom avec un autre texte → renommé `Nom (2)` ; mot-clé déjà pris, invalide ou début d'un autre mot-clé (section 2.1) → importé **sans** mot-clé. Sauvegarde `.flair` automatique avant, `> annuler` juste après revient en arrière.
- Mêmes protections que `.flair` : 10 Mo au plus, JSON validé, textes limités à 65 535 caractères, rien n'est écrit avant que tout le fichier soit lu et vérifié.
- `> snippets exporter` : boîte native « Enregistrer sous », `flair-snippets-<date>.json`, **exactement** le format Raycast (`name`, `text`, `keyword` s'il existe), pour que le fichier s'importe dans Raycast. Les tags et icônes ne sont gardés que par `.flair`. La mise en forme reste sous sa forme source (`**gras**`).

---

## 10. Hors périmètre (Raycast)

À **ne pas** reproduire :
- tout ce qui passe par les **extensions** Raycast, dont `{browser-tab}` (il demande l'extension de navigateur) ;
- tout ce qui dépend de l'**abonnement Pro**, des **équipes** (snippets partagés, choix « Organisation ») ou de la **synchronisation cloud** (déjà hors périmètre de Flair) ;
- les placeholders réservés aux commandes IA et aux Quicklinks : `{selection}`, et les commandes IA elles-mêmes ;
- `{clipboard offset=N}` avec `N > 0` : il demande un historique du presse-papier, que Flair n'a pas. `offset=0` est accepté ; plus grand, le placeholder est invalide. À activer le jour où une source « historique du presse-papier » existera (prévue dans l'architecture de `PROMPT.md`) ;
- l'import direct depuis TextExpander, aText, Espanso, PhraseExpress ou Alfred, et les remplacements de texte de macOS ;
- les réglages de Raycast propres à macOS (« Override System Snippets ») et le son de fin d'expansion ;
- les réglages fins « Injection Delay » et « Response Time » : remplacés par le seul `snippets.paste_delay`.

---

## 11. Réglages

À ajouter au **registre** (`settings/registry.rs`) et à `Config`, avec noms, descriptions et alias FR/EN. Tout se règle donc aussi avec `> config`. Pas de migration de config nécessaire (nouvelle section avec valeurs par défaut) : vérifie-le avec les tests de migration existants avant de toucher à `CONFIG_VERSION`.

```toml
[providers]
snippets = true                    # rechercher dans les snippets

[snippets]
primary_action = "paste"           # paste | copy : action de Entrée (copy forcé sous Wayland)
restore_clipboard = true           # remettre l'ancien texte du presse-papier après un collage
paste_delay = 50                   # ms entre le retour du focus et Ctrl+V (0 à 1000)
expansion = false                  # remplacer les mots-clés tapés dans les autres applications
expansion_mode = "immediate"       # immediate | after_delimiter | after_delimiter_discard
expand_within_words = false        # déclencher aussi au milieu d'un mot
excluded_apps = ["keepassxc", "keepass", "1password", "bitwarden"]
```

Raccourcis de commande : `> snippets expansion on|off` (vers `snippets.expansion`).

---

## 12. Dépendances

Justifie chaque ajout dans le résumé du jalon, avec sa version (vérifie la dernière sur crates.io) :
- **`arboard`** : presse-papier HTML + texte (Windows `CF_HTML`, X11 et Wayland). Iced n'écrit que du texte ;
- **`uuid`** (fonctionnalité `v4`) pour les identifiants et `{uuid}` ;
- `x11rb` : fonctionnalités `xtest` (déplacée en dépendance normale) et `record` ;
- `windows` : fonctionnalités nécessaires à Raw Input, au presse-papier (`GetClipboardSequenceNumber`) et à la fenêtre active ;
- icônes Lucide supplémentaires (SVG, licence ISC déjà présente).

Rien d'autre sans le justifier. Pas de moteur Markdown complet (`pulldown-cmark`…) : le sous-ensemble de la section 5 tient en un petit analyseur testé.

---

## 13. Jalons

Chaque jalon se termine comme dans `PROMPT.md` : compilation sur les deux cibles, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `README` à jour (nouvelle section « Snippets »), court résumé de ce qui est fait et de ce qui reste.

1. **S1 — Données et recherche** : `Snippet`, validation, `snippets.json` (tolérant, écriture atomique), `SnippetsProvider` (classement, mot-clé exact, `#tag`), `ProviderKind::Snippet`, `Action::Snippet`, copie en texte brut (placeholders laissés tels quels à ce stade), `> snippets` (liste, filtres, épingler, supprimer avec confirmation et `> annuler`), réglages du registre, traductions, mots des commandes, `.flair` (`data/snippets.json`). Pour tester sans éditeur : un fichier `snippets.json` écrit à la main.
2. **S2 — Mise en forme** : `markup.rs` (analyse, texte brut, HTML), presse-papier HTML avec `arboard`, `Alt+Entrée` en texte brut. Tableau de tests et `proptest`.
3. **S3 — Éditeur** : écran complet de la section 4 (sans le surligneur des placeholders ni le sélecteur, qui arrivent en S4) : colonnes, barre de mise en forme et ses raccourcis, annulation, icônes, tags, validation, `Ctrl+Entrée`, `Échap` avec confirmation, brouillon gardé quand Flair se cache, `Ctrl+E` / `Ctrl+D`, renommage qui met à jour les `{snippet name}`. Constantes dans `design.rs`. Captures avec `--dev-screenshot` en clair et sombre, FR et EN (ajoute une option de développement pour ouvrir l'éditeur, par exemple `--dev-query "> snippet nouveau"` suivi d'`Entrée`).
4. **S4 — Placeholders dynamiques** : analyseur, catalogue, évaluation (dates, offsets, formats, locales, UUID, clipboard, snippet, calculator, modificateurs), écran des arguments avec aperçu, surligneur et sélecteur de l'éditeur, guide (`> aide snippets`). Tableau de tests **d'au moins 120 cas** (`entrée → sortie attendue`, horloge fixe, interface FR et EN), dans un fichier TOML comme `lexicon/tests/`.
5. **S5 — Coller dans l'application active** : fenêtre cible, retour du focus, `Ctrl+V` simulé (Windows, X11, terminaux), `{cursor}`, restauration du presse-papier, garde-fous, repli en copie sous Wayland. Tests d'intégration sous X11 marqués `#[ignore]` (comme `x11_hotkey`) : coller dans une fenêtre de test et relire son contenu.
6. **S6 — Expansion par mot-clé** : observation Windows (Raw Input) et X11 (RECORD), automate, modes, applications exclues, compteurs de `--stats`, refus expliqué sous Wayland. Mesures dans le README : coût par frappe, réveils avec l'expansion activée et désactivée.
7. **S7 — Import / export JSON** (non fait, voir 9.2) : `> snippets importer` / `exporter` au format Raycast, résumé avant import, fusion, sauvegarde automatique et `> annuler`.

Après S7 : version `1.2.0` dans `Cargo.toml` et notes `docs/releases/1.2.0.md`, en suivant « Publier une version stable » du README. **Ne pose pas le tag toi-même** : c'est à Tomu de le faire.

---

## 14. Critères d'acceptation

- [ ] `> snippet nouveau` ouvre l'éditeur, fidèle à la maquette de la section 4.1 en thème clair et sombre, sans aucune couleur écrite en dur.
- [ ] Remplir le texte, le nom « Adresse pro », le mot-clé `;adr`, le tag `travail`, puis `Ctrl+Entrée` : le snippet est enregistré dans `snippets.json` et sélectionné dans la liste.
- [ ] `Ctrl+Entrée` sans nom : rien n'est écrit, le pied affiche « Donnez un nom au snippet » en accent et le focus va au champ du nom.
- [ ] Un mot-clé déjà pris, avec une espace, ou début d'un autre mot-clé est refusé avec un message clair.
- [ ] `Échap` dans l'éditeur modifié demande un second `Échap` ; perdre le focus puis rouvrir Flair retrouve le brouillon.
- [ ] `Ctrl+B` sur une sélection écrit `**sélection**` ; à nouveau `Ctrl+B` retire les marqueurs ; `Ctrl+Z` annule.
- [ ] Taper `adr` ou `;adr` dans Flair trouve « Adresse pro » ; `;adr` exact le met en premier ; `#travail` filtre.
- [ ] `Entrée` sur un snippet le colle dans l'application qui avait le focus (Bloc-notes sous Windows, un éditeur X11), avec le gras conservé dans une application qui lit le HTML (Word, LibreOffice, Gmail) et en texte brut ailleurs ; l'ancien texte du presse-papier est restauré.
- [ ] `Bonjour {cursor} !` collé laisse le curseur entre `Bonjour ` et ` !`.
- [ ] Avec l'horloge fixée au 15/12/2026 14h05 : `{date}` → `15/12/2026`, `{date format="yyyy-MM-dd" offset="+1M"}` → `2027-01-15`, `{day offset=-1d}` → `lundi` (EN : `Monday`), `{time locale="en-US"}` → `2:05 PM`.
- [ ] `{clipboard | trim | uppercase}` avec `  bonjour ` copié donne `BONJOUR` ; `{clipboard}` avec une image copiée donne une chaîne vide.
- [ ] `{argument name="client"}` deux fois dans un snippet ne pose qu'une question ; un argument obligatoire vide empêche le collage ; `options` propose une liste.
- [ ] `{snippet name="Signature"}` insère la signature avec sa mise en forme ; un second niveau de `{snippet}` est vide et signalé dans l'éditeur.
- [ ] `{calculator expression="15% de 240"}` donne `36`.
- [ ] Un placeholder invalide (`{date locale="de-DE"}`, `{foo}`) n'est pas coloré, est signalé sous les champs, et reste tel quel dans le texte collé.
- [ ] Sous Wayland, l'action principale affichée est `↵ Copier` et `> snippets expansion on` explique pourquoi l'expansion n'est pas disponible.
- [ ] Avec `snippets.expansion = true` sous Windows et X11, taper `;adr` dans un éditeur le remplace par le snippet ; rien ne se passe dans KeePassXC ; les touches mortes (`^` + `e` = `ê`) marchent toujours dans l'application.
- [ ] Avec `snippets.expansion = false` (défaut), après 1 h fenêtre cachée, le compteur de réveils de `flair --stats` n'a pas bougé, comme avant cette fonctionnalité.
- [ ] Les logs ne contiennent aucun texte de snippet, aucune valeur du presse-papier et aucune frappe.
- [ ] `> export` « Tout » contient `data/snippets.json`, « Réglages seulement » non ; un import le restaure à l'identique ; une version de Flair sans snippets lit l'archive sans erreur.
- [ ] Un export JSON de Raycast (`[{"name": …, "text": …, "keyword": …}]`) s'importe avec le résumé et les règles de doublons ; `> snippets exporter` produit un fichier que Raycast sait importer.
- [ ] Recherche dans 5 000 snippets en moins de 2 ms ; traitement d'une frappe observée en moins de 20 µs.

---

## Instructions de travail

- Travaille sur la branche `dev`, un jalon à la fois, en commençant par **S1**. Avant d'écrire beaucoup de code, montre l'arborescence prévue, les types principaux et les dépendances ajoutées (avec leurs versions).
- Si une contrainte est irréalisable sur une plateforme (Iced, Wayland, UIPI…), **signale-le et propose une alternative** au lieu de la contourner en silence, comme le demande `PROMPT.md`.
- Garde la langue des commentaires et des messages de commit déjà utilisée dans le dépôt.
