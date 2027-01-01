# Flair : le guide complet

> Tout le détail de Flair. Pour une vue d'ensemble, voir le [README](../README.md).

Launcher clavier façon Spotlight / Raycast / PowerToys Run, en Rust, pour **Windows 10/11** et **Linux** (X11 et Wayland). Un raccourci global (`Alt+Espace`) fait apparaître une barre de recherche ; on tape, on choisit au clavier, `Entrée`.

| Sombre, interface en anglais | Calcul | Clair, interface en français |
|---|---|---|
| ![](screenshots/dark-en-apps.png) | ![](screenshots/dark-en-calc.png) | ![](screenshots/light-fr-apps.png) |

> **État : version 1.0.0, première version stable — tous les jalons du cahier des charges sont faits** ([notes de version](releases/1.0.0.md)). Flair est résident (icône de notification, raccourci global, instance unique, aucun réveil fenêtre cachée), s'installe lui-même, se met à jour par `> mise à jour` avec des versions signées publiées à chaque push sur `main`, et sauvegarde tout dans un fichier `.flair`. Il trouve et lance les **applications installées** (Windows et Linux, avec leurs icônes), classées par `nucleo-matcher` et par la frecency, et **calcule** en français et en anglais à la fois (nombres, fonctions, unités, octets, durées, heures, dates, fuseaux horaires, horodatages Unix, bases, opérations bit à bit, temps de transfert, devises), et **cherche les fichiers** dans un index compact ouvert depuis le disque, tenu à jour en direct. La recherche web passe par des mots-clés configurables, les commandes système (verrouiller, éteindre…) sont reconnues en français et en anglais avec confirmation, et **tout se règle depuis Flair** avec les commandes `>` (`> config`, `> langue`, `> help`). Le cahier des charges complet est dans [`PROMPT.md`](../prompts/PROMPT.md).

## Applications

- **Windows** : raccourcis `.lnk` du menu Démarrer (le vôtre et celui de tous les utilisateurs), lus avec `IShellLinkW`, et applications du Store (`shell:AppsFolder`, lancées par leur AppUserModelID). Les noms sont ceux du menu Démarrer, dans la langue de Windows ; le nom du raccourci, l'exécutable cible (`explorer`) et une table d'alias anglais des applications intégrées (`Settings`, `File Explorer`, `Task Manager`, `Calculator`…) sont aussi recherchables. Les désinstalleurs et les raccourcis vers de la documentation sont ignorés. `Ctrl+Entrée` lance en administrateur. Icônes extraites par le shell (`IShellItemImageFactory`), en cache dans `%LocalAppData%\Flair\cache\icons`.
- **Linux** : fichiers `.desktop` de `$XDG_DATA_HOME`, `$XDG_DATA_DIRS`, Flatpak et Snap, en respectant `NoDisplay`, `Hidden`, `OnlyShowIn`/`NotShowIn` et `TryExec`. `Name`, `Name[fr]`, `GenericName` et `Keywords` dans les deux langues sont indexés : `Fichiers` et `Files` trouvent tous les deux le gestionnaire de fichiers. Codes de `Exec` (`%f`, `%U`, `%i`, `%c`, `%k`…) et `Terminal=true` gérés. Icônes du thème courant (`freedesktop-icons`), PNG et SVG.
- **Mise à jour à chaud** : les dossiers sources sont surveillés (`notify`) ; un changement relance l'indexation après 2 s de calme. « Réindexer » dans l'icône de notification force un nouveau parcours.
- **Classement** : `nucleo-matcher` (accents et casse ignorés), bonus si la requête est le début du nom, d'un mot ou des initiales (`vsc` → **V**isual **S**tudio **C**ode), applications avant fichiers à score égal, et **frecency** : chaque lancement est enregistré dans `frecency.json` (nombre et date du dernier usage, inclus dans les exports `.flair`), et ce qui est lancé souvent et récemment remonte. Les correspondances trop dispersées (`calc` dans « Lo**c**al Security Poli**c**y ») sont écartées.

### Barre de favoris

Jusqu'à 10 applications, en icônes côte à côte comme une barre des tâches. Cachée par défaut, elle apparaît sous le champ quand rien n'est listé (champ vide, ou aucun résultat) :
- **à la souris** : en passant le pointeur sur la fenêtre (s'il y a au moins un favori). Un clic lance l'application ; le nom de celle survolée s'affiche à droite ;
- **au clavier** : `↓` (ou `←` / `→` dans un champ vide) l'ouvre, `←` / `→` choisissent, `Entrée` lance (`Ctrl+Entrée` : en administrateur), `Ctrl+←` / `Ctrl+→` déplacent le favori choisi, `↑` ou `Échap` la referment ; `Ctrl+1…9` lancent le favori correspondant dès qu'elle est affichée. Taper du texte la referme.

**Ajouter ou retirer** : `Ctrl+F` sur une application de la liste (un second `Ctrl+F` la retire), ou `Ctrl+F` sur le favori choisi dans la barre. Les favoris sont dans `favorites.json` (dossier de données), dans l'ordre de la barre, et partent dans les exports `.flair`. Une application désinstallée disparaît de la barre.

## Fichiers

On tape une partie du nom (`rapport`, `facture 2025`, `ete mer` pour `été à la mer.jpg`) : les fichiers et dossiers de l'index s'affichent avec leur dossier en sous-titre (`~/Documents/Projets`). `Entrée` ouvre avec l'application par défaut, `Ctrl+Entrée` ouvre le dossier qui le contient avec le fichier sélectionné (Explorateur ; sous Linux, le gestionnaire de fichiers via `org.freedesktop.FileManager1`, sinon le dossier), `Ctrl+C` copie le chemin.

- **Recherche** : tous les mots tapés doivent être dans le nom, dans n'importe quel ordre, sans tenir compte de la casse ni des accents. Le nom exact passe en premier (avec ou sans extension : `rapport` → `rapport.pdf`), puis les noms qui commencent par la requête, puis ceux où elle commence un mot ; les dossiers avant les fichiers, les chemins courts avant les profonds, et la frecency fait remonter ce qu'on ouvre souvent. Mesuré : 2 à 6 ms sur 150 000 à 250 000 entrées (profil Windows réel, `/usr` + dossier personnel sous Linux), 12 à 19 ms sur un index synthétique d'un million d'entrées (moitié de noms accentués), sur 4 threads au-delà de 200 000 entrées.
- **Chemins** : `~/Doc`, `/etc/`, `C:\Us`, `D:` listent le dossier directement (pas l'index), dossiers d'abord, filtrés par le début du nom ; `Tab` complète (avec `/` ou `\` après un dossier, pour continuer dedans, et `~` gardé s'il a été tapé). Les fichiers cachés ne s'affichent que si on tape `.`.
- **Index compact** (`flair-providers/src/files/index.rs`) : tous les noms dans un seul tampon d'octets, chaque entrée en 12 octets (parent, début et longueur du nom, drapeaux), jamais un `String` ou un `PathBuf` par fichier ; les chemins sont reconstruits pour les seuls résultats affichés. Sauvegardé avec `rkyv` dans `index/files-<date>.idx` (dossier des données) et **ouvert par `memmap2`, sans copie** : le système ne charge que les pages lues par une recherche, et la validation `rkyv` à chaque ouverture coûte quelques microsecondes. Environ 27 octets par entrée sur disque (4,9 Mo pour 146 000 fichiers). Chaque scan écrit un nouveau fichier et supprime l'ancien : un fichier mappé ne peut pas être remplacé sous Windows.
- **Démarrage** : l'index sauvegardé sert immédiatement, puis un scan complet rattrape en arrière-plan ce qui a changé pendant que Flair ne tournait pas.
- **Scan** : parcours parallèle maison (la moitié des cœurs), qui construit directement l'index compact, chaque thread en **priorité arrière-plan** pour le CPU et le disque (`THREAD_MODE_BACKGROUND_BEGIN` sous Windows ; `nice 19` et `ioprio` classe *idle* sous Linux). Mesuré : 146 000 entrées en 0,6 s (profil Windows), 246 000 en 1 s (Linux). Les liens symboliques sont indexés mais jamais suivis ; les noms qui ne sont pas de l'Unicode valide sont ignorés.
- **Exclusions** : `files.exclude` (par défaut `node_modules`, `.git`, `target`, `.cache`, `__pycache__`) accepte un nom (`node_modules`, `*.tmp`), une fin de chemin (`build/out`) ou un chemin absolu (`/proc`), avec `*`, sans tenir compte de la casse. S'y ajoutent les dossiers bruyants : `AppData\Local`, `AppData\LocalLow`, `AppData\Roaming\*\Cache`, `$Recycle.Bin`, `System Volume Information` sous Windows ; `/proc`, `/sys`, `/dev`, `/run`, `/tmp`, `~/.local/share/Trash` sous Linux ; les caches de navigateur (`cache2`, `GPUCache`, `Code Cache`). Fichiers cachés exclus par défaut (`files.include_hidden`), et sous Windows ceux qui ont l'attribut caché ou système.
- **Racines** : `files.roots` (par défaut `["~"]`, qui contient Bureau, Documents, Téléchargements et Images) ; `files.other_drives = true` ajoute les autres disques fixes sous Windows (`D:\`, `E:\`…). Une racine contenue dans une autre n'est parcourue qu'une fois.
- **Mise à jour en direct** : `notify` avec `notify-debouncer-full` (événements regroupés après 1,5 s de calme, sans le cache d'identifiants de fichiers qui reparcourrait tout l'arbre sous Windows). Les changements vont dans un petit index en mémoire (entrées supprimées, chemins ajoutés, nouveaux dossiers parcourus avec leur contenu) ; au-delà de 20 000 changements ou de 5 000 chemins d'un coup, un nouveau scan réécrit l'index. Mesuré : 200 fichiers écrits d'un coup = 2 réveils. Sous Windows, une surveillance récursive par racine. Sous Linux, inotify demande une surveillance par dossier : seuls les dossiers indexés sont surveillés (pas les `node_modules` exclus), dans la limite de la moitié de `fs.inotify.max_user_watches` ; au-delà, un message dans les logs, et les dossiers non surveillés sont rescannés quand la fenêtre s'affiche, au plus tous les quarts d'heure (pas de minuterie fenêtre cachée).
- **Mode batterie** (`resources.pause_on_battery`, activé par défaut) : sur batterie, les changements sont mis de côté et les scans reportés ; tout est rattrapé à l'affichage suivant sur secteur. La recherche marche avec l'index existant. « Réindexer » (icône de notification) force un scan même sur batterie. L'état de l'alimentation est lu quand quelque chose arrive (changement de fichier, affichage), jamais en boucle.
- **Icônes** : celles du système, par type de fichier (icône shell sous Windows, icône du type MIME dans le thème sous Linux, d'après `shared-mime-info`), chargées en arrière-plan et gardées en cache ; l'icône intégrée de Flair s'affiche en attendant, la vraie à la frappe suivante.
- **Statistiques** (`flair --stats`) : taille de l'index (fichier / mémoire hors fichier), nombre d'entrées, dossiers surveillés ; les rafales de changements de fichiers comptent dans les réveils.

## Calculatrice

On tape un calcul, en français, en anglais ou en mélangeant les deux : `15% de 240`, `5 km to miles`, `1 Gio en Mo`, `une heure en minutes`, `10 kW fois 3h`, `pgcd(12; 18)`, `sin(30)`, `1/3 + 1/6`. Le résultat principal s'affiche en grand, les variantes dessous : fraction et décimale, nombre complet d'une notation scientifique, octets décimaux et binaires (`Mo` et `Mio`), autres lectures d'une saisie ambiguë (« lu comme : 5 min »). `Entrée` copie le résultat affiché, `Ctrl+Entrée` le calcul complet (`1/3 + 1/6 = 1/2`), `Alt+Entrée` la valeur brute (sans unité, avec un point décimal).

- **Pipeline** (`flair-providers/src/calc/`) : détection rapide, découpage en jetons, mots reconnus avec les **fichiers de langue** et leurs conditions, toutes les lectures possibles (16 au plus) évaluées par [`fend-core`](https://github.com/printfn/fend), celles qui échouent écartées : l'évaluation tranche les ambiguïtés. Mise en forme dans la langue de l'interface (`1,5` et `jours` en français).
- **Fichiers de langue** : [`lexicon/`](../lexicon/README.md) (`common.toml`, `fr.toml`, `en.toml`), intégrés au binaire. Ajouter une langue = ajouter un fichier. On peut ajouter ou remplacer des fichiers dans le dossier `lexicon/` de la configuration (relus quand la configuration est rechargée ; un fichier invalide est ignoré, la raison est dans les logs). Désactiver une langue dans `input_languages` désactive vraiment ses mots : avec `["fr"]` seul, `5 km to miles` n'est plus un calcul.
- **Nombres** : séparateurs de milliers (`1 500`, `1'000'000`, `1_000`, `1,000,000`, espaces insécables), virgule décimale selon `decimal_separator` (en `auto`, `1,500` suit la langue du système et l'autre lecture est proposée en variante), notation scientifique au-delà de 15 chiffres, `significant_digits` chiffres significatifs pour les valeurs approchées.
- **Durées et heures** : `5h36 + 65min` = `6h41` (variantes `6:41`, `401 min`, `6.683 h`), `1h45 * 3`, `3h45 en min`, `2.5 h en h:min` = `2h30`, `10000 s en h:min:s` = `2h46m40s`, `2:45:10`. Heures de la journée : `14:30 + 2h45` = `17h15`, `23h + 3h` = `2h (lendemain)`. En anglais : `6h 41m`, `2:00 (next day)`.
- **Dates** (évaluateur dédié, `jiff`) : `26/11/2026 + 45 jours` = `10 janvier 2027 (dimanche)`, différences (`25/12/2026 - 26/11/2026` = `29 jours`), `jours jusqu'au 25 décembre`, `semaines depuis le 1er janvier`, `quel jour 14 juillet 1789`, `maintenant + 3h` (ou `3h + maintenant`), `dans 90 min`, `il y a 2h`, `3 jours plus tard`, `demain + 1 semaine`, `demain à 14h`, `dans 3 jours à 14h`, `lundi prochain`, `vendredi dernier`, `de 9h à 17h30` = `8h30`, et leurs équivalents anglais (`days until December 25`, `2h ago`, `3 days from now`, `tomorrow at 3pm`, `next Monday`, `from 9am to 5pm`…). Compter dans une unité : `années depuis 1999` = `27 ans`, `âge 14/07/1990`, `mois depuis janvier 2020`, `heures jusqu'à 18h`, `secondes jusqu'à minuit`, `temps jusqu'à 18h`, `jusqu'à vendredi`. Fêtes sans année : `jours jusqu'à noël`, `quel jour pâques`, nouvel an, Saint-Valentin, Halloween… Seuls : `maintenant`, `demain`, `quel jour sommes-nous`. `jj/mm/aaaa` ou `mm/jj/aaaa` selon `date_format` (en `auto`, la convention de la langue), ISO `aaaa-mm-jj` toujours. Le résultat affiche le mois en lettres et le jour de la semaine ; les formes numériques et ISO sont en variantes. L'heure courante est injectée (trait `Clock`) : les tests sont déterministes.
- **Unix et fuseaux** : `@1700000000` = `14/11/2023 22:13:20 UTC` (heure locale en variante), `maintenant en unix`, `unix 1700000000`, `heure à Tokyo` / `time in Tokyo`, `heure au Japon`, `now in UTC`, `heure à Tokyo en Paris` / `now Tokyo to Paris` (avec `Tokyo 22h12 → Paris 14h12` en variante), `15h Tokyo en Paris`, `3pm Tokyo` (vers l'heure locale), `9am PST to Paris`, `midi Tokyo en Paris`. Abréviations (`PST`, `EST`, `CET`, `JST`…) et pays d'un seul fuseau (`Japon`, `Chine`, `Inde`, `UK`…). Les villes sont cherchées dans la base des fuseaux (système sous Linux, intégrée au binaire sous Windows) ; les noms français qui diffèrent (`Londres`, `Pékin`, `Moscou`…) sont dans `fr.toml`.
- **Transferts** : `4 Go à 100 Mbit/s` = `5 min 20 s`, `1.5 To à 250 Mo/s` = `1h40` (`a` sans accent accepté entre une quantité et un débit).
- **Bases et bit à bit** : `0xff & 0x0f`, `5 xor 3`, `6 | 3`, `1 << 4`, `not 5` / `~5` (complément à deux), `42 en base 36` ; le résultat est affiché en décimal avec ses formes hexadécimale, binaire et octale en variantes.
- **Devises** (activées par défaut ; `> calc devises off` ou `currency = false` dans la config pour les couper) : `100 € en $`, `50 usd en eur`, `3120 yens en euros`, `20 livres sterling en francs suisses`. Taux de la BCE via [Frankfurter](https://frankfurter.dev) (gratuit, sans clé), récupérés en arrière-plan au démarrage, mis en cache (`rates.json` dans le dossier de cache), puis rafraîchis quand un calcul de devise est tapé et qu'ils ont plus de 6 heures ; hors ligne, le cache sert et un nouvel essai a lieu au calcul de devise suivant (au plus un par minute). La date des taux s'affiche en variante. Seule requête réseau de la calculatrice, sans aucune information sur l'utilisateur.
- **Historique** : chaque calcul copié est enregistré (`history.json`, `calc.history_size` entrées, inclus dans les exports `.flair`) ; `=` seul les affiche, recalculés.
- **Pendant la frappe** : une saisie qui ne calcule pas encore (`5h36 +`) garde le dernier résultat valide, en grisé.
- **Surfaces et volumes** : `1 ha en m²`, `100 m2 en pieds carrés`, `20 mètres carrés`, `2 cm3 en ml`, `square feet`, `cubic meters` ; résultat affiché `m²`. Aussi `5'11" en cm`, `1m80 en pieds`, `100 c to f`.
- **Formulations** : `combien font 2 + 2`, `what is 15% of 80`, `la moitié de 50`, `le double de 21`, `un tiers de 90`, `est-ce que 17 est premier`, `is 17 prime` ; fonctions `max`, `min`, `moyenne`/`avg`, `somme`/`sum` (`max(1 km, 900 m)` compare avec les unités) ; `10 % 3` est un modulo ; `0xff` ou `1e3` seuls sont convertis en décimal.
- **Erreurs** : `1/0` affiche « Division par zéro impossible » (« Cannot divide by zero »), `log(0)` ou `tan(90)` « Non défini ».
- **Robustesse** : 50 ms au plus pour toutes les lectures d'une saisie ; au-delà (`10^10^10^10`, `1000000!`), « Trop grand pour être calculé ». Évaluation hors du thread de l'interface, annulée à chaque frappe.
- **Ce que Flair ajoute à fend-core** (vérifié avant de coder) : les unités `kbit`/`Mbit`/`Gbit` et `Kibit`/`Mibit`, `Mbps`, les octets français (`Ko`, `Mo`, `Go`, `Kio`…, `Mo` étant le mois pour fend) ; `gcd`/`pgcd`, `lcm`/`ppcm`, test de primalité (Miller-Rabin) et forme fonction de `nCr(n; k)`/`nPr` ; l'ajout et le retrait de pourcentages (`240 + 15%` = 276, fend donne 240,15) ; le regroupement des quantités (`100 km / 1.5h`, que fend lit `(100 km / 1.5) × h`) ; `5 ft 11 in` et `5 pieds 11` additionnés ; les degrés par défaut en trigonométrie (`angle_unit`) ; `kWh` pour une puissance multipliée par une durée (fend répond en joules) ; `x` et `·` pour multiplier ; les préfixes `0x`/`0b`/`0o` des conversions de base ; l'arrondi aux chiffres significatifs et la notation scientifique en sortie.
- **Tests** : `lexicon/tests/{common,fr,en}.toml`, environ 400 cas exécutés avec chaque combinaison de langues (`fr`, `en`, `fr`+`en`, `en`+`fr`) et dans les deux langues d'interface ; chaque cas français a son jumeau anglais au même résultat ; tests de propriétés (`proptest`) : aucune saisie ne fait paniquer le moteur.

## Snippets

Des textes enregistrés une fois, retrouvés en quelques touches : on tape le nom, le mot-clé (`;adr`), un tag (`#travail`) ou un morceau du texte, sans préfixe, et les snippets se mêlent aux autres résultats. `> snippets` les liste tous : épinglés d'abord, puis les plus utilisés, puis par nom ; `> snippets adr` et `> snippets #travail` filtrent, `Tab` complète un tag.

`Entrée` **colle** le snippet dans l'application utilisée juste avant Flair, placeholders évalués, avec sa mise en forme. Cahier des charges : [`PROMPT_SNIPPET.md`](../prompts/PROMPT_SNIPPET.md).

- **Fichier** : `snippets.json` dans le dossier de données, à côté de `favorites.json`, lu à la première utilisation (pas au démarrage) et écrit de façon atomique. Format versionné : `{"format": 1, "snippets": [{"name": "Adresse pro", "text": "…", "keyword": ";adr", "tags": ["travail"], "icon": "map-pin"}]}` ; `id`, `pinned`, `created` et `updated` sont ajoutés s'ils manquent. Un snippet invalide est ignoré (et signalé dans les logs, sans son texte), les autres restent. Un fichier d'un format plus récent n'est jamais écrasé : il est mis de côté en `snippets.json.newer` avant la première écriture.
- **Règles** : nom obligatoire (100 caractères au plus), unique sans tenir compte de la casse ni des accents ; texte non vide, 65 535 caractères au plus ; mot-clé facultatif, 32 caractères au plus, sans espace, guillemet ni accent grave, unique, et jamais le début d'un autre mot-clé (`;a` et `;adr` ne peuvent pas coexister) ; 10 tags au plus, sans `#` ni virgule. Icônes : une trentaine d'icônes Lucide (`file-text` par défaut, `mail`, `map-pin`, `pen-line`, `house`…).
- **Mise en forme** (`flair-core/src/snippets/markup.rs`, un petit analyseur, pas de moteur Markdown) : `**gras**`, `*italique*`, `++souligné++`, `~~barré~~`, `[texte](https://…)`, imbrications comprises (`**gras *et italique***`) ; `\*`, `\{`, `\\` écrivent le caractère. Un marqueur sans partenaire reste du texte (`2 * 3 * 4`, `C++`). Liens `http://`, `https://` et `mailto:` seulement (`javascript:` ou `file:` restent du texte). Les placeholders sont découpés d'abord et restent entiers : leur valeur est toujours du texte littéral, et un placeholder peut être dans l'adresse d'un lien (encodé pour l'URL, sauf avec `| raw`). Un snippet mis en forme est copié **à la fois** en HTML (`<b>`, `<i>`, `<u>`, `<s>`, `<a>`, texte échappé, `<br>`) et en texte brut (marqueurs retirés, un lien devient `texte (adresse)`) : l'application cible prend ce qu'elle sait lire (Word, LibreOffice, Gmail lisent le HTML). Sans mise en forme, ou avec `Alt+Entrée`, texte brut seulement. Presse-papier : `arboard`, une seule instance sur un thread dédié démarré à la première copie (sous X11, le texte copié n'existe que tant que son propriétaire répond ; sous Wayland, celui de XWayland).
- **Éditeur** (`> snippet nouveau`, la ligne « Créer un snippet » en tête de `> snippets`, `Ctrl+E` pour modifier, `Ctrl+D` pour dupliquer) : il remplace la barre et la liste, à hauteur fixe. Le texte à gauche, édité sous sa forme source et surligné (marqueurs en texte discret, gras en semi-gras ; souligné et barré n'ont que leurs marqueurs, le champ de texte d'Iced ne sait dessiner que couleur et police), avec sa barre : `Ctrl+B` gras, `Ctrl+I` italique, `Ctrl+U` souligné, `Ctrl+Maj+X` barré (la sélection, ou une paire de marqueurs au curseur ; à nouveau pour retirer), `Ctrl+K` lien (une adresse sélectionnée donne `[adresse](adresse)`, un texte `[texte]()` curseur entre les parenthèses), `Ctrl+Espace` retire la mise en forme de la sélection (placeholders gardés), `Ctrl+Z` / `Ctrl+Y` annulent et rétablissent (`Ctrl+Maj+Z` marche aussi ; 100 états, frappe regroupée par mot ; le champ de texte d'Iced n'a pas d'annulation). Touches logiques : en AZERTY comme en QWERTY. À droite : nom et icône (une grille de 33 icônes, `Alt+↓` ou le chevron, filtrable par nom français ou anglais), mot-clé (vérifié à la frappe), tags (pastilles ; une liste floue des tags existants et « Créer le tag » en tapant, `Retour arrière` dans le champ vide retire le dernier). `Tab` passe d'un champ à l'autre. `Ctrl+Entrée` enregistre : en cas d'erreur, le pied la dit et le focus va au champ ; sinon retour à la liste d'où on venait, le snippet sélectionné. `Échap` ferme ce qui est ouvert, puis revient ; avec des modifications, il en faut un second. Le brouillon survit au masquage de Flair (et à la libération de la mémoire). Renommer un snippet met à jour les `{snippet name="…"}` des autres dans la même écriture. Toutes les dimensions sont dans `design.rs`.
- **Placeholders dynamiques** (analyse : `flair-core/src/snippets/placeholder.rs` ; évaluation : `flair-providers/src/snippets/expand.rs`) : `{date}`, `{clipboard | trim}`, `{argument name="client"}`… évalués à l'utilisation, hors du thread de l'interface, dans cet ordre : snippets cités (mise en forme comprise), puis chaque placeholder dans l'ordre du texte, puis le rendu. La valeur d'un placeholder est toujours du texte littéral (un `{clipboard}` qui contient `**` ne met rien en gras) ; dans l'adresse d'un lien, elle est encodée pour une URL, sauf avec `raw`. Un placeholder invalide reste tel qu'il est écrit. Le presse-papier n'est lu que si le snippet en a besoin, et tronqué au-delà de 1 Mo. Aucun placeholder n'exécute de commande, ne lit de fichier ni n'accède au réseau. Avec des `{argument}` (autant qu'on veut), l'écran des arguments se présente comme la recherche : l'en-tête montre le snippet, la liste une ligne par argument (son nom, son champ ; au-delà de 6 lignes, elle défile), les choix d'un argument à `options` sous lui, et l'aperçu du texte sous la liste. `↑`/`↓` passent d'une ligne à l'autre, choix compris, `Tab`/`Maj+Tab` d'un argument à l'autre ; `Entrée` choisit et passe à l'argument suivant, colle sur le dernier ; `Ctrl+Entrée` colle depuis n'importe où (un argument obligatoire vide garde l'écran, en `accent`) ; `Échap` revient. Les arguments d'une macro sont demandés sur le même écran, sans aperçu. Dans l'éditeur : placeholders valides en `accent`, sélecteur `{}` (`Ctrl+Maj+P`, ou en tapant `{` : `Entrée` insère la forme simple, `Tab` celle avec ses options, la valeur sélectionnée), avertissements sous les champs (placeholders non reconnus, `{cursor}` en trop, snippet cité introuvable). Le guide (`> aide snippets`, ou « Guide des snippets » dans l'éditeur) a une ligne par placeholder ; `Entrée` donne sa syntaxe et un exemple calculé. Tableau généré depuis le catalogue (`flair-core/src/snippets/catalog.rs`) ; 173 cas de test dans `crates/flair-providers/tests/placeholders.toml`, horloge fixe :

<!-- placeholders:start -->
| Placeholder | Description | Exemple |
|---|---|---|
| `{clipboard}` | Le dernier texte copié. Le texte du presse-papier au moment de l'utilisation ; vide s'il ne contient pas de texte. | `{clipboard \| trim}` |
| `{date}` | La date du jour. Suit le réglage date_format. Options : offset (+1d, -2M, +1y…), format (yyyy-MM-dd, EEEE d MMMM…), locale (fr, en-US, fr-CA…). | `{date offset=+1d}` |
| `{time}` | L'heure. Au format des résultats de Flair. Options : offset (+3h +30m), format (HH:mm, h:mm a…), locale. | `{time offset="+3h +30m"}` |
| `{datetime}` | La date et l'heure. La date puis l'heure. Options : offset, format, locale. | `{datetime}` |
| `{day}` | Le jour de la semaine. Options : offset (+1d pour demain), format, locale. | `{day offset=+1d}` |
| `{argument}` | Une valeur demandée avant la copie. name partage la valeur entre plusieurs placeholders, default la rend facultative, options="a, b" propose une liste. | `{argument name="prénom" default="Camille"}` |
| `{cursor}` | La place du curseur après le collage. Un seul par snippet : les suivants sont ignorés. Retiré sans effet pour une copie. | `Bonjour {cursor},` |
| `{snippet}` | Le texte d'un autre snippet. Par son nom (casse ignorée), mise en forme comprise. Un seul niveau : un snippet cité dans le snippet cité est ignoré. | `{snippet name="Signature"}` |
| `{calculator}` | Le résultat d'un calcul. Le résultat principal de la calculatrice de Flair. L'expression peut contenir d'autres placeholders. | `{calculator expression="15% de 240"}` |
| `{uuid}` | Un identifiant unique. Un UUID v4 aléatoire en minuscules, nouveau à chaque fois. | `{uuid}` |

Après |, sur tous les placeholders, appliqués de gauche à droite.

| Modificateur | Effet |
|---|---|
| `uppercase` | En majuscules |
| `lowercase` | En minuscules |
| `trim` | Sans espaces ni sauts de ligne au début et à la fin |
| `percent-encode` | Encodé pour une adresse web |
| `json-stringify` | Sûr dans une chaîne JSON |
| `raw` | Pas encodé dans l'adresse d'un lien |
<!-- placeholders:end -->

- **Collage** (`flair-platform/src/paste/`) : Flair note la fenêtre active au moment où il s'affiche. À l'utilisation, il lui rend le focus, se cache, écrit le snippet dans le presse-papier et, après `snippets.paste_delay`, simule `Ctrl+V` (Windows : `SendInput` ; X11 : extension XTEST, `Ctrl+Maj+V` dans les terminaux connus), les touches encore enfoncées étant d'abord relâchées. Puis `←` jusqu'au `{cursor}`, un par caractère visible (un emoji composé ou un saut de ligne compte pour un ; au-delà de 2 000, le curseur reste à la fin). L'ancien **texte** du presse-papier revient 500 ms plus tard (`snippets.restore_clipboard`), sauf si autre chose a été copié entre-temps ; une image ou une mise en forme copiée avant n'est pas restaurée. Deux réveils par collage, aucun au repos.
- **Quand coller est impossible**, la ligne affiche `↵ Copier` : session Wayland (aucune application ne peut y simuler de touches), xterm et urxvt (pas de raccourci de collage), bureau ou barre des tâches (Flair ouvert d'un clic sur son icône), application lancée en administrateur (Windows ignore les touches simulées sans le signaler ; Flair compare donc les niveaux d'intégrité avant, et l'explique par une [notification](#notifications)). Si une autre fenêtre a pris le focus au moment de coller, rien n'est tapé : le snippet reste copié et une notification le dit.
- **Expansion des mots-clés** (`> snippets expansion on`, **désactivée par défaut**) : taper `;adr` dans une autre application le remplace par son snippet. Pour cela, Flair doit voir chaque touche tapée, même caché ; l'observation ne démarre donc que si le réglage est activé **et** qu'un snippet a un mot-clé. Windows : Raw Input ; X11 : extension RECORD. Flair regarde les touches sans être sur leur chemin : il ne peut ni les ralentir ni les bloquer, et les touches mortes (`^` puis `e`) marchent comme d'habitude.
  - *Quand* (`snippets.expansion_mode`) : dès le mot-clé tapé, ou après un délimiteur (espace ou `. , ; : ! ? ) ] }`), gardé ou retiré. `Entrée` et `Tab` n'en sont pas : ils ont déjà envoyé le message ou changé de champ. Le mot-clé doit être en début de mot (sauf `snippets.expand_within_words`) et avoir la même casse.
  - *Comment* : le mot-clé est effacé avec `Retour arrière`, puis le snippet collé comme ci-dessus, sans délai. Si une touche a été tapée entre-temps, Flair ne touche à rien. Un snippet avec des arguments obligatoires ouvre leur écran ; le mot-clé n'est effacé qu'au moment de coller, `Échap` laisse le texte intact.
  - *Vie privée* : seuls les derniers caractères (la longueur du plus long mot-clé, plus deux) sont gardés, en mémoire, jamais écrits ni journalisés, et oubliés à chaque changement de fenêtre, clic, flèche, `Entrée` ou raccourci. Rien n'est gardé dans les applications de `snippets.excluded_apps` (gestionnaires de mots de passe par défaut). Un mot de passe tapé ailleurs, dans un navigateur par exemple, passe par cette mémoire.
  - *Coût* : 20 ns par frappe avec 10 mots-clés, 1,5 µs avec 1 000 (`cargo bench -p flair-core --bench keywords`), sans la lecture de la touche par le système. Désactivée : aucun réveil. Activée : un réveil par touche, compté à part dans `flair --stats` (« Expansion des mots-clés »), pas dans les réveils.
  - *Limites* : pas sous Wayland, ni dans xterm, ni dans une application lancée en administrateur, ni avec un clavier tactile ou une saisie chinoise ou japonaise. Sous Windows, un clic n'est remarqué qu'à la touche suivante (observer la souris réveillerait Flair à chaque mouvement). Un antivirus peut se méfier d'un programme qui observe le clavier.
- **Classement** : le nom compte le plus (lettres trouvées surlignées), puis le mot-clé et les tags ; un mot du texte classe le snippet sous tout nom qui correspond, donc jamais devant une application au nom exact. Un mot-clé tapé exactement met son snippet en premier. Chaque utilisation compte dans la frecency (`snippet:<id>`). Moins de 2 ms pour 5 000 snippets (`cargo bench -p flair-providers -- snippets_5000`).
- **Touches** : `Entrée` colle, `Ctrl+Entrée` copie (l'inverse avec `snippets.primary_action = "copy"`), `Alt+Entrée` colle sans mise en forme, `Ctrl+C` copie, `Ctrl+E` modifie, `Ctrl+D` duplique, `Ctrl+F` épingle ou désépingle, `Ctrl+Suppr` deux fois supprime (`> annuler` juste après le restaure). Le groupe « Snippets » de `> raccourcis` les rappelle.
- **`.flair`** : `data/snippets.json` fait partie de l'export **Tout**, pas de « Réglages seulement », qui sert à partager (les snippets contiennent souvent des adresses ou des numéros). « Tout remplacer » remplace les snippets ; « Ajouter les thèmes, lexiques, snippets et macros » les fusionne : un snippet identique (même nom, même texte) est ignoré, un même nom avec un autre texte devient `Nom (2)`, un mot-clé déjà pris, par un snippet ou une macro, est retiré.
- **Vie privée** : jamais de texte de snippet dans les logs, seulement des identifiants, des nombres et des tailles.

## Macros

Des petits scripts qui pressent des touches, collent, lancent des applications. `Entrée` sur une macro la vérifie, demande ses arguments s'il y en a, cache Flair, rend le focus à la fenêtre d'avant et la joue. `> macro nouvelle` (ou « Créer une macro » en tête de `> macros`) ouvre l'éditeur, `Ctrl+E` sur une macro la modifie, `Ctrl+D` la duplique. Cahier des charges : [`PROMPT-MACRO.md`](../prompts/PROMPT-MACRO.md).

On les trouve comme les snippets : nom, mot-clé (`!ticket`), tag (`#travail`, qui garde les snippets et les macros) ou mot de la description, la première ligne de commentaire du script. `> macros` les liste toutes ; `Ctrl+F` épingle, `Ctrl+Suppr` deux fois supprime, `> annuler` restaure. Une macro dont le script a une erreur le dit dans sa ligne (« Erreur ligne 4 »).

**Guide** : `> aide macros` (`> help macros`), ou « Guide des macros » dans l'en-tête de l'éditeur (`Échap` y ramène). Une ligne par base du langage (variables, conditions, boucles, fonctions, `try`, textes), une par fonction, une pour les noms de touches, une pour l'arrêt d'une macro, les exemples complets, et le [livre de Rhai](https://rhai.rs/book/) pour le reste du langage. `Entrée` en donne le détail : le code ligne par ligne, qu'`Entrée` copie. Il est généré depuis le catalogue des fonctions et `flair-core/src/macros/guide.rs` ; un test vérifie que chaque bout de code du guide passe la vérification sans erreur ni avertissement, en français et en anglais. Les touches des macros (liste et éditeur) sont dans le groupe « Macros » de `> raccourcis`.

```rhai
// Ouvre un ticket pour un client
let client = arg("client");
launch("Firefox");
key("ctrl+t");
paste(`suivi.exemple.fr/new?client=${url_encode(client)}`);
key("enter");
```

- **Éditeur** : le cadre de celui des snippets (en-tête avec le titre, pied, brouillon gardé quand Flair se cache, double `Échap`), les champs sur une ligne au-dessus du code : nom et icône, mot-clé, raccourci global, tags (partagés avec les snippets). Le code est en JetBrains Mono, surligné par un petit analyseur à nous (`flair-core/src/macros/lexer.rs`, tolérant au code incomplet) : mots-clés et `${…}` en accent, fonctions de Flair en semi-gras, commentaires discrets. Le code se lit comme dans un éditeur : numéros des lignes à gauche (une ligne coupée par la largeur n'a son numéro que sur sa première rangée), ligne du curseur légèrement éclairée, et chaque problème sur sa ligne, à la façon d'Error Lens : la ligne teintée (rouge pour une erreur, jaune pour un avertissement), le message après sa fin. Les coupures sont mesurées avec le moteur de texte d'Iced, police et largeur comprises, pour tomber sur celles de l'éditeur ; le code défile dans une zone à nous, qui suit le curseur. Un problème d'un champ (nom, mot-clé ou raccourci déjà pris…) met un « ! » sur le champ, le message en infobulle. Touches : `Tab` / `Maj+Tab` indentent, `Entrée` garde l'indentation (et ajoute un niveau après `{`), `}` en début de ligne désindente, `(`, `[`, `{`, `"` et `'` se ferment d'eux-mêmes, le curseur entre les deux (pas dans un commentaire ni dans une chaîne, ni quand un mot suit ; une sélection est entourée), taper le caractère fermant passe par-dessus celui déjà là, `Retour arrière` dans une paire vide enlève les deux, `Ctrl+/` commente, `Ctrl+Z` / `Ctrl+Y` annulent et rétablissent, `Ctrl+G` va au problème suivant, `Ctrl+Tab` change de champ, `Ctrl+Entrée` enregistre. **Complétion** (`Ctrl+Espace`, et d'elle-même après 2 lettres d'un nom) : fonctions de Flair avec leurs paramètres et leur description, mots-clés, variables et fonctions du script ; dans `key("`, les noms de touches (après un `+` aussi) ; dans `launch("`, `focus("`, `wait_window("`, les applications installées ; dans `snippet("`, `paste_snippet("`, les snippets. `Entrée` ou `Tab` insère, `Échap` ferme. La liste s'ouvre sous la ligne du curseur (au-dessus en bas du champ). `Ctrl+Maj+K` **enregistre une combinaison** : la suivante, quelle qu'elle soit (`Tab`, `Entrée`, `Échap` compris, `Alt+F4` aussi : la fenêtre ne se ferme pas), est écrite `key("ctrl+shift+t");` (pendant l'écoute, le pied le dit) (lettres où elles sont imprimées, chiffres par leur touche : en AZERTY comme en QWERTY) ; celles que le système garde (`Alt+Tab`, `Win+D`) n'arrivent pas à Flair. `Ctrl+Maj+L` **choisit une application** dans une liste filtrable avec icônes et écrit `launch("Firefox");`. **Essayer** (`Ctrl+Maj+Entrée`, ou le bouton du pied) joue le brouillon sans l'enregistrer, comme `Entrée` sur une macro (arguments compris) ; au retour, dans le pied : « Essai terminé en 3,2 s » ou l'erreur, celle-ci aussi sur sa ligne avec le curseur jusqu'à la modification suivante ; une erreur est aussi notifiée. La **console** (`Ctrl+Maj+O`, ou « Console (n) » dans le pied) montre les 20 dernières lignes de `print` / `debug` de l'essai, en mémoire seulement, jamais dans les logs. `Échap` ferme d'abord la complétion, la liste des applications ou l'écoute. Le champ du raccourci enregistre la combinaison pressée (`Retour arrière` le vide) ; un raccourci pris par une autre application est refusé à l'enregistrement. Une erreur ou un champ invalide empêche d'enregistrer, le curseur va dessus. Un clic sur la notification d'une erreur ouvre l'éditeur sur sa ligne.
- **Fichier** : `macros.json` dans le dossier de données, mêmes règles que `snippets.json`. Format : `{"format": 1, "macros": [{"name": "Nouveau ticket", "script": "key(\"ctrl+t\");", "keyword": "!ticket", "tags": ["travail"], "icon": "zap", "hotkey": "Ctrl+Alt+T"}]}`. Un mot-clé est unique parmi les snippets et les macros. Un script qui a une erreur est gardé.
- **Langage** : [Rhai](https://rhai.rs) (variables, `if`, boucles, fonctions, `try`, chaînes interpolées), sans `eval` ni `import` : un script ne lit aucun fichier et n'accède pas au réseau. Les macros ajoutent environ 2 Mo au binaire Windows et 2,4 Mo au binaire Linux.
- **Vérification** (`flair-core/src/macros/check.rs`) : sans rien lancer, elle donne la ligne et un message traduit. Erreurs : syntaxe, variable non déclarée, mauvais nombre ou type de valeurs, touche inconnue, raccourci de Flair. Avertissements : fonction, application ou snippet introuvable. Les scripts sont vérifiés une fois après chaque changement, pas à chaque touche.
- **Vitesse** : 1 ms au plus pour 2 000 macros, 15 ms pour la première recherche après un changement (`cargo bench -p flair-providers -- macros_2000`).
- **`.flair`** : `data/macros.json` fait partie de l'export **Tout**, pas de « Réglages seulement ». « Ajouter » fusionne avec les règles des snippets et retire un raccourci déjà pris. Une macro est un script, importé sans vérification particulière : n'importez que des fichiers dont vous connaissez l'origine.
- **Exécution** : un fil `macro`, une seule macro à la fois. `Échap` (`macros.stop_key`) l'arrête, sauf si c'est la macro qui envoie la touche ; le raccourci de Flair aussi, et Flair dit alors à quelle ligne. Une erreur arrête la macro et le notifie (« Macro « Ticket » arrêtée ligne 4 », et la raison) ; `stop("message")` notifie le message ; une fin normale, `stop()` ou `Échap` ne disent rien. Une boucle qui tourne sans rien envoyer s'arrête seule (« Boucle sans fin ? »).
- **Garde-fous** : jamais de touche quand la fenêtre active est Flair, ni vers une fenêtre lancée en administrateur sous Windows (Windows les bloquerait sans le dire). Les touches de la macro ne déclenchent pas les mots-clés des snippets. Les modificateurs encore tenus (`Ctrl` de `Ctrl+Entrée`) sont relâchés au début, et tout ce que la macro a pressé l'est à la fin, même sur une erreur.
- **Presse-papier** : `paste()` et `paste_snippet()` le remettent comme avant 500 ms après, sauf si quelque chose a été copié entre-temps (`macros.restore_clipboard`). Les terminaux Linux reçoivent `Ctrl+Maj+V`, xterm le texte tapé.
- **Applications** : `launch()` lance comme la ligne d'une application (jamais en administrateur), attend sa fenêtre et la ramène devant si elle était déjà ouverte. Sous Wayland, aucune application ordinaire ne voit les fenêtres des autres : sur GNOME, Flair passe par sa propre extension GNOME Shell (ci-dessous). Sans elle (autre bureau, extension pas encore chargée ou désactivée), `launch()` attend `macros.launch_blind_wait`, `focus()` et `wait_window()` répondent `false`, `active_app()` et `active_title()` `""`, et seul le raccourci de Flair arrête une macro.
- **Extension GNOME Shell** (`assets/gnome-extension/`, GNOME 46 à 50, `flair@tomucard.github.io`) : écrite dans `~/.local/share/gnome-shell/extensions/` et activée par l'installation de Flair (et à chaque mise à jour), retirée à la désinstallation. GNOME ne la charge qu'à la session suivante : la première macro qui la trouve absente le dit une fois (« Déconnectez-vous puis reconnectez-vous… »). Elle publie sur le bus de session (`io.github.tomucard.Flair.Shell`) la fenêtre active (application, `WM_CLASS`, titre, pid, identifiant), met devant une fenêtre d'une application, prévient des changements de fenêtre seulement pendant une attente de macro, et prend la touche d'arrêt (`macros.stop_key`) le temps d'une macro : la touche n'arrive alors pas à l'application, sauf quand la macro l'envoie elle-même (Flair la relâche le temps de l'envoi). Elle n'envoie jamais de touches (c'est le portail) et ne répond qu'à Flair : l'exécutable de l'appelant (`/proc/<pid>/exe`) doit être celui noté à l'installation (`flair-exe`), et ses signaux ne vont qu'à Flair. Si Flair s'arrête pendant une macro, elle relâche tout. Une extension d'une autre version que Flair (mise à jour, session pas encore refaite) compte comme absente. `paste()` reconnaît aussi les terminaux GNOME par leur identifiant d'application (`Ctrl+Maj+V`).
- **Linux** : touches par XTEST ; un caractère absent de la disposition (`—`, `€` sur un clavier US) emprunte un code de touche libre le temps du texte. `env -u WAYLAND_DISPLAY cargo test -p flair-platform --test x11_input -- --ignored` le vérifie.
- **Wayland (Ubuntu, GNOME 46 et plus)** : touches par le portail XDG RemoteDesktop (`zbus`), jamais par XTEST via XWayland (qui redemanderait l'autorisation sans cesse). La session du portail s'ouvre à la première touche d'une macro et se ferme à sa fin : rien d'ouvert au repos. La première fois, GNOME demande « Autoriser l'interaction à distance ? » ; son jeton de restauration (portail version 2) est gardé dans le dossier de données (`remote-desktop.token`, lisible par l'utilisateur seul, jamais exporté ni dans les logs) et évite de redemander ensuite, même après un redémarrage. Refusée, l'autorisation donne l'erreur « Flair n'a pas l'autorisation d'utiliser le clavier », une notification qui mène à `> macros autoriser` (`> macros allow`), et `can_send_keys()` vaut `false` ; cette commande oublie le jeton et le refus, et GNOME redemande à la macro suivante. Les touches sont des keysyms : GNOME trouve la touche dans la disposition et ajoute `Maj` ou `AltGr` ; un caractère absent de la disposition (lue par XWayland) est collé. `paste()` passe par le presse-papier puis `Ctrl+V`. Pendant la session, GNOME affiche une icône orange dans la barre du haut. Les modificateurs encore tenus ne peuvent pas être relâchés par le portail : Flair attend 300 ms avant la première touche. Les touches sont envoyées en codes de touches, trouvés dans la disposition lue par XWayland, avec `Maj` et `AltGr` pressés par Flair comme sous X11 : en keysyms, GNOME 46 perdait les caractères absents de la disposition et faisait passer après les suivantes les touches qu'il décalait lui-même. Deux touches sont séparées d'au moins 2 ms : sans pause, IBus (la méthode de saisie d'Ubuntu) les mélange. Le portail range les autorisations par identifiant d'application, lu dans le scope systemd : lancé depuis un terminal, Flair se met dans son propre scope (`app-flair-<pid>.scope`), sans quoi l'autorisation donnée à Flair lancé depuis le terminal était redemandée pour Flair lancé par le bureau. Vérifié sur Ubuntu 24.04 (GNOME 46) : question posée une fois, plus jamais après un redémarrage. Ubuntu 26.04 (GNOME 50) n'a pas encore été essayé.
- **Raccourci global** (`"hotkey"`) : la macro se joue dans la fenêtre active, sans afficher Flair ; avec des arguments, Flair les demande puis la joue dans cette fenêtre ; avec une erreur, elle n'est pas jouée et Flair le notifie. Pendant une macro, les autres raccourcis de macros sont ignorés. Un raccourci pris par une autre application reste dans la macro : sa ligne dit « Raccourci indisponible » et Flair le notifie. Le raccourci de Flair passe avant celui d'une macro. Pour les enregistrer, `macros.json` est lu au démarrage s'il contient un raccourci, la seule exception à sa lecture à la première utilisation ; supprimer, `> annuler` et un import les mettent à jour. Sous X11, une seule connexion et un seul fil, bloqué tant qu'aucun raccourci n'est pressé, servent toutes les macros. Sous Wayland : le portail GlobalShortcuts (GNOME 48+, KDE), une seule session pour le raccourci de Flair et ceux des macros (identifiants `toggle` et `macro-<id>`, la description est le nom de la macro), refaite d'un coup quand la liste change ; le bureau peut demander de confirmer. Sous GNOME 46 et 47 (Ubuntu 24.04), un raccourci personnalisé de GNOME par macro (« Flair – nom », Paramètres › Clavier) lance `flair --macro <id>`, transmis à l'instance lancée ; une touche déjà prise par GNOME est refusée par l'éditeur. Ces raccourcis sont retirés avec leur macro et à la désinstallation.
- **Statistiques** : `flair --stats` compte les macros jouées, arrêtées et en erreur, et les raccourcis de macros enregistrés.
- **Vie privée** : ni script, ni nom, ni mot-clé, ni texte tapé ou collé, ni titre de fenêtre, ni message dans les logs, seulement des identifiants, des lignes, des noms de fonctions et des durées.

Fonctions (tableau généré depuis `flair-core/src/macros/catalog.rs`) :

<!-- macro-functions:start -->
| Fonction | Effet | Exemple |
|---|---|---|
| `key(combo)`, `key(combo, n)` | Appuie sur une combinaison de touches, n fois (1 à 100) | `key("ctrl+shift+t");` |
| `paste(text)` | Colle un texte brut | `` paste(`Bonjour ${arg("nom")},`); `` |
| `paste_snippet(name)` | Colle un snippet, mise en forme comprise, placeholders évalués | `paste_snippet("Signature");` |
| `type_text(text)` | Tape un texte caractère par caractère, là où coller est refusé | `type_text("Pâte à crêpes — 3 €");` |
| `wait(ms)` | Attend un nombre de millisecondes (10 ms à 5 min) | `wait(1500);` |
| `launch(app)`, `launch(app, s)` | Lance une application par son nom et attend sa fenêtre, au plus s secondes (0 : sans attendre) ; arrête la macro si elle n'arrive pas, sauf dans un try | `launch("Firefox", 5);` |
| `open(target)` | Ouvre une adresse, un fichier ou un dossier avec l'application par défaut | `open("~/Documents/devis.ods");` |
| `focus(app)` | Met au premier plan une fenêtre de l'application ; false s'il n'y en a pas | `if !focus("Spotify") { launch("Spotify"); }` |
| `wait_window(app, s)` | Attend au plus s secondes que la fenêtre active soit à l'application ; false sinon | `if !wait_window("Teams", 5) { stop("Teams absent"); }` |
| `set_clipboard(text)` | Met un texte dans le presse-papier, sans le coller | `set_clipboard(uuid());` |
| `stop()`, `stop(message)` | Termine la macro ; avec un message, Flair le notifie | `stop("Rien à coller");` |
| `active_app()` | Le nom de l'application de la fenêtre active, vide s'il est inconnu | `if active_app() == "Firefox" { key("ctrl+t"); }` |
| `active_title()` | Le titre de la fenêtre active | `if active_title().contains("Gmail") { key("c"); }` |
| `clipboard()` | Le texte du presse-papier à cet instant, vide s'il n'y en a pas | `for line in clipboard().split("\n") { paste(line); }` |
| `os()` | Le système : windows ou linux | `if os() == "windows" { key("super+e"); }` |
| `can_send_keys()` | false quand Flair ne peut pas envoyer de touches (Wayland sans autorisation) | `if !can_send_keys() { stop("Clavier refusé"); }` |
| `date(format)`, `date(format, offset)` | La date et l'heure, avec les formats et décalages du placeholder date des snippets | `paste(date("yyyy-MM-dd", "+1d"));` |
| `hour()` | L'heure, de 0 à 23 | `if hour() < 18 { paste("Bonjour"); }` |
| `minute()` | Les minutes, de 0 à 59 | `if minute() == 0 { paste("pile"); }` |
| `weekday()` | Le jour de la semaine : 1 pour lundi, 7 pour dimanche | `if weekday() > 5 { stop("Bon week-end"); }` |
| `uuid()` | Un identifiant unique (UUID v4) | `paste(uuid());` |
| `calc(expression)` | Le résultat de la calculatrice de Flair, vide s'il n'y en a pas | `paste(calc("15% de 240"));` |
| `snippet(name)` | Le texte brut d'un snippet, placeholders évalués | `set_clipboard(snippet("Adresse pro"));` |
| `expand(text)` | Évalue les placeholders de snippet d'un texte | `paste(expand("{date format=\"d MMMM\"}"));` |
| `url_encode(text)` | Encode un texte pour une adresse web | `` open(`https://exemple.fr/?q=${url_encode(clipboard())}`); `` |
| `arg(name)`, `arg(name, default)`, `arg(name, options)` | Une valeur demandée avant de jouer la macro, avec une valeur par défaut ou une liste de choix | `paste(arg("ton", ["poli", "neutre"]));` |
<!-- macro-functions:end -->

## Coffre de mots de passe

Flair garde vos mots de passe dans un fichier chiffré au format **KeePass** (KDBX 4), que [KeePassXC](https://keepassxc.org) ouvre aussi. Le cahier des charges est dans [`PROMPT-MOTS-DE-PASSE.md`](../prompts/PROMPT-MOTS-DE-PASSE.md).

- **Chercher** : `*` en premier caractère (`* google`). `*` seul liste les comptes. Sans `*`, aucun compte n'apparaît nulle part, et un mot de passe n'apparaît **jamais** dans la liste, même en points.
- **Mot de passe maître** : tapé une fois (12 caractères au moins ; `Ctrl+G` propose une phrase de six mots). Le coffre reste ouvert jusqu'à la fermeture de Flair. **Personne ne peut le retrouver** : notez-le sur papier.
- **Copier** : `Entrée` copie le mot de passe, `Ctrl+Entrée` l'identifiant, `Alt+Entrée` copie le mot de passe et ouvre le site. Le mot de passe n'entre pas dans l'historique du presse-papier de Windows ni dans sa synchronisation, et il est effacé après 30 s (`vault.clipboard_clear`), sauf si autre chose a été copié entre-temps.
- **Écrire** : `Ctrl+V` cache Flair, revient à la fenêtre d'avant et y tape l'identifiant, `Tab`, puis le mot de passe, sans passer par le presse-papier. `Ctrl+Maj+V` tape le mot de passe seul. Placez d'abord le curseur dans le champ de l'identifiant. Flair n'appuie pas sur `Entrée` (réglage `vault.type_enter`). Avec `Ctrl` enfoncé, la ligne dit dans quelle fenêtre elle écrirait. Si la fenêtre change, la saisie s'arrête ; `Échap` (`macros.stop_key`) ou le raccourci de Flair l'arrêtent aussi.
- **Ajouter et modifier** : « Ajouter un compte » est la première ligne de `*`, ou la seule quand rien ne correspond. `Ctrl+E` modifie un compte ; le mot de passe y est masqué, l'icône œil (`Ctrl+R`) l'affiche. `Ctrl+D` duplique, `Ctrl+Suppr` deux fois met à la corbeille du coffre, `> annuler` l'en ressort. L'ancien mot de passe reste dans l'historique KeePass du compte.
- **Connexion en deux pages** (Google, Microsoft…) : dans l'éditeur, « Ctrl V écrit » change ce qui est tapé. Avec « Connexion en deux pages », `Ctrl+V` tape l'identifiant et `Entrée`, puis copie le mot de passe (hors de l'historique, effacé après `vault.clipboard_clear`) : collez-le sur la page suivante avec `Ctrl+V`. Il n'est jamais tapé tout seul, car si la page suivante ne vient pas, il arriverait en clair dans le champ de l'identifiant. Une séquence KeePass déjà présente est gardée telle quelle.
- **Générer** : `Ctrl+G` dans l'éditeur, ou `> coffre générer`, même coffre fermé. Deux onglets, Caractères et Mots ; les derniers choix sont gardés.
- **Commandes** : `> coffre` les liste. `> verrouiller coffre` le ferme à la main.

### Ce que le coffre protège, et ce qu'il ne protège pas

La même liste est dans Flair, en plus court : `> aide coffre`.

| Menace | Protégé ? |
|---|---|
| PC ou disque volé, éteint ; copie du fichier du coffre | **Oui**, tant que le mot de passe maître est solide |
| Autre utilisateur du même PC | **Oui** |
| Fichier du coffre modifié par quelqu'un d'autre | **Oui** : il est refusé à l'ouverture |
| Fichier remplacé par une version plus ancienne du même coffre | **Non** : elle est authentique, Flair ne peut pas le voir |
| Historique du presse-papier de Windows et sa synchronisation | **Oui** |
| Quelqu'un devant la session ouverte, coffre ouvert | **Non** : verrouillez la session, ou activez `vault.lock_with_session` |
| Logiciel malveillant lancé sous le même compte | **Non** : il peut lire les touches, le presse-papier et la mémoire de Flair, ou remplacer Flair |
| Veille prolongée ou fichier d'échange, coffre ouvert | **En partie** : la clé reste hors du fichier d'échange, mais la veille prolongée écrit toute la mémoire sur le disque. Seul le chiffrement du disque (BitLocker, LUKS) couvre ce cas |
| Faux site | **Non**. `Alt+Entrée` aide : il ouvre l'adresse enregistrée dans le compte |
| `Ctrl+V` alors que le curseur est au mauvais endroit | **En partie** : Flair vérifie la fenêtre, pas le champ |
| Capture d'écran pendant qu'un mot de passe est affiché | **Oui** sous Windows : Flair en est absent. **Non** sous Linux, qui n'a pas d'équivalent |
| Mot de passe maître oublié | **Aucune récupération** |

Les champs de texte et le presse-papier copient ce qu'on y tape dans des zones de mémoire que Flair ne peut pas toutes effacer : ces protections réduisent les traces, elles n'arrêtent pas un logiciel malveillant.

**Ordinateur quantique** : le fichier n'utilise ni RSA ni courbe elliptique, seulement des clés symétriques de 256 bits, des empreintes et Argon2id, que les attaques quantiques connues laissent hors de portée. Le maillon faible est le mot de passe maître. La signature des mises à jour de Flair (minisign, Ed25519), elle, n'est pas post-quantique.

### Le fichier

`vault/flair.kdbx` dans le dossier de données, ou le fichier choisi avec `> coffre ouvrir` (`vault.file`). ChaCha20 et Argon2id (256 Mio, 3 passes, 4 voies). Chaque enregistrement part du fichier du moment, est relu avant de le remplacer, et laisse l'ancien dans `backups/`, à côté (10 copies, chiffrées comme lui) : une modification faite entre-temps dans KeePassXC n'est pas perdue. Les groupes, pièces jointes et champs que Flair n'affiche pas sont gardés.

- Le coffre n'est **jamais** dans un `.flair`, ni son chemin : pour le sauvegarder, copiez son fichier (`> coffre dossier`).
- « Tout supprimer » (`> désinstaller`) le garde, avec ses copies.
- Après un changement de mot de passe maître, Flair propose de supprimer ses copies de sauvegarde, qui s'ouvrent encore avec l'ancien.
- KeePassXC 2.7.10 refuse parfois d'enregistrer un coffre chiffré avec ChaCha20 (« Cannot process 0 length data », environ une fois sur 500) : c'est un défaut de KeePassXC, le fichier n'est pas touché, et enregistrer à nouveau suffit.
- Un coffre venu d'ailleurs garde ses paramètres ; s'ils sont plus faibles, `> coffre renforcer` lui donne ceux de Flair.
- Rien n'en sort dans les journaux : ni nom, ni identifiant, ni site, ni recherche, ni chemin. Un test joue une session complète avec des valeurs repères et les cherche partout.

## Installer

Télécharger `flair-windows-x86_64.exe` (ou `flair-linux-x86_64`) depuis la [page des versions](https://github.com/TomuCard/Flair/releases) et le lancer. Au premier lancement, Flair propose :
- **Installer Flair** : copie dans `%LocalAppData%\Programs\Flair\flair.exe` (sans droits administrateur), raccourci dans le menu Démarrer, lancement au démarrage (coché par défaut), entrée dans « Applications installées », association des fichiers `.flair`. Sous Linux : `~/.local/bin/flair`, entrée `.desktop`, icône, type MIME ;
- **Utiliser sans installer** : mode portable, Flair reste où il est (les mises à jour marchent si le dossier est accessible en écriture).

**Avertissement SmartScreen** : l'exe n'est pas encore signé avec un certificat Authenticode. Au **premier** lancement d'un exe téléchargé avec un navigateur, Windows affiche « Windows a protégé votre ordinateur » : cliquer sur « Informations complémentaires » puis « Exécuter quand même ». Les mises à jour téléchargées par Flair lui-même ne déclenchent pas cet avertissement.

**Désinstaller** : `> désinstaller` / `> uninstall`, ou depuis Paramètres → Applications installées. Flair demande s'il faut garder la configuration et les données.

## Compiler et lancer

Prérequis : Rust stable (édition 2024), installé avec [rustup](https://rustup.rs).

### Linux (et WSL2)

```bash
cargo build                 # debug
cargo build --release       # optimisé (LTO fat, binaire strippé)
cargo run -p flair-app -- --show
```

Dépendances d'exécution sous Linux (déjà présentes sur un bureau) : `libxkbcommon` (+ `libxkbcommon-x11` sous X11), un serveur D-Bus de session pour l'icône de notification. Aucune bibliothèque système n'est nécessaire pour compiler.

**Sous WSL2 (WSLg)** :
- WSLg est une session Wayland : le raccourci global n'y existe pas. Utiliser `flair --toggle` (ou `--show`) depuis un terminal ;
- WSLg n'expose pas de pilote Vulkan matériel : `renderer = "gpu"` (wgpu) y reste bloqué à la création de la surface. Le rendu logiciel (choix par défaut, voir « Moteur de rendu ») fonctionne ;
- si la fenêtre ne s'ouvre pas (« NoCompositor »), lancer avec `XDG_RUNTIME_DIR=/mnt/wslg/runtime-dir`.

### Windows, compilé depuis WSL

```bash
cargo install cargo-xwin
rustup target add x86_64-pc-windows-msvc
cargo xwin build --release --target x86_64-pc-windows-msvc -p flair-app
# → target/x86_64-pc-windows-msvc/release/flair.exe
```

Puis lancer le `.exe` depuis WSL ou après l'avoir copié sous `C:\`. La CRT est liée statiquement (`.cargo/config.toml`) : aucun Visual C++ Redistributable n'est nécessaire. En release, aucune console ne s'ouvre (`windows_subsystem = "windows"`).

### Windows, compilé nativement

```powershell
cargo build --release -p flair-app
```

## Utilisation

Flair tourne en permanence en arrière-plan ; la fenêtre est cachée et réaffichée, jamais relancée.

| Commande | Effet |
|---|---|
| `flair` | Lance Flair et affiche la fenêtre ; si Flair tourne déjà, affiche sa fenêtre |
| `flair --background` | Lance Flair sans afficher la fenêtre (utilisé par « Lancer au démarrage ») |
| `flair --toggle` | Affiche ou cache la fenêtre de l'instance lancée (à lier à un raccourci du bureau sous Wayland) |
| `flair --show` | Affiche la fenêtre |
| `flair --macro <id>` | Joue une macro dans la fenêtre active, comme son raccourci (raccourcis GNOME sous Wayland) ; lance Flair en arrière-plan s'il ne tourne pas |
| `flair --stats` | Statistiques de l'instance lancée (mémoire, réveils, temps du dernier affichage, moteur de rendu…) |
| `flair --quit` | Ferme l'instance lancée |
| `flair --update` | Cherche une mise à jour et l'installe |
| `flair --export <fichier> [--settings-only]` | Exporte tout (ou les réglages seulement) dans un `.flair` |
| `flair --import <fichier> [--merge]` | Importe un `.flair` (sauvegarde automatique avant) ; `--merge` : thèmes et lexiques seulement |
| `flair <fichier>.flair` | Ouvre Flair sur le résumé d'import (double-clic sur un export) |
| `flair --uninstall` | Affiche l'écran de désinstallation |
| `flair --version` | Version, commit, date de compilation et canal |

### Commandes `>`

Tout ce qui se règle dans `config.toml` se règle aussi depuis Flair. `>` seul affiche les commandes les plus utiles, puis `> help` / `> aide` et `> raccourcis` / `> shortcuts` en dernier ; `> help` les liste **toutes** par catégorie (Réglages, Apparence, Langues, Recherche et fichiers, Web, Calcul, Snippets, Macros, Coffre, Système, Flair), avec une description et un exemple ; `> help fich` filtre ; `> aide snippets` et `> aide macros` sont les guides des snippets et des macros, `> aide coffre` dit ce que le coffre protège ; `Entrée` sur une commande affiche sa syntaxe, `Tab` l'écrit dans le champ. L'aide est générée depuis le catalogue des commandes, les fichiers de langue et le registre des réglages (un test vérifie que chaque commande a un titre, une description et un exemple dans les deux langues, et des mots dans chaque langue).

**Mots des commandes** : dans les fichiers de langue (`[commands]`, `[arguments]` de `lexicon/fr.toml`, `en.toml`), ils suivent donc les langues actives : avec le français désactivé, `> verrouiller` n'est plus reconnu, `> lock` l'est. `> help` / `> aide`, `> config` et `> langue` / `> language` sont aussi dans `common.toml` et marchent toujours (on peut toujours réactiver une langue). Accents et casse ignorés ; la forme la plus longue l'emporte (`> redémarrer flair` avant `> redémarrer`). **Autocomplétion** : `> con`, `> config the`, `> config theme.mode ` proposent les commandes, les réglages puis les valeurs ; `Tab` complète.

| Commande (FR / EN) | Effet |
|---|---|
| `> config` / `> réglages` / `> settings` | Tous les réglages avec leur valeur, leur défaut s'il diffère et les valeurs permises ; filtre flou sur la clé, le nom et les alias des deux langues (`> config transp` → `theme.opacity`). `Entrée` bascule un booléen, liste les choix d'une liste de valeurs, ou écrit `> config <réglage> <valeur actuelle>` prêt à modifier |
| `> config <réglage> <valeur>` | `> config max_results 10`, `> config transparence 0.9`, `> config calc.angle_unit rad` ; `défaut` / `reset` remet la valeur par défaut ; listes : `ajouter` / `add`, `retirer` / `remove` |
| `> config ouvrir` / `open`, `> config recharger` / `reload` | Ouvre le fichier dans l'éditeur par défaut, le relit |
| `> annuler` / `> undo` | Annule le dernier changement de réglage fait par commande, sinon le dernier import |
| `> transparence 0.9`, `> raccourci Ctrl+Espace`, `> démarrage on`, `> résultats 10`, `> icônes mono`, `> rendu cpu` | Raccourcis vers un réglage (`opacity`, `hotkey`, `autostart`, `results`, `icons`, `renderer`) |
| `> fichiers` / `> files` | `ajouter D:\Projets`, `exclure .venv`, `cachés on`, `retirer …` ; seul : les réglages des fichiers |
| `> web` | Liste les moteurs (`Entrée` : chercher avec) ; `> web ajouter yt YouTube https://www.youtube.com/results?search_query={query}` ; `> web retirer yt` |
| `> calcul` / `> calc` | `angle rad`, `chiffres 15`, `devises on`, `octets binaire` |
| `> batterie pause on` / `> battery pause off` | Pause de l'indexation sur batterie |
| `> langue` / `> language` | Langues de saisie avec leur état et leur ordre (`Entrée` active ou désactive), et la langue de l'interface ; `> langue fr désactiver`, `> language en prefer`, `> langue interface en`. Désactiver la dernière langue active est refusé |
| `> coffre` / `> vault` | État du [coffre](#coffre-de-mots-de-passe), emplacement et commandes : `nouveau` / `new`, `générer` / `generate`, `verrouiller` / `lock`, `mot de passe` / `password` (changer le mot de passe maître), `ouvrir` / `open` (un `.kdbx` existant), `dossier` / `folder`, `renforcer` / `strengthen` |
| `> verrouiller coffre` / `> lock vault` | Ferme le coffre ; `> verrouiller` seul verrouille toujours la session |
| `> verrouiller` / `> lock`, `> veille` / `> sleep`, `> éteindre` / `> shutdown`, `> redémarrer` / `> restart`, `> se déconnecter` / `> log out`, `> vider la corbeille` / `> empty trash` | Commandes système (aussi trouvées sans `>` : taper `verrouiller` suffit). Éteindre, redémarrer, se déconnecter et vider la corbeille demandent un **second `Entrée`** |
| `> réindexer` / `> reindex` | Reparcourt les applications et les fichiers |
| `> historique effacer` / `> history clear` | Efface l'historique des calculs et la frecency (second `Entrée`) |
| `> notifications on` / `off`, `> notifications test` | Notifier ou non les problèmes quand Flair est caché ; envoyer une notification d'essai |
| `> statistiques` / `> stats`, `> journaux` / `> logs` | Statistiques ; ouvre le dossier des journaux |
| `> raccourcis` / `> shortcuts` (aussi `> touches` / `> keys`) | Tous les raccourcis clavier et préfixes de recherche, par groupe (Partout, Liste, Barre de favoris, Snippets, Macros, Coffre, Préfixes), dans la langue de l'interface ; `> raccourcis fav` filtre. Le raccourci global et les mots-clés web sont ceux de la config ; `Entrée` sur le raccourci global écrit `> raccourci ` pour le changer |
| `> mise à jour` / `> update` (+ `annuler` / `rollback`, `canal stable`) | Mise à jour, retour à la version précédente, canal |
| `> exporter` / `> export`, `> importer` / `> import` | Fichier `.flair` (voir plus bas) |
| `> redémarrer flair` / `> restart flair` | Relance Flair (proposé après un réglage appliqué au démarrage : `log_level`, `resources.renderer`) |
| `> version`, `> installer` / `> install` (mode portable), `> désinstaller` / `> uninstall`, `> quitter` / `> quit` | |

**Règles communes** :
- **Validation avant écriture**, avec les règles du fichier : une valeur invalide affiche la raison dans la ligne (« doit être entre 1 et 20 ») et rien n'est écrit.
- **Écriture avec `toml_edit`**, commentaires et mise en forme gardés, puis application immédiate. Les moteurs web sont réécrits en blocs `[[web]]`.
- **Aperçu en direct** des réglages d'apparence (`theme.opacity`, `theme.mode`, `theme.light`, `theme.dark`) : la ligne sélectionnée s'applique pendant qu'on navigue ; `Entrée` la garde, `Échap` ou une autre saisie revient en arrière.
- **Raccourci global** : le nouveau est enregistré d'abord ; refusé (déjà pris, Wayland), l'ancien reste et la raison s'affiche.
- **Lancement au démarrage** : l'entrée du système (registre `Run`, fichier `autostart`) est changée en même temps que le réglage.

**Recherche web** : chaque moteur de `[[web]]` a un mot-clé (par défaut `g` Google, `ddg` DuckDuckGo, `wiki` Wikipédia, `yt` YouTube : `g rust iced`, `yt lofi`) ; `?` cherche avec tous les moteurs (`? rust` ; `?yt lofi` avec un seul) ; sans préfixe, « Rechercher « … » sur le web » (premier moteur de la liste) est toujours proposé en dernier. La requête est encodée en UTF-8 (`été & co` → `%C3%A9t%C3%A9+%26+co`).

**Commandes système** : Windows : `LockWorkStation`, `SetSuspendState`, `ExitWindowsEx` (avec le privilège d'arrêt activé pour éteindre et redémarrer), `SHEmptyRecycleBinW`. Linux : `loginctl lock-session` / `terminate-session`, `systemctl suspend` / `poweroff` / `reboot` (logind, autorisé à l'utilisateur de la session locale active par les règles polkit par défaut), corbeille vidée selon la spécification freedesktop (`~/.local/share/Trash`). Pas de `zbus` ni de crate `trash` : les outils de systemd parlent déjà à logind, et vider la corbeille du dossier personnel tient en quelques lignes.

Une seule instance tourne à la fois : un second `flair` envoie sa commande à l'instance existante (named pipe sous Windows, socket Unix abstraite sous Linux, crate `interprocess`) puis quitte.

**Raccourci global** (`hotkey`, `Alt+Space` par défaut) :
- Windows : `global-hotkey` (`RegisterHotKey`) ;
- X11 : implémentation propre avec `x11rb` (`XGrabKey` sur la fenêtre racine, thread bloqué sur la connexion X). La crate `global-hotkey` n'est **pas** utilisée sous X11 : sa boucle interroge le serveur X toutes les 50 ms, soit 20 réveils par seconde en permanence ;
- Wayland : portail XDG GlobalShortcuts (`zbus`) quand le bureau le fournit. Sur GNOME sans portail (GNOME 46 et 47, Ubuntu 24.04), Flair écrit un raccourci personnalisé GNOME (Paramètres › Clavier › Raccourcis personnalisés) qui lance `flair --toggle`. Si GNOME utilise déjà la touche (`Alt+Espace` ouvre le menu de la fenêtre par défaut), Flair ne change rien et propose de la libérer : `Entrée` retire la touche du raccourci GNOME concerné (`gsettings reset org.gnome.desktop.wm.keybindings activate-window-menu` pour revenir en arrière). Le raccourci personnalisé est retiré à la désinstallation, ou si le portail devient disponible. Sur les autres bureaux sans portail, au premier lancement, Flair explique comment lier un raccourci du bureau à `flair --toggle`.

Si le raccourci est déjà pris par une autre application, Flair démarre quand même et le dit par une [notification](#notifications), ou dans sa fenêtre (`Entrée` ouvre la configuration).

**Icône de notification** : Afficher, Réindexer (applications et fichiers), Ouvrir la configuration, Rechercher une mise à jour (jalon 3), Lancer au démarrage, Statistiques, Quitter. Un clic gauche affiche ou cache la fenêtre. L'icône est le logo rendu à l'exécution (`resvg`) dans la couleur de la barre des tâches (`SystemUsesLightTheme` sous Windows).
- Windows : `tray-icon` ;
- Linux : StatusNotifierItem via `ksni` sur un runtime Tokio d'un seul thread. Le backend KSNI de `tray-icon` impose la pile `async-io`, dont le pool `blocking` garde un thread qui se réveille toutes les 500 ms pour toujours : rejeté pour la même raison que ci-dessus. Sous GNOME, l'icône demande l'extension « AppIndicator ».

### Notifications

Quand Flair est caché et que quelque chose a raté, il peut le dire par une notification du système : native, sans son, une seule à la fois. Un clic ouvre Flair ; l'ouvrir autrement affiche le message en tête de la liste et retire la notification. Flair affiché, tout reste dans sa fenêtre.

- `> notifications test` cache Flair et envoie un essai une seconde plus tard ; si le système le refuse, Flair se rouvre et le dit. `> notifications off` les coupe : les messages attendent alors la prochaine ouverture.
- **Linux** : `org.freedesktop.Notifications` (`zbus`), sous X11 comme sous Wayland. Flair n'est connecté et n'écoute les clics que tant qu'une de ses notifications existe. Le jeton d'activation du bureau (`ActivationToken`) est ignoré : Iced ne permet pas de le donner à une fenêtre existante.
- **Windows** : notifications « toast » de WinRT. Windows ne les accepte que d'une application dont le raccourci du menu Démarrer porte l'identité : **en mode portable (ou avec `cargo run` sans Flair installé), rien n'est envoyé** et les messages attendent la prochaine ouverture. Le clic, même depuis le centre de notifications, ouvre l'adresse `flair:notice/<n>`, qui lance `flair --notice` ; seul un numéro de message est accepté, et rien d'autre ne peut être demandé à Flair par une page web.
- **Installations existantes** : au premier démarrage d'une nouvelle version installée, le raccourci, le protocole `flair:` et, sous Linux, `flair.desktop` sont réécrits (sauf si le raccourci a été supprimé).
- **Ce qui notifie** : un snippet non collé (la fenêtre a changé, application lancée en administrateur, presse-papier indisponible) ; au démarrage, un raccourci impossible à enregistrer (un clic ouvre `> raccourci`) ; une erreur dans `config.toml`, un thème ou un fichier de langue, au démarrage ou quand elle apparaît pendant que Flair est caché (un clic ouvre les lignes d'erreur) ; une mise à jour annulée automatiquement. Jamais ce qui s'est bien passé.
- **Au démarrage de la session**, Flair reste caché et notifie ces problèmes au lieu d'ouvrir sa fenêtre. Il l'ouvre si les notifications sont coupées ou refusées par le système, et au premier lancement sous Wayland pour expliquer le raccourci. Plusieurs problèmes à la fois : une seule notification, dans l'ordre mise à jour annulée, raccourci, configuration ; les autres gardent leur ligne dans Flair.
- **Vie privée** : jamais de texte de snippet, de presse-papier ni de texte tapé ; les logs n'ont que le type du message. `flair --stats` compte les notifications envoyées.
- **Test D-Bus** : `cargo test -p flair-platform -- --ignored notifications` (demande `dbus-daemon`).
- **Vérification sous Windows** (Flair installé) : `> notifications test`, clic sur la notification ; un autre essai, laissé partir dans le centre de notifications (`Win+N`), puis clic depuis celui-ci ; un autre, puis Flair ouvert par son raccourci : la notification disparaît ; deux essais de suite : une seule reste ; notifications de Flair coupées dans les paramètres de Windows : Flair se rouvre et le dit.

## Mises à jour

Chaque push sur `main` dont les tests passent publie une pré-version `X.Y.Z-beta.N` (canal `beta`) ; un tag `vX.Y.Z` publie une version stable (canal `stable`, celui par défaut). Une installation faite avec une pré-version garde le canal `beta` écrit dans sa config ; `> mise à jour canal stable` passe aux versions stables. Avant la 1.1.1, ce canal s'appelait `main` (pré-versions `X.Y.Z-main.N`) : la migration de config 3 le renomme, et `> mise à jour canal main` reste compris. Le workflow `.github/workflows/release.yml` :
1. relance fmt, clippy et les tests sur Windows et Linux (**s'ils échouent, rien n'est publié**) ;
2. compile nativement sur `windows-latest` et `ubuntu-24.04` (glibc 2.39 au plus, pour qu'Ubuntu 24.04 et Debian 13 lancent le binaire), avec la version, le commit et la date intégrés (`flair --version`) ;
3. signe chaque binaire (minisign, avec `rsign2`) avec le secret `FLAIR_SIGNING_KEY`, puis vérifie la signature avec la clé publique intégrée au code ;
4. écrit `manifest.json` (version, notes de version, `min_updater_version`, `config_version`, `requires_reset`, SHA-256 de chaque binaire) ;
5. vérifie que **la version publiée précédente sait lire le nouveau manifest** (`--check-manifest`) ;
6. publie la release GitHub et ne garde que les 20 dernières pré-versions `beta`.

**Notes de version** : pour une pré-version, les messages de commit depuis la version précédente. Pour une version stable, le fichier écrit à la main `docs/releases/X.Y.Z.md` s'il existe : la page de la release l'affiche en entier, `> mise à jour` ses points de premier niveau.

**Publier une version stable** :
1. sur `dev`, mettre `version = "X.Y.Z"` dans `Cargo.toml` et écrire `docs/releases/X.Y.Z.md`, puis fusionner dans `main` (pré-version `X.Y.Z-beta.N`) ;
2. `git tag vX.Y.Z origin/main && git push origin vX.Y.Z` (le workflow refuse un tag différent de `Cargo.toml`) ;
3. aussitôt après, passer `Cargo.toml` à la version suivante (`X.Y.Z+1`) : une pré-version `X.Y.Z-beta.N` publiée après `X.Y.Z` serait plus ancienne qu'elle et jamais proposée, et le workflow refuse de la publier.

**Sécurité** :
- signature Ed25519 (minisign) **et** SHA-256 vérifiés **avant** de toucher à quoi que ce soit ; la clé publique est dans le binaire, la clé privée seulement dans le secret GitHub ;
- le commentaire signé contient la version et la plateforme : un ancien binaire signé ne peut pas être présenté comme une nouvelle version ;
- HTTPS uniquement (rustls) ; le dépôt (`TomuCard/Flair`) est fixé à la compilation, la configuration ne peut pas rediriger les mises à jour ;
- jamais de retour à une version plus ancienne, sauf `> mise à jour annuler`.

**Déroulement** : téléchargement avec progression, vérification, `flair.exe` renommé en `flair.previous.exe` (un exe en cours d'exécution peut être renommé) et remplacé par la nouvelle version, puis redémarrage. Une sauvegarde `.flair` est faite avant. La nouvelle version confirme son démarrage une fois la fenêtre prête : si elle plante **deux fois de suite** avant, le lancement suivant restaure automatiquement la version précédente et l'annonce.

**Vérification automatique** (`update.auto_check`) : au plus une fois toutes les 24 h, **seulement quand on ouvre Flair**, jamais par un minuteur. Une version disponible est signalée par une ligne dans la liste `>`. Rien n'est jamais installé sans demande.

**Gros changements** : les migrations de configuration (`config_version`, une étape testée par version, sauvegarde `.flair` avant) évitent toute réinstallation. `requires_reset = true` dans le manifest prévient avant, sauvegarde, puis réinitialise. Si la version installée est plus ancienne que `min_updater_version`, Flair renvoie vers la page des versions (seul cas de retéléchargement).

**Mises à jour désactivées** pour les compilations locales (`X.Y.Z-dev`), les installations par un gestionnaire de paquets (`/usr`) et un dossier non accessible en écriture.

## Exporter et importer : fichiers `.flair`

Un `.flair` est une archive ZIP de fichiers texte : `manifest.json`, `config.toml`, `themes/*.toml`, `lexicon/*.toml`, `data/history.json`, `data/frecency.json`, `data/favorites.json`, `data/snippets.json`, `data/macros.json` (sauf ces deux derniers dans « Réglages seulement »). Jamais l'index, le cache d'icônes, les logs ni le [coffre](#coffre-de-mots-de-passe) (son chemin non plus : un import garde celui du PC) ; le seul code est celui des [macros](#macros). Les chemins du dossier personnel sont écrits `~` pour rester valables sur un autre PC (Windows ↔ Linux).

Un `.flair` n'est pas fiable par défaut : seuls les chemins attendus sont lus, un chemin absolu ou avec `..` fait refuser toute l'archive, la taille est limitée (10 Mo par fichier, 50 Mo au total une fois décompressé), chaque fichier est validé comme s'il était écrit à la main, et **rien n'est écrit avant que toute l'archive soit lue et vérifiée**. Un fichier d'une version plus récente est refusé ; un fichier plus ancien passe par les migrations.

Sauvegardes automatiques (avant une mise à jour, un import, une migration ou une réinitialisation) : même format, dans `backups/` du dossier de données, 10 conservées.

## Thèmes

Un thème, c'est 3 couleurs (fond, texte, accent) ; toutes les autres couleurs en sont dérivées avec des contrastes garantis (voir « Organisation »). Deux thèmes intégrés, **Flair clair** et **Flair sombre** ; les autres sont des fichiers `themes/*.toml` du dossier de configuration (`%AppData%\Flair\themes\`, `~/.config/flair/themes/`) :

```toml
name = "Lavande"
background = "#1E1B2E"
foreground = "#E6E1F5"
accent = "#B79CFF"      # facultatif : sans accent, les lettres trouvées sont seulement en semi-gras
```

- **`> thème` / `> theme`** liste les thèmes ; **naviguer applique le thème en aperçu**, `Entrée` le garde, `Échap` revient en arrière. Un thème va dans l'emplacement clair ou sombre (`theme.light` / `theme.dark`) selon son fond ; si le mode est forcé sur l'autre type, il bascule.
- **`> thème 1E1B2E E6E1F5 B79CFF lavande`** crée un thème à partir de 3 couleurs (fond, texte, accent ; `#` facultatif, `#RGB` accepté) et l'affiche aussitôt en aperçu, avec « contraste ajusté » si des couleurs ont dû être corrigées (`> thème 777777 888888 808080` reste lisible). `Entrée` enregistre `themes/lavande.toml` et l'applique. Sans nom : `perso-1`, `perso-2`…
- **Mode `system`** (par défaut) : Flair suit le thème clair ou sombre du système **en direct**, sans redémarrage. Windows : valeur `AppsUseLightTheme`, surveillée par `RegNotifyChangeKeyValue` (thread bloqué jusqu'au changement). Linux : portail XDG Settings (`org.freedesktop.appearance` / `color-scheme`, signal `SettingChanged`, par `zbus` déjà présent pour l'icône de notification), avec `gsettings` en secours au démarrage. L'icône de notification change de couleur avec.
- Un fichier de thème invalide est ignoré avec un message (`> ` affiche la raison quand le champ est vide) ; il ne casse jamais le thème actif.

## Rechargement à chaud

Le dossier de configuration est surveillé (`notify`) : modifier `config.toml`, un thème ou un fichier de langue s'applique en quelques centaines de millisecondes, sans redémarrage. Une rafale d'écritures donne un seul rechargement ; le thread dort jusqu'au changement. Une erreur de syntaxe garde la dernière configuration valide et affiche l'erreur.

## Moteur de rendu

`resources.renderer = "auto" | "gpu" | "cpu"`. **`auto` choisit le rendu logiciel** (`tiny-skia`), d'après les mesures :

| Mesure (fenêtre cachée) | GPU (`wgpu`, Direct3D / Vulkan) | Logiciel (`tiny-skia`) |
|---|---|---|
| Windows 11, mémoire | 243 Mo | 31 Mo |
| WSLg, mémoire | — (bloqué, pas de GPU utilisable) | 24 Mo |

Pour une barre de 680 px de large, le rendu logiciel est largement assez rapide et n'occupe ni contexte GPU ni mémoire vidéo. `renderer = "gpu"` reste disponible (`appliqué au prochain démarrage`).

## Sobriété : mesures

Mesuré sous WSLg (Wayland et X11 via XWayland, rendu logiciel), build release. Vérifié aussi sur un vrai Windows avec l'exe d'une release : premier lancement, avertissement SmartScreen et installation, `Alt+Espace` sous les 50 ms, RAM fenêtre cachée sous les 40 Mo, `> mise à jour` d'une pré-version à la suivante.

| Mesure | Résultat | Objectif |
|---|---|---|
| Affichage de la fenêtre (raccourci → première image) | X11 : 2,6 à 4,4 ms (fenêtre gardée chaude) ; Wayland : 12 à 15 ms (fenêtre recréée) | < 50 ms |
| Premier affichage au lancement (démarrage du processus compris) | 17 à 20 ms | — |
| RAM fenêtre cachée, sans index | 24 Mo | < 40 Mo |
| RAM fenêtre cachée, coffre de mots de passe ouvert (X11, sans index) | 37 Mo (36 Mo avant de l'ouvrir) ; aucun réveil ni changement de contexte en 20 s | < 40 Mo |
| Taille ajoutée au programme par le coffre (Linux, release) | 1,5 Mo, dont les deux listes de mots (28,9 → 30,4 Mo) | — |
| Réveils en 30 s fenêtre cachée (compteur interne) | 0, index de fichiers et surveillance actifs | 0 |
| 200 fichiers écrits d'un coup dans un dossier surveillé | 2 réveils | une poignée |
| Changements de contexte en 30 s, tous threads confondus | 0 | 0 |
| Temps CPU consommé en 30 s fenêtre cachée | 0 | 0 |

Le compteur de réveils (`flair --stats`) compte chaque événement traité : fenêtre, clavier, souris, raccourci, menu, IPC. Interroger `--stats` ne compte pas comme un réveil.

**Mémoire rendue quand Flair est caché** : `resources.trim_memory_after` secondes après le masquage (5 par défaut, 0 = jamais), un seul réveil différé (annulé si Flair réapparaît avant) vide les caches temporaires (images des icônes envoyées au moteur de rendu, derniers résultats), puis :
- Windows : **mode efficacité** (EcoQoS, `SetProcessInformation` / `ProcessPowerThrottling`, si `resources.efficiency_mode`) et `EmptyWorkingSet` : les pages passent dans la liste d'attente du système, libres pour les autres programmes et relues depuis la RAM (pas le disque) au prochain affichage. Le mode efficacité est coupé dès que la fenêtre s'affiche ;
- Linux : `malloc_trim(0)` (glibc) rend au système la mémoire libérée.

L'index de fichiers est déjà hors du tas (fichier mappé) : le système reprend ses pages tout seul.

**Benchmarks** (`cargo bench -p flair-providers`, `criterion`) : mesurés sous WSL2, build release :

| Opération | Temps | Objectif |
|---|---|---|
| Calcul : `15% de 240`, `26/11/2026 + 45 jours`, `heure à Tokyo en Paris` | 6 à 18 µs | < 16 ms |
| Calcul avec unités ou fonctions : `5 km en miles`, `5h36 + 65min`, `sin(pi/6) + sqrt(2)` | 0,14 à 0,19 ms | < 16 ms |
| Saisie qui n'est pas un calcul (`firefox`) | 0,6 µs | — |
| Classement de 500 applications (`vsc`) | 6 µs | < 16 ms |
| Fichiers : recherche dans un index d'un million d'entrées (moitié de noms accentués) | 11 à 19 ms | < 50 ms |

**Vérifier soi-même** :
- Linux : `pidstat -w -t -p $(pgrep -x flair) 5` (aucun `cswch/s` quand Flair est caché), `powertop` (Flair absent de la liste des réveils), et `flair --stats` à une heure d'écart ;
- Windows : Process Explorer, propriétés de `flair.exe`, onglet *Threads* : la colonne « Context Switch Delta » doit rester à 0 fenêtre cachée ; onglet *Performance* : « Private Bytes ».

## Qualité

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

La CI (GitHub Actions, `.github/workflows/ci.yml`) lance `fmt`, `clippy`, `test`, la compilation des benchmarks, `flair lexicon check` et `cargo audit` sur `ubuntu-latest` et `windows-latest` ; `release.yml` publie une version signée à chaque push sur `main` dont les tests passent.

## Organisation

```
crates/
├── flair-core/       types, trait Provider, registre des réglages, config, thèmes, i18n,
│                     snippets, macros et leurs fichiers (sans UI)
├── flair-providers/  sources de résultats : applications, calculatrice, fichiers, web, système, snippets, macros
├── flair-vault/      coffre de mots de passe : fichier KeePass, session, générateur (sans UI)
├── flair-platform/   code propre à l'OS : chemins, raccourci global, icône de notification, IPC,
│                     démarrage auto, mémoire, écran sous la souris (seul crate avec `unsafe`)
└── flair-app/        binaire `flair` : interface Iced, logs, lancement
lexicon/              fichiers de langue de la calculatrice et leurs tests
assets/
├── fonts/            Inter et JetBrains Mono (OFL)
├── icons/            logo Flair (flair.svg, flair-tiny.svg)
└── ui-icons/         icônes Lucide (ISC)
```

- **Registre des réglages** (`flair-core/src/settings/registry.rs`) : chaque réglage est décrit une seule fois (type, bornes, noms, descriptions et alias FR/EN). Le fichier `config.toml` par défaut, la validation et la table ci-dessous en sont générés. Un test vérifie que chaque champ de la config a son entrée, et inversement.
- **Thèmes** (`flair-core/src/theme/`) : 3 couleurs → jetons, avec mélanges en Oklab, ajustements en OKLCH et contrastes WCAG 2 garantis. Un test de propriétés vérifie les minimums de contraste sur des milliers de thèmes aléatoires.
- **Traductions** : `flair-core/i18n/{fr,en}.ftl` (Fluent). Un test vérifie que les deux fichiers ont les mêmes messages.
- **Dimensions** : toutes dans `flair-app/src/design.rs` (grille de 4 px).

## Configuration

Fichier créé au premier lancement, avec des commentaires, dans la langue du système :

| | Windows | Linux |
|---|---|---|
| config | `%AppData%\Flair\config.toml` | `~/.config/flair/config.toml` |
| données, logs | `%LocalAppData%\Flair\` | `~/.local/share/flair/` |
| cache | `%LocalAppData%\Flair\cache\` | `~/.cache/flair/` |

Une erreur dans le fichier n'empêche jamais le démarrage. La valeur fautive est remplacée par sa valeur par défaut, et l'erreur s'affiche dans la fenêtre quand le champ est vide.

Logs : un fichier par jour dans `logs/` du dossier de données (7 conservés). Le niveau se règle avec `log_level` ou la variable `FLAIR_LOG` (prioritaire, syntaxe `tracing`, par exemple `FLAIR_LOG=debug`). Les bibliothèques restent au niveau `info` quoi qu'il demande : en dessous, elles écrivent les textes affichés.

Réglages (table générée depuis le registre, `UPDATE_README=1 cargo test -p flair-core --test readme` pour la mettre à jour) :

<!-- settings:start -->
| Clé | Défaut | Description |
|---|---|---|
| `hotkey` | `"Alt+Space"` | Raccourci qui affiche ou cache Flair |
| `ui_language` | `"system"` | Langue de l'interface et des résultats (system \| fr \| en) |
| `input_languages` | `["fr", "en"]` | Langues de saisie actives, dans l'ordre de préférence (> langue / > language) |
| `decimal_separator` | `"auto"` | Virgule ou point pour les nombres décimaux (auto \| , \| .) |
| `date_format` | `"auto"` | Ordre jour, mois, année des dates numériques (auto \| dmy \| mdy \| ymd) |
| `max_results` | `8` | Nombre maximal de résultats affichés (1 à 20) |
| `keep_last_query` | `false` | Garder la dernière recherche quand Flair réapparaît |
| `autostart` | `false` | Lancer Flair à l'ouverture de la session |
| `log_level` | `"info"` | Détail des journaux (FLAIR_LOG est prioritaire) (error \| warn \| info \| debug \| trace) |
| `calc.angle_unit` | `"deg"` | Unité par défaut des fonctions trigonométriques (deg \| rad) |
| `calc.significant_digits` | `10` | Chiffres significatifs affichés (1 à 100) |
| `calc.binary_prefixes` | `false` | Ko/Mo/Go en 1024 (comme l'Explorateur Windows) au lieu de 1000 |
| `calc.currency` | `true` | Conversions de devises (taux téléchargés et mis en cache) |
| `calc.history_size` | `50` | Nombre de calculs gardés dans l'historique (0 à 1000) |
| `theme.mode` | `"system"` | Suivre le système, ou forcer le thème clair ou sombre (system \| light \| dark) |
| `theme.light` | `"Flair clair"` | Thème utilisé en mode clair |
| `theme.dark` | `"Flair sombre"` | Thème utilisé en mode sombre |
| `theme.opacity` | `1.0` | Transparence du fond, si la plateforme le permet (0.85 à 1) |
| `theme.icons` | `"color"` | Icônes d'applications en couleur ou monochromes (color \| mono) |
| `theme.font` | `"inter"` | inter, system, ou le nom d'une police installée |
| `theme.tray_icon` | `"auto"` | Couleur de l'icône : suit la barre des tâches, ou couleur d'accent (auto \| accent) |
| `files.enabled` | `true` | Indexer et rechercher les fichiers |
| `files.roots` | `["~"]` | Dossiers racines de l'index de fichiers |
| `files.exclude` | `["node_modules", ".git", "target", ".cache", "__pycache__"]` | Noms de dossiers ou motifs ignorés par l'index |
| `files.include_hidden` | `false` | Indexer aussi les fichiers et dossiers cachés |
| `files.other_drives` | `false` | Windows : indexer aussi les autres disques (D:\, E:\…) |
| `resources.renderer` | `"auto"` | Rendu GPU, ou logiciel (cpu) sans mémoire vidéo (auto \| gpu \| cpu) |
| `resources.pause_on_battery` | `true` | Suspendre la surveillance et l'indexation sur batterie |
| `resources.trim_memory_after` | `5` | Secondes après le masquage avant de libérer la mémoire (0 = jamais) (0 à 3600) |
| `resources.efficiency_mode` | `true` | Windows : mode efficacité (EcoQoS) quand Flair est caché |
| `providers.apps` | `true` | Rechercher les applications installées |
| `providers.calculator` | `true` | Calculs et conversions |
| `providers.web` | `true` | Mots-clés de recherche web |
| `providers.system` | `true` | Verrouiller, éteindre, redémarrer… |
| `providers.snippets` | `true` | Rechercher dans les snippets |
| `providers.macros` | `true` | Rechercher dans les macros |
| `providers.vault` | `true` | Rechercher dans le coffre de mots de passe avec * |
| `snippets.primary_action` | `"paste"` | Ce que fait Entrée sur un snippet : coller ou copier (copier sous Wayland) (paste \| copy) |
| `snippets.restore_clipboard` | `true` | Remettre l'ancien texte du presse-papier après un collage |
| `snippets.paste_delay` | `50` | Millisecondes entre le retour du focus et Ctrl+V (0 à 1000) |
| `snippets.expansion` | `false` | Remplacer les mots-clés tapés dans les autres applications |
| `snippets.expansion_mode` | `"immediate"` | Dès le mot-clé tapé, ou après un délimiteur (gardé ou retiré) (immediate \| after_delimiter \| after_delimiter_discard) |
| `snippets.expand_within_words` | `false` | Déclencher aussi un mot-clé au milieu d'un mot |
| `snippets.excluded_apps` | `["keepassxc", "keepass", "1password", "bitwarden"]` | Pas d'expansion dans ces applications (processus ou WM_CLASS) |
| `macros.start_delay` | `50` | Millisecondes entre le retour du focus et le début du script (0 à 1000) |
| `macros.key_delay` | `20` | Millisecondes après chaque key() et entre deux répétitions (0 à 1000) |
| `macros.type_delay` | `5` | Millisecondes entre deux caractères de type_text() (0 à 200) |
| `macros.launch_timeout` | `10` | Secondes d'attente par défaut de launch() et open() (1 à 60) |
| `macros.launch_settle` | `300` | Millisecondes après l'arrivée de la fenêtre, avant la suite (0 à 5000) |
| `macros.stop_key` | `"Escape"` | Touche qui arrête la macro en cours (Escape, Pause, Ctrl+Escape…) |
| `macros.launch_blind_wait` | `2000` | Millisecondes d'attente de launch() quand Flair ne voit pas les fenêtres (Wayland sans l'extension) (0 à 60000) |
| `macros.restore_clipboard` | `true` | Remettre le texte du presse-papier après la macro |
| `vault.file` | `""` | Fichier KeePass (.kdbx) du coffre ; vide : le coffre du dossier de données |
| `vault.clipboard_clear` | `30` | Secondes avant d'effacer un mot de passe copié (10 à 300) |
| `vault.type_enter` | `false` | Ctrl+V appuie aussi sur Entrée après avoir écrit le mot de passe |
| `vault.lock_with_session` | `false` | Fermer le coffre quand la session se verrouille ou que l'ordinateur se met en veille |
| `vault.lock_after` | `0` | Minutes sans utilisation avant de fermer le coffre ; 0 : jamais (0 à 1440) |
| `vault.generator.mode` | `"characters"` | Dernier onglet du générateur : caractères ou mots (characters \| words) |
| `vault.generator.length` | `24` | Nombre de caractères d'un mot de passe généré (8 à 64) |
| `vault.generator.symbols` | `true` | Mettre des symboles dans un mot de passe généré |
| `vault.generator.uppercase` | `true` | Mettre des majuscules dans un mot de passe généré |
| `vault.generator.digits` | `true` | Mettre des chiffres dans un mot de passe généré |
| `vault.generator.avoid_ambiguous` | `true` | Ne jamais tirer 0 O o 1 l I, faciles à confondre |
| `vault.generator.words` | `6` | Nombre de mots d'une phrase générée (3 à 12) |
| `vault.generator.separator` | `"dash"` | Entre les mots d'une phrase générée : tiret, point, tiret bas ou espace (dash \| dot \| underscore \| space) |
| `vault.generator.capitalize` | `false` | Commencer chaque mot d'une phrase générée par une majuscule |
| `vault.generator.add_digit` | `false` | Ajouter un chiffre à un mot de la phrase, pour les sites qui l'exigent |
| `notifications.enabled` | `true` | Notifier les problèmes quand Flair est caché |
| `update.channel` | `"stable"` | beta : pré-versions, à chaque nouveauté ; stable : versions taguées (beta \| stable) |
| `update.auto_check` | `true` | Vérifier au plus une fois par jour, à l'ouverture de Flair |
| `web` | `g, ddg, wiki, yt` | Mots-clés et adresses des moteurs de recherche ({query} = la recherche) |
<!-- settings:end -->

## Limitations connues

- **Wayland par XWayland** : dans une session Wayland où XWayland est disponible (`DISPLAY` défini, le cas de GNOME, KDE…), la fenêtre de Flair est une fenêtre X11. Wayland ne laisse aucune application placer sa fenêtre et GNOME n'a pas de layer-shell : la fenêtre s'ouvrait là où le compositeur voulait. Par XWayland, elle est centrée, cachée au lieu d'être fermée, et redimensionnée comme sous X11 (essayé sur Ubuntu 24.04, GNOME 46 : centrée, transparente, focus au clavier). Le raccourci global suit toujours la vraie session (portail ou raccourci GNOME), car une capture de touche X11 ne marche sous XWayland que quand une fenêtre X11 a le focus. `FLAIR_NATIVE_WAYLAND=1` garde la fenêtre Wayland native ; les limites « Wayland » ci-dessous ne concernent plus que ce cas ou une session sans XWayland. Revers possible : avec une mise à l'échelle fractionnaire, une fenêtre XWayland peut être floue.
- **Position** : sous Windows, la fenêtre apparaît sur l'écran sous la souris. Sous Linux, elle reste sur l'écran principal (X11 et XWayland : à faire ; Wayland natif : impossible sans layer-shell).
- **layer-shell (Wayland)** : non fait. Iced 0.14 crée ses fenêtres avec winit, qui ne gère pas le protocole `wlr-layer-shell` ; il faudrait remplacer la boucle d'Iced par [`iced_layershell`](https://github.com/waycrate/exwlshelleventloop) sous Wayland, un autre runtime à maintenir en parallèle. Proposition : le faire quand Iced l'intégrera, ou comme une option expérimentale ensuite. En attendant, sous Wayland la fenêtre est une fenêtre normale (barre des tâches, position choisie par le compositeur).
- **Raccourci global sous Wayland** : par le portail XDG GlobalShortcuts quand le bureau le fournit (GNOME 48+, KDE Plasma 5.27+, Hyprland…) ; le bureau peut demander une confirmation et laisser choisir une autre touche. Sur GNOME 46 et 47 (Ubuntu 24.04), sans portail, Flair crée un raccourci personnalisé GNOME qui lance `flair --toggle` (essayé sur Ubuntu 24.04). Sans portail ailleurs (WSLg, anciens bureaux), Flair explique comment lier un raccourci du bureau à `flair --toggle`. Le portail lui-même n'a pas encore été essayé sur un vrai bureau.
- **Commandes `>`** : les valeurs des listes de choix (`dark`, `rad`…) s'écrivent telles quelles, sans traduction.
- **Progression de mise à jour** : affichée dans la fenêtre ; pas encore dans l'infobulle de l'icône de notification.
- **Icônes Linux** : seule l'icône vectorielle (`hicolor/scalable`) est installée, pas encore les PNG 16 à 256 px.
- **Wayland, masquage** : winit ne sait pas cacher une fenêtre sous Wayland. Flair la ferme et en ouvre une nouvelle à l'affichage suivant (12 à 15 ms mesurés). Sans portail XDG (WSLg), le premier affichage attend 100 ms un portail qui ne répond pas (`sctk_adwaita`, imposé par Iced).
- **Fenêtre Linux** : elle apparaît dans la barre des tâches sous Linux (Iced n'expose pas cet attribut ; voir layer-shell).
- **Wayland natif, transparence** : avec le rendu logiciel, softbuffer 0.4.8 crée ses images Wayland sans canal alpha (`Xrgb8888`) : la partie transparente de la fenêtre est noire. Ne concerne que la fenêtre Wayland native (`FLAIR_NATIVE_WAYLAND=1` ou session sans XWayland) ; par XWayland, la transparence marche.
- **Wayland, hauteur de la fenêtre** : winit applique un redimensionnement demandé par l'application sans envoyer d'événement `Resized`, et Iced ne refait alors pas sa mise en page. Sous Wayland, la fenêtre transparente garde donc sa hauteur maximale et seul le cadre visible change de taille. Sous Windows et X11, la fenêtre est redimensionnée normalement.
- **Ombre** : seulement celle du système (DWM sous Windows, avec les coins arrondis). Flair ne dessine pas d'ombre lui-même : le rendu logiciel d'Iced ne redessine que le contour d'un rectangle, pas son ombre, qui se repeignait sur elle-même jusqu'à devenir noire.
- **Curseur du champ** : Iced 0.14 dessine le curseur avec la couleur du texte. La spec le veut en couleur d'accent, ce qui demande un petit widget dédié (à faire).
- **Premier affichage après le démarrage** : les applications sont indexées en arrière-plan (environ 1 à 2 s sous Windows, icônes comprises). Une recherche tapée avant la fin ne les trouve pas encore ; une recherche déjà affichée ne se met pas à jour quand une icône arrive.
- **Nouvelles applications du Store** : les raccourcis sont surveillés, pas le dossier `shell:AppsFolder`. Une application du Store installée pendant que Flair tourne apparaît après « Réindexer » ou au prochain démarrage.
- **Calculatrice** : pas de cryptomonnaies (`1 btc en €`) ; les heures de la journée sont reconnues dans un calcul (`23h + 3h`), pas seules ; un `14h30` sans opération reste une durée. Les dates sans année (`25 décembre`, `noël`) prennent la prochaine occurrence, et la dernière avec « depuis ». Un mois seul (`Mars 2020`) n'est pas lu comme une date, sauf après « depuis », « jusqu'à » ou « quel jour ». `1 an en jours` donne l'année moyenne de fend (365,24 jours).
- **Icônes Linux** : les icônes XPM (anciennes applications) ne sont pas lues ; l'icône générique les remplace.
- **Fichiers** : pas encore de lecture de la MFT / du journal USN NTFS (indexation façon *Everything*) ; l'architecture le permet (un autre producteur pour le même index). Sous Linux, `other_drives` ne fait rien : les disques montés sont des dossiers de l'arbre, à ajouter dans `files.roots`. La recherche porte sur le nom, pas sur le chemin complet (`projets rapport` ne trouve pas `Projets/rapport.md`). Une icône de type qui arrive ne met pas à jour la liste déjà affichée.

## Développement

Tests d'intégration qui demandent un vrai serveur X (raccourci global simulé par XTEST) :

```bash
cargo test -p flair-platform --test x11_hotkey -- --ignored
# Collage et expansion des snippets de bout en bout (X11, hors Wayland)
env -u WAYLAND_DISPLAY cargo test -p flair-platform --test x11_paste -- --ignored
env -u WAYLAND_DISPLAY cargo test -p flair-platform --test x11_expansion -- --ignored
# Écrire un compte du coffre dans une fenêtre (X11, hors Wayland)
env -u WAYLAND_DISPLAY cargo test -p flair-app typed_on_x11 -- --ignored
# Fermer le coffre avec la session : logind simulé (demande `dbus-daemon`)
cargo test -p flair-platform --lib session -- --ignored
cargo run -p flair-platform --example x11_press -- alt space   # simule Alt+Espace
```

Portails Wayland, dans une vraie session GNOME (Ubuntu 24.04 ou 26.04 en machine virtuelle ; pas WSLg, qui n'a ni les portails ni GNOME Shell), depuis un terminal de la session :

```bash
# Session RemoteDesktop (GNOME demande la première fois), jeton gardé et privé,
# puis une seconde session sans question
cargo test -p flair-platform --test wayland_portal -- --ignored --nocapture --test-threads 1
```

Le jeton de ces tests est dans `/tmp/flair-portal-test` (vidé au redémarrage) : effacer ce dossier pour revoir la question. Lancés par SSH, les tests ont besoin des variables de la session (`XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY`, `DISPLAY`, `DBUS_SESSION_BUS_ADDRESS`, et `XAUTHORITY=/run/user/<uid>/.mutter-Xwaylandauth.*` pour lire la disposition). `text_is_typed_by_keysyms` tape une ligne dans la fenêtre active 3 s après son départ (cliquer dans un éditeur de texte).

Options cachées utiles pour vérifier l'interface sans clavier :

```bash
flair --show --dev-query "vsc" --dev-screenshot capture.png
flair --show --dev-editor "Adresse pro+icons" --dev-screenshot editeur.png
flair --show --dev-editor "vault:edit+eye" --dev-screenshot compte.png
```

Elles tapent la requête (ou ouvrent l'éditeur de snippets : `new`, ou le nom d'un snippet à modifier, puis `+icons` pour la grille d'icônes, `+select` pour sélectionner le texte, `+tags:per` pour taper dans le champ des tags, `+type:{da` pour taper à la fin du texte, `+picker` pour le sélecteur de placeholders ou `+guide` pour le guide ; ou `use:Relance client` pour l'écran des arguments d'un snippet, puis `+arg:Durand` et `+tab` ; ou `vault:` suivi de `unlock`, `create`, `change`, `generator`, `words`, `new`, `edit` ou `list` pour les écrans du coffre, sur un coffre fictif, puis `+eye`, `+copy`, `+tab`, `+down`, `+right`), enregistrent une capture PNG de la fenêtre, puis quittent (les captures du haut de cette page sont faites ainsi).

Conflits entre fichiers de langue (même forme, sens différents) : la commande les liste avec un exemple de saisie, et échoue s'il en reste un non résolu. La CI la lance.

```bash
flair lexicon check                 # toutes les combinaisons de langues
flair lexicon check --langs fr,en   # une seule (fichiers de l'utilisateur compris)
```

## Licence

Flair est distribué sous la licence MIT ou la licence Apache 2.0, au choix ([`LICENSE-MIT`](../LICENSE-MIT), [`LICENSE-APACHE`](../LICENSE-APACHE)). Sauf mention contraire, une contribution proposée à Flair est publiée sous ces deux mêmes licences.

## Licences des ressources

- Inter, JetBrains Mono : SIL Open Font License 1.1 (`assets/fonts/*-LICENSE.txt`).
- Icônes Lucide : ISC (`assets/ui-icons/LICENSE.txt`).
- Listes de mots des phrases générées : voir `crates/flair-vault/src/words/LICENSE.txt`.
