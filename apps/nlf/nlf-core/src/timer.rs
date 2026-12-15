//! La machine à états du minuteur. Elle reçoit un événement et l'heure, et rend ce
//! qu'il faut enregistrer et faire sonner. Le temps restant se calcule depuis une
//! échéance : un tic en retard ne fausse rien.

use crate::clock::{Now, Wall};
use crate::rhythm::{Config, FOCUS_RANGE, MAX_SESSION, MINUTE};

/// Au-delà de ce retard, une fin de décompte est arrivée pendant la veille : on
/// n'enchaîne pas un nouveau focus en l'absence de l'utilisateur.
const LATE: i64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakKind {
    Short,
    Long,
}

/// L'état, sans ses détails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Focus,
    /// Focus terminé, la pause attend d'être lancée.
    Finished,
    Break(BreakKind),
}

/// Une session terminée : une orange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub id: i64,
    pub started: i64,
    pub ended: i64,
    /// Décalage du fuseau à la fin de la session, en secondes.
    pub offset: i32,
    /// Jour local où la session s'est terminée.
    pub day: i64,
    pub planned: i64,
    pub focused: i64,
}

/// La sonnerie à jouer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chime {
    FocusEnded,
    BreakEnded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Rien de demandé : seulement le temps qui passe.
    Tick,
    /// Durée du prochain focus, en minutes (à l'état Prêt).
    SetNext(i64),
    /// Démarrer, ou reprendre ce qui est arrêté.
    Start,
    /// Mettre en pause le focus, ou suspendre la pause.
    Pause,
    /// L'action principale de l'état courant (Espace).
    Toggle,
    Extend,
    Restart,
    Cancel,
    Skip,
    /// Le Mac s'endort.
    Sleep,
}

/// Ce qu'un événement a produit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Sessions à enregistrer, ou à mettre à jour si leur identifiant existe déjà.
    pub sessions: Vec<Session>,
    /// Une seule sonnerie au plus, même si plusieurs échéances sont passées.
    pub chime: Option<Chime>,
    /// L'état a changé (au-delà du temps qui passe) : à enregistrer.
    pub changed: bool,
}

/// Un décompte qui tourne vers une échéance, ou arrêté.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Running { deadline: i64 },
    Stopped { remaining: i64 },
}

impl Run {
    fn remaining(self, mono: i64) -> i64 {
        match self {
            Self::Running { deadline } => (deadline - mono).max(0),
            Self::Stopped { remaining } => remaining,
        }
    }

    fn stop(&mut self, mono: i64) -> bool {
        let Self::Running { .. } = self else {
            return false;
        };
        *self = Self::Stopped {
            remaining: self.remaining(mono),
        };
        true
    }

    fn resume(&mut self, mono: i64) -> bool {
        let Self::Stopped { remaining } = *self else {
            return false;
        };
        *self = Self::Running {
            deadline: mono + remaining,
        };
        true
    }
}

/// La session qui vient de finir, tant qu'on peut encore la prolonger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Done {
    pub id: i64,
    pub started: i64,
    pub planned: i64,
    pub focused: i64,
    pub kind: BreakKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Focus {
    /// Durée prévue au départ.
    planned: i64,
    /// Durée visée, prolongations comprises.
    target: i64,
    started: i64,
    run: Run,
    /// Mûrissement déjà atteint, en millièmes : une prolongation ne rajeunit pas le
    /// fruit.
    ripe: i64,
    /// Session déjà enregistrée que ce focus prolonge.
    reopened: Option<Done>,
}

impl Focus {
    fn ripeness(&self, mono: i64) -> i64 {
        let done = self.target - self.run.remaining(mono);
        // Mûr seulement une fois la session terminée.
        (done * 1000 / self.target.max(1)).clamp(self.ripe, 999)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Focus(Focus),
    Finished(Done),
    Break { total: i64, run: Run, done: Done },
}

/// Ce qui survit à la fermeture de l'app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub cycle: u32,
    pub cycle_day: i64,
    pub next_id: i64,
    pub focus: Option<SavedFocus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedFocus {
    pub planned: i64,
    pub target: i64,
    pub remaining: i64,
    pub started: i64,
    pub ripe: i64,
    pub reopened: Option<Done>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    state: State,
    /// Sessions faites dans le cycle en cours, et jour de ce cycle.
    cycle: u32,
    cycle_day: i64,
    next_id: i64,
    /// Durée tapée pour le prochain focus seulement, en minutes.
    next_focus: Option<i64>,
}

impl Default for Timer {
    fn default() -> Self {
        Self {
            state: State::Ready,
            cycle: 0,
            cycle_day: 0,
            next_id: 1,
            next_focus: None,
        }
    }
}

impl Timer {
    /// Reprend l'état enregistré : un focus interrompu revient en pause ; une pause
    /// ou un focus terminé revient à Prêt. `last_id` : dernière session connue.
    pub fn restore(saved: Saved, last_id: i64, config: &Config) -> Self {
        let mut timer = Self {
            state: State::Ready,
            cycle: saved.cycle,
            cycle_day: saved.cycle_day,
            next_id: saved.next_id.max(last_id + 1),
            next_focus: None,
        };
        match saved.focus {
            Some(f) => {
                timer.state = State::Focus(Focus {
                    planned: f.planned,
                    target: f.target,
                    started: f.started,
                    run: Run::Stopped {
                        remaining: f.remaining.clamp(0, f.target),
                    },
                    ripe: f.ripe.clamp(0, 999),
                    reopened: f.reopened,
                });
            }
            None => timer.become_ready(config),
        }
        timer
    }

    pub fn saved(&self, mono: i64) -> Saved {
        Saved {
            cycle: self.cycle,
            cycle_day: self.cycle_day,
            next_id: self.next_id,
            focus: match self.state {
                State::Focus(f) => Some(SavedFocus {
                    planned: f.planned,
                    target: f.target,
                    remaining: f.run.remaining(mono),
                    started: f.started,
                    ripe: f.ripe,
                    reopened: f.reopened,
                }),
                _ => None,
            },
        }
    }

    // --- Lecture ----------------------------------------------------------------------

    pub fn phase(&self) -> Phase {
        match self.state {
            State::Ready => Phase::Ready,
            State::Focus(_) => Phase::Focus,
            State::Finished(_) => Phase::Finished,
            State::Break { done, .. } => Phase::Break(done.kind),
        }
    }

    fn run(&self) -> Option<Run> {
        match self.state {
            State::Focus(Focus { run, .. }) | State::Break { run, .. } => Some(run),
            State::Ready | State::Finished(_) => None,
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.run(), Some(Run::Running { .. }))
    }

    /// Temps restant, en millisecondes (0 hors décompte).
    pub fn remaining(&self, mono: i64) -> i64 {
        self.run().map_or(0, |run| run.remaining(mono))
    }

    /// Part du décompte déjà faite, de 0 à 1.
    pub fn progress(&self, mono: i64) -> f64 {
        let (total, run) = match self.state {
            State::Focus(f) => (f.target, f.run),
            State::Break { total, run, .. } => (total, run),
            State::Ready => return 0.0,
            State::Finished(_) => return 1.0,
        };
        (1.0 - run.remaining(mono) as f64 / total.max(1) as f64).clamp(0.0, 1.0)
    }

    /// Focus effectué dans la session en cours, en millisecondes.
    pub fn focused(&self, mono: i64) -> i64 {
        match self.state {
            State::Focus(f) => f.target - f.run.remaining(mono),
            _ => 0,
        }
    }

    /// Mûrissement du fruit en cours, en millièmes, et durée visée. `None` hors
    /// focus, ou quand l'orange de cette session est déjà cueillie (prolongation).
    pub fn growing(&self, mono: i64) -> Option<(i64, i64)> {
        match self.state {
            State::Focus(f) if f.reopened.is_none() => Some((f.ripeness(mono), f.target)),
            _ => None,
        }
    }

    /// Durée du prochain focus, en millisecondes.
    pub fn next_focus(&self, config: &Config) -> i64 {
        self.next_focus.unwrap_or(config.durations.focus) * MINUTE
    }

    /// Sessions faites dans le cycle affiché. À l'état Prêt, un cycle d'un jour
    /// passé compte déjà pour zéro.
    pub fn cycle_done(&self, today: i64) -> u32 {
        if self.state == State::Ready && self.cycle_day != today {
            0
        } else {
            self.cycle
        }
    }

    pub fn can_extend(&self) -> bool {
        match self.state {
            State::Ready => false,
            State::Focus(f) => f.target < MAX_SESSION,
            State::Finished(done) | State::Break { done, .. } => done.focused < MAX_SESSION,
        }
    }

    pub fn can_skip(&self) -> bool {
        matches!(self.state, State::Finished(_) | State::Break { .. })
    }

    pub fn can_cancel(&self) -> bool {
        matches!(self.state, State::Focus(_))
    }

    /// Recommencer n'a pas de sens pour une session déjà enregistrée.
    pub fn can_restart(&self) -> bool {
        matches!(self.state, State::Focus(Focus { reopened: None, .. }))
    }

    // --- Événements -------------------------------------------------------------------

    /// Applique le temps écoulé, puis l'événement. Une action arrivée au moment où
    /// l'état changeait seul visait l'ancien état : elle est ignorée.
    pub fn apply(&mut self, event: Event, now: Now, config: &Config) -> Outcome {
        let mut out = Outcome::default();
        self.advance(now, config, &mut out);
        let moved = out.changed;
        if !moved || event == Event::Sleep {
            out.changed |= self.handle(event, now, config);
        }
        out
    }

    fn advance(&mut self, now: Now, config: &Config, out: &mut Outcome) {
        loop {
            match self.state {
                State::Focus(
                    f @ Focus {
                        run: Run::Running { deadline },
                        ..
                    },
                ) if deadline <= now.mono => {
                    let end = now.wall_at(deadline);
                    let done = self.finish(f, end, config, out);
                    out.chime = Some(Chime::FocusEnded);
                    self.state = if config.auto_break {
                        start_break(done, deadline, config)
                    } else {
                        State::Finished(done)
                    };
                }
                State::Break {
                    run: Run::Running { deadline },
                    ..
                } if deadline <= now.mono => {
                    out.chime = Some(Chime::BreakEnded);
                    self.become_ready(config);
                    if config.auto_focus && now.mono - deadline <= LATE {
                        self.begin_focus(now, config);
                    }
                }
                _ => return,
            }
            out.changed = true;
        }
    }

    /// Enregistre la fin d'un focus ; une session rouverte garde son identifiant et
    /// ne compte pas deux fois dans le cycle.
    fn finish(&mut self, f: Focus, end: Wall, config: &Config, out: &mut Outcome) -> Done {
        let (id, kind) = match f.reopened {
            Some(done) => (done.id, done.kind),
            None => {
                let id = self.next_id;
                self.next_id += 1;
                self.cycle += 1;
                let long = config.cycle.is_some_and(|n| self.cycle >= n);
                (
                    id,
                    if long {
                        BreakKind::Long
                    } else {
                        BreakKind::Short
                    },
                )
            }
        };
        out.sessions.push(Session {
            id,
            started: f.started,
            ended: end.unix,
            offset: end.offset,
            day: end.day(config.day_start),
            planned: f.planned,
            focused: f.target,
        });
        Done {
            id,
            started: f.started,
            planned: f.planned,
            focused: f.target,
            kind,
        }
    }

    /// Retour à Prêt ; un cycle complet repart de zéro.
    fn become_ready(&mut self, config: &Config) {
        if config.cycle.is_some_and(|n| self.cycle >= n) {
            self.cycle = 0;
        }
        self.state = State::Ready;
    }

    fn begin_focus(&mut self, now: Now, config: &Config) {
        self.become_ready(config);
        let today = now.wall.day(config.day_start);
        if self.cycle_day != today {
            self.cycle = 0;
            self.cycle_day = today;
        }
        let length = self.next_focus(config);
        self.next_focus = None;
        self.state = State::Focus(Focus {
            planned: length,
            target: length,
            started: now.wall.unix,
            run: Run::Running {
                deadline: now.mono + length,
            },
            ripe: 0,
            reopened: None,
        });
    }

    /// Vrai si l'événement a changé l'état ; une action impossible est ignorée.
    fn handle(&mut self, event: Event, now: Now, config: &Config) -> bool {
        match event {
            Event::Tick => false,
            Event::SetNext(minutes) => {
                if self.state != State::Ready {
                    return false;
                }
                // Revenu à la durée du rythme, il suit de nouveau les Réglages.
                let minutes = minutes.clamp(FOCUS_RANGE.0, FOCUS_RANGE.1);
                self.next_focus = (minutes != config.durations.focus).then_some(minutes);
                true
            }
            Event::Start => match &mut self.state {
                State::Ready => {
                    self.begin_focus(now, config);
                    true
                }
                State::Focus(Focus { run, .. }) | State::Break { run, .. } => run.resume(now.mono),
                State::Finished(done) => {
                    self.state = start_break(*done, now.mono, config);
                    true
                }
            },
            Event::Pause => match &mut self.state {
                State::Focus(Focus { run, .. }) | State::Break { run, .. } => run.stop(now.mono),
                State::Ready | State::Finished(_) => false,
            },
            Event::Toggle => {
                let wanted = if self.is_running() {
                    Event::Pause
                } else {
                    Event::Start
                };
                self.handle(wanted, now, config)
            }
            Event::Extend => self.extend(now, config),
            Event::Restart => match &mut self.state {
                State::Focus(f) if f.reopened.is_none() => {
                    f.target = f.planned;
                    f.ripe = 0;
                    f.started = now.wall.unix;
                    f.run = Run::Running {
                        deadline: now.mono + f.planned,
                    };
                    true
                }
                _ => false,
            },
            Event::Cancel => {
                let can = self.can_cancel();
                if can {
                    self.become_ready(config);
                }
                can
            }
            Event::Skip => {
                let can = self.can_skip();
                if can {
                    self.begin_focus(now, config);
                }
                can
            }
            Event::Sleep => match &mut self.state {
                State::Focus(f) if config.pause_on_sleep => f.run.stop(now.mono),
                _ => false,
            },
        }
    }

    fn extend(&mut self, now: Now, config: &Config) -> bool {
        if !self.can_extend() {
            return false;
        }
        let more = |current: i64| (config.extend * MINUTE).min(MAX_SESSION - current);
        match &mut self.state {
            State::Ready => return false,
            State::Focus(f) => {
                let more = more(f.target);
                f.ripe = f.ripeness(now.mono);
                f.target += more;
                match &mut f.run {
                    Run::Running { deadline } => *deadline += more,
                    Run::Stopped { remaining } => *remaining += more,
                }
            }
            State::Finished(done) | State::Break { done, .. } => {
                // Le temps de pause déjà pris n'est pas du focus.
                let done = *done;
                let more = more(done.focused);
                self.state = State::Focus(Focus {
                    planned: done.planned,
                    target: done.focused + more,
                    started: done.started,
                    run: Run::Running {
                        deadline: now.mono + more,
                    },
                    ripe: 999,
                    reopened: Some(done),
                });
            }
        }
        true
    }
}

/// La pause qui suit une session, allongée en proportion si elle a été prolongée.
fn start_break(done: Done, from: i64, config: &Config) -> State {
    let total = break_length(done, config);
    State::Break {
        total,
        run: Run::Running {
            deadline: from + total,
        },
        done,
    }
}

fn break_length(done: Done, config: &Config) -> i64 {
    let base = match done.kind {
        BreakKind::Short => config.durations.short_break,
        BreakKind::Long => config.durations.long_break,
    };
    if !config.scale_break || done.focused <= done.planned {
        return base * MINUTE;
    }
    let minutes = (base * done.focused + done.planned / 2) / done.planned.max(1);
    minutes.max(1) * MINUTE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 15 décembre 2026, 9 h UTC.
    const MORNING: i64 = 1_797_325_200;

    /// Un minuteur et son horloge, avancée à la main.
    struct Bench {
        timer: Timer,
        config: Config,
        now: Now,
    }

    impl Bench {
        fn new() -> Self {
            Self::with(Config::default())
        }

        fn with(config: Config) -> Self {
            Self {
                timer: Timer::default(),
                config,
                now: Now {
                    mono: 0,
                    wall: Wall {
                        unix: MORNING,
                        offset: 0,
                    },
                },
            }
        }

        fn wait(&mut self, ms: i64) {
            let before = self.now.mono.div_euclid(1000);
            self.now.mono += ms;
            self.now.wall.unix += self.now.mono.div_euclid(1000) - before;
        }

        fn send(&mut self, event: Event) -> Outcome {
            self.timer.apply(event, self.now, &self.config)
        }

        fn after(&mut self, ms: i64, event: Event) -> Outcome {
            self.wait(ms);
            self.send(event)
        }

        fn left(&self) -> i64 {
            self.timer.remaining(self.now.mono)
        }

        /// Une session complète, pause comprise.
        fn full_session(&mut self) -> Phase {
            self.send(Event::Start);
            self.after(25 * MINUTE, Event::Tick);
            let phase = self.timer.phase();
            let left = self.left();
            self.after(left, Event::Tick);
            phase
        }
    }

    #[test]
    fn focus_then_break_then_ready() {
        let mut b = Bench::new();
        assert!(b.send(Event::Start).changed);
        assert_eq!(b.timer.phase(), Phase::Focus);
        assert_eq!(b.left(), 25 * MINUTE);
        assert_eq!(b.after(25 * MINUTE - 1, Event::Tick), Outcome::default());
        let end = b.after(1, Event::Tick);
        assert_eq!(end.chime, Some(Chime::FocusEnded));
        assert_eq!(end.sessions.len(), 1);
        assert_eq!(end.sessions[0].focused, 25 * MINUTE);
        assert_eq!(end.sessions[0].ended - end.sessions[0].started, 25 * 60);
        assert_eq!(b.timer.phase(), Phase::Break(BreakKind::Short));
        assert_eq!(b.left(), 5 * MINUTE);
        let end = b.after(5 * MINUTE, Event::Tick);
        assert_eq!(end.chime, Some(Chime::BreakEnded));
        assert!(end.sessions.is_empty());
        assert_eq!(b.timer.phase(), Phase::Ready);
    }

    #[test]
    fn pausing_keeps_the_remaining_time() {
        let mut b = Bench::new();
        b.send(Event::Toggle);
        b.after(10 * MINUTE, Event::Toggle);
        assert!(!b.timer.is_running());
        b.wait(60 * MINUTE);
        assert_eq!(b.send(Event::Tick), Outcome::default());
        assert_eq!(b.left(), 15 * MINUTE);
        b.send(Event::Toggle);
        assert!(b.after(15 * MINUTE, Event::Tick).sessions.len() == 1);
    }

    #[test]
    fn impossible_actions_are_ignored() {
        let mut b = Bench::new();
        for event in [
            Event::Pause,
            Event::Extend,
            Event::Restart,
            Event::Cancel,
            Event::Skip,
            Event::Sleep,
        ] {
            assert_eq!(b.send(event), Outcome::default(), "{event:?}");
        }
        b.send(Event::Start);
        for event in [Event::Start, Event::Skip, Event::SetNext(10)] {
            assert_eq!(b.send(event), Outcome::default(), "{event:?}");
        }
        b.after(25 * MINUTE, Event::Tick);
        for event in [Event::Cancel, Event::Restart, Event::SetNext(10)] {
            assert_eq!(b.send(event), Outcome::default(), "{event:?}");
        }
    }

    #[test]
    fn an_action_racing_the_end_does_not_hit_the_next_state() {
        let mut b = Bench::new();
        b.send(Event::Start);
        // Le clic sur « Pause » arrive juste après la fin, avant tout tic.
        let out = b.after(25 * MINUTE + 50, Event::Toggle);
        assert_eq!(out.sessions.len(), 1);
        assert!(b.timer.is_running(), "la pause n'est pas suspendue");
    }

    #[test]
    fn long_break_after_four_sessions_then_a_new_cycle() {
        let mut b = Bench::new();
        let phases: Vec<Phase> = (0..5).map(|_| b.full_session()).collect();
        let short = Phase::Break(BreakKind::Short);
        assert_eq!(
            phases,
            [short, short, short, Phase::Break(BreakKind::Long), short]
        );
        assert_eq!(b.timer.cycle, 1);
    }

    #[test]
    fn skipping_the_long_break_restarts_the_cycle() {
        let mut b = Bench::new();
        for _ in 0..3 {
            b.full_session();
        }
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        assert_eq!(b.timer.phase(), Phase::Break(BreakKind::Long));
        assert_eq!(b.timer.cycle, 4);
        b.send(Event::Skip);
        assert_eq!(b.timer.phase(), Phase::Focus);
        assert_eq!(b.timer.cycle, 0);
    }

    #[test]
    fn never_a_long_break_when_disabled() {
        let mut b = Bench::with(Config {
            cycle: None,
            ..Config::default()
        });
        for _ in 0..9 {
            assert_eq!(b.full_session(), Phase::Break(BreakKind::Short));
        }
    }

    #[test]
    fn extending_grows_the_break_in_proportion() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.after(20 * MINUTE, Event::Extend);
        assert_eq!(b.left(), 10 * MINUTE);
        let out = b.after(10 * MINUTE, Event::Tick);
        assert_eq!(out.sessions[0].planned, 25 * MINUTE);
        assert_eq!(out.sessions[0].focused, 30 * MINUTE);
        assert_eq!(b.left(), 6 * MINUTE);
    }

    #[test]
    fn extending_while_paused_stays_paused() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.after(20 * MINUTE, Event::Pause);
        assert!(b.send(Event::Extend).changed);
        assert!(!b.timer.is_running());
        assert_eq!(b.left(), 10 * MINUTE);
    }

    #[test]
    fn reopening_during_the_break_updates_the_same_orange() {
        let mut b = Bench::new();
        b.send(Event::Start);
        let first = b.after(25 * MINUTE, Event::Tick).sessions[0];
        b.after(2 * MINUTE, Event::Extend);
        assert_eq!(b.timer.phase(), Phase::Focus);
        assert_eq!(b.left(), 5 * MINUTE);
        assert!(!b.timer.can_restart());
        let again = b.after(5 * MINUTE, Event::Tick).sessions[0];
        assert_eq!(again.id, first.id);
        // Les 2 minutes de pause prises entre-temps ne sont pas du focus.
        assert_eq!(again.focused, 30 * MINUTE);
        assert_eq!(again.ended - first.ended, 7 * 60);
        assert_eq!(b.timer.cycle, 1, "la session ne compte qu'une fois");
        assert_eq!(b.left(), 6 * MINUTE, "une pause entière repart");
    }

    #[test]
    fn reopening_from_a_suspended_break() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        b.after(MINUTE, Event::Pause);
        assert!(b.send(Event::Extend).changed);
        assert!(b.timer.is_running());
        assert_eq!(b.timer.phase(), Phase::Focus);
    }

    #[test]
    fn reopening_the_fourth_session_keeps_its_long_break() {
        let mut b = Bench::new();
        for _ in 0..3 {
            b.full_session();
        }
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        b.send(Event::Extend);
        b.after(5 * MINUTE, Event::Tick);
        assert_eq!(b.timer.phase(), Phase::Break(BreakKind::Long));
        assert_eq!(b.left(), 18 * MINUTE);
    }

    #[test]
    fn cancelling_a_reopened_session_keeps_the_orange() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        b.send(Event::Extend);
        let out = b.after(MINUTE, Event::Cancel);
        assert!(out.sessions.is_empty() && out.changed);
        assert_eq!(b.timer.phase(), Phase::Ready);
        assert_eq!(b.timer.cycle, 1);
    }

    #[test]
    fn extension_stops_at_the_longest_session() {
        let mut b = Bench::new();
        b.send(Event::Start);
        while b.send(Event::Extend).changed {}
        assert_eq!(b.left(), MAX_SESSION);
        b.after(MAX_SESSION, Event::Tick);
        assert!(!b.timer.can_extend());
    }

    #[test]
    fn cancelled_and_restarted_sessions_give_nothing() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.after(20 * MINUTE, Event::Extend);
        let out = b.send(Event::Restart);
        assert!(out.sessions.is_empty());
        assert_eq!(b.left(), 25 * MINUTE, "la prolongation est oubliée");
        let out = b.after(24 * MINUTE, Event::Cancel);
        assert!(out.sessions.is_empty());
        assert_eq!((b.timer.phase(), b.timer.cycle), (Phase::Ready, 0));
        assert_eq!(b.after(60 * MINUTE, Event::Tick), Outcome::default());
    }

    #[test]
    fn typed_duration_only_serves_once() {
        let mut b = Bench::new();
        b.send(Event::SetNext(40));
        b.send(Event::Start);
        assert_eq!(b.left(), 40 * MINUTE);
        b.after(40 * MINUTE, Event::Tick);
        assert_eq!(
            b.left(),
            5 * MINUTE,
            "la durée tapée n'est pas une prolongation"
        );
        b.send(Event::Skip);
        assert_eq!(b.left(), 25 * MINUTE);
        let mut b = Bench::new();
        b.send(Event::SetNext(999));
        assert_eq!(b.timer.next_focus(&b.config), 120 * MINUTE);
    }

    #[test]
    fn extending_never_makes_the_fruit_younger() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.wait(20 * MINUTE);
        let ripe = |b: &Bench| b.timer.growing(b.now.mono).map(|g| g.0);
        assert_eq!(ripe(&b), Some(800));
        b.send(Event::Extend);
        assert_eq!(
            ripe(&b),
            Some(800),
            "20 min sur 30, mais le stade est gardé"
        );
        b.wait(3 * MINUTE);
        assert_eq!(ripe(&b), Some(800));
        // Le stade survit à la fermeture de l'app.
        let kept = Timer::restore(b.timer.saved(b.now.mono), 0, &b.config);
        assert_eq!(kept.growing(0).map(|g| g.0), Some(800));
        b.wait(4 * MINUTE);
        assert_eq!(ripe(&b), Some(900));
        b.send(Event::Restart);
        assert_eq!(ripe(&b), Some(0));
    }

    #[test]
    fn only_a_running_session_grows_a_fruit() {
        let mut b = Bench::new();
        assert_eq!(b.timer.growing(0), None);
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        assert_eq!(b.timer.growing(b.now.mono), None);
        b.send(Event::Extend);
        assert_eq!(b.timer.phase(), Phase::Focus);
        assert_eq!(b.timer.growing(b.now.mono), None, "orange déjà cueillie");
    }

    #[test]
    fn back_on_the_default_the_next_focus_follows_the_settings() {
        let mut b = Bench::new();
        b.send(Event::SetNext(40));
        b.send(Event::SetNext(25));
        b.config.durations.focus = 50;
        assert_eq!(b.timer.next_focus(&b.config), 50 * MINUTE);
    }

    #[test]
    fn without_automatic_break_the_end_waits() {
        let mut b = Bench::with(Config {
            auto_break: false,
            ..Config::default()
        });
        b.send(Event::Start);
        let out = b.after(25 * MINUTE, Event::Tick);
        assert_eq!(out.sessions.len(), 1);
        assert_eq!(b.timer.phase(), Phase::Finished);
        assert_eq!(b.after(600 * MINUTE, Event::Tick), Outcome::default());
        b.send(Event::Toggle);
        assert_eq!(b.timer.phase(), Phase::Break(BreakKind::Short));
        assert_eq!(b.left(), 5 * MINUTE);
    }

    #[test]
    fn automatic_focus_chains_only_when_on_time() {
        let config = Config {
            auto_focus: true,
            ..Config::default()
        };
        let mut b = Bench::with(config);
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        b.after(5 * MINUTE, Event::Tick);
        assert_eq!(b.timer.phase(), Phase::Focus);
        // Réveil longtemps après : une orange, une sonnerie, et on attend.
        let out = b.after(300 * MINUTE, Event::Tick);
        assert_eq!(out.sessions.len(), 1);
        assert_eq!(out.chime, Some(Chime::BreakEnded));
        assert_eq!(b.timer.phase(), Phase::Ready);
    }

    #[test]
    fn sleeping_through_the_end_dates_the_real_end() {
        let mut b = Bench::new();
        b.send(Event::Start);
        // Réveil 2 minutes après la fin : la pause a commencé à l'heure.
        let out = b.after(27 * MINUTE, Event::Tick);
        assert_eq!(out.sessions[0].ended, MORNING + 25 * 60);
        assert_eq!(out.chime, Some(Chime::FocusEnded));
        assert_eq!(b.left(), 3 * MINUTE);
    }

    #[test]
    fn sleep_can_pause_the_focus() {
        let mut b = Bench::with(Config {
            pause_on_sleep: true,
            ..Config::default()
        });
        b.send(Event::Start);
        assert!(b.after(5 * MINUTE, Event::Sleep).changed);
        b.after(600 * MINUTE, Event::Tick);
        assert_eq!(b.left(), 20 * MINUTE);
        // Par défaut, le temps continue.
        let mut b = Bench::new();
        b.send(Event::Start);
        assert!(!b.after(5 * MINUTE, Event::Sleep).changed);
        assert!(b.timer.is_running());
    }

    #[test]
    fn changing_the_clock_or_time_zone_does_not_move_the_countdown() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.now.wall.unix += 7200;
        b.now.wall.offset = -18_000;
        b.after(10 * MINUTE, Event::Tick);
        assert_eq!(b.left(), 15 * MINUTE);
    }

    #[test]
    fn a_session_belongs_to_the_day_it_ends() {
        let mut b = Bench::new();
        b.now.wall.unix = MORNING + (14 * 60 + 50) * 60; // 23 h 50
        let before = b.now.wall.day(0);
        b.send(Event::Start);
        let out = b.after(25 * MINUTE, Event::Tick);
        assert_eq!(out.sessions[0].day, before + 1);
    }

    #[test]
    fn a_new_day_restarts_the_cycle() {
        let mut b = Bench::new();
        b.full_session();
        b.full_session();
        assert_eq!(b.timer.cycle, 2);
        b.wait(24 * 60 * MINUTE);
        assert_eq!(b.timer.cycle_done(b.now.wall.day(0)), 0);
        b.send(Event::Start);
        assert_eq!(b.timer.cycle, 0);
    }

    #[test]
    fn a_killed_app_comes_back_paused() {
        let mut b = Bench::new();
        b.full_session();
        b.send(Event::Start);
        b.wait(10 * MINUTE);
        let saved = b.timer.saved(b.now.mono);
        // Redémarrage du Mac : l'horloge continue repart d'ailleurs.
        b.now.mono = 42;
        b.timer = Timer::restore(saved, 1, &b.config);
        assert_eq!(b.timer.phase(), Phase::Focus);
        assert!(!b.timer.is_running());
        assert_eq!(b.after(600 * MINUTE, Event::Tick), Outcome::default());
        assert_eq!(b.left(), 15 * MINUTE);
        b.send(Event::Toggle);
        let out = b.after(15 * MINUTE, Event::Tick);
        assert_eq!(out.sessions[0].id, 2);
        assert_eq!(b.timer.cycle, 2);
    }

    #[test]
    fn a_killed_break_comes_back_ready() {
        let mut b = Bench::new();
        for _ in 0..3 {
            b.full_session();
        }
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        let timer = Timer::restore(b.timer.saved(b.now.mono), 4, &b.config);
        assert_eq!(timer.phase(), Phase::Ready);
        assert_eq!(timer.cycle, 0, "le cycle était complet");
    }

    #[test]
    fn a_reopened_session_survives_a_restart() {
        let mut b = Bench::new();
        b.send(Event::Start);
        b.after(25 * MINUTE, Event::Tick);
        b.send(Event::Extend);
        b.wait(MINUTE);
        b.timer = Timer::restore(b.timer.saved(b.now.mono), 1, &b.config);
        b.send(Event::Toggle);
        let out = b.after(4 * MINUTE, Event::Tick);
        assert_eq!(out.sessions[0].id, 1);
        assert_eq!(out.sessions[0].focused, 30 * MINUTE);
        assert_eq!(b.timer.cycle, 1);
    }

    #[test]
    fn identifiers_never_collide_with_stored_sessions() {
        let saved = Timer::default().saved(0);
        let timer = Timer::restore(saved, 12, &Config::default());
        assert_eq!(timer.next_id, 13);
    }
}
