//! La tâche en cours : un intitulé et quelques étapes. NLF n'est pas un
//! gestionnaire de tâches.

pub const MAX_STEPS: usize = 5;
pub const MAX_TITLE: usize = 120;
/// Tâches proposées à la saisie.
pub const RECENT: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub title: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub steps: Vec<Step>,
    /// Oranges obtenues, toutes journées confondues.
    pub oranges: u32,
}

/// L'intitulé tel qu'il est gardé : une seule ligne, sans espaces superflus, de
/// longueur bornée. `None` s'il est vide.
pub fn clean(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = line.chars().take(MAX_TITLE).collect();
    let short = short.trim_end();
    (!short.is_empty()).then(|| short.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_kept_on_one_bounded_line() {
        assert_eq!(
            clean("  Rédiger\n la   proposition "),
            Some("Rédiger la proposition".to_owned())
        );
        assert_eq!(clean(" \n\t "), None);
        assert_eq!(clean(&"é".repeat(500)).unwrap().chars().count(), MAX_TITLE);
    }
}
