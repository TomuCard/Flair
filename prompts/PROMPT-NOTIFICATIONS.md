# Flair — Notifications, cahier des charges pour Claude Code

## Rôle

Tu es le développeur Rust senior qui a construit **Flair** (voir [`PROMPT.md`](PROMPT.md), [`PROMPT_SNIPPET.md`](PROMPT_SNIPPET.md) et [`README.md`](../README.md)). Flair est en version 1.2.0. Tu ajoutes les **notifications** : quand Flair est caché et que quelque chose a raté, ou qu'une action de l'utilisateur est nécessaire, Flair le dit tout de suite par une notification du système, au lieu d'attendre qu'on rouvre sa fenêtre.

Ce travail passe **avant les macros** ([`PROMPT-MACRO.md`](PROMPT-MACRO.md)) : une macro jouée par son raccourci global ne montre jamais Flair, et ses erreurs passeront par ces notifications.

**Toutes les règles de `PROMPT.md` restent valables** et priment en cas de doute : sobriété (aucun réveil au repos), aucun texte en dur (Fluent, FR et EN), mots des commandes dans les fichiers de langue, registre unique des réglages, vie privée des logs, qualité du code. Ce document ne liste que ce qui est **nouveau** ou **différent**.

Avant d'écrire du code, **lis le code existant** concerné, au minimum : `flair-app/src/ui/mod.rs` (`Flair::new`, `notices_for`, `hotkey_notice`, `info_rows`, `notices`, `start_visible`), `flair-app/src/ui/snippet_paste.rs` (`paste_notice`, `paste_failed`, `explains_copy`), `flair-app/src/{main,external,services,config_watch,updater,stats}.rs`, `flair-platform/src/{install,ipc}.rs`, `flair-platform/src/hotkey/portal.rs` (exemple d'appel D-Bus avec `zbus`), `flair-core/src/settings/registry.rs`.

---

## 1. Le principe

1. **Seulement quand Flair est caché.** Si la fenêtre de Flair est affichée au moment de l'événement, le message reste une ligne dans Flair, comme aujourd'hui. Pas de notification.
2. **Seulement en cas de problème ou d'action nécessaire.** Jamais pour dire que tout s'est bien passé : un snippet collé, une macro terminée, un import réussi ne notifient pas.
3. **Notifications natives du système**, jamais une fenêtre dessinée par Flair : elles ne prennent pas le focus (essentiel pendant un collage ou une macro), respectent le mode Ne pas déranger et restent dans le centre de notifications.
4. **Une seule notification de Flair à la fois** : une nouvelle remplace la précédente. Une erreur qui se répète ne fait pas de rafale.
5. **Silencieuses** : pas de son.
6. **Un clic ouvre Flair sur le problème** (le réglage du raccourci, les erreurs de configuration, l'éditeur d'une macro à la bonne ligne…).

Pas d'icône qui bouge dans la zone de notification, pas de badge, pas de notification permanente « Flair tourne ».

---

## 2. L'avis : un seul objet, deux façons de le montrer

```rust
// flair-core/src/notice.rs
pub struct Notice {
    pub kind: NoticeKind,          // stable : statistiques, logs, tests
    pub title: String,             // traduit, court (une ligne)
    pub body: Option<String>,      // traduit, une ou deux phrases
    pub target: Option<NoticeTarget>, // ce qu'ouvre un clic
}

pub enum NoticeTarget {
    /// Une requête à mettre dans le champ (`> raccourci`, `> config hotkey`…).
    Query(String),
    /// Les lignes d'erreur de configuration (champ vide).
    ConfigIssues,
    // Ajouté avec les macros : l'éditeur d'une macro, à une ligne ou sur le champ du raccourci.
}
```

`Flair::notify(notice)` est **le seul chemin** pour tous les messages de la section 3 :

- **Flair affiché** : l'avis devient la ligne d'information en tête de la liste, comme `paste_notice` aujourd'hui.
- **Flair caché** : l'avis est gardé comme **avis en attente** (un seul ; le nouveau remplace l'ancien) **et** envoyé comme notification si `notifications.enabled` et si le système l'accepte.
- **Clic sur la notification** : Flair s'affiche sur la cible de l'avis ; l'avis est lu.
- **Flair rouvert autrement** (raccourci, icône) alors qu'un avis est en attente : l'avis s'affiche en ligne en tête, comme aujourd'hui, et la notification est **retirée** du centre de notifications. Un avis est donc lu une seule fois, d'un côté ou de l'autre.
- **Notifications désactivées ou indisponibles** : seul l'avis en attente reste, c'est-à-dire le comportement actuel. Rien n'est perdu.

Les **problèmes durables** (configuration invalide, raccourci indisponible) gardent leurs lignes actuelles (`notices`, affichées tant que le champ est vide et que le problème existe). La notification n'en est que l'alerte, envoyée **une fois**, quand le problème apparaît.

---

## 3. Ce qui notifie

| Événement (Flair caché) | Titre / texte (FR) | Clic |
|---|---|---|
| Snippet non collé : la fenêtre a changé, touches refusées (`PasteError::NotFocused`, `Keys`, `TypedOn` hors expansion) | « Snippet copié, pas collé » / « Collez-le avec Ctrl+V. » | Flair |
| Snippet vers une application lancée en administrateur (aujourd'hui `explains_copy`) | « Snippet copié, pas collé » / « Windows bloque le collage dans une application lancée en administrateur. Collez-le avec Ctrl+V. » | Flair |
| Presse-papier indisponible (`PasteError::Clipboard`) | « Snippet ni collé ni copié » / « Le presse-papier est indisponible. » | Flair |
| Raccourci de Flair impossible à enregistrer au démarrage (`Taken`, `Failed`, `DesktopConflict`) | « Raccourci Alt+Espace indisponible » / « Une autre application l'utilise. Cliquez pour en choisir un autre. » | `> raccourci` |
| Configuration invalide au démarrage, ou après une modification de `config.toml`, d'un thème ou d'un lexique pendant que Flair est caché (rechargement à chaud) | « Erreur dans la configuration » / la première erreur (« config.toml, ligne 12 : … ») et « + 1 autre » s'il y en a plus | lignes d'erreur |
| Mise à jour annulée au démarrage (`take_rollback_notice`) | « Mise à jour annulée » / « La version 1.3.0 ne démarrait pas : Flair est revenu à la 1.2.0. » | Flair |

Restent **sans notification**, comme aujourd'hui :
- l'expansion d'un mot-clé qui n'a pas pu remplacer le texte (`keyword not replaced`) : le texte de l'utilisateur est intact, rien à dire ;
- ce qui arrive quand Flair est affiché : mise à jour disponible, import, export, réindexation, erreurs des commandes `>` ;
- les messages après une action lancée par l'utilisateur qui attend devant Flair : « Flair est installé », « Flair est à jour (1.3.0) » après `> mise à jour`.

Les macros ajouteront leurs propres avis (erreur d'une macro, raccourci d'une macro indisponible), avec les cibles correspondantes.

### 3.1 Changement de comportement au démarrage

Aujourd'hui, un problème au démarrage (configuration invalide, raccourci pris, mise à jour annulée) **force l'affichage de la fenêtre** (`start_visible`). Au démarrage de la session, cela fait surgir Flair et lui donne le focus au milieu de ce que fait l'utilisateur.

Nouveau comportement : quand Flair démarre **caché** (lancement à l'ouverture de la session), ces problèmes sont **notifiés** et la fenêtre reste cachée. Si les notifications sont désactivées ou indisponibles, la fenêtre s'affiche comme aujourd'hui. Quand l'utilisateur vient de demander quelque chose (`--show`, `> redémarrer flair`, fin d'installation, fin de mise à jour, double-clic sur un `.flair`), la fenêtre s'affiche comme aujourd'hui.

---

## 4. Windows

- **Notifications « toast »** de WinRT, avec la crate `windows` déjà présente (fonctionnalités `UI_Notifications`, `Data_Xml_Dom`, `Foundation`) : `ToastNotificationManager::CreateToastNotifierWithId("Flair")`, contenu XML `ToastGeneric` (titre, texte), `<audio silent="true"/>`.
- **Identité de l'application (AUMID)** : une application de bureau non empaquetée n'a le droit d'afficher des notifications que si un raccourci du menu Démarrer porte son identifiant. `install.rs` crée déjà `Flair.lnk` : ajoute-lui la propriété `System.AppUserModel.ID = "Flair"` (`IPropertyStore`, `PKEY_AppUserModel_ID`), et appelle `SetCurrentProcessExplicitAppUserModelID("Flair")` au démarrage. Les installations existantes doivent recevoir la propriété : vérifie que la mise à jour réécrit le raccourci, sinon réécris-le au premier démarrage d'une nouvelle version.
- **Remplacement** : `Tag` et `Group` fixes (`"flair"`) : une nouvelle notification remplace la précédente. **Retrait** (avis lu dans Flair) : `ToastNotificationManager::History().RemoveGroupedTagWithId("flair", "flair", "Flair")`.
- **Clic, même depuis le centre de notifications** : activation par **protocole**, sans serveur COM. La notification porte `activationType="protocol"` et `launch="flair:notice/<n>"`. `install.rs` enregistre le protocole `flair:` dans `HKCU\Software\Classes\flair` (`URL Protocol`, commande `"…\flair.exe" --notice "%1"`), comme l'association `.flair` ; `--uninstall` le retire. `flair --notice <uri>` transmet à l'instance en cours par IPC (comme `--toggle` et l'ouverture d'un `.flair`), puis quitte. `<n>` est un numéro d'avis : un avis plus ancien que celui en attente est ignoré (Flair s'affiche simplement). L'URI n'est jamais exécutée telle quelle, seul `notice/<nombre>` est accepté.
- **Notifications coupées pour Flair** dans les paramètres de Windows : `ToastNotifier::Setting()` le dit ; Flair n'envoie alors rien et garde l'avis en attente.
- **À vérifier sur un vrai Windows 10 et 11** : affichage sans le raccourci (installation portable, `cargo run`), clic depuis le centre de notifications quand Flair tourne, remplacement, retrait. Sans raccourci, Flair n'envoie rien (l'avis en attente suffit), et le README le dit.

## 5. Linux

- Service standard **`org.freedesktop.Notifications`** sur le bus de session, avec `zbus` (déjà utilisé par `hotkey/portal.rs`), sur le runtime Tokio déjà démarré pour l'icône de notification. GNOME, KDE et la plupart des bureaux l'implémentent, sous X11 comme sous Wayland.
- `Notify` : `app_name = "Flair"`, `app_icon = "flair"` (l'icône installée dans `hicolor`), `replaces_id` = l'identifiant de la notification précédente de Flair (remplacement), action `["default", ""]` (clic sur la notification), indices `desktop-entry = "flair"`, `urgency = 1`, `suppress-sound = true`, `expire_timeout = -1`.
- **Clic** : signal `ActionInvoked(id, "default")`. Le signal `ActivationToken`, quand il arrive avant, donne un jeton d'activation : utilise-le pour que la fenêtre de Flair ait le droit de prendre le focus (Wayland : `xdg-activation` ; X11 : identifiant de démarrage), si la couche fenêtre le permet ; sinon ignore-le.
- **Écoute** : Flair n'écoute `ActionInvoked`, `ActivationToken` et `NotificationClosed` (filtrés sur son identifiant) **que tant qu'une de ses notifications existe** ; l'écoute s'arrête à `NotificationClosed`, au retrait ou au remplacement. Rien n'est écouté quand il n'y a pas de notification.
- **Retrait** : `CloseNotification(id)`.
- Ajoute `X-GNOME-UsesNotifications=true` au `flair.desktop` installé, pour que Flair apparaisse dans Paramètres › Notifications de GNOME (l'utilisateur peut y couper ou garder les notifications de Flair).
- Pas de service de notifications sur le bus (bureau minimal) : Flair n'envoie rien, l'avis en attente suffit.

---

## 6. Vie privée, sobriété, journal

- Les notifications s'affichent aussi sur l'écran de verrouillage et restent dans l'historique du système : **jamais** de texte de snippet, de contenu du presse-papier, de texte tapé ou collé, de script, de valeur d'argument ni de titre de fenêtre. Les noms choisis par l'utilisateur (nom d'une macro) et les noms de fichiers de configuration sont permis.
- **Aucun réveil en plus** : une notification part au moment de l'événement, quand Flair est déjà réveillé pour le traiter. Aucun minuteur. Sous Linux, l'écoute des signaux n'existe que pendant la vie d'une notification ; sous Windows, rien n'est écouté (le clic lance `flair --notice`).
- Logs : seulement le `kind` de l'avis et le résultat de l'envoi, jamais le texte.
- `flair --stats` : « Notifications : 3 envoyées ».

---

## 7. Réglages et commandes

```toml
[notifications]
enabled = true                 # notifier les problèmes quand Flair est caché
```

- Au **registre** (`settings/registry.rs`) et à `Config`, avec nom, description et alias FR/EN ; pas de migration (nouvelle section avec valeur par défaut) : vérifie-le avec les tests de migration.
- `> notifications on|off` (FR `> notifications oui|non`), raccourci vers `notifications.enabled`, mots dans les fichiers de langue (`notifications = ["notifications", "notifs"]`).
- `> notifications test` : envoie un avis d'essai **une seconde après** que Flair s'est caché (un seul réveil différé, comme `resources.trim_memory_after`) (« Les notifications de Flair marchent »), pour vérifier les permissions du système. Une ligne le dit avant (« Flair va se cacher et envoyer une notification d'essai »). C'est la seule notification qui ne signale pas un problème.
- Catégorie d'aide existante qui convient (Actions de Flair) ; ajoute ces commandes à `> aide`.

---

## 8. Où mettre le code

```
flair-core/src/notice.rs            Notice, NoticeKind, NoticeTarget ; sans dépendance UI ni OS
flair-platform/src/notify/
├── mod.rs                          send(notice, n) -> Sent, withdraw(), is_available() ; le clic remonte par `External::NoticeClicked(n)`
├── windows.rs                      toasts WinRT, AUMID, protocole `flair:`
└── linux.rs                        org.freedesktop.Notifications avec zbus
flair-app/src/ui/notices.rs         Flair::notify, avis en attente, affichage, clic, retrait
```

`flair-platform/src/install.rs` : propriété AUMID du raccourci et protocole `flair:` (Windows), `X-GNOME-UsesNotifications` (Linux). `main.rs` : option `--notice`.

---

## 9. Tests

- **Routage** (sans OS, avec un `Notifier` simulé) : Flair affiché → ligne, rien d'envoyé ; caché → avis en attente et envoi ; deuxième avis → remplace le premier (un seul en attente, un seul affiché) ; réaffichage → ligne en tête et retrait ; clic → cible ouverte, avis lu ; clic sur un ancien numéro → simple affichage ; `enabled = false` ou notifieur indisponible → avis en attente seulement.
- **Démarrage** (section 3.1) : caché avec un raccourci pris → notification et fenêtre cachée ; notifications indisponibles → fenêtre affichée comme avant ; après `> redémarrer flair` → fenêtre affichée.
- **Chaque événement** de la section 3 produit le bon `NoticeKind`, des textes FR et EN non vides, et aucun texte d'utilisateur (test avec un snippet dont le texte est connu : il n'apparaît dans aucun champ de l'avis).
- **Linux** : test d'intégration marqué `#[ignore]` qui lance un petit service `org.freedesktop.Notifications` factice sur un bus de session de test (`dbus-daemon --session`), vérifie `Notify` (indices, `replaces_id`), simule `ActionInvoked` et vérifie le clic.
- **Windows** : vérification manuelle décrite dans le README (`> notifications test`, clic depuis le centre de notifications).

---

## 10. Jalons

Chaque jalon se termine comme dans `PROMPT.md` : compilation sur les deux cibles, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `README` à jour (nouvelle section courte « Notifications »), court résumé de ce qui est fait et de ce qui reste.

1. **N1 — Avis et Linux** : `Notice`, `Flair::notify`, avis en attente, retrait, clic ; `notify/linux.rs` ; réglage et `> notifications` (y compris `test`) ; `--stats`.
2. **N2 — Windows** : toasts, AUMID sur le raccourci (installations existantes comprises), protocole `flair:` et `--notice`, remplacement, retrait, paramètre coupé dans Windows.
3. **N3 — Brancher les événements** : section 3 (snippets, raccourci, configuration au démarrage et à chaud, mise à jour annulée), changement du démarrage (section 3.1), textes FR et EN.

Pas de version à part : les notifications sortent avec les macros, en 1.3.0. Si Tomu veut les publier avant, ce sera la 1.3.0 et les macros passeront en 1.4.0.

---

## 11. Critères d'acceptation

- [ ] Flair caché, `Entrée` sur un snippet puis changement de fenêtre avant le collage : une notification « Snippet copié, pas collé » apparaît, sans son et sans prendre le focus ; un clic ouvre Flair.
- [ ] La même chose avec Flair rouvert par son raccourci au lieu du clic : la ligne s'affiche en tête de Flair et la notification disparaît du centre de notifications.
- [ ] Deux erreurs de suite : une seule notification de Flair visible, la plus récente.
- [ ] Modifier `config.toml` avec une erreur pendant que Flair est caché : une notification « Erreur dans la configuration » ; un clic ouvre Flair sur les lignes d'erreur.
- [ ] À l'ouverture de la session, avec le raccourci de Flair déjà pris : une notification, et la fenêtre de Flair ne surgit pas ; un clic ouvre Flair sur `> raccourci`.
- [ ] Rien n'est notifié quand Flair est affiché, ni quand tout s'est bien passé.
- [ ] `> notifications off` : plus aucune notification, et les messages s'affichent au prochain affichage comme avant.
- [ ] `> notifications test` affiche une notification sous Windows 10, Windows 11, Ubuntu (GNOME, Wayland) et KDE.
- [ ] Sous Windows, un clic sur une notification restée dans le centre de notifications ouvre bien Flair.
- [ ] Aucune notification ni aucun log ne contient de texte de snippet, de presse-papier ou de texte tapé.
- [ ] Après 1 h fenêtre cachée sans événement, le compteur de réveils de `flair --stats` n'a pas bougé.

---

## Instructions de travail

- Travaille sur la branche `dev`, un jalon à la fois, en commençant par **N1**. Avant d'écrire beaucoup de code, montre les types principaux, le chemin d'un avis (événement → notification → clic) et les fonctionnalités de dépendances ajoutées.
- Aucune nouvelle crate n'est prévue (`windows` et `zbus` sont déjà là). Si tu en ajoutes une (`notify-rust`…), justifie-la dans le résumé du jalon, avec sa version.
- Si une contrainte est irréalisable (activation par protocole sous Windows, jeton d'activation sous Wayland…), **signale-le et propose une alternative** au lieu de la contourner en silence.
- Garde la langue des commentaires et des messages de commit déjà utilisée dans le dépôt.
