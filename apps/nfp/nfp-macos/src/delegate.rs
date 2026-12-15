//! Délégué d'application et du menu.

use nfp_core::{APP_NAME, Command, PauseFor};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSURL};
use toolbox_kit::main_menu;

use crate::app::{self, App};

define_class!(
    // SAFETY: NSObject n'impose rien aux sous-classes ; `AppDelegate` n'implémente
    // pas `Drop` et ne touche AppKit que depuis le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFPAppDelegate"]
    pub struct AppDelegate;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: les signatures ci-dessous correspondent à celles de NSApplicationDelegate.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            // Raccourcis ⌘W, ⌘C/⌘V… dans les fenêtres de NFP (menu jamais affiché).
            main_menu::install(mtm, APP_NAME);
            let menu = NSMenu::new(mtm);
            menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            App::install(mtm, menu);
            tracing::info!("icône de barre des menus prête");
        }

        // NFP relancé alors qu'il tourne déjà (Finder, Spotlight, lanceur) : on ouvre
        // les Réglages, seul accès quand l'icône de barre des menus sera masquée.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _application: &NSApplication, _visible: bool) -> bool {
            app::with(App::open_settings);
            true
        }

        // Pilotage par le lanceur : nfp://open, nfp://pause, nfp://resume, nfp://settings.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls.iter() {
                let Some(text) = url.absoluteString() else {
                    continue;
                };
                match Command::parse(&text.to_string()) {
                    Some(Command::Open) => app::with(App::open_history),
                    Some(Command::Settings) => app::with(App::open_settings),
                    Some(Command::Pause { minutes }) => {
                        let duration = minutes.map_or(PauseFor::UntilResumed, PauseFor::Minutes);
                        app::with(|a| a.pause_capture(duration));
                    }
                    Some(Command::Resume) => app::with(App::resume_capture),
                    None => tracing::warn!("URL nfp:// inconnue ignorée"),
                }
            }
        }
    }

    // SAFETY: la signature correspond à celle de NSMenuDelegate.
    unsafe impl NSMenuDelegate for AppDelegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            app::with(|app| app.fill_menu(menu));
        }
    }

    // Actions des éléments de menu, reçues via la chaîne des répondeurs.
    impl AppDelegate {
        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            app::with(App::open_settings);
        }

        #[unsafe(method(openWhatsNew:))]
        fn open_whats_new(&self, _sender: Option<&AnyObject>) {
            toolbox_kit::whats_new::show(self.mtm(), crate::news::NOTES);
        }

        #[unsafe(method(openHistory:))]
        fn open_history(&self, _sender: Option<&AnyObject>) {
            app::with(App::open_history);
        }

        // Derniers éléments du menu : l'app au premier plan l'est restée (le menu
        // d'une app d'accessoire ne l'active pas), on peut y coller.
        #[unsafe(method(pasteRecent:))]
        fn paste_recent(&self, sender: &NSMenuItem) {
            let id = sender.tag() as i64;
            app::with(|a| a.paste_item(id, false));
        }

        #[unsafe(method(pasteRecentAlternate:))]
        fn paste_recent_alternate(&self, sender: &NSMenuItem) {
            let id = sender.tag() as i64;
            app::with(|a| a.paste_item(id, true));
        }

        #[unsafe(method(pauseCapture:))]
        fn pause_capture(&self, sender: &NSMenuItem) {
            if let Some(duration) = PauseFor::ALL.get(sender.tag().max(0) as usize).copied() {
                app::with(|a| a.pause_capture(duration));
            }
        }

        #[unsafe(method(resumeCapture:))]
        fn resume_capture(&self, _sender: Option<&AnyObject>) {
            app::with(App::resume_capture);
        }

        #[unsafe(method(clearHistory:))]
        fn clear_history(&self, _sender: Option<&AnyObject>) {
            app::with(App::clear_history);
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
