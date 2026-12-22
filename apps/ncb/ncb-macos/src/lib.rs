//! Couche macOS de NCB. Tout le code `unsafe` propre à NCB vit ici.

mod app;
mod delegate;
mod menu;
mod news;
mod scan;
mod settings;

use ncb_core::APP_NAME;
use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// Lance la boucle d'événements de NCB. Ne rend la main qu'à la fermeture de l'app.
///
/// # Panics
/// Si elle n'est pas appelée depuis le thread principal.
pub fn run() {
    toolbox_kit::diagnostic::start(APP_NAME, Vec::new);
    let mtm = MainThreadMarker::new().expect("NCB doit démarrer sur le thread principal");
    let app = NSApplication::sharedApplication(mtm);
    // Double sécurité avec LSUIElement : pas d'icône dans le Dock, même lancé hors bundle.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = delegate::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    tracing::info!("démarrage");
    app.run();
}
