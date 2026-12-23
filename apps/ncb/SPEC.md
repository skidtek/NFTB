# NCB — Never a Crowded Bar : cahier des charges

## Nom de l'app

Nom retenu : **NCB — Never a Crowded Bar**. Il suit la construction de NWF (« Never … a … »), garde trois lettres qui commencent par N, et dit exactement la promesse : une barre des menus jamais encombrée. Aucun gestionnaire de barre des menus ne porte ce nom ni ce sigle à ce jour (recherche du 1er décembre 2026).

| Candidat | Verdict | Raison |
| --- | --- | --- |
| Bartender (garder le nom) | Écarté | Nom de l'app d'origine, payante |
| NMB — Never a Messy Bar | Alternative | Même idée, mais « messy » est moins juste que « crowded » pour une barre trop pleine |
| NFB — Never a Full Bar | Écarté | Plus faible, et sigle déjà associé à une grande fédération américaine |
| **NCB — Never a Crowded Bar** | **Retenu** | Clair, dans l'esprit de la série, aucun conflit côté apps |

La boîte à outils devient : NFM (réunions), NFP (presse-papiers), NFF (captures), NWF (conversion), NCB (barre des menus), puis le lanceur.

Identité technique : bundle `com.skstudio.ncb`, dossier `apps/ncb`, schéma d'URL `ncb://`.

## Contexte et objectif

NCB remplace Bartender : garder une barre des menus lisible, avec les icônes utiles visibles et les autres rangées mais accessibles en un geste. L'app vise macOS 26, où Bartender 6 a connu [des lenteurs et des problèmes pendant des mois](https://heise.de/-11167978).

- **Utilisateur :** une seule personne, sur un MacBook Pro M4 Pro (Apple silicon, avec encoche), macOS 26.
- **Forme :** native, discrète ; NCB ne doit jamais ralentir la barre des menus ni le curseur.
- **Technique :** Rust, frameworks Apple via `objc2`, crate partagé `toolbox-kit`. Mêmes règles que NFM, NFP, NFF et NWF.
- **Références open source :** [Thaw](https://github.com/stonerl/thaw), successeur d'Ice pour macOS 26, et [IceMelt](https://github.com/pnikolaidis/icemelt). Elles servent à comprendre les techniques ; leur code, sous licence GPL, n'est jamais copié dans NCB.
- **Non-objectifs :** pas de widgets dans la barre (météo, CPU…), pas de compte, pas de télémétrie.

## Ce que macOS 26 fait déjà, et ce qui reste à faire

macOS 26 couvre désormais le masquage simple ; NCB ne doit pas le refaire, mais apporter ce qui manque : des icônes cachées mais toujours accessibles.

| Besoin | macOS 26 seul | NCB |
| --- | --- | --- |
| Retirer une icône de la barre | Oui : Réglages Système → Barre des menus → « Autoriser dans la barre des menus » | Non refait : NCB renvoie vers ce réglage |
| Réorganiser les icônes | Oui, à la main par ⌘-glisser | Par glisser-déposer dans ses Réglages, sans risque de lâcher une icône hors de la barre |
| Cacher une icône tout en la gardant accessible | En partie : quand la barre déborde, macOS range les icônes de gauche derrière son chevron « Masquer les éléments de la barre des menus », sans choix possible | Oui : zone « Masquée » choisie icône par icône, dépliée d'un clic, d'un survol ou d'un raccourci. Le chevron natif est conservé : NCB cohabite avec lui et ne le remplace pas |
| Icônes perdues derrière l'encoche | Non géré | Oui : barre secondaire sous l'encoche qui affiche les icônes cachées |
| Afficher une icône seulement quand elle change | Non | Oui (v1.1) : déclencheurs |

[Sources : Réglage « Autoriser dans la barre des menus » de macOS 26](https://tech.yahoo.com/computing/articles/five-coolest-macos-26-features-143000481.html)

**Contrainte technique de macOS 26 :** les icônes de la barre des menus y sont attribuées en bloc au Centre de contrôle, ce qui a cassé Ice. Les outils à jour identifient donc chaque icône par l'API d'accessibilité plutôt que par la fenêtre qui la porte ([détail dans IceMelt](https://github.com/pnikolaidis/icemelt)). NCB fait de même.

## Personnalisation : l'ADN de la boîte à outils

La personnalisation fait partie de l'ADN de toutes nos apps (NFM, NFP, NFF, NWF, NCB) : chaque choix visuel ou de comportement a une valeur par défaut sobre, et l'utilisateur peut le changer s'il le souhaite.

**Apparence et accentuation** (onglet Général des Réglages, identique dans toutes les apps)

| Réglage | Choix | Défaut |
| --- | --- | --- |
| Apparence | Système, Clair, Sombre | Système |
| Couleur d'accentuation | Système, ou une couleur au choix (les couleurs d'accent de macOS, plus le sélecteur de couleurs) | Système |
| Appliquer à toutes les apps de la boîte à outils | oui / non | non |

- **Apparence :** `NSApp.appearance` vaut `nil` (suit le système, y compris le passage automatique jour/nuit), `aqua` (clair) ou `darkAqua` (sombre). Le changement s'applique immédiatement.
- **Accentuation :** un jeton de couleur unique, fourni par `toolbox-kit`, est utilisé partout où l'app dessine elle-même (séparateurs de zones, icône survolée dans la barre secondaire, zone active des Réglages), et appliqué aux contrôles AppKit qui acceptent une teinte. Les rares contrôles sans teinte gardent l'accent système ; ils sont listés dans le code.
- **Aucune couleur codée en dur :** uniquement des couleurs sémantiques AppKit et le jeton d'accent.
- **Toutes les apps d'un coup :** l'option écrit dans le domaine partagé `com.skstudio.toolbox` ; chaque app l'écoute et s'aligne en direct.
- **Composant commun :** le panneau « Apparence » vit dans `toolbox-kit`.

Dans NCB, les icônes des autres apps ne sont jamais recolorées : seuls les éléments dessinés par NCB suivent l'accent.

**Nom complet et règles communes**

- **Menu de la barre des menus :** s'ouvre sur le nom complet, **Never a Crowded Bar**, avec la version en gris ; les entrées qui nomment l'app l'écrivent en entier (« À propos de Never a Crowded Bar », « Quitter Never a Crowded Bar »).
- **Fenêtre Réglages :** titre = sigle en majuscules, **NCB**, avec le nom de l'onglet en sous-titre. En bas de chaque onglet, en permanence : « Never a Crowded Bar · version 1.0 · Aucune donnée n'est collectée ».
- `CFBundleDisplayName` = « Never a Crowded Bar » ; clés `ToolboxFullName` (nom complet) et `ToolboxDisplayName` (NCB) pour le lanceur.
- **Valeur fondatrice : « Aucune donnée n'est collectée ».** Aucune télémétrie, aucune statistique d'usage, aucun rapport de plantage envoyé, aucun SDK tiers, aucun compte. NCB ne fait aucune requête réseau ; les images d'icônes qu'il capture pour la barre secondaire restent en mémoire et ne sont jamais écrites sur disque.

## Périmètre fonctionnel

Le MVP couvre le cœur de Bartender : trois zones, une barre secondaire pour l'encoche, et un réglage par glisser-déposer. Les déclencheurs automatiques attendent la v1.1.

**MVP — obligatoire**

- **Trois zones** pour chaque icône : **Visible** (toujours affichée), **Masquée** (affichée quand on déplie NCB), **Toujours masquée** (affichée seulement avec ⌥ ou depuis la recherche).
- **Déplier / replier** la zone Masquée : clic sur l'icône NCB, raccourci global, survol de la barre des menus (option), défilement sur la barre (option).
- **Repli automatique** après un délai réglable (5 s par défaut), ou dès qu'on clique ailleurs.
- **Barre secondaire** sous la barre des menus, qui affiche les icônes masquées : indispensable quand l'encoche cache les icônes. Chaque icône y reste cliquable et ouvre son vrai menu.
- **Réglage des zones par glisser-déposer** dans la fenêtre Réglages, avec l'image de chaque icône et le nom de son app.
- **Recherche d'une icône** par nom d'app (raccourci global), pour ouvrir son menu même si elle est masquée.
- **Retour à l'état d'origine** : un bouton remet toutes les icônes visibles, et NCB restaure l'ordre initial s'il est quitté.
- **Icône de barre des menus** NCB elle-même, et **fenêtre Réglages**.

**v1.1 — plus tard**

- Déclencheurs : afficher temporairement une icône quand elle change (batterie faible, mise à jour, enregistrement en cours), ou selon le réseau Wi-Fi, l'écran externe branché, l'heure.
- Profils (ex. « Travail », « Présentation ») qui changent les zones en un clic.
- Espacement réduit entre les icônes.
- Apparence de la barre : teinte, bordure, coins arrondis, ombre.

**Hors périmètre**

- Retirer définitivement une icône : c'est le rôle du réglage natif de macOS 26, vers lequel NCB renvoie.
- Widgets ajoutés dans la barre (météo, CPU…).

## Fonctionnement technique

macOS ne fournit aucune API pour masquer l'icône d'une autre app : NCB utilise la technique éprouvée des gestionnaires de barre des menus, avec deux séparateurs invisibles et le déplacement des icônes au ⌘-glisser simulé.

**Séparateurs**

- NCB crée deux `NSStatusItem` invisibles : un séparateur « Masquée » et un séparateur « Toujours masquée ».
- Pour masquer : le séparateur prend une très grande largeur (environ 10 000 points), ce qui pousse les icônes placées à sa gauche hors de l'écran. Pour déplier : il reprend une largeur minimale.
- L'icône NCB visible sert de repère : tout ce qui est entre elle et un séparateur appartient à la zone correspondante.

**Identification des icônes** (spécifique à macOS 26)

- Liste des icônes lue par l'API d'accessibilité (`AXExtrasMenuBar` de chaque app), corrélée aux numéros de fenêtre de la barre des menus : macOS 26 attribue ces fenêtres au Centre de contrôle, donc leur propriétaire ne suffit plus.
- Chaque icône est mémorisée par l'identifiant de son app et sa position parmi les icônes de l'app, pour retrouver la bonne après un redémarrage.

**Déplacement d'une icône entre zones**

- NCB simule un ⌘-glisser (`CGEventPost` : touche ⌘ enfoncée, clic, déplacement, relâchement) de l'icône vers sa nouvelle place, curseur masqué pendant l'opération puis remis à sa position.
- Chaque déplacement est vérifié par une nouvelle lecture de la barre ; en cas d'échec, NCB réessaie une fois puis signale l'icône concernée.

**Barre secondaire**

- Fenêtre `NSPanel` sans bordure sous la barre des menus. Elle affiche une image de chaque icône masquée, capturée via ScreenCaptureKit pendant un bref dépliage invisible.
- Un clic sur une image déplie brièvement la zone et envoie le clic à la vraie icône, pour ouvrir son vrai menu.
- Sans la permission d'enregistrement de l'écran, la barre secondaire montre l'icône de l'app au lieu de l'image exacte (mode dégradé, comme le fait Thaw).

## Exigences UX/UI natives macOS

NCB doit être presque invisible : une icône discrète, des dépliages fluides, et une fenêtre de réglage qu'on ouvre rarement.

**Icône NCB et dépliage**

- Icône SF Symbol template `ellipsis` (trois petits points côte à côte), qui suit la barre des menus du système. Pas de chevron, pour ne pas la confondre avec le chevron natif de macOS 26.
- Dépliage et repli sans animation saccadée ; aucun effet si « Réduire les animations » est actif.
- Le séparateur entre zones est invisible par défaut, ou affiché sous forme de fin trait vertical (option).

**Barre secondaire**

- Bandeau sous la barre des menus, aligné à droite, fond en matériau système (Liquid Glass sur macOS 26), coins arrondis.
- Icônes à la taille de la barre des menus, espacement natif ; survol en couleur d'accentuation.
- Se ferme au clic ailleurs, avec ⎋, ou après le délai de repli.

**Fenêtre Réglages**

- Onglets : Général, Zones, Déclencheurs (v1.1), Raccourcis.
- Onglet **Zones** : trois bandes horizontales (Visible, Masquée, Toujours masquée) qui reproduisent la barre ; on y glisse les icônes d'une bande à l'autre ou on les réordonne. Chaque icône porte l'image réelle et, au survol, le nom de son app.
- Bouton « Ouvrir le réglage macOS de la barre des menus » pour retirer définitivement une icône.
- Bouton « Tout rendre visible » avec confirmation.

**Accessibilité et langue**

- VoiceOver : chaque icône des réglages et de la barre secondaire est annoncée avec le nom de son app.
- Toutes les actions sont faisables au clavier dans l'onglet Zones (flèches pour choisir, ⌥ + flèches pour changer de zone).
- Interface en français, chaînes centralisées.

## Déclencheurs et raccourcis

Chaque façon de déplier est un choix de l'utilisateur ; par défaut, seuls le clic sur l'icône NCB et le raccourci sont actifs.

**Raccourcis globaux** (modifiables dans l'onglet Raccourcis, enregistreur de touches de `toolbox-kit`)

| Action | Par défaut |
| --- | --- |
| Déplier / replier la zone Masquée | ⌃⌥B |
| Déplier aussi la zone Toujours masquée | ⌃⌥⇧B |
| Rechercher une icône | ⌃⌥F |
| Ouvrir les Réglages | ⌘, (depuis le menu NCB) |

**Gestes et options de dépliage**

| Déclencheur | Défaut |
| --- | --- |
| Clic sur l'icône NCB | actif |
| ⌥-clic sur l'icône NCB : déplie aussi Toujours masquée | actif |
| Survol de la barre des menus pendant 0,5 s | inactif |
| Défilement vers le bas sur la barre des menus | inactif |
| Clic sur une zone vide de la barre des menus | inactif |
| Barre secondaire au lieu du dépliage sur place | automatique sur un écran avec encoche |

**Déclencheurs automatiques (v1.1)**

- Montrer temporairement une icône masquée quand son image change (nouvelle notification, mise à jour, enregistrement en cours), pendant 10 s ou jusqu'au clic.
- Règles par contexte : réseau Wi-Fi, écran externe branché ou non, batterie sous un seuil, plage horaire.
- Chaque règle est désactivée par défaut et se régle icône par icône.

## Permissions, réglages et confidentialité

NCB a besoin d'une permission obligatoire et d'une facultative ; il explique chacune avant de la demander.

**Permissions**

| Permission | Pourquoi | Sans elle |
| --- | --- | --- |
| Accessibilité (obligatoire) | Identifier les icônes et les déplacer entre zones | NCB ne peut rien faire ; il affiche un écran d'explication avec un bouton vers Réglages Système |
| Enregistrement de l'écran (facultative) | Afficher l'image exacte des icônes dans la barre secondaire et les Réglages | Images remplacées par l'icône de l'app (mode dégradé) |

Signature de code stable indispensable, comme pour les autres apps : sans elle, macOS retire ces permissions à chaque recompilation.

**Réglages** (`NSUserDefaults`)

| Clé | Valeurs | Défaut |
| --- | --- | --- |
| `zones` | identifiant d'icône → Visible, Masquée, Toujours masquée | tout Visible au premier lancement |
| `autoCollapseSeconds` | 0 (jamais) à 60 | 5 |
| `expandOnHover` | booléen | faux |
| `expandOnScroll` | booléen | faux |
| `expandOnEmptyClick` | booléen | faux |
| `secondaryBar` | jamais, toujours, automatique (encoche) | automatique |
| `showSeparators` | booléen | faux |
| `shortcutToggle`, `shortcutAll`, `shortcutSearch` | combinaisons de touches | ⌃⌥B, ⌃⌥⇧B, ⌃⌥F |

**Confidentialité**

- Mises à jour (`toolbox_kit::updates`) : l'app lit la liste de **ses propres** versions sur GitHub, à la demande (menu, Réglages) ou chaque jour si `checkUpdates` est coché (décoché par défaut), télécharge son DMG, vérifie la signature « SKStudio Dev » et le numéro, puis se remplace et se relance. Rien n'est envoyé sur l'utilisateur. Ni OFA ni les autres apps n'interviennent. Retiré d'une version App Store (feature `app-store`).
- Aucune autre requête réseau, aucune télémétrie : « Aucune donnée n'est collectée ».
- Les captures d'icônes restent en mémoire, ne sont jamais écrites sur disque et ne couvrent que la barre des menus, jamais le reste de l'écran.
- Les logs ne contiennent que des identifiants d'apps et des positions.

## Architecture

Trois crates, comme les autres apps : la logique en Rust pur et testable, une couche macOS, un binaire qui assemble.

Les icônes à gauche d'un séparateur élargi sortent de l'écran ; déplier revient à réduire un ou deux séparateurs, sans déplacer aucune icône. Seul le changement de zone déplace une icône, par ⌘-glisser simulé.

| Crate | Rôle | Dépendances principales |
| --- | --- | --- |
| `ncb-core` | Modèle des zones, appariement des icônes d'une session à l'autre, ordre cible, règles et déclencheurs, recherche | `serde`, `thiserror` |
| `ncb-macos` | Séparateurs `NSStatusItem`, inventaire par l'API d'accessibilité, ⌘-glisser simulé (`CGEventPost`), barre secondaire, captures ScreenCaptureKit, onglet Zones | `objc2`, `objc2-app-kit`, `objc2-application-services`, `objc2-core-graphics`, `objc2-screen-capture-kit`, `toolbox-kit` |
| `ncb` (binaire) | `main`, délégué d'application, raccourcis, routage des URL `ncb://` | les deux précédents, `tracing` |

## Intégration à la boîte à outils et au lanceur

NCB est l'outil qui range les autres : il respecte le même contrat qu'eux et leur offre une place de choix dans la barre.

- **Dépôt :** `toolbox/apps/ncb`, avec ses crates `ncb-core`, `ncb-macos` et `ncb`.
- **Code partagé :** Réglages, enregistreur de raccourci, raccourcis globaux, login item, permissions et panneau Apparence viennent de `crates/toolbox-kit`.
- **Identité :** bundle `com.skstudio.ncb`, clés `ToolboxModule`, `ToolboxFullName` = « Never a Crowded Bar », `ToolboxDisplayName` = « NCB », `ToolboxSummary`.
- **Pilotage par URL :** `ncb://toggle`, `ncb://expand-all`, `ncb://search`, `ncb://settings`.
- **Avec les autres apps :** NCB reconnaît les apps de la boîte à outils (clé `ToolboxModule`) et les propose groupées dans l'onglet Zones. Au premier lancement, NFM reste en zone Visible par défaut, car son compte à rebours doit toujours se voir.
- **Avec le lanceur :** quand il existera, il pourra prendre la place de l'icône NCB ; les autres apps masqueront leur propre icône, et NCB gardera la barre en ordre.

## Jalons et critères d'acceptation

Livraison en cinq jalons. Le plus risqué vient en premier : identifier et déplacer les icônes sur macOS 26 de façon fiable. Si ce jalon échoue, le reste ne sert à rien.

| Jalon | Livrable | Critère d'acceptation |
| --- | --- | --- |
| J1 — Inventaire | App barre des menus signée, permission Accessibilité, liste des icônes avec leur app | Les 15 icônes de la barre sont toutes listées avec la bonne app, y compris celles cachées par l'encoche |
| J2 — Masquer | Séparateur, dépliage et repli, repli automatique, raccourci | Masquer 8 icônes puis déplier 50 fois de suite : aucune icône ne change de place, aucun ralentissement du curseur |
| J3 — Déplacer | ⌘-glisser simulé, onglet Zones par glisser-déposer, retour à l'état d'origine | 10 icônes réparties dans les trois zones gardent leur place après redémarrage du Mac |
| J4 — Barre secondaire | Captures d'icônes, clic relayé vers la vraie icône, mode dégradé | Sur l'écran du MacBook (encoche), une icône masquée s'ouvre depuis la barre secondaire avec son vrai menu |
| J5 — Finition | Recherche, gestes optionnels, zone Toujours masquée, tous les Réglages | Chaque option de dépliage fonctionne seule et ensemble, sans conflit avec les autres apps de la boîte à outils |

**Scénarios à tester à la main avant de clore le J5**

- Branchement et débranchement d'un écran externe : les zones restent justes sur les deux écrans.
- Une app masquée est quittée puis relancée : son icône revient dans la bonne zone.
- Une nouvelle app ajoute une icône : elle arrive en zone Visible et apparaît dans l'onglet Zones.
- NCB quitté brutalement : au relancement, aucune icône n'est perdue hors de l'écran.
- Barre des menus en plein écran (masquée automatiquement) : le survol ne déclenche rien d'inattendu.
- Mode sombre, Réduire les animations, VoiceOver dans l'onglet Zones.

## Consignes pour l'agent Claude Code

Ce bloc est à copier dans `apps/ncb/CLAUDE.md`, avec ce cahier des charges en `apps/ncb/docs/SPEC.md`.

```markdown
# NCB — consignes agent

Spécification complète : docs/SPEC.md. En cas de doute, la spec gagne ; sinon, demande.

## Règles
- Rust stable, édition 2024. macOS 26 / Apple silicon uniquement.
- UI 100 % AppKit via objc2 / objc2-app-kit. Pas de Tauri, egui, iced, web view.
- Thaw et IceMelt (GPL-3.0) peuvent être lus pour comprendre une technique, jamais copiés ni traduits ligne à ligne.
- Identifier les icônes par l'API d'accessibilité (AXExtrasMenuBar), pas par le propriétaire de la fenêtre.
- Ne jamais laisser une icône hors de l'écran : au quit, au crash (relance) et au bouton « Tout rendre visible », tout redevient accessible.
- Pendant un déplacement simulé : curseur masqué, position restaurée, et aucun clic ne doit atteindre une autre app.
- Captures d'icônes limitées à la barre des menus, gardées en mémoire uniquement.
- Tout code macOS réutilisable va dans crates/toolbox-kit, pas dans ncb-macos.
- Tout `unsafe` reste dans ncb-macos ou toolbox-kit, chaque bloc avec un commentaire // SAFETY:.
- ncb-core (modèle des zones, identification et appariement des icônes, règles) ne dépend d'aucun framework Apple et compile sur Linux.
- Aucun accès réseau, sauf les mises à jour. Respecter le contrat boîte à outils (bundle id, clés Toolbox*, schéma ncb://) et les règles communes (nom complet, pied de page des Réglages).

## Avant chaque commit
- cargo fmt --all
- cargo clippy --all-targets -- -D warnings
- cargo test -p ncb-core

## Méthode
- Jalon par jalon (J1 à J5). Un jalon = une branche + un commit final.
- J1 d'abord et seul : si l'inventaire des icônes n'est pas fiable sur macOS 26, s'arrêter et me le signaler.
- À la fin d'un jalon : lister ce que je dois vérifier à la main sur le Mac.
```
