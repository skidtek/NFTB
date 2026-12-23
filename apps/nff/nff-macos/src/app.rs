//! État de NFF, vivant sur le thread principal.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nff_core::{AfterCapture, BUNDLE_ID, Mode, SaveFolder};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenu;
use toolbox_kit::accent::{self, Accent};
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::dialogs;
use toolbox_kit::global_shortcut::GlobalShortcut;
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item;
use toolbox_kit::menu_bar::MenuBarIcon;
use toolbox_kit::screen_overlay::FrozenBackdrop;
use toolbox_kit::system::{self, Observer};
use toolbox_kit::toast::Toast;
use toolbox_kit::toolbox;

use crate::bar::CaptureBar;
use crate::capture::{self, Shot};
use crate::color_panel::ColorPanel;
use crate::picker::{self, Picked};
use crate::settings::{self, SettingsState, SettingsTarget, SettingsUi};
use crate::thumbnail::Thumbnail;
use crate::windows::{self, WindowInfo};
use crate::{menu, prefs};

const SYMBOL: &str = "camera.viewfinder";
const LABEL: &str = "NFF — Never Forget a Frame";

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Exécute `f` avec l'app, si elle est installée sur ce thread.
pub fn with(f: impl FnOnce(&App)) {
    // `try_with` : à la fermeture de l'app, une fenêtre peut encore rappeler
    // NFF alors que l'état du fil est déjà détruit ; on ne fait alors rien.
    if let Some(app) = APP.try_with(|cell| cell.get().cloned()).ok().flatten() {
        f(&app);
    }
}

/// L'action d'un raccourci global : une fonction sans capture par mode.
fn action(mode: Mode) -> fn() {
    match mode {
        Mode::Bar => || with(|a| a.run_mode(Mode::Bar)),
        Mode::Area => || with(|a| a.run_mode(Mode::Area)),
        Mode::Window => || with(|a| a.run_mode(Mode::Window)),
        Mode::Screen => || with(|a| a.run_mode(Mode::Screen)),
        Mode::Text => || with(|a| a.run_mode(Mode::Text)),
        Mode::Color => || with(|a| a.run_mode(Mode::Color)),
        Mode::Measure => || with(|a| a.run_mode(Mode::Measure)),
        Mode::Last => || with(|a| a.run_mode(Mode::Last)),
        Mode::Scroll => || with(|a| a.run_mode(Mode::Scroll)),
    }
}

pub struct App {
    mtm: MainThreadMarker,
    icon: MenuBarIcon,
    menu: Retained<NSMenu>,
    /// Un raccourci global par mode, inscrit au registre partagé (sans conflit).
    shortcuts: Vec<(Mode, GlobalShortcut)>,
    /// Refus récents d'un raccourci, à afficher dans l'onglet Raccourcis.
    messages: RefCell<HashMap<&'static str, String>>,
    bar: CaptureBar,
    color_panel: ColorPanel,
    overlay: toolbox_kit::screen_overlay::ScreenOverlay,
    thumbnail: Thumbnail,
    /// Sélection en cours sur le calque (zone ou fenêtre).
    selecting: RefCell<Selecting>,
    /// La dernière capture, tant que la vignette est là.
    shot: RefCell<Option<CurrentShot>>,
    thumb_timer: RefCell<Option<toolbox_kit::system::Timer>>,
    capture_timer: RefCell<Option<toolbox_kit::system::Timer>>,
    purge_timer: RefCell<Option<toolbox_kit::system::Timer>>,
    /// Ce que le minuteur de capture doit capturer (le calque a disparu entre-temps).
    pending: std::cell::Cell<Option<Pending>>,
    /// À quoi sert la capture en cours : image, texte (OCR) ou écran figé (mesure).
    purpose: std::cell::Cell<Purpose>,
    /// Mode de la capture en cours (pour l'historique).
    capture_mode: std::cell::Cell<Mode>,
    /// Mesure en cours sur l'écran figé.
    measuring: RefCell<Option<crate::measure::Session>>,
    /// Mode qui attend qu'un menu ait fini de s'effacer.
    after_menu: std::cell::Cell<Option<Mode>>,
    /// Mode qui attend son écran figé.
    freezing: std::cell::Cell<Option<Mode>>,
    /// L'écran figé où l'on choisit, et les fenêtres d'alors.
    frozen: RefCell<Option<capture::Frozen>>,
    frozen_windows: RefCell<Vec<WindowInfo>>,
    /// L'écran figé affiché sous la barre, ouverte par-dessus un menu.
    backdrop: RefCell<Option<FrozenBackdrop>>,
    toast: Toast,
    settings_window: RefCell<Option<SettingsUi>>,
    settings_target: Retained<SettingsTarget>,
    observers: RefCell<Vec<Observer>>,
    /// Apparence et accent imposés par OFA, tels que vus la dernière fois.
    shared_look: RefCell<(Option<Appearance>, Option<Accent>)>,
}

impl App {
    /// Crée l'app et l'installe pour ce thread. À appeler une fois, au lancement.
    pub fn install(mtm: MainThreadMarker, menu: Retained<NSMenu>) {
        appearance::apply(mtm, appearance::effective());
        let icon = MenuBarIcon::new(mtm, SYMBOL, LABEL);
        icon.set_menu(&menu);
        icon.set_visible(toolbox::icon_visible(BUNDLE_ID).unwrap_or(true));
        fix_layout_defaults();
        let shortcuts = Mode::ALL
            .into_iter()
            .map(|mode| {
                let shortcut = GlobalShortcut::new(
                    BUNDLE_ID,
                    "NFF",
                    mode.id(),
                    mode.title(),
                    prefs::shortcut(mode),
                    action(mode),
                );
                (mode, shortcut)
            })
            .collect();
        let app = Rc::new(Self {
            mtm,
            icon,
            menu,
            shortcuts,
            messages: RefCell::default(),
            bar: CaptureBar::new(mtm),
            color_panel: ColorPanel::new(mtm),
            overlay: toolbox_kit::screen_overlay::ScreenOverlay::new(mtm),
            thumbnail: Thumbnail::new(mtm),
            selecting: RefCell::new(Selecting::None),
            shot: RefCell::default(),
            thumb_timer: RefCell::default(),
            capture_timer: RefCell::default(),
            purge_timer: RefCell::default(),
            pending: std::cell::Cell::new(None),
            purpose: std::cell::Cell::new(Purpose::Shot),
            capture_mode: std::cell::Cell::new(Mode::Area),
            measuring: RefCell::default(),
            after_menu: std::cell::Cell::new(None),
            freezing: std::cell::Cell::new(None),
            frozen: RefCell::default(),
            frozen_windows: RefCell::default(),
            backdrop: RefCell::default(),
            toast: Toast::new(mtm),
            settings_window: RefCell::default(),
            settings_target: SettingsTarget::new(mtm),
            observers: RefCell::default(),
            shared_look: RefCell::new((appearance::shared(), accent::shared())),
        });
        APP.with(|cell| {
            let _ = cell.set(app.clone());
        });
        app.purge_history();
        capture::set_done(|result| with(|a| a.capture_done(result)));
        crate::ocr::set_done(|result| with(|a| a.text_recognized(result)));
        // Reprend les raccourcis choisis dans OFA pendant que NFF était arrêté.
        for (mode, shortcut) in &app.shortcuts {
            let current = shortcut.start();
            prefs::set_shortcut(*mode, current.as_ref());
            tracing::info!(mode = mode.id(), actif = shortcut.is_active(), "raccourci");
        }
        app.observers
            .borrow_mut()
            .push(toolbox::observe(|| with(App::toolbox_changed))); // Développement : ouvre la barre au lancement (vérifier son dessin).
        // Développement : reconnaissance du texte d'une image (mesure du temps).
        if let Some(path) = std::env::var_os("NFF_DEV_OCR") {
            let path = path.to_string_lossy().into_owned();
            if let Some(image) = objc2_app_kit::NSImageRep::imageRepWithContentsOfFile(
                &objc2_foundation::NSString::from_str(&path),
            )
            .and_then(|rep| rep.downcast::<objc2_app_kit::NSBitmapImageRep>().ok())
            .and_then(|rep| rep.CGImage())
            {
                crate::ocr::recognize(&image);
            }
        }
        // Développement : ouvre l'éditeur sur une image (avec des objets d'essai si
        // NFF_DEV_EDITOR_DEMO est défini), sans capture.
        if let Some(path) = std::env::var_os("NFF_DEV_EDITOR") {
            let path = std::path::PathBuf::from(path);
            if let Some(image) = objc2_app_kit::NSImageRep::imageRepWithContentsOfFile(
                &objc2_foundation::NSString::from_str(&path.to_string_lossy()),
            )
            .and_then(|rep| rep.downcast::<objc2_app_kit::NSBitmapImageRep>().ok())
            .and_then(|rep| rep.CGImage())
            {
                let (w, h) = capture::pixel_size(&image);
                // Pixels par point (2 par défaut ; NFF_DEV_EDITOR_SCALE=1 pour un écran 1×).
                let scale = std::env::var("NFF_DEV_EDITOR_SCALE")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(2.0);
                let points = objc2_foundation::NSSize::new(w as f64 / scale, h as f64 / scale);
                if let Err(message) = crate::editor::open_shot(mtm, &image, points, &path) {
                    tracing::warn!(%message, "éditeur non ouvert");
                }
                if std::env::var_os("NFF_DEV_EDITOR_DEMO").is_some() {
                    crate::editor::add_demo_items();
                    // NFF_DEV_EDITOR_ROTATE="right right left" : rotations à la suite.
                    for turn in std::env::var("NFF_DEV_EDITOR_ROTATE")
                        .unwrap_or_default()
                        .split(' ')
                    {
                        crate::editor::dev_rotate(turn);
                    }
                }
            }
        }
        // Développement : une autre image, 3 s après, dans le même éditeur (comme deux
        // captures de suite). NFF_DEV_EDITOR_CLOSE : la fenêtre est fermée entre les deux.
        if std::env::var_os("NFF_DEV_EDITOR_NEXT").is_some() {
            if std::env::var_os("NFF_DEV_EDITOR_CLOSE").is_some() {
                std::mem::forget(system::after(2.0, crate::editor::dev_close));
            }
            std::mem::forget(system::after(3.0, || {
                let path = std::env::var_os("NFF_DEV_EDITOR_NEXT").unwrap_or_default();
                let path = std::path::Path::new(&path);
                let Some(image) = capture::load(path) else {
                    return;
                };
                let (w, h) = capture::pixel_size(&image);
                let points = objc2_foundation::NSSize::new(w as f64, h as f64);
                let mtm = MainThreadMarker::new().expect("thread principal");
                if let Err(message) = crate::editor::open_shot(mtm, &image, points, path) {
                    tracing::warn!(%message, "éditeur non ouvert");
                }
            }));
        }
        // Développement : ouvre le panneau de la pipette sur l'orange de la spec.
        if std::env::var_os("NFF_DEV_COLOR").is_some() {
            std::mem::forget(system::after(1.0, || {
                with(|a| a.color_picked(picker::from_hex("#FF9F0A")))
            }));
        }
        // Développement : history, colors, settings, last, capture (200 × 120 pt au coin de l'écran),
        // ou le chemin d'une image à garder au premier plan.
        if std::env::var_os("NFF_DEV_OPEN").is_some() {
            std::mem::forget(system::after(1.0, || with(App::dev_open)));
        }
        if std::env::var_os("NFF_DEV_CAPTURABLE").is_some() {
            std::mem::forget(system::after(1.0, || with(|a| a.run_mode(Mode::Bar))));
        }
    }

    fn dev_open(&self) {
        // NFF_DEV_SELECT="x,y,l,h" : 1,5 s après, trace cette zone (points AppKit) sur
        // le calque, ou clique en x,y si elle est vide.
        if std::env::var_os("NFF_DEV_SELECT").is_some() {
            std::mem::forget(system::after(1.5, || {
                use toolbox_kit::screen_overlay::OverlayEvent as E;
                let zone: Vec<f64> = std::env::var("NFF_DEV_SELECT")
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|p| p.trim().parse().ok())
                    .collect();
                let [x, y, w, h] = zone[..] else { return };
                let point = objc2_foundation::NSPoint::new;
                with(|a| {
                    a.overlay_event(E::Moved(point(x, y)));
                    a.overlay_event(E::Down(point(x, y)));
                    a.overlay_event(E::Up(point(x + w, y + h)));
                });
            }));
        }
        let what = std::env::var("NFF_DEV_OPEN").unwrap_or_default();
        match what.as_str() {
            "area" => self.run_mode(Mode::Area),
            "window" => self.run_mode(Mode::Window),
            "screen" => self.run_mode(Mode::Screen),
            "measure" => self.run_mode(Mode::Measure),
            "history" => self.open_history(),
            "colors" => self.open_colors(),
            "settings" => self.open_settings(),
            "last" => self.run_mode(Mode::Last),
            // La dernière capture, puis la précédente dans la même fenêtre.
            "switch" => {
                self.run_mode(Mode::Last);
                std::mem::forget(system::after(2.0, || {
                    if let Some((entry, png)) = crate::history::second_latest() {
                        with(|a| a.annotate_capture(&entry, Some(png)));
                    }
                }));
            }
            // Capture défilante d'une zone donnée : NFF_DEV_SCROLL="x,y,l,h" (points AppKit).
            "scroll" => {
                let v: Vec<f64> = std::env::var("NFF_DEV_SCROLL")
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|p| p.trim().parse().ok())
                    .collect();
                if let [x, y, w, h] = v[..] {
                    crate::scroll::start(
                        self.mtm,
                        nff_core::geometry::Rect::new(x, y, w, h),
                        main_height(self.mtm),
                    );
                }
            }
            "capture" => {
                self.purpose.set(Purpose::Shot);
                self.schedule_capture(Pending::Rect(nff_core::geometry::Rect::new(
                    0.0, 0.0, 200.0, 120.0,
                )));
            }
            path => {
                let path = std::path::PathBuf::from(path);
                if let Some(image) = capture::load(&path) {
                    let (w, h) = capture::pixel_size(&image);
                    let points = objc2_foundation::NSSize::new(w as f64 / 2.0, h as f64 / 2.0);
                    crate::floating::float(self.mtm, image, points, path);
                }
            }
        }
    }

    fn slot(&self, mode: Mode) -> Option<&GlobalShortcut> {
        self.shortcuts
            .iter()
            .find(|(m, _)| *m == mode)
            .map(|(_, s)| s)
    }

    pub fn shortcut(&self, mode: Mode) -> Option<Shortcut> {
        self.slot(mode).and_then(GlobalShortcut::current)
    }

    /// Le domaine partagé a changé : raccourcis modifiés dans OFA, icône
    /// regroupée, apparence imposée.
    fn toolbox_changed(&self) {
        let mut changed = false;
        for (mode, shortcut) in &self.shortcuts {
            if let Some(new) = shortcut.sync_from_registry() {
                prefs::set_shortcut(*mode, new.as_ref());
                changed = true;
            }
        }
        self.icon
            .set_visible(toolbox::icon_visible(BUNDLE_ID).unwrap_or(true));
        appearance::apply(self.mtm, appearance::effective());
        // Apparence ou accent imposés (ou rendus) par OFA : contrôles à griser.
        let look = (appearance::shared(), accent::shared());
        if self.shared_look.replace(look.clone()) != look {
            changed = true;
        }
        if changed {
            self.refresh_settings();
        }
    }

    // --- Modes ----------------------------------------------------------------------

    /// Un mode choisi dans un menu, ou demandé par OFA : le menu finit de s'effacer
    /// avant qu'on photographie l'écran.
    pub fn run_mode_after_menu(&self, mode: Mode) {
        self.after_menu.set(Some(mode));
        *self.capture_timer.borrow_mut() = Some(system::after(MENU_FADE_SECONDS, || {
            with(|a| {
                if let Some(mode) = a.after_menu.take() {
                    a.run_mode(mode);
                }
            });
        }));
    }

    /// Un mode lancé (raccourci, menu, barre, URL).
    pub fn run_mode(&self, mode: Mode) {
        tracing::info!(mode = mode.id(), "mode");
        self.after_menu.set(None);
        if mode == Mode::Bar {
            self.toggle_bar();
            return;
        }
        // Barre ouverte sur un écran figé : on choisit dessus. Gardé affiché jusqu'au
        // calque, pour que l'écran en direct ne réapparaisse pas entre les deux.
        let backdrop = self.backdrop.take();
        let frozen = backdrop.as_ref().and_then(|_| self.frozen.take());
        // La barre part : lui laisser le temps de disparaître de l'image.
        let settle = self.bar.is_visible();
        self.bar.dismiss();
        self.freezing.set(None);
        *self.frozen.borrow_mut() = None;
        if matches!(
            mode,
            Mode::Area | Mode::Window | Mode::Screen | Mode::Scroll | Mode::Text | Mode::Measure
        ) {
            self.color_panel.dismiss();
            if !self.ensure_permission() {
                return;
            }
            self.capture_mode.set(mode);
            if mode == Mode::Scroll && !crate::scroll::has_permission(self.mtm) {
                return;
            }
            self.purpose.set(match mode {
                Mode::Scroll => Purpose::Scroll,
                Mode::Text => Purpose::Text,
                Mode::Measure => Purpose::Freeze,
                _ => Purpose::Shot,
            });
            // La capture défilante a besoin de l'écran en direct.
            if let Some(frozen) = frozen.filter(|_| mode != Mode::Scroll) {
                *self.frozen.borrow_mut() = Some(frozen);
            } else if prefs::freeze_screen()
                && matches!(mode, Mode::Area | Mode::Window | Mode::Text)
            {
                self.freezing.set(Some(mode));
                if settle {
                    *self.capture_timer.borrow_mut() =
                        Some(system::after(SETTLE_SECONDS, || with(App::freeze)));
                } else {
                    // Tout de suite, avant la moindre fenêtre de NFF : un menu ouvert se
                    // ferme dès que le calque prend le clavier.
                    self.freeze();
                }
                return;
            }
            match mode {
                Mode::Area | Mode::Text => self.start_area(),
                Mode::Scroll => self.start_area_or_window(),
                Mode::Window => self.start_window(),
                _ => self.capture_screen(),
            }
            return;
        }
        if mode == Mode::Color {
            self.color_panel.dismiss();
            picker::pick(|picked| with(|a| a.color_picked(picked)));
            return;
        }
        if mode == Mode::Last {
            // La plus récente de l'historique, avec ses annotations s'il y en a ;
            // sans historique, le dernier projet annoté.
            match crate::history::latest() {
                Some((entry, png)) => self.annotate_capture(&entry, Some(png)),
                None => {
                    if let Err(message) = crate::editor::open_last(self.mtm) {
                        self.toast.show(&format!("Dernière capture : {message}"));
                    }
                }
            }
        }
    }

    /// Ouvre ou ferme la barre. Elle prend le clavier, ce qui ferme un menu ouvert :
    /// dans ce cas seulement, l'écran est d'abord figé, et reste affiché dessous.
    fn toggle_bar(&self) {
        self.freezing.set(None);
        let menu_open = || {
            windows::with_menus(main_height(self.mtm))
                .iter()
                .any(|w| w.menu)
        };
        if !self.bar.is_visible()
            && prefs::freeze_screen()
            && capture::has_permission()
            && menu_open()
        {
            self.purpose.set(Purpose::Shot);
            self.freezing.set(Some(Mode::Bar));
            self.freeze();
            return;
        }
        let shortcuts: Vec<(Mode, Option<Shortcut>)> =
            Mode::ALL.iter().map(|m| (*m, self.shortcut(*m))).collect();
        self.bar.toggle(&shortcuts);
    }

    /// La barre s'est fermée (⎋, clic ailleurs) : l'écran figé dessous part avec elle.
    pub fn bar_closed(&self) {
        if self.backdrop.take().is_some() {
            *self.frozen.borrow_mut() = None;
        }
    }

    /// Barre : un clic sur une icône lance le mode (ou le sélectionne seulement,
    /// selon le réglage `barClickLaunches`).
    pub fn select_bar_mode(&self, mode: Mode) {
        self.bar.select(mode);
        if prefs::bar_click_launches() {
            self.run_mode(mode);
        }
    }

    pub fn move_bar_selection(&self, step: isize) {
        self.bar.move_selection(step);
    }

    /// Barre : « Capturer » ou ↩ lance le mode sélectionné.
    pub fn capture_from_bar(&self) {
        self.run_mode(self.bar.selected());
    }

    /// Taille de la barre de capture : Fine, Standard ou XL.
    pub fn set_bar_size(&self, size: nff_core::BarSize) {
        prefs::set_bar_size(size);
        let shortcuts: Vec<(Mode, Option<Shortcut>)> =
            Mode::ALL.iter().map(|m| (*m, self.shortcut(*m))).collect();
        self.bar.set_size(size, &shortcuts);
        tracing::info!(taille = size.code(), "taille de la barre");
        self.refresh_settings();
    }

    /// Bouton de fermeture de la barre.
    pub fn run_mode_close_bar(&self) {
        self.bar.dismiss();
    }

    // --- Pipette ---------------------------------------------------------------------

    fn color_space() -> nff_core::color::Space {
        if prefs::keep_p3() {
            nff_core::color::Space::DisplayP3
        } else {
            nff_core::color::Space::Srgb
        }
    }

    /// Couleur prélevée : le format par défaut est copié, elle rejoint
    /// l'historique, et le panneau des formats s'ouvre (si réglé).
    fn color_picked(&self, picked: Option<Picked>) {
        let Some(picked) = picked else {
            tracing::info!("pipette annulée");
            return;
        };
        let mut history = prefs::color_history();
        nff_core::color::push_history(&mut history, &picked.srgb.hex());
        prefs::set_color_history(&history);
        self.copy_color(picked, prefs::color_format());
        if prefs::show_color_panel() {
            self.color_panel
                .show(picked, Self::color_space(), prefs::color_format(), &history);
        }
    }

    /// Copie `picked` dans le format demandé et le dit.
    fn copy_color(&self, picked: Picked, format: nff_core::color::Format) {
        let space = Self::color_space();
        let rgb = match space {
            nff_core::color::Space::Srgb => picked.srgb,
            nff_core::color::Space::DisplayP3 => picked.p3,
        };
        let text = rgb.format(format, space);
        copy_text(&text);
        // Jamais la couleur dans les logs : seulement le format.
        tracing::info!(format = format.code(), "couleur copiée");
        self.toast.show(&format!("{text} copié"));
    }

    /// « Copier » d'un format dans le panneau.
    pub fn copy_color_format(&self, format: nff_core::color::Format) {
        if let Some(picked) = self.color_panel.current() {
            self.copy_color(picked, format);
        }
    }

    /// Une pastille « Récentes » : la couleur revient dans le panneau, copiée.
    pub fn show_recent_color(&self, index: usize) {
        let history = prefs::color_history();
        let Some(picked) = history.get(index).and_then(|hex| picker::from_hex(hex)) else {
            return;
        };
        self.copy_color(picked, prefs::color_format());
        self.color_panel
            .show(picked, Self::color_space(), prefs::color_format(), &history);
    }

    pub fn close_color_panel(&self) {
        self.color_panel.dismiss();
    }

    pub fn set_color_format(&self, format: nff_core::color::Format) {
        prefs::set_color_format(format);
        self.refresh_settings();
    }

    pub fn set_keep_p3(&self, on: bool) {
        prefs::set_keep_p3(on);
        self.refresh_settings();
    }

    pub fn set_show_color_panel(&self, on: bool) {
        prefs::set_show_color_panel(on);
    }

    pub fn clear_color_history(&self) {
        prefs::set_color_history(&[]);
        tracing::info!("historique des couleurs effacé");
        self.refresh_settings();
    }

    // --- Sortie (menu Options de la barre, onglet Enregistrement) -----------------

    pub fn set_save_folder(&self, folder: SaveFolder) {
        prefs::set_save_folder(&folder);
        // Le nom d'un dossier choisi peut être personnel : il reste hors du journal.
        let custom = matches!(folder, nff_core::output::SaveFolder::Custom(_));
        tracing::info!(personnalisé = custom, "dossier d'enregistrement");
        self.refresh_settings();
    }

    pub fn choose_other_folder(&self) {
        self.bar.dismiss();
        if let Some(path) = dialogs::choose_folder(self.mtm, "Choisir") {
            self.set_save_folder(SaveFolder::Custom(path));
        }
    }

    pub fn set_after_capture(&self, after: AfterCapture) {
        prefs::set_after_capture(after);
        tracing::info!(après = after.code(), "après la capture");
        self.refresh_settings();
    }

    /// « Partager vers ▸ » : le service retenu, et la sortie qui l'utilise.
    pub fn set_share_service(&self, title: &str) {
        prefs::set_share_service(title);
        self.set_after_capture(AfterCapture::Share);
    }

    // --- Réglages -------------------------------------------------------------------

    fn settings_state(&self) -> SettingsState {
        SettingsState {
            login: login_item::status(),
            icon_visible: toolbox::icon_visible(BUNDLE_ID).unwrap_or(true),
            shortcuts: Mode::ALL.iter().map(|m| (*m, self.shortcut(*m))).collect(),
            messages: self.messages.borrow().clone(),
            save_folder: prefs::save_folder(),
            after_capture: prefs::after_capture(),
            share_service: prefs::share_service(),
            bar_size: prefs::bar_size(),
            bar_click_launches: prefs::bar_click_launches(),
            thumbnail_timeout: prefs::thumbnail_timeout(),
            file_template: prefs::file_template(),
            export_scale: prefs::export_scale(),
            convert_srgb: prefs::convert_srgb(),
            hide_desktop_icons: prefs::hide_desktop_icons(),
            freeze_screen: prefs::freeze_screen(),
            thumbnail_corner: prefs::thumbnail_corner(),
            capture_sound: prefs::capture_sound(),
            scroll_speed: prefs::scroll_speed(),
            scroll_max: prefs::scroll_max_height(),
            retention: prefs::retention(),
            history_count: crate::history::count(),
            pinned_count: crate::history::pinned_count(),
            float_opacity: prefs::float_opacity(),
            floats_in_captures: prefs::floats_in_captures(),
            wheel_zoom_key: prefs::wheel_zoom_key(),
            color_format: prefs::color_format(),
            keep_p3: prefs::keep_p3(),
            show_color_panel: prefs::show_color_panel(),
            color_history_len: prefs::color_history().len(),
            measure_unit: prefs::measure_unit(),
            measure_format: prefs::measure_format(),
            edge_tolerance: prefs::edge_tolerance(),
        }
    }

    pub fn open_settings(&self) {
        self.bar.dismiss();
        let state = self.settings_state();
        let mut window = self.settings_window.borrow_mut();
        match window.as_ref() {
            None => *window = Some(settings::window(self.mtm, &self.settings_target, &state)),
            Some(ui) => ui.refresh(self.mtm, &self.settings_target, &state),
        }
        if let Some(ui) = window.as_ref() {
            ui.show(self.mtm);
        }
    }

    /// Reconstruit les Réglages, après coup (le contrôle qui a déclenché le
    /// changement est peut-être dans la page remplacée).
    fn refresh_settings(&self) {
        if self.settings_window.borrow().is_none() {
            return;
        }
        system::on_main_thread(|| {
            with(|a| {
                let state = a.settings_state();
                if let Some(ui) = a.settings_window.borrow().as_ref() {
                    ui.refresh(a.mtm, &a.settings_target, &state);
                }
            })
        });
    }

    pub fn set_appearance(&self, choice: Appearance) {
        appearance::save(choice);
        appearance::apply(self.mtm, appearance::effective());
    }

    pub fn set_accent(&self, choice: Accent) {
        accent::save(&choice);
        tracing::info!(accent = %choice.code(), "accentuation");
        self.refresh_settings();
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

    // --- Raccourcis -----------------------------------------------------------------

    pub fn suspend_shortcut(&self, mode: Mode) {
        if let Some(slot) = self.slot(mode) {
            slot.suspend();
        }
    }

    pub fn resume_shortcut(&self, mode: Mode) {
        if let Some(slot) = self.slot(mode) {
            slot.resume();
        }
    }

    /// Nouveau raccourci d'un mode (`None` : aucun). Refusé s'il est pris par un
    /// autre outil (même arrêté), un autre mode de NFF ou une autre app.
    pub fn change_shortcut(&self, mode: Mode, new: Option<Shortcut>) {
        let Some(slot) = self.slot(mode) else { return };
        match slot.change(new.clone()) {
            Ok(()) => {
                prefs::set_shortcut(mode, new.as_ref());
                self.messages.borrow_mut().remove(mode.id());
            }
            Err(refusal) => {
                let kept = slot
                    .current()
                    .map_or("Aucun raccourci n'est défini.".to_owned(), |s| {
                        format!("{s} est conservé.")
                    });
                if let Some(shortcut) = &new {
                    self.messages
                        .borrow_mut()
                        .insert(mode.id(), format!("{} {kept}", refusal.message(shortcut)));
                }
                tracing::warn!(mode = mode.id(), ?refusal, "raccourci refusé");
            }
        }
        self.refresh_settings();
    }

    /// Rétablit le raccourci par défaut d'un mode.
    pub fn reset_shortcut(&self, mode: Mode) {
        self.change_shortcut(mode, Some(prefs::default_shortcut(mode)));
    }

    // --- Menu -----------------------------------------------------------------------

    pub fn fill_menu(&self) {
        let shortcuts: Vec<(Mode, Option<Shortcut>)> =
            Mode::ALL.iter().map(|m| (*m, self.shortcut(*m))).collect();
        menu::fill(self.mtm, &self.menu, &shortcuts);
    }
}

/// Met `text` dans le presse-papiers (NFP le retrouvera dans son historique).
fn copy_text(text: &str) {
    let pasteboard = objc2_app_kit::NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    // SAFETY: type de presse-papiers fourni par AppKit.
    unsafe {
        pasteboard.setString_forType(
            &objc2_foundation::NSString::from_str(text),
            objc2_app_kit::NSPasteboardTypeString,
        )
    };
}

// --- Captures (J3) ------------------------------------------------------------------

/// Ce que fait le calque.
enum Selecting {
    None,
    /// Zone : point de départ du glisser, s'il a commencé.
    Area {
        start: Option<(f64, f64)>,
    },
    /// Fenêtre : celles à l'écran, et celle survolée.
    Window {
        windows: Vec<WindowInfo>,
        hover: Option<usize>,
    },
    /// Au choix (capture défilante) : un clic prend la fenêtre survolée, un
    /// glisser trace une zone.
    AreaOrWindow {
        start: Option<(f64, f64)>,
        windows: Vec<WindowInfo>,
        hover: Option<usize>,
    },
}

/// À quoi sert une capture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// Une image : vignette, copie, enregistrement…
    Shot,
    /// Du texte reconnu (⌃⇧T).
    Text,
    /// L'écran figé pour la mesure (⌃⌥M).
    Freeze,
    /// Une image de la capture défilante en cours.
    Scroll,
}

/// Ce qu'il reste à capturer une fois le calque retiré de l'écran.
#[derive(Clone, Copy)]
enum Pending {
    Rect(nff_core::geometry::Rect),
    Window { id: u32, shadow: bool },
}

/// La dernière capture : image, taille en points, PNG temporaire, et où elle a
/// été enregistrée (une seule fois).
struct CurrentShot {
    image: objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>,
    points: objc2_foundation::NSSize,
    temp: std::path::PathBuf,
    saved: Option<std::path::PathBuf>,
    /// Son numéro dans l'historique (s'il n'est pas coupé).
    history: Option<i64>,
}

/// Durée du fondu d'un menu qui se ferme.
const MENU_FADE_SECONDS: f64 = 0.25;

/// Le calque retire ses fenêtres ; on laisse l'écran se redessiner avant de capturer.
const SETTLE_SECONDS: f64 = 0.05;
/// Durée de garde de l'historique : vérifiée au lancement, puis toutes les heures.
const PURGE_EVERY: f64 = 3_600.0;

fn main_height(mtm: MainThreadMarker) -> f64 {
    objc2_app_kit::NSScreen::screens(mtm)
        .iter()
        .next()
        .map_or(0.0, |s| s.frame().size.height)
}

fn to_rect(r: objc2_foundation::NSRect) -> nff_core::geometry::Rect {
    nff_core::geometry::Rect::new(r.origin.x, r.origin.y, r.size.width, r.size.height)
}

fn to_ns(r: nff_core::geometry::Rect) -> objc2_foundation::NSRect {
    objc2_foundation::NSRect::new(
        objc2_foundation::NSPoint::new(r.x, r.y),
        objc2_foundation::NSSize::new(r.width, r.height),
    )
}

/// Date et heure locales, pour le nom du fichier.
fn now_parts() -> ((i32, u32, u32), (u32, u32, u32)) {
    use objc2_foundation::{NSCalendar, NSCalendarUnit, NSDate};
    let calendar = NSCalendar::currentCalendar();
    let date = NSDate::now();
    let part = |unit| calendar.component_fromDate(unit, &date) as u32;
    (
        (
            part(NSCalendarUnit::Year) as i32,
            part(NSCalendarUnit::Month),
            part(NSCalendarUnit::Day),
        ),
        (
            part(NSCalendarUnit::Hour),
            part(NSCalendarUnit::Minute),
            part(NSCalendarUnit::Second),
        ),
    )
}

/// Dossier des PNG temporaires (vignette, glisser-déposer, partage).
fn temp_dir() -> std::path::PathBuf {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Caches").join(BUNDLE_ID).join("shots")
}

/// `dossier/nom.png`, ou `nom (2).png` s'il existe déjà.
fn unique_path(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    if !path.exists() {
        return path;
    }
    let stem = name.trim_end_matches(".png");
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).png")))
        .find(|p| !p.exists())
        .unwrap_or(path)
}

impl App {
    /// Permission « Enregistrement de l'écran » : on explique avant l'invite de macOS.
    fn ensure_permission(&self) -> bool {
        if capture::has_permission() {
            return true;
        }
        if dialogs::confirm(
            self.mtm,
            "NFF a besoin d'enregistrer l'écran",
            "Pour capturer une zone, une fenêtre ou l'écran, macOS demande la permission « Enregistrement de l'écran ». Rien ne quitte le Mac : les captures restent dans vos dossiers. Une fois NFF autorisé dans Réglages Système, relancez la capture.",
            "Autoriser…",
            false,
        ) && !capture::request_permission()
        {
            system::open_url(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            );
        }
        false
    }

    /// Photographie les écrans avant de montrer le calque.
    fn freeze(&self) {
        let height = main_height(self.mtm);
        let windows = windows::with_menus(height);
        // Mode fenêtre : les menus ouverts et la fenêtre active changent d'aspect dès que
        // le calque arrive, on les prend seuls maintenant.
        let alone = if matches!(self.freezing.get(), Some(Mode::Window | Mode::Bar)) {
            let menus = windows.iter().filter(|w| w.menu);
            let front = windows.iter().find(|w| !w.menu);
            menus.chain(front).cloned().collect()
        } else {
            Vec::new()
        };
        *self.frozen_windows.borrow_mut() = windows;
        let screens = objc2_app_kit::NSScreen::screens(self.mtm)
            .iter()
            .map(|s| to_rect(s.frame()))
            .collect();
        let hide_icons = prefs::hide_desktop_icons() && self.purpose.get() == Purpose::Shot;
        capture::freeze(screens, alone, height, hide_icons, |result| {
            with(|a| a.freeze_done(result));
        });
    }

    /// Les écrans sont figés : on choisit dessus. Sans image, comme avant, en direct.
    fn freeze_done(&self, result: Result<capture::Frozen, String>) {
        let Some(mode) = self.freezing.take() else {
            return;
        };
        match result {
            Ok(mut frozen) => {
                for menu in self
                    .frozen_windows
                    .borrow_mut()
                    .iter_mut()
                    .filter(|w| w.menu)
                {
                    menu.rect = frozen.trim(menu.id, menu.rect);
                }
                *self.frozen.borrow_mut() = Some(frozen);
            }
            Err(message) => tracing::warn!(%message, "écran non figé"),
        }
        match mode {
            Mode::Bar => {
                if self.frozen.borrow().is_some() {
                    let images = self.frozen_images();
                    *self.backdrop.borrow_mut() = Some(FrozenBackdrop::show(self.mtm, &images));
                }
                let shortcuts: Vec<(Mode, Option<Shortcut>)> =
                    Mode::ALL.iter().map(|m| (*m, self.shortcut(*m))).collect();
                self.bar.show(&shortcuts);
            }
            Mode::Window => self.start_window(),
            _ => self.start_area(),
        }
    }

    /// Les images de l'écran figé, à leur place.
    fn frozen_images(&self) -> Vec<(objc2_foundation::NSRect, Retained<objc2_app_kit::NSImage>)> {
        self.frozen
            .borrow()
            .iter()
            .flat_map(|f| &f.screens)
            .map(|(place, image)| {
                let place = to_ns(*place);
                (
                    place,
                    objc2_app_kit::NSImage::initWithCGImage_size(
                        <objc2_app_kit::NSImage as objc2::AnyThread>::alloc(),
                        image,
                        place.size,
                    ),
                )
            })
            .collect()
    }

    /// Le calque de sélection, sur l'écran figé s'il y en a un.
    fn show_overlay(&self) {
        let images = self.frozen_images();
        self.overlay
            .show_frozen(|event| with(|a| a.overlay_event(event)), true, &images);
    }

    fn start_area(&self) {
        *self.selecting.borrow_mut() = Selecting::Area { start: None };
        self.show_overlay();
        self.overlay.set_selection(None, None);
    }

    /// Capture défilante : pointer une fenêtre (clic) ou tracer une zone.
    fn start_area_or_window(&self) {
        let windows = windows::on_screen(main_height(self.mtm));
        *self.selecting.borrow_mut() = Selecting::AreaOrWindow {
            start: None,
            windows,
            hover: None,
        };
        self.overlay.show(|event| with(|a| a.overlay_event(event)));
        let mouse = objc2_app_kit::NSEvent::mouseLocation();
        self.overlay_event(toolbox_kit::screen_overlay::OverlayEvent::Moved(mouse));
    }

    /// Le cadre de la fenêtre, sans déborder de son écran.
    fn on_its_screen(&self, rect: nff_core::geometry::Rect) -> nff_core::geometry::Rect {
        let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        objc2_app_kit::NSScreen::screens(self.mtm)
            .iter()
            .map(|s| to_rect(s.frame()))
            .find(|f| f.contains(center))
            .map_or(rect, |f| rect.clamped(&f))
    }

    fn start_window(&self) {
        let windows = if self.frozen.borrow().is_some() {
            self.frozen_windows.take()
        } else {
            windows::on_screen(main_height(self.mtm))
        };
        *self.selecting.borrow_mut() = Selecting::Window {
            windows,
            hover: None,
        };
        self.show_overlay();
        let mouse = objc2_app_kit::NSEvent::mouseLocation();
        self.overlay_event(toolbox_kit::screen_overlay::OverlayEvent::Moved(mouse));
    }

    /// Plein écran : l'écran sous le pointeur, tout de suite.
    fn capture_screen(&self) {
        let Some(screen) = toolbox_kit::floating_panel::screen_under_mouse(self.mtm) else {
            return;
        };
        self.schedule_capture(Pending::Rect(to_rect(screen.frame())));
    }

    /// Le calque a disparu (ou la barre) : on capture après un instant.
    fn schedule_capture(&self, pending: Pending) {
        self.pending.set(Some(pending));
        *self.capture_timer.borrow_mut() = Some(system::after(SETTLE_SECONDS, || {
            with(|a| {
                let pending = a.pending.take();
                // Prise dans l'écran figé : telle qu'on la voyait en la choisissant.
                let shot = match (a.frozen.take(), &pending) {
                    (Some(frozen), Some(Pending::Rect(rect))) => frozen.cut(*rect),
                    (Some(frozen), Some(Pending::Window { id, shadow })) => {
                        frozen.window(*id, *shadow)
                    }
                    _ => None,
                };
                if let Some(shot) = shot {
                    a.capture_done(Ok(shot));
                    return;
                }
                match pending {
                    // Capture défilante : la zone choisie lance la session (calque parti).
                    Some(Pending::Rect(rect)) if a.purpose.get() == Purpose::Scroll => {
                        crate::scroll::start(a.mtm, rect, main_height(a.mtm));
                    }
                    // La mesure et le texte gardent l'écran tel quel.
                    Some(Pending::Rect(rect))
                        if prefs::hide_desktop_icons() && a.purpose.get() == Purpose::Shot =>
                    {
                        capture::capture_rect_without_icons(rect, main_height(a.mtm));
                    }
                    Some(Pending::Rect(rect)) => capture::capture_rect(rect, main_height(a.mtm)),
                    Some(Pending::Window { id, shadow }) => capture::capture_window(id, shadow),
                    None => {}
                }
            })
        }));
    }

    fn cancel_selection(&self) {
        *self.selecting.borrow_mut() = Selecting::None;
        *self.frozen.borrow_mut() = None;
        self.purpose.set(Purpose::Shot);
        self.overlay.hide();
        tracing::info!("capture annulée");
    }

    /// Souris et clavier sur le calque.
    fn overlay_event(&self, event: toolbox_kit::screen_overlay::OverlayEvent) {
        use toolbox_kit::screen_overlay::OverlayEvent as E;
        if let E::Key(53, _) = event {
            self.cancel_selection();
            return;
        }
        let mut finish: Option<Pending> = None;
        {
            let mut selecting = self.selecting.borrow_mut();
            match &mut *selecting {
                Selecting::None => {}
                Selecting::Area { start } => match event {
                    E::Down(p) => *start = Some((p.x, p.y)),
                    E::Dragged(p) | E::Up(p) => {
                        let Some(origin) = *start else { return };
                        // Une zone ne déborde jamais d'un écran à l'autre.
                        let mut rect = nff_core::geometry::Rect::from_drag(origin, (p.x, p.y));
                        if let Some(screen) = objc2_app_kit::NSScreen::screens(self.mtm)
                            .iter()
                            .find(|s| to_rect(s.frame()).contains(origin))
                        {
                            rect = rect.clamped(&to_rect(screen.frame()));
                        }
                        if matches!(event, E::Up(_)) {
                            if rect.is_tiny() {
                                // Un simple clic : on recommence.
                                *start = None;
                                self.overlay.set_selection(None, None);
                            } else {
                                finish = Some(Pending::Rect(rect));
                            }
                        } else {
                            self.overlay
                                .set_selection(Some(to_ns(rect)), Some(&rect.size_label()));
                        }
                    }
                    _ => {}
                },
                Selecting::AreaOrWindow {
                    start,
                    windows,
                    hover,
                } => match event {
                    // Survol : la fenêtre sous le pointeur, prête au clic.
                    E::Moved(p) if start.is_none() => {
                        let found = windows.iter().position(|w| w.rect.contains((p.x, p.y)));
                        if found != *hover {
                            *hover = found;
                            match found.map(|i| self.on_its_screen(windows[i].rect)) {
                                Some(rect) => self.overlay.set_selection(
                                    Some(to_ns(rect)),
                                    Some(&format!(
                                        "Fenêtre {} · clic, ou glisser pour une zone",
                                        rect.size_label()
                                    )),
                                ),
                                None => self.overlay.set_selection(None, None),
                            }
                        }
                    }
                    E::Down(p) => *start = Some((p.x, p.y)),
                    E::Dragged(p) | E::Up(p) => {
                        let Some(origin) = *start else { return };
                        let mut rect = nff_core::geometry::Rect::from_drag(origin, (p.x, p.y));
                        if let Some(screen) = objc2_app_kit::NSScreen::screens(self.mtm)
                            .iter()
                            .find(|s| to_rect(s.frame()).contains(origin))
                        {
                            rect = rect.clamped(&to_rect(screen.frame()));
                        }
                        let up = matches!(event, E::Up(_));
                        match (up, rect.is_tiny()) {
                            (false, _) => {
                                *hover = None;
                                self.overlay
                                    .set_selection(Some(to_ns(rect)), Some(&rect.size_label()));
                            }
                            (true, false) => finish = Some(Pending::Rect(rect)),
                            // Un simple clic : la fenêtre survolée, s'il y en a une.
                            (true, true) => match hover.and_then(|i| windows.get(i)) {
                                Some(window) => {
                                    finish = Some(Pending::Rect(self.on_its_screen(window.rect)));
                                }
                                None => {
                                    *start = None;
                                    self.overlay.set_selection(None, None);
                                }
                            },
                        }
                    }
                    _ => {}
                },
                Selecting::Window { windows, hover } => match event {
                    E::Moved(p) | E::Dragged(p) => {
                        let found = windows.iter().position(|w| w.rect.contains((p.x, p.y)));
                        if found != *hover {
                            *hover = found;
                            let rect = found.map(|i| windows[i].rect);
                            self.overlay.set_selection(
                                rect.map(to_ns),
                                rect.map(|r| r.size_label()).as_deref(),
                            );
                        }
                    }
                    E::Up(_) => {
                        if let Some(window) = hover.and_then(|i| windows.get(i)) {
                            // ⌥ au clic : sans l'ombre (comme macOS).
                            let option = objc2_app_kit::NSEvent::modifierFlags_class()
                                .contains(objc2_app_kit::NSEventModifierFlags::Option);
                            finish = Some(Pending::Window {
                                id: window.id,
                                shadow: !option,
                            });
                        }
                    }
                    _ => {}
                },
            }
        }
        if let Some(pending) = finish {
            *self.selecting.borrow_mut() = Selecting::None;
            self.overlay.hide();
            self.schedule_capture(pending);
        }
    }

    /// Résultat d'une capture (fil principal).
    fn capture_done(&self, result: Result<Shot, String>) {
        if crate::scroll::is_active() {
            match &result {
                Ok(shot) => crate::scroll::frame(&shot.image),
                Err(message) => {
                    tracing::warn!(%message, "image de la capture défilante impossible");
                    crate::scroll::stop(false);
                }
            }
            return;
        }
        let mut shot = match result {
            Ok(shot) => shot,
            Err(message) => {
                tracing::warn!(%message, "capture impossible");
                self.toast.show(&format!("Capture impossible : {message}"));
                return;
            }
        };
        let (width, height) = capture::pixel_size(&shot.image);
        // Jamais l'image dans les logs : sa taille et le temps seulement.
        tracing::info!(
            ms = shot.elapsed_ms,
            largeur = width,
            hauteur = height,
            "capture"
        );
        match self.purpose.replace(Purpose::Shot) {
            Purpose::Shot => {}
            Purpose::Text => {
                self.toast.show("Lecture du texte…");
                crate::ocr::recognize(&shot.image);
                return;
            }
            Purpose::Freeze => {
                self.start_measure(&shot);
                return;
            }
            Purpose::Scroll => {}
        }
        if let Some(sound) = prefs::capture_sound() {
            toolbox_kit::sounds::play(&sound);
        }
        // Résolution et espace de couleur choisis : la même image partout ensuite.
        if let Some(image) = capture::prepared(
            &shot.image,
            shot.points,
            prefs::export_scale(),
            prefs::convert_srgb(),
        ) {
            shot.image = image;
        }
        let Some(png) = capture::png(&shot.image, shot.points) else {
            self.toast.show("Capture impossible : image illisible");
            return;
        };
        let ((y, m, d), (hh, mm, ss)) = now_parts();
        let name = nff_core::geometry::file_name(&prefs::file_template(), (y, m, d), (hh, mm, ss));
        let name = crate::history::free_name(&name);
        let dir = temp_dir();
        let _ = std::fs::create_dir_all(&dir);
        let temp = dir.join(&name);
        if let Err(error) = std::fs::write(&temp, png.to_vec()) {
            tracing::warn!(%error, "PNG temporaire non écrit");
        }
        let history = crate::history::add(
            &temp,
            self.capture_mode.get(),
            capture::pixel_size(&shot.image),
            shot.points,
        );
        self.thumbnail.dismiss();
        let ns_image = capture::ns_image(&shot);
        *self.shot.borrow_mut() = Some(CurrentShot {
            image: shot.image,
            points: shot.points,
            temp: temp.clone(),
            saved: None,
            history,
        });
        match prefs::after_capture() {
            AfterCapture::Copy => {
                self.copy_shot();
                *self.shot.borrow_mut() = None;
            }
            AfterCapture::Save => {
                self.save_shot();
                *self.shot.borrow_mut() = None;
            }
            AfterCapture::Share => self.share_shot(),
            AfterCapture::Editor => {
                self.open_editor();
                *self.shot.borrow_mut() = None;
            }
            AfterCapture::Pin => {
                self.pin_shot();
                *self.shot.borrow_mut() = None;
            }
            AfterCapture::Float => {
                self.float_shot();
                *self.shot.borrow_mut() = None;
            }
            AfterCapture::Thumbnail => self.show_thumbnail(&ns_image, &temp),
        }
    }

    fn show_thumbnail(&self, image: &objc2_app_kit::NSImage, temp: &std::path::Path) {
        let points = self
            .shot
            .borrow()
            .as_ref()
            .map(|s| s.points)
            .unwrap_or_default();
        self.thumbnail.show(image, points, &temp.to_string_lossy());
        self.arm_thumbnail_timer(prefs::thumbnail_timeout() as f64);
    }

    fn arm_thumbnail_timer(&self, seconds: f64) {
        *self.thumb_timer.borrow_mut() =
            (seconds > 0.0).then(|| system::after(seconds, || with(App::thumbnail_timeout)));
    }

    /// La vignette s'en va seule : comme macOS, la capture est alors enregistrée.
    fn thumbnail_timeout(&self) {
        if self.thumbnail.mouse_inside() {
            self.arm_thumbnail_timer(2.0);
            return;
        }
        self.save_shot();
        self.close_thumbnail();
    }

    fn close_thumbnail(&self) {
        self.thumbnail.dismiss();
        self.thumb_timer.borrow_mut().take();
        *self.shot.borrow_mut() = None;
    }

    fn copy_shot(&self) {
        let shot = self.shot.borrow();
        let Some(shot) = shot.as_ref() else { return };
        self.copy_image(&shot.image, shot.points);
    }

    /// Image dans le presse-papiers (NFP la garde dans son historique).
    pub fn copy_image(
        &self,
        image: &objc2_core_graphics::CGImage,
        points: objc2_foundation::NSSize,
    ) {
        let pasteboard = objc2_app_kit::NSPasteboard::generalPasteboard();
        self.toast
            .show(if capture::copy(image, points, &pasteboard) {
                "Capture copiée"
            } else {
                "Copie impossible : image illisible"
            });
    }

    /// Épingle la capture dans l'historique (même s'il est coupé).
    fn pin_shot(&self) {
        let shot = self.shot.borrow();
        let Some(shot) = shot.as_ref() else { return };
        let id = shot.history.or_else(|| {
            crate::history::insert(
                &shot.temp,
                self.capture_mode.get(),
                capture::pixel_size(&shot.image),
                shot.points,
            )
        });
        match id {
            Some(id) => {
                crate::history::set_pinned(id, true);
                self.toast.show("Épinglée dans l'historique");
            }
            None => self
                .toast
                .show("Épinglage impossible : historique indisponible"),
        }
    }

    fn float_shot(&self) {
        let shot = self.shot.borrow();
        let Some(shot) = shot.as_ref() else { return };
        crate::floating::float(self.mtm, shot.image.clone(), shot.points, shot.temp.clone());
    }

    pub fn thumbnail_pin(&self) {
        self.pin_shot();
        self.close_thumbnail();
    }

    /// Enregistre la capture dans le dossier choisi (une seule fois).
    fn save_shot(&self) {
        let mut shot = self.shot.borrow_mut();
        let Some(shot) = shot.as_mut() else { return };
        if shot.saved.is_some() {
            return;
        }
        if let Some(dest) = self.save_capture_file(&shot.temp) {
            if let Some(id) = shot.history {
                crate::history::set_saved(id, &dest);
            }
            shot.saved = Some(dest);
        }
    }

    /// Copie un PNG dans le dossier d'enregistrement, et le dit.
    pub fn save_capture_file(&self, png: &std::path::Path) -> Option<std::path::PathBuf> {
        let home = std::env::var("HOME").unwrap_or_default();
        let folder = std::path::PathBuf::from(prefs::save_folder().path(&home));
        if let Err(error) = std::fs::create_dir_all(&folder) {
            tracing::warn!(%error, "dossier d'enregistrement inaccessible");
            self.toast
                .show("Enregistrement impossible : dossier inaccessible");
            return None;
        }
        let name = png
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "NFF.png".to_owned());
        let dest = unique_path(&folder, &name);
        match std::fs::copy(png, &dest) {
            Ok(_) => {
                tracing::info!("capture enregistrée");
                self.toast.show(&format!(
                    "Enregistrée dans {}",
                    prefs::save_folder().label()
                ));
                Some(dest)
            }
            Err(error) => {
                tracing::warn!(%error, "capture non enregistrée");
                self.toast.show("Enregistrement impossible");
                None
            }
        }
    }

    /// Partage vers le service choisi dans la barre (AirDrop, Mail…).
    fn share_shot(&self) {
        let Some(temp) = self.shot.borrow().as_ref().map(|s| s.temp.clone()) else {
            return;
        };
        let url = objc2_foundation::NSURL::fileURLWithPath(&objc2_foundation::NSString::from_str(
            &temp.to_string_lossy(),
        ));
        let items =
            objc2_foundation::NSArray::from_slice(&[AsRef::<objc2::runtime::AnyObject>::as_ref(
                &*url,
            )]);
        let wanted = prefs::share_service();
        // SAFETY: une URL de fichier est un élément de partage valide.
        #[allow(deprecated)]
        let services = unsafe { objc2_app_kit::NSSharingService::sharingServicesForItems(&items) };
        let service = services
            .iter()
            .find(|s| Some(s.title().to_string()) == wanted)
            .or_else(|| services.iter().next());
        match service {
            // SAFETY: le service accepte ces éléments (il vient de les annoncer).
            Some(service) => unsafe { service.performWithItems(&items) },
            None => self.toast.show("Aucun service de partage disponible"),
        }
        *self.shot.borrow_mut() = None;
    }

    /// Ouvre l'éditeur d'annotations sur la capture en cours.
    fn open_editor(&self) {
        let shot = self.shot.borrow();
        let Some(shot) = shot.as_ref() else { return };
        if let Err(message) =
            crate::editor::open_shot(self.mtm, &shot.image, shot.points, &shot.temp)
        {
            tracing::warn!(%message, "éditeur non ouvert");
            self.toast
                .show(&format!("Éditeur indisponible : {message}"));
        }
    }

    pub fn thumbnail_annotate(&self) {
        self.thumb_timer.borrow_mut().take();
        self.open_editor();
        self.close_thumbnail();
    }

    /// Message bref (éditeur).
    pub fn notify(&self, text: &str) {
        self.toast.show(text);
    }

    /// Enregistre un PNG (image annotée) dans le dossier choisi.
    pub fn save_png(&self, png: &[u8], name: &str) {
        let home = std::env::var("HOME").unwrap_or_default();
        let folder = std::path::PathBuf::from(prefs::save_folder().path(&home));
        let dest = unique_path(&folder, name);
        match std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&dest, png)) {
            Ok(()) => {
                tracing::info!("image annotée enregistrée");
                self.toast.show(&format!(
                    "Enregistrée dans {}",
                    prefs::save_folder().label()
                ));
            }
            Err(error) => {
                tracing::warn!(%error, "image annotée non enregistrée");
                self.toast.show("Enregistrement impossible");
            }
        }
    }

    pub fn thumbnail_copy(&self) {
        self.copy_shot();
        self.close_thumbnail();
    }

    pub fn thumbnail_save(&self) {
        self.save_shot();
        self.close_thumbnail();
    }

    pub fn thumbnail_delete(&self) {
        if let Some(shot) = self.shot.borrow().as_ref() {
            let _ = std::fs::remove_file(&shot.temp);
            if let Some(id) = shot.history {
                crate::history::remove(id);
            }
        }
        self.toast.show("Capture supprimée");
        self.close_thumbnail();
    }

    /// Glissée vers une autre app : la vignette a fait son travail.
    pub fn thumbnail_dragged(&self) {
        self.close_thumbnail();
    }
}

// --- Capture défilante (J7) -------------------------------------------------------

impl App {
    /// L'image assemblée : elle suit le chemin d'une capture ordinaire.
    pub fn scroll_done(
        &self,
        image: objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>,
        points: objc2_foundation::NSSize,
    ) {
        self.purpose.set(Purpose::Shot);
        self.capture_mode.set(Mode::Scroll);
        self.capture_done(Ok(Shot {
            image,
            points,
            elapsed_ms: 0.0,
        }));
    }
}

// --- Historique, premier plan et couleurs (J6) -------------------------------------------

impl App {
    pub fn open_history(&self) {
        self.bar.dismiss();
        crate::history::open(self.mtm);
    }

    pub fn open_colors(&self) {
        self.color_panel.dismiss();
        crate::colors::open(self.mtm);
    }

    /// Ouvre l'éditeur sur un PNG de NFF (historique, premier plan).
    pub fn annotate_file(&self, png: &std::path::Path, points: objc2_foundation::NSSize) {
        if let Err(message) = crate::editor::open_capture(self.mtm, png, points) {
            tracing::warn!(%message, "éditeur non ouvert");
            self.toast
                .show(&format!("Éditeur indisponible : {message}"));
        }
    }

    pub fn annotate_capture(
        &self,
        entry: &nff_core::history::Entry,
        png: Option<std::path::PathBuf>,
    ) {
        match png {
            Some(png) => self.annotate_file(
                &png,
                objc2_foundation::NSSize::new(entry.points.0, entry.points.1),
            ),
            None => self.toast.show("Image introuvable"),
        }
    }

    /// L'image d'une capture de l'historique, ou un message si elle a disparu.
    fn stored_image(
        &self,
        png: Option<&std::path::Path>,
    ) -> Option<objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>> {
        let image = png.and_then(capture::load);
        if image.is_none() {
            self.toast.show("Image introuvable");
        }
        image
    }

    pub fn copy_capture(&self, entry: &nff_core::history::Entry, png: Option<std::path::PathBuf>) {
        if let Some(image) = self.stored_image(png.as_deref()) {
            let points = objc2_foundation::NSSize::new(entry.points.0, entry.points.1);
            self.copy_image(&image, points);
        }
    }

    pub fn float_capture(&self, entry: &nff_core::history::Entry, png: Option<std::path::PathBuf>) {
        let Some(png) = png else {
            self.toast.show("Image introuvable");
            return;
        };
        if let Some(image) = self.stored_image(Some(&png)) {
            let points = objc2_foundation::NSSize::new(entry.points.0, entry.points.1);
            crate::floating::float(self.mtm, image, points, png);
        }
    }

    /// Nouvelle durée de garde. Si elle efface des captures, on demande d'abord.
    pub fn set_retention(&self, retention: nff_core::history::Retention) {
        if retention == prefs::retention() {
            self.refresh_settings();
            return;
        }
        let doomed = crate::history::purgeable_count(retention);
        let (s, verb) = if doomed > 1 {
            ("s", "seront effacées")
        } else {
            ("", "sera effacée")
        };
        if doomed > 0
            && !dialogs::confirm(
                self.mtm,
                &format!("Garder les captures {} ?", retention.label()),
                &format!(
                    "{doomed} capture{s} plus ancienne{s} {verb} de l'historique maintenant, définitivement. Les captures épinglées et les fichiers que vous avez enregistrés ne sont pas touchés."
                ),
                "Effacer et appliquer",
                true,
            )
        {
            self.refresh_settings();
            return;
        }
        prefs::set_retention(retention);
        crate::history::purge();
        self.refresh_settings();
    }

    /// « Autre durée… » : un nombre de jours tapé.
    pub fn choose_retention(&self) {
        use nff_core::history::Retention;
        let current = match prefs::retention() {
            Retention::Days(days) => days,
            Retention::Off | Retention::Unlimited => 30,
        };
        let Some(text) = dialogs::prompt(
            self.mtm,
            "Garder les captures combien de jours ?",
            &format!("Un nombre de 1 à {}.", Retention::MAX_DAYS),
            &current.to_string(),
            "Choisir",
        ) else {
            return;
        };
        match Retention::parse_days(&text) {
            Some(retention) => self.set_retention(retention),
            None => self.toast.show(&format!(
                "Durée inchangée : tapez un nombre de 1 à {}",
                Retention::MAX_DAYS
            )),
        }
    }

    /// Efface les captures trop anciennes, puis se réarme.
    fn purge_history(&self) {
        crate::history::purge();
        *self.purge_timer.borrow_mut() = Some(system::after(PURGE_EVERY, || {
            with(App::purge_history);
        }));
    }

    pub fn clear_history(&self) {
        let pinned = crate::history::pinned_count();
        let count = crate::history::count() - pinned;
        if dialogs::confirm(
            self.mtm,
            "Vider l'historique des captures ?",
            &format!(
                "{count} captures iront à la Corbeille. Les captures épinglées ({pinned}) et les fichiers que vous avez enregistrés ne sont pas touchés."
            ),
            "Vider",
            true,
        ) {
            crate::history::clear();
            self.refresh_settings();
        }
    }

    pub fn set_floats_in_captures(&self, on: bool) {
        prefs::set_floats_in_captures(on);
        crate::floating::refresh_sharing();
    }

    pub fn set_file_template(&self, template: &str) {
        prefs::set_file_template(template);
        self.refresh_settings();
    }
}

// --- Texte (OCR) et mesure (J4) -----------------------------------------------------

impl App {
    /// Texte reconnu dans la zone : copié (jamais dans les logs).
    fn text_recognized(&self, result: Result<String, String>) {
        match result {
            Ok(text) if !text.trim().is_empty() => {
                let lines = text.lines().count();
                copy_text(&text);
                tracing::info!(lignes = lines, "texte copié");
                let plural = if lines > 1 { "s" } else { "" };
                self.toast
                    .show(&format!("Texte copié ({lines} ligne{plural})"));
            }
            Ok(_) => self.toast.show("Aucun texte reconnu dans cette zone"),
            Err(message) => {
                tracing::warn!(%message, "reconnaissance impossible");
                self.toast.show(&format!("Lecture impossible : {message}"));
            }
        }
    }

    /// Écran figé : le calque de mesure s'ouvre, sans voile.
    fn start_measure(&self, shot: &Shot) {
        let Some(screen) = toolbox_kit::floating_panel::screen_under_mouse(self.mtm) else {
            return;
        };
        let Some(frozen) = crate::measure::Frozen::new(&shot.image, to_rect(screen.frame())) else {
            self.toast.show("Mesure impossible : image illisible");
            return;
        };
        *self.measuring.borrow_mut() = Some(crate::measure::Session::new(frozen));
        let place = screen.frame();
        let image = objc2_app_kit::NSImage::initWithCGImage_size(
            <objc2_app_kit::NSImage as objc2::AnyThread>::alloc(),
            &shot.image,
            place.size,
        );
        self.overlay.show_frozen(
            |event| with(|a| a.measure_event(event)),
            false,
            &[(place, image)],
        );
        let mouse = objc2_app_kit::NSEvent::mouseLocation();
        self.measure_event(toolbox_kit::screen_overlay::OverlayEvent::Moved(mouse));
    }

    fn end_measure(&self) {
        *self.measuring.borrow_mut() = None;
        self.overlay.hide();
    }

    fn redraw_measure(&self) {
        let session = self.measuring.borrow();
        let Some(session) = session.as_ref() else {
            return;
        };
        let (marks, guides) = session.marks(prefs::measure_unit());
        self.overlay.set_marks(&marks, &guides);
    }

    /// Souris et clavier pendant la mesure.
    fn measure_event(&self, event: toolbox_kit::screen_overlay::OverlayEvent) {
        use toolbox_kit::screen_overlay::OverlayEvent as E;
        const ESCAPE: u16 = 53;
        const LEFT: u16 = 123;
        const RIGHT: u16 = 124;
        const DOWN: u16 = 125;
        const UP: u16 = 126;
        if let E::Key(ESCAPE, _) = event {
            self.end_measure();
            tracing::info!("mesure terminée");
            return;
        }
        let shift = objc2_app_kit::NSEvent::modifierFlags_class()
            .contains(objc2_app_kit::NSEventModifierFlags::Shift);
        let tolerance = prefs::edge_tolerance();
        let mut copy = false;
        {
            let mut session = self.measuring.borrow_mut();
            let Some(session) = session.as_mut() else {
                return;
            };
            match event {
                // Flèches : ajuster la mesure d'un pixel (⇧ : 10).
                E::Key(key @ (LEFT | RIGHT | UP | DOWN), _) => {
                    let step = if shift { 10 } else { 1 };
                    if let Some(rect) = session.current.as_mut() {
                        match key {
                            LEFT => rect.width = rect.width.saturating_sub(step).max(1),
                            RIGHT => rect.width += step,
                            UP => rect.height = rect.height.saturating_sub(step).max(1),
                            _ => rect.height += step,
                        }
                    }
                }
                E::Moved(p) => {
                    if shift {
                        // ⇧ : le cadre actuel devient l'ancre, l'élément survolé l'autre.
                        if session.anchor.is_none() {
                            session.anchor = session.current;
                        }
                        session.other = session.frozen.element_at(p, tolerance);
                    } else {
                        session.anchor = None;
                        session.other = None;
                        session.current = session.frozen.element_at(p, tolerance);
                    }
                }
                E::Down(p) => {
                    session.drag_start = Some(p);
                    session.dragged = false;
                }
                E::Dragged(p) => {
                    let Some(start) = session.drag_start else {
                        return;
                    };
                    let rect = nff_core::geometry::Rect::from_drag((start.x, start.y), (p.x, p.y));
                    if !rect.is_tiny() {
                        session.dragged = true;
                        session.anchor = None;
                        session.other = None;
                        session.current = Some(session.frozen.rect_to_pixels(rect));
                    }
                }
                E::Up(_) => {
                    session.drag_start = None;
                    // Un clic copie la mesure ; après un glisser, elle reste affichée
                    // (flèches pour ajuster, clic pour copier).
                    copy = !session.dragged;
                    session.dragged = false;
                }
                E::Key(..) => {}
            }
        }
        if copy {
            let text = self
                .measuring
                .borrow()
                .as_ref()
                .and_then(|s| s.copy_text(prefs::measure_unit(), prefs::measure_format()));
            if let Some(text) = text {
                copy_text(&text);
                tracing::info!("mesure copiée");
                self.toast.show(&format!("{text} copié"));
                self.end_measure();
                return;
            }
        }
        self.redraw_measure();
    }

    pub fn set_measure_unit(&self, unit: nff_core::measure::Unit) {
        prefs::set_measure_unit(unit);
        self.refresh_settings();
    }

    pub fn set_measure_format(&self, format: nff_core::measure::CopyFormat) {
        prefs::set_measure_format(format);
    }

    pub fn set_edge_tolerance(&self, value: u8) {
        prefs::set_edge_tolerance(value);
        self.refresh_settings();
    }
}

/// Un raccourci encore à sa valeur par défaut QWERTY alors que le clavier est
/// autre (AZERTY…) : on le place sur la bonne touche, ici et dans le registre
/// partagé. Un raccourci choisi par l'utilisateur n'est jamais touché.
fn fix_layout_defaults() {
    let combo = |s: &Shortcut| (s.key_code, s.modifiers);
    for mode in Mode::ALL {
        let spec = prefs::spec_shortcut(mode);
        let local = prefs::default_shortcut(mode);
        if combo(&spec) == combo(&local) {
            continue;
        }
        if prefs::shortcut(mode).is_some_and(|s| combo(&s) == combo(&spec)) {
            prefs::set_shortcut(mode, Some(&local));
            tracing::info!(mode = mode.id(), "raccourci par défaut adapté au clavier");
        }
        if let Some(mut registration) = toolbox::registration(mode.id())
            && registration
                .shortcut
                .as_deref()
                .and_then(Shortcut::from_storage)
                .is_some_and(|s| combo(&s) == combo(&spec))
        {
            registration.shortcut = Some(local.to_storage());
            toolbox::register_shortcut(registration);
        }
    }
}
