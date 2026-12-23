//! Contenu du menu de la barre des menus.

use nfm_core::{APP_NAME, Agenda, Meeting};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_foundation::{NSDate, NSDateFormatter, NSString};
use toolbox_kit::color;
use toolbox_kit::menu_bar::{info_item, menu_item, section_header, separator};

use crate::calendar::Access;

/// Reconstruit le menu selon l'état de l'accès et l'agenda du jour.
pub fn fill(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    access: Access,
    agenda: &Agenda,
    now: i64,
    time: &NSDateFormatter,
) {
    menu.removeAllItems();
    match access {
        Access::NotDetermined => menu.addItem(&info_item(mtm, "En attente de l'accès à l'agenda…")),
        Access::Denied => {
            menu.addItem(&info_item(
                mtm,
                &format!("{APP_NAME} n'a pas accès à l'agenda"),
            ));
            menu.addItem(&menu_item(
                mtm,
                "Autoriser dans Réglages Système…",
                Some(sel!(openPrivacySettings:)),
                "",
            ));
        }
        Access::Granted => {
            menu.addItem(&section_header(mtm, "Aujourd'hui"));
            if agenda.is_empty() {
                menu.addItem(&info_item(mtm, "Aucune réunion aujourd'hui"));
            }
            for meeting in agenda.meetings() {
                menu.addItem(&meeting_item(mtm, meeting, now, time));
            }
        }
    }
    menu.addItem(&separator(mtm));
    menu.addItem(&menu_item(
        mtm,
        &format!("Nouveautés de {APP_NAME}…"),
        Some(sel!(openWhatsNew:)),
        "",
    ));
    menu.addItem(&toolbox_kit::updates::menu_item(mtm));
    menu.addItem(&menu_item(mtm, "Réglages…", Some(sel!(openSettings:)), ","));
    menu.addItem(&menu_item(
        mtm,
        "Alerte de test",
        Some(sel!(showTestAlert:)),
        "",
    ));
    menu.addItem(&separator(mtm));
    menu.addItem(&menu_item(
        mtm,
        &format!("Quitter {APP_NAME}"),
        Some(sel!(terminate:)),
        "q",
    ));
}

/// Une réunion : avec lien de visio, un clic la rejoint ; sinon il ouvre Calendrier.
/// Une réunion passée reste visible mais grisée.
fn meeting_item(
    mtm: MainThreadMarker,
    meeting: &Meeting,
    now: i64,
    time: &NSDateFormatter,
) -> Retained<NSMenuItem> {
    let link = meeting.video_link();
    let action = match (&link, meeting.is_over(now)) {
        (_, true) => None,
        (Some(_), false) => Some(sel!(joinFromMenu:)),
        (None, false) => Some(sel!(openCalendar:)),
    };
    let item = menu_item(mtm, &meeting_title(meeting, now, time), action, "");
    // Pastille (ou icône de visio) à la couleur de l'agenda, comme dans l'alerte.
    let tint = meeting
        .calendar_color
        .map_or_else(toolbox_kit::accent::color, |c| {
            color::from_srgb(c.r, c.g, c.b)
        });
    let (symbol, label) = match &link {
        Some(link) if link.service.is_video() => (
            "video.fill",
            format!("Rejoindre sur {}", link.service.name()),
        ),
        Some(_) => ("link", "Ouvrir le lien".to_owned()),
        None => ("circle.fill", meeting.calendar_name.clone()),
    };
    if let Some(image) = color::tinted_symbol(symbol, &label, &tint) {
        item.setImage(Some(&image));
    }
    if link.is_some() {
        item.setToolTip(Some(&NSString::from_str(&label)));
        // SAFETY: un NSString est un objet valide à attacher à l'élément.
        unsafe { item.setRepresentedObject(Some(&NSString::from_str(&meeting.id))) };
    }
    item
}

/// « 09:30 – 10:00  Point d'équipe », suivi de « · en cours » si besoin.
fn meeting_title(meeting: &Meeting, now: i64, time: &NSDateFormatter) -> String {
    let fmt = |ts: i64| {
        time.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(ts as f64))
            .to_string()
    };
    let title = if meeting.title.trim().is_empty() {
        "Sans titre"
    } else {
        meeting.title.trim()
    };
    let mut line = format!("{} – {}  {title}", fmt(meeting.start), fmt(meeting.end));
    if meeting.is_in_progress(now) {
        line.push_str(" · en cours");
    }
    line
}
