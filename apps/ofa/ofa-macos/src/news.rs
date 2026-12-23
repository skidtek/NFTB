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
            version: "0.7.0",
            title: "Vos outils, prêts en quelques secondes",
            text: "OFA télécharge maintenant les outils prêts à l'emploi : plus besoin de Xcode ni de Rust. Chacun garde sa propre version, et en mettre un à jour ne touche pas aux autres. Pour compiler vous-même : Réglages → Mises à jour → Outils.",
            image: include_bytes!("../nouveautes/telechargement.jpg"),
            image_label: "Fenêtre One For All : la carte de NFM propose sa mise à jour, avec son propre numéro de version",
        },
        Feature {
            version: "0.6.0",
            title: "Un problème ? OFA s'explique",
            text: "Réglages → Général → Diagnostic : copiez un résumé à joindre à votre message, ou gardez un journal détaillé. Dans le Terminal, l'option --help dit le reste. Rien n'est envoyé, et rien de personnel n'y figure.",
            image: include_bytes!("../nouveautes/diagnostic.jpg"),
            image_label: "Ligne Diagnostic des Réglages : la case Journal détaillé, les boutons Copier le diagnostic et Afficher le journal",
        },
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
