# NLF — Never Lose Focus : cahier des charges

Version 0.1 du 15 décembre 2026. Ce document fait foi pour l'agent. Les règles communes sont dans le `CLAUDE.md` racine.

## Contexte et objectif

NLF (Never Lose Focus) est un minuteur de concentration dans la barre des menus. Il enchaîne focus et pauses, reste discret, et rend visible le travail accompli : **chaque session de focus terminée donne une orange**, qui reste sur l'arbre de la semaine.

Pomodoro veut dire « tomate » ; dans une boîte à outils orange, la tomate devient une orange.

- **Place dans la boîte à outils :** app indépendante, pilotable par OFA, identifiant `com.skstudio.nlf`.
- **Plateforme :** celle de la boîte à outils (macOS 26 ou plus récent, Apple silicon).
- **Exigence de forme :** native, calme, utilisable entièrement au clavier.

### Inspirations

| Source | Ce qu'on retient | Ce qu'on ne reprend pas |
| --- | --- | --- |
| [Tomette](https://tomette.app/) | Usage dans la barre des menus, panneau compact, pause automatique, « +5 », une seule tâche à la fois | La règle graduée, la mise en page, les textes |
| [Forest](https://forestapp.cc/) | Voir les fruits de son travail | L'arbre qui meurt, les espèces à collectionner, le blocage d'apps, les illustrations |

On s'inspire du comportement visible. Aucun code, dessin, son ni texte de ces apps n'est repris.

### Principes

1. **Encourager sans punir.** Une session annulée ne donne pas de fruit, c'est tout : ni fruit pourri, ni reproche, ni série à ne pas casser.
2. **Le fruit est un souvenir, pas une monnaie.** Ni points, ni boutique, ni niveaux, ni classement.
3. **Le minuteur passe d'abord.** Le décor ne gêne jamais la lecture du temps, et se coupe d'un réglage.
4. **Une orange dit la vérité.** Elle correspond toujours à une session menée à son terme.

## Vocabulaire

| Terme | Sens |
| --- | --- |
| Session | Une période de focus. Seule une session terminée est enregistrée. |
| Orange | Une session terminée. Une session = une orange, même prolongée. |
| Cycle | Le nombre de sessions avant une longue pause (4 par défaut). |
| Branche | Les oranges du jour, dans le panneau. |
| Arbre | Les oranges de la semaine en cours. |
| Cagette | Les oranges d'une semaine passée. |
| Récolte | La fenêtre qui montre l'arbre et les cagettes. |

## Le minuteur

### États

| État | Ce qui se passe | Actions possibles |
| --- | --- | --- |
| Prêt | Rien ne tourne, la durée du prochain focus est affichée | Démarrer, changer la durée |
| Focus | Décompte en cours, le fruit mûrit | Pause, +5 min, Recommencer, Annuler |
| Focus en pause | Décompte arrêté, le fruit attend | Reprendre, +5 min, Recommencer, Annuler |
| Focus terminé | L'orange est enregistrée, la pause attend (seulement si elle ne démarre pas seule) | Commencer la pause, Passer, +5 min de focus |
| Pause courte ou longue | Décompte de la pause | Suspendre, Passer, +5 min de focus |
| Pause suspendue | Décompte de la pause arrêté | Reprendre, Passer, +5 min de focus |

La fin d'un focus ou d'une pause déclenche la **sonnerie**. Ce n'est pas un état du minuteur : le décompte suivant démarre pendant qu'elle retentit.

Pour éviter la confusion, les boutons disent « Pause » pour arrêter un focus et « Suspendre » pour arrêter une pause.

### Enchaînement

- **Fin d'un focus :** l'orange est enregistrée, la sonnerie retentit, la pause démarre seule.
- **Fin d'une pause :** la sonnerie retentit et NLF passe à l'état Prêt. Le focus suivant attend l'utilisateur.
- **Longue pause :** après la dernière session du cycle. Le cycle repart ensuite de zéro, même si la pause est passée.
- **Nouveau jour :** le cycle repart de zéro au premier focus lancé ce jour-là.
- **Passer une pause :** un nouveau focus démarre tout de suite.
- **Sans démarrage automatique de la pause :** NLF reste à l'état Focus terminé jusqu'à une action.
- **Avec démarrage automatique du focus :** il s'enchaîne à la fin de la pause, sauf si celle-ci s'est terminée pendant la veille.

### Prolonger (+5 min)

- **Pendant un focus :** ajoute 5 minutes au décompte, autant de fois que voulu, dans la limite de 180 minutes par session.
- **Après la fin (Focus terminé ou pause qui suit, même suspendue) :** rouvre la session qui vient de finir pour 5 minutes. La pause s'arrête, le temps de pause déjà pris n'est pas compté comme du focus, et l'orange existante est mise à jour à la fin : il n'y en a jamais deux. Si cette reprise est annulée, l'orange garde sa durée d'origine et NLF passe à Prêt.
- **Une session rouverte** ne compte pas deux fois dans le cycle. À sa nouvelle fin, une pause entière démarre, courte ou longue comme la première fois. « Recommencer » n'est pas proposé, et « +5 min » disparaît si l'orange a été supprimée entre-temps.
- **La pause grandit en proportion :** durée de la pause × focus effectué ÷ focus prévu au départ, arrondie à la minute. Exemple : 25 min prolongées à 30 donnent une pause de 6 min au lieu de 5.

### Annuler et recommencer

- **Annuler** arrête la session sans donner d'orange et revient à l'état Prêt.
- **Recommencer** remet le décompte au début, sans donner d'orange.
- Après 5 minutes de focus, ces deux boutons demandent un second clic (« Confirmer ») pendant 3 secondes, sans fenêtre d'alerte.

### Veille, fermeture et horloge

- **Veille du Mac :** le temps continue par défaut. Un réglage permet de mettre le focus en pause à l'endormissement.
- **Réveil après la fin d'un focus :** l'orange est datée de la fin réelle du décompte. La pause a commencé à ce moment-là ; si elle est finie aussi, NLF passe à Prêt. Une seule sonnerie au réveil, jamais deux.
- **App quittée ou plantée :** l'état est enregistré à chaque transition, puis chaque minute. Au lancement suivant, un focus interrompu revient **en pause**, au dernier temps enregistré. Le temps passé app fermée ne donne pas d'orange. Une pause interrompue, ou un focus terminé, revient à l'état Prêt ; le cycle est conservé.
- **Changement d'heure ou de fuseau :** sans effet sur un décompte en cours.

### Rythmes

| Rythme | Focus | Pause | Longue pause |
| --- | --- | --- | --- |
| Classique (défaut) | 25 min | 5 min | 15 min |
| Long | 50 min | 10 min | 30 min |
| Personnalisé | 1 à 120 min | 1 à 60 min | 1 à 60 min |

Changer de rythme n'affecte pas le décompte en cours. Une durée choisie dans le panneau, à la réglette ou au clavier, ne vaut que pour la session lancée dans la foulée. La durée du rythme (25 min par défaut) revient à chaque ouverture du panneau et après chaque session.

## La barre des menus

L'icône est une capsule avec le temps restant. Elle est monochrome et suit la barre des menus ; chaque état se reconnaît à sa forme, sans la couleur.

| État | Aspect |
| --- | --- |
| Prêt | Capsule en contour, durée du prochain focus (« 25 min ») |
| Focus | Capsule pleine, temps restant |
| Pause courte ou longue | Capsule en contour, tasse et temps restant |
| Focus terminé | Capsule en contour, coche |
| Focus en pause ou pause suspendue | Capsule en contour, deux barres et temps restant |
| Sonnerie | Capsule pleine, cloche |

- **Styles au choix :** capsule (défaut), fruit et temps, fruit seul, icône seule. Le fruit mûrit de la fleur à l'orange et reste monochrome.
- **Précision du temps :** minutes seules (défaut) ou minutes et secondes. En minutes seules, la dernière minute s'affiche en secondes.
- **Largeur fixe** pour un style donné : les icônes voisines ne bougent pas.
- **Clic :** ouvre ou ferme le panneau. **Clic droit ou ⌃-clic :** menu natif (Démarrer ou Pause, +5 min, Passer, Récolte, Réglages…, Quitter).
- **Icône masquée** (regroupée dans OFA) : le panneau s'ouvre en haut à droite de l'écran où se trouve la souris.

## Le panneau

Un panneau compact sous l'icône, qui ne prend pas la place de l'app de travail.

1. **Le décor :** la branche du jour, avec ses oranges et le fruit en cours de mûrissement.
2. **Le temps :** grand décompte à chiffres fixes et état en toutes lettres.
3. **La réglette**, à l'état Prêt seulement (la barre d'avancement la remplace ensuite) : une graduation par minute, de 1 à 120, qui défile sous un repère fixe. Elle part de la durée du rythme, marquée d'un point quand on s'en éloigne. On la fait glisser, on la fait défiler, ou on clique sur une graduation ; un double-clic revient à la durée du rythme. Chaque minute donne un cran au trackpad.
4. **Les actions :** un bouton principal (Démarrer, Pause ou Reprendre) et deux actions secondaires au plus ; le reste est dans le menu « … ».
5. **Le cycle :** « 2 sur 4 avant la longue pause ».
6. **La tâche :** intitulé, étapes faites, oranges obtenues.

La branche montre 8 oranges au plus, puis « +3 ». Pendant une pause, une suggestion remplace l'état (« Regardez au loin », « Levez-vous un instant »). Pendant une longue pause, le décor montre un verre de jus ; les oranges restent sur l'arbre.

### Clavier

| Touche | Action |
| --- | --- |
| Espace | Démarrer, mettre en pause, reprendre |
| Chiffres, puis ↩ | Saisir la durée du prochain focus, à l'état Prêt |
| ← → | Une minute de moins ou de plus, à l'état Prêt (5 minutes avec ⇧) |
| ⌫ | Revenir à la durée du rythme, à l'état Prêt |
| ⌘+ | +5 min |
| ⌘→ | Passer la pause |
| ⌘T | Modifier la tâche |
| ⌘R | Ouvrir la Récolte |
| ⌘, | Ouvrir les Réglages |
| ⎋ | Annuler la saisie en cours, sinon fermer le panneau |

Pendant la saisie d'un texte, Espace et les chiffres s'écrivent normalement.

**Raccourcis globaux**, inactifs tant que l'utilisateur ne les a pas choisis : ouvrir le panneau, démarrer ou mettre en pause. Ils passent par le registre commun de la boîte à outils, qui refuse les conflits.

## La tâche

- Une seule tâche à la fois, facultative : un intitulé et jusqu'à 5 étapes à cocher.
- L'orange revient à la tâche affichée **à la fin** de la session. Sans tâche, elle est « Sans intitulé ».
- « Terminer la tâche » la range et libère la place. Cocher la dernière étape ne la termine pas d'office.
- Les 10 dernières tâches sont proposées dans le menu de la tâche. En reprendre une, par ce menu ou en réécrivant son intitulé, continue son compte d'oranges. « Mettre de côté » libère la place sans terminer la tâche.
- À la saisie, ↩ valide et ⎋ annule ; après une étape, ↩ en ouvre une autre. Fermer le panneau garde ce qui est écrit.

NLF n'est pas un gestionnaire de tâches : ni échéances, ni projets, ni priorités.

## L'oranger et la récolte

### Mûrissement

| Part du focus effectuée | Fruit |
| --- | --- |
| 0 à 10 % | Bouton |
| 10 à 30 % | Fleur |
| 30 à 99 % | Petit fruit vert qui grossit et se colore |
| Session terminée | Orange mûre |

En pause, le fruit ne change pas. Après « +5 min », il ne rajeunit jamais : il garde son stade jusqu'à ce que l'avancement le rattrape.

La taille de l'orange dépend du focus effectué : petite sous 15 min, moyenne de 15 à 44 min, grande à partir de 45 min.

### Fenêtre Récolte

- **Cette semaine :** l'arbre entier. Chaque orange garde sa place : la position dépend de son rang dans la semaine, pas du hasard.
- **Au-delà de 40 oranges,** les suivantes vont dans un panier au pied de l'arbre, avec leur nombre.
- **Survol ou sélection au clavier :** tâche, date, heure et durée.
- **Clic droit :** changer la tâche, supprimer l'orange (avec ⌘Z tant que la fenêtre est ouverte).
- **Semaines passées :** une cagette par semaine, avec son nombre d'oranges et sa durée totale. Un clic l'ouvre.
- **Par tâche :** la liste des tâches de la période, avec oranges et durée. C'est la vue « qu'est-ce que mon temps a produit ? ».
- **Semaine vide :** un arbre en feuilles et « Votre première orange mûrira ici. ». Les semaines vides n'ont pas de cagette et ne sont pas signalées.

L'arbre change de semaine au premier jour de semaine choisi dans les Réglages (celui de macOS par défaut). Une session appartient au jour et à la semaine où elle **se termine**, dans le fuseau du moment.

### Décors

| Décor | Contenu |
| --- | --- |
| Oranger (défaut) | Tel que décrit ci-dessus |
| Sobre | Des points à la place des fruits, une grille à la place de l'arbre ; mêmes données, mêmes actions |

Le code sépare les données du dessin pour qu'un autre décor (par exemple une ville dont les fenêtres s'allument) s'ajoute plus tard sans toucher au minuteur. Changer de décor ne modifie jamais l'historique.

### Direction visuelle

- Dessin vectoriel original dans l'app, sans image importée, net à toutes les tailles, en clair et en sombre.
- Formes simples de la charte : aplats, blanc chaud, bleu nuit pour le tronc et les détails. Le vert est réservé au feuillage et aux fruits pas encore mûrs.
- Animations courtes : le fruit mûr, la chute dans la cagette. Avec « Réduire les animations », un simple changement d'image.
- **Icône de l'app (à dessiner) :** une tranche d'orange blanc chaud dont les quartiers forment un cadran, un seul quartier orange vif, aiguille et feuille bleu nuit, sur le socle orange commun.

## Sons et notifications

- **Sonnerie :** un son pour la fin du focus, un autre pour la fin de la pause, choisis parmi ceux de macOS et de l'utilisateur. Volume propre à NLF.
- **Durée :** un seul coup (défaut), ou répétée 5 secondes, 15 secondes ou jusqu'à une action.
- **Arrêt :** toute action dans NLF coupe la sonnerie.
- **Panneau à la fin du décompte** (activé par défaut) : il s'ouvre 10 secondes sans prendre le clavier, pour qu'une frappe en cours ailleurs ne déclenche rien. Il attend tant que la souris est dessus ; un clic dedans lui donne le clavier, et il se ferme alors comme d'habitude.
- **Notifications macOS :** désactivées par défaut. L'autorisation n'est demandée qu'à l'activation. L'intitulé de la tâche n'y figure pas.
- **Affichage flottant :** facultatif, désactivé par défaut. Petit décompte toujours visible, déplaçable, dont la place est mémorisée par écran.

## Réglages

Fenêtre commune de `toolbox-kit`, chaque réglage mémorisé dans NSUserDefaults.

| Onglet | Réglage | Défaut |
| --- | --- | --- |
| Général | Ouvrir à l'ouverture de session | Non |
| | Afficher l'icône dans la barre des menus | Oui |
| | Apparence et accentuation | Système |
| | Style de l'icône | Capsule |
| | Secondes dans la barre | Non |
| | Affichage flottant | Non |
| Rythme | Rythme et durées | Classique |
| | Sessions avant la longue pause (2 à 8, ou jamais) | 4 |
| | Démarrer la pause automatiquement | Oui |
| | Démarrer le focus automatiquement | Non |
| | Durée de « +5 » (1 à 15 min) | 5 min |
| | Allonger la pause après une prolongation | Oui |
| | Ouvrir le panneau à la fin du décompte | Oui |
| | Pendant la veille du Mac | Le temps continue |
| | Confirmer l'annulation après | 5 min |
| Récolte | Décor | Oranger |
| | Couleur des fruits (orange ou accentuation) | Orange |
| | Premier jour de la semaine | Système |
| | La journée commence à (0 h à 6 h) | 0 h |
| | Conserver l'historique (30 jours, 1 an, toujours) | Toujours |
| | Exporter en CSV, Effacer l'historique | — |
| Pauses et sons | Sons et volume | Deux sons de macOS, 70 % |
| | Durée de la sonnerie | Un coup |
| | Notifications macOS | Non |
| | Suggestions de pause, modifiables | Oui |
| Raccourcis | Ouvrir le panneau ; démarrer ou mettre en pause | Aucun |

Si la durée de « +5 » change, le bouton et le menu affichent la durée choisie. La limite de 180 minutes par session vaut toujours.

## Données et confidentialité

- **Dossier :** `~/Library/Application Support/com.skstudio.nlf/`, base SQLite `harvest.sqlite`.
- **Session :** début et fin (UTC), décalage horaire à la fin, jour local, durée prévue, durée effectuée, tâche.
- **Tâche :** intitulé, étapes, dates de création et de fin.
- **Mise à niveau :** avant de changer de format, la base est copiée à côté (`harvest-v1.sqlite`). Une version plus ancienne de NLF n'ouvre pas une base plus récente.
- **État en cours :** dans la même base. La fin d'un focus enregistre l'orange et le nouvel état dans **une seule transaction**, pour ne jamais perdre ni doubler une orange.
- **Sessions annulées :** jamais enregistrées.
- **Jour local figé :** il est calculé à l'enregistrement. Changer ensuite l'heure de début de journée ou voyager ne déplace pas les oranges passées. Changer le premier jour de la semaine regroupe les jours autrement, sans modifier les données.
- **Base illisible :** elle est mise de côté sous un autre nom, jamais effacée. Le minuteur reste utilisable et l'app signale le problème.
- **Aucun accès réseau,** aucun compte, aucune télémétrie.
- **Les intitulés de tâche restent dans NLF :** ni dans les logs, ni dans l'état publié pour OFA.
- **Permissions :** aucune, sauf les notifications si l'utilisateur les active.

## Architecture technique

| Crate | Rôle |
| --- | --- |
| `nlf-core` | Machine à états du minuteur, cycle, prolongation, mûrissement, jours et semaines, récolte, stockage SQLite, export. Rust pur, testé sur Linux. |
| `nlf-macos` | Panneau, Récolte, dessin des décors, Réglages, veille, notifications. |
| `nlf` | Binaire, `Info.plist`, entitlements, `NLF.icns`. |

- **Machine à états pure :** elle reçoit un événement et l'heure, et rend le nouvel état et les effets à exécuter (sonner, enregistrer, redessiner). Aucune horloge n'est lue dans `nlf-core` : tous les cas se testent sans attendre.
- **Échéance, pas compteur :** le temps restant se calcule depuis une échéance ; un tic en retard ne fausse rien.
- **Deux horloges :** les durées suivent `CLOCK_MONOTONIC`, qui avance pendant la veille sur macOS. `std::time::Instant` ne convient pas, car il s'arrête en veille. L'heure civile ne sert qu'à dater.
- **Tics :** un par seconde seulement si des secondes sont visibles, un par minute sinon, aucun à l'état Prêt. Un minuteur séparé vise l'échéance.
- **Stockage :** `rusqlite`, comme NFP et NFF.

### Ajouts à `toolbox-kit`

À faire dans des commits séparés, avant ceux de NLF. Vérifié dans le code le 15 décembre 2026 :

| Besoin | Existant | Ajout |
| --- | --- | --- |
| Panneau sous l'icône | `MenuBarIcon` n'ouvre qu'un `NSMenu` ; `FloatingPanel` existe | Fait en J1 : `set_click`, `pop_up`, `screen_frame` |
| Volume des sons (J2) | `sounds::play` sans volume | Lecture avec volume, arrêt |
| Temps pendant la veille | `system::after` (NSTimer) | Fait en J1 : `system::continuous_millis`, `system::utc_offset` |
| Notifications | Rien | Crate `objc2-user-notifications`, à valider avant J5 avec la signature « SKStudio Dev » |

### Contrat avec OFA

- **Info.plist :** `ToolboxModule`, `ToolboxDisplayName` « NLF », `ToolboxFullName` « Never Lose Focus », `ToolboxSummary` « Un minuteur de focus dans la barre des menus, où chaque session donne un fruit. », `ToolboxActions`.
- **URL :** `nlf://panel`, `nlf://start`, `nlf://pause`, `nlf://toggle`, `nlf://extend`, `nlf://skip`, `nlf://settings`, puis `nlf://harvest` en J4. Une action impossible dans l'état courant est ignorée.
- **Pas d'URL pour annuler ou effacer :** n'importe quelle page web peut ouvrir une URL, elle ne doit pas pouvoir faire perdre une session.
- **État publié :** « Focus, 18 min », « Pause, 4 min ». Mis à jour une fois par minute au plus, car chaque mise à jour prévient toutes les apps.

## Accessibilité et sobriété

- Tout est faisable au clavier et avec VoiceOver. L'icône annonce l'état et le temps, sans lire chaque seconde.
- Chaque orange de la Récolte a une description (« Rédiger la proposition, mardi 15 décembre, 14 h 30, 25 minutes »).
- Aucun état n'est signalé par la couleur seule. « Augmenter le contraste » et « Réduire les animations » sont respectés.
- Objectif : moins de 1 % de processeur en moyenne pendant un focus, panneau fermé, et moins de 60 Mo de mémoire.
- Mesuré en J1, panneau fermé : 0,04 % avec la capsule en minutes, mais 2,8 % avec les secondes, et 20 à 23 Mo de mémoire. L'écart vient d'AppKit, qui redessine l'icône à chaque changement (environ 28 ms) ; figer l'image en pixels n'y change rien. L'objectif n'est donc tenu qu'en minutes, d'où ce défaut.

## Hors périmètre

- Blocage d'apps ou de sites, détection des distractions, surveillance de l'activité.
- Compte, synchronisation, version iPhone, partage, classement.
- Gestion de projets, facturation.
- Activation du mode Concentration de macOS : pas d'API publique connue pour le faire. Une action « lancer un raccourci » pourra être étudiée plus tard.

## Jalons et critères d'acceptation

Un jalon = une branche, fusionnée après validation sur le Mac.

| Jalon | Contenu | À vérifier sur le Mac |
| --- | --- | --- |
| J1 — Minuteur | Squelette de l'app, inscription dans la boîte à outils, machine à états complète et testée, base SQLite (état en cours et sessions terminées), capsule, panneau (temps, réglette et actions), son de fin simple, reprise après fermeture, onglet Rythme complet, enchaînement, longue pause, « +5 » et « passer » | Un focus démarre à la souris et avec Espace ; l'app de travail garde sa place ; 10 min de veille comptent bien 10 min ; après un arrêt forcé, le focus revient en pause avec 1 min d'écart au plus |
| J2 — Pauses | Choix des sons, volume et durée de la sonnerie, suggestions de pause, raccourcis globaux, réglages liés | Quatre sessions mènent à la longue pause ; 25 + 5 min donnent 6 min de pause ; un réveil tardif ne sonne qu'une fois |
| J3 — Tâche et branche | Tâche, étapes, branche du jour, mûrissement, verre de jus, décor Sobre | Chaque session terminée donne exactement une orange, même prolongée ou après un arrêt forcé ; une session annulée n'en donne aucune |
| J4 — Récolte | Arbre, cagettes, vue par tâche, modification, suppression, export, conservation | Les oranges gardent leur place après relance ; les totaux par semaine et par tâche concordent avec l'export CSV |
| J5 — Finitions | Autres styles d'icône, affichage flottant, notifications, actions OFA, accessibilité, icône définitive | Parcours complet avec VoiceOver ; objectifs de consommation mesurés sur une heure |

Chaque jalon livre les réglages de ses fonctions. Les sessions sont enregistrées dès J1 : les oranges des premiers jours seront sur l'arbre quand il arrivera.

**Versions :** J1 a donné la 0.1.0, le panneau à la fin du décompte la 0.2.0, et J3 la 0.3.0. Chaque jalon suivant monte la version mineure, selon la règle du `CLAUDE.md` racine (toute fusion monte la version et pose un tag). Première publication conseillée après J3 : l'app est alors utile au quotidien et montre déjà ses fruits.

**Inscription dans la boîte à outils (J1)**, hors de `apps/nlf` et dans des commits séparés : `Cargo.toml`, `Makefile` (`CORE_CRATES`), `CLAUDE.md`, `scripts/publish.sh`, `scripts/icons/` (icône provisoire conforme à la charte) et le catalogue d'OFA (avec la montée de version d'OFA).

### Tests de `nlf-core`

- Chaque transition, y compris les actions impossibles.
- Veille pendant un focus, pendant une pause, et sur les deux.
- Prolongation avant et après la fin, répétée, puis annulée.
- Passage de minuit, changement d'heure, changement de fuseau, semaine à cheval sur deux années.
- Arrêt brutal juste avant et juste après l'enregistrement d'une orange.

## Choix à confirmer

Ils ont un défaut et ne bloquent pas J1.

1. **Veille :** le temps continue par défaut, donc un focus capot fermé donne une orange. L'autre choix serait de mettre en pause par défaut.
2. **Terminer en avance :** non prévu. Une session finie plus tôt n'a pas d'orange ; on pourrait en donner une petite à partir de 10 min.
3. **Historique :** conservé sans limite par défaut, sur le Mac uniquement.
