# OFA — One For All : cahier des charges

29 novembre 2026 · Chris (SKStudio)

> Copie de travail. Source : https://claude.ai/artifact/XHnzgzNdAaQoPvdbD94svY — en cas d'écart, mettre les deux à jour.

## Nom de l'app et contexte

**OFA — One For All** est le lanceur de la boîte à outils SKStudio : une icône de barre des menus qui retrouve chaque outil installé (NFM, NFP et les suivants), montre son état et ouvre ses Réglages.

- **Nom complet :** One For All. **Sigle :** OFA (bundle, exécutable, dépôt).
- **Identité :** bundle `com.skstudio.ofa`, schéma d'URL `ofa://`, dossier `apps/ofa`, icône selon la charte orange commune.
- **But premier :** atteindre les Réglages de chaque app depuis un seul endroit.
- **Choix de l'utilisateur :** pour chaque outil, une icône séparée dans la barre des menus, ou regroupée dans OFA.
- **Raccourcis :** chaque outil garde ses raccourcis globaux, et OFA veille à ce qu'ils ne se marchent jamais dessus.

Chaque outil reste une app indépendante, utilisable sans OFA. OFA ne fait qu'ajouter un point d'accès commun, comme prévu dans le contrat « Intégration future au lanceur » des specs de NFM et NFP.

## Périmètre fonctionnel

Le MVP couvre quatre besoins : voir et piloter les outils, atteindre leurs Réglages, choisir où vivent leurs icônes, et garder des raccourcis sans conflit.

**MVP — obligatoire**

1. **Voir les outils :** chaque outil du catalogue, avec son état : en marche, arrêté, ou non installé.
2. **Piloter :** lancer, quitter, ouvrir ses Réglages, et déclencher ses actions rapides (ex. « Mettre NFP en pause », « Rejoindre la prochaine réunion »), via le schéma d'URL de l'outil.
3. **Icônes séparées ou regroupées :** pour chaque outil, « Icône séparée » ou « Dans OFA ». Par défaut, chaque outil garde son icône séparée (comportement actuel).
4. **Raccourcis sans conflit :** OFA liste les raccourcis globaux de tous les outils, signale les doublons, et permet de les modifier depuis un seul tableau. Un outil refuse un raccourci déjà pris par un autre outil, même arrêté.
5. **Réglages communs :** apparence (Système, Clair, Sombre) et couleur d'accentuation pour toutes les apps d'un coup, et ouverture des outils choisis à l'ouverture de session.
6. **Catalogue :** les outils pas encore installés apparaissent aussi, avec leur résumé et un lien vers leur code source sur GitHub et la commande pour les compiler.

**v1.1 — plus tard**

- Palette au clavier : un raccourci ouvre une recherche des actions de tous les outils.
- ~~Mise à jour des outils depuis GitHub (compilation guidée).~~ Avancée en J6 à J8 : voir « Fenêtre One For All ».
- Sauvegarde et restauration des réglages de toutes les apps.

**Hors périmètre**

- Remplacer les Réglages des apps : OFA ouvre la fenêtre Réglages de l'outil, il ne la recopie pas.
- Piloter des apps qui ne sont pas de la boîte à outils SKStudio.
- Téléchargement d'apps déjà compilées (pas de distribution binaire pour l'instant) : OFA installe et met à jour en **compilant le code source** sur le Mac (J7).

## Exigences UX/UI natives macOS

OFA tient dans un menu : un clic sur son icône montre tous les outils, et chaque outil déplie ses actions.

**Menu de la barre des menus**

- En-tête : **One For All**, version en gris.
- Une ligne par outil installé : icône de l'app, nom complet, pastille d'état (verte en marche, grise arrêté). Son sous-menu :
  - Réglages… (lance l'outil s'il est arrêté, puis ouvre sa fenêtre Réglages) ;
  - ses actions rapides, lues dans son Info.plist ;
  - Lancer ou Quitter ;
  - case « Icône séparée dans la barre des menus ».
- Section « À découvrir » : les outils du catalogue non installés, grisés ; un clic ouvre l'onglet Catalogue.
- En bas : Réglages d'OFA… (⌘,), Quitter One For All (⌘Q).
- Un outil regroupé dans OFA n'a plus d'icône à lui : son état (ex. NFP en pause, « dans 12 min » de NFM) apparaît sur sa ligne dans le menu d'OFA.

**Fenêtre Réglages d'OFA** (même fenêtre à onglets que NFM et NFP, fournie par `toolbox-kit`)

| Onglet | Contenu |
| --- | --- |
| Général | Ouvrir OFA à l'ouverture de session ; outils à lancer avec OFA ; apparence et accentuation communes |
| Outils | Un tableau des outils installés : état, icône séparée ou dans OFA, bouton Réglages… |
| Raccourcis | Tous les raccourcis globaux de tous les outils, les conflits en rouge, modifiables sur place |
| Mises à jour | Dossier source, vérification GitHub et sa fréquence, pastille, fin de compilation (J8) |
| Catalogue | Tous les outils SKStudio : résumé, état, lien GitHub, commande `make install APP=…` à copier |

- Signature commune en bas de chaque onglet : « OFA · Version x · Aucune donnée n'est collectée. »
- Accessibilité et langue : mode sombre, couleur d'accent, VoiceOver sur chaque ligne d'outil, interface en français.

## Fenêtre One For All (J6 à J8, demandée le 1er décembre 2026)

En plus du menu, OFA s'ouvre dans une fenêtre qui montre **tous les outils de la boîte**, installés ou non, et dit quand l'un d'eux a une mise à jour. Modèle d'usage : un lanceur de suite d'apps (une carte par app, état, mise à jour, installer ou ouvrir), dessiné en AppKit natif avec la charte orange de SKStudio, pas en copie d'un lanceur existant.

**Ouverture**

- Menu d'OFA : « Ouvrir One For All… » en premier élément ; URL `ofa://window` ; rouvrir l'app depuis le Finder ou le Launchpad ouvre aussi la fenêtre.
- Tant que la fenêtre est ouverte, OFA devient une app ordinaire (icône dans le Dock, barre des menus) ; fermée, il redevient une app de barre des menus (même mécanisme que l'éditeur de NFF).
- Fenêtre standard redimensionnable, taille et position mémorisées.

**Barre d'outils** (NSToolbar unifiée, personnalisable)

- Champ de recherche (nom, sigle, résumé) ; tri : Nom (A-Z), État, Mise à jour récente ; affichage **Grille** ou **Liste** (mémorisés).
- **Tout mettre à jour (n)**, en action principale, visible seulement s'il y a des mises à jour ; bouton **Vérifier** (↻) avec la date de la dernière vérification en info-bulle. Un clic a toujours une réponse à l'écran : le nombre de mises à jour et ce qui a été vérifié (dépôt local, GitHub). Un outil installé sans `ToolboxSourceCommit` est signalé en haut de la fenêtre : seul son numéro de version est comparé.
- Bandeau en haut de la fenêtre quand **OFA lui-même** a une mise à jour : « One For All x.y est disponible » + « Mettre à jour ».

**Sections et cartes**

- Trois sections : **Mises à jour** (s'il y en a), **Installés**, **À découvrir** (non installés ; masquable, réglage `showUndiscovered`). Un outil ni installé ni présent dans le dépôt source (pas encore publié) n'est proposé nulle part : ni dans la fenêtre, ni dans le menu, ni au catalogue des Réglages.
- Une carte par outil, dans une grille qui s'adapte à la largeur de la fenêtre (cartes d'une rangée à la même hauteur) :
    - en-tête : version installée, ou `0.1.0 → 0.2.0` dans la couleur d'accentuation quand une mise à jour existe ; lien **GitHub ↗** ;
    - icône de l'app (celle du bundle installé, sinon le `.icns` du dépôt), sigle, nom complet, résumé (`ToolboxSummary`) ;
    - pastille d'état : **En marche**, **Arrêté**, **Mise à jour disponible**, **Non installé**, **Compilation…**, **Échec** ;
    - ce que contient la mise à jour : nouvelle version, ou « 3 changements depuis votre version » quand le numéro n'a pas bougé (voir Détection) ;
    - action principale : **Ouvrir** (installé), **Mettre à jour**, **Installer** ; à côté **Réglages…** et un menu **…** (Lancer / Quitter, Afficher dans le Finder, Voir sur GitHub, Journal de compilation, Icône séparée dans la barre des menus) ;
    - pendant une compilation : étape en clair (Compilation, Signature, Installation), barre de progression, **Annuler** ; les suivantes attendent leur tour : « En attente d'une autre compilation… ».
- Vue Liste : les mêmes informations sur une ligne par outil, pour qui préfère dense.
- Menu **Présentation** pendant que la fenêtre est ouverte : Grille ⌘1, Liste ⌘2, les trois tris, Rechercher ⌘F, Vérifier les mises à jour ⌘R, Tout mettre à jour ⇧⌘U.
- « Installer », « Mettre à jour » et « Tout mettre à jour » compilent depuis le J7 ; le menu « … » garde « Copier la commande d'installation » pour qui préfère le Terminal, et « Journal de compilation ».
- VoiceOver lit chaque carte comme un tout : « NFP, Never Forget a Paste, en marche, mise à jour 0.1.0 vers 0.2.0 disponible ».

**Origine des outils** (réglage `installFrom`)

- **GitHub, apps prêtes à l'emploi** (défaut) : chaque outil a sa version et son DMG ; OFA télécharge celui qu'on installe, et lui seul. Ni Xcode, ni Rust, ni dossier source.
- **Le code source, compilé sur ce Mac** (développeurs) : OFA compile à partir du dossier source, comme aux J7 et J8.

OFA reste un lanceur facultatif : chaque outil se met aussi à jour seul (`toolbox_kit::updates`). OFA n'ira pas sur l'App Store, où une app ne peut pas en installer d'autres.

**Détection des mises à jour**

1. **GitHub** : OFA lit les tags publiés (`<app>-vX.Y.Z`) de [github.com/skidtek/NFTB](https://github.com/skidtek/NFTB), sans identifiants, au clic sur ↻, ou selon `checkInterval` si `checkGitHub` est coché (**décoché par défaut**). La version publiée d'un outil est comparée à celle installée. Un outil jamais publié n'est pas proposé.
2. **Dossier source** (origine « code source » seulement, réglage `sourceFolder`) : `version` de `apps/<app>/<app>/Cargo.toml` contre `CFBundleShortVersionString`, puis le nombre de commits de **cette app** depuis `ToolboxSourceCommit`. Le code partagé (`crates/toolbox-kit`) ne compte pas : il annonçait une mise à jour de toutes les apps à chaque correction de l'une d'elles. Si le dossier est un clone de NFTB, une version publiée plus récente passe par `git pull --ff-only` ; sinon la carte propose « Voir sur GitHub ».

**Télécharger** : étapes Téléchargement (en %), Vérification (signature « SKStudio Dev », identifiant, numéro de version), Installation. L'app est préparée à côté de l'ancienne, puis échangée ; en cas d'échec l'ancienne reste en place. L'outil est prié de quitter comme avec ⌘Q, pour garder ce qui est en cours ; s'il n'a pas quitté au bout de 10 s, rien n'est installé. OFA ouvert depuis son DMG installe dans `/Applications`. **Annuler** est possible jusqu'à l'installation. Même code que la mise à jour de chaque outil (`toolbox_kit::download`).

La comparaison des versions (semver), le comptage et le tri sont du Rust pur dans `ofa-core`, testés.

**Compiler** (origine « code source »)

- OFA lance `make place APP=<app>` dans le dossier source (construit, signe, arrête l'outil et remplace l'app sans la lancer, avec `INSTALL_DIR` : voir « Dossier d'installation » ; `PATH` complété de `~/.cargo/bin` et Homebrew), **une compilation à la fois** (file d'attente). La sortie est lue dans un fil à part ; l'étape (Compilation, Signature, Installation) et la barre avancent avec elle.
- **Dossier d'installation.** La même règle vaut pour OFA et pour `make install` au Terminal (`scripts/install.sh`), pour toutes les apps :
    1. `INSTALL_DIR` donné à `make install` : ce dossier, retenu pour la suite (réglage partagé `installDir`) ;
    2. outil déjà installé : mis à jour **là où il se trouve**, jamais de deuxième copie. On cherche dans le dossier choisi, puis la copie en marche, le dossier d'OFA, `/Applications`, `~/Applications`, et enfin partout où macOS connaît l'app ; les copies de compilation, la corbeille et les sauvegardes ne comptent pas ;
    3. outil nouveau : le dossier choisi, sinon celui d'OFA, sinon `/Applications`.
  Un dossier où l'on ne peut pas écrire est refusé avant de compiler ; une copie non remplaçable (posée par un administrateur) laisse la place au dossier choisi. Changer le dossier ne déplace pas les outils déjà installés.
- **Annuler** arrête make, cargo et rustc d'un coup (groupe de processus) ; impossible pendant l'Installation, qui ne doit pas s'interrompre. Quitter OFA annule aussi la compilation en cours.
- Un outil en marche est quitté puis relancé après l'installation ; un outil arrêté reste arrêté ; un outil installé pour la première fois est lancé.
- Journal complet dans `~/Library/Logs/com.skstudio.ofa/<app>.log` ; en cas d'échec, la carte dit l'étape et la dernière ligne d'erreur, avec « Voir le journal ».
- Prérequis manquant (dossier source introuvable, `cargo` ou Xcode absents) : la carte le dit et dit l'action utile (choisir le dossier dans Réglages → Mises à jour, `xcode-select --install`, rustup.rs), au lieu d'un bouton qui échoue.
- **Seulement main.** La détection compare l'app installée à la branche `main` du dossier source, même quand une autre branche est extraite. Et OFA ne compile que `main` : sur une autre branche (jalon en cours), la carte dit « le dossier source est sur la branche « … ». OFA n'installe que main : repassez-le sur main (git switch main) », au lieu d'installer une version inachevée qui retirerait ce que main a livré.
- **OFA se met à jour lui-même** : `make bundle APP=ofa`, puis un petit script détaché attend la fin de ce processus (30 s au plus), prépare la nouvelle app à côté, échange et relance OFA, fenêtre One For All rouverte (`ofa://window`, gardée de côté si elle arrive avant la fin du lancement) ; les autres copies d'OFA sont fermées. Une copie de compilation (`target/…`) n'est jamais considérée comme l'app installée. « Tout mettre à jour » le place en dernier.
- Fin de compilation : un message à l'écran et, si OFA n'est pas au premier plan, l'icône du Dock rebondit (réglage `notifyBuildDone`). Une vraie notification système demanderait une autorisation et le framework UserNotifications : reportée.

**Menu de la barre des menus**

- « Ouvrir One For All… » en tête ; quand des mises à jour existent : « 2 mises à jour disponibles » (ouvre la fenêtre) et une pastille sur l'icône d'OFA (réglage `updateBadge`, vrai par défaut).

**Réglages ajoutés** (nouvel onglet **Mises à jour**)

| Clé | Valeurs | Défaut |
| --- | --- | --- |
| `installFrom` | GitHub (apps prêtes à l'emploi), code source | GitHub |
| `sourceFolder` | dossier du dépôt | `~/Developer/Toolbox` |
| `installDir` (domaine partagé `com.skstudio.toolbox`) | dossier des nouveaux outils | celui d'OFA |
| `checkGitHub` | vérifier aussi les versions publiées sur GitHub | faux |
| `checkInterval` | à l'ouverture, chaque jour, chaque semaine | chaque jour |
| `updateBadge` | pastille sur l'icône d'OFA quand une mise à jour existe | vrai |
| `notifyBuildDone` | notification à la fin d'une compilation | vrai |
| `windowLayout` | grille, liste | grille |
| `windowSort` | nom, état, mise à jour récente | nom |

## Contrat boîte à outils v2

OFA et les outils ne partagent aucun code à l'exécution : ils se parlent par trois canaux natifs, tous locaux — l'Info.plist de chaque app, un domaine de réglages partagé, et les schémas d'URL.

| Canal | Qui écrit | Qui lit | Contenu |
| --- | --- | --- | --- |
| Info.plist de l'outil | l'outil (à la compilation) | OFA | `ToolboxModule`, `ToolboxDisplayName`, `ToolboxFullName`, `ToolboxSummary`, `ToolboxActions` (liste de { titre, URL, groupe facultatif } ; les actions d'un même groupe forment un sous-menu) |
| Domaine partagé `com.skstudio.toolbox` | OFA et les outils | tous | apparence et accent communs, icône séparée ou non par outil, registre des raccourcis |
| Notification distribuée `com.skstudio.toolbox.changed` | celui qui modifie le domaine | tous | « relisez le domaine », sans contenu |
| Schéma d'URL de l'outil | OFA | l'outil | `settings`, ses actions, `menu-icon` |

**Ce que chaque outil doit faire** (code commun dans `toolbox-kit`, un module `toolbox` dédié)

- Lire au lancement, puis à chaque notification, la clé `menuBarIcons.<bundle id>` du domaine partagé : faux = masquer son icône, sans quitter.
- Publier ses raccourcis globaux dans le registre partagé, et le consulter avant d'en accepter un nouveau (voir Raccourcis sans conflit).
- Suivre l'apparence et l'accent communs quand ils sont définis.
- Publier son état court pour le menu d'OFA (ex. « En pause jusqu'à 14:30 ») dans `status.<bundle id>`.
- Rouvert alors qu'il tourne et que son icône est masquée : ouvrir ses Réglages (déjà le cas dans NFM et NFP).

**Changements dans NFM et NFP** (un commit par app, après le commit `toolbox-kit`)

- Ajouter `ToolboxFullName` et `ToolboxActions` à l'Info.plist : NFM → « Rejoindre la prochaine réunion », « Tester l'alerte » ; NFP → « Ouvrir l'historique », « Mettre en pause » (sous-menu : 5 min, 15 min, 30 min, 1 h, jusqu'à reprise), « Reprendre ».
- Brancher le module `toolbox` : icône pilotée par OFA, registre des raccourcis, état court.
- NFM gagne un raccourci global facultatif, « Rejoindre la prochaine réunion » (aucun par défaut, réglage `joinNextShortcut`), inscrit au registre comme celui de NFP.
- Le réglage local « Afficher l'icône » de NFM (`showMenuBarIcon`) devient le même interrupteur que celui d'OFA : changer l'un change l'autre.

## Raccourcis sans conflit

Un registre partagé garantit qu'aucun raccourci global n'est utilisé par deux outils, même si l'un d'eux est arrêté.

**Pourquoi un registre :** macOS refuse un raccourci déjà enregistré par une app *en marche*, mais pas celui d'un outil arrêté. Sans registre, un nouvel outil pourrait prendre ⌘⇧V pendant que NFP est fermé, et le conflit n'apparaîtrait qu'au lancement suivant.

**Registre** (clé `shortcuts` du domaine partagé) : pour chaque raccourci, l'outil, un identifiant stable (ex. `nfp.open`), un libellé (« Ouvrir l'historique ») et la combinaison.

**Règles**

1. Au lancement, chaque outil publie ses raccourcis dans le registre.
2. Avant d'accepter un nouveau raccourci (enregistreur des Réglages), l'outil consulte le registre : si un autre outil l'a, il refuse et le dit (« ⌘⇧V est déjà utilisé par NFP — Ouvrir l'historique »), comme il le fait déjà pour les apps tierces.
3. Le raccourci par défaut d'un outil déjà pris par un autre : l'outil démarre sans raccourci et OFA signale le conflit, plutôt que d'en voler un.
4. Dans l'onglet Raccourcis d'OFA, un tableau liste tous les raccourcis ; un conflit (registre ou app tierce) est en rouge. Modifier un raccourci là l'écrit dans le registre et prévient l'outil, qui le réenregistre aussitôt.
5. Un outil désinstallé : ses entrées disparaissent du registre au prochain lancement d'OFA.

La détection des conflits est du Rust pur (module `shortcut_registry` de `toolbox-kit`, partagé par OFA et les outils), testée : deux outils, même combinaison, un seul gagne ; une combinaison libérée redevient disponible.

## Réglages, données et confidentialité

OFA ne stocke que des réglages, et rien ne quitte le Mac.

**Réglages d'OFA** (`NSUserDefaults`, domaine `com.skstudio.ofa`)

| Clé | Valeurs | Défaut |
| --- | --- | --- |
| `launchAtLogin` | booléen (via `SMAppService`) | faux |
| `launchWithOFA` | liste d'identifiants d'outils à lancer au démarrage d'OFA | vide |
| `showUndiscovered` | montrer les outils non installés dans le menu | vrai |
| `showStatusInMenuBar` | afficher l'état court des outils regroupés à côté de l'icône d'OFA | vrai |

**Domaine partagé** `com.skstudio.toolbox` (lu et écrit par toutes les apps)

| Clé | Valeurs | Défaut |
| --- | --- | --- |
| `appearance` | Système, Clair, Sombre | absent (chaque app garde le sien) |
| `accentColor` | Système ou une couleur | absent |
| `menuBarIcons.<bundle id>` | icône séparée : vrai / faux | vrai |
| `shortcuts` | registre des raccourcis globaux | rempli par les outils |
| `status.<bundle id>` | état court affiché dans le menu d'OFA | absent |

**Ouverture à l'ouverture de session :** macOS ne laisse une app inscrire que *son propre* lancement automatique. Chaque outil garde donc son réglage, et OFA propose en plus de lancer les outils choisis quand il démarre lui-même.

**Confidentialité**

- Aucune télémétrie. Le catalogue est compilé dans OFA ; le lien GitHub s'ouvre dans le navigateur seulement quand l'utilisateur clique.
- Accès réseau : télécharger un outil et vérifier les versions publiées sur GitHub, à la demande ou selon `checkGitHub` (décoché par défaut), sans donnée personnelle ; et `git pull` quand l'utilisateur lance une mise à jour venue de GitHub.
- Aucune permission demandée : ni Accessibilité, ni enregistrement d'écran, ni agenda.
- Les logs ne contiennent que des identifiants d'apps et des actions.

## Architecture et packaging

OFA suit la structure de NFM et NFP : un cœur en Rust pur, une couche AppKit, un binaire.

(Schéma dans la version en ligne : OFA, le domaine partagé `com.skstudio.toolbox` et les outils, reliés par trois canaux — URL vers les outils, domaine partagé dans les deux sens, Info.plist lu par OFA.)

OFA lit l'Info.plist des outils, partage leurs réglages communs par le domaine `com.skstudio.toolbox`, et les pilote par leurs URL ; aucun ne dépend du code de l'autre.

- **`apps/ofa/ofa-core`** (Rust pur, compile sur Linux) : catalogue des outils, registre et détection des conflits de raccourcis, lecture des actions, état d'un outil.
- **`apps/ofa/ofa-macos`** : menu, fenêtre Réglages, détection des apps (`NSWorkspace.URLForApplicationWithBundleIdentifier`, `NSRunningApplication`), lancement et arrêt, observation du domaine partagé.
- **`apps/ofa/ofa`** : binaire, `Info.plist` (`LSUIElement`, `com.skstudio.ofa`, schéma `ofa://`), icône `.icns` de la charte orange.
- **`crates/toolbox-kit`** gagne le module `toolbox` (domaine partagé, notification, registre des raccourcis, icône pilotée) utilisé par OFA et par chaque outil.
- **Packaging** identique aux autres apps : `make install APP=ofa`, signature « SKStudio Dev », Apple silicon uniquement, pas de notarisation.

## Jalons et critères d'acceptation

Livraison en cinq jalons, chacun utilisable, validé sur le Mac et fusionné avant le suivant. Les changements dans NFM et NFP arrivent dans leurs propres commits.

| Jalon | Livrable | Critère d'acceptation |
| --- | --- | --- |
| J1 — Squelette | App barre des menus signée, catalogue, détection des outils | Le menu liste NFM et NFP avec leur état réel ; un outil quitté passe en gris en moins de 2 s |
| J2 — Pilotage | Réglages…, Lancer / Quitter, actions rapides (`ToolboxActions` dans NFM et NFP) | Depuis OFA : ouvrir les Réglages de NFP alors qu'il est arrêté ; mettre NFP en pause ; NFM rejoint la prochaine réunion |
| J3 — Icônes | Module `toolbox` dans `toolbox-kit`, icône séparée ou dans OFA, état court | Décocher « Icône séparée » pour NFP la retire en direct ; sa pause s'affiche alors dans le menu d'OFA ; le choix survit à un redémarrage |
| J4 — Raccourcis | Registre partagé, refus des doublons, onglet Raccourcis | Donner à NFM le raccourci de NFP est refusé avec le nom de l'outil, même NFP arrêté ; le conflit apparaît en rouge dans OFA |
| J5 — Finition | Réglages communs (apparence ; l'accentuation est reportée), outils lancés avec OFA, onglets Général, Outils et Catalogue | Après redémarrage du Mac, OFA lance les outils choisis ; changer l'apparence dans OFA change NFM et NFP en direct |
| J6 — Fenêtre | Fenêtre One For All : cartes Grille / Liste, recherche, tri, sections, état en direct, détection par le dépôt local (version et commits), pastille et entrée de menu | Changer la version de NFP dans le dépôt : sa carte passe en « Mise à jour disponible 0.1.0 → 0.2.0 » et le menu affiche « 1 mise à jour » ; un commit sur NFF seul : « 1 changement » sur NFF seulement |
| J7 — Installer | Compilation par OFA, file d'attente, progression, annulation, journal, relance des outils, mise à jour d'OFA lui-même | « Tout mettre à jour » avec deux outils : l'un compile, l'autre attend ; à la fin les deux tournent en nouvelle version ; une erreur de compilation s'affiche sur la carte avec son journal |
| J8 — GitHub | Option `checkGitHub`, tags publiés, `git pull --ff-only` avant compilation, onglet Mises à jour | Option coupée : aucune requête réseau (vérifié) ; activée : un tag plus récent sur GitHub est signalé puis installé |

**Scénarios à tester à la main avant de clore le J5**

- [ ] Quitter OFA : NFM et NFP continuent de tourner ; leurs icônes masquées restent joignables en rouvrant l'app.
- [ ] Désinstaller NFP : il passe dans « À découvrir » et ses raccourcis libèrent le registre.
- [ ] Toutes les icônes regroupées : la barre des menus n'affiche plus que celle d'OFA.
- [ ] Mode sombre, couleur d'accent et VoiceOver sur les lignes du menu.

## Décisions

Les quatre questions ouvertes sont tranchées (29 novembre 2026).

| Question | Décision |
| --- | --- |
| Catalogue | Il ne contient que les outils qui existent (NFM, NFP) ; chaque nouvel outil y est ajouté quand sa spec est prête. |
| Icône de barre des menus | Le pictogramme de l'app (grille de 3 × 3 carrés dans un carré, celui du milieu plein), dessiné en mode template pour garder les couleurs de la barre des menus, net sur écran 1× (révisé le 1er décembre 2026 ; avant : symbole `wrench.and.screwdriver`). L'icône de l'app (Finder, Dock) suit la charte orange. |
| Rappel à côté de l'icône | Oui : quand des outils sont regroupés, leur état court le plus urgent (ex. « dans 12 min » de NFM) s'affiche à côté de l'icône d'OFA. Réglage `showStatusInMenuBar`, vrai par défaut. |
| Code source | Le catalogue renvoie vers [github.com/skidtek/NFTB](https://github.com/skidtek/NFTB) (renommé le 1er décembre 2026). |
| Mises à jour (1er décembre 2026) | Deux sources : le dépôt local (toujours) et GitHub (sur option, désactivée par défaut). OFA installe et met à jour en compilant lui-même, une app à la fois. Le code est publié sur github.com/skidtek/NFTB (NFTB — Never Forget Toolbox, MIT). |
