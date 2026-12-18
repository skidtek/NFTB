//! Réglages de NFM et personnalisation par agenda (spec : « Réglages »).
//!
//! Le stockage (`NSUserDefaults`) vit dans la couche macOS ; ici, seulement le
//! modèle, ses valeurs par défaut et les règles d'héritage.

use std::collections::{HashMap, HashSet};

use crate::agenda::Filter;
use crate::meeting::{Meeting, Rgb};

/// Son par défaut (spec : `soundName` = Glass).
pub const DEFAULT_SOUND: &str = "Glass";

/// Personnalisation facultative d'un agenda. Un champ `None` = hériter
/// (de Calendrier pour le nom et la couleur, de l'onglet Général pour le reste).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CalendarOverride {
    pub name: Option<String>,
    pub color: Option<Rgb>,
    /// `Some("")` = aucun son pour cet agenda.
    pub sound_name: Option<String>,
    pub alert_lead_minutes: Option<i64>,
}

impl CalendarOverride {
    /// Vrai si plus rien n'est personnalisé : l'entrée peut être supprimée.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// `alertLeadMinutes` : 0, 1, 2, 5 ou 10.
    pub alert_lead_minutes: i64,
    /// `enabledCalendarIds` : `None` = tous les agendas.
    pub enabled_calendar_ids: Option<HashSet<String>>,
    /// `skipAllDay`
    pub skip_all_day: bool,
    /// `skipDeclined`
    pub skip_declined: bool,
    /// `soundName` : vide = aucun son.
    pub sound_name: String,
    /// `showLinkInAlert` : l'alerte montre le lien de la réunion, qu'un clic copie.
    pub show_link_in_alert: bool,
    /// `showCountdownInMenuBar`
    pub show_countdown_in_menu_bar: bool,
    /// `showMenuBarIcon` (contrat du lanceur : icône masquable).
    pub show_menu_bar_icon: bool,
    /// `calendarOverrides`, indexé par identifiant d'agenda.
    pub calendar_overrides: HashMap<String, CalendarOverride>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            alert_lead_minutes: 1,
            enabled_calendar_ids: None,
            skip_all_day: true,
            skip_declined: true,
            sound_name: DEFAULT_SOUND.to_owned(),
            show_link_in_alert: true,
            show_countdown_in_menu_bar: true,
            show_menu_bar_icon: true,
            calendar_overrides: HashMap::new(),
        }
    }
}

impl Settings {
    /// Le filtre d'agenda correspondant.
    pub fn filter(&self) -> Filter {
        Filter {
            skip_all_day: self.skip_all_day,
            skip_declined: self.skip_declined,
            enabled_calendars: self.enabled_calendar_ids.clone(),
        }
    }

    pub fn is_calendar_enabled(&self, calendar_id: &str) -> bool {
        self.enabled_calendar_ids
            .as_ref()
            .is_none_or(|ids| ids.contains(calendar_id))
    }

    /// Coche ou décoche un agenda. `all_ids` : tous les agendas connus, pour passer
    /// de « tous » à une liste explicite au premier décochage.
    pub fn set_calendar_enabled<'a>(
        &mut self,
        calendar_id: &str,
        enabled: bool,
        all_ids: impl IntoIterator<Item = &'a str>,
    ) {
        let ids = self
            .enabled_calendar_ids
            .get_or_insert_with(|| all_ids.into_iter().map(str::to_owned).collect());
        if enabled {
            ids.insert(calendar_id.to_owned());
        } else {
            ids.remove(calendar_id);
        }
    }

    pub fn calendar_override(&self, calendar_id: &str) -> Option<&CalendarOverride> {
        self.calendar_overrides.get(calendar_id)
    }

    /// Modifie la personnalisation d'un agenda ; une personnalisation vide est supprimée.
    pub fn update_override(
        &mut self,
        calendar_id: &str,
        change: impl FnOnce(&mut CalendarOverride),
    ) {
        let entry = self
            .calendar_overrides
            .entry(calendar_id.to_owned())
            .or_default();
        change(entry);
        if entry.is_empty() {
            self.calendar_overrides.remove(calendar_id);
        }
    }

    /// « Rétablir » : l'agenda revient aux valeurs héritées.
    pub fn reset_override(&mut self, calendar_id: &str) {
        self.calendar_overrides.remove(calendar_id);
    }

    /// Applique la personnalisation de son agenda à une réunion (nom, couleur, délai).
    pub fn decorate(&self, meeting: &mut Meeting) {
        let Some(o) = self.calendar_override(&meeting.calendar_id) else {
            return;
        };
        if let Some(name) = o.name.as_ref().filter(|n| !n.trim().is_empty()) {
            meeting.calendar_name = name.clone();
        }
        if let Some(color) = o.color {
            meeting.calendar_color = Some(color);
        }
        meeting.lead_minutes = o.alert_lead_minutes;
    }

    /// Son à jouer pour une réunion ; `None` = aucun son.
    pub fn sound_for(&self, calendar_id: &str) -> Option<&str> {
        let name = self
            .calendar_override(calendar_id)
            .and_then(|o| o.sound_name.as_deref())
            .unwrap_or(&self.sound_name);
        (!name.is_empty()).then_some(name)
    }
}

impl Rgb {
    /// `#RRGGBB`, pour le stockage.
    pub fn to_hex(self) -> String {
        let byte = |c: f64| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!(
            "#{:02X}{:02X}{:02X}",
            byte(self.r),
            byte(self.g),
            byte(self.b)
        )
    }

    /// Lit `#RRGGBB` (le `#` est facultatif).
    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let channel = |i: usize| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .ok()
                .map(|v| f64::from(v) / 255.0)
        };
        Some(Self {
            r: channel(0)?,
            g: channel(2)?,
            b: channel(4)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::sample;

    #[test]
    fn defaults_match_the_spec() {
        let s = Settings::default();
        assert_eq!(s.alert_lead_minutes, 1);
        assert!(s.enabled_calendar_ids.is_none());
        assert!(s.skip_all_day && s.skip_declined);
        assert_eq!(s.sound_name, "Glass");
        assert!(s.show_countdown_in_menu_bar && s.show_menu_bar_icon);
    }

    #[test]
    fn first_uncheck_switches_from_all_to_explicit_list() {
        let mut s = Settings::default();
        assert!(s.is_calendar_enabled("work"));
        s.set_calendar_enabled("work", false, ["work", "perso"]);
        assert!(!s.is_calendar_enabled("work"));
        assert!(s.is_calendar_enabled("perso"));
        s.set_calendar_enabled("work", true, ["work", "perso"]);
        assert!(s.is_calendar_enabled("work"));
    }

    #[test]
    fn filter_follows_settings() {
        let mut s = Settings {
            skip_all_day: false,
            ..Settings::default()
        };
        s.set_calendar_enabled("work", false, ["work", "perso"]);
        let f = s.filter();
        assert!(!f.skip_all_day && f.skip_declined);
        assert!(!f.keeps(&sample("a", 0, 10)));
    }

    #[test]
    fn decorate_applies_overrides_and_inherits_the_rest() {
        let mut s = Settings::default();
        let mut m = sample("a", 0, 10);
        s.decorate(&mut m);
        assert_eq!(m.calendar_name, "Travail");
        assert_eq!(m.lead_minutes, None);

        let red = Rgb {
            r: 1.0,
            g: 0.0,
            b: 0.0,
        };
        s.update_override("work", |o| {
            o.name = Some("Boulot".into());
            o.color = Some(red);
            o.alert_lead_minutes = Some(5);
        });
        s.decorate(&mut m);
        assert_eq!(m.calendar_name, "Boulot");
        assert_eq!(m.calendar_color, Some(red));
        assert_eq!(m.lead_minutes, Some(5));
    }

    #[test]
    fn blank_override_name_keeps_calendar_name() {
        let mut s = Settings::default();
        s.update_override("work", |o| o.name = Some("  ".into()));
        let mut m = sample("a", 0, 10);
        s.decorate(&mut m);
        assert_eq!(m.calendar_name, "Travail");
    }

    #[test]
    fn empty_override_is_removed_and_reset_clears_it() {
        let mut s = Settings::default();
        s.update_override("work", |o| o.alert_lead_minutes = Some(2));
        assert!(s.calendar_override("work").is_some());
        s.update_override("work", |o| o.alert_lead_minutes = None);
        assert!(s.calendar_override("work").is_none());
        s.update_override("work", |o| o.name = Some("X".into()));
        s.reset_override("work");
        assert!(s.calendar_override("work").is_none());
    }

    #[test]
    fn sound_resolution() {
        let mut s = Settings::default();
        assert_eq!(s.sound_for("work"), Some("Glass"));
        s.update_override("work", |o| o.sound_name = Some("Ping".into()));
        assert_eq!(s.sound_for("work"), Some("Ping"));
        s.update_override("work", |o| o.sound_name = Some(String::new()));
        assert_eq!(s.sound_for("work"), None);
        s.sound_name.clear();
        assert_eq!(s.sound_for("perso"), None);
    }

    #[test]
    fn hex_round_trip() {
        let c = Rgb {
            r: 1.0,
            g: 0.5,
            b: 0.0,
        };
        assert_eq!(c.to_hex(), "#FF8000");
        let back = Rgb::from_hex("#FF8000").unwrap();
        assert!((back.g - 128.0 / 255.0).abs() < 1e-9);
        assert_eq!(Rgb::from_hex("ff8000").unwrap().to_hex(), "#FF8000");
        assert_eq!(Rgb::from_hex("#FF80"), None);
        assert_eq!(Rgb::from_hex("#GG8000"), None);
    }
}
