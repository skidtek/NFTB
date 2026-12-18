//! Délégué d'application et du menu.

use nfm_core::{APP_NAME, Command, Snooze};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSString, NSURL};
use toolbox_kit::{main_menu, system};

use crate::app::{self, App};

/// Volet Confidentialité → Calendriers de Réglages Système.
const PRIVACY_CALENDARS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars";
const CALENDAR_APP: &str = "/System/Applications/Calendar.app";

define_class!(
    // SAFETY: NSObject n'impose rien aux sous-classes ; `AppDelegate` n'implémente
    // pas `Drop` et ne touche AppKit que depuis le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFMAppDelegate"]
    pub struct AppDelegate;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: les signatures ci-dessous correspondent à celles de NSApplicationDelegate.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            // Raccourcis ⌘W, ⌘C/⌘V… dans la fenêtre Réglages (menu jamais affiché).
            main_menu::install(mtm, APP_NAME);
            let menu = NSMenu::new(mtm);
            menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            App::install(mtm, menu);
            tracing::info!("icône de barre des menus prête");
        }

        // NFM relancé alors qu'il tourne déjà (Finder, Spotlight, lanceur) : on ouvre
        // les Réglages, seul moyen d'y accéder quand l'icône est masquée.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _application: &NSApplication, _has_visible_windows: bool) -> bool {
            app::with(App::open_settings);
            true
        }

        // Pilotage par le lanceur : nfm://settings, nfm://test-alert, nfm://join-next.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls.iter() {
                let Some(text) = url.absoluteString() else { continue };
                match Command::parse(&text.to_string()) {
                    Some(Command::Settings) => app::with(App::open_settings),
                    Some(Command::TestAlert) => app::with(App::show_test_alert),
                    Some(Command::JoinNext) => app::with(App::join_next),
                    None => tracing::warn!("URL nfm:// inconnue ignorée"),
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
        #[unsafe(method(openPrivacySettings:))]
        fn open_privacy_settings(&self, _sender: Option<&AnyObject>) {
            system::open_url(PRIVACY_CALENDARS_URL);
        }

        #[unsafe(method(showTestAlert:))]
        fn show_test_alert(&self, _sender: Option<&AnyObject>) {
            app::with(App::show_test_alert);
        }

        #[unsafe(method(dismissAlert:))]
        fn dismiss_alert(&self, _sender: Option<&AnyObject>) {
            app::with(App::dismiss_alert);
        }

        #[unsafe(method(joinMeeting:))]
        fn join_meeting(&self, _sender: Option<&AnyObject>) {
            app::with(App::join_alert);
        }

        #[unsafe(method(snoozeOneMinute:))]
        fn snooze_one_minute(&self, _sender: Option<&AnyObject>) {
            app::with(|app| app.snooze_alert(Snooze::OneMinute));
        }

        #[unsafe(method(snoozeFiveMinutes:))]
        fn snooze_five_minutes(&self, _sender: Option<&AnyObject>) {
            app::with(|app| app.snooze_alert(Snooze::FiveMinutes));
        }

        #[unsafe(method(snoozeAtStart:))]
        fn snooze_at_start(&self, _sender: Option<&AnyObject>) {
            app::with(|app| app.snooze_alert(Snooze::AtStart));
        }

        #[unsafe(method(joinFromMenu:))]
        fn join_from_menu(&self, sender: Option<&NSMenuItem>) {
            let id = sender
                .and_then(|item| item.representedObject())
                .and_then(|object| object.downcast::<NSString>().ok());
            if let Some(id) = id {
                app::with(|app| app.join_from_menu(&id.to_string()));
            }
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            app::with(App::open_settings);
        }

        #[unsafe(method(openWhatsNew:))]
        fn open_whats_new(&self, _sender: Option<&AnyObject>) {
            toolbox_kit::whats_new::show(self.mtm(), crate::news::NOTES);
        }

        #[unsafe(method(openCalendar:))]
        fn open_calendar(&self, _sender: Option<&AnyObject>) {
            system::open_path(CALENDAR_APP);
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
