//! Nouveautés d'OFA, montrées après une mise à jour. Ajouter ici chaque fonction
//! nouvelle, avec une capture de 960 × 480 pixels faite sur des données factices.

use ofa_core::{APP_NAME, FULL_NAME};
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
            title: "Vos outils dans le dossier de votre choix",
            text: "Choisissez où installer les nouveaux outils dans Réglages → Mises à jour → Dossier d'installation. OFA et make install s'en souviennent, et chaque mise à jour remplace l'outil là où il se trouve, sans créer de deuxième copie.",
            image: include_bytes!("../nouveautes/dossier-installation.jpg"),
            image_label: "Réglages d'OFA : le dossier d'installation, réglé sur ~/Applications",
        },
        Feature {
            version: "0.4.0",
            title: "NLF rejoint la boîte à outils",
            text: "Never Lose Focus est un minuteur de focus dans la barre des menus, où chaque session fait mûrir une orange. Il s'installe d'un clic depuis la fenêtre One For All, qui le tient ensuite à jour. Ces annonces se règlent dans Réglages → Général → Nouveautés.",
            image: include_bytes!("../nouveautes/nlf-au-catalogue.jpg"),
            image_label: "Fenêtre One For All : la carte de NLF, avec son bouton Installer",
        },
    ],
};
