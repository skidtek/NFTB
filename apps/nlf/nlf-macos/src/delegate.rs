//! Délégué d'application, et actions des menus.

use nlf_core::{APP_NAME, Command, Event};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSURL};
use toolbox_kit::main_menu;

use crate::app::{self, App};

thread_local! {
    /// URL reçues avant la fin du lancement (NLF ouvert par `nlf://…`) :
    /// exécutées une fois l'app prête.
    static PENDING: std::cell::RefCell<Vec<Command>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn run(command: Command) {
    let event = match command {
        Command::Panel => return app::with(App::open_panel),
        Command::Settings => return app::with(App::open_settings),
        Command::Start => Event::Start,
        Command::Pause => Event::Pause,
        Command::Toggle => Event::Toggle,
        Command::Extend => Event::Extend,
        Command::Skip => Event::Skip,
    };
    app::with(|a| a.send(event));
}

define_class!(
    // SAFETY: NSObject n'impose rien aux sous-classes ; `AppDelegate` n'implémente
    // pas `Drop` et ne touche AppKit que depuis le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NLFAppDelegate"]
    pub struct AppDelegate;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: les signatures ci-dessous correspondent à celles de NSApplicationDelegate.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = self.mtm();
            main_menu::install(mtm, APP_NAME);
            App::install(mtm);
            tracing::info!("icône prête");
            for command in PENDING.with(|p| std::mem::take(&mut *p.borrow_mut())) {
                run(command);
            }
        }

        // Fermeture normale : le temps exact est gardé.
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            app::with(App::quitting);
        }

        // NLF relancé alors qu'il tourne (Finder, OFA) : ses Réglages, comme les
        // autres outils, seul accès quand l'icône est masquée.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _application: &NSApplication, _visible: bool) -> bool {
            app::with(App::open_settings);
            true
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls.iter() {
                let Some(text) = url.absoluteString() else { continue };
                match Command::parse(&text.to_string()) {
                    Some(command) if app::is_ready() => run(command),
                    Some(command) => PENDING.with(|p| p.borrow_mut().push(command)),
                    None => tracing::warn!("URL nlf:// inconnue ignorée"),
                }
            }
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

        #[unsafe(method(nlfOpenPanel:))]
        fn open_panel(&self, _sender: Option<&AnyObject>) {
            app::with(App::open_panel);
        }

        #[unsafe(method(nlfRenameTask:))]
        fn rename_task(&self, _sender: Option<&AnyObject>) {
            app::with(App::edit_task);
        }

        #[unsafe(method(nlfNewTask:))]
        fn new_task(&self, _sender: Option<&AnyObject>) {
            app::with(App::new_task);
        }

        #[unsafe(method(nlfAddStep:))]
        fn add_step(&self, _sender: Option<&AnyObject>) {
            app::with(App::add_step);
        }

        #[unsafe(method(nlfRemoveStep:))]
        fn remove_step(&self, sender: &objc2_app_kit::NSMenuItem) {
            let index = sender.tag().max(0) as usize;
            app::with(|a| a.remove_step(index));
        }

        #[unsafe(method(nlfFinishTask:))]
        fn finish_task(&self, _sender: Option<&AnyObject>) {
            app::with(App::finish_task);
        }

        #[unsafe(method(nlfLeaveTask:))]
        fn leave_task(&self, _sender: Option<&AnyObject>) {
            app::with(App::leave_task);
        }

        #[unsafe(method(nlfResumeTask:))]
        fn resume_task(&self, sender: &objc2_app_kit::NSMenuItem) {
            let id = sender.tag() as i64;
            app::with(|a| a.resume_task(id));
        }

        #[unsafe(method(nlfToggle:))]
        fn toggle(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.send(Event::Toggle));
        }

        #[unsafe(method(nlfExtend:))]
        fn extend(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.send(Event::Extend));
        }

        #[unsafe(method(nlfSkip:))]
        fn skip(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.send(Event::Skip));
        }

        // Déjà confirmés dans le menu quand il le fallait.
        #[unsafe(method(nlfRestart:))]
        fn restart(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.send(Event::Restart));
        }

        #[unsafe(method(nlfCancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            app::with(|a| a.send(Event::Cancel));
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
