//! Durée de conservation de l'historique et pause de la capture.

use crate::capture::Timestamp;

const HOUR: i64 = 3_600;
const DAY: i64 = 24 * HOUR;

/// Rétention réglable sur un curseur à crans (spec : 12 h à illimitée).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Retention {
    HalfDay,
    Day,
    Week,
    #[default]
    Month,
    Year,
    Unlimited,
}

impl Retention {
    /// Les crans du curseur, dans l'ordre.
    pub const ALL: [Self; 6] = [
        Self::HalfDay,
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Year,
        Self::Unlimited,
    ];

    /// Code stocké dans les réglages (`retention`).
    pub fn code(self) -> &'static str {
        match self {
            Self::HalfDay => "12h",
            Self::Day => "1d",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Year => "1y",
            Self::Unlimited => "unlimited",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.code() == code)
    }

    /// Libellé court, sous le cran du curseur.
    pub fn label(self) -> &'static str {
        match self {
            Self::HalfDay => "12 h",
            Self::Day => "1 jour",
            Self::Week => "7 jours",
            Self::Month => "30 jours",
            Self::Year => "1 an",
            Self::Unlimited => "Illimitée",
        }
    }

    /// Rang du cran (0 à 5).
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0)
    }

    pub fn at(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }

    /// Durée en secondes ; `None` pour illimitée.
    pub fn seconds(self) -> Option<i64> {
        match self {
            Self::HalfDay => Some(12 * HOUR),
            Self::Day => Some(DAY),
            Self::Week => Some(7 * DAY),
            Self::Month => Some(30 * DAY),
            Self::Year => Some(365 * DAY),
            Self::Unlimited => None,
        }
    }

    /// Les éléments copiés pour la dernière fois avant cet instant sont purgés.
    pub fn cutoff(self, now: Timestamp) -> Option<Timestamp> {
        self.seconds().map(|s| now - s)
    }
}

/// Durées proposées pour mettre la capture en pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseFor {
    Minutes(i64),
    UntilResumed,
}

impl PauseFor {
    /// Les choix du sous-menu « Mettre en pause », dans l'ordre.
    pub const ALL: [Self; 5] = [
        Self::Minutes(5),
        Self::Minutes(15),
        Self::Minutes(30),
        Self::Minutes(60),
        Self::UntilResumed,
    ];

    pub fn label(self) -> String {
        match self {
            Self::Minutes(m) if m % 60 == 0 => format!("{} h", m / 60),
            Self::Minutes(m) => format!("{m} min"),
            Self::UntilResumed => "Jusqu'à reprise".to_owned(),
        }
    }

    /// Fin de la pause commencée à `now` ; `None` : jusqu'à reprise.
    pub fn until(self, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::Minutes(m) => Some(now + m * 60),
            Self::UntilResumed => None,
        }
    }
}

/// « en pause jusqu'à 14:30 » : heure et minute locales fournies par l'appelant.
pub fn pause_label(until: Option<(u32, u32)>) -> String {
    match until {
        Some((h, m)) => format!("Capture en pause jusqu'à {h:02}:{m:02}"),
        None => "Capture en pause jusqu'à reprise".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip_and_default_is_thirty_days() {
        for r in Retention::ALL {
            assert_eq!(Retention::from_code(r.code()), Some(r));
            assert_eq!(Retention::at(r.index()), r);
        }
        assert_eq!(Retention::default(), Retention::Month);
        assert_eq!(Retention::from_code("?"), None);
    }

    #[test]
    fn cutoff_follows_the_chosen_notch() {
        assert_eq!(Retention::HalfDay.cutoff(100_000), Some(100_000 - 43_200));
        assert_eq!(Retention::Week.cutoff(1_000_000), Some(1_000_000 - 604_800));
        assert_eq!(Retention::Unlimited.cutoff(5), None);
    }

    #[test]
    fn pause_ends_or_waits_for_resume() {
        assert_eq!(PauseFor::Minutes(5).until(0), Some(300));
        assert_eq!(PauseFor::Minutes(60).until(10), Some(3_610));
        assert_eq!(PauseFor::UntilResumed.until(10), None);
        let labels: Vec<String> = PauseFor::ALL.iter().map(|p| p.label()).collect();
        assert_eq!(
            labels,
            ["5 min", "15 min", "30 min", "1 h", "Jusqu'à reprise"]
        );
        assert_eq!(pause_label(Some((9, 5))), "Capture en pause jusqu'à 09:05");
    }
}
