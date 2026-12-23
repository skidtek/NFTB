//! Nouveautés de NFP, montrées après une mise à jour. Ajouter ici chaque fonction
//! nouvelle, avec une capture de 960 × 480 pixels faite sur des données factices.

use nfp_core::{APP_NAME, FULL_NAME};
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
            title: "NFP se met à jour seul",
            text: "Menu de NFP → Rechercher une mise à jour : la nouvelle version est téléchargée depuis GitHub, vérifiée, puis lancée. Vos réglages restent. Pour être prévenu : Réglages → Général → Vérifier chaque jour, décoché par défaut.",
            image: include_bytes!("../nouveautes/mise-a-jour.jpg"),
            image_label: "Ligne Mises à jour des Réglages : la case Vérifier chaque jour et le bouton Mettre à jour",
        },
        Feature {
            version: "0.6.0",
            title: "Un problème ? NFP s'explique",
            text: "Réglages → Général → Diagnostic : copiez un résumé à joindre à votre message, ou gardez un journal détaillé. Dans le Terminal, l'option --help dit le reste. Rien n'est envoyé, et rien de personnel n'y figure.",
            image: include_bytes!("../nouveautes/diagnostic.jpg"),
            image_label: "Ligne Diagnostic des Réglages : la case Journal détaillé, les boutons Copier le diagnostic et Afficher le journal",
        },
        Feature {
            version: "0.5.0",
            title: "Les mots de passe du navigateur",
            text: "Les extensions Bitwarden ou 1Password copient sans prévenir. NFP ignore ce qui ressemble à un mot de passe, et oublie une copie que le coffre efface. Ce tri n'est pas parfait. À régler dans Réglages → Confidentialité → Mots de passe.",
            image: include_bytes!("../nouveautes/mots-de-passe.jpg"),
            image_label: "Réglages, Confidentialité : deux cases pour ignorer les mots de passe et oublier les copies effacées",
        },
        Feature {
            version: "0.3.0",
            title: "L'aperçu des liens",
            text: "Les liens copiés montrent le titre et l'image de leur page. NFP charge pour cela les pages des liens affichés, sauf celles qui semblent contenir un code secret. Pour s'en passer : Réglages → Confidentialité → Aperçu des liens.",
            image: include_bytes!("../nouveautes/apercu-liens.jpg"),
            image_label: "Bandeau d'historique : trois liens avec l'image et le titre de leur page",
        },
        Feature {
            version: "0.3.0",
            title: "Le fond du bandeau au choix",
            text: "Verre dépoli, verre clair, ou transparent : les tuiles flottent alors directement sur votre écran. À choisir dans Réglages → Général → Fond du bandeau.",
            image: include_bytes!("../nouveautes/fond-transparent.jpg"),
            image_label: "Bandeau transparent : les tuiles flottent sur le fond d'écran",
        },
    ],
};
