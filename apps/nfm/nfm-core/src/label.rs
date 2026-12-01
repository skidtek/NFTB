//! Libellés en français affichés dans l'alerte et le menu.

use crate::meeting::Timestamp;

/// « commence dans 3 min », « commence maintenant », « a commencé il y a 2 min ».
pub fn starts_in(start: Timestamp, now: Timestamp) -> String {
    let delta = start - now;
    if delta >= 60 {
        // Arrondi au supérieur : à 90 s, « dans 2 min ».
        format!("commence dans {} min", (delta + 59) / 60)
    } else if delta > 0 {
        "commence dans moins d'une minute".to_owned()
    } else if delta > -60 {
        "commence maintenant".to_owned()
    } else {
        format!("a commencé il y a {} min", -delta / 60)
    }
}

/// Titre de barre des menus : « dans 12 min » si la réunion commence dans moins d'une heure.
pub fn menu_countdown(start: Timestamp, now: Timestamp) -> Option<String> {
    let delta = start - now;
    (0 < delta && delta <= 3_600).then(|| format!("dans {} min", (delta + 59) / 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_only_within_the_hour() {
        assert_eq!(menu_countdown(720, 0).as_deref(), Some("dans 12 min"));
        assert_eq!(menu_countdown(3_600, 0).as_deref(), Some("dans 60 min"));
        assert_eq!(menu_countdown(3_601, 0), None);
        assert_eq!(menu_countdown(0, 0), None);
        assert_eq!(menu_countdown(10, 0).as_deref(), Some("dans 1 min"));
    }

    #[test]
    fn labels() {
        assert_eq!(starts_in(600, 0), "commence dans 10 min");
        assert_eq!(starts_in(60, 0), "commence dans 1 min");
        assert_eq!(starts_in(90, 0), "commence dans 2 min");
        assert_eq!(starts_in(30, 0), "commence dans moins d'une minute");
        assert_eq!(starts_in(0, 0), "commence maintenant");
        assert_eq!(starts_in(0, 59), "commence maintenant");
        assert_eq!(starts_in(0, 130), "a commencé il y a 2 min");
    }
}
