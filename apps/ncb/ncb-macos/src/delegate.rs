//! Délégué d'application et du menu.

use ncb_core::{APP_NAME, Command};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu, NSMenuDelegate};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSURL};
use toolbox_kit::main_menu;
use toolbox_kit::whats_new;

use crate::app::{self, App};

define_class!(
    // SAFETY: NSObject n'impose rien aux sous-classes ; `AppDelegate` n'implémente
    // pas `Drop` et ne touche AppKit que depuis le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NCBAppDelegate"]
    pub struct AppDelegate;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: les signatures ci-dessous correspondent à celles de NSApplicationDelegate.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            main_menu::install(mtm, APP_NAME);
            let menu = NSMenu::new(mtm);
            menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            let existing_user = whats_new::has_preferences();
            App::install(mtm, menu);
            // Déjà servi sur ce Mac : c'est une mise à jour, pas une installation.
            whats_new::show_after_update(mtm, crate::news::NOTES, existing_user);
            toolbox_kit::updates::start(mtm);
            tracing::info!("icône de barre des menus prête");
        }

        // NCB relancé alors qu'il tourne (Finder, OFA) : ses Réglages, seul accès
        // quand l'icône est masquée.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _application: &NSApplication, _visible: bool) -> bool {
            app::with(App::open_settings);
            true
        }

        // Pilotage par OFA : ncb://settings… (les autres commandes arrivent avec J2 et J5).
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls.iter() {
                let Some(text) = url.absoluteString() else { continue };
                match Command::parse(&text.to_string()) {
                    Some(Command::Settings) => app::with(App::open_settings),
                    Some(other) => tracing::info!(?other, "commande pas encore disponible"),
                    None => tracing::warn!("URL ncb:// inconnue ignorée"),
                }
            }
        }
    }

    // SAFETY: la signature correspond à celle de NSMenuDelegate.
    unsafe impl NSMenuDelegate for AppDelegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            app::with(App::fill_menu);
        }
    }

    impl AppDelegate {
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            app::with(App::open_settings);
        }

        #[unsafe(method(openWhatsNew:))]
        fn open_whats_new(&self, _sender: Option<&AnyObject>) {
            toolbox_kit::whats_new::show(self.mtm(), crate::news::NOTES);
        }

        #[unsafe(method(refreshInventory:))]
        fn refresh_inventory(&self, _sender: Option<&AnyObject>) {
            app::with(App::refresh);
        }

        #[unsafe(method(askAccessibility:))]
        fn ask_accessibility(&self, _sender: Option<&AnyObject>) {
            app::with(App::ask_accessibility);
        }
    }
);

impl AppDelegate {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois sur un objet fraîchement alloué.
        unsafe { msg_send![super(this), init] }
    }
}
