//! Menu de la barre des menus : état de l'inventaire, Réglages, Quitter.

use ncb_core::{FULL_NAME, Icon, Place};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSMenu;
use toolbox_kit::menu_bar::{info_item, menu_item, section_header, separator};
use toolbox_kit::settings_window::bundle_version;

/// « 15 icônes dans la barre · 3 derrière l'encoche ».
pub fn summary(icons: &[Icon]) -> String {
    let count = |place| icons.iter().filter(|i| i.place == place).count();
    let mut text = match icons.len() {
        0 => "Aucune icône lue".to_owned(),
        1 => "1 icône dans la barre".to_owned(),
        n => format!("{n} icônes dans la barre"),
    };
    for (place, one, many) in [
        (
            Place::BehindNotch,
            "derrière l'encoche",
            "derrière l'encoche",
        ),
        (Place::OffScreen, "hors de l'écran", "hors de l'écran"),
        (Place::Overflow, "rangée par macOS", "rangées par macOS"),
    ] {
        match count(place) {
            0 => {}
            1 => text.push_str(&format!(" · 1 {one}")),
            n => text.push_str(&format!(" · {n} {many}")),
        }
    }
    text
}

pub fn fill(mtm: MainThreadMarker, menu: &NSMenu, trusted: bool, icons: Option<&[Icon]>) {
    menu.removeAllItems();
    menu.addItem(&section_header(
        mtm,
        &format!("{FULL_NAME}  {}", bundle_version()),
    ));
    if trusted {
        let text = icons.map_or_else(|| "Lecture de la barre…".to_owned(), summary);
        menu.addItem(&info_item(mtm, &text));
        menu.addItem(&menu_item(
            mtm,
            "Relire la barre des menus",
            Some(sel!(refreshInventory:)),
            "",
        ));
    } else {
        menu.addItem(&info_item(mtm, "Accès Accessibilité requis"));
        menu.addItem(&menu_item(
            mtm,
            "Autoriser l'accès Accessibilité…",
            Some(sel!(askAccessibility:)),
            "",
        ));
    }
    menu.addItem(&separator(mtm));
    menu.addItem(&menu_item(
        mtm,
        "Nouveautés de NCB…",
        Some(sel!(openWhatsNew:)),
        "",
    ));
    menu.addItem(&toolbox_kit::updates::menu_item(mtm));
    menu.addItem(&menu_item(mtm, "Réglages…", Some(sel!(openSettings:)), ","));
    menu.addItem(&menu_item(
        mtm,
        &format!("Quitter {FULL_NAME}"),
        Some(sel!(terminate:)),
        "q",
    ));
}
