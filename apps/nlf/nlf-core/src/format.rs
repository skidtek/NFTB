//! Textes affichés : décompte, barre des menus, état publié pour OFA.

use crate::rhythm::MINUTE;
use crate::timer::{Phase, Timer};

/// Secondes affichées : arrondies vers le haut, pour que « 00:00 » coïncide avec la fin.
fn shown_seconds(remaining: i64) -> i64 {
    (remaining.max(0) + 999) / 1000
}

/// « 24:57 », « 120:00 ».
pub fn countdown(remaining: i64) -> String {
    let seconds = shown_seconds(remaining);
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// « 18 min » : minutes entamées.
pub fn minutes(remaining: i64) -> String {
    format!("{}\u{a0}min", (remaining.max(0) + MINUTE - 1) / MINUTE)
}

/// Temps restant dans la barre : avec les secondes, ou en minutes seules (la
/// dernière minute s'affiche quand même en secondes).
pub fn bar(remaining: i64, seconds: bool) -> String {
    if seconds || remaining < MINUTE {
        countdown(remaining)
    } else {
        minutes(remaining)
    }
}

/// Délai avant que le texte affiché change, en millisecondes.
pub fn until_next_change(remaining: i64, seconds: bool) -> i64 {
    // En minutes seules, le passage sous la minute change aussi le format.
    let step = if seconds || remaining <= MINUTE {
        1000
    } else {
        MINUTE
    };
    match remaining.rem_euclid(step) {
        0 => step,
        rest => rest,
    }
}

/// Durée prononçable : « 18 minutes et 32 secondes ».
pub fn spoken(remaining: i64) -> String {
    let total = shown_seconds(remaining);
    let part = |n: i64, unit: &str| format!("{n} {unit}{}", if n > 1 { "s" } else { "" });
    match (total / 60, total % 60) {
        (0, s) => part(s, "seconde"),
        (m, 0) => part(m, "minute"),
        (m, s) => format!("{} et {}", part(m, "minute"), part(s, "seconde")),
    }
}

/// « 3 oranges aujourd'hui ».
pub fn today(count: u32) -> String {
    match count {
        0 => "Pas encore d'orange aujourd'hui".to_owned(),
        1 => "1 orange aujourd'hui".to_owned(),
        n => format!("{n} oranges aujourd'hui"),
    }
}

/// État court publié pour OFA (« Focus, 18 min »), sans intitulé de tâche.
/// `None` quand rien ne tourne.
pub fn published(timer: &Timer, mono: i64) -> Option<String> {
    let left = minutes(timer.remaining(mono));
    Some(match (timer.phase(), timer.is_running()) {
        (Phase::Ready, _) => return None,
        (Phase::Focus, true) => format!("Focus, {left}"),
        (Phase::Focus, false) => format!("Focus en pause, {left}"),
        (Phase::Finished, _) => "Focus terminé".to_owned(),
        (Phase::Break(_), true) => format!("Pause, {left}"),
        (Phase::Break(_), false) => format!("Pause suspendue, {left}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_rounds_up() {
        assert_eq!(countdown(25 * MINUTE), "25:00");
        assert_eq!(countdown(25 * MINUTE - 1), "25:00");
        assert_eq!(countdown(25 * MINUTE - 1000), "24:59");
        assert_eq!(countdown(1), "00:01");
        assert_eq!(countdown(0), "00:00");
        assert_eq!(countdown(-50), "00:00");
        assert_eq!(countdown(120 * MINUTE), "120:00");
    }

    #[test]
    fn bar_shows_seconds_in_the_last_minute() {
        assert_eq!(bar(18 * MINUTE, false), "18\u{a0}min");
        assert_eq!(bar(17 * MINUTE + 1, false), "18\u{a0}min");
        assert_eq!(bar(MINUTE, false), "1\u{a0}min");
        assert_eq!(bar(MINUTE - 1, false), "01:00");
        assert_eq!(bar(45_000, false), "00:45");
    }

    #[test]
    fn next_change_is_never_past_the_end() {
        assert_eq!(until_next_change(25 * MINUTE, true), 1000);
        assert_eq!(until_next_change(1500, true), 500);
        assert_eq!(until_next_change(90_000, false), 30_000);
        assert_eq!(until_next_change(30_200, false), 200);
        for remaining in [1, 999, 1000, 59_999, 60_000, 61_000] {
            for seconds in [true, false] {
                assert!(until_next_change(remaining, seconds) <= remaining.max(1000));
            }
        }
    }

    #[test]
    fn spoken_durations() {
        assert_eq!(spoken(MINUTE), "1 minute");
        assert_eq!(spoken(18 * MINUTE + 32_000), "18 minutes et 32 secondes");
        assert_eq!(spoken(1000), "1 seconde");
    }
}
