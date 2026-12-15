//! Réglette du panneau : une graduation par minute, qui défile sous un repère fixe.

use crate::rhythm::FOCUS_RANGE;

/// Position de la réglette, en minutes. Elle est fractionnaire pendant le geste
/// et se cale sur une minute entière à la fin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ruler {
    position: f64,
}

impl Ruler {
    pub fn new(minutes: i64) -> Self {
        Self {
            position: minutes.clamp(FOCUS_RANGE.0, FOCUS_RANGE.1) as f64,
        }
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    /// La minute sous le repère.
    pub fn minutes(&self) -> i64 {
        self.position.round() as i64
    }

    /// Fait défiler de `delta` minutes ; vrai si la minute sous le repère change.
    /// La réglette s'arrête net à ses bouts : revenir en arrière agit tout de suite.
    pub fn slide(&mut self, delta: f64) -> bool {
        let before = self.minutes();
        if delta.is_finite() {
            self.position =
                (self.position + delta).clamp(FOCUS_RANGE.0 as f64, FOCUS_RANGE.1 as f64);
        }
        self.minutes() != before
    }

    /// Cale la réglette sur la minute la plus proche.
    pub fn settle(&mut self) {
        self.position = self.position.round();
    }

    /// Suit une durée venue d'ailleurs (clavier, réglages), sans casser un geste
    /// en cours sur la même minute.
    pub fn follow(&mut self, minutes: i64) {
        if minutes != self.minutes() {
            *self = Self::new(minutes);
        }
    }

    /// Graduations à dessiner à `reach` minutes au plus de part et d'autre du repère.
    pub fn ticks(&self, reach: f64) -> impl Iterator<Item = i64> + use<> {
        let first = (self.position - reach).ceil().max(0.0) as i64;
        let last = (self.position + reach).floor().min(FOCUS_RANGE.1 as f64) as i64;
        first..=last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_slides_minute_by_minute() {
        let mut r = Ruler::new(25);
        assert!(!r.slide(0.4));
        assert_eq!(r.minutes(), 25);
        assert!(r.slide(0.2));
        assert_eq!(r.minutes(), 26);
        r.settle();
        assert_eq!(r.position(), 26.0);
    }

    #[test]
    fn it_stops_at_both_ends_and_comes_back_at_once() {
        let mut r = Ruler::new(25);
        r.slide(-500.0);
        assert_eq!(r.minutes(), FOCUS_RANGE.0);
        assert!(r.slide(1.0));
        r.slide(500.0);
        assert_eq!(r.minutes(), FOCUS_RANGE.1);
        assert!(r.slide(-1.0));
        assert!(!r.slide(f64::NAN));
        assert_eq!(Ruler::new(999).minutes(), FOCUS_RANGE.1);
    }

    #[test]
    fn it_follows_without_breaking_a_gesture() {
        let mut r = Ruler::new(25);
        r.slide(0.3);
        r.follow(25);
        assert_eq!(r.position(), 25.3);
        r.follow(50);
        assert_eq!(r.position(), 50.0);
    }

    #[test]
    fn ticks_stay_within_the_scale() {
        assert_eq!(
            Ruler::new(2).ticks(3.0).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5]
        );
        assert_eq!(
            Ruler::new(119).ticks(2.0).collect::<Vec<_>>(),
            [117, 118, 119, 120]
        );
    }
}
