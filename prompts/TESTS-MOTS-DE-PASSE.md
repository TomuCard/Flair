# Flair : essais du coffre de mots de passe, pour Claude Code

Ce fichier est à donner à Claude Code, sur le PC de Tomu. Il se suffit à lui-même.

## Où on en est

Le coffre de mots de passe de Flair (`* google`, `> coffre`) est écrit, jalons **C1 à C5** de [`PROMPT-MOTS-DE-PASSE.md`](PROMPT-MOTS-DE-PASSE.md), sur la branche **`claude/project-thread-r20xv7`** (pull request vers `dev` ; si elle est déjà fusionnée, travaille sur une nouvelle branche partie de `dev`). Le code a été écrit dans un conteneur Linux, **sans Windows et sans vrai bureau** : pour Windows, il a seulement été compilé (`cargo check`). Ton travail est de l'essayer pour de vrai, de corriger ce qui ne marche pas et de dire à Tomu ce qui reste.

**Déjà vérifié, inutile de le refaire à la main** (Linux X11, Xvfb) :
- tous les tests automatiques, `clippy` sans avertissement, compilation pour Windows ;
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

## A. Ce que Claude Code fait seul

### A1. Préparer

1. Branche : `git fetch origin claude/project-thread-r20xv7 && git switch claude/project-thread-r20xv7`.
2. Regarde les résultats de la CI de la pull request : le job `windows-latest` lance déjà les tests sur un vrai Windows.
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
| A2.1 | `cargo test --workspace` (Linux ou WSL, avec `keepassxc` installé : `sudo apt install keepassxc`) | Tout passe. Les deux tests de `keepassxc.rs` ne disent pas « skipped » |
| A2.2 | Les mêmes sous Windows : `cargo test --workspace` avec Rust installé sous Windows, ou le job `windows-latest` de la CI | Tout passe |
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
| W17 | Dans l'éditeur, « Ctrl V écrit » sur « Connexion en deux pages », puis `Ctrl+V` sur une vraie page Google avec l'adresse inventée | L'identifiant, `Entrée`, puis le mot de passe deux secondes après. Si la page est lente, le mot de passe arrive trop tôt : c'est connu, `Ctrl+Maj+V` est la solution | `typing.rs` |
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
