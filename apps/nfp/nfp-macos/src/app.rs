//! État de NFP, vivant sur le thread principal.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use nfp_core::capture::{file_url_to_path, uti};
use nfp_core::{
    BUNDLE_ID, BarLayout, Inserted, ItemSummary, Kind, LastCopy, LinkPreview, PINBOARD_COLORS,
    PanelBackground, PauseFor, Policy, Retention, Store,
};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenu;
use objc2_foundation::{NSCalendar, NSCalendarUnit, NSDate, NSString, NSUserDefaults};
use toolbox_kit::accessibility;
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::dialogs::{self, AppInfo};
use toolbox_kit::global_shortcut::GlobalShortcut;
use toolbox_kit::hotkey::{Shortcut, keys, modifiers};
use toolbox_kit::login_item;
use toolbox_kit::menu_bar::MenuBarIcon;
use toolbox_kit::quick_look::{self, PreviewSource};
use toolbox_kit::sounds;
use toolbox_kit::system::{self, Observer, Timer};
use toolbox_kit::toast::Toast;
use toolbox_kit::toolbox;
use toolbox_kit::whats_new;

use crate::drag::CardView;
use crate::history_panel::{CardData, HistoryPanel, PanelAction};
use crate::link_preview::Loader;
use crate::pasteboard::{self, Poll, Watcher};
use crate::settings::{self, SettingsState, SettingsTarget, SettingsUi};
use crate::{menu, news, prefs, preview, thumbnail};

const SYMBOL: &str = "list.clipboard";
const LABEL: &str = "NFP — Never Forget a Paste";
/// Purge de la rétention : au lancement, puis toutes les heures.
const PURGE_EVERY: f64 = 3_600.0;
/// Éléments récents montrés dans le menu.
const MENU_RECENT: usize = 5;
/// Cartes construites à l'ouverture, puis à chaque approche de la fin : environ
/// trois largeurs d'écran. Construire tout l'historique d'un coup ralentirait
/// l'ouverture (~2,5 ms par carte).
const PANEL_PAGE: usize = 24;
/// Raccourci d'ouverture par défaut (spec : ⌘⇧V), modifiable dans les Réglages.
pub const OPEN_SHORTCUT: Shortcut = Shortcut {
    key_code: keys::V,
    modifiers: modifiers::COMMAND | modifiers::SHIFT,
    key: Cow::Borrowed("V"),
};
/// Délai entre la fermeture du bandeau et le ⌘V simulé, en secondes.
const PASTE_DELAY: f64 = 0.06;

/// Réglages de collage (spec : `pasteAsPlainTextByDefault`, plus `pasteDirectly`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastePrefs {
    /// Coller dans l'app active (sinon : copier seulement).
    pub paste_directly: bool,
    /// Coller en texte brut par défaut (⌥↩ fait alors l'inverse).
    pub plain_by_default: bool,
}

impl PastePrefs {
    const DIRECT_KEY: &str = "pasteDirectly";
    const PLAIN_KEY: &str = "pasteAsPlainTextByDefault";

    fn load() -> Self {
        Self {
            paste_directly: prefs::bool_or(Self::DIRECT_KEY, true),
            plain_by_default: prefs::bool_or(Self::PLAIN_KEY, false),
        }
    }

    fn save(self) {
        prefs::set_bool(Self::DIRECT_KEY, self.paste_directly);
        prefs::set_bool(Self::PLAIN_KEY, self.plain_by_default);
    }
}

/// Identifiant du raccourci d'ouverture dans le registre de la boîte à outils.
const SHORTCUT_ID: &str = "nfp.open";

/// Clé de réglage du raccourci d'ouverture (spec : `openShortcut`).
const SHORTCUT_KEY: &str = "openShortcut";

/// Raccourci mémorisé ; une chaîne vide = aucun (choisi dans OFA, par exemple).
fn load_shortcut() -> Option<Shortcut> {
    match NSUserDefaults::standardUserDefaults().stringForKey(&NSString::from_str(SHORTCUT_KEY)) {
        Some(text) if text.to_string().is_empty() => None,
        Some(text) => Shortcut::from_storage(&text.to_string()).or(Some(OPEN_SHORTCUT)),
        None => Some(OPEN_SHORTCUT),
    }
}

fn save_shortcut(shortcut: Option<&Shortcut>) {
    let value = NSString::from_str(&shortcut.map(Shortcut::to_storage).unwrap_or_default());
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe {
        NSUserDefaults::standardUserDefaults()
            .setObject_forKey(Some(&value), &NSString::from_str(SHORTCUT_KEY))
    };
}

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Exécute `f` avec l'app, si elle est installée sur ce thread.
pub fn with(f: impl FnOnce(&App)) {
    if let Some(app) = APP.with(|cell| cell.get().cloned()) {
        f(&app);
    }
}

pub fn now() -> i64 {
    NSDate::now().timeIntervalSince1970() as i64
}

/// Dossier des données : `~/Library/Application Support/com.skstudio.nfp/`,
/// ou `NFP_DATA_DIR` (tests et développement).
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NFP_DATA_DIR") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Application Support").join(BUNDLE_ID)
}

pub struct App {
    mtm: MainThreadMarker,
    icon: MenuBarIcon,
    store: RefCell<Option<Store>>,
    watcher: Watcher,
    /// Dernière copie enregistrée, tant qu'elle occupe le presse-papiers.
    last_copy: Cell<LastCopy>,
    policy: RefCell<Policy>,
    poll_timer: RefCell<Option<Timer>>,
    history: HistoryPanel,
    /// Identifiants des cartes affichées, dans l'ordre.
    shown_ids: RefCell<Vec<i64>>,
    /// Liens des cartes chargées dont la page reste à lire : (élément, adresse).
    link_pages: RefCell<HashMap<i64, String>>,
    link_loader: Loader,
    /// Toutes les cartes de la recherche courante sont chargées.
    exhausted: std::cell::Cell<bool>,
    /// Ce que l'éditeur de tableau est en train de faire.
    editing: std::cell::Cell<Editing>,
    /// Raccourci d'ouverture, inscrit au registre partagé de la boîte à outils.
    shortcut: GlobalShortcut,
    settings_window: RefCell<Option<SettingsUi>>,
    settings_target: Retained<SettingsTarget>,
    // Collage dans l'app active.
    paste_prefs: std::cell::Cell<PastePrefs>,
    paste_timer: RefCell<Option<Timer>>,
    asked_accessibility: std::cell::Cell<bool>,
    toast: Toast,
    // Pause : `None` pas de pause, `Some(None)` jusqu'à reprise, `Some(Some(t))` jusqu'à t.
    pause: Cell<Option<Option<i64>>>,
    pause_timer: RefCell<Option<Timer>>,
    purge_timer: RefCell<Option<Timer>>,
    preview_source: Retained<PreviewSource>,
    observers: RefCell<Vec<Observer>>,
}

impl App {
    /// Crée l'app et l'installe pour ce thread. À appeler une fois, au lancement.
    pub fn install(mtm: MainThreadMarker, menu: Retained<NSMenu>) {
        let icon = MenuBarIcon::new(mtm, SYMBOL, LABEL);
        icon.set_menu(&menu);
        // Avant que la base soit créée : NFP a-t-il déjà servi sur ce Mac ?
        let existing_user = data_dir().join("nfp.sqlite").exists();
        let store = match Store::open(&data_dir()) {
            Ok(store) => Some(store),
            Err(error) => {
                tracing::error!(%error, "impossible d'ouvrir l'historique");
                None
            }
        };
        let pause = prefs::paused_until();
        preview::clean();
        let app = Rc::new(Self {
            mtm,
            icon,
            store: RefCell::new(store),
            watcher: Watcher::new(),
            last_copy: Cell::default(),
            policy: RefCell::new(prefs::policy(pause.is_some())),
            poll_timer: RefCell::default(),
            history: HistoryPanel::new(mtm, preview::clean),
            shown_ids: RefCell::default(),
            link_pages: RefCell::default(),
            link_loader: Loader::default(),
            exhausted: std::cell::Cell::new(false),
            editing: std::cell::Cell::new(Editing::None),
            shortcut: GlobalShortcut::new(
                BUNDLE_ID,
                "NFP",
                SHORTCUT_ID,
                "Ouvrir l'historique",
                load_shortcut(),
                || with(App::toggle_history),
            ),
            settings_window: RefCell::default(),
            settings_target: SettingsTarget::new(mtm),
            paste_prefs: std::cell::Cell::new(PastePrefs::load()),
            paste_timer: RefCell::default(),
            asked_accessibility: std::cell::Cell::new(false),
            toast: Toast::new(mtm),
            pause: Cell::new(None),
            pause_timer: RefCell::default(),
            purge_timer: RefCell::default(),
            preview_source: PreviewSource::new(mtm),
            observers: RefCell::default(),
        });
        APP.with(|cell| {
            let _ = cell.set(app.clone());
        });
        // Celle imposée par OFA à toutes les apps, sinon le choix de NFP.
        appearance::apply(mtm, appearance::effective());
        app.history.apply_layout(load_layout());
        app.history.apply_background(prefs::panel_background());
        app.history.set_preview_source(&app.preview_source);
        app.history
            .set_hidden_from_screen_sharing(prefs::hide_from_sharing());
        // Reprend un raccourci choisi dans OFA pendant que NFP était arrêté.
        let shortcut = app.shortcut.start();
        save_shortcut(shortcut.as_ref());
        // Icône séparée, ou regroupée dans OFA (domaine partagé de la boîte à outils).
        app.icon.set_visible(app.icon_visible());
        app.observers
            .borrow_mut()
            .push(toolbox::observe(|| with(App::toolbox_changed)));
        app.apply_pause(pause);
        app.purge();
        app.tick();
        whats_new::show_after_update(mtm, news::NOTES, existing_user);
        toolbox_kit::updates::start(mtm);
        // Développement : ouvre le bandeau au lancement (mesure du temps d'ouverture).
        if std::env::var_os("NFP_OPEN_ON_LAUNCH").is_some() {
            // Ouverture à froid, fermeture, puis ouverture à chaud. Les minuteurs
            // doivent survivre à cette fonction (les détruire les annulerait).
            std::mem::forget(system::after(1.0, || with(App::open_history)));
            std::mem::forget(system::after(1.6, || with(|a| a.history().dismiss())));
            std::mem::forget(system::after(2.2, || with(App::open_history)));
        }
    }

    /// Le raccourci d'ouverture actuel (`None` : aucun).
    pub fn shortcut(&self) -> Option<Shortcut> {
        self.shortcut.current()
    }

    /// Pendant l'enregistrement d'un nouveau raccourci, l'ancien est suspendu
    /// (sinon le taper ouvrirait le bandeau au lieu d'être enregistré).
    pub fn suspend_hotkey(&self) {
        self.shortcut.suspend();
    }

    /// Enregistrement abandonné : l'ancien raccourci reprend.
    pub fn resume_hotkey(&self) {
        self.shortcut.resume();
    }

    /// Nouveau raccourci choisi dans les Réglages. S'il est déjà pris par un autre
    /// outil de la boîte à outils (même arrêté) ou par une autre app, l'ancien est
    /// conservé et un message dit par qui.
    pub fn change_shortcut(&self, new: Shortcut) {
        match self.shortcut.change(Some(new.clone())) {
            Ok(()) => {
                save_shortcut(Some(&new));
                tracing::info!(raccourci = %new, "raccourci d'ouverture modifié");
                self.settings_feedback(None);
            }
            Err(refusal) => {
                tracing::warn!(raccourci = %new, ?refusal, "raccourci refusé");
                let kept = self
                    .shortcut()
                    .map_or("Aucun raccourci n'est défini.".to_owned(), |s| {
                        format!("{s} est conservé.")
                    });
                self.settings_feedback(Some(format!(
                    "{} {kept} est conservé.",
                    refusal.message(&new)
                )));
            }
        }
    }

    /// Met à jour le champ de raccourci et le message des Réglages.
    fn settings_feedback(&self, error: Option<String>) {
        if let Some(ui) = self.settings_window.borrow().as_ref() {
            ui.show_shortcut(self.shortcut().as_ref(), error.as_deref());
        }
    }

    fn history_layout_code(&self) -> &'static str {
        self.history.layout().code()
    }

    /// Ouvre la fenêtre Réglages (⌘,, nfp://settings, réouverture de l'app).
    pub fn open_settings(&self) {
        if self.history.is_visible() {
            self.history.dismiss();
        }
        let state = self.settings_state();
        let mut window = self.settings_window.borrow_mut();
        match window.as_ref() {
            // Déjà construite : listes et état à jour (tableaux créés dans le bandeau…).
            Some(ui) => {
                ui.refresh_lists(self.mtm, &self.settings_target, &state);
                ui.show_login(state.login);
            }
            None => *window = Some(settings::window(self.mtm, &self.settings_target, &state)),
        }
        if let Some(ui) = window.as_ref() {
            ui.show(self.mtm);
        }
    }

    pub fn mtm(&self) -> MainThreadMarker {
        self.mtm
    }

    /// Ce que les Réglages affichent.
    fn settings_state(&self) -> SettingsState {
        let boards = self.with_store(Store::pinboards).unwrap_or_default();
        let sizes = self.with_store(Store::pinboard_sizes).unwrap_or_default();
        let boards = boards
            .into_iter()
            .map(|board| {
                let count = sizes
                    .iter()
                    .find(|(id, _)| *id == board.id)
                    .map_or(0, |(_, n)| *n);
                (board, count)
            })
            .collect();
        let excluded = prefs::excluded_apps()
            .into_iter()
            .map(|bundle_id| AppInfo {
                name: dialogs::app_name(&bundle_id).unwrap_or_else(|| bundle_id.clone()),
                bundle_id,
            })
            .collect();
        SettingsState {
            icon_visible: self.icon_visible(),
            shortcut: self.shortcut(),
            paste: self.paste_prefs(),
            layout: self.history.layout(),
            background: prefs::panel_background(),
            login: login_item::status(),
            sound: prefs::sound_on_copy(),
            space_previews: prefs::space_previews(),
            retention: prefs::retention(),
            excluded,
            max_item_mb: prefs::max_item_mb(),
            poll_ms: prefs::poll_interval_ms(),
            hide_from_sharing: prefs::hide_from_sharing(),
            link_previews: prefs::link_previews(),
            ignore_passwords: prefs::ignore_passwords(),
            forget_cleared: prefs::forget_cleared(),
            boards,
        }
    }

    /// Reconstruit les listes des Réglages, après coup (le contrôle qui a déclenché
    /// le changement est peut-être dans la page remplacée).
    fn refresh_settings_lists(&self) {
        if self.settings_window.borrow().is_some() {
            system::on_main_thread(|| {
                with(|a| {
                    let state = a.settings_state();
                    if let Some(ui) = a.settings_window.borrow().as_ref() {
                        ui.refresh_lists(a.mtm, &a.settings_target, &state);
                    }
                })
            });
        }
    }

    // --- Réglages : Général --------------------------------------------------------

    pub fn set_launch_at_login(&self, on: bool) {
        if let Err(code) = login_item::set_enabled(on) {
            tracing::warn!(code, on, "lancement à l'ouverture de session refusé");
        }
        let status = login_item::status();
        if status == login_item::LoginItem::RequiresApproval {
            login_item::open_system_settings();
        }
        if let Some(ui) = self.settings_window.borrow().as_ref() {
            ui.show_login(status);
        }
        tracing::info!(?status, "lancement à l'ouverture de session");
    }

    pub fn set_layout(&self, layout: BarLayout) {
        self.history.apply_layout(layout);
        save_layout(layout);
        tracing::info!(disposition = layout.code(), "disposition des barres");
    }

    pub fn set_panel_background(&self, background: PanelBackground) {
        prefs::set_panel_background(background);
        self.history.apply_background(background);
        tracing::info!(fond = background.code(), "fond du bandeau");
    }

    pub fn set_sound_on_copy(&self, sound: Option<&str>) {
        prefs::set_sound_on_copy(sound);
        tracing::info!(son = sound.is_some(), "son à chaque copie");
    }

    // --- Réglages : Tableaux ----------------------------------------------------------

    pub fn create_board_from_settings(&self) {
        let count = self.with_store(Store::pinboards).map_or(0, |b| b.len());
        let (_, hex) = PINBOARD_COLORS[count % PINBOARD_COLORS.len()];
        let name = format!("Tableau {}", count + 1);
        if let Some(board) = self.with_store(|s| s.create_pinboard(&name, hex)) {
            tracing::info!(board, "tableau créé depuis les Réglages");
        }
        self.refresh_settings_lists();
    }

    pub fn rename_board(&self, board: i64, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.refresh_settings_lists();
            return;
        }
        self.with_store(|s| s.rename_pinboard(board, name));
    }

    pub fn recolor_board(&self, board: i64, index: usize) {
        if let Some((_, hex)) = PINBOARD_COLORS.get(index) {
            self.with_store(|s| s.recolor_pinboard(board, hex));
        }
    }

    pub fn delete_board_from_settings(&self, board: i64) {
        let name = self
            .with_store(Store::pinboards)
            .and_then(|boards| boards.into_iter().find(|b| b.id == board))
            .map(|b| b.name)
            .unwrap_or_default();
        if dialogs::confirm(
            self.mtm,
            &format!("Supprimer le tableau « {name} » ?"),
            "Ses éléments restent dans l'historique, où la rétention s'appliquera de nouveau.",
            "Supprimer",
            true,
        ) {
            self.with_store(|s| s.delete_pinboard(board));
            tracing::info!(board, "tableau supprimé depuis les Réglages");
        }
        self.refresh_settings_lists();
    }

    // --- Réglages : Confidentialité --------------------------------------------------

    /// Nouvelle rétention. Si elle supprime des éléments, on demande d'abord.
    pub fn set_retention(&self, retention: Retention) {
        let previous = prefs::retention();
        if retention == previous {
            return;
        }
        let doomed = retention
            .cutoff(now())
            .and_then(|cutoff| self.with_store(|s| s.count_purgeable(cutoff)))
            .unwrap_or(0);
        let plural = if doomed > 1 { "s" } else { "" };
        if doomed > 0
            && !dialogs::confirm(
                self.mtm,
                &format!("Garder l'historique {} ?", retention.label().to_lowercase()),
                &format!(
                    "{doomed} élément{plural} plus ancien{plural} sera{} supprimé{plural}                      maintenant. Les éléments épinglés sont conservés.",
                    if doomed > 1 { "ont" } else { "" }
                ),
                "Supprimer et appliquer",
                true,
            )
        {
            self.refresh_settings_lists();
            return;
        }
        prefs::set_retention(retention);
        tracing::info!(retention = retention.code(), "rétention");
        self.purge();
        self.refresh_settings_lists();
    }

    /// Supprime ce que la rétention ne garde plus, puis se réarme.
    fn purge(&self) {
        if let Some(cutoff) = prefs::retention().cutoff(now())
            && let Some(deleted) = self.with_store(|s| s.purge_before(cutoff))
            && deleted > 0
        {
            tracing::info!(deleted, "purge de la rétention");
        }
        *self.purge_timer.borrow_mut() = Some(system::after(PURGE_EVERY, || with(App::purge)));
    }

    pub fn exclude_app(&self, app: AppInfo) {
        let mut apps = prefs::excluded_apps();
        if !apps.contains(&app.bundle_id) {
            apps.push(app.bundle_id);
            prefs::set_excluded_apps(&apps);
        }
        self.reload_policy();
    }

    pub fn include_app(&self, bundle_id: &str) {
        let apps: Vec<String> = prefs::excluded_apps()
            .into_iter()
            .filter(|id| id != bundle_id)
            .collect();
        prefs::set_excluded_apps(&apps);
        self.reload_policy();
    }

    pub fn reset_excluded_apps(&self) {
        prefs::reset_excluded_apps();
        self.reload_policy();
    }

    pub fn set_max_item_mb(&self, mb: i64) {
        prefs::set_max_item_mb(mb);
        self.reload_policy();
    }

    /// Relit les règles de capture et met à jour les Réglages.
    fn reload_policy(&self) {
        let paused = self.pause.get().is_some();
        *self.policy.borrow_mut() = prefs::policy(paused);
        let policy = self.policy.borrow();
        tracing::info!(
            apps_exclues = policy.excluded_apps.len(),
            max_mo = policy.max_item_bytes / (1024 * 1024),
            "règles de capture"
        );
        drop(policy);
        self.refresh_settings_lists();
    }

    /// Aperçu des liens. Décoché : plus aucun accès réseau, et rien n'est gardé.
    pub fn set_link_previews(&self, on: bool) {
        prefs::set_link_previews(on);
        if !on {
            self.link_loader.cancel_all();
            self.link_pages.borrow_mut().clear();
            self.with_store(Store::clear_link_previews);
        }
        tracing::info!(actif = on, "aperçu des liens");
    }

    pub fn set_ignore_passwords(&self, on: bool) {
        prefs::set_ignore_passwords(on);
        self.policy.borrow_mut().ignore_passwords = on;
        tracing::info!(actif = on, "ignorer les mots de passe");
    }

    pub fn set_forget_cleared(&self, on: bool) {
        prefs::set_forget_cleared(on);
        tracing::info!(actif = on, "oublier les copies effacées");
    }

    /// Le presse-papiers vient d'être vidé : la copie qu'il contenait était sans
    /// doute un mot de passe, on l'oublie.
    fn forget_cleared_copy(&self) {
        let id = self.last_copy.take().cleared(now());
        let Some(id) = id.filter(|_| prefs::forget_cleared()) else {
            return;
        };
        if self.with_store(|s| s.forget_unkept(id)) == Some(true) {
            tracing::info!(id, "copie effacée par son app : oubliée");
            if self.history.is_visible() {
                self.refresh_history();
            }
        }
    }

    pub fn set_hide_from_sharing(&self, hidden: bool) {
        prefs::set_hide_from_sharing(hidden);
        self.history.set_hidden_from_screen_sharing(hidden);
        tracing::info!(masqué = hidden, "partage d'écran");
    }

    /// « Vider l'historique… » : tout sauf les tableaux, après confirmation.
    pub fn clear_history(&self) {
        let total = self.with_store(Store::count).unwrap_or(0);
        let pinned = self.with_store(Store::pinned_count).unwrap_or(0);
        let doomed = total - pinned;
        if doomed <= 0 {
            dialogs::confirm(
                self.mtm,
                "L'historique est déjà vide",
                "Seuls les éléments de vos tableaux sont conservés.",
                "OK",
                false,
            );
            return;
        }
        let plural = if doomed > 1 { "s" } else { "" };
        if !dialogs::confirm(
            self.mtm,
            "Vider l'historique ?",
            &format!(
                "{doomed} élément{plural} et leurs fichiers seront supprimés définitivement.                  Les éléments de vos tableaux sont conservés."
            ),
            "Vider l'historique",
            true,
        ) {
            return;
        }
        if let Some(deleted) = self.with_store(Store::clear_unpinned) {
            tracing::info!(deleted, "historique vidé");
        }
        self.refresh_settings_lists();
    }

    // --- Pause ---------------------------------------------------------------------

    pub fn pause_capture(&self, duration: PauseFor) {
        self.apply_pause(Some(duration.until(now())));
    }

    pub fn resume_capture(&self) {
        self.apply_pause(None);
    }

    /// Applique une pause (ou la reprise), la mémorise et estompe l'icône.
    fn apply_pause(&self, pause: Option<Option<i64>>) {
        // Une pause mémorisée déjà échue (Mac éteint entre-temps) : reprise.
        let pause = pause.filter(|until| until.is_none_or(|t| t > now()));
        self.pause.set(pause);
        prefs::set_paused_until(pause);
        self.policy.borrow_mut().paused = pause.is_some();
        self.icon.set_dimmed(pause.is_some());
        let label = match pause {
            Some(until) => format!("{LABEL} — {}", pause_text(until)),
            None => LABEL.to_owned(),
        };
        self.icon.set_symbol(SYMBOL, &label);
        // État court pour OFA, montré quand l'icône de NFP y est regroupée.
        toolbox::set_status(BUNDLE_ID, pause.map(pause_text).as_deref());
        *self.pause_timer.borrow_mut() = match pause {
            Some(Some(until)) => Some(system::after((until - now()).max(1) as f64, || {
                with(App::resume_capture)
            })),
            _ => None,
        };
        tracing::info!(pause = pause.is_some(), "capture");
    }

    /// Icône dans la barre des menus (vrai par défaut), choix partagé avec OFA.
    pub fn icon_visible(&self) -> bool {
        toolbox::icon_visible(BUNDLE_ID).unwrap_or(true)
    }

    /// Réglage « Afficher l'icône dans la barre des menus » (NFP ou OFA).
    pub fn set_icon_visible(&self, visible: bool) {
        toolbox::set_icon_visible(BUNDLE_ID, visible);
        self.icon.set_visible(visible);
        tracing::info!(visible, "icône de barre des menus");
    }

    /// Le domaine partagé a changé (ex. icône regroupée depuis OFA).
    fn toolbox_changed(&self) {
        // Apparence imposée (ou rendue) par OFA : appliquée en direct.
        appearance::apply(self.mtm, appearance::effective());
        // Raccourci modifié dans OFA : on l'adopte et on le mémorise.
        if let Some(shortcut) = self.shortcut.sync_from_registry() {
            save_shortcut(shortcut.as_ref());
            self.settings_feedback(None);
        }
        let visible = self.icon_visible();
        self.icon.set_visible(visible);
        if let Some(ui) = self.settings_window.borrow().as_ref() {
            ui.show_icon_visible(visible);
        }
    }

    /// Texte de la pause en cours, pour le menu.
    pub fn pause_state(&self) -> Option<String> {
        self.pause.get().map(pause_text)
    }

    // --- Quick Look -----------------------------------------------------------------

    fn toggle_quick_look(&self) {
        if quick_look::is_visible(self.mtm) {
            quick_look::close(self.mtm);
            preview::clean();
            return;
        }
        if self.load_preview() {
            quick_look::show(
                self.mtm,
                self.history.window_level(),
                prefs::hide_from_sharing(),
            );
        }
    }

    /// L'aperçu ouvert suit la carte sélectionnée.
    pub fn refresh_preview(&self) {
        if quick_look::is_visible(self.mtm) && self.load_preview() {
            quick_look::reload(self.mtm);
        }
    }

    /// Prépare le fichier d'aperçu de la carte sélectionnée.
    fn load_preview(&self) -> bool {
        let Some(id) = self.selected_id() else {
            return false;
        };
        let store = self.store.borrow();
        let Some(store) = store.as_ref() else {
            return false;
        };
        let kind = store.item_kind(id).ok().flatten().unwrap_or(Kind::Text);
        let formats = store.formats(id).unwrap_or_default();
        match preview::file_for(id, kind, &formats) {
            Some(path) => {
                self.preview_source.set_paths(&[path]);
                true
            }
            None => {
                tracing::warn!(id, "aperçu impossible pour cet élément");
                false
            }
        }
    }

    /// Réglage Apparence : Système, Clair ou Sombre, pour toute l'app.
    pub fn set_appearance(&self, choice: Appearance) {
        appearance::save(choice);
        appearance::apply(self.mtm, appearance::effective());
        tracing::info!(apparence = choice.code(), "apparence");
    }

    /// Accentuation : sélection des cartes, cibles de dépôt, couleur par défaut.
    pub fn set_accent(&self, choice: toolbox_kit::accent::Accent) {
        toolbox_kit::accent::save(&choice);
        tracing::info!(accent = %choice.code(), "accentuation");
    }

    pub fn history(&self) -> &HistoryPanel {
        &self.history
    }

    // --- Capture ----------------------------------------------------------------

    /// Un passage de surveillance, puis réarme le minuteur.
    fn tick(&self) {
        self.poll_once();
        let seconds = prefs::poll_interval_ms() as f64 / 1000.0;
        *self.poll_timer.borrow_mut() = Some(system::after(seconds, || with(App::tick)));
    }

    fn poll_once(&self) {
        let capture = match self.watcher.poll(&self.policy.borrow()) {
            Poll::Unchanged => return,
            Poll::Skipped(reason) => {
                tracing::info!(?reason, "copie ignorée");
                self.last_copy.take();
                return;
            }
            Poll::Cleared => {
                self.forget_cleared_copy();
                return;
            }
            Poll::Captured(capture) => capture,
        };
        self.last_copy.take();
        let mut store = self.store.borrow_mut();
        let Some(store) = store.as_mut() else { return };
        // Jamais de contenu dans les logs : identifiant, type et taille seulement.
        match store.insert(&capture, now()) {
            Ok(inserted) => {
                let (Inserted::New(id) | Inserted::Bumped(id)) = inserted;
                self.last_copy.set(LastCopy::of(id, &capture, now()));
                tracing::info!(
                    ?inserted,
                    kind = capture.kind().code(),
                    bytes = capture.byte_size(),
                    formats = capture.formats.len(),
                    "copie enregistrée"
                );
                if let Some(sound) = prefs::sound_on_copy() {
                    sounds::play(&sound);
                }
                if let Inserted::New(id) = inserted
                    && capture.kind() == Kind::Image
                    && let Some(png) = thumbnail::make_png(&capture.formats)
                    && let Err(error) = store.set_thumbnail(id, &png)
                {
                    tracing::warn!(%error, id, "miniature non enregistrée");
                }
            }
            Err(error) => tracing::error!(%error, "échec d'enregistrement"),
        }
    }

    // --- Bandeau d'historique ---------------------------------------------------

    /// ⌘⇧V : ouvre le bandeau, ou le ferme s'il est déjà ouvert.
    pub fn toggle_history(&self) {
        if self.history.is_visible() {
            self.history.dismiss();
        } else {
            self.open_history();
        }
    }

    pub fn open_history(&self) {
        let start = Instant::now();
        let apps = self
            .store
            .borrow()
            .as_ref()
            .and_then(|s| s.source_apps().ok())
            .unwrap_or_default();
        self.history.reset(&apps);
        self.history.hide_editor();
        self.history.set_edit_mode(false);
        self.reload_boards(None);
        self.refresh_history();
        self.history.present();
        self.load_visible_links();
        tracing::debug!(barres = %self.history.bar_frames(), disposition = self.history_layout_code(), "mise en page");
        tracing::info!(
            ms = start.elapsed().as_secs_f64() * 1000.0,
            "bandeau ouvert"
        );
    }

    /// Recharge les cartes selon la recherche et les filtres.
    fn refresh_history(&self) {
        let query = self.history.query();
        let store = self.store.borrow();
        let Some(store) = store.as_ref() else {
            self.history.set_cards(&[], 0, now());
            return;
        };
        let start = Instant::now();
        let items = store.find_page(&query, 0, PANEL_PAGE).unwrap_or_default();
        self.exhausted.set(items.len() < PANEL_PAGE);
        let cards: Vec<CardData> = items
            .into_iter()
            .map(|summary| card_data(store, summary))
            .collect();
        let total = store.count().unwrap_or(0);
        *self.shown_ids.borrow_mut() = cards.iter().map(|c| c.summary.id).collect();
        self.link_pages.borrow_mut().clear();
        self.note_links(&cards);
        self.history.set_cards(&cards, total, now());
        self.load_visible_links();
        tracing::debug!(
            ms = start.elapsed().as_secs_f64() * 1000.0,
            cartes = cards.len(),
            "bandeau rechargé"
        );
    }

    /// Charge la page suivante de cartes, s'il en reste.
    fn load_more(&self) {
        if self.exhausted.get() {
            return;
        }
        let query = self.history.query();
        let store = self.store.borrow();
        let Some(store) = store.as_ref() else { return };
        let offset = self.shown_ids.borrow().len();
        let items = store
            .find_page(&query, offset, PANEL_PAGE)
            .unwrap_or_default();
        self.exhausted.set(items.len() < PANEL_PAGE);
        if items.is_empty() {
            return;
        }
        let cards: Vec<CardData> = items
            .into_iter()
            .map(|summary| card_data(store, summary))
            .collect();
        self.shown_ids
            .borrow_mut()
            .extend(cards.iter().map(|c| c.summary.id));
        self.note_links(&cards);
        self.history.append_cards(&cards, now());
        tracing::debug!(chargées = self.shown_ids.borrow().len(), "cartes suivantes");
    }

    // --- Aperçu des liens ---------------------------------------------------------

    /// Retient les liens qui n'ont pas encore d'aperçu et peuvent être chargés.
    fn note_links(&self, cards: &[CardData]) {
        if !prefs::link_previews() {
            return;
        }
        self.link_pages.borrow_mut().extend(
            cards
                .iter()
                .filter(|c| c.summary.kind == Kind::Link && c.link.is_none())
                .filter(|c| nfp_core::link::previewable(&c.summary.preview))
                .map(|c| (c.summary.id, c.summary.preview.clone())),
        );
    }

    /// Charge les pages des liens visibles, et d'eux seuls : rien ne part sur le
    /// réseau pour une copie qu'on ne regarde pas.
    fn load_visible_links(&self) {
        if !self.history.is_visible() || self.link_pages.borrow().is_empty() {
            return;
        }
        let ids = self.shown_ids.borrow();
        let pages = self.link_pages.borrow();
        for id in self.history.visible_cards().filter_map(|i| ids.get(i)) {
            if !self.link_loader.has_room() {
                return;
            }
            if let Some(url) = pages.get(id)
                && self.link_loader.should_load(url)
            {
                self.link_loader.load(*id, url);
            }
        }
    }

    /// Des pages sont arrivées : garde leur aperçu et redessine leurs cartes.
    pub fn link_pages_loaded(&self) {
        for loaded in self.link_loader.take_loaded() {
            // Jamais l'adresse ni le titre dans les logs.
            tracing::info!(
                id = loaded.id,
                reçu = loaded.page.is_some(),
                "aperçu de lien"
            );
            let Some(page) = loaded.page else { continue };
            let image = page.image.as_deref().and_then(|data| {
                if page.is_icon {
                    thumbnail::site_icon(data)
                } else {
                    thumbnail::page_image(data)
                }
            });
            let link = LinkPreview {
                title: page.title,
                is_icon: page.is_icon,
                image,
            };
            let saved = self.with_store(|s| s.set_link_preview(loaded.id, &loaded.url, &link));
            self.link_pages.borrow_mut().remove(&loaded.id);
            if saved != Some(true) {
                continue;
            }
            let index = self.shown_ids.borrow().iter().position(|i| *i == loaded.id);
            if let Some(index) = index {
                self.history.set_link_preview(index, link);
            }
        }
        // Une place s'est libérée.
        self.load_visible_links();
    }

    pub fn panel_action(&self, action: PanelAction) {
        match action {
            PanelAction::QueryChanged => self.refresh_history(),
            PanelAction::LoadMore => self.load_more(),
            PanelAction::Scrolled => {
                if self.history.is_visible() && self.history.scrolled_near_end() {
                    self.load_more();
                }
                self.load_visible_links();
            }
            PanelAction::Validate { plain } => self.validate(self.history.selected(), plain),
            PanelAction::ValidateIndex(index) => self.validate(index, false),
            PanelAction::ShowPinMenu => {
                let Some(id) = self.selected_id() else { return };
                let pinned = self.with_store(|s| s.pinboards_of(id)).unwrap_or_default();
                self.history.show_pin_menu(&pinned);
            }
            PanelAction::TogglePin(board) => self.toggle_pin(board),
            PanelAction::NewBoard { pin } => {
                let pin = if pin { self.selected_id() } else { None };
                self.editing.set(Editing::New { pin });
                let color = self.history.boards().len() % PINBOARD_COLORS.len();
                self.history.show_editor(
                    "Nouveau tableau",
                    "Nom du tableau",
                    "",
                    Some(color),
                    "Créer",
                );
            }
            PanelAction::EditBoard => {
                let Some(board) = self.history.current_board() else {
                    return;
                };
                self.editing.set(Editing::Rename(board.id));
                self.history.show_editor(
                    "Renommer le tableau",
                    "Nom du tableau",
                    &board.name,
                    Some(color_index(&board.color)),
                    "Enregistrer",
                );
            }
            PanelAction::RenameCard => {
                let Some(id) = self.selected_id() else { return };
                let current = self
                    .with_store(|s| s.title(id))
                    .flatten()
                    .unwrap_or_default();
                self.editing.set(Editing::RenameCard(id));
                self.history.show_editor(
                    "Renommer la tuile",
                    "Nom (vide : celui de l'app)",
                    &current,
                    None,
                    "Enregistrer",
                );
            }
            PanelAction::RecolorBoard(index) => {
                let Some(board) = self.history.current_board() else {
                    return;
                };
                let Some((_, hex)) = PINBOARD_COLORS.get(index) else {
                    return;
                };
                self.with_store(|s| s.recolor_pinboard(board.id, hex));
                self.reload_boards(Some(board.id));
            }
            PanelAction::DeleteBoard => {
                let Some(board) = self.history.current_board() else {
                    return;
                };
                self.with_store(|s| s.delete_pinboard(board.id));
                tracing::info!(board = board.id, "tableau supprimé");
                self.reload_boards(None);
                self.refresh_history();
            }
            PanelAction::SubmitEditor => self.submit_editor(),
            PanelAction::CancelEditor => {
                self.editing.set(Editing::None);
                self.history.hide_editor();
            }
            PanelAction::RemoveSelected => self.remove_selected(),
            PanelAction::DropOnBoard { item, board } => {
                if self.with_store(|s| s.pin(item, board)) == Some(true) {
                    tracing::info!(id = item, board, "élément épinglé par glisser-déposer");
                }
                if self.history.current_board().is_some_and(|b| b.id == board) {
                    self.refresh_history();
                }
            }
            PanelAction::ToggleEditMode => {
                let editing = !self.history.editing();
                self.history.set_edit_mode(editing);
            }
            PanelAction::ArrangeBars(layout) => self.set_layout(layout),
            PanelAction::ToggleQuickLook => self.toggle_quick_look(),
            PanelAction::SwitchTab(delta) => {
                if !self.history.editor_visible() {
                    self.history.switch_tab(delta);
                    self.refresh_history();
                }
            }
        }
    }

    // --- Clic droit et glisser-déposer ---------------------------------------------

    /// Clic droit sur une carte : la sélectionne et rend son menu contextuel.
    pub fn card_context_menu(&self, index: usize) -> Option<Retained<objc2_app_kit::NSMenu>> {
        self.history.select(index);
        let id = self.selected_id()?;
        let pinned = self.with_store(|s| s.pinboards_of(id)).unwrap_or_default();
        Some(self.history.pin_menu(&pinned, true))
    }

    /// Une carte commence à être glissée : elle emporte son identifiant et ses formats.
    pub fn begin_card_drag(&self, card: &CardView, index: usize, event: &objc2_app_kit::NSEvent) {
        let Some(id) = self.shown_ids.borrow().get(index).copied() else {
            return;
        };
        self.history.select(index);
        let formats = self.with_store(|s| s.formats(id)).unwrap_or_default();
        card.begin_drag(event, id, &formats);
    }

    // --- Tableaux -----------------------------------------------------------------

    /// Exécute une opération sur la base ; journalise l'erreur éventuelle.
    fn with_store<T>(&self, f: impl FnOnce(&Store) -> nfp_core::store::Result<T>) -> Option<T> {
        let store = self.store.borrow();
        match f(store.as_ref()?) {
            Ok(value) => Some(value),
            Err(error) => {
                tracing::error!(%error, "opération sur l'historique impossible");
                None
            }
        }
    }

    fn selected_id(&self) -> Option<i64> {
        self.shown_ids
            .borrow()
            .get(self.history.selected())
            .copied()
    }

    /// Relit les tableaux et met à jour les onglets (`select` : tableau à afficher ;
    /// `None` garde l'onglet courant s'il existe encore, sinon l'Historique).
    fn reload_boards(&self, select: Option<i64>) {
        let boards = self.with_store(Store::pinboards).unwrap_or_default();
        let keep = select.or_else(|| self.history.current_board().map(|b| b.id));
        self.history.set_pinboards(&boards, keep);
    }

    /// ⌘P → tableau : épingle la carte, ou la retire si elle y est déjà.
    fn toggle_pin(&self, board: i64) {
        let Some(id) = self.selected_id() else { return };
        let pinned = self.with_store(|s| s.pinboards_of(id)).unwrap_or_default();
        if pinned.contains(&board) {
            self.with_store(|s| s.unpin(id, board));
            tracing::info!(id, board, "élément retiré du tableau");
        } else {
            self.with_store(|s| s.pin(id, board));
            tracing::info!(id, board, "élément épinglé");
        }
        if self.history.current_board().is_some_and(|b| b.id == board) {
            self.refresh_history();
        }
    }

    fn submit_editor(&self) {
        let (name, color) = self.history.editor_values();
        let hex = PINBOARD_COLORS
            .get(color)
            .map_or("#FF9500", |(_, hex)| *hex);
        match self.editing.replace(Editing::None) {
            Editing::None => {}
            Editing::New { pin } => {
                let Some(board) = self.with_store(|s| s.create_pinboard(&name, hex)) else {
                    return;
                };
                tracing::info!(board, "tableau créé");
                match pin {
                    // Créé depuis ⌘P : on épingle et on reste sur l'onglet courant.
                    Some(id) => {
                        self.with_store(|s| s.pin(id, board));
                        self.reload_boards(None);
                    }
                    // Créé avec ＋ : on l'affiche.
                    None => self.reload_boards(Some(board)),
                }
            }
            Editing::RenameCard(id) => {
                self.with_store(|s| s.set_title(id, Some(&name)));
                tracing::info!(id, "carte renommée");
            }
            Editing::Rename(board) => {
                self.with_store(|s| s.rename_pinboard(board, &name));
                self.with_store(|s| s.recolor_pinboard(board, hex));
                self.reload_boards(Some(board));
            }
        }
        self.history.hide_editor();
        self.refresh_history();
    }

    /// ⌘⌫ : retire la carte du tableau affiché, ou la supprime de l'historique.
    fn remove_selected(&self) {
        let Some(id) = self.selected_id() else { return };
        let index = self.history.selected();
        match self.history.current_board() {
            Some(board) => {
                self.with_store(|s| s.unpin(id, board.id));
                tracing::info!(id, board = board.id, "élément retiré du tableau");
            }
            None => {
                self.with_store(|s| s.delete_item(id));
                tracing::info!(id, "élément supprimé de l'historique");
            }
        }
        self.refresh_history();
        let remaining = self.shown_ids.borrow().len();
        if remaining > 0 {
            self.history.select(index.min(remaining - 1));
        }
    }

    /// Remet l'élément dans le presse-papiers (tous ses formats, ou le texte brut
    /// seul) et ferme le bandeau. Le collage dans l'app active arrive au J4.
    fn validate(&self, index: usize, alternate: bool) {
        let Some(id) = self.shown_ids.borrow().get(index).copied() else {
            return;
        };
        self.paste_item(id, alternate);
    }

    /// Colle l'élément `id` (bandeau, ou derniers éléments du menu). `alternate` :
    /// ⌥, l'inverse du réglage « texte brut par défaut ».
    pub fn paste_item(&self, id: i64, alternate: bool) {
        // ⌥↩ fait l'inverse du réglage « texte brut par défaut ».
        let prefs = self.paste_prefs.get();
        let plain = alternate != prefs.plain_by_default;
        {
            let store = self.store.borrow();
            let Some(store) = store.as_ref() else { return };
            let formats = match store.formats(id) {
                Ok(formats) => formats,
                Err(error) => {
                    tracing::error!(%error, id, "formats illisibles");
                    return;
                }
            };
            let plain_only: Vec<_> = formats
                .iter()
                .filter(|f| f.uti == uti::PLAIN_TEXT)
                .cloned()
                .collect();
            let to_write = if plain && !plain_only.is_empty() {
                &plain_only
            } else {
                &formats
            };
            let change = pasteboard::write(to_write);
            self.watcher.note_own_change(change);
            self.last_copy.take();
            if let Err(error) = store.touch(id, now()) {
                tracing::warn!(%error, id, "élément non remonté en tête");
            }
        }
        tracing::info!(id, plain, "élément remis dans le presse-papiers");
        if self.history.is_visible() {
            self.history.dismiss();
        }
        self.paste_or_explain(prefs.paste_directly);
    }

    /// Après la copie : colle dans l'app active (⌘V simulé) si c'est le réglage
    /// et que la permission Accessibilité est accordée ; sinon le dit.
    fn paste_or_explain(&self, paste_directly: bool) {
        if !paste_directly {
            self.toast.show("Copié");
            return;
        }
        if accessibility::is_trusted(false) {
            // Le bandeau vient de se fermer ; l'app de travail est toujours au
            // premier plan (bandeau non activant) : on lui laisse un instant.
            *self.paste_timer.borrow_mut() = Some(system::after(PASTE_DELAY, || {
                if !accessibility::post_paste() {
                    tracing::warn!("collage simulé impossible");
                }
            }));
            return;
        }
        // Première fois : l'invite système propose d'autoriser NFP.
        if !self.asked_accessibility.replace(true) {
            accessibility::is_trusted(true);
        }
        self.toast
            .show("Copié — faites ⌘V  ·  Autorisez NFP dans Accessibilité pour coller directement");
        tracing::info!("permission Accessibilité absente : copie seulement");
    }

    /// Réglages de collage choisis par l'utilisateur.
    pub fn paste_prefs(&self) -> PastePrefs {
        self.paste_prefs.get()
    }

    pub fn set_paste_prefs(&self, prefs: PastePrefs) {
        self.paste_prefs.set(prefs);
        prefs.save();
        tracing::info!(
            directement = prefs.paste_directly,
            texte_brut = prefs.plain_by_default,
            "réglages de collage"
        );
    }

    // --- Menu -------------------------------------------------------------------

    /// Remplit le menu juste avant son affichage.
    pub fn fill_menu(&self, menu: &NSMenu) {
        let store = self.store.borrow();
        let (count, recent): (Option<i64>, Vec<ItemSummary>) = match store.as_ref() {
            Some(store) => (
                store.count().ok(),
                store.recent(MENU_RECENT).unwrap_or_default(),
            ),
            None => (None, Vec::new()),
        };
        menu::fill(
            self.mtm,
            menu,
            count,
            &recent,
            now(),
            self.shortcut().as_ref(),
            self.pause_state().as_deref(),
        );
    }
}

/// « Capture en pause jusqu'à 14:30 », à l'heure locale.
fn pause_text(until: Option<i64>) -> String {
    let local = until.map(|t| {
        let date = NSDate::dateWithTimeIntervalSince1970(t as f64);
        let calendar = NSCalendar::currentCalendar();
        let hour = calendar.component_fromDate(NSCalendarUnit::Hour, &date);
        let minute = calendar.component_fromDate(NSCalendarUnit::Minute, &date);
        (hour as u32, minute as u32)
    });
    nfp_core::retention::pause_label(local)
}

/// Clé de réglage de la disposition des barres du bandeau.
const LAYOUT_KEY: &str = "panelLayout";

fn load_layout() -> BarLayout {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(LAYOUT_KEY))
        .and_then(|code| BarLayout::from_code(&code.to_string()))
        .unwrap_or_default()
}

fn save_layout(layout: BarLayout) {
    let value = NSString::from_str(layout.code());
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe {
        NSUserDefaults::standardUserDefaults()
            .setObject_forKey(Some(&value), &NSString::from_str(LAYOUT_KEY))
    };
}

/// Ce que fait l'éditeur de tableau.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Editing {
    None,
    /// Nouveau tableau ; `pin` : élément à y épingler aussitôt.
    New {
        pin: Option<i64>,
    },
    Rename(i64),
    /// Nom d'une carte (identifiant de l'élément).
    RenameCard(i64),
}

/// Rang d'une couleur `#RRGGBB` dans la palette (0 si inconnue).
fn color_index(hex: &str) -> usize {
    PINBOARD_COLORS
        .iter()
        .position(|(_, h)| h.eq_ignore_ascii_case(hex))
        .unwrap_or(0)
}

/// Prépare l'aperçu d'une carte. Les images capturées avant le calcul des
/// miniatures (J2) reçoivent la leur à la première ouverture du bandeau.
fn card_data(store: &Store, summary: ItemSummary) -> CardData {
    let mut thumbnail = None;
    let mut file_path = None;
    let mut link = None;
    match summary.kind {
        Kind::Image => {
            thumbnail = store.thumbnail(summary.id).ok().flatten();
            if thumbnail.is_none()
                && let Ok(formats) = store.formats(summary.id)
                && let Some(png) = thumbnail::make_png(&formats)
            {
                let _ = store.set_thumbnail(summary.id, &png);
                thumbnail = Some(png);
            }
        }
        Kind::Link if prefs::link_previews() => {
            link = store.link_preview(summary.id).ok().flatten();
        }
        Kind::File => {
            file_path = store.formats(summary.id).ok().and_then(|formats| {
                formats
                    .iter()
                    .find(|f| f.uti == uti::FILE_URL)
                    .and_then(|f| file_url_to_path(&String::from_utf8_lossy(&f.data)))
            });
        }
        _ => {}
    }
    CardData {
        link,
        summary,
        thumbnail,
        file_path,
    }
}
