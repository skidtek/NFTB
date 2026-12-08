//! État de NCB, vivant sur le thread principal.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use ncb_core::{BUNDLE_ID, Icon, inventory};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationDidChangeScreenParametersNotification, NSMenu,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use toolbox_kit::accessibility;
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::login_item;
use toolbox_kit::menu_bar::MenuBarIcon;
use toolbox_kit::system::{self, Observer, Timer};
use toolbox_kit::toolbox;

use crate::settings::{self, SettingsState, SettingsTarget, SettingsUi};
use crate::{menu, scan};

/// Trois petits points côte à côte. Pas de chevron : macOS 26 garde le sien
/// (« Masquer les éléments de la barre des menus ») et les deux se confondraient.
const SYMBOL: &str = "ellipsis";
const LABEL: &str = "NCB — Never a Crowded Bar";
/// Attente avant de relire la barre après un lancement ou un départ d'app :
/// le temps que l'app pose (ou retire) son icône.
const SETTLE_SECONDS: f64 = 1.5;
/// Tant que la permission manque, on la revérifie à ce rythme.
const TRUST_POLL_SECONDS: f64 = 2.0;

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Exécute `f` avec l'app, si elle est installée sur ce thread.
pub fn with(f: impl FnOnce(&App)) {
    if let Some(app) = APP.try_with(|cell| cell.get().cloned()).ok().flatten() {
        f(&app);
    }
}

pub struct App {
    mtm: MainThreadMarker,
    icon: MenuBarIcon,
    menu: Retained<NSMenu>,
    /// Dernier inventaire lu ; `None` avant la première lecture.
    icons: RefCell<Option<Vec<Icon>>>,
    /// Une lecture tourne ; `again` : en relancer une à la fin.
    scanning: Cell<bool>,
    again: Cell<bool>,
    trusted: Cell<bool>,
    settings_window: RefCell<Option<SettingsUi>>,
    settings_target: Retained<SettingsTarget>,
    observers: RefCell<Vec<Observer>>,
    /// Relecture différée (app lancée ou quittée).
    refresh_timer: RefCell<Option<Timer>>,
    /// Attente de la permission Accessibilité.
    trust_timer: RefCell<Option<Timer>>,
}

impl App {
    /// Crée l'app et l'installe pour ce thread. À appeler une fois, au lancement.
    pub fn install(mtm: MainThreadMarker, menu: Retained<NSMenu>) {
        appearance::apply(mtm, appearance::effective());
        let icon = MenuBarIcon::new(mtm, SYMBOL, LABEL);
        icon.set_menu(&menu);
        icon.set_visible(toolbox::icon_visible(BUNDLE_ID).unwrap_or(true));
        let app = Rc::new(Self {
            mtm,
            icon,
            menu,
            icons: RefCell::default(),
            scanning: Cell::new(false),
            again: Cell::new(false),
            trusted: Cell::new(accessibility::is_trusted(false)),
            settings_window: RefCell::default(),
            settings_target: SettingsTarget::new(mtm),
            observers: RefCell::default(),
            refresh_timer: RefCell::default(),
            trust_timer: RefCell::default(),
        });
        APP.with(|cell| {
            let _ = cell.set(app.clone());
        });

        let workspace = system::workspace_center();
        let default = system::default_center();
        // SAFETY: constantes de noms de notification fournies par AppKit.
        let (launched, terminated, screens) = unsafe {
            (
                NSWorkspaceDidLaunchApplicationNotification,
                NSWorkspaceDidTerminateApplicationNotification,
                NSApplicationDidChangeScreenParametersNotification,
            )
        };
        app.observers.borrow_mut().extend([
            system::observe(&workspace, launched, None, || with(App::refresh_later)),
            system::observe(&workspace, terminated, None, || with(App::refresh_later)),
            system::observe(&default, screens, None, || with(App::refresh_later)),
            toolbox::observe(|| with(App::toolbox_changed)),
        ]);

        if app.trusted.get() {
            app.refresh();
        } else {
            // La spec : expliquer avant de demander. Les Réglages s'ouvrent sur
            // l'explication et le bouton qui mène à Réglages Système.
            tracing::info!("permission Accessibilité absente");
            app.open_settings();
            app.wait_for_trust();
        }
    }

    pub fn fill_menu(&self) {
        let icons = self.icons.borrow();
        menu::fill(self.mtm, &self.menu, self.trusted.get(), icons.as_deref());
    }

    // --- Inventaire -----------------------------------------------------------------

    /// Relit la barre des menus (sur un fil à part).
    pub fn refresh(&self) {
        if !self.trusted.get() {
            return;
        }
        if self.scanning.replace(true) {
            self.again.set(true);
            return;
        }
        scan::start(scan::running_apps(), || with(App::scan_finished));
    }

    /// Relit un peu plus tard, une seule fois pour une rafale d'événements.
    fn refresh_later(&self) {
        *self.refresh_timer.borrow_mut() =
            Some(system::after(SETTLE_SECONDS, || with(App::refresh)));
    }

    fn scan_finished(&self) {
        let Some(raw) = scan::take_result() else {
            self.scanning.set(false);
            return;
        };
        let icons = inventory::build(raw, &scan::status_windows(), &scan::screens(self.mtm));
        tracing::info!(
            "inventaire : {} ({} fenêtres retrouvées)",
            menu::summary(&icons),
            icons.iter().filter(|i| i.window.is_some()).count()
        );
        for icon in &icons {
            tracing::debug!("{}", icon.log_line());
        }
        *self.icons.borrow_mut() = Some(icons);
        self.scanning.set(false);
        self.refresh_settings();
        if self.again.replace(false) {
            self.refresh();
        }
    }

    // --- Permission -----------------------------------------------------------------

    /// Montre l'invite système puis ouvre le volet Accessibilité.
    pub fn ask_accessibility(&self) {
        if !accessibility::is_trusted(true) {
            accessibility::open_settings();
        }
        self.wait_for_trust();
    }

    fn wait_for_trust(&self) {
        *self.trust_timer.borrow_mut() =
            Some(system::after(TRUST_POLL_SECONDS, || with(App::check_trust)));
    }

    fn check_trust(&self) {
        if accessibility::is_trusted(false) {
            tracing::info!("permission Accessibilité accordée");
            self.trusted.set(true);
            self.refresh_settings();
            self.refresh();
        } else {
            self.wait_for_trust();
        }
    }

    // --- Réglages -------------------------------------------------------------------

    fn settings_state(&self) -> SettingsState {
        SettingsState {
            trusted: self.trusted.get(),
            login: login_item::status(),
            icon_visible: toolbox::icon_visible(BUNDLE_ID).unwrap_or(true),
            icons: self.icons.borrow().clone(),
        }
    }

    pub fn open_settings(&self) {
        let mut window = self.settings_window.borrow_mut();
        let ui = window.get_or_insert_with(|| {
            settings::build(self.mtm, &self.settings_target, &self.settings_state())
        });
        ui.show(self.mtm);
    }

    fn refresh_settings(&self) {
        if let Some(ui) = self.settings_window.borrow().as_ref() {
            ui.update(self.mtm, &self.settings_target, &self.settings_state());
        }
    }

    pub fn set_appearance(&self, choice: Appearance) {
        appearance::save(choice);
        appearance::apply(self.mtm, appearance::effective());
    }

    pub fn set_icon_visible(&self, visible: bool) {
        toolbox::set_icon_visible(BUNDLE_ID, visible);
        self.icon.set_visible(visible);
    }

    pub fn set_launch_at_login(&self, on: bool) {
        if let Err(code) = login_item::set_enabled(on) {
            tracing::warn!(code, on, "lancement à l'ouverture de session refusé");
        }
        if login_item::status() == login_item::LoginItem::RequiresApproval {
            login_item::open_system_settings();
        }
        self.refresh_settings();
    }

    fn toolbox_changed(&self) {
        self.icon
            .set_visible(toolbox::icon_visible(BUNDLE_ID).unwrap_or(true));
        appearance::apply(self.mtm, appearance::effective());
        self.refresh_settings();
    }
}
