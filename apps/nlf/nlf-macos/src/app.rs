//! État de NLF, vivant sur le thread principal.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use nlf_core::rhythm::{FOCUS_RANGE, MINUTE};
use nlf_core::store::Store;
use nlf_core::task::MAX_STEPS;
use nlf_core::{BUNDLE_ID, Chime, Event, FULL_NAME, Phase, Scene, Size, Step, Timer, format};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBeep, NSEvent, NSEventModifierFlags, NSWorkspaceDidWakeNotification,
    NSWorkspaceWillSleepNotification,
};
use toolbox_kit::accent::{self, Accent};
use toolbox_kit::appearance::{self, Appearance};
use toolbox_kit::login_item;
use toolbox_kit::menu_bar::{Click, MenuBarIcon};
use toolbox_kit::system::{self, Observer};
use toolbox_kit::{sounds, toolbox, whats_new};

use crate::data::Data;
use crate::icon::{self, Look};
use crate::panel::{Content, Panel, Secondary};
use crate::settings::{self, SettingsState, SettingsTarget, SettingsUi};
use crate::task_row::Edit;
use crate::{clock, menu, news, prefs};

/// Sons de fin (choix et volume réglables en J2).
const FOCUS_SOUND: &str = "Glass";
const BREAK_SOUND: &str = "Ping";
/// Durée de la cloche dans la capsule, et de « Confirmer » sur le bouton.
const RING_SECONDS: f64 = 4.0;
const CONFIRM_SECONDS: f64 = 3.0;
/// Le panneau ouvert à la fin d'un décompte se referme après ce délai, puis
/// attend tant que la souris est dessus.
const ANNOUNCE_SECONDS: f64 = 10.0;
const HOVER_SECONDS: f64 = 2.0;
/// Un clic sur l'icône qui vient de fermer le panneau ne le rouvre pas.
const REOPEN_GUARD: i64 = 250;

// Codes de touches indépendants de la disposition du clavier.
const KEY_RETURN: u16 = 36;
const KEY_ENTER: u16 = 76;
const KEY_SPACE: u16 = 49;
const KEY_DELETE: u16 = 51;
const KEY_ESCAPE: u16 = 53;
const KEY_LEFT: u16 = 123;
const KEY_RIGHT: u16 = 124;

thread_local! {
    static APP: OnceCell<Rc<App>> = const { OnceCell::new() };
}

/// Exécute `f` avec l'app, si elle est installée sur ce thread.
pub fn with(f: impl FnOnce(&App)) {
    if let Some(app) = APP.try_with(|cell| cell.get().cloned()).ok().flatten() {
        f(&app);
    }
}

/// L'app est installée (fin du lancement passée).
pub fn is_ready() -> bool {
    APP.try_with(|cell| cell.get().is_some()).unwrap_or(false)
}

pub struct App {
    mtm: MainThreadMarker,
    timer: RefCell<Timer>,
    data: RefCell<Data>,
    icon: MenuBarIcon,
    look: RefCell<Option<(Look, String)>>,
    panel: Panel,
    /// Prochain tic, aligné sur le changement du texte affiché.
    tick: RefCell<Option<system::Timer>>,
    /// Cloche dans la capsule, le temps de la sonnerie.
    ringing: RefCell<Option<system::Timer>>,
    /// Le bouton « Annuler » attend son second clic.
    confirming: RefCell<Option<system::Timer>>,
    /// Fermeture prévue du panneau ouvert à la fin d'un décompte.
    leaving: RefCell<Option<system::Timer>>,
    /// Durée en cours de saisie dans le panneau.
    typed: RefCell<String>,
    /// Dernier état publié pour OFA.
    published: RefCell<Option<Option<String>>>,
    last_save: Cell<i64>,
    panel_closed_at: Cell<i64>,
    settings_window: RefCell<Option<SettingsUi>>,
    settings_target: Retained<SettingsTarget>,
    observers: RefCell<Vec<Observer>>,
}

fn icon_clicked(click: Click) {
    with(|a| match click {
        Click::Primary => a.toggle_panel(),
        Click::Secondary => a.show_icon_menu(),
    });
}

fn panel_closed() {
    with(|a| {
        a.end_edit(true);
        a.panel_closed_at.set(system::continuous_millis());
        a.typed.borrow_mut().clear();
        *a.confirming.borrow_mut() = None;
        // Une durée choisie mais pas lancée est oubliée : chaque ouverture repart
        // de la durée du rythme, et la capsule annonce la même. Sans effet hors de
        // l'état Prêt.
        let config = prefs::config();
        let reset = Event::SetNext(config.durations.focus);
        a.timer.borrow_mut().apply(reset, clock::now(), &config);
        a.refresh_icon();
        // Panneau fermé, un tic par minute peut suffire.
        a.schedule();
    });
}

fn key_pressed(event: &NSEvent) -> bool {
    let mut handled = false;
    with(|a| handled = a.key(event));
    handled
}

impl App {
    /// Crée l'app, reprend l'état enregistré et l'installe pour ce thread.
    pub fn install(mtm: MainThreadMarker) {
        appearance::apply(mtm, appearance::effective());
        let now = clock::now();
        let config = prefs::config();
        let data = Data::open(now.wall.unix);
        let existing_user = data.saved().is_some();
        let timer = match data.saved() {
            Some(saved) => Timer::restore(saved, data.last_id(), &config),
            None => Timer::default(),
        };
        let icon = MenuBarIcon::new(mtm, "timer", FULL_NAME);
        icon.set_autosave_name("nlf.timer");
        icon.set_click(icon_clicked);
        icon.set_visible(toolbox::icon_visible(BUNDLE_ID).unwrap_or(true));
        let app = Rc::new(Self {
            mtm,
            timer: RefCell::new(timer),
            data: RefCell::new(data),
            icon,
            look: RefCell::default(),
            panel: Panel::new(mtm, key_pressed, panel_closed),
            tick: RefCell::default(),
            ringing: RefCell::default(),
            confirming: RefCell::default(),
            leaving: RefCell::default(),
            typed: RefCell::default(),
            published: RefCell::default(),
            last_save: Cell::new(now.mono),
            panel_closed_at: Cell::new(i64::MIN / 2),
            settings_window: RefCell::default(),
            settings_target: SettingsTarget::new(mtm),
            observers: RefCell::default(),
        });
        APP.with(|cell| {
            let _ = cell.set(app.clone());
        });
        let center = system::workspace_center();
        // SAFETY: constantes AppKit fournies par le système.
        let (sleep, wake) = unsafe {
            (
                NSWorkspaceWillSleepNotification,
                NSWorkspaceDidWakeNotification,
            )
        };
        app.observers.borrow_mut().extend([
            toolbox::observe(|| with(App::toolbox_changed)),
            system::observe(&center, sleep, None, || with(|a| a.send(Event::Sleep))),
            system::observe(&center, wake, None, || with(|a| a.send(Event::Tick))),
        ]);
        app.refresh();
        // Déjà servi sur ce Mac : c'est une mise à jour, pas une installation.
        whats_new::show_after_update(mtm, news::NOTES, existing_user);
    }

    // --- Minuteur ---------------------------------------------------------------------

    /// Envoie un événement au minuteur, enregistre, sonne et réaffiche.
    pub fn send(&self, event: Event) {
        let now = clock::now();
        let config = prefs::config();
        let outcome = self.timer.borrow_mut().apply(event, now, &config);
        // Sinon chaque tic effacerait la cloche ou la confirmation.
        if outcome.changed && event != Event::Tick {
            *self.ringing.borrow_mut() = None;
            *self.confirming.borrow_mut() = None;
        }
        if outcome.changed || now.mono - self.last_save.get() >= MINUTE {
            let saved = self.timer.borrow().saved(now.mono);
            self.data.borrow_mut().commit(&outcome.sessions, &saved);
            self.last_save.set(now.mono);
        }
        if let Some(chime) = outcome.chime {
            self.ring(chime);
        }
        self.refresh();
        if outcome.chime.is_some() && prefs::panel_at_end() {
            self.announce();
        }
        if outcome.chime == Some(Chime::FocusEnded) {
            self.panel.ripen();
        }
    }

    /// Montre le panneau quelques secondes, sans prendre le clavier : la saisie en
    /// cours dans l'app de travail ne doit rien déclencher ici.
    fn announce(&self) {
        if !self.panel.is_open() {
            self.show_panel(true);
        }
        if !self.panel.has_keyboard() {
            self.leave_after(ANNOUNCE_SECONDS);
        }
    }

    /// Image suivante de l'animation du décor.
    pub fn animate(&self) {
        self.panel.animate();
    }

    fn leave_after(&self, seconds: f64) {
        *self.leaving.borrow_mut() = Some(system::after(seconds, || with(App::leave)));
    }

    fn leave(&self) {
        // Un clic dedans lui a donné le clavier : il se ferme alors comme d'habitude.
        if !self.panel.is_open() || self.panel.has_keyboard() {
            return;
        }
        if self.panel.is_under_mouse() {
            self.leave_after(HOVER_SECONDS);
        } else {
            self.panel.close();
        }
    }

    fn ring(&self, chime: Chime) {
        let name = match chime {
            Chime::FocusEnded => FOCUS_SOUND,
            Chime::BreakEnded => BREAK_SOUND,
        };
        if !sounds::play(name) {
            NSBeep();
        }
        *self.confirming.borrow_mut() = None;
        *self.ringing.borrow_mut() = Some(system::after(RING_SECONDS, || {
            with(|a| {
                *a.ringing.borrow_mut() = None;
                a.refresh();
            });
        }));
    }

    /// Fermeture normale : le temps exact est gardé.
    pub fn quitting(&self) {
        let saved = self.timer.borrow().saved(clock::mono());
        self.data.borrow_mut().commit(&[], &saved);
        toolbox::set_status(BUNDLE_ID, None);
    }

    /// Programme le prochain tic au prochain changement visible ; aucun quand rien
    /// ne tourne. Il ne tombe jamais après l'échéance.
    fn schedule(&self) {
        let timer = self.timer.borrow();
        let next = timer.is_running().then(|| {
            let seconds = prefs::seconds() || self.panel.is_open();
            let remaining = timer.remaining(clock::mono());
            let delay = format::until_next_change(remaining, seconds).min(remaining.max(1));
            // Une milliseconde de marge : le texte a vraiment changé au réveil.
            let delay = (delay + 1) as f64 / (1000 * clock::speed()) as f64;
            system::after(delay.max(0.02), || with(|a| a.send(Event::Tick)))
        });
        drop(timer);
        *self.tick.borrow_mut() = next;
    }

    // --- Affichage --------------------------------------------------------------------

    pub fn refresh(&self) {
        self.refresh_icon();
        if self.panel.is_open() {
            self.panel.show(self.content());
        }
        // Une fois par minute au plus : chaque mise à jour prévient toutes les apps.
        let status = format::published(&self.timer.borrow(), clock::mono());
        // Et seulement quand notre état change : en répondant aux écritures d'une autre
        // instance de NLF, les deux se réveilleraient sans fin.
        if self.published.borrow().as_ref() != Some(&status) {
            toolbox::set_status(BUNDLE_ID, status.as_deref());
            *self.published.borrow_mut() = Some(status);
        }
        self.schedule();
    }

    fn refresh_icon(&self) {
        let timer = self.timer.borrow();
        let config = prefs::config();
        let mono = clock::mono();
        let ready = format::minutes(timer.next_focus(&config));
        let left = format::bar(timer.remaining(mono), prefs::seconds());
        let (text, symbol, filled) = match (timer.phase(), timer.is_running()) {
            _ if self.ringing.borrow().is_some() => (None, Some("bell.fill"), true),
            (Phase::Ready, _) => (Some(ready.clone()), None, false),
            (Phase::Finished, _) => (None, Some("checkmark"), false),
            (_, false) => (Some(left), Some("pause.fill"), false),
            (Phase::Focus, true) => (Some(left), None, true),
            (Phase::Break(_), true) => (Some(left), Some("cup.and.saucer.fill"), false),
        };
        let mut reserve = vec!["00:00".to_owned(), ready];
        reserve.extend(text.as_ref().filter(|t| t.chars().count() > 5).cloned());
        let look = Look {
            text,
            symbol,
            filled,
            reserve,
        };
        let spoken = match format::published(&timer, mono) {
            Some(status) => format!("{FULL_NAME} : {status}"),
            None => format!("{FULL_NAME} : prêt"),
        };
        let wanted = (look, spoken);
        if self.look.borrow().as_ref() != Some(&wanted) {
            self.icon.set_image(&icon::image(&wanted.0), &wanted.1);
            *self.look.borrow_mut() = Some(wanted);
        }
    }

    fn content(&self) -> Content {
        let timer = self.timer.borrow();
        let config = prefs::config();
        let now = clock::now();
        let today = now.wall.day(config.day_start);
        let typed = self.typed.borrow();
        let data = self.data.borrow();
        let oranges = data.oranges_on(today);
        let phase = timer.phase();
        let running = timer.is_running();
        let state = match (phase, running) {
            (Phase::Ready, _) if !typed.is_empty() => "Durée du prochain focus",
            (Phase::Ready, _) => "Prêt",
            (Phase::Focus, true) => "Focus",
            (Phase::Focus, false) => "Focus en pause",
            (Phase::Finished, _) => "Focus terminé",
            (Phase::Break(nlf_core::BreakKind::Short), true) => "Pause",
            (Phase::Break(nlf_core::BreakKind::Long), true) => "Longue pause",
            (Phase::Break(_), false) => "Pause suspendue",
        };
        let shown = match phase {
            Phase::Ready => timer.next_focus(&config),
            _ => timer.remaining(now.mono),
        };
        let time = if typed.is_empty() {
            format::countdown(shown)
        } else {
            format!("{typed}\u{a0}min")
        };
        let cycle = config.cycle.map_or_else(String::new, |n| {
            format!("{} sur {n}", timer.cycle_done(today).min(n))
        });
        let extend = timer
            .can_extend()
            .then(|| (Secondary::Extend, format!("+{}\u{a0}min", prefs::extend())));
        let secondary = match phase {
            Phase::Ready => [None, None],
            Phase::Focus => {
                let title = if self.confirming.borrow().is_some() {
                    "Confirmer"
                } else {
                    "Annuler"
                };
                [extend, Some((Secondary::Cancel, title.to_owned()))]
            }
            Phase::Finished | Phase::Break(_) => {
                [Some((Secondary::Skip, "Passer".to_owned())), extend]
            }
        };
        let growing = timer
            .growing(now.mono)
            .map(|(ripe, target)| (ripe, Size::of(target)));
        let juice = (phase == Phase::Break(nlf_core::BreakKind::Long))
            .then(|| (timer.progress(now.mono) * 1000.0) as i64);
        Content {
            scene: Scene::new(&oranges, growing, juice),
            decor: prefs::decor(),
            task: data.task().cloned(),
            state,
            cycle,
            time,
            spoken: format::spoken(shown),
            progress: timer.progress(now.mono),
            ruler: (phase == Phase::Ready).then(|| {
                let chosen = typed.parse().unwrap_or(shown / MINUTE);
                (chosen, config.durations.focus)
            }),
            detail: format::today(oranges.len() as u32),
            main: menu::main_action(&timer),
            secondary,
            notice: data.notice().map(str::to_owned),
        }
    }

    // --- Panneau ----------------------------------------------------------------------

    fn toggle_panel(&self) {
        if self.panel.is_open() {
            self.panel.close();
        } else if system::continuous_millis() - self.panel_closed_at.get() > REOPEN_GUARD {
            self.open_panel();
        }
    }

    pub fn open_panel(&self) {
        if !self.panel.is_open() {
            self.show_panel(false);
        } else if !self.panel.has_keyboard() {
            self.panel.take_keyboard();
        }
    }

    fn show_panel(&self, quiet: bool) {
        self.panel.forget();
        self.panel.show(self.content());
        self.panel.open(self.icon.screen_frame(), quiet);
        self.data.borrow_mut().clear_notice();
        // Le panneau affiche les secondes : les tics se resserrent.
        self.schedule();
    }

    /// Bouton principal, ou Espace.
    pub fn main_action(&self) {
        self.end_edit(true);
        self.commit_typed();
        self.send(Event::Toggle);
    }

    pub fn secondary_action(&self, index: usize) {
        match self.panel.secondary_at(index) {
            Some(Secondary::Extend) => self.send(Event::Extend),
            Some(Secondary::Skip) => self.send(Event::Skip),
            Some(Secondary::Cancel) => self.cancel(),
            None => {}
        }
    }

    /// Choisit la durée du prochain focus. Pendant un geste (`done` faux), seul le
    /// panneau suit : redessiner la capsule à chaque minute saccaderait la réglette.
    pub fn choose(&self, minutes: i64, done: bool) {
        self.typed.borrow_mut().clear();
        // Cette durée ne fait pas partie de l'état enregistré : rien à écrire.
        self.timer
            .borrow_mut()
            .apply(Event::SetNext(minutes), clock::now(), &prefs::config());
        if done {
            self.refresh();
        } else {
            self.panel.show(self.content());
        }
    }

    /// Ajoute `delta` minutes à la durée affichée, à l'état Prêt.
    fn nudge(&self, delta: i64) {
        let typed = self.typed.borrow().parse::<i64>().ok();
        let next = self.timer.borrow().next_focus(&prefs::config()) / MINUTE;
        self.choose(typed.unwrap_or(next) + delta, true);
    }

    /// Faut-il un second clic pour perdre cette session ?
    fn needs_confirmation(&self) -> bool {
        let after = prefs::confirm_after();
        after >= 0 && self.timer.borrow().focused(clock::mono()) >= after * MINUTE
    }

    fn cancel(&self) {
        if self.needs_confirmation() && self.confirming.borrow().is_none() {
            *self.confirming.borrow_mut() = Some(system::after(CONFIRM_SECONDS, || {
                with(|a| {
                    *a.confirming.borrow_mut() = None;
                    a.refresh();
                });
            }));
            self.refresh();
        } else {
            self.send(Event::Cancel);
        }
    }

    fn menu(&self, from_panel: bool) -> Retained<objc2_app_kit::NSMenu> {
        menu::build(
            self.mtm,
            &self.timer.borrow(),
            prefs::extend(),
            self.needs_confirmation(),
            from_panel,
        )
    }

    pub fn show_more(&self) {
        let menu = self.menu(true);
        self.panel.pop_up(&menu);
    }

    fn show_icon_menu(&self) {
        self.panel.close();
        let menu = self.menu(false);
        self.icon.pop_up(&menu);
    }

    // --- Tâche ------------------------------------------------------------------------

    /// ⌘T, ou clic sur l'intitulé : le modifier, ou en écrire un premier.
    pub fn edit_task(&self) {
        self.end_edit(true);
        let title = self.data.borrow().task().map(|t| t.title.clone());
        match title {
            Some(title) => self.panel.begin_edit(Edit::Title, &title),
            None => self.panel.begin_edit(Edit::New, ""),
        }
    }

    pub fn new_task(&self) {
        self.end_edit(true);
        self.panel.begin_edit(Edit::New, "");
    }

    pub fn add_step(&self) {
        self.end_edit(true);
        self.panel.begin_edit(Edit::Step, "");
    }

    /// Termine la saisie en cours, s'il y en a une ; `keep` : garde ce qui est écrit.
    /// Rend vrai si une étape vient d'être ajoutée.
    fn end_edit(&self, keep: bool) -> bool {
        let Some((edit, text)) = self.panel.end_edit() else {
            return false;
        };
        let written = nlf_core::task::clean(&text);
        let Some(text) = written.filter(|_| keep) else {
            return false;
        };
        let now = clock::now().wall.unix;
        self.change_task(|store| match edit {
            Edit::New => store.start_task(&text, now),
            Edit::Title => store.rename_task(&text),
            Edit::Step => {
                let mut steps = store.task()?.map(|t| t.steps).unwrap_or_default();
                steps.push(Step {
                    title: text,
                    done: false,
                });
                store.set_steps(&steps)
            }
        });
        edit == Edit::Step
    }

    fn change_task(&self, edit: impl FnOnce(&mut Store) -> nlf_core::store::Result<()>) {
        self.data.borrow_mut().edit_task(edit);
        self.refresh();
    }

    fn change_steps(&self, edit: impl FnOnce(&mut Vec<Step>)) {
        self.change_task(|store| {
            let mut steps = store.task()?.map(|t| t.steps).unwrap_or_default();
            edit(&mut steps);
            store.set_steps(&steps)
        });
    }

    pub fn toggle_step(&self, index: usize) {
        self.change_steps(|steps| {
            if let Some(step) = steps.get_mut(index) {
                step.done = !step.done;
            }
        });
    }

    pub fn remove_step(&self, index: usize) {
        self.change_steps(|steps| {
            if index < steps.len() {
                steps.remove(index);
            }
        });
    }

    pub fn finish_task(&self) {
        let now = clock::now().wall.unix;
        self.change_task(|store| store.finish_task(now));
    }

    pub fn leave_task(&self) {
        self.change_task(Store::leave_task);
    }

    pub fn resume_task(&self, id: i64) {
        let now = clock::now().wall.unix;
        self.change_task(|store| store.resume_task(id, now));
    }

    pub fn show_task_menu(&self) {
        self.end_edit(true);
        let menu = {
            let data = self.data.borrow();
            menu::task(self.mtm, data.task(), &data.recent_tasks())
        };
        self.panel.pop_up_task(&menu);
    }

    /// Une touche pendant la saisie : seules ↩ et ⎋ ont un rôle ici, le reste
    /// s'écrit normalement.
    fn key_while_editing(&self, event: &NSEvent) -> bool {
        if self.panel.is_composing() {
            return false;
        }
        match event.keyCode() {
            KEY_RETURN | KEY_ENTER => {
                // Les étapes s'enchaînent : ↩ en ouvre une autre, ↩ à vide termine.
                let more = self.end_edit(true)
                    && self
                        .data
                        .borrow()
                        .task()
                        .is_some_and(|t| t.steps.len() < MAX_STEPS);
                if more {
                    self.panel.begin_edit(Edit::Step, "");
                }
                true
            }
            KEY_ESCAPE => {
                self.end_edit(false);
                true
            }
            _ => false,
        }
    }

    // --- Clavier ----------------------------------------------------------------------

    /// Retient la durée tapée, s'il y en a une.
    fn commit_typed(&self) {
        let typed = std::mem::take(&mut *self.typed.borrow_mut());
        match typed.parse::<i64>() {
            Ok(minutes) if minutes >= FOCUS_RANGE.0 => self.send(Event::SetNext(minutes)),
            _ => {}
        }
    }

    fn type_digit(&self, digit: char) {
        if self.timer.borrow().phase() != Phase::Ready {
            return;
        }
        let mut typed = self.typed.borrow().clone();
        typed.push(digit);
        // Au-delà de la durée la plus longue, ou un zéro seul : refusé.
        match typed.parse::<i64>() {
            Ok(minutes) if (FOCUS_RANGE.0..=FOCUS_RANGE.1).contains(&minutes) => {
                *self.typed.borrow_mut() = typed;
                self.refresh();
            }
            _ => NSBeep(),
        }
    }

    /// Une touche dans le panneau ; vrai si elle est traitée.
    fn key(&self, event: &NSEvent) -> bool {
        if self.panel.is_writing() {
            return self.key_while_editing(event);
        }
        // Un clic a retiré le clavier au champ : ce qui est écrit est gardé.
        self.end_edit(true);
        let flags = event.modifierFlags();
        let typing = !self.typed.borrow().is_empty();
        let characters = event
            .charactersIgnoringModifiers()
            .map(|c| c.to_string())
            .unwrap_or_default();
        if flags.contains(NSEventModifierFlags::Command) {
            match characters.as_str() {
                "," => {
                    self.panel.close();
                    self.open_settings();
                }
                "+" | "=" => self.send(Event::Extend),
                "t" => self.edit_task(),
                _ if event.keyCode() == KEY_RIGHT => self.send(Event::Skip),
                _ => return false,
            }
            return true;
        }
        if flags.intersects(NSEventModifierFlags::Control | NSEventModifierFlags::Option) {
            return false;
        }
        let ready = self.timer.borrow().phase() == Phase::Ready;
        let step = if flags.contains(NSEventModifierFlags::Shift) {
            5
        } else {
            1
        };
        match event.keyCode() {
            KEY_SPACE if self.panel.button_has_focus() => return false,
            // Touche maintenue : une seule bascule.
            KEY_SPACE if event.isARepeat() => {}
            KEY_SPACE => self.main_action(),
            KEY_RETURN | KEY_ENTER if typing => {
                self.commit_typed();
                self.refresh();
            }
            KEY_DELETE if typing => {
                self.typed.borrow_mut().pop();
                self.refresh();
            }
            KEY_DELETE if ready => self.choose(prefs::config().durations.focus, true),
            KEY_LEFT if ready => self.nudge(-step),
            KEY_RIGHT if ready => self.nudge(step),
            KEY_ESCAPE if typing => {
                self.typed.borrow_mut().clear();
                self.refresh();
            }
            _ => {
                // Chiffres : `characters` tient compte de ⇧ (clavier AZERTY) ; la
                // rangée du haut sans ⇧ est reconnue par la position des touches.
                let digit = characters
                    .chars()
                    .next()
                    .filter(char::is_ascii_digit)
                    .or_else(|| top_row_digit(event.keyCode()));
                match digit {
                    Some(digit) => self.type_digit(digit),
                    None => return false,
                }
            }
        }
        true
    }

    // --- Réglages ---------------------------------------------------------------------

    fn settings_state(&self) -> SettingsState {
        SettingsState {
            login: login_item::status(),
            icon_visible: toolbox::icon_visible(BUNDLE_ID).unwrap_or(true),
        }
    }

    pub fn open_settings(&self) {
        let mut window = self.settings_window.borrow_mut();
        let ui = window.get_or_insert_with(|| {
            settings::build(self.mtm, &self.settings_target, &self.settings_state())
        });
        ui.show(self.mtm);
    }

    pub fn refresh_settings(&self) {
        if let Some(ui) = self.settings_window.borrow().as_ref() {
            ui.update(self.mtm, &self.settings_target, &self.settings_state());
        }
    }

    /// Réglage d'affichage changé : tout se redessine.
    pub fn redraw(&self) {
        self.panel.forget();
        self.refresh();
    }

    pub fn set_accent(&self, choice: Accent) {
        accent::save(&choice);
        self.panel.forget();
        self.refresh();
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
        self.panel.forget();
        self.refresh();
    }
}

/// Le chiffre d'une touche de la rangée du haut, quelle que soit la disposition
/// (codes `kVK_ANSI_1`… de Carbon).
fn top_row_digit(key_code: u16) -> Option<char> {
    const CODES: [(u16, char); 10] = [
        (18, '1'),
        (19, '2'),
        (20, '3'),
        (21, '4'),
        (23, '5'),
        (22, '6'),
        (26, '7'),
        (28, '8'),
        (25, '9'),
        (29, '0'),
    ];
    CODES
        .iter()
        .find(|(code, _)| *code == key_code)
        .map(|(_, digit)| *digit)
}
