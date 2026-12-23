# NFM — Never Forget Meeting : cahier des charges

27 novembre 2026 · Chris (SKStudio)

> Copie de travail. Source : https://claude.ai/artifact/5UhWBjREjxkcBQ27pHCWVw — en cas d'écart, mettre les deux à jour.

## Contexte et objectif

NFM (Never Forget Meeting) remplace l'abonnement In Your Face par une app perso, écrite en Rust, pour macOS uniquement. Son unique mission : rendre impossible de rater une réunion, grâce à une alerte plein écran qui interrompt le travail au bon moment.

- **Utilisateur :** une seule personne, sur un MacBook Pro M4 Pro (Apple silicon), macOS 26 Tahoe.
- **Exigence de forme :** l'app doit paraître native, comme si Apple l'avait livrée avec le système. Contrôles AppKit réels, pas de web view, pas d'interface dessinée à la main.
- **Exigence technique :** tout le code applicatif est en Rust ; l'accès aux frameworks Apple passe par les bindings `objc2`.
- **Non-objectifs :** pas de Windows, pas d'iOS, pas de compte, pas de serveur, pas de télémétrie.

## Périmètre fonctionnel

Le MVP couvre la boucle complète : lire l'agenda, alerter en plein écran, rejoindre la visio en un clic. Tout le reste attend la v1.1.

**MVP — obligatoire**

1. **Source d'agenda :** les agendas de l'app Calendrier de macOS via EventKit (iCloud, Google, Exchange déjà ajoutés dans Réglages Système → Comptes Internet). Aucune connexion OAuth directe.
2. **Planification :** une alerte par événement à venir, X minutes avant le début (réglable : 0, 1, 2, 5, 10). Recalcul à chaque modification de l'agenda, au réveil de la machine et à minuit.
3. **Alerte plein écran :** sur tous les écrans connectés, par-dessus toutes les apps, y compris en plein écran et sur tous les Spaces.
4. **Actions dans l'alerte :** Rejoindre (si un lien de visio est détecté), Me rappeler dans 1 min / 5 min / à l'heure du début, Ignorer.
5. **Icône de barre des menus :** prochaine réunion avec compte à rebours, liste du jour, Rejoindre depuis le menu, Réglages…, Quitter.
6. **Filtres :** exclure les événements « toute la journée », les événements refusés, et les agendas décochés dans les réglages.
7. **Fenêtre Réglages :** agendas suivis, délai d'alerte, son, lancement à l'ouverture de session, et personnalisation facultative de chaque agenda (nom, couleur, son, délai).
8. **Alerte de test** depuis le menu, pour vérifier le rendu sans attendre une vraie réunion.

**v1.1 — plus tard**

- Rappels Apple (EventKit Reminders) avec date et heure.
- Plusieurs alertes par événement (ex. 5 min + au début).
- Widget macOS et raccourci clavier global « rejoindre la prochaine réunion ».
- Option par agenda « ignorer les événements sans participants ».

**Hors périmètre**

- Création ou modification d'événements : NFM lit l'agenda, il n'écrit jamais dedans.
- Synchronisation, compte en ligne, version iOS.

## Exigences UX/UI natives macOS

Règle d'or : si un élément existe dans AppKit, on l'utilise tel quel plutôt que de le redessiner. La référence est le [Human Interface Guidelines d'Apple](https://developer.apple.com/design/human-interface-guidelines/).

**App en barre des menus**

- `LSUIElement = true` : pas d'icône dans le Dock, pas de menu d'app.
- Icône de barre des menus en SF Symbol « template » (ex. `calendar.badge.clock`), qui suit automatiquement clair/sombre.
- Titre optionnel à côté de l'icône : « dans 12 min » quand une réunion approche (moins de 60 min).
- Menu en `NSMenu` standard : sections, séparateurs, raccourcis ⌘ (⌘Q, ⌘,).

**Alerte plein écran**

- Fond en matériau système flou : `NSGlassEffectView` (Liquid Glass, macOS 26) si les bindings l'exposent, sinon `NSVisualEffectView` avec le matériau `.fullScreenUI`.
- Contenu centré, typographie système (SF Pro) : titre de la réunion en très grand, puis heure et « commence dans 1 min », pastille à la couleur de l'agenda, lieu.
- Lien de la réunion, celui que le bouton ouvre, affiché où qu'il soit dans l'invitation (URL, lieu ou notes), sur une ligne coupée au milieu s'il est long. Un clic le copie (pour le partager, ou l'ouvrir dans un autre navigateur), « Lien copié » le confirme et l'alerte reste ouverte. Le lieu n'est pas répété s'il n'est que ce lien. Se désactive dans Général → « Afficher le lien de la réunion, à copier d'un clic ».
- Bouton principal « Rejoindre » rempli avec la couleur de l'agenda de la réunion : celle choisie dans NFM si l'utilisateur l'a personnalisée, sinon celle de l'app Calendrier (`EKCalendar.color`), pour savoir d'un coup d'œil de quel agenda elle vient. Texte et icône du bouton en noir ou en blanc selon la luminance de cette couleur (contraste ≥ 4,5:1). Boutons secondaires standards. Icônes SF Symbols (`video.fill`, `clock.arrow.circlepath`, `xmark`).
- Clavier : ↩ Rejoindre, ⎋ Ignorer, R pour reporter de 1 min.
- Animation d'apparition courte (fondu ~200 ms) ; aucune animation si « Réduire les animations » est actif.
- Son personnalisable : liste construite au lancement à partir des sons de macOS (`/System/Library/Sounds`) et des sons de l'utilisateur (`~/Library/Sounds`), plus « Aucun ». Bouton ▶ pour écouter le son dans les Réglages ; lecture via `NSSound`.

**Fenêtre Réglages**

- Fenêtre standard à onglets en barre d'outils (Général, Agendas), comme les Réglages des apps Apple, ouverte par ⌘,.
- Agendas listés par compte avec case à cocher et pastille de couleur. Par défaut, tout est hérité (nom et couleur de Calendrier, son et délai de l'onglet Général). Un bouton « Personnaliser » par agenda déplie, au choix de l'utilisateur : nom affiché, couleur (celle de Calendrier ou une couleur au choix via le sélecteur de couleurs macOS), son avec écoute, délai d'alerte, et « Rétablir » pour revenir aux valeurs héritées. Dans le menu de la barre des menus, chaque réunion porte la même pastille, et son icône de visio est teintée de cette couleur.

**Accessibilité et langue**

- Mode sombre, couleur d'accent et taille de texte système respectés, sans code spécifique.
- Libellés VoiceOver sur tous les boutons icônes.
- Interface en français ; chaînes centralisées pour pouvoir ajouter l'anglais.

## Architecture technique

Un workspace Cargo à trois crates par app : la logique métier en Rust pur et testable, une couche macOS fine, un binaire qui assemble le tout.

| Crate | Rôle | Dépendances principales |
| --- | --- | --- |
| `nfm-core` | Modèles (`Meeting`, `Alert`), planificateur, filtres, détection des liens, état des reports | `regex`, `jiff` ou `chrono`, `url`, `percent-encoding` |
| `nfm-macos` | Délégué d'application, adaptateur EventKit, barre des menus, alerte plein écran, Réglages, sons, login item | `objc2`, `objc2-foundation`, `objc2-app-kit`, `objc2-event-kit`, `objc2-service-management`, `block2` |
| `nfm` (binaire) | `main`, initialisation des logs, appel de `nfm_macos::run()` | `nfm-macos`, `tracing` |

Flux : l'agenda (EventKit) alimente le planificateur, qui arme un seul minuteur ; à l'échéance, l'alerte plein écran débouche sur trois actions — Rejoindre (ouvre le lien de visio), Reporter (relance le minuteur), Ignorer.

**Fenêtre d'alerte**

- Un `NSPanel` sans bordure par `NSScreen`, à la taille de l'écran.
- Niveau de fenêtre au-dessus des apps en plein écran (`NSScreenSaverWindowLevel` ou équivalent), `collectionBehavior` = `canJoinAllSpaces | fullScreenAuxiliary | stationary`.
- La fenêtre de l'écran principal devient key pour recevoir ↩ et ⎋, même si une autre app reste au premier plan (panneau non activant).

**Boucle de planification**

- Lecture des événements des prochaines 24 h via `predicateForEventsWithStartDate`.
- Un seul `NSTimer` visé sur la prochaine alerte, réarmé après chaque déclenchement.
- Recalcul sur `EKEventStoreChangedNotification`, `NSWorkspaceDidWakeNotification`, changement de jour et modification des réglages.

## Intégration future au lanceur

NFM est la première app d'une boîte à outils : chaque outil reste une app indépendante (son bundle, ses permissions, son lancement à l'ouverture de session), et un lanceur viendra plus tard les retrouver et les piloter. NFM doit donc respecter ce contrat dès le J1.

- **Dépôt unique :** un workspace Cargo `toolbox/` qui contient `crates/toolbox-kit` (code macOS partagé), `apps/nfm` (ses crates `nfm-core`, `nfm-macos`, `nfm`), puis plus tard `apps/clipboardplus` et `apps/launcher`.
- **Code partagé dans `toolbox-kit` :** icône de barre des menus, fenêtre Réglages à onglets, lancement à l'ouverture de session (`SMAppService`), liste et lecture des sons, utilitaires de couleur et de contraste. Rien de propre à NFM dedans.
- **Identité :** `CFBundleIdentifier` dans l'espace commun `com.skstudio.*` (développeur SKStudio), `com.skstudio.nfm`. Clés Info.plist supplémentaires lues par le lanceur : `ToolboxModule` = vrai, `ToolboxDisplayName` = « NFM », `ToolboxSummary` = une ligne de description.
- **Pilotage par URL :** schéma `nfm://` déclaré dans l'Info.plist, avec les actions `nfm://settings`, `nfm://test-alert` et `nfm://join-next`. Le lanceur s'en sert pour ouvrir les Réglages ou déclencher une action sans connaître le code de NFM.
- **Icône de barre des menus masquable :** réglage « Afficher l'icône dans la barre des menus » (vrai par défaut). Masquée, NFM continue d'alerter et reste joignable via le lanceur ou en rouvrant l'app, qui ouvre alors ses Réglages.
- **Détection par le lanceur :** il trouve les apps installées par leur identifiant de bundle et voit si elles tournent (`NSRunningApplication`) ; NFM n'a rien à exposer de plus.

## Données, réglages, permissions et confidentialité

NFM ne stocke presque rien : l'agenda reste la source de vérité, et rien ne quitte le Mac.

**Réglages** (persistés dans `NSUserDefaults`, natif macOS)

| Clé | Type | Défaut |
| --- | --- | --- |
| `alertLeadMinutes` | entier (0, 1, 2, 5, 10) | 1 |
| `enabledCalendarIds` | liste d'identifiants d'agenda | tous |
| `skipAllDay` | booléen | vrai |
| `skipDeclined` | booléen | vrai |
| `soundName` | nom d'un son système ou utilisateur, ou vide | Glass |
| `showCountdownInMenuBar` | booléen | vrai |
| `showLinkInAlert` | booléen | vrai |

Personnalisation par agenda : une clé `calendarOverrides`, dictionnaire indexé par identifiant d'agenda, avec les champs facultatifs `name`, `color`, `soundName` et `alertLeadMinutes`. Un champ absent signifie « hériter » de Calendrier ou de l'onglet Général ; « Rétablir » supprime l'entrée.

**État en mémoire uniquement**

- Alertes déjà affichées, reportées ou ignorées, indexées par identifiant d'occurrence (identifiant d'événement + date de début, pour gérer les récurrences).
- Après redémarrage de l'app, une réunion commencée depuis moins de 5 min déclenche encore son alerte.

**Permissions**

- Accès complet à l'agenda : `requestFullAccessToEventsWithCompletion` (macOS 14+), avec `NSCalendarsFullAccessUsageDescription` dans l'Info.plist.
- Si l'accès est refusé : l'icône de menu passe en état d'avertissement et propose d'ouvrir Réglages Système → Confidentialité → Calendriers.
- Aucune autre permission (pas d'Accessibilité, pas d'enregistrement d'écran).

**Confidentialité**

- Mises à jour (`toolbox_kit::updates`) : l'app lit la liste de **ses propres** versions sur GitHub, à la demande (menu, Réglages) ou chaque jour si `checkUpdates` est coché (décoché par défaut), télécharge son DMG, vérifie la signature « SKStudio Dev » et le numéro, puis se remplace et se relance. Rien n'est envoyé sur l'utilisateur. Ni OFA ni les autres apps n'interviennent. Retiré d'une version App Store (feature `app-store`).
- Aucun autre accès réseau, aucune télémétrie, aucun fichier de log contenant des titres de réunion.
- Les logs (`os_log` ou `tracing`) n'écrivent que des identifiants et des horaires.

## Détection des liens de visio

Le bouton Rejoindre ouvre le premier lien de visio reconnu, cherché dans cet ordre : champ URL de l'événement, puis lieu, puis notes. Sans lien de visio, le premier autre lien web (même ordre) donne un bouton « Ouvrir le lien » (↩), ouvert dans le navigateur. Sans aucun lien, le bouton n'apparaît pas.

| Service | Motif reconnu (regex, insensible à la casse) |
| --- | --- |
| Microsoft Teams | `teams.microsoft.com/l/meetup-join/…`, `teams.live.com/meet/…` |
| Zoom | `*.zoom.us/j/…`, `*.zoom.us/my/…` |
| Google Meet | `meet.google.com/xxx-xxxx-xxx` |
| Webex | `*.webex.com/meet/…`, `*.webex.com/…/j.php?…` |
| Whereby, Jitsi | `whereby.com/…`, `meet.jit.si/…` |
| FaceTime | `facetime.apple.com/join…` |

- Ouverture via `NSWorkspace.openURL` : macOS choisit l'app installée (Teams, Zoom) ou le navigateur par défaut.
- Les liens « Safe Links » d'Outlook (`safelinks.protection.outlook.com?url=…`) sont décodés pour retrouver l'URL réelle.
- Le module de détection est du Rust pur, sans dépendance macOS, et couvert par des tests unitaires (au moins un cas positif et un cas négatif par service).

## Packaging, signature et lancement

NFM est distribué en `.app` signé pour usage personnel ; la notarisation Apple n'est pas requise.

- **Bundle :** `NFM.app` construit par `scripts/bundle.sh nfm`, avec `Info.plist` (`CFBundleIdentifier` `com.skstudio.nfm`, `LSUIElement`, `NSCalendarsFullAccessUsageDescription`, version), icône `.icns`.
- **Architecture :** `aarch64-apple-darwin` uniquement.
- **Signature stable :** un certificat de signature de code auto-signé, créé une fois dans le Trousseau, et utilisé par `codesign` à chaque build. Sans identité stable, macOS redemande l'accès à l'agenda après chaque recompilation.
- **Lancement à l'ouverture de session :** `SMAppService.mainApp` (register/unregister), piloté depuis les Réglages.
- **Installation :** copie dans `/Applications` via `make install APP=nfm`.

## Jalons et critères d'acceptation

Livraison en cinq jalons, chacun utilisable et commité avant de passer au suivant.

| Jalon | Livrable | Critère d'acceptation |
| --- | --- | --- |
| J1 — Squelette | App barre des menus, `.app` signé, menu Quitter | L'icône apparaît, pas d'icône dans le Dock, ⌘Q quitte |
| J2 — Agenda | Permission EventKit, liste des réunions du jour dans le menu | Un événement créé dans Calendrier apparaît dans le menu en moins de 5 s |
| J3 — Alerte | Planificateur + alerte plein écran + alerte de test | L'alerte s'affiche sur les deux écrans, par-dessus une app en plein écran, à ±5 s de l'heure prévue |
| J4 — Actions | Rejoindre, reporter, ignorer, raccourcis clavier, détection des liens | Un lien Teams ouvre Teams ; un report de 1 min réaffiche l'alerte 60 s plus tard |
| J5 — Finition | Fenêtre Réglages, lancement à l'ouverture de session, son, filtres | Après redémarrage du Mac, NFM tourne et respecte les agendas décochés |

**Scénarios à tester à la main avant de clore le J5**

- [ ] Réunion qui commence pendant que le Mac est en veille : alerte au réveil si début depuis moins de 5 min.
- [ ] Réunion déplacée ou supprimée dans Calendrier : l'alerte suit ou disparaît.
- [ ] Occurrence d'une réunion récurrente : une alerte par occurrence, pas une seule.
- [ ] Deux réunions à la même heure : une alerte qui les liste, ou deux alertes successives.
- [ ] Branchement ou débranchement d'un écran pendant une alerte.
- [ ] Mode sombre, Réduire les animations, VoiceOver.

## Consignes pour l'agent Claude Code

Voir `CLAUDE.md` à la racine du dépôt (règles communes à toutes les apps).
