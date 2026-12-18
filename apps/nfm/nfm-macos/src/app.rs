//! État de NFM, vivant sur le thread principal.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use nfm_core::{
    APP_NAME, Agenda, FULL_NAME, Filter, Meeting, Scheduler, Settings, Snooze, Timestamp,
    VideoLink, label,
};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplicationDidChangeScreenParametersNotification, NSMenu, NSWorkspaceDidWakeNotification,
};
use objc2_event_kit::EKEventStoreChangedNotification;
use objc2_foundation::{
    NSCalendarDayChangedNotification, NSDate, NSDateFormatter, NSDateFormatterStyle,
};
use toolbox_kit::appearance;
use toolbox_kit::global_shortcut::GlobalShortcut;
use toolbox_kit::hotkey::Shortcut;
use toolbox_kit::login_item::{self, LoginItem};
use toolbox_kit::menu_bar::MenuBarIcon;
use toolbox_kit::settings_window::{AppIdentity, SettingsWindow, Tab};
use toolbox_kit::sounds;
use toolbox_kit::system::{self, Observer, Timer};
use toolbox_kit::toolbox;
use toolbox_kit::whats_new;

use crate::alert::{self, AlertWindows};
use crate::calendar::{Access, CalendarInfo, CalendarSource};
use crate::settings_ui::{self, SettingsAction, SettingsTarget};
use crate::{menu, news, prefs};

const SYMBOL_OK: &str = "calendar.badge.clock";
const SYMBOL_WARNING: &str = "calendar.badge.exclamationmark";
const LABEL: &str = "NFM — Never Forget Meeting";
/// L'alerte de test simule une réunion qui commence dans une minute.
const TEST_ALERT_LEAD: Timestamp = 60;
/// Rafraîchissement du compte à rebours de la barre des menus.
const COUNTDOWN_REFRESH_SECONDS: f64 = 15.0;
/// Lien de démonstration de l'alerte de test (salle Jitsi publique et éphémère).
const TEST_ALERT_LINK: &str = "https://meet.jit.si/NFM-alerte-de-test";
/// Onglets de la fenêtre Réglages.
const TAB_GENERAL: usize = 0;
const TAB_CALENDARS: usize = 1;

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Exécute `f` avec l'app, si elle est installée sur ce thread.
pub fn with(f: impl FnOnce(&App)) {
    if let Some(app) = APP.with(|cell| cell.get().cloned()) {
        f(&app);
    }
}

fn now() -> f64 {
    NSDate::now().timeIntervalSince1970()
}

/// Filtre neutre : l'agenda est déjà filtré, on y ajoute juste l'alerte de test.
fn no_filter() -> Filter {
    Filter {
        skip_all_day: false,
        skip_declined: false,
        enabled_calendars: None,
    }
}

/// Une alerte à l'écran.
struct Shown {
    meeting: Meeting,
    // Gardé vivant pour laisser l'alerte à l'écran ; la détruire la ferme.
    _windows: AlertWindows,
}

pub struct App {
    mtm: MainThreadMarker,
    icon: MenuBarIcon,
    menu: Retained<NSMenu>,
    calendar: CalendarSource,
    access: Cell<Access>,
    settings: RefCell<Settings>,
    agenda: RefCell<Agenda>,
    /// Réunion fictive de l'alerte de test, planifiée comme une vraie (pour les reports).
    test_meeting: RefCell<Option<Meeting>>,
    scheduler: RefCell<Scheduler>,
    timer: RefCell<Option<Timer>>,
    countdown_timer: RefCell<Option<Timer>>,
    shown: RefCell<Option<Shown>>,
    time_format: Retained<NSDateFormatter>,
    observers: RefCell<Vec<Observer>>,
    // Réglages : fenêtre créée à la première ouverture.
    settings_window: RefCell<Option<SettingsWindow>>,
    settings_target: Retained<SettingsTarget>,
    sounds: Vec<String>,
    calendars: RefCell<Vec<CalendarInfo>>,
    expanded: RefCell<HashSet<String>>,
    /// Raccourci global « Rejoindre la prochaine réunion » (aucun par défaut),
    /// inscrit au registre partagé de la boîte à outils.
    join_shortcut: GlobalShortcut,
    /// Pourquoi le dernier raccourci choisi a été refusé.
    join_message: RefCell<Option<String>>,
    /// Apparence imposée par OFA, telle que vue la dernière fois.
    shared_look: RefCell<(
        Option<appearance::Appearance>,
        Option<toolbox_kit::accent::Accent>,
    )>,
}

impl App {
    /// Crée l'app et l'installe pour ce thread. À appeler une fois, au lancement.
    pub fn install(mtm: MainThreadMarker, menu: Retained<NSMenu>) {
        let settings = prefs::load();
        // Celle imposée par OFA à toutes les apps, sinon le choix de NFM.
        appearance::apply(mtm, appearance::effective());
        let icon = MenuBarIcon::new(mtm, SYMBOL_OK, LABEL);
        icon.set_menu(&menu);
        icon.set_visible(settings.show_menu_bar_icon);
        let time_format = NSDateFormatter::new();
        time_format.setDateStyle(NSDateFormatterStyle::NoStyle);
        time_format.setTimeStyle(NSDateFormatterStyle::ShortStyle);
        let app = Rc::new(Self {
            mtm,
            icon,
            menu,
            calendar: CalendarSource::new(),
            access: Cell::new(CalendarSource::access()),
            scheduler: RefCell::new(Scheduler::new(settings.alert_lead_minutes)),
            settings: RefCell::new(settings),
            agenda: RefCell::default(),
            test_meeting: RefCell::default(),
            timer: RefCell::default(),
            countdown_timer: RefCell::default(),
            shown: RefCell::default(),
            time_format,
            observers: RefCell::default(),
            settings_window: RefCell::default(),
            settings_target: SettingsTarget::new(mtm),
            sounds: sounds::available(),
            calendars: RefCell::default(),
            expanded: RefCell::default(),
            join_shortcut: GlobalShortcut::new(
                nfm_core::BUNDLE_ID,
                "NFM",
                "nfm.join-next",
                "Rejoindre la prochaine réunion",
                prefs::load_join_shortcut(),
                || with(App::join_next),
            ),
            join_message: RefCell::default(),
            shared_look: RefCell::new((appearance::shared(), toolbox_kit::accent::shared())),
        });
        APP.with(|cell| {
            let _ = cell.set(app.clone());
        });
        // Reprend un raccourci choisi dans OFA pendant que NFM était arrêté.
        let join = app.join_shortcut.start();
        prefs::save_join_shortcut(join.as_ref());
        // L'accès à l'agenda a déjà été demandé : NFM a déjà servi sur ce Mac.
        let existing_user = app.access.get() != Access::NotDetermined;
        app.start();
        whats_new::show_after_update(mtm, news::NOTES, existing_user);
    }

    fn start(&self) {
        // SAFETY: constantes de notification fournies par les frameworks, lues sur le thread principal.
        let (store_changed, day_changed, did_wake, screens_changed) = unsafe {
            (
                EKEventStoreChangedNotification,
                NSCalendarDayChangedNotification,
                NSWorkspaceDidWakeNotification,
                NSApplicationDidChangeScreenParametersNotification,
            )
        };
        let reload = || with(App::reload);
        let center = system::default_center();
        let mut observers = self.observers.borrow_mut();
        observers.push(system::observe(
            &center,
            store_changed,
            Some(self.calendar.store()),
            reload,
        ));
        observers.push(system::observe(&center, day_changed, None, reload));
        observers.push(system::observe(
            &system::workspace_center(),
            did_wake,
            None,
            reload,
        ));
        observers.push(system::observe(&center, screens_changed, None, || {
            with(App::screens_changed)
        }));
        // OFA (ou une autre app de la boîte à outils) a changé le domaine partagé.
        observers.push(toolbox::observe(|| with(App::toolbox_changed)));
        drop(observers);

        if self.access.get() == Access::NotDetermined {
            tracing::info!("demande d'accès à l'agenda");
            self.calendar.request_access(|| with(App::access_changed));
        }
        self.access_changed();
        self.tick_countdown();
        // Icône masquée : sans les Réglages, rien ne montrerait que NFM tourne.
        if !self.settings.borrow().show_menu_bar_icon {
            tracing::info!("icône masquée : NFM tourne en arrière-plan");
        }
    }

    /// Relit l'autorisation, met l'icône à jour et recharge l'agenda.
    fn access_changed(&self) {
        let access = CalendarSource::access();
        self.access.set(access);
        let symbol = if access == Access::Denied {
            SYMBOL_WARNING
        } else {
            SYMBOL_OK
        };
        self.icon.set_symbol(symbol, LABEL);
        tracing::info!(?access, "accès agenda");
        self.reload();
    }

    /// Recharge les réunions du jour depuis EventKit, puis replanifie.
    pub fn reload(&self) {
        let agenda = match self.access.get() {
            Access::Granted => {
                let settings = self.settings.borrow();
                let mut meetings = self.calendar.today();
                for meeting in &mut meetings {
                    settings.decorate(meeting);
                }
                Agenda::new(meetings, &settings.filter())
            }
            _ => Agenda::default(),
        };
        tracing::info!(count = agenda.meetings().len(), "agenda rechargé");
        *self.agenda.borrow_mut() = agenda;
        let planned = self.planned();
        self.scheduler.borrow_mut().retain_known(&planned);
        self.menu.update();
        self.refresh_countdown();
        self.evaluate();
    }

    /// Ce que le planificateur surveille : l'agenda du jour, plus l'alerte de test éventuelle.
    fn planned(&self) -> Agenda {
        let agenda = self.agenda.borrow();
        let test = self.test_meeting.borrow().clone();
        match test {
            Some(test) => Agenda::new(
                agenda.meetings().iter().cloned().chain([test]),
                &no_filter(),
            ),
            None => agenda.clone(),
        }
    }

    /// Affiche l'alerte due s'il y en a une, puis réarme le minuteur unique.
    fn evaluate(&self) {
        let now_f = now();
        let now = now_f as Timestamp;
        let planned = self.planned();
        if self.shown.borrow().is_none() {
            let due = self
                .scheduler
                .borrow()
                .due(&planned, now)
                .first()
                .map(|m| (*m).clone());
            if let Some(meeting) = due {
                self.scheduler.borrow_mut().mark_handled(&meeting.id);
                tracing::info!(id = %meeting.id, start = meeting.start, now, "alerte");
                self.show(meeting, true);
            }
        }
        let next = self.scheduler.borrow().next_wakeup(&planned, now);
        *self.timer.borrow_mut() = next.map(|at| {
            tracing::debug!(at, "minuteur armé");
            system::after(at as f64 - now_f, || with(App::evaluate))
        });
    }

    fn show(&self, meeting: Meeting, with_sound: bool) {
        // Fermer l'alerte précédente avant d'en ouvrir une autre.
        self.shown.borrow_mut().take();
        let sound = with_sound
            .then(|| {
                self.settings
                    .borrow()
                    .sound_for(&meeting.calendar_id)
                    .map(str::to_owned)
            })
            .flatten();
        let windows = alert::show(
            self.mtm,
            &meeting,
            now() as Timestamp,
            &self.time_format,
            sound.as_deref(),
            self.settings.borrow().show_link_in_alert,
        );
        *self.shown.borrow_mut() = Some(Shown {
            meeting,
            _windows: windows,
        });
    }

    /// Ferme l'alerte affichée et rend sa réunion.
    fn close_alert(&self) -> Option<Meeting> {
        self.shown.borrow_mut().take().map(|shown| shown.meeting)
    }

    fn forget_test_meeting(&self, meeting: &Meeting) {
        let mut test = self.test_meeting.borrow_mut();
        if test.as_ref().is_some_and(|t| t.id == meeting.id) {
            *test = None;
        }
    }

    /// « Ignorer » ou ⎋ : ferme l'alerte, puis montre la suivante si elle est due.
    pub fn dismiss_alert(&self) {
        if let Some(meeting) = self.close_alert() {
            tracing::info!(id = %meeting.id, "alerte ignorée");
            self.forget_test_meeting(&meeting);
        }
        self.evaluate();
    }

    /// « Rejoindre » ou ↩ : ouvre la visio et ferme l'alerte.
    pub fn join_alert(&self) {
        let Some(meeting) = self.close_alert() else {
            return;
        };
        if let Some(link) = meeting.video_link() {
            tracing::info!(id = %meeting.id, service = link.service.name(), "rejoindre");
            open_video_link(&link);
        }
        self.forget_test_meeting(&meeting);
        self.evaluate();
    }

    /// « Dans 1 min » (R), « Dans 5 min », « À l'heure du début ».
    pub fn snooze_alert(&self, choice: Snooze) {
        let now = now() as Timestamp;
        let until = self
            .shown
            .borrow()
            .as_ref()
            .and_then(|s| choice.until(&s.meeting, now));
        let Some(until) = until else { return };
        if let Some(meeting) = self.close_alert() {
            tracing::info!(id = %meeting.id, until, ?choice, "alerte reportée");
            self.scheduler.borrow_mut().snooze(&meeting.id, until);
        }
        self.evaluate();
    }

    /// Clic sur une réunion du menu : rejoindre si elle a un lien.
    pub fn join_from_menu(&self, occurrence_id: &str) {
        let meeting = self
            .agenda
            .borrow()
            .meetings()
            .iter()
            .find(|m| m.id == occurrence_id)
            .cloned();
        if let Some(meeting) = meeting {
            self.join_meeting(&meeting);
        }
    }

    /// `nfm://join-next` : l'alerte affichée, sinon la réunion en cours ou la prochaine, avec un lien.
    pub fn join_next(&self) {
        if self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|s| s.meeting.video_link().is_some())
        {
            return self.join_alert();
        }
        let now = now() as Timestamp;
        let next = self
            .agenda
            .borrow()
            .meetings()
            .iter()
            .find(|m| !m.is_over(now) && m.video_link().is_some())
            .cloned();
        match next {
            Some(meeting) => self.join_meeting(&meeting),
            None => tracing::info!("aucune réunion à rejoindre"),
        }
    }

    /// Rejoindre hors alerte : la réunion ne déclenchera plus d'alerte.
    fn join_meeting(&self, meeting: &Meeting) {
        let Some(link) = meeting.video_link() else {
            return;
        };
        tracing::info!(id = %meeting.id, service = link.service.name(), "rejoindre");
        open_video_link(&link);
        self.scheduler.borrow_mut().mark_handled(&meeting.id);
        if self
            .shown
            .borrow()
            .as_ref()
            .is_some_and(|s| s.meeting.id == meeting.id)
        {
            self.close_alert();
        }
        self.evaluate();
    }

    /// Alerte de test depuis le menu : une réunion fictive dans une minute.
    pub fn show_test_alert(&self) {
        let now = now() as Timestamp;
        let start = now + TEST_ALERT_LEAD;
        let meeting = Meeting {
            id: Meeting::occurrence_id("nfm-test", start),
            calendar_id: String::new(),
            calendar_name: "Alerte de test".into(),
            calendar_color: None,
            title: "Réunion de démonstration".into(),
            start,
            end: start + 30 * 60,
            all_day: false,
            declined: false,
            location: Some("Salle imaginaire".into()),
            url: Some(TEST_ALERT_LINK.into()),
            notes: None,
            lead_minutes: None,
        };
        tracing::info!("alerte de test");
        self.scheduler.borrow_mut().mark_handled(&meeting.id);
        *self.test_meeting.borrow_mut() = Some(meeting.clone());
        self.show(meeting, true);
    }

    /// Écran branché ou débranché : on redessine l'alerte affichée sur les nouveaux écrans.
    fn screens_changed(&self) {
        let meeting = self.shown.borrow().as_ref().map(|s| s.meeting.clone());
        if let Some(meeting) = meeting {
            tracing::info!("écrans modifiés, alerte redessinée");
            self.show(meeting, false);
        }
    }

    /// Met à jour « dans 12 min » à côté de l'icône, puis se réarme.
    fn tick_countdown(&self) {
        self.refresh_countdown();
        *self.countdown_timer.borrow_mut() = Some(system::after(COUNTDOWN_REFRESH_SECONDS, || {
            with(App::tick_countdown)
        }));
    }

    fn refresh_countdown(&self) {
        let now = now() as Timestamp;
        let countdown = self
            .agenda
            .borrow()
            .next_upcoming(now)
            .and_then(|m| label::menu_countdown(m.start, now));
        let shown = self.settings.borrow().show_countdown_in_menu_bar;
        self.icon.set_title(countdown.as_deref().filter(|_| shown));
        // État court pour OFA, montré quand l'icône de NFM y est regroupée.
        toolbox::set_status(nfm_core::BUNDLE_ID, countdown.as_deref());
    }

    /// Le domaine partagé a changé : l'icône a peut-être été regroupée dans OFA
    /// (ou rendue séparée).
    fn toolbox_changed(&self) {
        // Apparence imposée (ou rendue) par OFA : appliquée en direct, et le
        // contrôle des Réglages redessiné (seulement si elle a changé : NFM reçoit
        // aussi ses propres notifications, chaque minute).
        let shared = (appearance::shared(), toolbox_kit::accent::shared());
        if self.shared_look.replace(shared.clone()) != shared {
            appearance::apply(self.mtm, appearance::effective());
            system::on_main_thread(|| with(App::rebuild_settings_views));
        }
        // Raccourci modifié dans OFA : on l'adopte et on le mémorise.
        if let Some(shortcut) = self.join_shortcut.sync_from_registry() {
            prefs::save_join_shortcut(shortcut.as_ref());
            self.join_message.borrow_mut().take();
            system::on_main_thread(|| with(App::rebuild_settings_views));
        }
        let Some(visible) = toolbox::icon_visible(nfm_core::BUNDLE_ID) else {
            return;
        };
        if self.settings.borrow().show_menu_bar_icon == visible {
            return;
        }
        self.settings.borrow_mut().show_menu_bar_icon = visible;
        prefs::save(&self.settings.borrow());
        self.icon.set_visible(visible);
        tracing::info!(visible, "icône pilotée par OFA");
        system::on_main_thread(|| with(App::rebuild_settings_views));
    }

    /// Remplit le menu juste avant son affichage.
    pub fn fill_menu(&self, menu: &NSMenu) {
        let now = now() as Timestamp;
        menu::fill(
            self.mtm,
            menu,
            self.access.get(),
            &self.agenda.borrow(),
            now,
            &self.time_format,
        );
    }

    // --- Réglages --------------------------------------------------------------

    /// Ouvre la fenêtre Réglages (⌘,, `nfm://settings`, réouverture de l'app).
    pub fn open_settings(&self) {
        *self.calendars.borrow_mut() = self.calendar.calendars();
        if self.settings_window.borrow().is_none() {
            let window = SettingsWindow::for_app(
                self.mtm,
                AppIdentity {
                    name: FULL_NAME,
                    initials: APP_NAME,
                },
                vec![
                    Tab {
                        label: "Général",
                        symbol: "gearshape",
                        view: self.general_view(),
                    },
                    Tab {
                        label: "Agendas",
                        symbol: "calendar",
                        view: self.calendars_view(),
                    },
                ],
            );
            *self.settings_window.borrow_mut() = Some(window);
        } else {
            self.rebuild_settings_views();
        }
        if let Some(window) = self.settings_window.borrow().as_ref() {
            window.show(self.mtm);
        }
    }

    fn general_view(&self) -> Retained<objc2_app_kit::NSView> {
        settings_ui::general_view(
            self.mtm,
            &self.settings.borrow(),
            &self.sounds,
            login_item::status(),
            &self.settings_target,
            self.join_shortcut.current().as_ref(),
            self.join_message.borrow().as_deref(),
        )
    }

    /// Accentuation : couleur par défaut d'un agenda sans couleur, boutons d'alerte.
    pub fn set_accent(&self, choice: toolbox_kit::accent::Accent) {
        toolbox_kit::accent::save(&choice);
        tracing::info!(accent = %choice.code(), "accentuation");
        system::on_main_thread(|| with(App::rebuild_settings_views));
    }

    // --- Raccourci « Rejoindre la prochaine réunion » --------------------------

    pub fn suspend_join_shortcut(&self) {
        self.join_shortcut.suspend();
    }

    pub fn resume_join_shortcut(&self) {
        self.join_shortcut.resume();
    }

    /// Nouveau raccourci (`None` : aucun). Refusé s'il est pris par un autre outil
    /// de la boîte à outils (même arrêté) ou par une autre app.
    pub fn change_join_shortcut(&self, new: Option<Shortcut>) {
        let message = match self.join_shortcut.change(new.clone()) {
            Ok(()) => {
                prefs::save_join_shortcut(new.as_ref());
                tracing::info!(raccourci = ?new.as_ref().map(ToString::to_string), "raccourci « Rejoindre »");
                None
            }
            Err(refusal) => {
                let kept = self
                    .join_shortcut
                    .current()
                    .map_or("Aucun raccourci n'est défini.".to_owned(), |s| {
                        format!("{s} est conservé.")
                    });
                let message = new
                    .as_ref()
                    .map(|s| format!("{} {kept}", refusal.message(s)));
                tracing::warn!(?refusal, "raccourci « Rejoindre » refusé");
                message
            }
        };
        *self.join_message.borrow_mut() = message;
        system::on_main_thread(|| with(App::rebuild_settings_views));
    }

    fn calendars_view(&self) -> Retained<objc2_app_kit::NSView> {
        settings_ui::calendars_view(
            self.mtm,
            &self.settings.borrow(),
            &self.calendars.borrow(),
            &self.expanded.borrow(),
            &self.sounds,
            &self.settings_target,
        )
    }

    fn rebuild_settings_views(&self) {
        if let Some(window) = self.settings_window.borrow().as_ref() {
            window.replace_tab_view(TAB_GENERAL, &self.general_view());
            window.replace_tab_view(TAB_CALENDARS, &self.calendars_view());
        }
    }

    /// Une action venue d'un contrôle des Réglages.
    pub fn settings_action(&self, action: SettingsAction) {
        tracing::debug!(?action, "réglage");
        // Vues à redessiner après coup (jamais pendant l'action du contrôle qui l'envoie).
        let mut redraw = false;
        match action {
            SettingsAction::Appearance(choice) => {
                appearance::save(choice);
                appearance::apply(self.mtm, appearance::effective());
                tracing::info!(apparence = choice.code(), "apparence");
                return;
            }
            SettingsAction::Play(calendar_id) => {
                let settings = self.settings.borrow();
                let sound = match &calendar_id {
                    Some(id) => settings.sound_for(id),
                    None => {
                        (!settings.sound_name.is_empty()).then_some(settings.sound_name.as_str())
                    }
                };
                if let Some(sound) = sound {
                    sounds::play(sound);
                }
                return;
            }
            SettingsAction::ToggleCustomize(id) => {
                let mut expanded = self.expanded.borrow_mut();
                if !expanded.remove(&id) {
                    expanded.insert(id);
                }
                system::on_main_thread(|| with(App::rebuild_settings_views));
                return;
            }
            SettingsAction::Toggle(settings_ui::LAUNCH_AT_LOGIN, on) => {
                if let Err(code) = login_item::set_enabled(on) {
                    tracing::warn!(code, on, "lancement à l'ouverture de session refusé");
                }
                if login_item::status() == LoginItem::RequiresApproval {
                    login_item::open_system_settings();
                }
                system::on_main_thread(|| with(App::rebuild_settings_views));
                return;
            }
            action => {
                let mut settings = self.settings.borrow_mut();
                match action {
                    SettingsAction::Lead(minutes) => settings.alert_lead_minutes = minutes,
                    SettingsAction::Sound(name) => {
                        sounds::play(&name);
                        settings.sound_name = name;
                    }
                    SettingsAction::Toggle(key, on) => {
                        match key {
                            settings_ui::SHOW_ICON => settings.show_menu_bar_icon = on,
                            settings_ui::SHOW_LINK => settings.show_link_in_alert = on,
                            settings_ui::SHOW_COUNTDOWN => settings.show_countdown_in_menu_bar = on,
                            settings_ui::SKIP_ALL_DAY => settings.skip_all_day = on,
                            settings_ui::SKIP_DECLINED => settings.skip_declined = on,
                            _ => {}
                        }
                        redraw = key == settings_ui::SHOW_ICON;
                    }
                    SettingsAction::CalendarEnabled(id, on) => {
                        let calendars = self.calendars.borrow();
                        settings.set_calendar_enabled(
                            &id,
                            on,
                            calendars.iter().map(|c| c.id.as_str()),
                        );
                    }
                    SettingsAction::ResetCalendar(id) => {
                        settings.reset_override(&id);
                        redraw = true;
                    }
                    SettingsAction::CalendarName(id, name) => {
                        let name = name.trim().to_owned();
                        settings
                            .update_override(&id, |o| o.name = (!name.is_empty()).then_some(name));
                        redraw = true;
                    }
                    SettingsAction::CalendarColor(id, rgb) => {
                        settings.update_override(&id, |o| o.color = Some(rgb));
                    }
                    SettingsAction::CalendarSound(id, sound) => {
                        if let Some(name) = sound.as_deref().filter(|n| !n.is_empty()) {
                            sounds::play(name);
                        }
                        settings.update_override(&id, |o| o.sound_name = sound);
                        redraw = true;
                    }
                    SettingsAction::CalendarLead(id, lead) => {
                        settings.update_override(&id, |o| o.alert_lead_minutes = lead);
                        redraw = true;
                    }
                    SettingsAction::Play(_)
                    | SettingsAction::Appearance(_)
                    | SettingsAction::ToggleCustomize(_) => {
                        unreachable!("traité plus haut")
                    }
                }
            }
        }
        self.settings_changed();
        if redraw {
            system::on_main_thread(|| with(App::rebuild_settings_views));
        }
    }

    /// Enregistre les réglages et les applique partout.
    fn settings_changed(&self) {
        let settings = self.settings.borrow().clone();
        prefs::save(&settings);
        self.scheduler
            .borrow_mut()
            .set_lead_minutes(settings.alert_lead_minutes);
        self.icon.set_visible(settings.show_menu_bar_icon);
        self.reload();
    }
}

/// Ouvre l'app native (Teams, Zoom) si elle est installée, sinon le lien web.
fn open_video_link(link: &VideoLink) {
    let opened = link
        .app_url()
        .filter(|url| system::can_open(url))
        .is_some_and(|url| system::open_url(&url));
    if !opened && !system::open_url(&link.url) {
        tracing::warn!(
            service = link.service.name(),
            "impossible d'ouvrir le lien de visio"
        );
    }
}
