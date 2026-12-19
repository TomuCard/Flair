# Interface de Flair — français.
# Les identifiants doivent exister aussi dans en.ftl (vérifié par un test).

window-title = Flair
search-placeholder = Rechercher…

action-open = Ouvrir
action-copy = Copier
action-reveal = Afficher le dossier
action-run-admin = Exécuter en administrateur
action-run = Exécuter
action-play = Jouer

kind-application = Application
kind-folder = Dossier
kind-file = Fichier
kind-command = Commande
kind-system = Système

web-search = Rechercher « { $query } » sur le web
web-search-with = Rechercher « { $query } » avec { $engine }
read-as = lu comme : { $reading }
contrast-adjusted = contraste ajusté
confirm-again = Entrée à nouveau pour confirmer
favorites-empty = Aucun favori : Ctrl+F sur une application pour l'ajouter
favorites-full = Barre de favoris pleine ({ $max } au plus) : Ctrl+F sur un favori pour le retirer
favorite-added = Ajouté aux favoris
favorite-removed = Retiré des favoris

config-error-title = Erreur dans la configuration
config-error-hint = Les valeurs fautives sont remplacées par leurs valeurs par défaut.
config-error-invalid = { $key } : valeur invalide ({ $error })
config-error-unknown = réglage inconnu : { $key }
config-error-syntax = erreur de syntaxe : { $error }
config-error-syntax-line = ligne { $line }, erreur de syntaxe : { $error }
config-error-io = lecture impossible : { $error }

copied = Copié : { $text }

value-not-bool = doit être activé ou désactivé (true / false)
value-not-integer = doit être un nombre entier
value-not-number = doit être un nombre
value-out-of-range = doit être entre { $min } et { $max }
value-not-text = doit être un texte
value-not-choice = valeurs possibles : { $allowed }
value-not-list = doit être une liste
value-empty-list = la liste ne doit pas être vide
value-invalid-language = code de langue invalide : { $value }
value-invalid-hotkey = raccourci invalide : { $value }
value-invalid-color = couleur invalide : { $value } (attendu #RGB ou #RRGGBB)
value-invalid-web-engine = moteur de recherche invalide : { $value } (il faut keyword, name et une url contenant {"{query}"})

tray-tooltip = Flair ({ $hotkey })
tray-show = Afficher
tray-reindex = Réindexer
tray-open-config = Ouvrir la configuration
tray-check-update = Rechercher une mise à jour
tray-autostart = Lancer au démarrage
tray-stats = Statistiques
tray-quit = Quitter

hotkey-taken-title = Raccourci { $hotkey } indisponible
hotkey-taken-detail = Une autre application l'utilise déjà. Entrée : ouvrir la configuration pour changer « hotkey ».
hotkey-failed-title = Raccourci { $hotkey } non enregistré
hotkey-failed-detail = { $error }. Entrée : ouvrir la configuration.
hotkey-desktop-title = { $hotkey } est utilisé par GNOME
hotkey-desktop-detail = GNOME s'en sert pour « { $owner } ». Entrée : le libérer pour Flair.
hotkey-freed = { $hotkey } affiche maintenant Flair
hotkey-wayland-title = Wayland : liez un raccourci du bureau à « flair --toggle »
hotkey-wayland-detail = Les applications ne peuvent pas capturer de raccourci global sous Wayland. Entrée : copier la commande.

stats-title = Statistiques de Flair
stats-version = Version
stats-uptime = Lancé depuis
stats-ram = Mémoire utilisée
stats-index-size = Taille de l'index (fichier / RAM)
stats-index-entries = Entrées de l'index
stats-watched = Dossiers surveillés
stats-wakeups = Réveils depuis le démarrage
stats-expansion = Expansion des mots-clés
stats-expansion-value = { $keys } frappes observées, { $expansions } expansions
stats-expansion-off = désactivée
stats-notifications = Notifications
stats-notifications-value = { $count ->
    [one] { $count } envoyée
   *[other] { $count } envoyées
}
stats-macros = Macros
stats-macros-value = { $run ->
    [one] { $run } jouée
   *[other] { $run } jouées
}, { $stopped ->
    [one] { $stopped } arrêtée
   *[other] { $stopped } arrêtées
}, { $failed ->
    [one] { $failed } erreur
   *[other] { $failed } erreurs
}
stats-macro-hotkeys = Raccourcis des macros
stats-last-show = Dernier affichage
stats-renderer = Moteur de rendu
stats-hotkey = Raccourci global
stats-tray = Icône de notification
stats-none = —
stats-yes = oui
stats-no = non
not-running = Flair n'est pas lancé.

cmd-update-rollback = Revenir à la version précédente
cmd-update-rollback-desc = Réinstalle la version d'avant la dernière mise à jour
cmd-update-channel = Canal de mise à jour : { $channel }
cmd-update-channel-desc = beta : pré-versions, à chaque nouveauté ; stable : versions taguées
update-available-line = Mise à jour disponible : { $version } — > mise à jour

update-checking = Recherche d'une mise à jour…
update-up-to-date = Flair est à jour ({ $version })
update-available = Flair { $version } disponible (actuelle : { $current })
update-available-hint = Entrée : installer
update-reset-warning = Cette mise à jour réinitialise les réglages. Une sauvegarde sera faite.
update-manual = Cette version doit être téléchargée manuellement
update-manual-hint = Entrée : ouvrir la page des versions
update-downloading = Téléchargement… { $percent } %
update-installing = Vérification et installation…
update-failed = La mise à jour a échoué : { $error }
update-disabled-dev = Mises à jour désactivées pour une version de développement
update-disabled-package = Flair a été installé par un gestionnaire de paquets : mettez-le à jour avec lui
update-disabled-readonly = Le dossier de Flair n'est pas accessible en écriture
update-done = Flair mis à jour vers { $version }
update-rollback-done = Version précédente restaurée, redémarrage…
update-rollback-none = Aucune version précédente n'est conservée
update-channel-set = Canal de mise à jour : { $channel }
version-line = Flair { $version }
version-detail = commit { $commit }, compilé le { $date }, canal { $channel }

export-all = Tout
export-all-desc = Réglages, thèmes, langues, historique et données d'usage
export-settings = Réglages seulement
export-settings-desc = Sans historique ni données d'usage : à choisir pour partager
export-dialog-title = Exporter Flair
export-done = Exporté : { $path } ({ $size })
export-done-hint = Entrée : ouvrir le dossier
export-failed = L'export a échoué : { $error }

import-pick = Choisir un fichier…
import-pick-desc = Ouvrir un fichier .flair
import-backup = Sauvegarde du { $date } ({ $reason })
import-dialog-title = Importer dans Flair
import-summary = Exporté le { $date } depuis Flair { $version } sur { $host } ({ $os })
import-contents = Contenu : { $contents }
import-contents-settings = réglages
import-contents-themes = { $count } thème(s)
import-contents-lexicons = { $count } lexique(s)
import-contents-history = historique ({ $count } calculs)
import-contents-frecency = données d'usage
import-contents-favorites = { $count } favori(s)
import-warning-root = Dossier absent sur ce PC : { $path }
import-warning-invalid = Ignoré (invalide) : { $path }
import-warning-ignored = Ignoré (inconnu) : { $path }
import-replace = Tout remplacer
import-replace-desc = La configuration, les thèmes, les lexiques et les données deviennent ceux du fichier
import-merge = Ajouter les thèmes, lexiques, snippets et macros
import-merge-desc = Les réglages actuels ne changent pas
import-newer = Ce fichier vient d'une version plus récente de Flair. Faites d'abord > mise à jour.
import-failed = Import impossible : { $error }
import-done = Importé. > annuler pour revenir en arrière.
import-renamed = Renommé : { $from } → { $to }
undo-done = Retour à l'état d'avant l'import
undo-nothing = Rien à annuler

install-title = Installer Flair
install-desc = Dans { $path }, sans droits administrateur
install-autostart = Lancer au démarrage : { $state }
install-portable = Utiliser sans installer
install-portable-desc = Flair reste où il est (mode portable)
install-done = Flair est installé
install-failed = Installation impossible : { $error }
state-on = oui
state-off = non

uninstall-keep = Désinstaller et garder mes réglages
uninstall-keep-desc = La configuration et les données restent sur ce PC
uninstall-all = Tout supprimer
uninstall-all-desc = Flair, sa configuration et ses données
uninstall-done = Flair est désinstallé
uninstall-failed = Désinstallation impossible : { $error }
backup-reason-update = avant mise à jour
backup-reason-import = avant import
backup-reason-reset = avant réinitialisation
backup-reason-migration = avant migration
calc-read-as = lu comme : { $reading }
calc-division-by-zero = Division par zéro impossible
calc-undefined = Non défini
calc-too-big = Trop grand pour être calculé
calc-prime = { $n } est premier
calc-not-prime = { $n } n'est pas premier
calc-next-day = lendemain
calc-previous-day = veille
calc-local-time = heure locale
calc-rates-date = taux BCE du { $date }

# Commandes `>` : titre, description, arguments de l'exemple.
cmd-config = Réglages
cmd-config-desc = Voir et changer tous les réglages
cmd-config-example = transparence 0.9
cmd-undo = Annuler
cmd-undo-desc = Revenir avant le dernier changement de réglage ou import
cmd-undo-example = {""}
cmd-hotkey = Raccourci global
cmd-hotkey-desc = Changer le raccourci qui affiche Flair
cmd-hotkey-example = Ctrl+Space
cmd-autostart = Lancement au démarrage
cmd-autostart-desc = Lancer Flair à l'ouverture de la session
cmd-autostart-example = on
cmd-results = Nombre de résultats
cmd-results-desc = Résultats affichés au maximum (1 à 20)
cmd-results-example = 10
cmd-battery = Pause sur batterie
cmd-battery-desc = Suspendre l'indexation des fichiers sur batterie
cmd-battery-example = pause on
cmd-opacity = Transparence
cmd-opacity-desc = Opacité du fond de la fenêtre (0.85 à 1)
cmd-opacity-example = 0.9
cmd-icons = Icônes
cmd-icons-desc = Icônes en couleur ou monochromes
cmd-icons-example = mono
cmd-renderer = Moteur de rendu
cmd-renderer-desc = Rendu GPU ou logiciel (au prochain démarrage)
cmd-renderer-example = cpu
cmd-language = Langues
cmd-language-desc = Activer, désactiver ou préférer une langue de saisie
cmd-language-example = en préférer
cmd-files = Fichiers
cmd-files-desc = Dossiers indexés, exclusions, fichiers cachés
cmd-files-example = exclure .venv
cmd-reindex = Réindexer
cmd-reindex-desc = Reparcourir les applications et les fichiers
cmd-reindex-example = {""}
cmd-web = Recherche web
cmd-web-desc = Lister, ajouter ou retirer des moteurs de recherche
cmd-web-example = ajouter yt YouTube https://www.youtube.com/results?search_query={"{query}"}
cmd-calc = Calculatrice
cmd-calc-desc = Angles, chiffres significatifs, devises, octets
cmd-calc-example = angle rad
cmd-history_clear = Effacer l'historique
cmd-history_clear-desc = Effacer l'historique des calculs et les données d'usage
cmd-history_clear-example = {""}
cmd-lock = Verrouiller la session
cmd-lock-desc = Verrouiller l'ordinateur
cmd-lock-example = {""}
cmd-sleep = Mettre en veille
cmd-sleep-desc = Mettre l'ordinateur en veille
cmd-sleep-example = {""}
cmd-shutdown = Éteindre
cmd-shutdown-desc = Éteindre l'ordinateur (avec confirmation)
cmd-shutdown-example = {""}
cmd-restart = Redémarrer
cmd-restart-desc = Redémarrer l'ordinateur (avec confirmation)
cmd-restart-example = {""}
cmd-logout = Se déconnecter
cmd-logout-desc = Fermer la session (avec confirmation)
cmd-logout-example = {""}
cmd-empty_trash = Vider la corbeille
cmd-empty_trash-desc = Supprimer définitivement le contenu de la corbeille (avec confirmation)
cmd-empty_trash-example = {""}
cmd-help = Aide
cmd-help-desc = Toutes les commandes, par catégorie
cmd-help-example = fichiers
cmd-shortcuts = Raccourcis clavier
cmd-shortcuts-desc = Tous les raccourcis clavier et les préfixes de recherche
cmd-shortcuts-example = favoris
keys-group-anywhere = Partout
keys-group-list = Liste
keys-group-favorites = Barre de favoris
keys-group-prefixes = Préfixes
keys-show-desc = Afficher ou cacher Flair (Entrée : le changer)
keys-move = ↑ ↓ · Ctrl+P Ctrl+N
keys-move-desc = Choisir un résultat
keys-open = Entrée
keys-open-desc = Action principale : ouvrir, lancer, copier
keys-secondary = Ctrl+Entrée
keys-secondary-desc = Ouvrir le dossier d'un fichier, lancer en administrateur (Windows), copier le calcul complet
keys-raw = Alt+Entrée
keys-raw-desc = Copier la valeur brute d'un calcul (sans unité, point décimal)
keys-nth = Ctrl+1…9
keys-nth-desc = Ouvrir le résultat n° 1 à 9 (numéros affichés en tenant Ctrl)
keys-complete = Tab
keys-complete-desc = Compléter : nom, chemin d'un fichier, commande
keys-copy = Ctrl+C
keys-copy-desc = Copier le résultat choisi (valeur, chemin)
keys-favorite = Ctrl+F
keys-favorite-desc = Ajouter une application aux favoris, ou l'en retirer
keys-escape = Échap
keys-escape-desc = Vider le champ, puis cacher Flair
keys-fav-open = ↓ · ← → dans un champ vide
keys-fav-open-desc = Ouvrir la barre quand rien n'est listé (ou survoler la fenêtre)
keys-fav-choose = ← →
keys-fav-choose-desc = Choisir un favori
keys-fav-reorder = Ctrl+← Ctrl+→
keys-fav-reorder-desc = Déplacer le favori choisi
keys-fav-launch = Entrée
keys-fav-launch-desc = Lancer le favori (Ctrl+Entrée : en administrateur, Windows)
keys-fav-nth = Ctrl+1…9
keys-fav-nth-desc = Lancer le favori n° 1 à 9
keys-fav-remove = Ctrl+F
keys-fav-remove-desc = Retirer le favori choisi
keys-fav-close = ↑ · Échap
keys-fav-close-desc = Fermer la barre
keys-prefix-command = >
keys-prefix-command-desc = Commandes de Flair (> aide, > raccourcis…)
keys-prefix-calc = =
keys-prefix-calc-desc = Calculs seulement ; = seul : historique des calculs
keys-prefix-web = ?
keys-prefix-web-desc = Recherche web avec tous les moteurs (?yt lofi : un seul)
keys-prefix-files = / · ~
keys-prefix-files-desc = Fichiers et chemins
keys-prefix-engines-desc = Mot-clé puis espace : rechercher avec ce moteur (g rust iced)
cmd-notifications = Notifications
cmd-notifications-desc = Notifier les problèmes quand Flair est caché, ou envoyer un essai
cmd-notifications-example = test
cmd-notifications-test = Envoyer une notification d'essai
cmd-notifications-test-desc = Flair va se cacher et envoyer une notification d'essai
notice-rolled-back = Mise à jour annulée
notice-rolled-back-desc = La version { $from } ne démarrait pas : Flair est revenu à la { $to }.
notice-not-pasted = Snippet copié, pas collé
notice-not-pasted-desc = Collez-le avec Ctrl+V.
notice-elevated-desc = Windows bloque le collage dans une application lancée en administrateur. Collez-le avec Ctrl+V.
notice-clipboard = Snippet ni collé ni copié
notice-clipboard-desc = Le presse-papier est indisponible.
notice-hotkey = Raccourci { $hotkey } indisponible
notice-hotkey-taken = Une autre application l'utilise. Cliquez pour en choisir un autre.
notice-hotkey-desktop = GNOME l'utilise déjà. Cliquez pour en choisir un autre.
notice-hotkey-failed = Flair n'a pas pu l'enregistrer. Cliquez pour en choisir un autre.
notice-config = config.toml : { $detail }
notice-config-line = config.toml, ligne { $line } : { $error }
notice-config-more = { $count ->
    [one] { $first } (+ 1 autre)
   *[other] { $first } (+ { $count } autres)
}
notice-test = Les notifications de Flair marchent
notice-test-desc = Flair vous préviendra ainsi d'un problème quand il est caché.
notice-test-unavailable = Notifications indisponibles
notice-test-unavailable-desc = Le système n'a pas affiché l'essai : les problèmes s'affichent à la prochaine ouverture de Flair
notice-test-disabled = Notifications de Flair désactivées : > notifications on
cmd-stats = Statistiques
cmd-stats-desc = Mémoire, index, réveils, temps d'affichage
cmd-stats-example = {""}
cmd-logs = Journaux
cmd-logs-desc = Ouvrir le dossier des journaux
cmd-logs-example = {""}
cmd-update = Mise à jour
cmd-update-desc = Chercher et installer la dernière version
cmd-update-example = {""}
cmd-version = Version
cmd-version-desc = Version, commit et canal de Flair
cmd-version-example = {""}
cmd-export = Exporter
cmd-export-desc = Sauvegarder réglages, thèmes, langues et données dans un fichier .flair
cmd-export-example = {""}
cmd-import = Importer
cmd-import-desc = Restaurer un fichier .flair
cmd-import-example = {""}
cmd-restart_flair = Redémarrer Flair
cmd-restart_flair-desc = Relancer Flair (pour les réglages appliqués au démarrage)
cmd-restart_flair-example = {""}
cmd-install = Installer Flair
cmd-install-desc = Installer Flair sur ce PC
cmd-install-example = {""}
cmd-uninstall = Désinstaller Flair
cmd-uninstall-desc = Retirer Flair de ce PC
cmd-uninstall-example = {""}
cmd-quit = Quitter Flair
cmd-quit-desc = Fermer complètement Flair
cmd-quit-example = {""}

help-cat-settings = Réglages
help-cat-appearance = Apparence
help-cat-languages = Langues
help-cat-files = Recherche et fichiers
help-cat-web = Web
help-cat-calc = Calcul
help-cat-system = Système
help-cat-flair = Flair
help-syntax = Syntaxe : { $forms }
help-example = Exemple : { $example } (Entrée : l'écrire)

value-on = activé
value-off = désactivé
value-empty = (vide)
setting-default = défaut : { $value }
setting-range = { $min } à { $max }
setting-restart = appliqué au prochain démarrage
setting-current = valeur actuelle
setting-apply = Entrée : appliquer (actuel : { $old })
setting-list-has = « { $value } » est déjà dans la liste
setting-list-missing = « { $value } » n'est pas dans la liste
setting-list-remove = Entrée : retirer
setting-list-add = Ajouter…
setting-applied = { $name } : { $value }
setting-applied-hint = > annuler pour revenir en arrière
setting-undone = Réglage restauré : { $name } = { $value }
setting-failed = Réglage non enregistré : { $error }
cmd-config-open = Ouvrir le fichier de configuration
cmd-config-reload = Relire le fichier de configuration
config-reloaded = Configuration relue
web-add = Ajouter un moteur…
web-add-usage = mot-clé, nom, puis adresse avec {"{query}"} : yt YouTube https://www.youtube.com/results?search_query={"{query}"}
language-last = Au moins une langue de saisie doit rester active
language-already = { $language } est déjà active
language-already-off = { $language } est déjà désactivée
language-enable = Activer { $language }
language-disable = Désactiver { $language }
language-prefer = Préférer { $language } (en premier)
language-active = active, n° { $position }
language-inactive = inactive
hotkey-refused = Raccourci gardé : { $error }
history-cleared = Historique des calculs et données d'usage effacés
reindex-started = Réindexation lancée en arrière-plan
system-failed = Commande impossible : { $error }
cmd-theme = Thème
cmd-theme-desc = Choisir un thème (aperçu en direct) ou en créer un à partir de 3 couleurs
cmd-theme-example = 1E1B2E E6E1F5 B79CFF lavande
theme-light = clair
theme-dark = sombre
theme-current = actuel
theme-new = Nouveau thème « { $name } » ({ $kind })
theme-save = Entrée : enregistrer et appliquer
theme-applied = Thème « { $name } » appliqué ({ $kind })
theme-saved = Thème « { $name } » enregistré dans { $file }
theme-invalid = Thème ignoré : { $file }
lexicon-invalid = Fichier de langue ignoré : { $file }

# Snippets
action-paste = Coller
snippet-expansion-hint = Expansion des mots-clés désactivée : { $command }
snippet-expansion-wayland = Pas d'expansion des mots-clés sous Wayland
snippet-expansion-wayland-desc = Wayland ne laisse aucune application voir ce qui est tapé dans les autres
keys-snippet-other = Ctrl+Entrée
keys-snippet-other-desc = Copier le snippet au lieu de le coller (ou l'inverse)
snippet-guide-wayland = Sous Wayland, les snippets sont copiés
snippet-guide-wayland-desc = Wayland ne laisse aucune application coller dans une autre : Ctrl+V après Entrée
help-cat-snippets = Snippets
cmd-snippets = Snippets
cmd-snippets-desc = Tous les snippets, filtrés par nom, mot-clé ou #tag
cmd-snippets-example = #travail
snippets-none = Aucun snippet pour l'instant
snippets-no-match = Aucun snippet ne correspond
snippet-pinned = Épinglé
snippet-unpinned = Désépinglé
snippet-delete-again = Ctrl+Suppr à nouveau pour supprimer ce snippet
snippet-restored = Snippet « { $name } » restauré
import-contents-snippets = { $count } snippet(s)
import-snippets-merged = Snippets : { $added } ajouté(s), { $renamed } renommé(s), { $identical } déjà présent(s)
keys-group-snippets = Snippets
keys-snippet-use = Entrée
keys-snippet-use-desc = Coller le snippet choisi dans l'application active (ou le copier, selon snippets.primary_action et sous Wayland)
keys-snippet-plain = Alt+Entrée
keys-snippet-plain-desc = Coller le snippet sans mise en forme (texte brut)
keys-snippet-pin = Ctrl+F
keys-snippet-pin-desc = Épingler un snippet en tête de > snippets, ou le désépingler
keys-snippet-delete = Ctrl+Suppr ×2
keys-snippet-delete-desc = Supprimer le snippet (> annuler le restaure)
keys-snippet-tag = #tag
keys-snippet-tag-desc = Garder les snippets de ce tag (#travail adr) ; Tab complète le tag dans > snippets
keys-snippet-edit = Ctrl+E
keys-snippet-edit-desc = Modifier le snippet choisi
keys-snippet-duplicate = Ctrl+D
keys-snippet-duplicate-desc = Dupliquer le snippet (une copie sans mot-clé, dans l'éditeur)
keys-snippet-save = Ctrl+Entrée
keys-snippet-save-desc = Dans l'éditeur : enregistrer
keys-snippet-format = Ctrl+B, I, U, Maj+X
keys-snippet-format-desc = Dans l'éditeur : gras, italique, souligné, barré
keys-snippet-link = Ctrl+K
keys-snippet-link-desc = Dans l'éditeur : faire un lien de la sélection
keys-snippet-clear = Ctrl+Espace
keys-snippet-clear-desc = Dans l'éditeur : retirer la mise en forme de la sélection
keys-snippet-undo = Ctrl+Z, Ctrl+Maj+Z
keys-snippet-undo-desc = Dans l'éditeur : annuler, rétablir
snippet-new = Créer un snippet
snippet-new-desc = Nom, texte mis en forme, icône, mot-clé et tags
snippet-editor-text = Snippet
snippet-editor-name = Nom et icône
snippet-editor-keyword = Mot-clé
snippet-editor-tags = Tags
snippet-editor-text-placeholder = Texte du snippet : **gras**, *italique*, [lien](https://…)
snippet-editor-name-placeholder = Nom du snippet
snippet-editor-keyword-placeholder = Facultatif, par exemple ;adr
snippet-editor-tags-placeholder = Tags
snippet-editor-icon-filter = Chercher une icône
snippet-editor-tag-create = Créer le tag « { $tag } »
snippet-editor-create = Créer un snippet
snippet-editor-edit = Modifier le snippet
snippet-editor-save = Enregistrer
snippet-editor-escape-again = Échap à nouveau pour abandonner les modifications
snippet-editor-counter = { $count } / { $max }
snippet-copy-name = { $name } (copie)
snippet-saved = Enregistré
snippet-saved-cited = { $count ->
    [one] Enregistré, 1 snippet mis à jour
   *[other] Enregistré, { $count } snippets mis à jour
}
snippet-icon-file-text = document texte fichier
snippet-icon-mail = mail courriel e-mail
snippet-icon-at-sign = arobase adresse
snippet-icon-phone = téléphone
snippet-icon-map-pin = adresse lieu carte
snippet-icon-user = personne utilisateur contact
snippet-icon-building-2 = entreprise bâtiment bureau
snippet-icon-calendar = calendrier date
snippet-icon-clock = horloge heure
snippet-icon-code = code
snippet-icon-terminal = terminal commande
snippet-icon-link = lien
snippet-icon-globe = web site internet
snippet-icon-message-square = message discussion
snippet-icon-pen-line = stylo signature écrire
snippet-icon-hash = dièse numéro
snippet-icon-briefcase = travail mallette
snippet-icon-house = maison domicile
snippet-icon-heart = cœur
snippet-icon-star = étoile
snippet-icon-smile = sourire émoji
snippet-icon-clipboard = presse-papier
snippet-icon-braces = accolades code
snippet-icon-sparkles = étincelles magie
snippet-icon-list-checks = liste tâches
snippet-icon-quote = citation guillemets
snippet-icon-languages = langues traduction
snippet-icon-receipt = reçu facture
snippet-icon-bug = bogue bug
snippet-icon-book-open = livre lecture
snippet-icon-zap = éclair macro automatique
snippet-icon-play = lecture jouer lancer
snippet-icon-rocket = fusée lancement
snippet-invalid-no-name = Donnez un nom au snippet
snippet-invalid-name-long = Nom trop long ({ $len } / { $max } caractères)
snippet-invalid-name-taken = Un snippet s'appelle déjà « { $name } »
snippet-invalid-empty = Le snippet est vide
snippet-invalid-text-long = Texte trop long ({ $len } / { $max } caractères)
snippet-invalid-keyword-long = Mot-clé trop long ({ $len } / { $max } caractères)
snippet-invalid-keyword-space = Pas d'espace dans un mot-clé
snippet-invalid-keyword-quote = Pas de guillemet ni d'accent grave dans un mot-clé
snippet-invalid-keyword-taken = Mot-clé déjà utilisé par « { $name } »
snippet-invalid-keyword-prefix = { $short } est le début de { $long } ({ $name })
snippet-invalid-tag-long = Tag trop long ({ $len } / { $max } caractères)
snippet-invalid-tag-char = Pas de # ni de virgule dans un tag
snippet-invalid-tags = { $max } tags au plus
snippet-args-argument = Argument

## Placeholders of snippets (catalog: flair-core/src/snippets/catalog.rs)
placeholder-clipboard = Le dernier texte copié
placeholder-clipboard-help = Le texte du presse-papier au moment de l'utilisation ; vide s'il ne contient pas de texte.
placeholder-clipboard-example = {"{"}clipboard | trim{"}"}
placeholder-date = La date du jour
placeholder-date-help = Suit le réglage date_format. Options : offset (+1d, -2M, +1y…), format (yyyy-MM-dd, EEEE d MMMM…), locale (fr, en-US, fr-CA…).
placeholder-date-example = {"{"}date offset=+1d{"}"}
placeholder-time = L'heure
placeholder-time-help = Au format des résultats de Flair. Options : offset (+3h +30m), format (HH:mm, h:mm a…), locale.
placeholder-time-example = {"{"}time offset="+3h +30m"{"}"}
placeholder-datetime = La date et l'heure
placeholder-datetime-help = La date puis l'heure. Options : offset, format, locale.
placeholder-datetime-example = {"{"}datetime{"}"}
placeholder-day = Le jour de la semaine
placeholder-day-help = Options : offset (+1d pour demain), format, locale.
placeholder-day-example = {"{"}day offset=+1d{"}"}
placeholder-argument = Une valeur demandée avant la copie
placeholder-argument-help = name partage la valeur entre plusieurs placeholders, default la rend facultative, options="a, b" propose une liste. 3 arguments au plus.
placeholder-argument-example = {"{"}argument name="prénom" default="Camille"{"}"}
placeholder-cursor = La place du curseur après le collage
placeholder-cursor-help = Un seul par snippet : les suivants sont ignorés. Retiré sans effet pour une copie.
placeholder-cursor-example = Bonjour {"{"}cursor{"}"},
placeholder-snippet = Le texte d'un autre snippet
placeholder-snippet-help = Par son nom (casse ignorée), mise en forme comprise. Un seul niveau : un snippet cité dans le snippet cité est ignoré.
placeholder-snippet-example = {"{"}snippet name="Signature"{"}"}
placeholder-calculator = Le résultat d'un calcul
placeholder-calculator-help = Le résultat principal de la calculatrice de Flair. L'expression peut contenir d'autres placeholders.
placeholder-calculator-example = {"{"}calculator expression="15% de 240"{"}"}
placeholder-uuid = Un identifiant unique
placeholder-uuid-help = Un UUID v4 aléatoire en minuscules, nouveau à chaque fois.
placeholder-uuid-example = {"{"}uuid{"}"}
placeholder-modifiers = Modificateurs
placeholder-modifiers-help = Après |, sur tous les placeholders, appliqués de gauche à droite.
placeholder-modifier-uppercase = En majuscules
placeholder-modifier-lowercase = En minuscules
placeholder-modifier-trim = Sans espaces ni sauts de ligne au début et à la fin
placeholder-modifier-percent-encode = Encodé pour une adresse web
placeholder-modifier-json-stringify = Sûr dans une chaîne JSON
placeholder-modifier-raw = Pas encodé dans l'adresse d'un lien
snippet-editor-guide = Guide des snippets
snippet-editor-hint-before = Ajoutez des{" "}
snippet-editor-hint-link = {"{"}placeholders dynamiques{"}"}
snippet-editor-hint-after = {" "}: texte copié, date du jour…
snippet-picker-snippet = Insère le snippet « { $name } »
snippet-warning-invalid = { $count ->
    [one] 1 placeholder non reconnu : { $list }
   *[other] { $count } placeholders non reconnus : { $list }
}
snippet-warning-cursor = { $count } {"{"}cursor{"}"} : seul le premier compte
snippet-warning-missing = { $source } : ce snippet n'existe pas
snippet-warning-nested = { $source } : ses propres {"{"}snippet{"}"} seront ignorés
help-placeholder-options = Options : { $options }
help-placeholder-example = Exemple : { $example } → { $value }
help-placeholder-modifiers = Modificateurs : { $list }

## Macros

help-cat-macros = Macros
cmd-macros = Macros
cmd-macros-desc = Toutes les macros, filtrées par nom, mot-clé ou #tag
cmd-macros-example = #travail
macros-no-match = Aucune macro ne correspond
macro-error-line = Erreur ligne { $line }
macro-already-running = Une macro est déjà en cours
macro-new = Créer une macro
macro-new-desc = Nom, script, icône, mot-clé, raccourci et tags
macro-editor-create = Créer une macro
macro-editor-edit = Modifier la macro
macro-editor-name-placeholder = Nom de la macro
macro-editor-keyword-placeholder = Mot-clé
macro-editor-hotkey-placeholder = Raccourci
macro-editor-code-placeholder = Script de la macro, par exemple key("ctrl+t");
macro-editor-arguments = { $count ->
    [one] 1 argument : { $names }
   *[other] { $count } arguments : { $names }
}
macro-saved = Enregistrée
macro-hotkey-refused = { $hotkey } est déjà pris par une autre application
macro-hotkey-unavailable-row = Raccourci indisponible
macro-hotkey-unavailable = Raccourci { $hotkey } indisponible
macro-hotkey-unavailable-desc = Pris par une autre application : « { $name } » ne peut pas être lancée par ce raccourci
macro-hotkeys-unavailable = { $count } raccourcis de macros indisponibles
macro-hotkeys-unavailable-desc = Pris par d'autres applications : { $names }
macro-not-played = Macro « { $name } » non jouée
macro-stopped = Macro « { $name } » arrêtée
macro-stopped-line = Macro « { $name } » arrêtée ligne { $line }
macro-err-keys-unavailable = Flair ne peut pas envoyer de touches dans cette session
macro-err-elevated = La fenêtre active est lancée en administrateur, Windows bloque les touches simulées
macro-err-flair-active = La fenêtre active est Flair : aucune touche n'a été envoyée
macro-err-keys-refused = Le système a refusé les touches simulées
macro-err-no-such-key = Cette touche n'existe pas sur ce clavier
macro-err-clipboard = Le presse-papier est indisponible
macro-err-not-opened = Impossible de l'ouvrir
macro-err-no-window = Aucune fenêtre de { $app } après { $seconds } s
macro-err-launch-time = Une attente de { $seconds } s n'est pas possible (0 à 3600 s)
macro-err-endless-loop = Boucle sans fin ?
macro-delete-again = Ctrl+Suppr à nouveau pour supprimer cette macro
macro-restored = Macro « { $name } » restaurée
import-contents-macros = { $count } macro(s)
import-macros-merged = Macros : { $added } ajoutée(s), { $renamed } renommée(s), { $identical } déjà présente(s)
import-keywords-dropped = Mots-clés retirés, déjà pris : { $count }
import-hotkeys-dropped = Raccourcis retirés, déjà pris : { $count }
snippet-invalid-keyword-macro = Mot-clé déjà utilisé par la macro « { $name } »
macro-invalid-no-name = Donnez un nom à la macro
macro-invalid-name-taken = Une macro s'appelle déjà « { $name } »
macro-invalid-empty = Le script est vide
macro-invalid-long = Script trop long ({ $len } / { $max } caractères)
macro-invalid-keyword-snippet = Mot-clé déjà utilisé par le snippet « { $name } »
macro-invalid-hotkey-taken = { $hotkey } est déjà le raccourci de « { $name } »
macro-invalid-hotkey-flair = C'est le raccourci de Flair
macro-invalid-hotkey-stop = C'est la touche qui arrête les macros

## Problems found in a script (flair-core/src/macros/check.rs)

macro-line-message = Ligne { $line } : { $message }
macro-check-empty = le script est vide
macro-check-missing = « { $token } » manquant
macro-check-missing-paren = parenthèse fermante manquante
macro-check-missing-brace = accolade fermante {"}"} manquante
macro-check-missing-bracket = crochet fermant manquant
macro-check-missing-semicolon = point-virgule manquant
macro-check-missing-in-call = virgule ou parenthèse fermante manquante
macro-check-missing-in-list = virgule ou crochet fermant manquant
macro-check-string = guillemet fermant manquant
macro-check-end = le script s'arrête trop tôt
macro-check-unexpected = « { $what } » n'a pas sa place ici
macro-check-expression = une valeur est attendue ici
macro-check-variable = la variable « { $name } » n'est pas déclarée (let { $name } = …)
macro-check-reserved = « { $word } » est un mot réservé
macro-check-constant = « { $name } » est une constante, sa valeur ne change pas
macro-check-duplicate-function = la fonction « { $name } » est écrite deux fois
macro-check-break = break et continue ne vont que dans une boucle
macro-check-deep = trop de parenthèses ou de blocs imbriqués
macro-check-count = s'écrit { $forms }
macro-check-type = { $function } attend { $expected }, pas { $found }
macro-check-key-empty = la combinaison est vide
macro-check-key-unknown = la touche « { $key } » n'existe pas
macro-check-key-suggestion = la touche « { $key } » n'existe pas, voulez-vous dire « { $suggestion } » ?
macro-check-key-many = « { $combo } » : une seule touche, avec ses modificateurs
macro-check-key-system = « { $combo } » : le système ne laisse aucune application la simuler
macro-check-key-flair = « { $combo } » est le raccourci de Flair, il arrêterait la macro
macro-check-repeat = une touche se répète de 1 à 100 fois
macro-check-wait = une attente dure de 10 ms à 5 min
macro-check-argument-name = le nom d'un argument s'écrit entre guillemets
macro-check-argument-value = la valeur par défaut et les choix d'un argument s'écrivent entre guillemets : ils sont demandés avant de jouer la macro
macro-check-argument-conflict = l'argument « { $name } » a deux valeurs par défaut ou listes différentes
macro-check-arguments = { $max } arguments au plus, ceux des snippets collés compris
macro-check-function = { $name }() n'existe pas
macro-check-function-suggestion = { $name }() n'existe pas, voulez-vous dire { $suggestion }() ?
macro-check-app = « { $name } » est introuvable sur ce PC
macro-check-snippet = aucun snippet ne s'appelle « { $name } »
macro-type-combo = une combinaison de touches
macro-type-text = un texte
macro-type-integer = un nombre entier
macro-type-number = un nombre
macro-type-decimal = un nombre à virgule
macro-type-bool = true ou false
macro-type-char = un caractère (guillemets simples)
macro-type-list = une liste
macro-type-map = un objet
macro-type-nothing = une valeur vide

## Functions of the macros (catalog: flair-core/src/macros/catalog.rs)

macro-fn-key = Appuie sur une combinaison de touches, n fois (1 à 100)
macro-fn-key-example = key("ctrl+shift+t");
macro-fn-paste = Colle un texte brut
macro-fn-paste-example = paste(`Bonjour ${"{"}arg("nom"){"}"},`);
macro-fn-paste_snippet = Colle un snippet, mise en forme comprise, placeholders évalués
macro-fn-paste_snippet-example = paste_snippet("Signature");
macro-fn-type_text = Tape un texte caractère par caractère, là où coller est refusé
macro-fn-type_text-example = type_text("Pâte à crêpes — 3 €");
macro-fn-wait = Attend un nombre de millisecondes (10 ms à 5 min)
macro-fn-wait-example = wait(1500);
macro-fn-launch = Lance une application par son nom et attend sa fenêtre, au plus s secondes (0 : sans attendre) ; arrête la macro si elle n'arrive pas, sauf dans un try
macro-fn-launch-example = launch("Firefox", 5);
macro-fn-open = Ouvre une adresse, un fichier ou un dossier avec l'application par défaut
macro-fn-open-example = open("~/Documents/devis.ods");
macro-fn-focus = Met au premier plan une fenêtre de l'application ; false s'il n'y en a pas
macro-fn-focus-example = if !focus("Spotify") {"{"} launch("Spotify"); {"}"}
macro-fn-wait_window = Attend au plus s secondes que la fenêtre active soit à l'application ; false sinon
macro-fn-wait_window-example = if !wait_window("Teams", 5) {"{"} stop("Teams absent"); {"}"}
macro-fn-set_clipboard = Met un texte dans le presse-papier, sans le coller
macro-fn-set_clipboard-example = set_clipboard(uuid());
macro-fn-stop = Termine la macro ; avec un message, Flair le notifie
macro-fn-stop-example = stop("Rien à coller");
macro-fn-active_app = Le nom de l'application de la fenêtre active, vide s'il est inconnu
macro-fn-active_app-example = if active_app() == "Firefox" {"{"} key("ctrl+t"); {"}"}
macro-fn-active_title = Le titre de la fenêtre active
macro-fn-active_title-example = if active_title().contains("Gmail") {"{"} key("c"); {"}"}
macro-fn-clipboard = Le texte du presse-papier à cet instant, vide s'il n'y en a pas
macro-fn-clipboard-example = for line in clipboard().split("\n") {"{"} paste(line); {"}"}
macro-fn-os = Le système : windows ou linux
macro-fn-os-example = if os() == "windows" {"{"} key("super+e"); {"}"}
macro-fn-can_send_keys = false quand Flair ne peut pas envoyer de touches (Wayland sans autorisation)
macro-fn-can_send_keys-example = if !can_send_keys() {"{"} stop("Clavier refusé"); {"}"}
macro-fn-date = La date et l'heure, avec les formats et décalages du placeholder date des snippets
macro-fn-date-example = paste(date("yyyy-MM-dd", "+1d"));
macro-fn-hour = L'heure, de 0 à 23
macro-fn-hour-example = if hour() < 18 {"{"} paste("Bonjour"); {"}"}
macro-fn-minute = Les minutes, de 0 à 59
macro-fn-minute-example = if minute() == 0 {"{"} paste("pile"); {"}"}
macro-fn-weekday = Le jour de la semaine : 1 pour lundi, 7 pour dimanche
macro-fn-weekday-example = if weekday() > 5 {"{"} stop("Bon week-end"); {"}"}
macro-fn-uuid = Un identifiant unique (UUID v4)
macro-fn-uuid-example = paste(uuid());
macro-fn-calc = Le résultat de la calculatrice de Flair, vide s'il n'y en a pas
macro-fn-calc-example = paste(calc("15% de 240"));
macro-fn-snippet = Le texte brut d'un snippet, placeholders évalués
macro-fn-snippet-example = set_clipboard(snippet("Adresse pro"));
macro-fn-expand = Évalue les placeholders de snippet d'un texte
macro-fn-expand-example = paste(expand("{"{"}date format=\"d MMMM\"{"}"}"));
macro-fn-url_encode = Encode un texte pour une adresse web
macro-fn-url_encode-example = open(`https://exemple.fr/?q=${"{"}url_encode(clipboard()){"}"}`);
macro-fn-arg = Une valeur demandée avant de jouer la macro, avec une valeur par défaut ou une liste de choix ; 3 au plus
macro-fn-arg-example = paste(arg("ton", ["poli", "neutre"]));
