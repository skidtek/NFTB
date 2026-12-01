//! Adaptateur EventKit : accès à l'agenda et lecture des réunions.

use block2::RcBlock;
use nfm_core::{Meeting, Rgb};
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{NSColor, NSColorSpace};
use objc2_event_kit::{
    EKAuthorizationStatus, EKEntityType, EKEvent, EKEventStore, EKParticipantStatus,
};
use objc2_foundation::{NSCalendar, NSCalendarOptions, NSCalendarUnit, NSDate, NSError};
use toolbox_kit::system;

/// État de l'accès à l'agenda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Jamais demandé.
    NotDetermined,
    Granted,
    /// Refusé, restreint ou en écriture seule.
    Denied,
}

/// Façade sur `EKEventStore`.
pub struct CalendarSource {
    store: Retained<EKEventStore>,
}

impl CalendarSource {
    pub fn new() -> Self {
        // SAFETY: `EKEventStore.new` n'a pas de précondition.
        Self {
            store: unsafe { EKEventStore::new() },
        }
    }

    /// Le magasin, pour filtrer les notifications sur lui.
    pub fn store(&self) -> &EKEventStore {
        &self.store
    }

    /// État actuel de l'autorisation, sans rien demander.
    pub fn access() -> Access {
        // SAFETY: méthode de classe sans précondition.
        let status = unsafe { EKEventStore::authorizationStatusForEntityType(EKEntityType::Event) };
        match status {
            EKAuthorizationStatus::FullAccess => Access::Granted,
            EKAuthorizationStatus::NotDetermined => Access::NotDetermined,
            _ => Access::Denied,
        }
    }

    /// Demande l'accès complet. `done` est appelé ensuite sur le thread principal.
    pub fn request_access(&self, done: fn()) {
        let block = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
            tracing::info!(
                granted = granted.as_bool(),
                "réponse à la demande d'accès agenda"
            );
            system::on_main_thread(done);
        });
        // SAFETY: le bloc est valide et EventKit le copie avant de rendre la main ;
        // il ne capture qu'un pointeur de fonction et peut tourner sur n'importe quel thread.
        unsafe {
            self.store
                .requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&block))
        };
    }

    /// Les réunions qui chevauchent la journée en cours (heure locale).
    pub fn today(&self) -> Vec<Meeting> {
        let calendar = NSCalendar::currentCalendar();
        let start = calendar.startOfDayForDate(&NSDate::now());
        let Some(end) = calendar.dateByAddingUnit_value_toDate_options(
            NSCalendarUnit::Day,
            1,
            &start,
            NSCalendarOptions::empty(),
        ) else {
            return Vec::new();
        };
        // SAFETY: prédicat créé par le magasin lui-même, comme l'exige EventKit.
        let events = unsafe {
            let predicate = self
                .store
                .predicateForEventsWithStartDate_endDate_calendars(&start, &end, None);
            self.store.eventsMatchingPredicate(&predicate)
        };
        events
            .iter()
            .filter_map(|event| to_meeting(&event))
            .collect()
    }
}

/// Convertit un `EKEvent` en [`Meeting`]. `None` si l'événement n'a pas d'identifiant.
fn to_meeting(event: &EKEvent) -> Option<Meeting> {
    // SAFETY: simples accesseurs de propriétés EventKit, sur un événement vivant.
    unsafe {
        let event_id = event.eventIdentifier()?.to_string();
        let start = event.startDate().timeIntervalSince1970() as i64;
        let end = event.endDate().timeIntervalSince1970() as i64;
        let declined = event.attendees().is_some_and(|attendees| {
            attendees.iter().any(|p| {
                p.isCurrentUser() && p.participantStatus() == EKParticipantStatus::Declined
            })
        });
        let calendar = event.calendar();
        Some(Meeting {
            id: Meeting::occurrence_id(&event_id, start),
            calendar_id: calendar
                .as_ref()
                .map(|c| c.calendarIdentifier().to_string())
                .unwrap_or_default(),
            calendar_name: calendar
                .as_ref()
                .map(|c| c.title().to_string())
                .unwrap_or_default(),
            calendar_color: calendar.as_ref().and_then(|c| rgb(&c.color())),
            title: event.title().to_string(),
            start,
            end,
            all_day: event.isAllDay(),
            declined,
            location: event
                .location()
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty()),
            url: event
                .URL()
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string()),
            notes: event
                .notes()
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty()),
            lead_minutes: None,
        })
    }
}

/// Composantes sRGB d'une couleur AppKit.
fn rgb(color: &NSColor) -> Option<Rgb> {
    let srgb = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(Rgb {
        r: srgb.redComponent(),
        g: srgb.greenComponent(),
        b: srgb.blueComponent(),
    })
}

/// Un agenda tel que listé dans les Réglages.
#[derive(Debug, Clone)]
pub struct CalendarInfo {
    pub id: String,
    pub title: String,
    pub color: Option<Rgb>,
    /// Compte d'origine (iCloud, Google, Exchange…).
    pub account: String,
}

impl CalendarSource {
    /// Agendas d'événements, triés par compte puis par nom.
    pub fn calendars(&self) -> Vec<CalendarInfo> {
        // SAFETY: simples accesseurs EventKit sur des objets vivants.
        let mut calendars: Vec<CalendarInfo> = unsafe {
            self.store
                .calendarsForEntityType(EKEntityType::Event)
                .iter()
                .map(|c| CalendarInfo {
                    id: c.calendarIdentifier().to_string(),
                    title: c.title().to_string(),
                    color: rgb(&c.color()),
                    account: c
                        .source()
                        .map(|s| s.title().to_string())
                        .unwrap_or_default(),
                })
                .collect()
        };
        calendars.sort_by(|a, b| {
            a.account
                .cmp(&b.account)
                .then_with(|| a.title.cmp(&b.title))
        });
        calendars
    }
}
