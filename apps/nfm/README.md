# NFM — Never Forget Meeting

Une alerte plein écran, impossible à manquer, juste avant chaque réunion de votre agenda macOS.

## Fonctionnalités

- **Agendas de l'app Calendrier** (iCloud, Google, Exchange… ajoutés dans Réglages Système → Comptes Internet), lus via EventKit. Aucune connexion directe à un service.
- **Alerte plein écran** sur tous les écrans et tous les Spaces, même par-dessus une app en plein écran, 0 à 10 minutes avant le début.
- **Rejoindre en un clic** (↩) : liens Teams, Zoom, Google Meet, Webex, Whereby, Jitsi et FaceTime détectés dans l'URL, le lieu ou les notes ; Teams et Zoom s'ouvrent directement dans leur app.
- **Reporter** d'1 min (R), de 5 min ou à l'heure du début ; **Ignorer** (⎋).
- **Barre des menus :** réunions du jour, compte à rebours « dans 12 min », rejoindre depuis le menu.
- **Réglages** (⌘,) : délai, son, filtres (« toute la journée », invitations refusées), agendas suivis, personnalisation par agenda (nom, couleur, son, délai), ouverture à la connexion.

## Installer

Depuis la racine du dépôt :

```bash
make install APP=nfm
```

Au premier lancement, macOS demande l'accès complet à l'agenda : NFM en a besoin pour lire vos réunions. Rien ne quitte votre Mac.

Pour vérifier le rendu sans attendre une réunion : menu NFM → **Alerte de test**.

## Pilotage par URL

| URL | Action |
| --- | --- |
| `nfm://settings` | Ouvre les Réglages |
| `nfm://test-alert` | Affiche une alerte de test |
| `nfm://join-next` | Rejoint la réunion en cours ou la prochaine |

Si l'icône de barre des menus est masquée, rouvrir NFM (Finder, Spotlight) ouvre ses Réglages.

## Cahier des charges

[`SPEC.md`](SPEC.md)
