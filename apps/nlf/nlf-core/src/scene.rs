//! Le décor du panneau, sans dessin : ce que porte la branche du jour. Un autre
//! décor lit les mêmes données.

use crate::rhythm::MINUTE;

/// Oranges visibles sur la branche ; les autres sont comptées à côté.
pub const BRANCH: usize = 8;

/// Taille d'une orange, selon le focus effectué.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
    Large,
}

impl Size {
    pub fn of(focused: i64) -> Self {
        match focused / MINUTE {
            ..15 => Self::Small,
            15..45 => Self::Medium,
            _ => Self::Large,
        }
    }
}

/// Le fruit en cours, et où il en est dans son stade (de 0 à 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fruit {
    Bud(f64),
    Flower(f64),
    Green(f64),
}

impl Fruit {
    /// Le stade à `ripe` millièmes de mûrissement.
    pub fn at(ripe: i64) -> Self {
        let part = |from: i64, to: i64| (ripe - from) as f64 / (to - from) as f64;
        match ripe.clamp(0, 999) {
            0..100 => Self::Bud(part(0, 100).max(0.0)),
            100..300 => Self::Flower(part(100, 300)),
            _ => Self::Green(part(300, 1000).min(1.0)),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Bud(_) => "un bouton",
            Self::Flower(_) => "une fleur",
            Self::Green(_) => "un fruit vert",
        }
    }
}

/// La branche du jour.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scene {
    /// Les premières oranges du jour, à leur place définitive.
    pub oranges: Vec<Size>,
    /// Oranges au-delà de la branche.
    pub more: usize,
    /// Mûrissement du fruit en cours, en millièmes, et taille qu'il aura.
    pub growing: Option<(i64, Size)>,
    /// Longue pause : part du verre de jus déjà bue, en millièmes.
    pub juice: Option<i64>,
}

impl Scene {
    pub fn new(today: &[Size], growing: Option<(i64, Size)>, juice: Option<i64>) -> Self {
        let shown = today.len().min(BRANCH);
        Self {
            oranges: today[..shown].to_vec(),
            more: today.len() - shown,
            growing,
            juice,
        }
    }

    /// Description pour VoiceOver.
    pub fn spoken(&self) -> String {
        let count = self.oranges.len() + self.more;
        let mut text = match count {
            0 => "Branche du jour, sans orange".to_owned(),
            1 => "Branche du jour : 1 orange".to_owned(),
            n => format!("Branche du jour : {n} oranges"),
        };
        if let Some((ripe, _)) = self.growing {
            text.push_str(" et ");
            text.push_str(Fruit::at(ripe).name());
        }
        if self.juice.is_some() {
            text.push_str(", et un verre de jus");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fruit_goes_through_every_stage() {
        assert_eq!(Fruit::at(0), Fruit::Bud(0.0));
        assert_eq!(Fruit::at(-5), Fruit::Bud(0.0));
        assert!(matches!(Fruit::at(99), Fruit::Bud(_)));
        assert_eq!(Fruit::at(100), Fruit::Flower(0.0));
        assert!(matches!(Fruit::at(299), Fruit::Flower(_)));
        assert_eq!(Fruit::at(300), Fruit::Green(0.0));
        // Tant que la session n'est pas finie, jamais mûr.
        assert!(matches!(Fruit::at(1000), Fruit::Green(t) if t <= 1.0));
    }

    #[test]
    fn size_follows_the_focused_time() {
        assert_eq!(Size::of(15 * MINUTE - 1), Size::Small);
        assert_eq!(Size::of(15 * MINUTE), Size::Medium);
        assert_eq!(Size::of(45 * MINUTE - 1), Size::Medium);
        assert_eq!(Size::of(45 * MINUTE), Size::Large);
    }

    #[test]
    fn the_branch_keeps_its_first_oranges_and_counts_the_rest() {
        let mut day = vec![Size::Small];
        day.extend([Size::Medium; 10]);
        let scene = Scene::new(&day, None, None);
        assert_eq!((scene.oranges.len(), scene.more), (BRANCH, 3));
        assert_eq!(scene.oranges[0], Size::Small);
        assert_eq!(scene.spoken(), "Branche du jour : 11 oranges");
        let scene = Scene::new(&day[..1], Some((150, Size::Medium)), None);
        assert_eq!(scene.spoken(), "Branche du jour : 1 orange et une fleur");
    }
}
