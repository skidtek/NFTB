//! Rythmes (durées de focus et de pause) et réglages du minuteur.

pub const MINUTE: i64 = 60_000;
/// Une session ne dépasse jamais cette durée, prolongations comprises.
pub const MAX_SESSION: i64 = 180 * MINUTE;
/// Durées acceptées, en minutes.
pub const FOCUS_RANGE: (i64, i64) = (1, 120);
pub const BREAK_RANGE: (i64, i64) = (1, 60);

/// Durées d'un rythme, en minutes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Durations {
    pub focus: i64,
    pub short_break: i64,
    pub long_break: i64,
}

impl Durations {
    pub const CLASSIC: Self = Self {
        focus: 25,
        short_break: 5,
        long_break: 15,
    };
    pub const LONG: Self = Self {
        focus: 50,
        short_break: 10,
        long_break: 30,
    };

    /// Les mêmes durées, ramenées dans les bornes acceptées.
    pub fn clamped(self) -> Self {
        Self {
            focus: self.focus.clamp(FOCUS_RANGE.0, FOCUS_RANGE.1),
            short_break: self.short_break.clamp(BREAK_RANGE.0, BREAK_RANGE.1),
            long_break: self.long_break.clamp(BREAK_RANGE.0, BREAK_RANGE.1),
        }
    }
}

/// Rythme choisi dans les Réglages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rhythm {
    Classic,
    Long,
    Custom,
}

impl Rhythm {
    pub const ALL: [Self; 3] = [Self::Classic, Self::Long, Self::Custom];

    pub fn code(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Long => "long",
            Self::Custom => "custom",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.code() == code)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classique (25 · 5 · 15)",
            Self::Long => "Long (50 · 10 · 30)",
            Self::Custom => "Personnalisé",
        }
    }

    /// Les durées du rythme ; `custom` pour le rythme personnalisé.
    pub fn durations(self, custom: Durations) -> Durations {
        match self {
            Self::Classic => Durations::CLASSIC,
            Self::Long => Durations::LONG,
            Self::Custom => custom.clamped(),
        }
    }
}

/// Réglages dont dépend le minuteur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub durations: Durations,
    /// Sessions avant la longue pause ; `None` : jamais de longue pause.
    pub cycle: Option<u32>,
    /// La pause démarre seule à la fin du focus.
    pub auto_break: bool,
    /// Le focus démarre seul à la fin de la pause.
    pub auto_focus: bool,
    /// Durée de « +5 », en minutes.
    pub extend: i64,
    /// Après une prolongation, la pause s'allonge en proportion.
    pub scale_break: bool,
    /// Met le focus en pause quand le Mac s'endort (sinon le temps continue).
    pub pause_on_sleep: bool,
    /// Heure à laquelle la journée commence.
    pub day_start: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            durations: Durations::CLASSIC,
            cycle: Some(4),
            auto_break: true,
            auto_focus: false,
            extend: 5,
            scale_break: true,
            pause_on_sleep: false,
            day_start: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for rhythm in Rhythm::ALL {
            assert_eq!(Rhythm::from_code(rhythm.code()), Some(rhythm));
        }
        assert_eq!(Rhythm::from_code("autre"), None);
    }

    #[test]
    fn custom_durations_stay_in_range() {
        let wild = Durations {
            focus: 0,
            short_break: 500,
            long_break: -3,
        };
        let kept = Rhythm::Custom.durations(wild);
        assert_eq!((kept.focus, kept.short_break, kept.long_break), (1, 60, 1));
        assert_eq!(Rhythm::Classic.durations(wild), Durations::CLASSIC);
    }
}
