# NFF — Never Forget a Frame : cahier des charges

28 novembre 2026 · Chris (SKStudio)

> Copie de travail. Source : https://claude.ai/artifact/VFjZ1KZ3nmec9xGqBjHZkQ — en cas d'écart, mettre les deux à jour.

## Nom de l'app

Nom retenu : **NFF — Never Forget a Frame**. Il reprend exactement la construction de NFP (Never Forget a Paste), et « frame » couvre tout ce que fait l'app : l'image capturée, l'image d'une vidéo, et le cadre qu'on mesure au pixel. Aucune app de capture d'écran ne porte ce nom ni ce sigle à ce jour (recherche du 28 novembre 2026).

| Candidat | Verdict | Raison |
| --- | --- | --- |
| ScreenShotPlus | Écarté | Trop générique, noyé parmi les dizaines d'apps « Screenshot … » de l'App Store |
| NFS — Never Forget a Shot | Écarté | NFS est déjà le Network File System, omniprésent en admin système |
| NMS — Never Miss a Shot | Écarté | Casse la série « Never Forget », et NMS désigne déjà les systèmes de supervision réseau |
| NFD — Never Forget a Detail | Écarté | NFD est une forme de normalisation Unicode utilisée par macOS pour les noms de fichiers : source de confusion dans le code |
| **NFF — Never Forget a Frame** | **Retenu** | Même construction que NFP, sens large, aucun conflit trouvé côté apps |

Seul bémol : NFF signifie « No Fault Found » dans le jargon de la maintenance, un usage assez confidentiel.

Identité technique : bundle `com.skstudio.nff`, dossier `apps/nff`, schéma d'URL `nff://`.

## Contexte et objectif

NFF remplace trois outils par une seule app perso, écrite en Rust, pour macOS uniquement : [CleanShot X](https://cleanshot.com) pour les captures et l'annotation, Sip pour la pipette, et une règle à pixels pour mesurer un élément à l'écran.

- **Utilisateur :** une seule personne, sur un MacBook Pro M4 Pro (Apple silicon), macOS 26, avec parfois un écran externe.
- **Forme :** native, comme si Apple l'avait livrée. Contrôles AppKit réels, pas de web view.
- **Technique :** Rust, frameworks Apple via `objc2`, crate partagé `toolbox-kit`. Mêmes règles que NFM et NFP.
- **Principe de réglage :** des valeurs par défaut sobres, et la plus grande personnalisation possible pour qui le souhaite.
- **Non-objectifs :** pas de cloud tiers, pas de compte, pas de télémétrie, pas de version Windows ni iOS.

## Personnalisation : l'ADN de la boîte à outils

La personnalisation fait partie de l'ADN de toutes nos apps (NFM, NFP, NFF, NWF) : chaque choix visuel ou de comportement a une valeur par défaut sobre, et l'utilisateur peut le changer s'il le souhaite.

**Apparence et accentuation** (onglet Général des Réglages, identique dans toutes les apps)

| Réglage | Choix | Défaut |
| --- | --- | --- |
| Apparence | Système, Clair, Sombre | Système |
| Couleur d'accentuation | Système, ou une couleur au choix (les couleurs d'accent de macOS, plus le sélecteur de couleurs) | Système |
| Imposer à toutes les apps de la boîte à outils | réglé dans OFA (One For All) uniquement | non |

- **Apparence :** `NSApp.appearance` vaut `nil` (suit le système, y compris le passage automatique jour/nuit), `aqua` (clair) ou `darkAqua` (sombre). Le changement s'applique immédiatement, sans redémarrer l'app.
- **Accentuation :** un jeton de couleur unique, fourni par `toolbox-kit`, est utilisé partout où l'app dessine elle-même (cadre de sélection, lignes et étiquettes de mesure, outil actif de l'éditeur, vignette). Il est aussi appliqué aux contrôles AppKit qui acceptent une teinte (`bezelColor`, `contentTintColor`, `selectedSegmentBezelColor`…). Les rares contrôles sans teinte gardent l'accent système ; ils sont listés dans le code.
- **Aucune couleur codée en dur :** uniquement des couleurs sémantiques AppKit et le jeton d'accent, pour que clair, sombre et accent personnalisé fonctionnent partout.
- **Icône de barre des menus :** toujours en mode template, elle suit la barre des menus du système quel que soit le réglage.
- **Toutes les apps d'un coup :** c'est OFA (One For All) qui impose l'apparence et l'accent à toutes les apps, via le domaine partagé `com.skstudio.toolbox` ; chaque app grise alors son propre choix et s'aligne en direct (décision du 29 novembre 2026).
- **Composant commun :** le panneau « Apparence » vit dans `toolbox-kit`, pour être identique d'une app à l'autre.

Dans NFF, les annotations gardent les couleurs choisies dans l'éditeur : l'apparence et l'accent ne modifient jamais le contenu d'une capture.

**Nom complet dans les menus** (règle commune à toutes les apps)

- Le menu de la barre des menus s'ouvre sur le nom complet de l'app en en-tête, **Never Forget a Frame**, suivi de sa version en gris.
- Toute entrée qui nomme l'app l'écrit en entier : « À propos de Never Forget a Frame », « Quitter Never Forget a Frame ».
- `CFBundleDisplayName` = « Never Forget a Frame » : macOS le reprend dans les notifications, les demandes de permission et le Finder. Le sigle NFF reste le nom du bundle, de l'exécutable et du dépôt.
- Le lanceur affiche aussi le nom complet, lu dans la clé Info.plist `ToolboxFullName` ; `ToolboxDisplayName` (NFF) sert là où la place manque.

- **Fenêtre Réglages :** titre = nom complet, **Never Forget a Frame**. En bas de chaque onglet, en permanence : « NFF · Version 1.0 · Aucune donnée n'est collectée. » — même règle que NFM, NFP et OFA (décision du 29 novembre 2026).

- **Valeur fondatrice : « Aucune donnée n'est collectée ».** Cette phrase figure en bas de chaque onglet des Réglages de chaque app de la boîte à outils, et elle doit rester vraie : aucune télémétrie, aucune statistique d'usage, aucun rapport de plantage envoyé, aucun SDK tiers, aucun compte. Par défaut, rien ne quitte le Mac : captures, OCR et historique restent en local et NFF ne fait aucune requête réseau. Le partage par lien via le homelab (v1.1) sera désactivé par défaut ; même activé, il ne vise que le serveur de l'utilisateur, et la phrase reste vraie.

## Périmètre fonctionnel

NFF est la plus grosse app de la boîte à outils ; le MVP se limite donc à ce qui sert tous les jours, et la vidéo comme la capture défilante attendent la v1.1.

**MVP — obligatoire**

1. **Captures** : zone, fenêtre (avec ou sans ombre), plein écran, toujours sur le bon écran en multi-écrans.
2. **Vignette flottante** après chaque capture : copier, enregistrer, annoter, épingler, glisser vers une autre app, supprimer.
3. **Éditeur d'annotations** : flèche, rectangle, ellipse, ligne, texte, surligneur, flou/pixellisation, numéros, recadrage, annuler/rétablir.
4. **Capture de texte (OCR)** : sélectionner une zone, le texte part dans le presse-papiers.
5. **Pipette** avec loupe, plusieurs formats de code couleur, historique et palettes.
6. **Mesure en pixels** : détection automatique des bords, mesure manuelle, distances entre éléments.
7. **Épingler une capture** (la garder dans l'historique sans limite) et la **garder au premier plan**, au-dessus des autres fenêtres.
8. **Masquer les icônes du bureau** pendant la capture (option).
9. **Écran figé au raccourci** (par défaut) : un menu ouvert, un survol ou une sélection restent dans la capture, comme avec l'outil de macOS.
9. **Historique des captures** consultable et restaurable.
10. **Icône de barre des menus** et **fenêtre Réglages**.

**v1.1 — plus tard**

- Enregistrement vidéo (MP4) et GIF, avec micro et clics affichés.
- Action « Envoyer vers NWF » sur la vignette : la capture part vers NWF (Never the Wrong Format), l'app séparée qui remplace SnapKiwi (compression, conversion, PDF).
- Partage par lien via un petit service hébergé sur le homelab.
- Retardateur et capture répétée de la même zone.

**Hors périmètre**

- Cloud tiers, comptes d'équipe, montage vidéo avancé (zooms automatiques, fonds animés).

## Raccourcis globaux et modes

Chaque mode a son raccourci global, actif même quand NFF n'est pas au premier plan, et modifiable dans les Réglages avec un enregistreur de raccourci (on tape la combinaison voulue). Les valeurs par défaut évitent ⌘⇧3, ⌘⇧4 et ⌘⇧5, réservés aux captures de macOS ; une option permet de les reprendre en désactivant celles de macOS.

| Mode | Raccourci par défaut | Résultat |
| --- | --- | --- |
| Barre de capture | ⌃⇧1 | Barre flottante avec tous les modes et le menu Options (sortie) |
| Capture d'une zone | ⌃⇧4 | Zone sélectionnée → vignette |
| Capture d'une fenêtre | ⌃⇧5 | Fenêtre survolée puis cliquée → vignette |
| Capture plein écran | ⌃⇧3 | Écran sous le curseur → vignette |
| Capture défilante | ⌃⇧6 | Zone choisie, puis la page défile toute seule et s'assemble → vignette |
| Capture de texte (OCR) | ⌃⇧T | Zone → texte copié |
| Pipette | ⌃⌥C | Couleur cliquée → code copié |
| Mesure | ⌃⌥M | Écran figé → dimensions copiées au clic |
| Dernière capture | ⌃⇧L | Rouvre la capture la plus récente de l'historique dans l'éditeur (avec ses annotations) |

Dans tous les modes : ⎋ annule, et les touches fléchées ajustent au pixel près.

## Exigences UX/UI natives macOS

NFF doit se faire oublier : un raccourci, une sélection, une vignette, et l'image est déjà là où on en a besoin.

**Barre de capture** (⌃⇧1, ajoutée le 29 novembre 2026)

- Barre flottante en bas de l'écran actif, aux dimensions de celle de ⌘⇧5 dans macOS (environ 570 × 52 pt, boutons de 36 × 30 pt, symboles de 16 pt) : icônes seules dans la couleur du texte, groupées et séparées par des filets — fermer · écran, fenêtre, zone, page défilante · texte, pipette, mesure, dernière capture · Options ⌄ · Capturer. Chaque icône a son nom et son raccourci en info-bulle.
- Un chevron **Options ⌄** ouvre le menu de sortie, mémorisé et partagé avec les Réglages :
    - **Enregistrer dans** : Bureau, Images ▸ NFF (défaut), Documents, Autre dossier… ;
    - **Après la capture** : afficher la vignette (défaut), copier dans le presse-papiers, enregistrer directement, ouvrir l'éditeur, épingler dans l'historique, garder au premier plan, **Partager vers ▸** (services de partage de macOS : AirDrop, Mail, Messages…).
- **Taille au choix** (réglage `barSize`, Réglages → Général et menu Options) : **Fine** (≈ 440 × 38 pt, symboles de 13 pt), **Standard** (défaut, ≈ 570 × 52 pt, comme ⌘⇧5), **XL** (≈ 720 × 74 pt, symboles de 20 pt, le nom sous chaque icône). Aperçu : `docs/design/nff-barre-tailles.png`.
- ⎋ ou un clic ailleurs ferme la barre ; elle n'apparaît jamais dans les captures.
- Un clic sur une icône **lance** le mode (défaut ; réglage `barClickLaunches`, Réglages → Général). Décoché, comme ⌘⇧5 : le clic sélectionne seulement le mode (fond neutre discret) et **Capturer** (dans la couleur d'accentuation) ou ↩ le lance. Dans les deux cas le mode est mémorisé pour la prochaine fois et ← → changent de mode. La sortie choisie s'applique à la capture qui suit.

**Capture défilante** (J7, demandée le 30 novembre 2026)

- On choisit ce qui défile, au choix : **pointer une fenêtre** (elle s'éclaire au survol, un clic la prend) ou **tracer une zone** (glisser). ⎋ annule. NFF capture la zone, fait défiler son contenu avec la molette simulée (le pointeur est placé au centre de la zone le temps de la capture, puis rendu à sa place : macOS envoie la molette à ce qui est sous le pointeur), recommence, et assemble les images en retrouvant le recouvrement entre deux images successives.
- **Arrêt :** tout seul quand la page ne bouge plus (bas de la page), à la hauteur maximale (réglable : 10 000, 20 000 par défaut, 40 000 px), ou à ⎋, à un clic n'importe où, ou au bouton **Terminer** du petit panneau d'état ; **Annuler** jette tout. Ce qui est assemblé suit ensuite le chemin d'une capture ordinaire (vignette, historique, réglages de sortie).
- **Bandes fixes :** un en-tête ou un pied de page qui ne défile pas n'est gardé qu'une fois (pied de page remis en bas). Les marges blanches de la page sont conservées.
- **Vitesse** réglable (lente pour les pages lourdes ou animées, normale, rapide) : part de la zone parcourue à chaque pas et pause pour laisser la page se dessiner.
- Permission « Accessibilité » demandée au premier usage (envoyer la molette, voir ⎋ et les clics), avec une explication avant l'invite de macOS.
- Le panneau d'état (« Défilement… 3 240 px ») se place sous la zone, ou au-dessus faute de place ; il n'apparaît jamais dans la capture.
- L'assemblage est du Rust pur dans `nff-core` (`stitch`), testé : page reconstruite à l'identique, en-tête et pied fixes, marges blanches, image sans rapport.

**Sélection d'une zone**

- Calque plein écran sur chaque écran, légèrement assombri ; la zone choisie reste claire.
- Réticule avec coordonnées, dimensions en direct (« 640 × 360 ») et loupe optionnelle au pixel près.
- ⇧ verrouille un axe, ⌥ part du centre, Espace déplace la zone, ⎋ annule.
- Survol d'une fenêtre en mode fenêtre : surbrillance de toute la fenêtre, clic pour capturer.

**Vignette après capture**

- Petite carte en bas à gauche de l'écran (coin réglable, `thumbnailCorner`), avec ombre et coins système.
- Boutons : Copier (en PNG, comme les captures de macOS, partout où NFF copie une image), Enregistrer, Annoter, Épingler, Supprimer ; glisser-déposer vers Mail, Finder, Slack, etc.
- Disparaît après 6 s sans interaction (délai réglable, ou jamais).

**Fenêtre de l'éditeur**

- Fenêtre AppKit standard avec barre d'outils unifiée : outils à gauche, couleur et épaisseur au centre, Copier / Enregistrer à droite.
- Icônes SF Symbols, couleurs proposées reprises des couleurs système, sélecteur de couleurs macOS pour le reste.

**Épingler** (J6, revu le 2 décembre 2026)

- Épingler une capture la garde dans l'historique sans limite : ni la durée de garde ni « Vider… » ne l'effacent. Les épinglées sont en tête de liste. Depuis la vignette, l'historique (Épingler / Désépingler) ou « Après la capture : épingler dans l'historique » ; marche même si l'historique est coupé. Désépinglée, elle suit de nouveau la durée de garde.

**Garder au premier plan** (J6)

- À part de l'épingle : une capture reste au-dessus des autres fenêtres, sur tous les bureaux et par-dessus les apps en plein écran. Clic droit dans l'historique, ou « Après la capture : garder au premier plan ». Plusieurs à la fois ; elles disparaissent quand NFF quitte.
- Glisser la déplace ; molette ou pincement change sa taille (20 % à 300 %) ; double-clic la ferme. Clic droit : Copier, Enregistrer, Annoter, Opacité (100, 75, 50, 25 %, la dernière choisie est retenue), Fermer, Fermer toutes. Le menu de NFF les ferme aussi.
- Réglages → Historique : opacité, et présence dans les captures (non par défaut, comme la vignette).

**Historique** (J6)

- Fenêtre « Historique des captures » (menu, `nff://history`) : la plus récente d'abord, avec son image, son mode, ses dimensions, sa date et « enregistrée ». Boutons et clic droit : Annoter (↩ ou double-clic, avec ses annotations si elle en a), Copier (⌘C), Épingler / Désépingler, Garder au premier plan (clic droit), Afficher dans le Finder, Supprimer (⌫). Sélection multiple possible pour épingler et supprimer.
- Supprimer et « Vider… » (qui épargne les épinglées) mettent la copie de NFF à la Corbeille. Texte (OCR) et mesure n'y entrent pas.

**Barre des menus et Réglages**

- Icône SF Symbol template (ex. `camera.viewfinder`) ; menu avec chaque mode et son raccourci, Historique…, Couleurs et contraste…, Fermer les captures au premier plan (s'il y en a), Réglages…, Quitter.
- Réglages à onglets (Général, Raccourcis, Enregistrement, Éditeur, Pipette, Mesure, Historique) fournis par `toolbox-kit`.

**Accessibilité et langue**

- Mode sombre, couleur d'accent, « Réduire les animations » respectés ; libellés VoiceOver sur tous les boutons de la vignette et de l'éditeur.
- Interface en français, chaînes centralisées.

## Capture et permissions

Toutes les captures passent par ScreenCaptureKit, l'API moderne d'Apple, avec une seule permission : « Enregistrement de l'écran et audio système ».

- **Image fixe :** `SCScreenshotManager` (macOS 14+) pour une zone, une fenêtre ou un écran, via le crate `objc2-screen-capture-kit`.
- **Résolution :** capture à la résolution réelle de l'écran (2× sur Retina). L'image produite peut être réduite à 1× (un pixel par point) ; elle n'est jamais agrandie. Par défaut 2×.
- **Espace colorimétrique :** l'image garde le profil de l'écran (Display P3) ; conversion en sRGB si l'option est cochée (par défaut). Résolution et couleurs sont appliquées dès la capture : vignette, copie, fichier, éditeur et historique montrent la même image. OCR et mesure gardent l'image de l'écran.
- **Multi-écrans :** chaque écran a son calque ; une zone ne déborde jamais sur deux écrans.
- **Écran figé :** pour une zone, une fenêtre ou du texte, NFF photographie tous les écrans dès le raccourci, avant d'afficher quoi que ce soit ; on choisit sur cette image, et la zone y est découpée. Un menu ouvert se ferme en effet dès que le calque prend le clavier. En mode fenêtre, la fenêtre active et les menus ouverts sont aussi pris seuls au raccourci : un clic sur un menu le capture sans rien autour, coins arrondis compris. Les autres fenêtres sont capturées au clic. Réglage « Figer l'écran pendant la sélection », coché par défaut ; décoché, ou si la photographie échoue, tout se passe en direct. La capture défilante reste toujours en direct. La barre de capture prend le clavier en s'ouvrant : si un menu est ouvert à ce moment-là, l'écran est d'abord figé et la barre s'affiche sur cette image, dont partent zone, fenêtre, écran, texte et mesure ; sans menu ouvert, l'écran reste en direct sous la barre. Lancé depuis un menu ou par OFA, NFF attend 0,25 s que ce menu ait disparu.
- **Fenêtres :** capture d'une fenêtre seule, même partiellement cachée, avec ou sans ombre, fond transparent.
- **Exclusion de NFF :** ses propres calques et vignettes sont exclus des captures (`SCContentFilter`).
- **Icônes du bureau :** masquées (option) dans les captures de zone et d'écran, en excluant la fenêtre du Finder qui les dessine ; le bureau lui-même ne change pas.

**Permission**

- Demande au premier usage, avec un écran d'explication et un bouton vers Réglages Système → Confidentialité → Enregistrement de l'écran.
- La permission couvre aussi la mesure et l'OCR. La pipette n'en a en principe pas besoin.
- Signature de code stable indispensable, comme pour NFM et NFP.

## Pipette

La pipette repose sur `NSColorSampler`, la loupe système de macOS : un appel l'affiche, l'utilisateur clique, la couleur revient.

**Formats de sortie** (le format par défaut est copié, les autres restent dans un petit panneau)

| Format | Exemple |
| --- | --- |
| HEX | `#FF9F0A` |
| RGB | `255, 159, 10` |
| CSS rgb() | `rgb(255 159 10)` |
| HSL | `hsl(36 100% 52%)` |
| SwiftUI | `Color(red: 1.000, green: 0.624, blue: 0.039)` |
| NSColor | `NSColor(srgbRed: 1.000, green: 0.624, blue: 0.039, alpha: 1)` |

- **Espace colorimétrique :** la couleur prélevée est convertie en sRGB avant d'être formatée, sinon le code HEX ne correspond pas à la couleur vue sur l'écran P3. Option pour garder Display P3 (`color(display-p3 …)` en CSS).
- **Fenêtre Couleurs** (menu, panneau de la pipette, Réglages → Pipette, `nff://colors`) : historique des 50 dernières couleurs, **palettes** nommées (export JSON, ou `.clr` pour le sélecteur de couleurs macOS) et contraste.
- **Contraste WCAG** entre une couleur de texte et une de fond, prises dans l'historique, une palette ou prélevées : aperçu, ratio (tronqué, jamais arrondi vers le haut), verdict AA / AAA écrit pour le texte courant et le grand texte.
- **Prélèvement dans l'éditeur :** la pipette fonctionne aussi sur une capture ouverte.

## Mesure en pixels

Au raccourci, NFF fige l'écran (capture instantanée affichée en calque) : ce qu'on mesure ne bouge plus, et tous les calculs se font sur cette image.

- **Détection automatique :** sous le curseur, NFF part du pixel survolé et avance dans les quatre directions jusqu'à un changement de couleur au-delà d'une tolérance (réglable de 0 à 50, défaut 8). Le cadre trouvé s'affiche avec ses dimensions, « 240 × 44 ».
- **Mesure manuelle :** glisser pour tracer un rectangle ; flèches pour ajuster d'un pixel, ⇧ + flèches pour 10 pixels.
- **Distances :** maintenir ⇧ et survoler un second élément affiche l'écart horizontal et vertical entre les deux.
- **Points et pixels :** les deux valeurs sont affichées (sur Retina, 1 pt = 2 px). Unité principale au choix dans les Réglages.
- **Sortie :** un clic copie les dimensions (`240×44`, format réglable : `240 × 44 pt`, `width: 240px; height: 44px;`…) ; ⎋ quitte.
- **Lisibilité :** lignes et étiquettes de mesure dans la couleur d'accent, avec un contour qui reste visible sur fond clair comme sombre.

L'algorithme de détection est du Rust pur dans `nff-core`, testé sur des images de référence (boutons, champs, icônes, dégradés).

## Éditeur d'annotations

L'éditeur est la partie la plus coûteuse du projet : chaque annotation est un objet vectoriel qu'on peut resélectionner, déplacer et modifier jusqu'à l'export.

| Outil | Touche | Détail |
| --- | --- | --- |
| Sélection | V | Déplacer, redimensionner, supprimer un objet |
| Flèche | A | Tracé droit ou courbe, pointe réglable |
| Rectangle / Ellipse | R / O | Contour ou plein, coins arrondis |
| Ligne | L | ⇧ pour l'aligner à 45° |
| Texte | T | Police système, taille, fond optionnel. Un texte posé se modifie : double clic dessus (ou clic avec l’outil Texte) ; ↩ valide, le vider l’efface |
| Surligneur | H | Trait translucide |
| Flou / Pixellisation | B | Zone rendue illisible, irréversible à l'export |
| Numéros | N | Pastilles 1, 2, 3… incrémentées automatiquement, en plusieurs séries indépendantes : une par couleur (une autre couleur repart de 1). Un champ de la barre d'outils, avec flèches haut et bas, montre et règle le prochain numéro de la couleur en cours ; ⌥↓ (ou ⌥ + flèche du bas du champ, ou menu Outils) repart de 1, quel que soit le numéro en cours |
| Recadrage | C | Avec proportions libres ou fixes |

- **Fenêtre :** une fenêtre standard redimensionnable, titrée du nom de la capture (sous-titre « Annoter »). Barre d'outils macOS unifiée et personnalisable (clic droit > Personnaliser), en trois groupes : dessin (outils, couleur, épaisseur, « Rempli », « Recadrer » quand une sélection existe) · rotation, zoom et historique (Pivoter, −, pourcentage, +, annuler, rétablir) · sortie (Partager — le bouton standard de macOS : AirDrop, Mail, Messages… —, Copier, Enregistrer en action principale). Fenêtre étroite : épaisseur et « Rempli » passent d'abord dans le menu de débordement.
- **Barre des menus :** tant que l'éditeur est ouvert, NFF devient une app ordinaire (icône dans le Dock, barre des menus) avec Fichier (Enregistrer l'image annotée ⌘S, Copier l'image annotée ⌥⌘C, Partager), Édition (Annuler, Rétablir, Copier…), Présentation (Zoom avant, Zoom arrière, Taille réelle, Ajuster à la fenêtre) et Outils (chaque outil, sa touche indiquée) ; fermé, NFF redevient une app de barre des menus.
- **Affichage :** l'image centrée, ouverte comme on l'a laissée (taille réelle ⌘0 ou ajustée ⌘9, retenu). Zoom : boutons − et + (paliers de 10 % à 800 %), pourcentage (clic : 100 % ↔ ajusté), pincement, ⌥ + molette ou glisser à deux doigts (zoom sous le pointeur ; touche réglable dans l'onglet Éditeur : ⌥, ⌘ ou molette seule), ⌘+ et ⌘−. Se déplacer : molette (haut/bas, ⇧ pour le côté), deux doigts, ou clic molette maintenu. Réduite, l'image est lissée ; agrandie d'un facteur entier (capture 1× sur écran Retina), ses pixels restent nets.
- **Ouverture :** bouton « Annoter » de la vignette, réglage « Après la capture : ouvrir l'éditeur », historique, ou ⌃⇧L (la capture la plus récente ; sans historique, le dernier projet annoté).
- **Historique à gauche :** barre latérale avec les captures de l'historique (image, nom, date, « Épinglée ») ; la capture ouverte y est sélectionnée, un clic en ouvre une autre à la place, dans la même fenêtre, sans la refermer (annotations enregistrées au fil de l'eau, rien n'est perdu). Masquable par le bouton de la barre d'outils, Présentation > Afficher ou masquer l'historique ou ⌃⌘S ; choix retenu (`editorShowsHistory`, affichée par défaut). Une image plus grande que la fenêtre s'ouvre en haut à gauche. Chaque image a sa propre toile (`renew_canvas`) : macOS étire le dernier dessin d'une vue redimensionnée, et la capture précédente ne doit jamais apparaître à la place de la nouvelle. L'éditeur fermé puis rouvert par une capture retrouve ses menus et une liste à jour.
- **Annuler / Rétablir** illimités (⌘Z, ⇧⌘Z) : historique d'états du document tenu dans `nff-core` (testé sans AppKit) plutôt que l'`NSUndoManager`.
- **Modifier :** avec Sélection, cliquer un objet le sélectionne (sa couleur s'affiche) ; on le glisse, on le redimensionne par sa poignée, ⌫ le supprime ; changer couleur ou épaisseur s'applique à l'objet sélectionné. ⇧ en traçant : ligne ou flèche à 45°, rectangle ou ellipse carrés. Flèches : l'objet sélectionné bouge d'1 pt (10 avec ⇧). ⎋ désélectionne, puis retire le recadrage. Pastilles numérotées : chiffre blanc tant qu'il atteint 3:1 sur la couleur, noir sinon.
- **Recadrage :** avec l'outil C, glisser trace la sélection (le reste est voilé) ; ses coins l'ajustent. ↩ ou le bouton « Recadrer » l'applique (consigne affichée : « ↩ Recadrer ⎋ Abandonner ») : l'éditeur n'affiche plus que la partie gardée, qu'on peut recadrer encore. ⎋ abandonne la sélection ; ⌘Z rend l'image entière.
- **Rotation :** par quarts de tour, sans perte. Bouton « Pivoter » de la barre d'outils (à droite ; ⌥ clic : à gauche), Outils > Pivoter à gauche (⌘L) ou à droite (⌘R), comme dans Aperçu. Annotations, recadrage et sélection de recadrage tournent avec l'image ; textes et pastilles se déplacent mais restent droits, donc lisibles. Annulable (⌘Z), enregistrée dans le projet (`turns`, l'image d'origine n'est pas touchée), appliquée à l'export. Une barre d'outils déjà personnalisée reçoit le bouton une fois, devant le zoom ; on peut l'en retirer.
- **Flou / Pixellisation :** la case « Rempli » choisit la pixellisation au lieu du flou. Leur force suit l'épaisseur, réglée dans l'éditeur même : flou de 12, 24 ou 48 pt (Fin, Moyen, Épais), blocs de 8, 16 ou 32 pt. Flou doux (moyenne de 25 positions décalées), sans carrés.
- **Rendu :** dessin Core Graphics dans une `NSView` dédiée ; l'export aplatit les objets sur l'image, à la résolution d'origine (2× sur Retina), recadrage appliqué.
- **Export :** PNG, enregistré dans le dossier choisi sous « <nom> (annotée).png » (⌘S), copié dans le presse-papiers (⌘C) ou partagé (bouton Partager, Fichier > Partager).
- **Projet :** chaque capture annotée garde son image d'origine et ses objets en JSON dans `~/Library/Application Support/com.skstudio.nff/projects/<nom>/`, enregistrés à chaque changement ; elle se rouvre avec ses objets modifiables.
- **Accessibilité :** VoiceOver lit la toile comme une image décrite (« Capture annotée, 10 objets, sélection : flèche, recadrée ») ; chaque bouton a un libellé.
- **Plus tard :** flèche courbe et pointe réglable, coins arrondis, fond du texte, recadrage à proportions fixes, export JPEG ou HEIC.

## Stockage, réglages et confidentialité

Les captures restent sur le Mac : un dossier d'enregistrement visible pour l'utilisateur, et un historique interne pour retrouver ou reprendre une capture.

**Stockage**

- Captures enregistrées dans `~/Pictures/NFF/` (dossier réglable), nom par défaut `NFF 2026-11-28 à 22.15.03.png` (modèle réglable).
- Historique dans `~/Library/Application Support/com.skstudio.nff/` : base SQLite `history.sqlite` (date, mode, dimensions, fichier, endroit enregistré), copie de chaque image dans `history/`, et objets d'annotation en JSON dans `projects/`.
- Rétention de l'historique réglable sur une réglette à crans, comme dans NFP (aucun, 1, 3, 5, 7, 15, 30 jours par défaut, 1 an, sans limite), ou en jours avec « Autre durée… » ; appliquée au lancement, chaque heure et à chaque capture, sauf aux épinglées. Une durée plus courte qui effacerait des captures demande d'abord confirmation ; les fichiers enregistrés par l'utilisateur ne sont jamais supprimés.

**Réglages** (`NSUserDefaults`)

| Clé | Valeurs | Défaut |
| --- | --- | --- |
| `afterCapture` | vignette, copier, enregistrer, ouvrir l'éditeur, épingler, garder au premier plan, partager | vignette |
| `barClickLaunches` | un clic sur une icône de la barre lance le mode, ou le sélectionne seulement (comme ⌘⇧5) | lance |
| `shareService` | service de partage choisi dans la barre (AirDrop, Mail…), utilisé quand afterCapture vaut « partager » | aucun |
| `saveFolder` | chemin | ~/Pictures/NFF |
| `fileNameTemplate` | modèle avec date et heure | NFF {date} à {heure} |
| `exportScale` | 1×, 2× | 2× |
| `convertToSRGB` | booléen | vrai |
| `hideDesktopIcons` | booléen | faux |
| `freezeScreen` | booléen | vrai |
| `thumbnailCorner` | quatre coins | bas gauche |
| `thumbnailTimeoutS` | 0 (jamais) à 30 | 6 |
| `colorDefaultFormat` | HEX, RGB, CSS, HSL, SwiftUI, NSColor | HEX |
| `measureUnit` | points, pixels | points |
| `edgeTolerance` | 0 à 50 | 8 |
| `captureSound` | son système ou aucun | aucun |
| `barSize` | Fine, Standard, XL | Standard |
| `editorShowsHistory` | historique à gauche dans l'éditeur | oui |
| `scrollSpeed` | lente, normale, rapide | normale |
| `scrollMaxHeight` | 10 000, 20 000, 40 000 px | 20 000 px |
| `historyRetention` | aucun, 1, 3, 5, 7, 15 ou 30 jours, 1 an, sans limite (réglette à crans), ou un nombre de jours libre, de 1 à 3650 | 30 jours |
| `floatOpacity` | 100, 75, 50, 25 % | 100 % |
| `floatsInCaptures` | booléen | faux |
| `palettes` | palettes nommées (JSON) | aucune |

**Confidentialité**

- Mises à jour (`toolbox_kit::updates`) : l'app lit la liste de **ses propres** versions sur GitHub, à la demande (menu, Réglages) ou chaque jour si `checkUpdates` est coché (décoché par défaut), télécharge son DMG, vérifie la signature « SKStudio Dev » et le numéro, puis se remplace et se relance. Rien n'est envoyé sur l'utilisateur. Ni OFA ni les autres apps n'interviennent. Retiré d'une version App Store (feature `app-store`).
- Aucun autre accès réseau dans le MVP (le partage par lien homelab arrivera en v1.1, désactivé par défaut).
- OCR fait sur le Mac via Vision ; aucune image envoyée ailleurs.
- Les logs ne contiennent ni image ni texte reconnu.

## Architecture

Trois crates, comme NFM et NFP : la logique en Rust pur et testable, une couche macOS, un binaire qui assemble.

(Schéma dans la version en ligne : modes NFF · du raccourci au résultat)

Chaque raccourci lance un mode ; la capture passe par la vignette puis, au besoin, par l'éditeur, tandis que l'OCR, la pipette et la mesure déposent directement leur résultat dans le presse-papiers.

| Crate | Rôle | Dépendances principales |
| --- | --- | --- |
| `nff-core` | Détection des bords, formats et conversion de couleurs, contraste WCAG, modèle d'annotations (sérialisable), noms de fichiers, historique | `image`, `palette`, `serde`, `rusqlite` |
| `nff-macos` | Calques multi-écrans, captures ScreenCaptureKit, vignette, éditeur Core Graphics, `NSColorSampler`, OCR Vision, épingles | `objc2`, `objc2-app-kit`, `objc2-screen-capture-kit`, `objc2-vision`, `objc2-core-graphics`, `toolbox-kit` |
| `nff` (binaire) | `main`, délégué d'application, routage des raccourcis et des URL `nff://` | les deux précédents, `tracing` |

## Intégration à la boîte à outils et au lanceur

NFF respecte le même contrat que NFM et NFP : une app indépendante, que le futur lanceur sait retrouver et piloter.

- **Dépôt :** `toolbox/apps/nff`, avec ses crates `nff-core`, `nff-macos` et `nff`.
- **Code partagé :** barre des menus, Réglages, enregistreur de raccourci, raccourcis globaux, login item et permissions viennent de `crates/toolbox-kit`. Ce que NFF ajoute de réutilisable (calque plein écran multi-écrans, utilitaires de couleur) y va aussi.
- **Identité :** bundle `com.skstudio.nff`, clés Info.plist `ToolboxModule`, `ToolboxDisplayName` = « NFF », `ToolboxSummary`.
- **Pilotage par URL :** `nff://capture/area`, `nff://capture/window`, `nff://capture/screen`, `nff://capture/scroll`, `nff://ocr`, `nff://color`, `nff://measure`, `nff://history`, `nff://colors`, `nff://settings`.
- **Icône de barre des menus masquable**, comme les autres apps.
- **Avec NFP :** les captures, couleurs et dimensions copiées arrivent dans l'historique de NFP ; une couleur y apparaît avec sa pastille.
- **Avec NFM :** utilitaires de couleur et de contraste partagés via `toolbox-kit` (le même code calcule la lisibilité du bouton Rejoindre).

## Jalons et critères d'acceptation

Livraison en sept jalons (la capture défilante, prévue en v1.1, est avancée en J7). Pipette et mesure arrivent tôt : elles sont simples et servent tous les jours ; l'éditeur vient en dernier.

| Jalon | Livrable | Critère d'acceptation |
| --- | --- | --- |
| J1 — Squelette | App barre des menus signée, raccourcis globaux (registre partagé avec OFA), couleur d'accentuation commune dans toolbox-kit, barre de capture ⌃⇧1 et son menu Options, Réglages Raccourcis | Chaque raccourci déclenche son mode, même quand NFF est en arrière-plan |
| J2 — Pipette | `NSColorSampler`, formats, conversion sRGB (ou Display P3 au choix), panneau des formats, historique ; palettes nommées et contraste WCAG au J6 | La couleur d'un bouton système bleu donne le même HEX que le Colorimètre numérique de macOS réglé en sRGB |
| J3 — Captures | Zone, fenêtre (⌥ au clic : sans ombre), plein écran, vignette (enregistrée en disparaissant, comme macOS ; délai réglable), copier, enregistrer, partager | Une capture de zone sur l'écran externe produit un PNG 2× aux bonnes dimensions en moins de 300 ms |
| J4 — Mesure et OCR | Écran figé, détection des bords, mesure à la main ajustable aux flèches, distances (⇧), OCR Vision (français et anglais), onglet Mesure | Un bouton de 240 × 44 pt est mesuré exactement ; un paragraphe capturé en OCR est copié sans faute |
| J5 — Éditeur | Outils d'annotation (10), annuler/rétablir, export PNG ou presse-papiers, projets rouverts par ⌃⇧L | Une capture annotée de 10 objets s'exporte, puis se rouvre depuis l'historique avec ses objets modifiables |
| J6 — Finition | Épingle, historique, palettes et contraste WCAG, icônes du bureau masquées, tous les Réglages | Après redémarrage du Mac, NFF tourne et chaque réglage est respecté |
| J7 — Capture défilante | Zone qui défile toute seule, assemblage, arrêt automatique ou ⎋ / clic, bandes fixes gardées une fois, vitesse et hauteur maximale réglables | Une longue page web est capturée de haut en bas sans ligne répétée ni manquante ; son en-tête fixe n'apparaît qu'une fois |

**Scénarios à tester à la main avant de clore le J6**

- [ ] Capture d'une fenêtre à moitié cachée : elle sort entière, avec son ombre.
- [ ] Capture pendant une vidéo en plein écran : le calque apparaît bien par-dessus.
- [ ] Mesure sur un dégradé : avec une tolérance plus haute, le cadre englobe tout le dégradé.
- [ ] Pipette sur l'écran externe sRGB puis sur l'écran Retina P3 : HEX cohérents.
- [ ] Flou appliqué puis export : le texte flouté est illisible dans le PNG.
- [ ] Mode sombre, Réduire les animations, VoiceOver sur la vignette et l'éditeur.

## Consignes pour l'agent Claude Code

Ce bloc est repris dans `apps/nff/CLAUDE.md` ; ce cahier des charges est en `apps/nff/SPEC.md` (convention du dépôt, comme NFM, NFP et OFA).

```markdown
# NFF — consignes agent

Spécification complète : docs/SPEC.md. En cas de doute, la spec gagne ; sinon, demande.

## Règles
- Rust stable, édition 2024. macOS 26 / Apple silicon uniquement.
- UI 100 % AppKit via objc2 / objc2-app-kit. Pas de Tauri, egui, iced, web view.
- Captures uniquement via ScreenCaptureKit (objc2-screen-capture-kit). Pas de CGWindowListCreateImage.
- Tout code macOS réutilisable va dans crates/toolbox-kit, pas dans nff-macos.
- Tout `unsafe` reste dans nff-macos ou toolbox-kit, chaque bloc avec un commentaire // SAFETY:.
- Appels AppKit sur le thread principal uniquement (MainThreadMarker).
- nff-core (détection des bords, formats de couleur, contraste, modèle d'annotations) ne dépend d'aucun framework Apple et compile sur Linux.
- Aucun accès réseau, sauf les mises à jour. Jamais d'image ni de texte reconnu dans les logs.
- Respecter le contrat boîte à outils de la spec (bundle id, clés Toolbox*, schéma nff://).

## Avant chaque commit
- cargo fmt --all
- cargo clippy --all-targets -- -D warnings
- cargo test -p nff-core

## Méthode
- Jalon par jalon (J1 à J6). Un jalon = une branche + un commit final.
- À la fin d'un jalon : lister ce que je dois vérifier à la main sur le Mac.
- Si une API manque dans objc2 : le signaler et proposer un repli avant d'écrire des bindings.
```
