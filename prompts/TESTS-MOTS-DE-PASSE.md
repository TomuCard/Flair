# Flair : essais du coffre de mots de passe, pour Claude Code

Ce fichier est à donner à Claude Code, sur le PC de Tomu. Il se suffit à lui-même : l'état, les règles, une **carte du code** (où est chaque fonction, comment elle marche, quoi regarder quand elle échoue), puis les essais.

## Où on en est

Le coffre de mots de passe de Flair (`* google`, `> coffre`) est écrit, jalons **C1 à C5** de [`PROMPT-MOTS-DE-PASSE.md`](PROMPT-MOTS-DE-PASSE.md), sur la branche **`claude/project-thread-r20xv7`** (pull request vers `dev` ; si elle est déjà fusionnée, travaille sur une nouvelle branche partie de `dev`). Le code a été écrit dans un conteneur Linux, **sans Windows et sans vrai bureau**. Les tests automatiques passent sur un vrai Windows (CI de la pull request), mais personne n'y a encore lancé le coffre à l'écran. Ton travail est de l'essayer pour de vrai, de corriger ce qui ne marche pas et de dire à Tomu ce qui reste.

**Déjà vérifié, inutile de le refaire à la main** (Linux X11, Xvfb, sauf la première ligne) :
- tous les tests automatiques et `clippy`, sous Linux et sous Windows ;
- aller-retour avec `keepassxc-cli` : groupes, pièces jointes, historique et corbeille gardés ;
- à l'écran, avec un clavier simulé : créer un coffre, ajouter un compte, générer, copier, changer le mot de passe maître, supprimer les copies, verrouiller ;
- `Ctrl+V` : le mot de passe seul dans un terminal depuis l'interface ; identifiant, `Tab` et mot de passe dans une fenêtre d'essai, par un test automatique ;
- journaux au niveau le plus bavard : aucun nom de compte, mot de passe ni chemin ;
- mémoire, version optimisée : 37 Mo coffre ouvert et Flair caché, aucun réveil en 20 s.

**Jamais vérifié** : tout ce qui suit.

## Règles

1. **Jamais de vrai compte ni de vrai mot de passe** pendant les essais, et ne demande jamais à Tomu son mot de passe maître. Comptes inventés seulement.
2. En cas de doute entre la sécurité et le confort, **arrête-toi et demande à Tomu**.
3. Corrige sur la branche `claude/project-thread-r20xv7`. Après chaque correction : `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, et un test automatique qui aurait vu le problème quand c'est possible.
4. **Ne pousse rien sur `main` et ne pose pas de tag** : un push sur `main` publie une version. Le jalon C6 (relecture de sécurité, version 1.4.0) n'est pas commencé : avant, demande à Tomu si les vérifications de la section 10.2 de la spec sont faites.
5. Ne copie jamais dans un journal, un commit ou un rapport ce qu'affichent les écrans du coffre.
6. Fais seul tout ce que tu peux faire seul (**A**). Pour le reste (**B** et **C**), donne à Tomu **un essai à la fois**, avec ce qu'il doit voir, et note sa réponse.

---

## Carte du code : ce qui a été fait, et où

Lis cette partie avant de chercher : elle dit, pour chaque fonction, par où passe le code, ce qui est voulu et quel test la couvre. Commence toujours par la ligne de la fonction qui ne marche pas, pas par une recherche dans tout le dépôt.

### Les quatre endroits

| Endroit | Rôle |
|---|---|
| `crates/flair-vault/` | Le fichier `.kdbx` et les secrets. **La seule crate qui lit et écrit le coffre.** Aucune interface, aucun code propre à un système |
| `crates/flair-providers/src/vault.rs` | Les lignes affichées après `*` : recherche, tri, actions possibles sur chaque ligne |
| `crates/flair-app/src/ui/vault/` | Les écrans et les actions. Un fichier par sujet (tableau suivant) |
| `crates/flair-platform/src/` | Ce qui dépend de Windows ou de Linux : `clipboard.rs`, `input/`, `focus/`, `session.rs`, `window.rs`, `secret_memory.rs` |

L'état de l'interface est dans `ui/vault/mod.rs` (`State`), et ses messages passent tous par `on_vault()`, au même endroit. Tout ce qui est long (ouvrir, enregistrer) tourne dans un fil à part avec `work()`, et la réponse revient en message.

### Fonction par fonction

Les chemins `ui/…` et `commands/…` sont dans `crates/flair-app/src/`. Les flèches donnent l'ordre des appels.

| Fonction | Par où ça passe | Tests |
|---|---|---|
| **Le préfixe `*`** | `query()` dans `ui/mod.rs` → `parse_with()` dans `flair-core/src/query.rs` (réglage `providers.vault`) → `VaultProvider`. Coffre fermé : `closed()`. Ouvert : `found()` puis `row()` | `flair-core/src/query.rs`, `flair-providers/src/vault.rs` |
| **Ouvrir, créer, changer le mot de passe maître** | Un seul écran pour les trois : `ui/vault/gate.rs`, `open_gate()` → `submit_gate()` → `Session::open`, `create` ou `change_master` → `gate_opened()` | `ui/vault/tests.rs` |
| **Lire et écrire le fichier** | `flair-vault/src/session.rs` (`update()`) → `file.rs` (`update()`) : relit le fichier, applique le changement, chiffre, **relit ce qu'il vient de chiffrer et compare** (`same()`), range une copie dans `backups/`, puis remplace le fichier d'un coup (`replace()`) | `flair-vault/tests/session.rs`, `keepassxc.rs` |
| **Fichier abîmé ou trop ancien** | `flair-vault/src/header.rs` (`check()`), **avant** la crate `keepass`, qui peut paniquer, et une panique ferme Flair | dans `header.rs` |
| **Entrée, Ctrl+Entrée, Alt+Entrée** | `activate_vault()` dans `ui/vault/mod.rs` → `copy_password()` → `copy_secret()` | `ui/vault/tests.rs` |
| **Copie protégée et effacement** | `set_secret()` dans `flair-platform/src/clipboard.rs` → `write_secret()` (les formats qui excluent de l'historique) ; un seul fil, nommé `clipboard`, qui dort jusqu'à l'échéance puis appelle `clear_secret()`. À la fermeture de Flair : `forget_secret()`, appelé dans `main.rs` | `flair-platform/tests/clipboard.rs` (`#[ignore]`) |
| **Ctrl+V** | `ui/vault/typing.rs` : voir le détail plus bas | dans `typing.rs`, et un essai X11 `#[ignore]` |
| **L'éditeur et l'œil** | `ui/vault/editor.rs` : `edit_account()`, `new_account()`, `account_key()` (clavier), `save_account()` → `Session::save` | `ui/vault/tests.rs` |
| **Corbeille et `> annuler`** | `recycle_account()` et `restore_account()` dans `editor.rs` ; l'annulation est `Undo::Vault` dans `ui/mod.rs` | `ui/vault/tests.rs` |
| **Générateur** | Page : `ui/vault/generator.rs` (`draw()`, `generator_key()`). Tirage et force affichée : `flair-vault/src/generate.rs`. Mots : `flair-vault/src/words/` | dans les deux fichiers |
| **`> coffre`** | Lignes et guide : `commands/vault.rs`. Ce que chaque ligne fait : `vault_command()` dans `ui/vault/commands.rs`. Mots compris : `lexicon/fr.toml` et `en.toml` | dans `commands/vault.rs` |
| **Fermeture du coffre** | `ui/vault/closing.rs` : tout finit dans `close_vault()`. `guard_vault()` démarre ou arrête le minuteur et l'écoute de la session selon les réglages. Verrouillage et veille : `flair-platform/src/session.rs` | `ui/vault/tests.rs`, `session.rs` |
| **Captures d'écran** | `secret_in_clear()` dit si un secret est affiché → `sync_captures()`, appelé après **chaque** message → `hide_from_captures()` dans `flair-platform/src/window.rs` | `ui/vault/tests.rs` |
| **Changement fait ailleurs** (KeePassXC) | `look_at_vault()` : une fois par affichage de Flair, compare la date et la taille du fichier, puis `Session::reload` | `ui/vault/tests.rs` |
| **Exports et désinstallation** | `flair-core/src/archive.rs` (`with_vault_file()`), `flair-platform/src/install.rs` (`remove_except()`), chemins gardés : `vault_paths()` dans `sources.rs` | dans ces fichiers |
| **Journaux sans secret** | `logging.rs` bloque les bibliothèques au niveau `info` | `ui/vault/leaks.rs` : une session complète, puis une recherche de ses valeurs partout |
| **Réglages, textes, dimensions** | `flair-core/src/settings/registry.rs` ; `flair-core/i18n/fr.ftl` et `en.ftl` (`vault-…`) ; `design.rs` et `style.rs` | |

### Le chemin de Ctrl+V, pas à pas

C'est la partie la plus fragile sous Windows. Le code est dans `ui/vault/typing.rs`, sauf quand un autre fichier est nommé.

1. **Quand Flair s'affiche**, `note_paste_target()` (`ui/snippet_paste.rs`) note la fenêtre qui était devant. Si cette fenêtre est fausse ou absente, tout le reste échoue : regarde ici en premier.
2. **`Ctrl+V` appuyé** : `is_paste()` le reconnaît, `type_account()` vérifie avec `typing_refused()` que la frappe est possible. Sinon, la raison s'affiche sur la ligne.
3. **`V` relâché**, et pas avant : `start_typing()` rend le focus (`focus::give_back`), cache Flair et lance le fil `vault-typing`.
4. **Attente** : `type_into()` relâche `Ctrl`, attend `snippets.paste_delay` (50 ms), puis attend jusqu'à 2 s que la bonne fenêtre soit devant. Sinon : « Rien n'a été écrit ».
5. **Frappe** : `Script::play()` envoie un caractère à la fois, avec `macros.type_delay` entre deux, et **vérifie la fenêtre avant chacun**. Sous Windows, les caractères partent en Unicode (`SendInput`, `flair-platform/src/input/windows.rs`), donc sans dépendre du clavier AZERTY ; `Tab` et `Entrée` partent comme de vraies touches.
6. **Fin** : `typing_done()` affiche la notification si la frappe s'est arrêtée.

Selon ce que tu vois :

| Symptôme | À regarder d'abord |
|---|---|
| Rien n'est écrit, et la ligne donne une raison | `typing_refused()`, puis `focus/windows.rs` (`elevated`, `is_shell`) |
| « La fenêtre n'est pas revenue » | `give_back()` et `wait()` dans `focus/windows.rs`. Les macros utilisent les mêmes : essaie une macro pour savoir si le problème vient du coffre |
| Il manque les premiers caractères | L'application est lente : essaie `snippets.paste_delay` à 200 |
| Des caractères manquent au milieu | Essaie `macros.type_delay` à 20 |
| L'identifiant est bon, le mot de passe arrive dans le même champ | Le `Tab` est parti trop vite, ou la page le bloque : essaie `macros.type_delay` à 50 |
| Un raccourci de l'application se déclenche | `Ctrl` est encore enfoncé : `release_held()` dans `input/windows.rs` |

### Ce que disent les journaux

Un fichier par jour dans `%LOCALAPPDATA%\Flair\logs` (Linux : `~/.local/share/flair/logs`). La dernière ligne écrite dit où le code s'est arrêté :

| Action | Lignes attendues, dans l'ordre |
|---|---|
| Ouvrir | `vault opened`, `vault open` |
| Enregistrer | `vault saved`, `account saved` |
| Copier | `password copied` avec `copied=true` |
| `Ctrl+V` | `typing an account` (`stop_key=true` si `Échap` est bien écouté), puis `account typed` ou `typing stopped` avec la cause |
| Fermer | `vault closed` |
| Écoute de la session | `session: watched`, puis `session: no longer watched` (niveau `debug`) |
| Captures | `window out of the captures`, `hidden=true` ou `false` (niveau `debug`) |
| Fichier lu à nouveau | `vault changed elsewhere, read again` |

Une erreur du coffre s'écrit `vault: …`, avec un texte de `VaultError` (`flair-vault/src/lib.rs`). Le texte affiché correspondant est dans `ui/vault/mod.rs` (`Failure`).

### Voulu, à ne pas « corriger »

- La frappe commence quand `V` est **relâché**, et n'appuie pas sur `Entrée` à la fin.
- Connexion en deux pages : le mot de passe est copié, pas tapé. Si la page suivante ne vient pas, il s'écrirait en clair dans le champ de l'identifiant.
- Coffre fermé, `* google` montre une seule ligne, sans dire si un compte existe.
- Le mot de passe ne s'affiche jamais dans la liste, même en points.
- `* …` est effacé quand Flair se cache, même avec `keep_last_query`.
- L'identifiant copié est un texte ordinaire : il reste dans `Win+V` et n'est pas effacé.
- `{clipboard}` et `clipboard()` sont vides tant qu'un mot de passe est dans le presse-papier.
- Flair est absent des captures dès que la page du générateur est ouverte, et revient 0,2 s après.
- Enregistrer prend environ une seconde : le fichier est relu et vérifié avant d'être remplacé.
- `> verrouiller coffre` n'est proposé sous `> verrouiller` que si le coffre est ouvert.
- Un coffre qui demande un **fichier clé** répond « Mot de passe incorrect » : rien dans le fichier ne permet de faire la différence. Les coffres KDBX 3 sont refusés.
- KeePassXC 2.7.10 répond parfois « Cannot process 0 length data » en enregistrant un coffre de Flair (environ une fois sur 500) : c'est un défaut de KeePassXC avec ChaCha20, le fichier n'est pas touché. Enregistre à nouveau.
- Une séquence KeePass que Flair ne connaît pas ne tape **rien**, plutôt que la moitié.

### Voir un écran sans tout préparer

Avec un coffre inventé, dans un dossier temporaire :

```bash
flair --show --dev-editor "vault:edit+eye" --dev-screenshot compte.png
```

Écrans : `unlock`, `create`, `change`, `generator`, `words`, `new`, `edit`, `list`. On peut ajouter `+eye`, `+copy`, `+tab`, `+down`, `+right`. Et pour les tests d'une seule partie : `cargo test -p flair-app vault`, `cargo test -p flair-vault`, `cargo test -p flair-providers vault`.

---

## A. Ce que Claude Code fait seul

### A1. Préparer

1. Branche : `git fetch origin claude/project-thread-r20xv7 && git switch claude/project-thread-r20xv7`.
2. Regarde les résultats de la CI de la pull request : elle doit être verte sous Windows et sous Linux.
3. **Sauvegarde les données actuelles de Flair** avant tout essai, pendant que Flair est fermé (`flair.exe --quit`) : copie `%APPDATA%\Flair` (réglages) et `%LOCALAPPDATA%\Flair` (données) dans un autre dossier. Dis à Tomu où. L'essai R3 les efface exprès.
4. Compile pour Windows, depuis WSL :

   ```bash
   cargo install cargo-xwin && rustup target add x86_64-pc-windows-msvc
   cargo xwin build --release --target x86_64-pc-windows-msvc -p flair-app
   ```

   Copie `flair.exe` dans un dossier à part sous `C:\`, lance-le, et choisis « Utiliser sans installer ». Une seule instance peut tourner : la version installée doit être fermée. Garde la version installée sur le PC : sans son raccourci du menu Démarrer, Windows refuse les notifications, et les messages attendent la prochaine ouverture de Flair. N'accepte pas de mise à jour pendant les essais.
5. Mets les journaux au plus bavard pour les essais : `> config log_level trace`, puis `> redémarrer flair`. Remets `info` à la fin.

### A2. Tests automatiques

| # | Commande | Attendu |
|---|---|---|
| A2.1 | `cargo test --workspace` (Linux ou WSL, avec `keepassxc` installé : `sudo apt install keepassxc`) | Tout passe. Les tests de `keepassxc.rs` ne disent pas « skipped » |
| A2.2 | Le job `windows-latest` de la CI de la pull request, qui lance les mêmes sous Windows | Vert (déjà passé le 30/12) |
| A2.3 | `cargo test -p flair-platform --lib session -- --ignored` (demande `dbus-daemon`) | Passe |
| A2.4 | `cargo install cargo-audit --locked && cargo audit` | Aucune vulnérabilité ; des avertissements « unmaintained » sont acceptés |

### A3. Coupure pendant un enregistrement (Windows)

Crée un coffre d'essai avec quelques comptes, puis répète 20 fois : modifier un compte, `Ctrl+Entrée`, et tuer `flair.exe` à un moment au hasard dans la seconde qui suit (`taskkill /F /IM flair.exe`). **Attendu** : le fichier s'ouvre toujours avec le même mot de passe, avec l'ancienne ou la nouvelle valeur, et il ne reste pas de fichier temporaire qui s'accumule à côté. Si simuler les touches est trop fragile, fais-le avec un petit programme d'essai autour de `flair_vault::Session::save`.

### A4. Journaux, après tous les essais

Cherche dans `%LOCALAPPDATA%\Flair\logs`, `frecency.json`, `history.json`, et dans un export `.flair` (c'est un ZIP) : les noms, identifiants, sites et mots de passe inventés pour les essais, les mots tapés après `*`, le chemin du coffre, les titres des fenêtres. **Attendu** : rien, nulle part. (`config.toml` contient le chemin si un fichier a été choisi : c'est normal.)

---

## B. Windows, avec Tomu

Enregistre cette page et ouvre-la dans les navigateurs. Elle montre en clair ce qui arrive dans chaque champ (compte inventé seulement), et devient rouge si le formulaire est validé tout seul :

```html
<!doctype html><meta charset="utf-8"><title>Connexion - Essai Flair</title>
<form onsubmit="document.body.style.background='#c00';return false">
<p>Identifiant <input id="u" autofocus size="50"></p>
<p>Mot de passe <input id="p" type="password" size="50"></p>
<p><button>Se connecter</button> <button type="button" onclick="deux()">Page 2</button></p></form>
<pre id="o"></pre>
<script>
const show=()=>o.textContent='Identifiant  : '+u.value+'\nMot de passe : '+p.value;
document.addEventListener('input',show);
function deux(){document.removeEventListener('input',show);document.body.innerHTML='<p>Page 2 : <input id="q" autofocus size="50"></p><pre id="r"></pre>';
q.focus();q.oninput=()=>r.textContent=q.value}
</script>
```

Compte d'essai : nom « Essai », identifiant `zoé@exemple.fr`, mot de passe `Pâs$ é#{[€ — W^w~"\|@]}` (exprès difficile sur un clavier AZERTY), site `https://example.com`.

### Le coffre et son mot de passe

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| W1 | `*` puis « Créer un coffre », `Ctrl+G` | Une phrase de six mots français s'affiche. Il faut la retaper dans les deux champs, puis `Entrée` deux fois. Le coffre s'ouvre | `ui/vault/gate.rs` |
| W2 | Quitter Flair, le relancer, `* essai`, `Entrée`, mot de passe, et **chronométrer** entre `Entrée` et la liste | Moins de **1,5 s**. Au-delà, **demande à Tomu avant de baisser les paramètres d'Argon2** | `flair-vault/src/file.rs` |
| W3 | Mauvais mot de passe | « Mot de passe incorrect », le texte est sélectionné, on peut retaper tout de suite | `gate.rs` |
| W4 | `Verr. Maj` activé sur cet écran, puis désactivé | « Verr. Maj est activé » apparaît puis disparaît | `flair-platform/src/input` |
| W5 | Cacher Flair pendant une heure ou plus, puis `* essai` | Le mot de passe maître n'est pas redemandé | `ui/vault/closing.rs` |

### Copier

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| W6 | `* essai`, `Entrée`, puis **`Win+V`** (historique activé) | Le mot de passe **n'est pas** dans la liste. `Ctrl+V` dans le Bloc-notes le colle bien | `flair-platform/src/clipboard.rs` |
| W7 | Attendre 30 s, recoller | Rien ne se colle | même fichier |
| W8 | Copier un mot de passe, copier aussitôt un autre texte, attendre 30 s | L'autre texte est toujours là | même fichier |
| W9 | Copier un mot de passe, puis `> quitter` tout de suite, recoller | Rien ne se colle | même fichier |
| W10 | Copier un mot de passe, puis utiliser un snippet qui contient `{clipboard}`, puis un snippet simple | Le mot de passe n'apparaît pas dans le snippet ni dans son aperçu. Après le deuxième, `Win+V` ne le montre toujours pas | `ui/snippet_paste.rs` |
| W11 | `Ctrl+Entrée` et `Alt+Entrée` | L'identifiant est copié ; le site s'ouvre et le mot de passe est copié | `ui/vault/mod.rs` |

### Écrire avec `Ctrl+V`

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| W12 | Curseur dans « Identifiant » de la page d'essai, ouvrir Flair, `* essai`, garder `Ctrl` enfoncé | La ligne dit « V  Écrire dans « Connexion - Essai Flair… » » | `ui/view.rs` |
| W13 | Appuyer sur `V`. Refaire dans **Firefox, Chrome et Edge**, en AZERTY | Les deux champs sont **exactement** ceux du compte, accents et symboles compris. La page **ne devient pas rouge** | `ui/vault/typing.rs`, `flair-platform/src/input/windows*` |
| W14 | Pareil dans une vraie application (Steam, Discord, un logiciel de bureau) avec le compte inventé, sans valider | Les deux champs sont remplis | même fichier |
| W15 | Presse-papier avec « avant », puis `Ctrl+V` sur un compte | Le presse-papier contient toujours « avant » | `typing.rs` |
| W16 | `Page 2`, puis `Ctrl+Maj+V` | Le mot de passe seul | `typing.rs` |
| W17 | Dans l'éditeur, « Ctrl V écrit » sur « Connexion en deux pages », puis `Ctrl+V` sur une vraie page Google avec l'adresse inventée | L'identifiant et `Entrée` sont tapés, puis le mot de passe est **copié**, avec une notification, et se colle sur la page suivante. Il n'est jamais tapé tout seul (choix de Tomu pendant les essais) | `typing.rs` |
| W18 | `> config macros.type_delay 100`, `Ctrl+V`, et changer de fenêtre au milieu (`Alt+Tab`) | La saisie s'arrête, avec la notification « la fenêtre a changé ». Au plus **un** caractère dans l'autre fenêtre. La notification ne nomme pas le compte | `typing.rs`, `flair-platform/src/focus/windows.rs` |
| W19 | Pareil, mais appuyer sur `Échap` au milieu, puis avec le raccourci de Flair | Arrêt immédiat dans les deux cas | `flair-platform/src/expansion/windows.rs` |
| W20 | Terminal lancé **en administrateur** au premier plan, puis `Ctrl+V` sur un compte ; pareil après un clic sur le bureau, puis sur la barre des tâches | Rien n'est tapé ; la ligne explique pourquoi et propose `Entrée` | `flair-platform/src/focus/windows.rs`, `is_shell` |
| W21 | Garder `Ctrl+V` enfoncé longtemps ; taper `Ctrl+V` dans la recherche normale (sans `*`) | Rien ne se répète dans la fenêtre cible ; dans la recherche normale, `Ctrl+V` colle comme avant | `ui/key_guard.rs` |

Remets ensuite `> config macros.type_delay défaut`.

### Voir, modifier, générer

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| W22 | `Ctrl+E` sur le compte, clic sur l'œil, puis **capture d'écran** (`Win+Maj+S`) et partage d'écran (Discord, Teams ou OBS) | Tant que le mot de passe est visible, Flair est **absent** de la capture et du partage. L'œil refermé, il y revient. À l'écran, ni clignotement, ni ombre ou coins arrondis perdus | `ui/vault/closing.rs` (`sync_captures`), `flair-platform/src/window.rs` |
| W23 | Pareil sur la page du générateur (`> coffre générer`) et avec la phrase de W1 | Pareil. La page ressemble à [`maquette-generateur.png`](maquette-generateur.png), au clavier comme à la souris | `ui/vault/generator.rs` |
| W24 | Écran réglé à 125 % ou 150 % | Aucun texte coupé dans l'éditeur, le générateur et `> aide coffre` | `design.rs` |
| W25 | Modifier le mot de passe, cacher Flair, le rouvrir | Le brouillon est là, **masqué**. `Ctrl+Entrée` : « Enregistrement… », puis la liste | `ui/vault/editor.rs` |
| W26 | `Ctrl+Suppr` deux fois, puis `> annuler` | Le compte part, puis revient | `editor.rs` |

### Avec KeePassXC

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| K1 | `> coffre dossier`, ouvrir le fichier dans KeePassXC avec le mot de passe maître | Il s'ouvre, tout est là | `flair-vault/src/file.rs` |
| K2 | Y ajouter un compte dans un groupe, avec une pièce jointe, enregistrer. Puis `*` dans Flair | Le compte apparaît dans Flair sans rien rouvrir | `session.rs` (`reload`) |
| K3 | Changer le mot de passe de ce compte dans Flair, recharger dans KeePassXC | Groupe et pièce jointe intacts, l'ancien mot de passe dans l'historique | `flair-vault/src/entry.rs` |
| K4 | `> coffre ouvrir`, choisir un autre `.kdbx` | La fenêtre de fichiers passe devant, Flair ne se cache pas, puis il demande le mot de passe de ce fichier. Après l'essai, `> config vault.file défaut` revient au coffre de Flair | `ui/vault/mod.rs` (`pick_vault`) |

### Fermer

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| F1 | `> verrouiller coffre`, puis `> verrouiller` | Le premier ferme le coffre, le second verrouille la session Windows | `commands/vault.rs` |
| F2 | `> config vault.lock_with_session oui`, ouvrir le coffre, `Win+L`, revenir. Refaire avec la **mise en veille**, et avec une connexion Bureau à distance si Tomu en a une | Le coffre est fermé à chaque fois | `flair-platform/src/session.rs` |
| F3 | Le même réglage sur `non` | Le coffre reste ouvert après `Win+L` | `closing.rs` |
| F4 | `> config vault.lock_after 1`, ouvrir le coffre, attendre une minute sans y toucher | Fermé. Avec `* …` tapé entre-temps, la minute repart | `closing.rs` |
| F5 | `> coffre mot de passe` : l'ancien, le nouveau deux fois. Puis « Supprimer les copies de sauvegarde » (second `Entrée` demandé) | Le coffre s'ouvre avec le nouveau seulement ; le dossier `backups` à côté du coffre est vide | `ui/vault/commands.rs` |
| F6 | Copier un mot de passe, puis `> verrouiller coffre` dans les 30 s | Le presse-papier est vidé tout de suite | `closing.rs` |

### Autour

| # | Faire | Attendu | Si ça rate |
|---|---|---|---|
| R1 | Coffre ouvert, Flair caché depuis 10 s : `flair.exe --stats`, et de nouveau une minute après | Moins de 40 Mo, et le nombre de réveils n'a pas bougé | `closing.rs`, `clipboard.rs` |
| R2 | `> exporter`, puis importer sur le même PC | L'écran dit que le coffre n'est pas inclus ; après l'import, `vault.file` et le coffre n'ont pas changé | `flair-core/src/archive.rs` |
| R3 | **En dernier, sauvegarde de A1 faite, copie de `flair.exe` faite (il s'efface lui-même), avec un coffre d'essai** : `> désinstaller`, lire la ligne « Tout supprimer », puis la valider | La ligne donne l'emplacement du coffre gardé. Ensuite `%LOCALAPPDATA%\Flair` contient encore `vault\` avec le coffre et ses copies, et plus aucun réglage, historique ni index ; `%APPDATA%\Flair` n'existe plus | `flair-platform/src/install.rs` (`remove_except`) |
| R4 | Remettre la sauvegarde de A1, relancer Flair et choisir « Installer Flair » (R3 a retiré le raccourci du menu Démarrer) | Flair retrouve ses réglages | `install.rs` |

---

## C. Ubuntu (GNOME, Wayland), si Tomu a la machine

Pas WSLg, qui n'a ni les portails ni GNOME Shell. L'extension GNOME de Flair est installée avec lui, et GNOME ne la charge qu'à la session suivante.

| # | Faire | Attendu |
|---|---|---|
| U1 | `cargo test -p flair-platform --test wayland_portal -- --ignored --nocapture --test-threads 1` | Passe |
| U2 | `Ctrl+V` sur le compte d'essai, page d'essai dans Firefox | La première fois, GNOME demande l'autorisation (la même que pour les macros). Ensuite les deux champs sont remplis, accents et symboles compris, ou un message dit qu'un caractère est impossible à taper et **rien** n'est tapé |
| U3 | Extension désactivée | La ligne dit que Flair ne voit pas les fenêtres et propose `Entrée` ; rien n'est tapé |
| U4 | Copier un mot de passe, le coller dans une application Wayland, attendre 30 s | Il se colle, puis il est effacé. Avec une extension d'historique du presse-papier, note si elle le garde : rien ne l'en empêche sous Linux, et le guide ne doit pas promettre le contraire |
| U5 | `vault.lock_with_session`, puis `Super+L`, puis la mise en veille | Le coffre est fermé dans les deux cas |
| U6 | Choix d'un fichier (`> coffre ouvrir`), changement de fenêtre et `Échap` pendant une saisie lente | Comme sous Windows |
| U7 | Dans les journaux, chercher « the vault key cannot be kept out of the swap file » | Absent |

---

## À la fin

1. Remets `log_level` sur `info` et les données de Tomu (A1), supprime les coffres d'essai.
2. Coche dans la section 14 de la spec ce qui est vérifié.
3. Donne à Tomu un tableau court : essai, résultat, ce qui a été corrigé, ce qui reste. **Dis franchement ce qui n'a pas été essayé.**
4. Demande-lui ces deux avis :
   - `Ctrl+V` n'appuie pas sur `Entrée` à la fin : lui faut-il l'inverse (`vault.type_enter`) ?
   - la fermeture avec la session est désactivée par défaut : veut-il l'activer ?
