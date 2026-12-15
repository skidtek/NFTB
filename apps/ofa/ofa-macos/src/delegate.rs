//! Délégué d'application et du menu.

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu, NSMenuDelegate, NSMenuItem};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSString, NSURL};
use ofa_core::{APP_NAME, UrlCommand};
use toolbox_kit::main_menu;

use crate::app::{self, App};

thread_local! {
    /// URL reçues avant la fin du lancement (OFA ouvert par `ofa://…`, comme
    /// après sa propre mise à jour) : exécutées une fois l'app prête.
    static PENDING: std::cell::RefCell<Vec<UrlCommand>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn run(command: UrlCommand) {
    match command {
        UrlCommand::Window => app::with(App::open_window),
        UrlCommand::Settings => app::with(App::open_settings),
    }
}

define_class!(
    // SAFETY: NSObject n'impose rien aux sous-classes ; `AppDelegate` n'implémente
    // pas `Drop` et ne touche AppKit que depuis le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "OFAAppDelegate"]
    pub struct AppDelegate;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: les signatures ci-dessous correspondent à celles de NSApplicationDelegate.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            // Raccourcis ⌘W, ⌘C/⌘V… dans les futures fenêtres d'OFA.
            main_menu::install(mtm, APP_NAME);
            let menu = NSMenu::new(mtm);
            menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            App::install(mtm, menu);
            tracing::info!("icône de barre des menus prête");
            for command in PENDING.with(|p| std::mem::take(&mut *p.borrow_mut())) {
                run(command);
            }
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            app::with(App::will_terminate);
        }

        // OFA relancé alors qu'il tourne (Finder, Spotlight) : la fenêtre One For All.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _application: &NSApplication, _visible: bool) -> bool {
            app::with(App::open_window);
            true
        }

        // ofa://window, ofa://settings.
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls.iter() {
                let Some(text) = url.absoluteString() else { continue };
                match UrlCommand::parse(&text.to_string()) {
                    Some(command) if app::is_ready() => run(command),
                    Some(command) => PENDING.with(|p| p.borrow_mut().push(command)),
                    None => tracing::warn!("URL ofa:// inconnue ignorée"),
                }
            }
        }
    }

    // SAFETY: les signatures correspondent à celles de NSMenuDelegate.
    unsafe impl NSMenuDelegate for AppDelegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            app::with(App::fill_menu);
        }

        #[unsafe(method(menuWillOpen:))]
        fn menu_will_open(&self, _menu: &NSMenu) {
            app::with(App::menu_opened);
        }

        #[unsafe(method(menuDidClose:))]
        fn menu_did_close(&self, _menu: &NSMenu) {
            app::with(App::menu_closed);
        }
    }

    // Actions des éléments de menu, reçues via la chaîne des répondeurs.
    impl AppDelegate {
        #[unsafe(method(openToolSettings:))]
        fn open_tool_settings(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.open_tool_settings(index));
        }

        #[unsafe(method(runToolAction:))]
        fn run_tool_action(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            let Some(url) = sender
                .representedObject()
                .and_then(|value| value.downcast::<NSString>().ok())
            else {
                return;
            };
            let url = url.to_string();
            app::with(|a| a.run_tool_action(index, &url));
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: &NSMenuItem) {
            app::with(App::open_settings);
        }

        #[unsafe(method(openWhatsNew:))]
        fn open_whats_new(&self, _sender: &NSMenuItem) {
            toolbox_kit::whats_new::show(self.mtm(), crate::news::NOTES);
        }

        #[unsafe(method(openWindow:))]
        fn open_window(&self, _sender: &NSMenuItem) {
            app::with(App::open_window);
        }

        #[unsafe(method(toggleToolIcon:))]
        fn toggle_tool_icon(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.toggle_tool_icon(index));
        }

        #[unsafe(method(toggleStatusInMenuBar:))]
        fn toggle_status_in_menu_bar(&self, _sender: &NSMenuItem) {
            app::with(App::toggle_status_in_menu_bar);
        }

        #[unsafe(method(launchTool:))]
        fn launch_tool(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.launch_tool(index));
        }

        #[unsafe(method(quitTool:))]
        fn quit_tool(&self, sender: &NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.quit_tool(index));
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
