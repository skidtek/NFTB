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
mod ocr;
mod picker;
mod prefs;
mod render;
mod scroll;
mod settings;
mod thumbnail;
mod windows;

use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// Lance la boucle d'événements de NFF. Ne rend la main qu'à la fermeture de l'app.
///
/// # Panics
/// Si elle n'est pas appelée depuis le thread principal.
pub fn run() {
    let mtm = MainThreadMarker::new().expect("NFF doit démarrer sur le thread principal");
    let app = NSApplication::sharedApplication(mtm);
    // Double sécurité avec LSUIElement : pas d'icône dans le Dock, même lancé hors bundle.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = delegate::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    tracing::info!("démarrage");
    app.run();
}
