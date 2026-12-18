//! Une occurrence de réunion lue dans l'agenda.

/// Horodatage en secondes depuis l'epoch Unix (UTC).
pub type Timestamp = i64;

/// Couleur sRGB, composantes entre 0 et 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

/// Couleur de texte lisible sur un fond donné.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextColor {
    Black,
    White,
}

impl Rgb {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
    };

    /// Luminance relative WCAG 2.x.
    pub fn relative_luminance(self) -> f64 {
        let channel = |c: f64| {
            let c = c.clamp(0.0, 1.0);
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(self.r) + 0.7152 * channel(self.g) + 0.0722 * channel(self.b)
    }

    /// Rapport de contraste WCAG entre deux couleurs (1 à 21).
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.relative_luminance(), other.relative_luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Noir ou blanc, celui qui contraste le plus avec ce fond.
    pub fn text_color(self) -> TextColor {
        if self.contrast(Self::BLACK) >= self.contrast(Self::WHITE) {
            TextColor::Black
        } else {
            TextColor::White
        }
    }
}

/// Une occurrence de réunion, indépendante d'EventKit.
#[derive(Debug, Clone, PartialEq)]
pub struct Meeting {
    /// Identifiant d'occurrence : identifiant d'événement + début, unique même pour
    /// les réunions récurrentes. Voir [`Meeting::occurrence_id`].
    pub id: String,
    /// Identifiant de l'agenda (`EKCalendar.calendarIdentifier`).
    pub calendar_id: String,
    /// Nom de l'agenda tel qu'affiché dans Calendrier.
    pub calendar_name: String,
    /// Couleur de l'agenda dans Calendrier.
    pub calendar_color: Option<Rgb>,
    pub title: String,
    pub start: Timestamp,
    pub end: Timestamp,
    pub all_day: bool,
    /// L'utilisateur a refusé l'invitation.
    pub declined: bool,
    pub location: Option<String>,
    pub url: Option<String>,
    pub notes: Option<String>,
    /// Délai d'alerte propre à l'agenda (minutes) ; `None` = réglage général.
    pub lead_minutes: Option<i64>,
}

impl Meeting {
    /// Construit l'identifiant d'occurrence à partir de l'identifiant d'événement.
    pub fn occurrence_id(event_id: &str, start: Timestamp) -> String {
        format!("{event_id}@{start}")
    }

    /// Vrai si la réunion a commencé et n'est pas finie à `now`.
    pub fn is_in_progress(&self, now: Timestamp) -> bool {
        self.start <= now && now < self.end
    }

    /// Premier lien de visio reconnu (URL, puis lieu, puis notes).
    pub fn video_link(&self) -> Option<crate::link::VideoLink> {
        crate::link::detect(
            self.url.as_deref(),
            self.location.as_deref(),
            self.notes.as_deref(),
        )
    }

    /// Le lieu à afficher à côté du lien `shown` : `None` s'il ne dit rien de plus
    /// (pas de lieu, ou ce même lien, que l'invitation répète souvent).
    pub fn location_beside(&self, shown: &crate::link::VideoLink) -> Option<&str> {
        let location = self.location.as_deref()?.trim();
        let repeats = crate::link::unwrap_safe_links(location) == shown.url.as_str();
        (!location.is_empty() && !repeats).then_some(location)
    }

    /// Vrai si la réunion est terminée à `now`.
    pub fn is_over(&self, now: Timestamp) -> bool {
        self.end <= now
    }
}

#[cfg(test)]
pub(crate) fn sample(id: &str, start: Timestamp, end: Timestamp) -> Meeting {
    Meeting {
        id: Meeting::occurrence_id(id, start),
        calendar_id: "work".into(),
        calendar_name: "Travail".into(),
        calendar_color: None,
        title: format!("Réunion {id}"),
        start,
        end,
        all_day: false,
        declined: false,
        location: None,
        url: None,
        notes: None,
        lead_minutes: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occurrence_ids_differ_between_recurrences() {
        assert_ne!(
            Meeting::occurrence_id("evt", 100),
            Meeting::occurrence_id("evt", 200)
        );
    }

    #[test]
    fn text_color_follows_luminance() {
        let yellow = Rgb {
            r: 1.0,
            g: 0.8,
            b: 0.0,
        };
        let navy = Rgb {
            r: 0.0,
            g: 0.1,
            b: 0.4,
        };
        assert_eq!(yellow.text_color(), TextColor::Black);
        assert_eq!(navy.text_color(), TextColor::White);
        assert!(yellow.contrast(Rgb::BLACK) >= 4.5);
        assert!(navy.contrast(Rgb::WHITE) >= 4.5);
        assert!((Rgb::BLACK.contrast(Rgb::WHITE) - 21.0).abs() < 1e-9);
    }

    #[test]
    fn video_link_uses_event_fields() {
        let mut m = sample("a", 0, 10);
        assert!(m.video_link().is_none());
        m.notes = Some("Rejoindre : https://meet.google.com/abc-defg-hij".into());
        assert_eq!(m.video_link().unwrap().service, crate::link::Service::Meet);
    }

    #[test]
    fn location_is_not_shown_twice_next_to_the_link() {
        let mut m = sample("a", 0, 10);
        m.location = Some("https://meet.jit.si/Demo ".into());
        let link = m.video_link().unwrap();
        assert_eq!(m.location_beside(&link), None);
        // Une vraie salle reste affichée, où que soit le lien.
        m.location = Some("Salle 3".into());
        m.notes = Some("Rejoindre : https://meet.jit.si/Demo".into());
        assert_eq!(m.video_link().unwrap(), link);
        assert_eq!(m.location_beside(&link), Some("Salle 3"));
        m.location = None;
        assert_eq!(m.location_beside(&link), None);
    }

    #[test]
    fn progress_boundaries() {
        let m = sample("a", 100, 200);
        assert!(!m.is_in_progress(99));
        assert!(m.is_in_progress(100));
        assert!(m.is_in_progress(199));
        assert!(!m.is_in_progress(200));
        assert!(m.is_over(200));
        assert!(!m.is_over(199));
    }
}
