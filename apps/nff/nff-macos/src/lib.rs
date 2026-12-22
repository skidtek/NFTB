//! Couche macOS de NFF. Tout le code `unsafe` propre à NFF vit ici.

mod app;
mod bar;
mod capture;
mod color_panel;
mod colors;
mod delegate;
mod editor;
mod floating;
mod history;
mod measure;
mod menu;
mod news;
mod ocr;
mod picker;
mod prefs;
mod render;
mod scroll;
mod settings;
mod thumbnail;
mod windows;

use nff_core::APP_NAME;
use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// Lance la boucle d'événements de NFF. Ne rend la main qu'à la fermeture de l'app.
///
/// # Panics
/// Si elle n'est pas appelée depuis le thread principal.
pub fn run() {
    toolbox_kit::diagnostic::start(APP_NAME, details);
    let mtm = MainThreadMarker::new().expect("NFF doit démarrer sur le thread principal");
    let app = NSApplication::sharedApplication(mtm);
    // Double sécurité avec LSUIElement : pas d'icône dans le Dock, même lancé hors bundle.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = delegate::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    tracing::info!("démarrage");
    app.run();
}

/// Ce que NFF ajoute au diagnostic : sans cette permission, pas de capture.
fn details() -> Vec<(&'static str, String)> {
    let allowed = if capture::has_permission() {
        "oui"
    } else {
        "non"
    };
    vec![("Enregistrement de l'écran autorisé", allowed.to_owned())]
}
