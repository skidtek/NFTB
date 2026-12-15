//! Couche macOS de NLF. Tout le code `unsafe` propre à NLF vit ici.

mod app;
mod branch;
mod clock;
mod data;
mod delegate;
mod icon;
mod menu;
mod news;
mod panel;
mod prefs;
mod ruler;
mod settings;
mod task_row;

use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// Lance la boucle d'événements de NLF. Ne rend la main qu'à la fermeture de l'app.
///
/// # Panics
/// Si elle n'est pas appelée depuis le thread principal.
pub fn run() {
    let mtm = MainThreadMarker::new().expect("NLF doit démarrer sur le thread principal");
    let app = NSApplication::sharedApplication(mtm);
    // Double sécurité avec LSUIElement : pas d'icône dans le Dock, même lancé hors bundle.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = delegate::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    tracing::info!("démarrage");
    app.run();
}
