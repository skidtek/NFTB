//! Menu de la barre des menus : chaque mode et son raccourci, Réglages, Quitter.

use nff_core::{FULL_NAME, Mode};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSEventModifierFlags, NSImage, NSMenu};
use objc2_foundation::NSString;
use toolbox_kit::hotkey::{Shortcut, modifiers};
use toolbox_kit::menu_bar::{menu_item, section_header, separator};
use toolbox_kit::settings_window::bundle_version;

/// Modificateurs Carbon d'un raccourci → masque d'un élément de menu.
fn menu_modifiers(shortcut: &Shortcut) -> NSEventModifierFlags {
    [
        (modifiers::COMMAND, NSEventModifierFlags::Command),
        (modifiers::SHIFT, NSEventModifierFlags::Shift),
        (modifiers::OPTION, NSEventModifierFlags::Option),
        (modifiers::CONTROL, NSEventModifierFlags::Control),
    ]
    .into_iter()
    .filter(|(carbon, _)| shortcut.modifiers & carbon != 0)
    .fold(NSEventModifierFlags::empty(), |acc, (_, flag)| acc | flag)
}

pub fn fill(mtm: MainThreadMarker, menu: &NSMenu, shortcuts: &[(Mode, Option<Shortcut>)]) {
    menu.removeAllItems();
    menu.addItem(&section_header(
        mtm,
        &format!("{FULL_NAME}  {}", bundle_version()),
    ));
    for (index, (mode, shortcut)) in shortcuts.iter().enumerate() {
        if *mode == Mode::Area {
            menu.addItem(&separator(mtm));
        }
        let key = shortcut
            .as_ref()
            .map(Shortcut::menu_key)
            .unwrap_or_default();
        let item = menu_item(mtm, mode.title(), Some(sel!(runMode:)), &key);
        if let Some(shortcut) = shortcut {
            item.setKeyEquivalentModifierMask(menu_modifiers(shortcut));
        }
        item.setTag(index as isize);
        item.setImage(
            NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(mode.symbol()),
                Some(&NSString::from_str(mode.title())),
            )
            .as_deref(),
        );
        menu.addItem(&item);
    }
    menu.addItem(&separator(mtm));
    menu.addItem(&menu_item(mtm, "Historique…", Some(sel!(openHistory:)), ""));
    menu.addItem(&menu_item(
        mtm,
        "Couleurs et contraste…",
        Some(sel!(openColors:)),
        "",
    ));
    let count = crate::floating::count();
    if count > 0 {
        let title = if count == 1 {
            "Fermer la capture au premier plan".to_owned()
        } else {
            format!("Fermer les {count} captures au premier plan")
        };
        menu.addItem(&menu_item(mtm, &title, Some(sel!(closeFloating:)), ""));
    }
    menu.addItem(&separator(mtm));
    menu.addItem(&menu_item(
        mtm,
        "Nouveautés de NFF…",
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
