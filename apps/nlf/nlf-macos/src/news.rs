//! Nouveautés de NLF, montrées après une mise à jour. Ajouter ici chaque fonction
//! nouvelle, avec une capture de 960 × 480 pixels faite sur des données factices.

use nlf_core::{APP_NAME, FULL_NAME};
use toolbox_kit::settings_window::AppIdentity;
use toolbox_kit::whats_new::{Feature, Notes};

pub const NOTES: Notes = Notes {
    identity: AppIdentity {
        name: FULL_NAME,
        initials: APP_NAME,
    },
    features: &[
        Feature {
            version: "0.3.0",
            title: "Chaque focus fait mûrir une orange",
            text: "Pendant le focus, un bouton fleurit puis mûrit sur la branche du jour ; terminé, il reste une orange. Ajoutez une tâche et ses étapes sous le temps (⌘T) pour lui attribuer vos oranges. Pour des points à la place : Réglages → Récolte → Décor.",
            image: include_bytes!("../nouveautes/branche.jpg"),
            image_label: "Panneau de NLF : des oranges sur la branche du jour, un fruit qui mûrit, une tâche et ses étapes",
        },
        Feature {
            version: "0.2.0",
            title: "Le panneau s'ouvre à la fin du décompte",
            text: "À la fin d'un focus ou d'une pause, le panneau apparaît 10 secondes avec la suite à donner. Il ne prend pas le clavier : vous pouvez continuer à écrire. Pour s'en passer : Réglages → Rythme → Fin du décompte.",
            image: include_bytes!("../nouveautes/panneau-fin.jpg"),
            image_label: "Panneau de NLF sous la barre des menus : la pause commence, une orange de plus",
        },
    ],
};
