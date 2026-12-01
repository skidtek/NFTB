//! Planificateur : quand alerter, et pour quelles réunions.
//!
//! Une alerte par occurrence, `lead` secondes avant le début. Une réunion
//! commencée depuis moins de [`LATE_GRACE`] alerte encore (réveil du Mac,
//! redémarrage de l'app) ; au-delà, elle est considérée comme manquée.

use std::collections::{HashMap, HashSet};

use crate::agenda::Agenda;
use crate::meeting::{Meeting, Timestamp};

/// Délai après le début pendant lequel une alerte non montrée reste due.
pub const LATE_GRACE: Timestamp = 5 * 60;

/// Délais d'alerte proposés, en minutes (spec : 0, 1, 2, 5, 10).
pub const LEAD_CHOICES: [i64; 5] = [0, 1, 2, 5, 10];

#[derive(Debug, Clone, Default)]
pub struct Scheduler {
    lead: Timestamp,
    /// Occurrences déjà montrées ou ignorées.
    handled: HashSet<String>,
    /// Occurrences reportées, avec l'heure du rappel.
    snoozed: HashMap<String, Timestamp>,
}

/// Choix de report proposés dans l'alerte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Snooze {
    OneMinute,
    FiveMinutes,
    /// À l'heure du début de la réunion.
    AtStart,
}

impl Snooze {
    /// Heure du rappel, ou `None` si ce choix n'a plus de sens (début déjà passé).
    pub fn until(self, meeting: &Meeting, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::OneMinute => Some(now + 60),
            Self::FiveMinutes => Some(now + 5 * 60),
            Self::AtStart => (meeting.start > now).then_some(meeting.start),
        }
    }
}

impl Scheduler {
    /// `lead_minutes` : délai d'alerte avant le début.
    pub fn new(lead_minutes: i64) -> Self {
        Self {
            lead: lead_minutes.max(0) * 60,
            handled: HashSet::new(),
            snoozed: HashMap::new(),
        }
    }

    pub fn set_lead_minutes(&mut self, lead_minutes: i64) {
        self.lead = lead_minutes.max(0) * 60;
    }

    /// Heure d'alerte d'une réunion.
    pub fn alert_at(&self, meeting: &Meeting) -> Timestamp {
        let lead = meeting.lead_minutes.map_or(self.lead, |m| m.max(0) * 60);
        meeting.start - lead
    }

    /// Pour chaque réunion encore à alerter : (réunion, heure d'alerte, limite).
    /// Après la limite, l'alerte est considérée comme manquée.
    fn pending<'a>(
        &'a self,
        agenda: &'a Agenda,
    ) -> impl Iterator<Item = (&'a Meeting, Timestamp, Timestamp)> + 'a {
        agenda
            .meetings()
            .iter()
            .filter_map(|m| match self.snoozed.get(&m.id) {
                // Un report explicite reste valable jusqu'à la fin de la réunion.
                Some(&until) => Some((m, until, m.end.max(until + LATE_GRACE))),
                None if self.handled.contains(&m.id) => None,
                None => Some((m, self.alert_at(m), m.start + LATE_GRACE)),
            })
    }

    /// Réunions à alerter maintenant, dans l'ordre de début.
    pub fn due<'a>(&'a self, agenda: &'a Agenda, now: Timestamp) -> Vec<&'a Meeting> {
        self.pending(agenda)
            .filter(|&(_, at, limit)| at <= now && now < limit)
            .map(|(m, _, _)| m)
            .collect()
    }

    /// Prochain instant où une alerte deviendra due, strictement après `now`.
    pub fn next_wakeup(&self, agenda: &Agenda, now: Timestamp) -> Option<Timestamp> {
        self.pending(agenda)
            .map(|(_, at, _)| at)
            .filter(|&t| t > now)
            .min()
    }

    /// Marque une occurrence comme traitée : elle n'alertera plus.
    pub fn mark_handled(&mut self, occurrence_id: &str) {
        self.snoozed.remove(occurrence_id);
        self.handled.insert(occurrence_id.to_owned());
    }

    /// Reporte l'alerte d'une occurrence à `until`.
    pub fn snooze(&mut self, occurrence_id: &str, until: Timestamp) {
        self.snoozed.insert(occurrence_id.to_owned(), until);
    }

    /// Oublie les occurrences absentes de l'agenda (réunions passées ou supprimées).
    pub fn retain_known(&mut self, agenda: &Agenda) {
        let known: HashSet<&str> = agenda.meetings().iter().map(|m| m.id.as_str()).collect();
        self.handled.retain(|id| known.contains(id.as_str()));
        self.snoozed.retain(|id, _| known.contains(id.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agenda::Filter;
    use crate::meeting::sample;

    fn agenda(meetings: impl IntoIterator<Item = Meeting>) -> Agenda {
        Agenda::new(meetings, &Filter::default())
    }

    #[test]
    fn alerts_lead_minutes_before_start() {
        let s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 2_000)]);
        assert_eq!(s.next_wakeup(&a, 0), Some(940));
        assert!(s.due(&a, 939).is_empty());
        assert_eq!(s.due(&a, 940).len(), 1);
    }

    #[test]
    fn calendar_lead_overrides_general_lead() {
        let s = Scheduler::new(1);
        let mut m = sample("a", 1_000, 2_000);
        m.lead_minutes = Some(10);
        assert_eq!(s.alert_at(&m), 400);
    }

    #[test]
    fn zero_lead_alerts_at_start() {
        let s = Scheduler::new(0);
        let a = agenda([sample("a", 1_000, 2_000)]);
        assert_eq!(s.next_wakeup(&a, 0), Some(1_000));
    }

    #[test]
    fn late_meeting_still_alerts_within_grace() {
        let s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 5_000)]);
        assert_eq!(s.due(&a, 1_000 + LATE_GRACE - 1).len(), 1);
        assert!(s.due(&a, 1_000 + LATE_GRACE).is_empty());
    }

    #[test]
    fn handled_meeting_never_alerts_again() {
        let mut s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 2_000), sample("b", 3_000, 4_000)]);
        s.mark_handled("a@1000");
        assert!(s.due(&a, 960).is_empty());
        assert_eq!(s.next_wakeup(&a, 0), Some(2_940));
    }

    #[test]
    fn moved_meeting_gets_a_new_alert() {
        let mut s = Scheduler::new(1);
        s.mark_handled("a@1000");
        let moved = agenda([sample("a", 2_000, 3_000)]);
        assert_eq!(s.next_wakeup(&moved, 0), Some(1_940));
        s.retain_known(&moved);
        assert!(s.handled.is_empty());
    }

    #[test]
    fn simultaneous_meetings_are_all_due() {
        let s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 2_000), sample("b", 1_000, 1_500)]);
        assert_eq!(s.due(&a, 940).len(), 2);
    }

    #[test]
    fn snooze_one_minute_realerts_sixty_seconds_later() {
        let mut s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 2_000)]);
        s.mark_handled("a@1000");
        let until = Snooze::OneMinute.until(&a.meetings()[0], 940).unwrap();
        s.snooze("a@1000", until);
        assert_eq!(s.next_wakeup(&a, 940), Some(1_000));
        assert!(s.due(&a, 999).is_empty());
        assert_eq!(s.due(&a, 1_000).len(), 1);
    }

    #[test]
    fn snooze_survives_late_grace_until_meeting_ends() {
        let mut s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 3_000)]);
        s.snooze("a@1000", 1_000 + LATE_GRACE + 60);
        assert_eq!(s.due(&a, 1_000 + LATE_GRACE + 60).len(), 1);
        assert!(s.due(&a, 3_000 + LATE_GRACE + 60).is_empty());
    }

    #[test]
    fn snooze_at_start_only_before_start() {
        let m = sample("a", 1_000, 2_000);
        assert_eq!(Snooze::AtStart.until(&m, 940), Some(1_000));
        assert_eq!(Snooze::AtStart.until(&m, 1_000), None);
        assert_eq!(Snooze::FiveMinutes.until(&m, 940), Some(1_240));
    }

    #[test]
    fn handling_clears_a_snooze() {
        let mut s = Scheduler::new(1);
        let a = agenda([sample("a", 1_000, 2_000)]);
        s.snooze("a@1000", 1_200);
        s.mark_handled("a@1000");
        assert!(s.due(&a, 1_200).is_empty());
        assert_eq!(s.next_wakeup(&a, 0), None);
    }

    #[test]
    fn recurring_occurrences_alert_separately() {
        let mut s = Scheduler::new(0);
        let a = agenda([
            sample("weekly", 1_000, 1_100),
            sample("weekly", 2_000, 2_100),
        ]);
        assert_eq!(s.due(&a, 1_000).len(), 1);
        s.mark_handled(&Meeting::occurrence_id("weekly", 1_000));
        assert_eq!(s.next_wakeup(&a, 1_000), Some(2_000));
    }
}
