//! Couche macOS d'OFA. Tout le code `unsafe` propre à OFA vit ici.

mod app;
mod builder;
mod delegate;
mod github;
mod menu;
mod news;
mod settings;
mod source;
mod tools;
mod window;

use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use ofa_core::APP_NAME;

/// Lance la boucle d'événements d'OFA. Ne rend la main qu'à la fermeture de l'app.
///
/// # Panics
/// Si elle n'est pas appelée depuis le thread principal.
pub fn run() {
    toolbox_kit::diagnostic::start(APP_NAME, Vec::new);
    let mtm = MainThreadMarker::new().expect("OFA doit démarrer sur le thread principal");
    let app = NSApplication::sharedApplication(mtm);
    // Double sécurité avec LSUIElement : pas d'icône dans le Dock, même lancé hors bundle.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = delegate::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    tracing::info!("démarrage");
    app.run();
}
