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
    features: &[Feature {
        version: "0.3.0",
        title: "Copier le lien d'un clic",
        text: "Envie de partager le lien de la réunion, ou de l'ouvrir dans un autre navigateur que celui par défaut ? L'alerte l'affiche toujours : cliquez dessus, il est copié. Pour s'en passer : Réglages → Général → Afficher le lien de la réunion.",
        image: include_bytes!("../nouveautes/copier-lien.jpg"),
        image_label: "Alerte de réunion : sous le lien affiché, la mention « Lien copié »",
    }],
};
