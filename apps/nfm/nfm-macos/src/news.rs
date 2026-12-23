//! Nouveautés de NFM, montrées après une mise à jour. Ajouter ici chaque fonction
//! nouvelle, avec une capture de 960 × 480 pixels faite sur des données factices.

use nfm_core::{APP_NAME, FULL_NAME};
use toolbox_kit::settings_window::AppIdentity;
use toolbox_kit::whats_new::{Feature, Notes};

pub const NOTES: Notes = Notes {
    identity: AppIdentity {
        name: FULL_NAME,
        initials: APP_NAME,
    },
    features: &[
        Feature {
            version: "0.5.0",
            title: "NFM se met à jour seul",
            text: "Menu de NFM → Rechercher une mise à jour : la nouvelle version est téléchargée depuis GitHub, vérifiée, puis lancée. Vos réglages restent. Pour être prévenu : Réglages → Général → Vérifier chaque jour, décoché par défaut.",
            image: include_bytes!("../nouveautes/mise-a-jour.jpg"),
            image_label: "Ligne Mises à jour des Réglages : la case Vérifier chaque jour et le bouton Mettre à jour",
        },
        Feature {
            version: "0.4.0",
            title: "Un problème ? NFM s'explique",
            text: "Réglages → Général → Diagnostic : copiez un résumé à joindre à votre message, ou gardez un journal détaillé. Dans le Terminal, l'option --help dit le reste. Rien n'est envoyé, et rien de personnel n'y figure.",
            image: include_bytes!("../nouveautes/diagnostic.jpg"),
            image_label: "Ligne Diagnostic des Réglages : la case Journal détaillé, les boutons Copier le diagnostic et Afficher le journal",
        },
        Feature {
            version: "0.3.0",
            title: "Copier le lien d'un clic",
            text: "Envie de partager le lien de la réunion, ou de l'ouvrir dans un autre navigateur que celui par défaut ? L'alerte l'affiche toujours : cliquez dessus, il est copié. Pour s'en passer : Réglages → Général → Afficher le lien de la réunion.",
            image: include_bytes!("../nouveautes/copier-lien.jpg"),
            image_label: "Alerte de réunion : sous le lien affiché, la mention « Lien copié »",
        },
    ],
};
