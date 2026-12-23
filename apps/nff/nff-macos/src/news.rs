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
    features: &[
        Feature {
            version: "0.8.0",
            title: "Choisissez combien de temps garder vos captures",
            text: "Réglages → Historique : une réglette va de 1 jour à sans limite, et « Autre durée… » accepte le nombre de jours de votre choix. Avant d'effacer d'anciennes captures, NFF demande. Les captures épinglées et vos fichiers enregistrés restent toujours.",
            image: include_bytes!("../nouveautes/conservation.jpg"),
            image_label: "La réglette de conservation, de 0 jour à sans limite, réglée sur 5 jours, et le bouton Autre durée",
        },
        Feature {
            version: "0.7.0",
            title: "NFF se met à jour seul",
            text: "Menu de NFF → Rechercher une mise à jour : la nouvelle version est téléchargée depuis GitHub, vérifiée, puis lancée. Vos réglages restent. Pour être prévenu : Réglages → Général → Vérifier chaque jour, décoché par défaut.",
            image: include_bytes!("../nouveautes/mise-a-jour.jpg"),
            image_label: "Ligne Mises à jour des Réglages : la case Vérifier chaque jour et le bouton Mettre à jour",
        },
        Feature {
            version: "0.6.0",
            title: "Le menu ouvert reste dans la capture",
            text: "NFF fige maintenant l'écran dès le raccourci : menu ouvert, survol ou sélection restent dans l'image. En mode fenêtre, cliquez sur un menu pour ne capturer que lui. Pour choisir sur l'écran en direct : Réglages → Enregistrement, « Figer l'écran pendant la sélection ».",
            image: include_bytes!("../nouveautes/ecran-fige.jpg"),
            image_label: "Une fenêtre avec son menu ouvert, entourée d'un cadre de sélection",
        },
        Feature {
            version: "0.5.0",
            title: "Une image de travers ? Pivotez-la",
            text: "Dans l'éditeur, le bouton Pivoter tourne l'image à droite (⌘R), ou à gauche avec ⌥ (⌘L). Vos annotations suivent, textes et numéros restent droits, et ⌘Z annule. Corrigé aussi : après une nouvelle capture, l'éditeur pouvait encore montrer la précédente.",
            image: include_bytes!("../nouveautes/rotation.jpg"),
            image_label: "Un graphique de travers, le bouton Pivoter, puis le même graphique à l'endroit",
        },
        Feature {
            version: "0.4.0",
            title: "Un problème ? NFF s'explique",
            text: "Réglages → Général → Diagnostic : copiez un résumé à joindre à votre message, ou gardez un journal détaillé. Rien n'est envoyé, et rien de personnel n'y figure. Corrigé aussi : une fenêtre capturée avec son ombre était floue.",
            image: include_bytes!("../nouveautes/diagnostic.jpg"),
            image_label: "Ligne Diagnostic des Réglages : la case Journal détaillé, les boutons Copier le diagnostic et Afficher le journal",
        },
    ],
};
