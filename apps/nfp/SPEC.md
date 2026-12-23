# NFP — Never Forget a Paste : cahier des charges

28 novembre 2026 · Chris (SKStudio)

> Copie de travail. Source : https://claude.ai/artifact/WTKHY4x5umk3ANqNo9SuAU — en cas d'écart, mettre les deux à jour.

## Nom de l'app

Nom retenu : **NFP — Never Forget a Paste**. Il forme une paire évidente avec NFM (Never Forget Meeting) et aucune app de presse-papiers ne porte ce sigle sur l'App Store à ce jour (recherche du 28 novembre 2026).

| Candidat | Verdict | Raison |
| --- | --- | --- |
| ClipboardPlus | Écarté | Trop proche de noms existants ([PasteboardPlus](https://apps.apple.com/us/app/id1181368110), [CLIP+](https://apple.co/1hJep04)) |
| NLC — Never Lose a Copy | Écarté | « Never lose a copy again » est le slogan de [Paste](https://apps.apple.com/app/id967805235), repris aussi par [ClipKeepX](https://apps.apple.com/us/app/clipkeepx/id6760454556) |
| NFC — Never Forget a Copy | Écarté | Confusion immédiate avec la technologie sans contact NFC |
| NRT — Never ReType | Alternative | Libre et parlant, mais « NRT » évoque aussi « near real time » en informatique |
| **NFP — Never Forget a Paste** | **Retenu** | Même construction que NFM, aucun conflit trouvé côté apps |

Identité technique : bundle `com.skstudio.nfp`, dossier `apps/nfp`, schéma d'URL `nfp://`.

## Contexte et objectif

NFP remplace l'abonnement [Paste](https://apps.apple.com/app/id967805235) par une app perso, écrite en Rust, pour macOS uniquement. Sa mission : garder tout ce qui est copié, le retrouver en deux secondes au clavier, et le recoller directement dans l'app en cours.

- **Utilisateur :** une seule personne, sur un MacBook Pro M4 Pro (Apple silicon), macOS 26.
- **Forme :** l'app doit paraître native, comme si Apple l'avait livrée. Contrôles AppKit réels, pas de web view.
- **Technique :** tout le code applicatif en Rust ; frameworks Apple via les bindings `objc2`. Mêmes règles que NFM, et même crate partagé `toolbox-kit`.
- **Principe de réglage :** des valeurs par défaut sobres, et la plus grande personnalisation possible pour qui le souhaite.
- **Non-objectifs :** pas de version iOS, pas de synchronisation iCloud, pas de compte, pas de télémétrie.

## Périmètre fonctionnel

Le MVP couvre la boucle complète : capturer chaque copie, la retrouver, la recoller. Le reste attend la v1.1.

**MVP — obligatoire**

1. **Historique :** texte brut, texte riche (RTF, HTML), images, fichiers, liens et couleurs. Les doublons remontent en tête au lieu de s'empiler.
2. **Panneau d'historique** ouvert par un raccourci global (par défaut ⌘⇧V, modifiable), enregistré via l'API Carbon RegisterEventHotKey (binding minimal dans toolbox-kit) : aucune permission requise, et la touche n'atteint pas l'app en cours.
3. **Recherche instantanée** : on tape, la liste se filtre. Filtres par type (texte, image, lien, fichier, couleur) et par app d'origine.
4. **Coller dans l'app active** avec ↩, ou en texte brut avec ⌥↩.
5. **Épingles et tableaux** (pinboards) : des collections nommées et colorées pour ce qu'on réutilise souvent, jamais purgées.
6. **Confidentialité** : ignorer les mots de passe, exclure des apps, mettre la capture en pause, masquer NFP des partages d'écran.
7. **Rétention réglable** : 12 heures, 1 jour, 7 jours, 30 jours, 1 an ou illimitée, choisie sur un curseur à crans.
8. **Icône de barre des menus** et **fenêtre Réglages** (Général, Raccourcis, Tableaux, Confidentialité).

**v1.1 — plus tard**

- Texte extrait des images copiées (OCR via Vision), cherchable.
- Transformations au collage : majuscules, minuscules, espaces nettoyés, JSON formaté.
- Extraits réutilisables avec variables (date, heure, contenu du presse-papiers).
- Actions Raccourcis (app Shortcuts) : récupérer le N-ième élément, ajouter à un tableau.
- Synchronisation chiffrée de bout en bout entre Mac via le homelab.

**Hors périmètre**

- Version iOS, clavier iOS, iCloud.
- Partage de tableaux avec d'autres personnes.

## Exigences UX/UI natives macOS

Le panneau d'historique est le cœur de l'app : il apparaît au raccourci, se pilote entièrement au clavier, et disparaît dès qu'on a collé.

**Panneau d'historique**

- Fenêtre `NSPanel` flottante et **non activante** : l'app dans laquelle on travaille reste au premier plan, ce qui permet d'y coller ensuite.
- Fond en matériau système (Liquid Glass sur macOS 26, sinon `NSVisualEffectView`), coins arrondis, ombre système.
- **Fond au choix** dans les Réglages (« Fond du bandeau ») : verre dépoli (par défaut), verre clair, ou transparent. Sans verre dépoli, les cartes sont plus opaques et les barres reposent sur une plaque, pour rester lisibles. En transparent, cartes et barres flottent sur l'écran, cernées d'un filet ; un clic entre les cartes ferme le bandeau.
- **Disposition au choix** dans les Réglages : bandeau de cartes en bas de l'écran actif (par défaut), ou liste verticale près du curseur.
- **Carte d'un élément :** icône et nom de l'app d'origine, type, « il y a 3 min » ; aperçu du contenu (texte tronqué, miniature d'image, domaine et adresse d'un lien (titre et image de la page, sauf option décochée), pastille et code d'une couleur, icône et nom d'un fichier).
- **Tableaux** en onglets en haut du panneau : Historique, puis chaque tableau avec sa couleur.

**Clavier**

| Touche | Action |
| --- | --- |
| Saisie de texte | Filtre la liste |
| ← → (ou ↑ ↓ en liste) | Naviguer |
| ↩ | Coller dans l'app active |
| ⌥↩ | Coller en texte brut |
| ⌘1 à ⌘9 | Coller directement l'élément 1 à 9 |
| Espace (recherche vide), ⌘Y | Aperçu Quick Look, qui suit la sélection ; ⎋ le ferme d'abord |
| ⌘P | Épingler dans un tableau |
| ⌘R | Renommer la tuile : son nom remplace celui de l'app en haut de la carte, et la recherche le trouve (vide : retour au nom de l'app). Aussi au clic droit, « Renommer… » |
| ⌘⌫ | Retirer du tableau affiché, ou supprimer de l'historique (⌫ seul efface la recherche) |
| ⌘[ et ⌘] | Tableau précédent / suivant |
| ⎋ | Fermer |

**Barre des menus et Réglages**

- Icône SF Symbol template (ex. `list.clipboard`) ; icône estompée quand la capture est en pause.
- Menu : Ouvrir l'historique, les 5 derniers éléments (un clic colle dans l'app active, ⌥-clic dans l'autre format, brut ou mis en forme), Mettre en pause (5 min, 15 min, 30 min, 1 h, jusqu'à reprise ; la pause est mémorisée), Vider l'historique… (les tableaux sont conservés), Réglages…, Quitter.
- Fenêtre Réglages à onglets en barre d'outils, même style que celle de NFM (fournie par `toolbox-kit`).

**Accessibilité et langue**

- Mode sombre, couleur d'accent, taille de texte et « Réduire les animations » respectés.
- Chaque carte a un libellé VoiceOver (nom donné s'il y en a un, type, app d'origine, début du contenu).
- Interface en français, chaînes centralisées.

## Capture du presse-papiers

macOS ne prévient pas quand le presse-papiers change : NFP compare `NSPasteboard.changeCount` toutes les 150 ms (intervalle réglable de 100 à 1 000 ms ; à 300 ms, une rafale de 5 copies en moins d'une seconde en perd une) et lit le contenu seulement quand ce compteur bouge.

**Types conservés** (tous les formats présents sont gardés, pour recoller à l'identique)

| Type | Identifiants pasteboard | Aperçu |
| --- | --- | --- |
| Texte brut | `public.utf8-plain-text` | Début du texte |
| Texte riche | `public.rtf`, `public.html` | Texte mis en forme |
| Image | `public.png`, `public.tiff` | Miniature |
| Fichier | `public.file-url` | Icône et nom |
| Lien | `public.url` ou texte qui est une URL | Domaine et adresse ; titre et image de la page, sauf option décochée |
| Couleur | `com.apple.cocoa.pasteboard.color` ou texte `#RRGGBB` | Pastille et code |

**Ce qui n'est jamais enregistré**

- Contenus marqués selon la convention [nspasteboard.org](http://nspasteboard.org) : `org.nspasteboard.ConcealedType` (mots de passe), `TransientType` et `AutoGeneratedType`.
- Copies faites dans une app exclue. Par défaut : Mots de passe d'Apple, Trousseau d'accès, 1Password, Bitwarden. Liste modifiable par identifiant d'app.
- Ce qui ressemble à un mot de passe (`nfp-core::secret`), sauf option décochée. Les extensions de navigateur des coffres copient par le navigateur, sans marqueur : restent l'allure du texte (un seul mot qui mêle les sortes de caractères) et l'effacement. Ni les adresses, chemins, empreintes, numéros, noms de code, ni les codes à 6 chiffres ne sont concernés. Le tri ne peut pas être parfait ; les Réglages le disent.
- **Copie effacée par son coffre** : si le presse-papiers est vidé dans les 5 minutes qui suivent une copie (texte court d'une ligne), et sans autre copie entre-temps, l'élément est supprimé de l'historique, sauf s'il est nommé ou épinglé. Option décochable.
- Tout pendant une pause de la capture.
- Les éléments de plus de 20 Mo (seuil réglable).
- Les écritures de NFP lui-même quand il colle (il note le `changeCount` qu'il produit et l'ignore).

**App d'origine :** l'app au premier plan au moment du changement (`NSWorkspace.frontmostApplication`). C'est une approximation suffisante pour les filtres et les exclusions.

## Stockage, recherche, réglages et confidentialité

Tout est stocké localement dans une base SQLite, et rien ne quitte le Mac.

**Stockage**

- Dossier : `~/Library/Application Support/com.skstudio.nfp/`.
- Base `nfp.sqlite` (crate `rusqlite`, SQLite embarqué) : tables `items` (un élément, son app d'origine, ses dates, son empreinte), `item_formats` (chaque format brut), `pinboards` et `pinboard_items`.
- Images et gros contenus dans `blobs/`, avec une miniature précalculée pour le panneau.
- Doublons : empreinte SHA-256 du contenu ; une copie identique remet l'élément existant en tête.
- Purge selon la rétention au lancement puis une fois par jour ; les éléments épinglés ne sont jamais purgés.

**Recherche**

- Index plein texte SQLite FTS5 sur le texte, les noms de fichiers, les URL et les noms d'app.
- Objectif : résultats affichés en moins de 50 ms sur 10 000 éléments.

**Réglages** (`NSUserDefaults`)

| Clé | Valeurs | Défaut |
| --- | --- | --- |
| `openShortcut` | combinaison de touches | ⌘⇧V |
| `layout` | bandeau en bas, liste près du curseur | bandeau |
| `retention` | 12 h, 1 j, 7 j, 30 j, 1 an, illimitée (curseur à crans) | 30 j |
| `pasteDirectly` | coller dans l'app active, ou copier seulement | coller |
| `pasteAsPlainTextByDefault` | booléen | faux |
| `pollIntervalMs` | 100 à 1 000 | 150 |
| `maxItemSizeMB` | 1 à 200 | 20 |
| `excludedApps` | liste d'identifiants d'app | voir Capture |
| `panelBackground` | verre dépoli, verre clair, transparent (`frosted`, `clear`, `none`) | verre dépoli |
| `hideFromScreenSharing` | booléen | vrai |
| `ignorePasswords` | ignorer ce qui ressemble à un mot de passe | vrai |
| `forgetClearedCopies` | oublier une copie que son coffre efface du presse-papiers | vrai |
| `linkPreviews` | charger le titre et l'image des pages web (seul accès réseau, avec les mises à jour) | vrai |
| `soundOnCopy` | son système ou aucun | aucun |
| `whatsNewAfterUpdate` | montrer la fenêtre « Nouveautés » après une mise à jour | vrai |
| `spaceOpensQuickLook` | Espace ouvre l'aperçu quand la recherche est vide (⌘Y marche toujours) | vrai |

**Nouveautés**

- Au premier lancement d'une version qui apporte des fonctions, une petite fenêtre les présente : une page par fonction, avec une capture d'écran. Elle ne prend pas le clavier à l'app active et n'apparaît pas à la première installation.
- Elle se rouvre par le menu (« Nouveautés de NFP… ») et par Réglages → Général, où l'on peut aussi la désactiver.

**Confidentialité**

- Masquer NFP des partages et enregistrements d'écran : `sharingType = .none` sur ses fenêtres.
- Mises à jour (`toolbox_kit::updates`) : l'app lit la liste de **ses propres** versions sur GitHub, à la demande (menu, Réglages) ou chaque jour si `checkUpdates` est coché (décoché par défaut), télécharge son DMG, vérifie la signature « SKStudio Dev » et le numéro, puis se remplace et se relance. Rien n'est envoyé sur l'utilisateur. Ni OFA ni les autres apps n'interviennent. Retiré d'une version App Store (feature `app-store`).
- Aucune télémétrie, aucun autre accès réseau sauf l'aperçu des liens, coché par défaut et décochable ; les logs ne contiennent jamais le contenu copié.
- **Aperçu des liens** (Réglages → Confidentialité) : NFP lit la page par LinkPresentation, comme Messages, et garde son titre et une image réduite (à défaut, l'icône du site) dans la base locale, avec le lien : ils sont effacés en même temps que lui, et tous quand on décoche l'option.
  - Seuls les liens **visibles** dans le bandeau ouvert sont chargés, jamais au moment de la copie ; trois à la fois, une seule fois par lien (nouvel essai 30 min après un échec).
  - Jamais chargés (`nfp-core::link::previewable`) : adresses autres que `https`, adresses IP, réseau local, identifiants dans l'adresse, et tout ce qui ressemble à un code secret ou à un lien à usage unique (jeton, réinitialisation, invitation, désinscription…). Ce tri est prudent mais ne peut pas être parfait ; les Réglages le disent.
- « Vider l'historique… » demande confirmation et efface aussi les fichiers de `blobs/`.

## Coller dans l'app active

Coller pour de vrai demande la permission « Accessibilité » : NFP place l'élément dans le presse-papiers, puis simule ⌘V dans l'app au premier plan.

1. L'utilisateur valide un élément (↩, ⌥↩, ⌘1–9).
2. NFP écrit tous ses formats dans `NSPasteboard.general` (ou seulement le texte brut pour ⌥↩) et mémorise le nouveau `changeCount` pour ne pas le recapturer.
3. Le panneau se ferme ; comme il est non activant, l'app de travail est toujours au premier plan.
4. NFP envoie ⌘V via `CGEventPost` (touche V avec le modificateur Commande).

**Permission**

- Au premier collage, demande via `AXIsProcessTrustedWithOptions` avec l'invite système, puis lien vers Réglages Système → Confidentialité → Accessibilité.
- Sans la permission : l'élément est seulement copié, et un bandeau discret indique « Copié — faites ⌘V ».
- Réglage `pasteDirectly` : « Coller dans l'app active » (défaut) ou « Copier seulement », pour qui préfère faire ⌘V lui-même. L'onglet Général montre l'état de la permission et un bouton vers Réglages Système.
- Comme pour NFM, une signature de code stable est indispensable : sans elle, macOS retire la permission à chaque recompilation.

## Architecture

Trois crates, comme NFM : la logique en Rust pur et testable, une couche macOS fine, un binaire qui assemble.

Flux : la surveillance lit le presse-papiers, les filtres écartent ce qui ne doit pas être gardé, la base indexe le reste ; le panneau sert à retrouver un élément, et le collage le renvoie dans l'app de travail.

| Crate | Rôle | Dépendances principales |
| --- | --- | --- |
| `nfp-core` | Modèles, détection des types (URL, couleur), filtres, dédoublonnage, requêtes de recherche, rétention | `rusqlite` (bundled, FTS5), `sha2`, `url`, `regex` |
| `nfp-macos` | Surveillance du pasteboard, panneau et cartes, aperçus, collage (`CGEventPost`), exclusions par app | `objc2`, `objc2-app-kit`, `objc2-core-graphics`, `objc2-quick-look-ui`, `toolbox-kit` |
| `nfp` (binaire) | `main`, délégué d'application, câblage | les deux précédents, `tracing` |

## Intégration à la boîte à outils et au lanceur

NFP respecte le même contrat que NFM : une app indépendante, que le futur lanceur sait retrouver et piloter.

- **Dépôt :** `toolbox/apps/nfp`, avec ses crates `nfp-core` (Rust pur : modèles, filtres, détection des types, recherche), `nfp-macos` (pasteboard, panneau, collage) et `nfp` (binaire).
- **Code partagé :** barre des menus, fenêtre Réglages, raccourcis globaux, lancement à l'ouverture de session et demandes de permissions viennent de `crates/toolbox-kit`. Ce que NFP ajoute de réutilisable (enregistreur de raccourci, panneau non activant) y va aussi.
- **Identité :** bundle `com.skstudio.nfp`, clés Info.plist `ToolboxModule`, `ToolboxDisplayName` = « NFP », `ToolboxSummary`.
- **Pilotage par URL :** `nfp://open`, `nfp://pause` (jusqu'à reprise) ou `nfp://pause?minutes=15` (1 à 1 440 min), `nfp://resume`, `nfp://settings`.
- **Icône de barre des menus masquable**, comme NFM : le raccourci global et le lanceur suffisent.
- **Avec les autres outils :** les couleurs copiées par la pipette de ScreenShotPlus apparaissent avec leur pastille ; ses captures copiées arrivent dans l'historique comme n'importe quelle image.

## Jalons et critères d'acceptation

Livraison en cinq jalons, chacun utilisable et commité avant de passer au suivant.

| Jalon | Livrable | Critère d'acceptation |
| --- | --- | --- |
| J1 — Squelette | App barre des menus signée, basée sur `toolbox-kit` | L'icône apparaît, pas d'icône dans le Dock, ⌘Q quitte |
| J2 — Capture | Surveillance du presse-papiers, base SQLite, exclusions | 100 copies variées (texte, image, fichier) sont toutes en base ; un mot de passe copié depuis 1Password n'y est pas |
| J3 — Panneau | Panneau non activant, recherche FTS5, aperçus | ⌘⇧V ouvre le panneau en moins de 150 ms ; la recherche répond en moins de 50 ms sur 10 000 éléments |
| J4 — Collage | Permission Accessibilité, ↩, ⌥↩, ⌘1–9 | Un élément se colle dans Pages, Terminal et Safari sans changer d'app ; le collage n'ajoute pas de doublon |
| J5 — Finition | Tableaux, rétention, pause, Réglages, masquage au partage d'écran | Après redémarrage du Mac, NFP tourne, l'historique est intact, la purge respecte la rétention |

**Scénarios à tester à la main avant de clore le J5**

- [ ] Copier 5 éléments en moins d'une seconde : les 5 sont capturés.
- [ ] Copier une image de 15 Mo puis une de 30 Mo : la première est gardée, la seconde ignorée.
- [ ] Coller en texte brut un extrait copié depuis une page web : aucune mise en forme.
- [ ] Partage d'écran dans Teams : le panneau n'apparaît pas dans le flux.
- [ ] Pause d'une heure : rien n'est capturé, l'icône est estompée, la capture reprend seule.
- [ ] Mode sombre, Réduire les animations, VoiceOver sur les cartes.

## Consignes pour l'agent Claude Code

Voir `apps/nfp/CLAUDE.md` (règles propres à NFP) et `CLAUDE.md` à la racine (règles communes à toutes les apps).
