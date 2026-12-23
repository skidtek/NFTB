//! État d'OFA, vivant sur le thread principal.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSMenu, NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::{NSBundle, NSString, NSUserDefaults};
use ofa_core::CATALOG;
use ofa_core::github::Origin;
use ofa_core::state::{Entry, ToolState};
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item;
use toolbox_kit::menu_bar::MenuBarIcon;
use toolbox_kit::settings_window::bundle_version;
use toolbox_kit::shortcut_registry;
use toolbox_kit::system::{self, Observer, Timer};
use toolbox_kit::toolbox;
use toolbox_kit::whats_new;

use crate::settings::{self, SettingsState, SettingsTarget, SettingsUi};
use crate::{menu, news, tools};

/// Icône de barre des menus : le pictogramme d'OFA (grille 3 × 3 dans un carré,
/// tuile centrale pleine), dessiné en « template » pour suivre les couleurs de la
/// barre des menus. 20 pt calés sur les pixels d'un écran 1× : traits de 1 pt nets,
/// 2 px entre les carrés pour qu'ils restent distincts.
fn launcher_icon() -> Retained<objc2_app_kit::NSImage> {
    use objc2_app_kit::{NSBezierPath, NSColor};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    toolbox_kit::menu_bar::drawn_image(20.0, 20.0, |_| {
        let rect =
            |x: f64, y: f64, side: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(side, side));
        NSColor::blackColor().set();
        let outer =
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect(0.5, 0.5, 19.0), 4.0, 4.0);
        outer.setLineWidth(1.0);
        outer.stroke();
        for row in 0..3 {
            for col in 0..3 {
                let (x, y) = (2.0 + 6.0 * f64::from(col), 2.0 + 6.0 * f64::from(row));
                if row == 1 && col == 1 {
                    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                        rect(x, y, 4.0),
                        1.0,
                        1.0,
                    )
                    .fill();
                } else {
                    let tile = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                        rect(x + 0.5, y + 0.5, 3.0),
                        0.8,
                        0.8,
                    );
                    tile.setLineWidth(1.0);
                    tile.stroke();
                }
            }
        }
    })
}
const LABEL: &str = "OFA — One For All";
/// Menu ouvert : l'état des outils est relu toutes les secondes, pour qu'un outil
/// quitté passe en gris sous les yeux de l'utilisateur (critère du J1 : < 2 s).
const REFRESH_SECONDS: f64 = 1.0;
/// Menu fermé : le rappel à côté de l'icône est relu régulièrement (un outil
/// quitté ne prévient pas toujours).
const TITLE_REFRESH_SECONDS: f64 = 15.0;
/// Réglages d'OFA (spec : `showStatusInMenuBar`, `showUndiscovered`,
/// `launchWithOFA`).
const SHOW_STATUS_KEY: &str = "showStatusInMenuBar";
const SHOW_UNDISCOVERED_KEY: &str = "showUndiscovered";
const LAUNCH_WITH_KEY: &str = "launchWithOFA";
/// Pastille sur l'icône quand une mise à jour existe (réglage `updateBadge`).
const UPDATE_BADGE_KEY: &str = "updateBadge";
/// Fenêtre ouverte : l'état des outils est relu chaque seconde.
const WINDOW_REFRESH_SECONDS: f64 = 1.0;
/// Le dépôt est relu au plus toutes les 30 s fenêtre ouverte (au focus, à ↻)…
const SOURCES_MIN_SECONDS: u64 = 30;
/// … et toutes les 10 min en arrière-plan, pour la pastille et le menu.
const BACKGROUND_CHECK_SECONDS: f64 = 600.0;
/// Compilation en cours : sa sortie est lue cinq fois par seconde.
const BUILD_POLL_SECONDS: f64 = 0.2;
/// Prévenir à la fin d'une compilation (réglage `notifyBuildDone`).
const NOTIFY_BUILD_DONE_KEY: &str = "notifyBuildDone";

/// L'outil d'une carte, ou OFA lui-même (indice juste après le catalogue).
pub fn tool_at(index: usize) -> Option<&'static ofa_core::Tool> {
    CATALOG
        .get(index)
        .or((index == CATALOG.len()).then_some(&ofa_core::SELF_TOOL))
}

fn bool_pref(key: &str) -> bool {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str(key);
    defaults.objectForKey(&key).is_none() || defaults.boolForKey(&key)
}

fn set_bool_pref(key: &str, on: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(on, &NSString::from_str(key));
}

/// OFA a-t-il déjà servi sur ce Mac ? Il y a alors laissé des préférences.
fn has_served() -> bool {
    NSBundle::mainBundle()
        .bundleIdentifier()
        .and_then(|id| NSUserDefaults::standardUserDefaults().persistentDomainForName(&id))
        .is_some_and(|domain| !domain.is_empty())
}

fn show_status() -> bool {
    bool_pref(SHOW_STATUS_KEY)
}

pub fn show_undiscovered() -> bool {
    bool_pref(SHOW_UNDISCOVERED_KEY)
}

/// Outils à lancer au démarrage d'OFA.
fn launch_with() -> Vec<String> {
    NSUserDefaults::standardUserDefaults()
        .stringArrayForKey(&NSString::from_str(LAUNCH_WITH_KEY))
        .map(|ids| ids.iter().map(|id| id.to_string()).collect())
        .unwrap_or_default()
}

fn save_launch_with(ids: &[String]) {
    let items: Vec<Retained<NSString>> = ids.iter().map(|id| NSString::from_str(id)).collect();
    let array = objc2_foundation::NSArray::from_retained_slice(&items);
    // SAFETY: un NSArray de NSString est une valeur de property list valide.
    unsafe {
        NSUserDefaults::standardUserDefaults()
            .setObject_forKey(Some(&array), &NSString::from_str(LAUNCH_WITH_KEY))
    };
}

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Exécute `f` avec l'app, si elle est installée sur ce thread.
/// L'app est installée (fin du lancement passée).
pub fn is_ready() -> bool {
    APP.with(|cell| cell.get().is_some())
}

pub fn with(f: impl FnOnce(&App)) {
    if let Some(app) = APP.with(|cell| cell.get().cloned()) {
        f(&app);
    }
}

pub struct App {
    mtm: MainThreadMarker,
    icon: MenuBarIcon,
    menu: Retained<NSMenu>,
    /// État affiché dans le menu ouvert.
    shown: RefCell<Vec<Entry>>,
    refresh: RefCell<Option<Timer>>,
    title_timer: RefCell<Option<Timer>>,
    menu_open: std::cell::Cell<bool>,
    observers: RefCell<Vec<Observer>>,
    settings_window: RefCell<Option<SettingsUi>>,
    settings_target: Retained<SettingsTarget>,
    /// Refus récents à afficher sous un raccourci, par identifiant.
    shortcut_messages: RefCell<HashMap<String, String>>,
    /// Dernier état affiché dans les Réglages : on ne les reconstruit que s'il
    /// change (NFM publie son compte à rebours chaque minute ; une reconstruction
    /// couperait un raccourci en cours de saisie).
    shown_settings: RefCell<Option<SettingsState>>,
    /// Cartes de la fenêtre (état, version, mise à jour), relues du dépôt.
    cards: RefCell<Vec<ofa_core::update::Card>>,
    self_card: RefCell<Option<ofa_core::update::Card>>,
    sources_at: std::cell::Cell<Option<std::time::Instant>>,
    /// La vérification GitHub en cours a été demandée par l'utilisateur.
    github_asked: std::cell::Cell<bool>,
    window_timer: RefCell<Option<Timer>>,
    background_timer: RefCell<Option<Timer>>,
    toast: toolbox_kit::toast::Toast,
    /// Compilations : la file, celle en cours, et les échecs à montrer.
    queue: RefCell<ofa_core::build::Queue>,
    job: RefCell<Option<crate::builder::Job>>,
    failures: RefCell<HashMap<&'static str, ofa_core::build::BuildState>>,
    build_timer: RefCell<Option<Timer>>,
}

impl App {
    /// Crée l'app et l'installe pour ce thread. À appeler une fois, au lancement.
    pub fn install(mtm: MainThreadMarker, menu: Retained<NSMenu>) {
        // Avant toute écriture : mise à jour, ou première installation ?
        let existing_user = has_served();
        let icon = MenuBarIcon::with_image(mtm, &launcher_icon(), LABEL);
        icon.set_menu(&menu);
        let app = Rc::new(Self {
            mtm,
            icon,
            menu,
            shown: RefCell::default(),
            refresh: RefCell::default(),
            title_timer: RefCell::default(),
            menu_open: std::cell::Cell::new(false),
            observers: RefCell::default(),
            settings_window: RefCell::default(),
            settings_target: SettingsTarget::new(mtm),
            shortcut_messages: RefCell::default(),
            shown_settings: RefCell::default(),
            cards: RefCell::default(),
            self_card: RefCell::default(),
            sources_at: std::cell::Cell::new(None),
            github_asked: std::cell::Cell::new(false),
            window_timer: RefCell::default(),
            background_timer: RefCell::default(),
            toast: toolbox_kit::toast::Toast::new(mtm),
            queue: RefCell::default(),
            job: RefCell::default(),
            failures: RefCell::default(),
            build_timer: RefCell::default(),
        });
        // L'apparence imposée à toutes les apps vaut aussi pour OFA.
        appearance::apply(mtm, appearance::effective());
        APP.with(|cell| {
            let _ = cell.set(app.clone());
        });
        let entries = tools::snapshot();
        for entry in &entries {
            tracing::info!(
                outil = entry.tool.initials,
                état = entry.state.label(),
                "outil détecté"
            );
        }
        // Les raccourcis des outils désinstallés libèrent le registre.
        toolbox::forget_apps(tools::is_installed);
        app.observers
            .borrow_mut()
            .push(toolbox::observe(|| with(App::toolbox_changed)));
        app.tick_title();
        app.launch_chosen_tools(&entries);
        crate::github::check_if_due(true);
        app.background_check();
        app.dev_build();
        whats_new::show_after_update(mtm, news::NOTES, existing_user);
    }

    // --- Fenêtre One For All ---------------------------------------------------------

    /// Nombre de mises à jour connues (menu, pastille).
    pub fn update_count(&self) -> usize {
        ofa_core::update::update_count(&self.cards.borrow())
            + usize::from(
                self.self_card
                    .borrow()
                    .as_ref()
                    .is_some_and(|c| c.update.is_some()),
            )
    }

    /// Relit le dépôt et les apps installées. `force` : même si c'est récent (↻).
    pub fn refresh_sources(&self, force: bool) {
        let fresh = self
            .sources_at
            .get()
            .is_some_and(|t| t.elapsed().as_secs() < SOURCES_MIN_SECONDS);
        if fresh && !force {
            return;
        }
        let started = std::time::Instant::now();
        *self.cards.borrow_mut() = crate::source::cards(&tools::snapshot());
        *self.self_card.borrow_mut() = Some(crate::source::self_card());
        self.sources_at.set(Some(std::time::Instant::now()));
        tracing::info!(
            ms = started.elapsed().as_millis() as u64,
            mises_à_jour = self.update_count(),
            "dépôt relu"
        );
        self.refresh_badge();
        self.show_window();
    }

    fn refresh_badge(&self) {
        self.icon
            .set_badge(bool_pref(UPDATE_BADGE_KEY) && self.update_count() > 0);
    }

    /// En arrière-plan, de temps en temps : pastille et menu à jour.
    fn background_check(&self) {
        self.refresh_sources(false);
        crate::github::check_if_due(false);
        *self.background_timer.borrow_mut() = Some(system::after(BACKGROUND_CHECK_SECONDS, || {
            with(App::background_check)
        }));
    }

    /// ↻ : les versions publiées sur GitHub (et le dossier source, s'il sert).
    pub fn check_now(&self) {
        // La réponse vient avec le résultat ; déjà en cours : on l'attend aussi.
        self.github_asked.set(true);
        self.toast.show("Vérification sur GitHub…");
        crate::github::check();
    }

    /// La vérification GitHub est finie (thread principal).
    pub fn github_checked(&self) {
        let ok = crate::github::take_result();
        tracing::info!(ok, "GitHub vérifié");
        self.refresh_sources(true);
        self.refresh_settings();
        // Demandée par l'utilisateur : elle a une réponse ; en arrière-plan, non.
        if self.github_asked.replace(false) {
            self.toast
                .show(&ofa_core::update::check_summary(self.update_count(), ok));
        }
    }

    /// Une note en haut de la fenêtre : versions jamais vérifiées, dépôt introuvable,
    /// ou outils dont les changements ne peuvent pas être suivis.
    fn window_notice(&self) -> Option<String> {
        if crate::github::origin() == Origin::Download {
            return crate::github::last_check().is_none().then(|| {
                "Versions pas encore vérifiées : cliquez ↻, ou cochez la vérification automatique dans Réglages → Mises à jour (⌘,).".to_owned()
            });
        }
        let folder = crate::source::folder();
        if crate::source::folder_is_valid(&folder) {
            let untracked = ofa_core::update::untracked(&self.cards.borrow());
            return (!untracked.is_empty()).then(|| {
                format!(
                    "Changements non suivis pour {} : seul le numéro de version est comparé, jusqu'à la prochaine installation (make install).",
                    untracked.join(", ")
                )
            });
        }
        Some(format!(
            "Dossier source introuvable ({}) : les mises à jour ne peuvent pas être détectées. Choisissez-le dans Réglages → Mises à jour (⌘,).",
            folder.display()
        ))
    }

    /// L'état de compilation d'un outil : en cours, en attente, ou raté.
    fn build_state(&self, bundle_id: &str) -> Option<ofa_core::build::BuildState> {
        if let Some(job) = self.job.borrow().as_ref()
            && job.tool.bundle_id == bundle_id
        {
            return Some(job.state.clone());
        }
        if self.queue.borrow().is_waiting(bundle_id) {
            return Some(ofa_core::build::BuildState::Queued);
        }
        self.failures.borrow().get(bundle_id).cloned()
    }

    /// Les cartes telles que la fenêtre les montre, compilations comprises.
    fn decorated(&self) -> (Vec<ofa_core::update::Card>, Option<ofa_core::update::Card>) {
        let decorate = |card: &ofa_core::update::Card| {
            let mut card = card.clone();
            card.build = self.build_state(card.tool.bundle_id);
            card
        };
        let cards = self.cards.borrow().iter().map(decorate).collect();
        let me = self.self_card.borrow().as_ref().map(decorate);
        (cards, me)
    }

    fn show_window(&self) {
        let (cards, me) = self.decorated();
        crate::window::show(
            self.mtm,
            &cards,
            me.as_ref(),
            self.window_notice().as_deref(),
        );
    }

    /// Ouvre la fenêtre One For All (menu, ofa://window, app rouverte).
    pub fn open_window(&self) {
        self.refresh_sources(false);
        crate::github::check_if_due(true);
        let (cards, me) = self.decorated();
        crate::window::open(
            self.mtm,
            &cards,
            me.as_ref(),
            self.window_notice().as_deref(),
        );
        tracing::info!("fenêtre ouverte");
        self.tick_window();
    }

    pub fn window_closed(&self) {
        self.window_timer.borrow_mut().take();
        tracing::info!("fenêtre fermée");
    }

    /// Recherche, tri ou disposition changés : la fenêtre est refaite.
    pub fn window_changed(&self) {
        self.show_window();
    }

    /// Fenêtre ouverte : un outil qui démarre ou quitte change sa carte tout de suite.
    fn tick_window(&self) {
        if !crate::window::is_open() {
            return;
        }
        let entries = tools::snapshot();
        let changed = {
            let cards = self.cards.borrow();
            entries.len() != cards.len()
                || entries
                    .iter()
                    .zip(cards.iter())
                    .any(|(e, c)| e.state != c.state)
        };
        if changed {
            // Installé ou désinstallé : version et commit changent aussi.
            self.refresh_sources(true);
        }
        *self.window_timer.borrow_mut() = Some(system::after(WINDOW_REFRESH_SECONDS, || {
            with(App::tick_window)
        }));
    }

    /// Bouton principal d'une carte : Ouvrir, ou Mettre à jour / Installer.
    pub fn card_primary_action(&self, index: usize) {
        let Some(card) = self.cards.borrow().get(index).cloned() else {
            return;
        };
        if card.update.is_some() && !card.can_update() {
            system::open_url(&card.tool.source_url());
        } else if card.update.is_some() || !card.state.is_installed() {
            self.enqueue(card.tool);
        } else {
            let ok = tools::launch(card.tool);
            tracing::info!(outil = card.tool.initials, ok, "ouvert depuis la fenêtre");
        }
    }

    /// Menu « … » : copier la commande, pour qui préfère le Terminal.
    pub fn copy_build_command(&self, index: usize) {
        let Some(tool) = tool_at(index) else {
            return;
        };
        self.copy_command(&format!(
            "cd '{}' && {}",
            crate::source::folder().display(),
            tool.install_command()
        ));
        self.toast.show("Commande copiée");
    }

    /// Tout ce qui a une mise à jour, OFA en dernier (il se relance à la fin).
    pub fn update_all(&self) {
        let tools: Vec<&'static ofa_core::Tool> = self
            .cards
            .borrow()
            .iter()
            .filter(|c| c.can_update())
            .map(|c| c.tool)
            .collect();
        for tool in tools {
            self.enqueue(tool);
        }
        if self
            .self_card
            .borrow()
            .as_ref()
            .is_some_and(ofa_core::update::Card::can_update)
        {
            self.enqueue(&ofa_core::SELF_TOOL);
        }
    }

    pub fn update_self(&self) {
        let only_on_github = self
            .self_card
            .borrow()
            .as_ref()
            .is_some_and(|c| c.update.is_some() && !c.can_update());
        if only_on_github {
            system::open_url(&ofa_core::SELF_TOOL.source_url());
            return;
        }
        self.enqueue(&ofa_core::SELF_TOOL);
    }

    pub fn retry_build(&self, index: usize) {
        if let Some(tool) = tool_at(index) {
            self.enqueue(tool);
        }
    }

    pub fn show_build_log(&self, index: usize) {
        if let Some(tool) = tool_at(index) {
            system::open_path(&crate::builder::log_path(tool).to_string_lossy());
        }
    }

    /// Ajoute un outil à la file ; il démarre tout de suite si rien ne compile.
    fn enqueue(&self, tool: &'static ofa_core::Tool) {
        self.failures.borrow_mut().remove(tool.bundle_id);
        let ready = match crate::github::origin() {
            Origin::Download => Ok(()),
            Origin::Source => crate::builder::prerequisites(&crate::source::folder()),
        };
        if let Err(message) = ready {
            tracing::warn!(outil = tool.initials, "prérequis manquant pour compiler");
            self.failures.borrow_mut().insert(
                tool.bundle_id,
                ofa_core::build::BuildState::Failed {
                    stage: ofa_core::build::Stage::Compilation,
                    message,
                },
            );
            self.show_window();
            return;
        }
        let start_now = self.queue.borrow_mut().push(tool.bundle_id);
        if start_now {
            self.start_job(tool);
        } else {
            tracing::info!(outil = tool.initials, "compilation en attente");
            self.show_window();
        }
    }

    fn start_job(&self, tool: &'static ofa_core::Tool) {
        let entry = tools::snapshot()
            .into_iter()
            .find(|e| e.tool.bundle_id == tool.bundle_id);
        let was_running = entry.is_some_and(|e| e.state == ToolState::Running)
            || tool.bundle_id == ofa_core::BUNDLE_ID;
        let first_install = entry.is_some_and(|e| e.state == ToolState::NotInstalled);
        let pull = self
            .cards
            .borrow()
            .iter()
            .chain(self.self_card.borrow().iter())
            .any(|c| c.tool.bundle_id == tool.bundle_id && c.needs_fetch());
        // Sur place pour une mise à jour, sinon dans le dossier choisi.
        let install_dir = tools::install_dir(tool);
        let order = crate::builder::Order {
            tool,
            was_running,
            first_install,
            install_dir: &install_dir,
        };
        let download = crate::github::origin() == Origin::Download;
        let job = if download {
            crate::builder::Job::download(order)
        } else {
            crate::builder::Job::build(order, &crate::source::folder(), pull)
        };
        match job {
            Ok(job) => {
                *self.job.borrow_mut() = Some(job);
                self.show_window();
                self.poll_build();
            }
            Err(message) => {
                self.failures.borrow_mut().insert(
                    tool.bundle_id,
                    ofa_core::build::BuildState::Failed {
                        stage: ofa_core::build::Stage::Installation,
                        message,
                    },
                );
                self.next_job();
            }
        }
    }

    /// Lit la sortie de la compilation en cours et fait avancer sa carte.
    fn poll_build(&self) {
        let finished = {
            let mut job = self.job.borrow_mut();
            let Some(job) = job.as_mut() else { return };
            let before = job.state.clone();
            let done = job.poll();
            if done.is_none() && job.state != before {
                crate::window::update_build(job.tool.bundle_id, &job.state, job.can_cancel());
            }
            done
        };
        match finished {
            None => {
                *self.build_timer.borrow_mut() =
                    Some(system::after(BUILD_POLL_SECONDS, || with(App::poll_build)));
            }
            Some(ok) => self.build_finished(ok),
        }
    }

    fn build_finished(&self, ok: bool) {
        let Some(job) = self.job.borrow_mut().take() else {
            return;
        };
        let tool = job.tool;
        // Annulée trop tard : l'outil est installé, on le dit et on le relance. OFA
        // lui-même n'est encore que préparé : il s'abandonne.
        if job.cancelled && (!ok || job.is_self) {
            if ok && job.downloaded {
                toolbox_kit::download::discard(&format!(
                    "{}/{}.app",
                    job.install_dir, tool.initials
                ));
            }
            self.toast
                .show(&format!("Installation de {} annulée", tool.initials));
        } else if !ok {
            tracing::warn!(outil = tool.initials, "installation ratée");
            self.failures
                .borrow_mut()
                .insert(tool.bundle_id, job.state.clone());
            self.announce(&format!("{} n'a pas pu être installé", tool.initials));
        } else if job.is_self {
            // OFA : un script le remplace et le relance une fois sorti.
            let replaced = if job.downloaded {
                let installed = format!("{}/{}.app", job.install_dir, tool.initials);
                toolbox_kit::download::replace_self(&installed, Some("ofa://window"))
            } else {
                let installed = ofa_core::build::self_install_path(
                    &tools::own_path(),
                    tools::app_path(tool.bundle_id).as_deref(),
                    tools::chosen_dir().as_deref(),
                );
                crate::builder::replace_self(&crate::source::folder(), &installed)
            };
            match replaced {
                Ok(()) => {
                    tools::quit_other_copies();
                    tracing::info!("OFA prêt : relance sur la nouvelle version");
                    NSApplication::sharedApplication(self.mtm).terminate(None);
                    return;
                }
                Err(error) => {
                    self.failures.borrow_mut().insert(
                        tool.bundle_id,
                        ofa_core::build::BuildState::Failed {
                            stage: ofa_core::build::Stage::Installation,
                            message: error,
                        },
                    );
                }
            }
        } else {
            tracing::info!(outil = tool.initials, "installé");
            if job.was_running || job.first_install {
                // La copie qu'on vient d'installer, même s'il en existe une autre.
                let installed = format!("{}/{}.app", job.install_dir, tool.initials);
                if !system::open_path(&installed) {
                    tools::launch(tool);
                }
            }
            self.announce(&format!("{} est installé", tool.initials));
        }
        self.refresh_sources(true);
        self.next_job();
    }

    /// Fin de compilation : un message, et le Dock qui rebondit si OFA n'est pas
    /// devant (réglage `notifyBuildDone`).
    fn announce(&self, text: &str) {
        self.toast.show(text);
        if bool_pref(NOTIFY_BUILD_DONE_KEY) {
            let app = NSApplication::sharedApplication(self.mtm);
            if !app.isActive() {
                app.requestUserAttention(
                    objc2_app_kit::NSRequestUserAttentionType::InformationalRequest,
                );
            }
        }
    }

    fn next_job(&self) {
        let next = self.queue.borrow_mut().finish();
        match next.and_then(|id| {
            CATALOG
                .iter()
                .chain([&ofa_core::SELF_TOOL])
                .find(|t| t.bundle_id == id)
        }) {
            Some(tool) => self.start_job(tool),
            None => self.show_window(),
        }
    }

    /// OFA quitte : une compilation en cours est arrêtée (sauf pendant la copie).
    pub fn will_terminate(&self) {
        if let Some(job) = self.job.borrow_mut().as_mut() {
            job.cancel();
        }
    }

    /// Développement : `OFA_DEV_BUILD=nfm` compile cet outil au lancement, fenêtre
    /// ouverte (pour vérifier la compilation sans cliquer).
    fn dev_build(&self) {
        let Some(app) = std::env::var_os("OFA_DEV_BUILD") else {
            return;
        };
        let app = app.to_string_lossy().to_uppercase();
        if let Some(tool) = CATALOG
            .iter()
            .chain([&ofa_core::SELF_TOOL])
            .find(|t| t.initials == app)
        {
            self.open_window();
            self.enqueue(tool);
        }
    }

    /// « Annuler » sur une carte : arrête la compilation, ou la retire de la file.
    pub fn cancel_build(&self, index: usize) {
        let Some(tool) = tool_at(index) else { return };
        if let Some(job) = self.job.borrow_mut().as_mut()
            && job.tool.bundle_id == tool.bundle_id
        {
            job.cancel();
            return;
        }
        self.queue.borrow_mut().remove(tool.bundle_id);
        self.failures.borrow_mut().remove(tool.bundle_id);
        self.show_window();
    }

    fn copy_command(&self, command: &str) {
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        // SAFETY: type de presse-papiers fourni par AppKit.
        unsafe {
            pasteboard.setString_forType(&NSString::from_str(command), NSPasteboardTypeString)
        };
    }

    /// Lance les outils choisis (« Lancer avec OFA ») qui ne tournent pas encore.
    fn launch_chosen_tools(&self, entries: &[Entry]) {
        let chosen = launch_with();
        for entry in entries {
            if entry.state == ToolState::Stopped
                && chosen.iter().any(|id| id == entry.tool.bundle_id)
            {
                let ok = tools::launch(entry.tool);
                tracing::info!(outil = entry.tool.initials, ok, "lancé avec OFA");
            }
        }
    }

    /// Le domaine partagé a changé (icône regroupée, nouvel état court…).
    fn toolbox_changed(&self) {
        appearance::apply(self.mtm, appearance::effective());
        self.show_window();
        self.refresh_title();
        self.refresh_settings();
        if self.menu_open.get() {
            self.fill_menu();
        }
    }

    fn tick_title(&self) {
        self.refresh_title();
        *self.title_timer.borrow_mut() = Some(system::after(TITLE_REFRESH_SECONDS, || {
            with(App::tick_title)
        }));
    }

    /// À côté de l'icône : l'état du premier outil regroupé qui en publie un.
    fn refresh_title(&self) {
        let title = show_status()
            .then(|| {
                tools::snapshot()
                    .iter()
                    .filter(|e| !tools::icon_visible(e.tool))
                    .find_map(tools::status)
            })
            .flatten();
        self.icon.set_title(title.as_deref());
    }

    pub fn toggle_status_in_menu_bar(&self) {
        let on = !show_status();
        set_bool_pref(SHOW_STATUS_KEY, on);
        tracing::info!(on, "état à côté de l'icône");
        self.refresh_title();
        self.refresh_settings();
    }

    /// « Icône séparée » d'un outil : l'outil, prévenu, l'affiche ou la masque.
    pub fn toggle_tool_icon(&self, index: usize) {
        let Some(tool) = CATALOG.get(index) else {
            return;
        };
        let visible = !tools::icon_visible(tool);
        toolbox::set_icon_visible(tool.bundle_id, visible);
        tracing::info!(outil = tool.initials, visible, "icône séparée");
        self.refresh_title();
    }

    /// L'état des outils qu'OFA peut proposer (voir `update::absent`).
    fn listed(&self) -> Vec<Entry> {
        let absent = ofa_core::update::absent(&self.cards.borrow());
        let mut entries = tools::snapshot();
        entries.retain(|e| e.state.is_installed() || !absent.contains(&e.tool.bundle_id));
        entries
    }

    /// Juste avant l'affichage du menu.
    pub fn fill_menu(&self) {
        let entries = self.listed();
        menu::fill(
            self.mtm,
            &self.menu,
            &entries,
            &bundle_version(),
            show_status(),
            show_undiscovered(),
            self.update_count(),
        );
        *self.shown.borrow_mut() = entries;
    }

    pub fn menu_opened(&self) {
        self.menu_open.set(true);
        self.schedule_refresh();
    }

    pub fn menu_closed(&self) {
        self.menu_open.set(false);
        self.refresh.borrow_mut().take();
    }

    fn schedule_refresh(&self) {
        *self.refresh.borrow_mut() = Some(system::after(REFRESH_SECONDS, || {
            with(App::refresh_open_menu)
        }));
    }

    /// Menu ouvert : si un outil a démarré ou quitté, le menu est refait sur place.
    fn refresh_open_menu(&self) {
        let entries = self.listed();
        if *self.shown.borrow() != entries {
            tracing::info!("état des outils changé : menu mis à jour");
            menu::fill(
                self.mtm,
                &self.menu,
                &entries,
                &bundle_version(),
                show_status(),
                show_undiscovered(),
                self.update_count(),
            );
            *self.shown.borrow_mut() = entries;
            self.refresh_title();
        }
        self.schedule_refresh();
    }

    /// Action rapide d'un outil (URL validée à la lecture de son Info.plist).
    pub fn run_tool_action(&self, index: usize, url: &str) {
        let Some(tool) = CATALOG.get(index) else {
            return;
        };
        if system::open_url(url) {
            tracing::info!(outil = tool.initials, url, "action rapide");
        } else {
            tracing::warn!(outil = tool.initials, url, "action rapide refusée");
        }
    }

    pub fn launch_tool(&self, index: usize) {
        let Some(tool) = CATALOG.get(index) else {
            return;
        };
        let ok = tools::launch(tool);
        tracing::info!(outil = tool.initials, ok, "lancement");
    }

    pub fn quit_tool(&self, index: usize) {
        let Some(tool) = CATALOG.get(index) else {
            return;
        };
        let ok = tools::quit(tool);
        tracing::info!(outil = tool.initials, ok, "demande de fermeture");
    }

    /// Ce que les Réglages affichent, maintenant.
    fn settings_state(&self) -> SettingsState {
        SettingsState {
            login: login_item::status(),
            launch_with: launch_with(),
            shared_appearance: appearance::shared(),
            shared_accent: toolbox_kit::accent::shared(),
            show_status: show_status(),
            show_undiscovered: show_undiscovered(),
            entries: tools::snapshot()
                .into_iter()
                .map(|e| {
                    let visible = tools::icon_visible(e.tool);
                    (e, visible)
                })
                .collect(),
            absent: ofa_core::update::absent(&self.cards.borrow()),
            registrations: toolbox::registrations(),
            messages: self.shortcut_messages.borrow().clone(),
            source_folder: crate::source::folder().display().to_string(),
            source_valid: crate::source::folder_is_valid(&crate::source::folder()),
            source_can_pull: crate::source::can_pull(&crate::source::folder()),
            install_dir: tools::new_tools_dir(),
            install_dir_chosen: tools::chosen_dir().is_some(),
            origin: crate::github::origin(),
            check_github: crate::github::enabled(),
            check_interval: crate::github::interval(),
            last_check: crate::github::last_check(),
            update_badge: bool_pref(UPDATE_BADGE_KEY),
            notify_build_done: bool_pref(NOTIFY_BUILD_DONE_KEY),
        }
    }

    /// Réglages d'OFA (⌘,, ou OFA rouvert depuis le Finder).
    pub fn open_settings(&self) {
        let state = self.settings_state();
        let mut window = self.settings_window.borrow_mut();
        match window.as_ref() {
            None => *window = Some(settings::window(self.mtm, &self.settings_target, &state)),
            Some(ui) => ui.refresh(self.mtm, &self.settings_target, &state),
        }
        *self.shown_settings.borrow_mut() = Some(state);
        if let Some(ui) = window.as_ref() {
            ui.show(self.mtm);
        }
    }

    /// Reconstruit les Réglages si ce qu'ils affichent a changé, après coup (le
    /// contrôle qui a déclenché le changement est peut-être dans la page remplacée).
    fn refresh_settings(&self) {
        if self.settings_window.borrow().is_none() {
            return;
        }
        system::on_main_thread(|| {
            with(|a| {
                let state = a.settings_state();
                if a.shown_settings.borrow().as_ref() == Some(&state) {
                    return;
                }
                if let Some(ui) = a.settings_window.borrow().as_ref() {
                    ui.refresh(a.mtm, &a.settings_target, &state);
                }
                *a.shown_settings.borrow_mut() = Some(state);
            })
        });
    }

    // --- Réglages : Général -------------------------------------------------------

    pub fn set_launch_at_login(&self, on: bool) {
        if let Err(code) = login_item::set_enabled(on) {
            tracing::warn!(code, on, "lancement à l'ouverture de session refusé");
        }
        if login_item::status() == login_item::LoginItem::RequiresApproval {
            login_item::open_system_settings();
        }
        self.refresh_settings();
    }

    pub fn set_launch_with(&self, bundle_id: &str, on: bool) {
        let mut ids = launch_with();
        ids.retain(|id| id != bundle_id);
        if on {
            ids.push(bundle_id.to_owned());
        }
        save_launch_with(&ids);
        tracing::info!(outil = bundle_id, on, "lancer avec OFA");
    }

    /// Apparence imposée à toutes les apps (`None` : chaque app choisit).
    pub fn set_shared_appearance(&self, choice: Option<Appearance>) {
        appearance::set_shared(choice);
        appearance::apply(self.mtm, appearance::effective());
        tracing::info!(
            apparence = choice.map(Appearance::code),
            "apparence de toutes les apps"
        );
    }

    /// Accent imposé à toutes les apps (`None` : chaque app choisit).
    pub fn set_shared_accent(&self, choice: Option<toolbox_kit::accent::Accent>) {
        toolbox_kit::accent::set_shared(choice.as_ref());
        tracing::info!(accent = ?choice.as_ref().map(toolbox_kit::accent::Accent::code), "accent de toutes les apps");
        self.refresh_settings();
    }

    pub fn set_show_status(&self, on: bool) {
        set_bool_pref(SHOW_STATUS_KEY, on);
        self.refresh_title();
    }

    pub fn set_show_undiscovered(&self, on: bool) {
        set_bool_pref(SHOW_UNDISCOVERED_KEY, on);
    }

    // --- Réglages : Mises à jour --------------------------------------------------

    pub fn choose_source_folder(&self) {
        if let Some(path) = toolbox_kit::dialogs::choose_folder(self.mtm, "Choisir") {
            crate::source::set_folder(Some(&path));
            tracing::info!("dossier source choisi");
            self.refresh_sources(true);
            self.refresh_settings();
        }
    }

    pub fn reset_source_folder(&self) {
        crate::source::set_folder(None);
        self.refresh_sources(true);
        self.refresh_settings();
    }

    /// Dossier des nouveaux outils, retenu pour toutes les apps (`make install` aussi).
    pub fn choose_install_dir(&self) {
        if let Some(path) = toolbox_kit::dialogs::choose_folder(self.mtm, "Choisir") {
            tools::set_chosen_dir(Some(&path));
            tracing::info!("dossier d'installation choisi");
            self.refresh_sources(true);
            self.refresh_settings();
        }
    }

    pub fn reset_install_dir(&self) {
        tools::set_chosen_dir(None);
        self.refresh_sources(true);
        self.refresh_settings();
    }

    /// GitHub ou code source : les cartes et l'onglet suivent.
    pub fn set_origin(&self, origin: Origin) {
        crate::github::set_origin(origin);
        tracing::info!(origine = origin.code(), "origine des outils");
        self.refresh_sources(true);
        self.refresh_settings();
    }

    pub fn set_check_github(&self, on: bool) {
        crate::github::set_enabled(on);
        tracing::info!(on, "vérification GitHub");
        if on {
            // L'utilisateur vient de l'activer : il attend un résultat.
            self.check_now();
        } else {
            self.refresh_sources(true);
        }
        self.refresh_settings();
    }

    pub fn set_check_interval(&self, interval: ofa_core::github::Interval) {
        crate::github::set_interval(interval);
        self.refresh_settings();
    }

    pub fn set_update_badge(&self, on: bool) {
        set_bool_pref(UPDATE_BADGE_KEY, on);
        self.refresh_badge();
    }

    pub fn set_notify_build_done(&self, on: bool) {
        set_bool_pref(NOTIFY_BUILD_DONE_KEY, on);
    }

    // --- Réglages : Catalogue -----------------------------------------------------

    pub fn open_source(&self) {
        system::open_url(ofa_core::SOURCE_URL);
    }

    /// Copie « make install APP=… » dans le presse-papiers.
    pub fn copy_install_command(&self, index: usize) {
        let Some(tool) = CATALOG.get(index) else {
            return;
        };
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        // SAFETY: type de presse-papiers fourni par AppKit.
        let ok = unsafe {
            pasteboard.setString_forType(
                &NSString::from_str(&tool.install_command()),
                NSPasteboardTypeString,
            )
        };
        tracing::info!(outil = tool.initials, ok, "commande copiée");
    }

    /// Raccourci d'un outil modifié dans OFA (`None` : aucun). Refusé s'il est déjà
    /// pris par un autre outil ; sinon inscrit au registre, et l'outil l'adopte
    /// (tout de suite s'il tourne, à son prochain lancement sinon).
    pub fn set_tool_shortcut(&self, id: &str, new: Option<Shortcut>) {
        let registrations = toolbox::registrations();
        let Some(mut registration) = registrations.iter().find(|r| r.id == id).cloned() else {
            return;
        };
        let storage = new.as_ref().map(Shortcut::to_storage);
        let refused = storage
            .as_deref()
            .and_then(|s| shortcut_registry::owner(&registrations, s, id));
        if let (Some(other), Some(shortcut)) = (refused, &new) {
            tracing::warn!(id, "raccourci refusé : déjà pris par un autre outil");
            self.shortcut_messages.borrow_mut().insert(
                id.to_owned(),
                format!(
                    "{shortcut} est déjà utilisé par {} — {}.",
                    other.app_name, other.title
                ),
            );
        } else {
            self.shortcut_messages.borrow_mut().remove(id);
            registration.shortcut = storage;
            tracing::info!(id, "raccourci modifié depuis OFA");
            toolbox::register_shortcut(registration);
        }
        self.refresh_settings();
    }

    /// « Réglages… » d'un outil, via son schéma d'URL (macOS le lance au besoin).
    pub fn open_tool_settings(&self, index: usize) {
        let Some(tool) = CATALOG.get(index) else {
            return;
        };
        let url = tool.url("settings");
        if system::open_url(&url) {
            tracing::info!(outil = tool.initials, "Réglages ouverts");
        } else {
            tracing::warn!(outil = tool.initials, "impossible d'ouvrir les Réglages");
        }
    }
}
