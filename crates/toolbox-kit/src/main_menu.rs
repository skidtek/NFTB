//! Menu principal minimal pour une app de barre des menus.
//!
//! Il n'est jamais affiché (pas d'icône dans le Dock), mais ses raccourcis
//! fonctionnent dans les fenêtres de l'app : ⌘, (Réglages, via l'action
//! `openSettings:` du délégué), ⌘W, ⌘X/⌘C/⌘V/⌘A, ⌘Z. Une fenêtre de travail
//! (éditeur) peut y ajouter ses propres menus le temps qu'elle est ouverte.

use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSApplication, NSEventModifierFlags, NSMenu};

use crate::menu_bar::menu_item;

pub fn install(mtm: MainThreadMarker, app_name: &str) {
    let bar = NSMenu::new(mtm);

    let app_menu = NSMenu::new(mtm);
    app_menu.addItem(&menu_item(mtm, "Réglages…", Some(sel!(openSettings:)), ","));
    app_menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
    app_menu.addItem(&menu_item(
        mtm,
        &format!("Quitter {app_name}"),
        Some(sel!(terminate:)),
        "q",
    ));
    add_submenu(mtm, &bar, app_name, &app_menu);

    let edit = NSMenu::new(mtm);
    edit.addItem(&menu_item(mtm, "Annuler", Some(sel!(undo:)), "z"));
    let redo = menu_item(mtm, "Rétablir", Some(sel!(redo:)), "z");
    redo.setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Shift);
    edit.addItem(&redo);
    edit.addItem(&menu_item(mtm, "Couper", Some(sel!(cut:)), "x"));
    edit.addItem(&menu_item(mtm, "Copier", Some(sel!(copy:)), "c"));
    edit.addItem(&menu_item(mtm, "Coller", Some(sel!(paste:)), "v"));
    edit.addItem(&menu_item(
        mtm,
        "Tout sélectionner",
        Some(sel!(selectAll:)),
        "a",
    ));
    add_submenu(mtm, &bar, "Édition", &edit);

    let window = NSMenu::new(mtm);
    window.addItem(&menu_item(mtm, "Fermer", Some(sel!(performClose:)), "w"));
    add_submenu(mtm, &bar, "Fenêtre", &window);

    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}

/// Ajoute un menu au menu principal, avant le menu Fenêtre (s'il n'y est pas déjà).
pub fn add_menu(mtm: MainThreadMarker, title: &str, menu: &NSMenu) {
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return;
    };
    if bar.indexOfItemWithTitle(&objc2_foundation::NSString::from_str(title)) >= 0 {
        return;
    }
    let item = menu_item(mtm, title, None, "");
    menu.setTitle(&objc2_foundation::NSString::from_str(title));
    item.setSubmenu(Some(menu));
    let window = bar.indexOfItemWithTitle(&objc2_foundation::NSString::from_str("Fenêtre"));
    if window >= 0 {
        bar.insertItem_atIndex(&item, window);
    } else {
        bar.addItem(&item);
    }
}

/// Retire un menu ajouté par `add_menu`.
pub fn remove_menu(mtm: MainThreadMarker, title: &str) {
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else {
        return;
    };
    let index = bar.indexOfItemWithTitle(&objc2_foundation::NSString::from_str(title));
    if index >= 0 {
        bar.removeItemAtIndex(index);
    }
}

fn add_submenu(mtm: MainThreadMarker, bar: &NSMenu, title: &str, submenu: &NSMenu) {
    let item = menu_item(mtm, title, None, "");
    submenu.setTitle(&objc2_foundation::NSString::from_str(title));
    item.setSubmenu(Some(submenu));
    bar.addItem(&item);
}
