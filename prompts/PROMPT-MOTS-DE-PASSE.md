# Flair — Coffre de mots de passe, cahier des charges pour Claude Code

## Rôle

Tu es le développeur Rust senior qui a construit **Flair** (voir [`PROMPT.md`](PROMPT.md), [`PROMPT_SNIPPET.md`](PROMPT_SNIPPET.md), [`PROMPT-MACRO.md`](PROMPT-MACRO.md) et le guide [`docs/GUIDE.md`](../docs/GUIDE.md)). Flair est en version 1.3.1. Tu ajoutes une nouvelle source : le **coffre de mots de passe**. On tape `* google`, Flair liste les comptes Google, `Entrée` copie le mot de passe, `Ctrl+V` remplit le formulaire de la fenêtre d'avant, `Ctrl+E` modifie le compte.

**Toutes les règles de `PROMPT.md` et des autres cahiers des charges restent valables** : sobriété (aucun réveil au repos), 3 couleurs et jetons dérivés, dimensions dans `design.rs`, aucun texte d'interface en dur (Fluent, FR et EN), mots des commandes dans les fichiers de langue, registre unique des réglages, qualité du code. Ce document ne liste que ce qui est **nouveau** ou **différent**.

**Une règle passe avant toutes les autres ici : en cas de doute entre la sécurité et le confort, arrête-toi et demande à Tomu.** N'invente aucune cryptographie : tout ce qui chiffre, dérive ou authentifie vient des bibliothèques citées en section 11.

Avant d'écrire du code, **lis le code existant** concerné, au minimum : `flair-core/src/{query,result,provider,archive,json_store}.rs`, `flair-core/src/settings/{registry,config}.rs`, `flair-providers/src/{lib,saved}.rs`, `flair-providers/src/{snippets/,macros/runtime.rs}`, `flair-platform/src/{clipboard,memory,install,paths,window}.rs`, `flair-platform/src/{paste,expansion,input,focus}/mod.rs`, `flair-app/src/ui/{mod,screens,view,key_guard,snippet_args,snippet_paste,macro_run}.rs`, `flair-app/src/ui/editor/`, `flair-app/src/{sources,logging,updater,platform_window}.rs`.

### État (30/12/2026)

C1 à C5 sont écrits. Ce qui demande un vrai Windows ou un vrai bureau Ubuntu reste à essayer : [`TESTS-MOTS-DE-PASSE.md`](TESTS-MOTS-DE-PASSE.md). C6 n'est pas commencé. Différences avec ce document :

- **Séparateur** : `vault.generator.separator` vaut `dash`, `dot`, `underscore` ou `space`, et l'absence de séparateur n'est pas proposée (des mots collés se relisent mal, et perdent du hasard).
- **Mots** : une liste française et une anglaise de 7 776 mots, avec leurs licences dans `crates/flair-vault/src/words/LICENSE.txt` (accord de Tomu, 30/12).
- **En plus** : `> coffre renforcer`, et la suppression des copies de sauvegarde proposée aussi dans `> coffre` jusqu'à la fermeture de Flair.
- **Session verrouillée sous Linux** : `LockedHint` en plus du signal `Lock`, car GNOME et KDE se verrouillent sans émettre ce signal.
- **Journaux** : les bibliothèques sont bloquées au niveau `info`, même avec `FLAIR_LOG=trace` : `cosmic_text` écrit tout ce qui est affiché, mots de passe compris. La fin d'une saisie est dite à un temps arrondi, qui ne donne pas la longueur du mot de passe.
- **`cargo audit`** : `chrono`, tiré par `keepass`, est signalé sans mainteneur, sans faille connue. À suivre.

### Décisions de Tomu (29/12/2026)

- `*` ouvre la recherche des comptes ; `Entrée` copie le mot de passe ; `Ctrl+E` modifie.
- `Ctrl+V` écrit l'identifiant puis le mot de passe dans la fenêtre d'avant, au clavier, **comme KeePass**.
- La génération a sa **propre page** : deux onglets, **Caractères** (longueur, symboles, majuscules, chiffres) et **Mots** (une passphrase), avec la force du résultat.
- Un **mot de passe maître**, tapé **une seule fois** : le coffre reste ouvert **jusqu'à la fermeture de Flair**.
- Un mot de passe **n'apparaît jamais dans la liste**, même avec `*`. On ne peut le voir que dans l'éditeur, avec une icône **œil**.
- Le coffre est un fichier au **format KeePass** (KDBX 4).
- Le plus sécurisé possible, y compris face à un ordinateur quantique.

Le reste de ce document est proposé par la spec. Les points marqués **(choix)** peuvent être changés par Tomu sans remettre le reste en cause.

---

## 1. Ce que le coffre protège, et ce qu'il ne protège pas

Cette section va aussi, en plus court, dans `docs/GUIDE.md` et dans le guide intégré (`> aide coffre`). **Ne promets jamais plus que ce qui est écrit ici.**

| Menace | Protégé ? |
|---|---|
| PC ou disque volé, éteint ; copie du fichier du coffre (sauvegarde, nuage) | **Oui**, tant que le mot de passe maître est solide |
| Autre utilisateur du même PC | **Oui** |
| Fichier du coffre modifié par quelqu'un d'autre | **Oui** : il est refusé à l'ouverture |
| Fichier remplacé par une version plus ancienne du même coffre | **Non** : elle est authentique. Flair ne peut pas le voir |
| Historique du presse-papier de Windows et sa synchronisation | **Oui** (section 6.1) |
| Quelqu'un devant la session ouverte, coffre ouvert | **Non** : il peut copier les mots de passe. Verrouiller la session (`Win+L`), ou activer `vault.lock_with_session` |
| Logiciel malveillant lancé sous le même compte | **Non** : il peut lire les frappes, le presse-papier, la mémoire de Flair ou remplacer `flair.exe`. Aucun gestionnaire de mots de passe n'y échappe vraiment |
| Veille prolongée ou fichier d'échange, coffre ouvert | **En partie** : les clés restent hors du fichier d'échange (section 5.3), mais la veille prolongée écrit toute la mémoire sur le disque. Seul le chiffrement du disque (BitLocker, LUKS) couvre ce cas |
| Faux site (hameçonnage) | **Non**, ni en copiant, ni avec `Ctrl+V`. `Alt+Entrée` aide : il ouvre l'adresse **enregistrée** |
| `Ctrl+V` alors que le curseur est au mauvais endroit | **En partie** : Flair vérifie la fenêtre, pas le champ. Un mot de passe peut s'écrire en clair dans un champ visible, mais n'est pas envoyé (section 6.2) |
| Mot de passe maître oublié | **Aucune récupération**, par construction |

### Face à un ordinateur quantique

- Un ordinateur quantique casserait RSA et les courbes elliptiques (algorithme de Shor). **Le coffre n'en utilise aucun** : seulement du chiffrement symétrique, des empreintes et Argon2id.
- Pour ces algorithmes, l'algorithme de Grover réduit au mieux une clé de 256 bits à l'équivalent de 128 bits, hors de portée. Le NIST ne prévoit pas de les remplacer dans sa migration post-quantique ([NIST IR 8547](https://nvlpubs.nist.gov/nistpubs/ir/2026/NIST.IR.8547.pdf), octobre 2026).
- **N'ajoute donc pas ML-KEM (Kyber)** ni un autre algorithme « post-quantique » : ils servent à échanger des clés entre deux personnes, il n'y a rien à échanger ici.
- Le maillon faible est le mot de passe maître (section 4.2).
- Ne stocke **jamais** sur le disque une clé du coffre protégée par Windows Hello : ses clés sont en RSA 2048 ([constaté par Chromium](https://chromium.googlesource.com/chromium/src/+/a2fa993e901b58e36748540c21f3bad51187f87d/crypto/user_verifying_key_win.cc)).
- Hors du coffre, la **signature des mises à jour** (minisign, Ed25519) n'est pas post-quantique. C'est accepté pour l'instant (section 10.2).

---

## 2. Le produit

Un **compte** a :
- un **nom** (obligatoire), par exemple « Google perso ». Deux comptes peuvent avoir le même nom, comme dans KeePass ;
- un **identifiant** facultatif (adresse, pseudo) ;
- un **mot de passe** facultatif ;
- un **site** facultatif (`https://accounts.google.com`) ;
- des **notes** facultatives, sur plusieurs lignes.

### 2.1 Le préfixe `*`

- `*` en premier caractère cherche dans le coffre, avec ou sans espace ensuite : `* google`, `*google`, `*` seul.
- Choisi par Tomu à la place de `$`, qui gênait les devises (`$100 → €`, `lexicon/tests/common.toml`) : taper `$` ne change rien dans Flair. Aucun calcul ne commence par `*` ; `3 * 4` et `2 ** 8` restent des calculs, car seul le **premier** caractère compte. La recherche de fichiers ne lit pas les jokers, `*.pdf` ne perd donc rien.
- Un snippet ou une macro dont le mot-clé commence par `*` ne se trouverait plus par ce mot-clé : les éditeurs refusent un nouveau mot-clé qui commence par `*`, et un mot-clé existant reste tel quel (le nom marche toujours).
- **Aucun mot de passe n'apparaît dans la liste, avec ou sans `*`** : ni en clair, ni en points, ni sa longueur. Une ligne montre seulement le nom, l'identifiant et le site, pour reconnaître le bon compte.
- Sans `*`, même le nom des comptes n'apparaît pas : ni dans la recherche normale, ni dans `> …`, ni dans les favoris, pour ne pas les montrer à quelqu'un qui regarde l'écran.
- Une requête `*` ne propose jamais la recherche web, et ne part vers aucune autre source.

### 2.2 Parcours

1. **Première fois** : `*` affiche une ligne « Créer un coffre » et une ligne « Ouvrir un coffre KeePass existant ». La première ouvre l'écran de création (section 4.2).
2. **Coffre fermé** : `* google` affiche une seule ligne, « Coffre fermé », `↵ Ouvrir`. Rien d'autre : ni nom, ni nombre de comptes. `Entrée` ouvre l'écran du mot de passe maître (section 4.1), puis la liste filtrée sur `google`.
3. **Coffre ouvert** : `* google` liste les comptes. `*` seul les liste tous, par nom, avec « Ajouter un compte » en première ligne.
4. Aucun résultat : une ligne « Ajouter un compte « google » » ouvre l'éditeur avec ce nom.

### 2.3 Actions sur un compte

| Touche | Action |
|---|---|
| `Entrée` | **Copier le mot de passe** (section 6.1), Flair se cache |
| `Ctrl+Entrée` | Copier l'identifiant, Flair se cache |
| `Alt+Entrée` | Ouvrir le site enregistré **et** copier le mot de passe **(choix)** |
| **`Ctrl+V`** | **Écrire l'identifiant, `Tab`, puis le mot de passe** dans la fenêtre utilisée avant Flair (section 6.2) |
| `Ctrl+Maj+V` | Écrire le mot de passe seul, pour les sites qui le demandent sur une deuxième page **(choix)** |
| `Ctrl+E` | Modifier |
| `Ctrl+D` | Dupliquer : mêmes nom (« Nom (copie) »), identifiant et site, **mot de passe vide** |
| `Ctrl+Suppr` | Mettre à la corbeille, avec un second `Ctrl+Suppr` pour confirmer. `> annuler` le restaure |
| `Ctrl+C` | Comme `Entrée`, sans cacher Flair |
| `Ctrl+1` … `Ctrl+9` | Copier le mot de passe du compte n |
| `Ctrl+F` | Sans effet |

La ligne sélectionnée affiche `↵ Copier`. Un compte sans mot de passe : `Entrée` ouvre l'éditeur sur ce champ. Sans identifiant ou sans site, l'action correspondante n'est pas proposée. Seules les adresses `http://` et `https://` s'ouvrent.

Attention à `Ctrl+C` : aujourd'hui, `on_key` passe par `iced::clipboard::write(item.copy_text())`. Pour un compte, `copy_text()` vaut toujours `""` et la touche passe par la copie protégée de la section 6.1. **Aucun mot de passe ne passe par `iced::clipboard`.**

Ajoute un groupe « Coffre » à `> raccourcis` et `*` au groupe « Préfixes ».

---

## 3. Recherche

- Nouveau `ProviderKind::Vault`, reconnu par `Query::parse`. Réglage `providers.vault = true`. Avec `false`, `*` redevient un caractère ordinaire.
- La recherche porte sur le nom (poids fort), l'identifiant, l'hôte du site et les étiquettes KeePass (poids plus faibles). **Jamais sur le mot de passe ni les notes.**
- **Titre** : le nom. **Sous-titre** : l'identifiant, puis l'hôte (`moi@gmail.com · accounts.google.com`). **Icône** : `key-round` (Lucide, à ajouter), pour tous. Pas d'icône de site : la télécharger révélerait la liste des sites.
- À score égal, ordre alphabétique. **Pas de frecency** : `frecency.json` est en clair et révélerait quels comptes sont utilisés et quand. Vérifie que `activate` n'y écrit rien pour un compte.
- La corbeille du coffre est exclue de la recherche.
- Objectif : moins de 2 ms pour 2 000 comptes (bench à ajouter à `benches/search.rs`).
- Action : `Action::Vault { id, what }` avec `what` parmi `CopyPassword`, `CopyUser`, `OpenSite`, `Type`, `TypePassword`. L'action porte l'identifiant du compte, jamais une valeur.

---

## 4. Les écrans

Mêmes cadres et mêmes composants que l'existant : l'écran des arguments (`snippet_args.rs`) pour 4.1 et 4.2, l'éditeur des snippets pour 4.3 et 4.4. Toutes les dimensions dans `design.rs`, sur la grille de 4 px.

**Pendant qu'un champ secret a le focus**, l'observation du clavier de l'expansion est suspendue (`expansion::suspend()`) : sinon les derniers caractères du mot de passe maître passeraient dans son tampon. Aujourd'hui `SUSPENDED` est un simple booléen, donc deux suspensions qui se chevauchent (une macro et un champ secret) se libèrent l'une l'autre. **Fais-en un compteur.** Il coupe aussi la touche d'arrêt des macros (`key_down` sort avant de la regarder) : sépare les deux, la section 6.2 a besoin de la touche d'arrêt pendant que l'expansion est suspendue.

### 4.1 Ouvrir le coffre

```
╭────────────────────────────────────────────────────────────────────╮
│  🔒  Ouvrir le coffre                                               │
├────────────────────────────────────────────────────────────────────┤
│  Mot de passe maître   ••••••••••••••••                    ↵ Ouvrir │
╰────────────────────────────────────────────────────────────────────╯
```

- Champ **toujours masqué** (`text_input` avec `secure(true)`), sans icône œil : seul le mot de passe d'un compte peut être affiché, dans l'éditeur.
- `Entrée` lance le calcul hors du thread de l'interface ; la ligne dit « Ouverture… » (de l'ordre de 0,3 s, section 5.2). Une seule tentative à la fois.
- Mauvais mot de passe : « Mot de passe incorrect » en `accent`, le texte est sélectionné. Pas de limite d'essais et **jamais** d'effacement du coffre : Argon2id ralentit déjà les essais, et quelqu'un qui a le fichier n'utilise pas Flair pour les faire.
- Fichier abîmé ou modifié : un message **différent**, « Le fichier du coffre est abîmé », avec `↵ Voir les copies de sauvegarde`.
- `Verr. Maj` actif : le dire sous le champ si le système le permet simplement.
- `Échap` revient à la recherche. Le champ est vidé dès qu'on quitte l'écran ou que Flair se cache.

### 4.2 Créer le coffre

- Deux champs : le mot de passe maître et sa confirmation.
- **« Proposer une phrase » (`Ctrl+G`)** : 6 mots tirés au hasard dans une liste de 7 776, soit 77 bits. Flair l'affiche en clair, et il faut la **retaper**. Liste française si tu en trouves une de 7 776 mots, sans accents et dont la licence est compatible avec MIT/Apache-2.0 ; sinon la liste longue de l'EFF, en anglais. **Vérifie la licence** et ajoute-la aux fichiers `LICENSE` des ressources.
- Refusé sous 12 caractères. Sous 20 caractères sans phrase générée, un avertissement : « Un mot de passe court se devine. Préfère la phrase proposée. »
- Avant de créer, un message à confirmer par un second `Entrée` : « Personne ne peut retrouver ce mot de passe, même pas Flair. Note-le sur papier. »

### 4.3 L'éditeur d'un compte

Le cadre de l'éditeur des snippets (en-tête, pied, double `Échap`), avec une seule colonne de champs.

```
╭────────────────────────────────────────────────────────────────────╮
│  ←                                                                  │
├────────────────────────────────────────────────────────────────────┤
│  Nom            Google perso                                        │
│  Identifiant    moi@gmail.com                                       │
│  Mot de passe   ••••••••••••••••••••               👁   Générer      │
│  Site           https://accounts.google.com                         │
│  Ctrl V écrit   Identifiant, Tab, mot de passe                    ⌄ │
│  Notes                                                              │
│                                                                     │
├────────────────────────────────────────────────────────────────────┤
│  Modifier un compte                              Enregistrer Ctrl ↵ │
╰────────────────────────────────────────────────────────────────────╯
```

| Touche | Effet |
|---|---|
| `Tab` / `Maj+Tab` | Champ suivant / précédent |
| `Ctrl+G`, ou « Générer » | Ouvrir la **page du générateur** (section 4.4). Au retour, le mot de passe choisi est dans le champ, masqué |
| Clic sur l'**œil**, ou `Ctrl+R` | Afficher ou masquer le mot de passe |
| `Ctrl+Maj+C` | Copier le mot de passe affiché dans l'éditeur (copie protégée) |
| `Ctrl+Entrée` | Enregistrer, puis revenir à la liste, le compte sélectionné |
| `Échap` | Revenir, avec un second `Échap` s'il y a des modifications |

- Le brouillon survit au masquage de Flair (on va souvent coller le nouveau mot de passe dans un site avant d'enregistrer). Il est **toujours réaffiché masqué**, et effacé quand le coffre se ferme.
- **L'œil** est le seul endroit de Flair où l'on voit le mot de passe d'un compte enregistré. Icônes Lucide `eye` (masqué, cliquer pour voir) et `eye-off` (affiché), à ajouter à `assets/ui-icons/`. Le mot de passe est masqué à l'ouverture de l'éditeur, même un mot de passe qui vient d'être généré, et de nouveau dès que Flair se cache ou qu'on enregistre. L'infobulle dit « Afficher » ou « Masquer ».
- **« Ctrl V écrit »** : trois choix, « Identifiant, Tab, mot de passe » (par défaut), « Connexion en deux pages » et « Mot de passe seul ». Une séquence KeePass déjà présente et différente s'affiche telle quelle, sans être modifiée (section 6.2).
- **Changer un mot de passe garde l'ancien** dans l'historique KeePass du compte (`edit_tracking`) : si un site refuse le nouveau, l'ancien n'est pas perdu. L'historique se consulte dans KeePassXC.
- Enregistrer prend environ une seconde (section 5.4) : le pied dit « Enregistrement… » et l'éditeur ne se ferme qu'une fois le fichier écrit **et relu**. En cas d'échec, il reste ouvert avec le message.

### 4.4 La page du générateur

Une page à part, sur l'idée d'une image donnée par Tomu : le résultat en haut, un grand bouton, deux onglets, puis les réglages. L'aspect est celui de Flair, voir la maquette `maquette-generateur.png` (à côté de cette spec). On l'ouvre depuis l'éditeur d'un compte, ou seule avec `> coffre générer`, sans avoir à ouvrir le coffre.

```
╭────────────────────────────────────────────────────────────────────╮
│  ←  Générateur                                                      │
├────────────────────────────────────────────────────────────────────┤
│  maw^cw^XKk6VQ8vd%V8M*6NG                                   ⧉   ↻   │
│  ⛨ Très fort                                                        │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │                  Utiliser ce mot de passe ↵                   │  │
│  └──────────────────────────────────────────────────────────────┘  │
│  [         Caractères          |            Mots              ]     │
│  Longueur                         ━━━━━━━●──────────────────   24   │
│  Symboles     ! @ # $ % & *                                   (──●) │
│  Majuscules   A à Z                                           (──●) │
│  Chiffres     2 à 9                                           (──●) │
╰────────────────────────────────────────────────────────────────────╯
```

L'onglet **Mots** garde le haut et change les réglages :

```
│  dune-carafe-pivot-lierre-sonnet-brume                      ⧉   ↻   │
│  ⛨ Fort                                                             │
│  …                                                                  │
│  Nombre de mots                   ━━━━━━━●──────────────────    6   │
│  Séparateur                                    [ - | . | _ | espace ]│
│  Majuscule à chaque mot                                       (●──) │
│  Ajouter un chiffre                                           (●──) │
```

| Onglet | Réglage | Valeurs |
|---|---|---|
| Caractères | Longueur | 8 à 64, 24 par défaut |
| | Symboles | Activé : `! @ # $ % ^ & * - _ = + ?` |
| | Majuscules | Activé |
| | Chiffres | Activé |
| Mots | Nombre de mots | 3 à 12, 6 par défaut |
| | Séparateur | Tiret (par défaut), point, tiret bas, espace |
| | Majuscule à chaque mot | Désactivé |
| | Ajouter un chiffre | Désactivé : un chiffre au hasard à la fin d'un mot au hasard, pour les sites qui l'exigent |

- **Les minuscules sont toujours là**, donc il n'y a pas d'interrupteur, et on ne peut pas tout désactiver.
- **Les caractères ambigus (`0 O o 1 l I`) sont toujours évités (choix)**, sans interrupteur sur la page. Le réglage `avoid_ambiguous` (section 9) les remet ; l'indication à côté de « Chiffres » dit alors « 0 à 9 ».
- **Chaque changement génère aussitôt un nouveau résultat.** L'onglet et les choix sont gardés d'une fois sur l'autre (section 9), écrits une seule fois, en quittant la page. Le mot de passe généré, lui, n'est écrit nulle part tant que le compte n'est pas enregistré.
- **Résultat** : JetBrains Mono, 20 px, **jamais coupé** par des points de suspension, il passe à la ligne. Lettres en `texte`, chiffres en `accent`, symboles en `texte secondaire`, pour les distinguer d'un coup d'œil sans sortir des 3 couleurs.
- **Bouton** : pleine largeur, 40 px, fond `accent`, texte `texte sur accent`. Il dit « Utiliser ce mot de passe » depuis l'éditeur, « Copier et fermer » quand la page est ouverte seule.
- **Force** : calculée sur le tirage, pas devinée d'après le résultat : longueur × log2 du nombre de caractères possibles, ou nombre de mots × log2 de 7 776. Moins de 50 bits : « Faible » ; de 50 à moins de 65 : « Moyen » ; de 65 à moins de 100 : « Fort » ; 100 et plus : « Très fort ». L'infobulle donne le nombre de bits. Icône `shield-check` en `accent` pour « Fort » et « Très fort », `shield-alert` en `texte secondaire` sinon.
- Repères : 24 caractères avec tout activé donnent 146 bits, 8 caractères 49 bits (« Faible »), 6 mots 77 bits.

| Touche | Effet |
|---|---|
| `↑` / `↓`, `Tab` / `Maj+Tab` | Passer d'une ligne à l'autre, onglets compris |
| `←` / `→` | Changer la valeur de la ligne : longueur, nombre de mots (`Maj` : de 5 en 5), onglet, séparateur |
| `Espace` | Activer ou désactiver |
| `Ctrl+G`, ou ↻ | En générer un autre |
| `Ctrl+C`, ou ⧉ | Copier (copie protégée, section 6.1), sans quitter la page |
| `Entrée`, ou le bouton | Depuis l'éditeur : mettre ce mot de passe dans le compte et y revenir. Page ouverte seule : copier et cacher Flair |
| `Ctrl+Entrée` | Page ouverte seule : créer un compte avec ce mot de passe **(choix)** |
| `Échap`, ou ← | Revenir sans rien changer |

Tout marche aussi à la souris. Widgets `slider` et `toggler` d'Iced, avec les couleurs de `style.rs`. La page tient elle-même la ligne active (fond `sélection`) et lui envoie les touches, sans compter sur le focus des widgets. Icônes Lucide à ajouter à `assets/ui-icons/` : `copy`, `refresh-cw`, `shield-check`, `shield-alert`.

**Tirage** (`generate.rs`) : aléa du système (`getrandom`), sans biais (rejet, pas de modulo). Si une famille activée manque dans le résultat, **on recommence tout le tirage** au lieu de forcer un caractère à une place : tous les résultats valides restent aussi probables les uns que les autres. Pour les mots, la même liste de 7 776 que la section 4.2. Tests : `proptest` sur toutes les combinaisons de réglages, et fréquence des caractères et des mots sur un grand tirage.

Le résultat est affiché **en clair** ici, c'est le but de la page : ce n'est pas encore le mot de passe d'un compte. Il est effacé quand on quitte la page ou que Flair se cache, et un nouveau est généré au retour.

### 4.5 Captures d'écran

Sous Windows, tant qu'un mot de passe ou une phrase est affiché **en clair**, la fenêtre est exclue des captures (`SetWindowDisplayAffinity`, `WDA_EXCLUDEFROMCAPTURE`), et redevient normale ensuite. Sous Linux, il n'y a pas d'équivalent : `docs/GUIDE.md` le dit.

---

## 5. Le coffre

### 5.1 Une crate à part

Nouvelle crate **`flair-vault`**, la seule qui lit et écrit le coffre et la seule qui dépend de `keepass`. Le reste de Flair ne reçoit un mot de passe que pour le copier, le taper ou l'afficher. Petite, sans interface, relisible d'une traite.

```
flair-vault/src/
├── lib.rs        API publique (ci-dessous)
├── file.rs       ouvrir, créer, enregistrer, relire, copies de sauvegarde
├── header.rs     vérifier un fichier avant de l'ouvrir (section 5.5)
├── autotype.rs   séquences KeePass reconnues (section 6.2)
├── session.rs    ce qui reste en mémoire, coffre ouvert
├── secret.rs     SecretText : effacé à la destruction, Debug masqué, pas de Display ni de Serialize
├── entry.rs      Account (nom, identifiant, site, notes, étiquettes), validation
├── generate.rs   mots de passe et phrases
└── words/        liste de mots
flair-platform/src/secret_memory.rs   mémoire verrouillée (section 5.3)
flair-providers/src/vault.rs          VaultProvider (index seulement, jamais un mot de passe)
flair-app/src/ui/vault.rs, ui/vault_editor.rs, ui/vault_type.rs, commands/vault.rs
```

```rust
impl Session {
    pub fn create(file: &Path, master: SecretText) -> Result<Self, VaultError>;
    pub fn open(file: &Path, master: SecretText) -> Result<Self, VaultError>;
    pub fn accounts(&self) -> &[AccountInfo];              // jamais de mot de passe
    pub fn password(&self, id: AccountId) -> Option<SecretText>;
    pub fn notes(&self, id: AccountId) -> Option<SecretText>;
    pub fn save(&mut self, change: Change) -> Result<Undo, VaultError>;
    pub fn change_master(&mut self, old: SecretText, new: SecretText) -> Result<(), VaultError>;
}
```

### 5.2 Format et cryptographie

| Élément | Valeur |
|---|---|
| Format | **KDBX 4.1**, crate `keepass` (fonctionnalité `save_kdbx4`) |
| Chiffrement du fichier | **ChaCha20**, clé de 256 bits |
| Intégrité | HMAC-SHA-256 par bloc et sur l'en-tête (paramètres d'Argon2 compris) |
| Dérivation de la clé | **Argon2id**, version 0x13, **256 Mio, 3 passes, 4 voies**, sel aléatoire de 32 octets renouvelé à chaque enregistrement |

- La configuration par défaut de la crate est Argon2**d**, 1 Mio, 50 passes : **ne la garde pas**, écris la nôtre explicitement et teste-la.
- 256 Mio se place entre les deux profils recommandés par la [RFC 9106](https://www.rfc-editor.org/rfc/rfc9106) (64 Mio et 2 Gio) : cette mémoire n'est prise que pendant l'ouverture et l'enregistrement. Le budget de 40 Mo fenêtre cachée n'est pas touché : vérifie avec `--stats` qu'elle est bien rendue.
- **Mesuré pendant l'écriture de cette spec** (Linux, 4 cœurs, `keepass` 0.18.14) : ouverture 0,26 s, écriture 0,32 s. À mesurer sur le PC de Tomu. Au-delà de 1,5 s, demande-lui avant de baisser les paramètres. Plancher absolu : 64 Mio, 3 passes.

### 5.3 En mémoire, coffre ouvert

Le coffre reste ouvert des heures. On ne garde donc pas les mots de passe en clair :

- À l'ouverture, la session construit l'index (nom, identifiant, site, étiquettes), puis **rechiffre chaque mot de passe et chaque note** avec une clé de session aléatoire de 256 bits (ChaCha20-Poly1305, nonce unique, identifiant du compte et nom du champ en données associées). Le `Database` de la crate est ensuite détruit.
- Le mot de passe maître n'est pas gardé. Seul le `PasswordComponent` de la crate (son empreinte SHA-256, qui suffit à ouvrir le fichier) reste, **rechiffré de la même façon** : il faut le traiter comme le mot de passe lui-même.
- La **clé de session** vit dans une page verrouillée : `VirtualLock` (Windows) ; `mlock` et `MADV_DONTDUMP` (Linux). Elle ne va donc pas dans le fichier d'échange. Si le verrouillage échoue, un avertissement dans les logs et on continue.
- Un mot de passe n'est déchiffré que le temps de la copie ou de l'affichage, dans un `SecretText` effacé aussitôt après (`zeroize`).
- Pas de vidage mémoire : `RLIMIT_CORE` à 0 (Linux) et `WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP)` (Windows) dès que le coffre est ouvert.
- **N'utilise pas `prctl(PR_SET_DUMPABLE, 0)`** : `/proc/<pid>/exe` devient illisible, or l'extension GNOME de Flair le lit pour vérifier l'appelant (`extension.js`). Les macros sous Wayland cesseraient de marcher. Constaté par un essai.

**Limites à écrire dans `docs/GUIDE.md`** : les champs de texte d'Iced et le presse-papier copient le texte dans des `String` que Flair ne peut pas toutes effacer. Ces mesures réduisent les traces, elles n'arrêtent pas un logiciel malveillant.

### 5.4 Enregistrer sans jamais perdre le coffre

Le README de la crate dit que son écriture est « expérimentale ». Chaque enregistrement suit donc ces étapes, sur un thread dédié :

1. Lire le fichier et retenir son empreinte. L'ouvrir : on part **toujours du fichier actuel**, jamais d'une copie en mémoire. Une modification faite entre-temps dans KeePassXC est ainsi gardée.
2. Appliquer la modification au compte visé (par UUID) et rien d'autre.
3. Écrire dans un tampon en mémoire, puis **rouvrir ce tampon** et comparer tous les comptes avec ce qui était attendu. Une différence : on arrête, le fichier n'est pas touché.
4. Relire l'empreinte du fichier. S'il a changé depuis l'étape 1, recommencer (3 fois au plus).
5. Copier l'ancien fichier dans `backups/`, à côté du coffre (`AAAAMMJJ-HHMMSS.kdbx`), et garder les 10 dernières copies. Elles sont chiffrées comme l'original.
6. Écrire un fichier temporaire dans le même dossier, **`sync_all`**, puis renommer. `archive::write_atomic` ne fait pas de `sync_all` : écris une fonction à part, avec les droits `0600` sous Linux.

Si le compte a disparu entre-temps ou si la clé n'ouvre plus le fichier (mot de passe maître changé ailleurs), un message clair, et le brouillon reste.

**Fichier modifié ailleurs** (KeePassXC, dossier synchronisé) : au premier `*` après l'affichage de Flair, si la date ou la taille du fichier a changé, la session le relit en arrière-plan et met la liste à jour. Pas de surveillance du fichier.

**Supprimer** : le compte va dans la corbeille KeePass, créée au besoin (`recyclebin_uuid`). `> annuler` l'en ressort.

**Changer le mot de passe maître** : l'ancien est redemandé. Une fois le nouveau fichier écrit et relu, **les copies de sauvegarde sont supprimées**, après confirmation : elles s'ouvrent encore avec l'ancien mot de passe. Le dire aussi pour les copies que Flair ne connaît pas (nuage, clé USB).

### 5.5 Un fichier abîmé ne doit pas faire planter Flair

Essai fait pour cette spec : deux bits de chaque octet d'un petit coffre (873 octets) ont été inversés tour à tour, et le fichier relu avec `keepass` 0.18.14. Aucune de ces modifications n'a été acceptée, mais **la crate panique** quand un entier de l'en-tête (`VariantDictionary`) annonce une mauvaise longueur. Or Flair est compilé avec `panic = "abort"` : `catch_unwind` n'y peut rien, **Flair se fermerait**.

`file.rs` vérifie donc le fichier avant de le donner à la crate, avec un petit lecteur d'en-tête (sans clé, `sha2` suffit) :

1. signature KDBX et version 4.x ;
2. champs de l'en-tête bien délimités, et empreinte SHA-256 de l'en-tête égale à celle rangée juste après ;
3. entiers des paramètres de la bonne longueur (4 ou 8 octets) ; Argon2 dans des bornes raisonnables (4 Gio, 100 passes et 64 voies au plus) ;
4. blocs qui se suivent jusqu'au **bloc final vide**. Sans lui, la crate accepte un fichier tronqué juste avant la fin.

Le même lecteur sert à l'étape 3 de la section 5.4. Propose la correction au projet `keepass-rs` **avec l'accord de Tomu**. Tests : `proptest` sur des octets quelconques et sur un vrai coffre modifié, jamais de panique.

Une limite du format : si l'octet modifié est dans le HMAC de l'en-tête, rien ne le distingue d'un mauvais mot de passe. Flair dit alors « Mot de passe incorrect ».

### 5.6 Où est le fichier

- `vault/flair.kdbx` dans le dossier de données ; un autre chemin avec `vault.file`, par exemple un coffre KeePassXC existant.
- KDB et KDBX 3 ne peuvent pas être écrits : « Ce coffre est dans un ancien format. Ouvre-le dans KeePassXC et enregistre-le en KDBX 4. » Un coffre avec fichier clé ou YubiKey est refusé avec un message clair (section 12).
- Un coffre existant garde ses paramètres. S'ils sont plus faibles que ceux de la section 5.2, `> coffre` propose « Renforcer le coffre ».

---

## 6. Se servir d'un mot de passe

### 6.1 Copier

Nouvelle fonction `clipboard::set_secret(text, duration)`, sur le thread `clipboard` existant :

- **Windows** : `exclude_from_monitoring()`, `exclude_from_history()` et `exclude_from_cloud()` d'`arboard` : ni historique (`Win+V`), ni synchronisation entre appareils.
- **Linux** : `exclude_from_history()` d'`arboard`, qui pose `x-kde-passwordManagerHint`. Vérifié sous X11 avec `arboard` 3.7.0. Klipper et d'autres le respectent, mais **rien n'oblige** une extension GNOME d'historique à le faire. **À vérifier sous Ubuntu Wayland**, où Flair passe par le presse-papier de XWayland.
- **Effacé après `vault.clipboard_clear` secondes** (30 par défaut), seulement si le presse-papier contient encore ce mot de passe. Le thread attend avec `recv_timeout` jusqu'à l'échéance : **un seul réveil par copie**, aucun au repos.
- Hors Windows, `Mark` garde aujourd'hui le contenu lui-même : pour un secret, garde une empreinte à clé aléatoire.
- **Effacé aussi à la fermeture de Flair** : sous Windows, le presse-papier survit au programme.
- L'identifiant se copie normalement, sans effacement.

**Le reste de Flair ne doit pas voir ce mot de passe.** Tant qu'il est dans le presse-papier :

| Fonction existante | Risque | Règle |
|---|---|---|
| Collage ou expansion d'un snippet (`replace` / `restore_replaced`) | Remet l'ancien texte **sans** les exclusions ni l'effacement | Le remettre par le chemin protégé, avec le temps restant |
| `{clipboard}` d'un snippet, aperçu compris | Écrit le mot de passe dans un snippet affiché | Vaut `""` |
| `clipboard()` d'une macro | Lisible, et `open()` peut l'envoyer dans une adresse | Vaut `""` ; la macro ne le restaure pas non plus |

`clipboard::text()` renvoie `None` dans ce cas, ce qui couvre les deux dernières lignes. Si un **historique du presse-papier** est ajouté un jour, il devra suivre la même règle.

### 6.2 Écrire au clavier avec `Ctrl+V`

Comme la [saisie automatique de KeePass](https://keepass.info/help/base/autotype.html), dont `Ctrl+V` est justement le raccourci : Flair se cache, rend le focus à la fenêtre d'avant et y tape l'identifiant puis le mot de passe. Le curseur doit déjà être dans le champ de l'identifiant. **Rien ne passe par le presse-papier.**

**Déroulé**

1. `Ctrl+V` est pris **avant le champ de recherche**, qui sinon y collerait le presse-papier (`text_input` d'Iced gère cette touche lui-même). Même technique que `key_guard.rs`. Seulement quand un **compte** est sélectionné ; ailleurs, `Ctrl+V` colle comme aujourd'hui.
2. Flair attend que **`V` soit relâché** : une touche encore tenue se répéterait dans la fenêtre cible.
3. Rendre le focus (`focus::give_back`), cacher Flair, puis relâcher les modificateurs encore tenus (`release_held_modifiers`).
4. Attendre `snippets.paste_delay`, vérifier la fenêtre, puis taper la séquence sur un thread dédié, avec `macros.type_delay` entre deux caractères.
5. Déchiffrer le mot de passe seulement au moment de le taper, et l'effacer aussitôt.

**Séquence**

- Par défaut : `{USERNAME}{TAB}{PASSWORD}`. **Pas de `Entrée` à la fin (choix)**, contrairement à KeePass : si le curseur était dans une messagerie, `Entrée` enverrait le mot de passe. `vault.type_enter = true` l'ajoute.
- **Connexion en deux pages** (Google, Microsoft) : `Tab` ne mène pas au mot de passe, qui est demandé sur la page suivante. Avec le choix « Connexion en deux pages », Flair tape l'identifiant et `Entrée`, puis **copie** le mot de passe (section 6.1) et le dit par une notification : on le colle sur la page suivante. Il n'est pas tapé (décision de Tomu, 01/01/2027, pendant les essais) : si Google refuse l'adresse, la page suivante ne vient pas et le mot de passe s'écrivait en clair dans le champ de l'identifiant. Le fichier garde `{USERNAME}{ENTER}{DELAY 2000}{PASSWORD}`, la séquence que KeePass conseille, pour KeePassXC.
- La séquence est rangée dans le champ KeePass du compte (`AutoType.default_sequence`), que KeePassXC lit aussi. Vide = la séquence par défaut de Flair.
- Reconnus : `{USERNAME}`, `{PASSWORD}`, `{TAB}`, `{ENTER}`, avec un nombre de répétitions, et `{DELAY n}` (10 s au plus). Toute autre séquence : « Séquence non prise en charge », et **rien n'est tapé**, pas même le début. Les associations par titre de fenêtre sont gardées dans le fichier et ignorées.
- Un compte sans identifiant : le mot de passe seul, sans `{TAB}`. Un identifiant ou un mot de passe qui contient un caractère de contrôle est refusé.

**Garde-fous**

- Quand `Ctrl` est maintenu (comme pour les numéros `1` à `9`), la ligne sélectionnée montre **où Flair va écrire** : « V  Écrire dans « Connexion – Google – Firefox » ». Ce titre n'est jamais écrit dans les logs.
- La fenêtre active est comparée à la cible **avant chaque caractère**. Elle a changé : Flair s'arrête net et le notifie (« Saisie arrêtée : la fenêtre a changé »), sans nom de compte. Un caractère peut partir entre la vérification et l'envoi, jamais plus.
- La touche d'arrêt des macros (`macros.stop_key`, `Échap` par défaut) arrête aussi la saisie.
- Refusé d'avance, avec l'explication sur la ligne et `Entrée` toujours possible : bureau ou barre des tâches, fenêtre lancée en administrateur (Windows ignore les touches), Flair lui-même.
- L'expansion est suspendue pendant **toute** la saisie, sans couper la touche d'arrêt (section 4) : un identifiant ne doit pas déclencher un mot-clé. Les touches envoyées par Flair ne comptent pas comme un arrêt.
- Une seule saisie ou macro à la fois.

**N'utilise pas `type_text` de `macro_run.rs`.** Sous Wayland, il colle par le presse-papier les caractères absents du clavier : le mot de passe y passerait sans protection. Appelle `input::Keyboard` directement et vérifie **avant de commencer** que chaque caractère peut être tapé (`can_type`). Sinon : « Ce mot de passe contient un caractère impossible à taper ici », et rien n'est tapé.

| Système | `Ctrl+V` |
|---|---|
| Windows | Oui (`SendInput`, `KEYEVENTF_UNICODE`) |
| Linux X11 | Oui (XTEST) |
| Ubuntu Wayland (GNOME) | Oui, avec le portail RemoteDesktop **et** l'extension GNOME de Flair, déjà utilisés par les macros |
| Wayland sans l'extension, autres bureaux | **Non** : Flair ne peut pas vérifier la fenêtre. La ligne propose de copier **(choix)** |

**Ce que ça change pour la sécurité** : le mot de passe évite le presse-papier, donc son historique et les programmes qui le surveillent. En revanche, un enregistreur de frappe voit les touches simulées comme les autres. Ce n'est pas une protection contre un logiciel malveillant.

---

## 7. Quand le coffre se ferme

- **Par défaut, seulement à la fermeture de Flair** (décision de Tomu) : quitter, arrêt du PC, `> redémarrer flair`, mise à jour. Le secret n'est **jamais** transmis au nouveau processus : après une mise à jour, on retape le mot de passe maître.
- `> verrouiller coffre` le ferme à la main **(choix)**.
- Deux réglages, **désactivés par défaut** **(choix)** :
  - `vault.lock_with_session` : ferme le coffre quand la session est verrouillée ou à la mise en veille. Windows : `WTSRegisterSessionNotification` et `WM_POWERBROADCAST` ; Linux : signaux `Lock` et `PrepareForSleep` de logind, par `zbus`. Rien n'est écouté si le réglage est désactivé ou le coffre fermé ;
  - `vault.lock_after` : minutes depuis la dernière utilisation du coffre, `0` = jamais. Un seul minuteur, posé quand le coffre est ouvert.
- Fermer efface la clé de session, l'index, les résultats affichés, le brouillon de l'éditeur, le « annuler » en attente et le presse-papier s'il contient encore un mot de passe.

---

## 8. Commandes

Mots dans `[commands]` : `vault = ["coffre", "mots de passe", "mdp"]` en français, `["vault", "passwords"]` en anglais. Nouvelle catégorie d'aide **Coffre**.

| Commande (FR / EN) | Effet |
|---|---|
| `> coffre` / `> vault` | État (ouvert ou fermé), emplacement, et les commandes ci-dessous |
| `> coffre nouveau` / `> vault new` | Ajouter un compte (demande d'abord d'ouvrir le coffre) |
| `> coffre générer` / `> vault generate` | La page du générateur, même coffre fermé |
| `> coffre verrouiller`, `> verrouiller coffre` / `> vault lock`, `> lock vault` | Fermer le coffre. `> verrouiller` seul verrouille toujours la session |
| `> coffre mot de passe` / `> vault password` | Changer le mot de passe maître |
| `> coffre ouvrir` / `> vault open` | Choisir un fichier `.kdbx` existant |
| `> coffre dossier` / `> vault folder` | Montrer le fichier, pour le copier ailleurs |
| `> aide coffre` / `> help vault` | Le guide, avec les limites de la section 1 |

Aucune commande n'affiche un nom de compte ou un mot de passe. Aucune commande du coffre dans l'IPC, la ligne de commande ni le protocole `flair:`.

---

## 9. Réglages

```toml
[providers]
vault = true               # rechercher dans le coffre avec *

[vault]
file = ""                  # chemin du coffre ; vide : vault/flair.kdbx du dossier de données
clipboard_clear = 30       # s avant d'effacer un mot de passe copié (10 à 300)
type_enter = false         # Ctrl+V appuie aussi sur Entrée à la fin
lock_with_session = false  # fermer le coffre avec la session ou à la mise en veille
lock_after = 0             # min sans utilisation avant de fermer ; 0 = jamais (0 à 1440)

[vault.generator]          # derniers choix de la page du générateur
mode = "characters"        # characters | words
length = 24                # 8 à 64
symbols = true
uppercase = true
digits = true
avoid_ambiguous = true     # sans 0 O o 1 l I ; pas sur la page
words = 6                  # 3 à 12
separator = "-"            # "-", ".", "_", " " ou ""
capitalize = false
add_digit = false
```

Au registre (`settings/registry.rs`), avec noms, descriptions et alias FR/EN. Nouvelle section avec valeurs par défaut : pas de migration, à vérifier avec les tests existants.

---

## 10. Le reste de Flair

### 10.1 Exports, désinstallation, logs

- **`.flair`** : le coffre n'y est **jamais**, ni dans les exports, ni dans les sauvegardes automatiques. Le résumé d'export le dit : « Le coffre n'est pas inclus : copie son fichier avec `> coffre dossier` ». À l'import, `vault.file` garde sa valeur locale.
- **Désinstallation** : « Tout supprimer » efface aujourd'hui tout le dossier de données (`remove_dir_all`), donc le coffre. **Il doit être épargné**, avec ses copies, et la ligne le dit : « Flair, sa configuration et ses données. Ton coffre est gardé dans … ».
- `requires_reset` d'une mise à jour ne touche pas au coffre.
- **Logs, notifications, `--stats`, messages d'erreur** : jamais un nom de compte, un identifiant, un site, une requête `*`, un chemin de coffre ni une longueur de mot de passe. Seulement « coffre ouvert », « enregistré », le type d'erreur. `Message` dérive `Debug` : tout secret qui y passe est un `SecretText`, dont le `Debug` affiche `[…]`.
- **Test obligatoire** : un scénario complet avec des valeurs repères, logs au niveau `trace`, qui échoue si une valeur repère apparaît dans les logs, `frecency.json`, `history.json`, `config.toml` ou un export `.flair`.

### 10.2 La chaîne de publication

Avec le coffre, **celui qui peut publier une mise à jour de Flair peut lire tous les mots de passe**. Aujourd'hui, chaque push sur `main` publie une pré-version signée avec `FLAIR_SIGNING_KEY`, un secret du dépôt accessible à tout workflow.

**Avant de publier une version avec le coffre**, l'accès au dépôt, à `main` et à cette clé doit être vérifié par Tomu, qui a la liste. Demande-lui si c'est fait avant de commencer C6.

**Dans le code** :
- `keepass` fixé à une version **exacte** (`=0.18.14` ou plus récente) : 4 versions sont sorties entre le 26 et le 28 décembre 2026. Chaque mise à jour est relue et refait tous les tests de la section 13 ;
- `cargo audit` (ou `cargo deny`) dans la CI ;
- plus tard, une signature post-quantique (ML-DSA ou SLH-DSA) **en plus** de minisign, pas à la place.

---

## 11. Dépendances

- **`keepass`** (`save_kdbx4` seulement) : demande Rust 1.89, donc `rust-version` passe de 1.88 à **1.89**. Compile pour `x86_64-pc-windows-msvc` (vérifié avec `cargo check`) ;
- **`chacha20poly1305`** (RustCrypto, 0.11) : rechiffrement en mémoire ;
- **`zeroize`** et **`getrandom`** : déjà présentes par d'autres crates ;
- `windows`, `libc` : fonctionnalités des sections 4.5, 5.3 et 7.

Mesure le poids ajouté au binaire et note-le dans `docs/GUIDE.md`. Toute autre crate doit être justifiée.

---

## 12. Hors périmètre

À ne **pas** faire dans ces jalons, sans les rendre impossibles :
- remplissage automatique dans le navigateur (extension), et raccourci global qui choisirait le compte d'après le titre de la fenêtre ;
- synchronisation entre appareils (mettre le fichier dans un dossier synchronisé marche, sans gestion des conflits) ;
- partage d'un compte, codes à usage unique (TOTP), clés d'accès (passkeys) ;
- import CSV ou d'un autre gestionnaire : passer par KeePassXC, puis ouvrir son fichier ;
- vérification des mots de passe volés en ligne ;
- pièces jointes, groupes et historique : gardés intacts dans le fichier, mais ni affichés ni modifiés ;
- **Windows Hello** : plus tard, seulement pour rouvrir un coffre fermé pendant la même session, la clé restant en mémoire ;
- **fichier clé** : plus tard. C'est ce qui renforcerait le plus le coffre : 256 bits aléatoires rangés ailleurs, sans lesquels un fichier volé est inattaquable même avec un mot de passe maître faible.

---

## 13. Jalons

Chaque jalon se termine comme dans `PROMPT.md` : compilation sur les deux cibles, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `docs/GUIDE.md` à jour (le détail ; le `README.md` reste une vue d'ensemble courte), court résumé de ce qui est fait et de ce qui reste. **Reste sur `dev` jusqu'à la fin de C5** : un push sur `main` publie une pré-version, et avant C5 « Tout supprimer » efface encore le coffre.

1. **C1 — Le coffre** : crate `flair-vault` complète (sections 5.1 à 5.6), `secret_memory`, générateur. Aucune interface. Tests :
   - créer, ouvrir, modifier, supprimer, restaurer, changer le mot de passe maître ;
   - mauvais mot de passe et fichier modifié (chaque octet d'un petit coffre, et chaque longueur tronquée) toujours refusés, sans panique (section 5.5). Paramètres Argon2 réduits, pour les tests seulement ;
   - **aller-retour avec KeePassXC** : un coffre créé par `keepassxc-cli` avec groupe, pièce jointe, historique et corbeille, réécrit par Flair, donne un export XML identique. Installe `keepassxc` dans la CI Linux. Cet essai a déjà réussi à la main avec `keepass` 0.18.14 et KeePassXC 2.7.6 ;
   - fichier modifié pendant l'enregistrement, disque plein, dossier en lecture seule : le coffre d'origine reste intact.
2. **C2 — Chercher et copier** : `*`, `VaultProvider`, écrans 4.1 et 4.2, copie protégée (section 6.1) avec les règles pour les snippets et les macros, compteur de suspension. À la fin, un coffre KeePass existant est utilisable en lecture. Test d'intégration X11 `#[ignore]` : indice KDE présent, effacement à l'échéance, un seul réveil.
3. **C3 — L'éditeur et le générateur** : sections 4.3 et 4.4, `> coffre générer`, dupliquer, corbeille, `> annuler`. Captures avec `--dev-screenshot` en clair et sombre, FR et EN, avec un coffre fictif.
4. **C4 — Écrire au clavier** : section 6.2 sous Windows, X11 et Ubuntu Wayland, `Ctrl+V` et `Ctrl+Maj+V`, choix de la séquence dans l'éditeur. Un tableau d'au moins 30 cas avec un clavier et une fenêtre simulés (séquences, fenêtre qui change au milieu, arrêt, caractère impossible, séquence inconnue : rien de tapé). Test d'intégration X11 `#[ignore]` : une fenêtre à deux champs reçoit l'identifiant et le mot de passe, accents et symboles compris, et le presse-papier n'a pas bougé.
5. **C5 — Commandes et sécurité autour** : sections 7 à 10, captures d'écran exclues, désinstallation, test des valeurs repères.
6. **C6 — Relecture et version** : relecture de sécurité de tout le diff (`/security-review`), `docs/GUIDE.md` avec les limites de la section 1, une ligne dans le `README.md`, version `1.4.0`, `docs/releases/1.4.0.md`. **Ne pose pas le tag toi-même** : c'est à Tomu de le faire.

**À vérifier par Tomu sur un vrai Windows** : `Win+V` ne montre pas un mot de passe copié ; il est effacé après 30 s ; l'ouverture prend moins de 1,5 s ; un outil de capture montre une fenêtre vide quand un mot de passe est affiché ; `Ctrl+V` remplit un formulaire dans Firefox, Chrome et une application, en AZERTY.

---

## 14. Critères d'acceptation

- [ ] `* google`, coffre fermé : une seule ligne, sans aucun nom de compte. Mot de passe maître, puis la liste filtrée.
- [ ] Le mot de passe maître n'est demandé qu'une fois jusqu'à la fermeture de Flair, même après des heures fenêtre cachée.
- [ ] `Entrée` copie le mot de passe et cache Flair ; `Ctrl+Entrée` l'identifiant ; `Ctrl+E` modifie.
- [ ] `Ctrl+V` cache Flair et remplit identifiant et mot de passe dans la fenêtre d'avant, sans toucher au presse-papier et sans valider le formulaire.
- [ ] Changer de fenêtre au milieu arrête la saisie : au plus un caractère, déjà parti, arrive dans la nouvelle fenêtre.
- [ ] `Ctrl+V` dans la recherche normale colle toujours le presse-papier.
- [ ] La page du générateur ressemble à la maquette, avec ses deux onglets **Caractères** et **Mots**, utilisables au clavier comme à la souris ; ses choix sont gardés après un redémarrage de Flair.
- [ ] `$` seul et `$100 → €` se comportent comme avant ; `3 * 4` aussi. Les tests du lexique passent sans modification.
- [ ] Sans `*`, aucun compte n'apparaît nulle part.
- [ ] Aucun mot de passe ne s'affiche dans la liste, même en points. Dans l'éditeur, il est masqué jusqu'à un clic sur l'œil, et de nouveau masqué quand Flair se cache.
- [ ] Un mot de passe copié est absent de l'historique de Windows et effacé après 30 s, sauf si autre chose a été copié.
- [ ] Un snippet collé pendant ce temps ne remet pas le mot de passe dans l'historique ; `{clipboard}` et `clipboard()` valent `""`.
- [ ] Le coffre s'ouvre dans KeePassXC, et un compte ajouté dans KeePassXC apparaît dans Flair au `*` suivant.
- [ ] Couper le courant pendant un enregistrement laisse un coffre lisible (ancien ou nouveau).
- [ ] « Tout supprimer » garde le coffre ; un `.flair` ne le contient jamais.
- [ ] Le test des valeurs repères passe : aucun secret ni nom de compte hors du coffre.
- [ ] Un fichier de coffre abîmé, n'importe où, donne un message et ne ferme jamais Flair.
- [ ] Coffre ouvert, Flair caché : aucun réveil, moins de 40 Mo.
- [ ] Avec `lock_with_session` et `lock_after` désactivés, rien n'est écouté et aucun minuteur n'existe.
