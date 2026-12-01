//! Filtrage et tri des réunions du jour.

use std::collections::HashSet;

use crate::meeting::{Meeting, Timestamp};

/// Règles d'exclusion des réunions (spec : « Filtres »).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub skip_all_day: bool,
    pub skip_declined: bool,
    /// Agendas suivis ; `None` = tous.
    pub enabled_calendars: Option<HashSet<String>>,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            skip_all_day: true,
            skip_declined: true,
            enabled_calendars: None,
        }
    }
}

impl Filter {
    /// Vrai si la réunion doit être affichée.
    pub fn keeps(&self, meeting: &Meeting) -> bool {
        if self.skip_all_day && meeting.all_day {
            return false;
        }
        if self.skip_declined && meeting.declined {
            return false;
        }
        match &self.enabled_calendars {
            Some(enabled) => enabled.contains(&meeting.calendar_id),
            None => true,
        }
    }
}

/// Les réunions retenues, triées par heure de début.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Agenda {
    meetings: Vec<Meeting>,
}

impl Agenda {
    /// Filtre, dédoublonne (par identifiant d'occurrence) et trie les réunions.
    pub fn new(meetings: impl IntoIterator<Item = Meeting>, filter: &Filter) -> Self {
        let mut seen = HashSet::new();
        let mut meetings: Vec<Meeting> = meetings
            .into_iter()
            .filter(|m| filter.keeps(m))
            .filter(|m| seen.insert(m.id.clone()))
            .collect();
        meetings.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then(a.end.cmp(&b.end))
                .then(a.id.cmp(&b.id))
        });
        Self { meetings }
    }

    /// Toutes les réunions retenues, dans l'ordre.
    pub fn meetings(&self) -> &[Meeting] {
        &self.meetings
    }

    pub fn is_empty(&self) -> bool {
        self.meetings.is_empty()
    }

    /// La prochaine réunion qui n'a pas encore commencé à `now`.
    pub fn next_upcoming(&self, now: Timestamp) -> Option<&Meeting> {
        self.meetings.iter().find(|m| m.start > now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::sample;

    #[test]
    fn default_filter_skips_all_day_and_declined() {
        let filter = Filter::default();
        let mut all_day = sample("a", 0, 86_400);
        all_day.all_day = true;
        let mut declined = sample("b", 100, 200);
        declined.declined = true;
        assert!(!filter.keeps(&all_day));
        assert!(!filter.keeps(&declined));
        assert!(filter.keeps(&sample("c", 100, 200)));
    }

    #[test]
    fn filter_can_keep_all_day_and_declined() {
        let filter = Filter {
            skip_all_day: false,
            skip_declined: false,
            enabled_calendars: None,
        };
        let mut m = sample("a", 0, 86_400);
        m.all_day = true;
        m.declined = true;
        assert!(filter.keeps(&m));
    }

    #[test]
    fn filter_respects_enabled_calendars() {
        let filter = Filter {
            enabled_calendars: Some(HashSet::from(["perso".to_string()])),
            ..Filter::default()
        };
        assert!(!filter.keeps(&sample("a", 0, 10)));
        let mut perso = sample("b", 0, 10);
        perso.calendar_id = "perso".into();
        assert!(filter.keeps(&perso));
    }

    #[test]
    fn agenda_sorts_and_deduplicates() {
        let agenda = Agenda::new(
            [
                sample("late", 300, 400),
                sample("early", 100, 200),
                sample("early", 100, 200),
            ],
            &Filter::default(),
        );
        let ids: Vec<_> = agenda.meetings().iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["early@100", "late@300"]);
    }

    #[test]
    fn next_upcoming_skips_started_meetings() {
        let agenda = Agenda::new(
            [sample("a", 100, 200), sample("b", 300, 400)],
            &Filter::default(),
        );
        assert_eq!(
            agenda.next_upcoming(150).map(|m| m.id.as_str()),
            Some("b@300")
        );
        assert_eq!(
            agenda.next_upcoming(50).map(|m| m.id.as_str()),
            Some("a@100")
        );
        assert!(agenda.next_upcoming(300).is_none());
    }
}
