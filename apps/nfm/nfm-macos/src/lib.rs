//! Couche macOS de NFM. Tout le code `unsafe` propre à NFM vit ici.

mod alert;
mod app;
mod calendar;
mod delegate;
mod menu;
mod news;
mod prefs;
mod settings_ui;

use nfm_core::APP_NAME;
use objc2::MainThreadMarker;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

/// Lance la boucle d'événements de NFM. Ne rend la main qu'à la fermeture de l'app.
///
/// # Panics
/// Si elle n'est pas appelée depuis le thread principal.
pub fn run() {
    toolbox_kit::diagnostic::start(APP_NAME, details);
    let mtm = MainThreadMarker::new().expect("NFM doit démarrer sur le thread principal");
    let app = NSApplication::sharedApplication(mtm);
    // Double sécurité avec LSUIElement : pas d'icône dans le Dock, même lancé hors bundle.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let delegate = delegate::AppDelegate::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    tracing::info!("démarrage");
    app.run();
}

/// Ce que NFM ajoute au diagnostic : sans accès aux agendas, pas d'alerte.
fn details() -> Vec<(&'static str, String)> {
    vec![(
        "Accès aux agendas",
        format!("{:?}", calendar::CalendarSource::access()),
    )]
}
