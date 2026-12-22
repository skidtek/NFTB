//! Nouveautés de NFF, montrées après une mise à jour. Ajouter ici chaque fonction
//! nouvelle, avec une capture de 960 × 480 pixels faite sur des données factices.

use nff_core::{APP_NAME, FULL_NAME};
use toolbox_kit::settings_window::AppIdentity;
use toolbox_kit::whats_new::{Feature, Notes};

pub const NOTES: Notes = Notes {
    identity: AppIdentity {
        name: FULL_NAME,
        initials: APP_NAME,
    },
    features: &[Feature {
        version: "0.4.0",
        title: "Un problème ? NFF s'explique",
        text: "Réglages → Général → Diagnostic : copiez un résumé à joindre à votre message, ou gardez un journal détaillé. Rien n'est envoyé, et rien de personnel n'y figure. Corrigé aussi : une fenêtre capturée avec son ombre était floue.",
        image: include_bytes!("../nouveautes/diagnostic.jpg"),
        image_label: "Ligne Diagnostic des Réglages : la case Journal détaillé, les boutons Copier le diagnostic et Afficher le journal",
    }],
};
