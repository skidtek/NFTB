//! Les deux horloges de NLF : une horloge continue pour les durées (elle avance
//! pendant la veille et ignore les changements d'heure), l'heure civile pour dater.

/// Une heure civile : secondes Unix et décalage du fuseau à ce moment-là.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wall {
    pub unix: i64,
    pub offset: i32,
}

impl Wall {
    /// Le jour local, en jours depuis le 1er janvier 1970. `day_start` est l'heure
    /// à laquelle la journée commence (0 pour minuit).
    pub fn day(self, day_start: u8) -> i64 {
        (self.unix + i64::from(self.offset) - i64::from(day_start) * 3600).div_euclid(86_400)
    }
}

/// L'instant présent, lu une fois sur les deux horloges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// Horloge continue, en millisecondes depuis une origine quelconque.
    pub mono: i64,
    pub wall: Wall,
}

impl Now {
    /// L'heure civile d'un instant passé de l'horloge continue.
    pub fn wall_at(self, mono: i64) -> Wall {
        Wall {
            unix: self.wall.unix - (self.mono - mono).max(0) / 1000,
            offset: self.wall.offset,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_day_follows_offset_and_day_start() {
        // 15 décembre 2026, 23 h 30 UTC = 16 décembre, 0 h 30 à Paris.
        let unix = 1_797_377_400;
        let utc = Wall { unix, offset: 0 };
        let paris = Wall { unix, offset: 3600 };
        assert_eq!(paris.day(0), utc.day(0) + 1);
        // Journée commençant à 4 h : 0 h 30 compte encore pour la veille.
        assert_eq!(paris.day(4), utc.day(0));
    }

    #[test]
    fn past_instants_are_dated_back() {
        let now = Now {
            mono: 100_000,
            wall: Wall {
                unix: 1000,
                offset: 0,
            },
        };
        assert_eq!(now.wall_at(40_000).unix, 940);
        assert_eq!(now.wall_at(200_000).unix, 1000);
    }
}
