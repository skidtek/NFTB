//! Contenu du menu de la barre des menus.

use nfp_core::{APP_NAME, ItemSummary, Kind, PauseFor};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSEventModifierFlags, NSImage, NSMenu};
use objc2_foundation::NSString;
use toolbox_kit::hotkey::{Shortcut, modifiers};
use toolbox_kit::menu_bar::{info_item, menu_item, section_header, separator};

/// Longueur des aperçus dans le menu.
const PREVIEW_CHARS: usize = 48;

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

/// SF Symbol de chaque type d'élément.
pub fn kind_symbol(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "text.alignleft",
        Kind::RichText => "doc.richtext",
        Kind::Image => "photo",
        Kind::File => "doc",
        Kind::Link => "link",
        Kind::Color => "paintpalette",
    }
}

/// « il y a 3 min ».
pub fn ago(timestamp: i64, now: i64) -> String {
    match (now - timestamp).max(0) {
        s if s < 60 => "à l'instant".to_owned(),
        s if s < 3_600 => format!("il y a {} min", s / 60),
        s if s < 86_400 => format!("il y a {} h", s / 3_600),
        s => format!("il y a {} j", s / 86_400),
    }
}

/// Menu de la barre des menus : ouvrir l'historique, derniers éléments (un clic
/// les colle, ⌥-clic en texte brut), pause, vider, Réglages, Quitter.
/// `count` vaut `None` si la base n'a pas pu être ouverte ; `pause` : texte de la
/// pause en cours.
pub fn fill(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    count: Option<i64>,
    recent: &[ItemSummary],
    now: i64,
    shortcut: Option<&Shortcut>,
    pause: Option<&str>,
) {
    menu.removeAllItems();
    // Le même raccourci que le raccourci global (personnalisable, ou aucun).
    let open = menu_item(
        mtm,
        "Ouvrir l'historique",
        Some(sel!(openHistory:)),
        &shortcut.map(Shortcut::menu_key).unwrap_or_default(),
    );
    if let Some(shortcut) = shortcut {
        open.setKeyEquivalentModifierMask(menu_modifiers(shortcut));
    }
    menu.addItem(&open);
    menu.addItem(&separator(mtm));
    match count {
        None => menu.addItem(&info_item(mtm, "Historique indisponible")),
        Some(0) => menu.addItem(&info_item(mtm, "Historique vide : copiez quelque chose")),
        Some(n) => {
            let plural = if n > 1 { "s" } else { "" };
            menu.addItem(&section_header(
                mtm,
                &format!("{n} élément{plural} dans l'historique"),
            ));
            for item in recent {
                let (paste, plain) = recent_items(mtm, item, now);
                menu.addItem(&paste);
                menu.addItem(&plain);
            }
        }
    }
    menu.addItem(&separator(mtm));
    match pause {
        Some(text) => {
            menu.addItem(&info_item(mtm, text));
            menu.addItem(&menu_item(
                mtm,
                "Reprendre la capture",
                Some(sel!(resumeCapture:)),
                "",
            ));
        }
        None => {
            let parent = menu_item(mtm, "Mettre en pause", None, "");
            let submenu = NSMenu::new(mtm);
            for (index, duration) in PauseFor::ALL.iter().enumerate() {
                let item = menu_item(mtm, &duration.label(), Some(sel!(pauseCapture:)), "");
                item.setTag(index as isize);
                submenu.addItem(&item);
            }
            parent.setSubmenu(Some(&submenu));
            menu.addItem(&parent);
        }
    }
    let clear = menu_item(mtm, "Vider l'historique…", Some(sel!(clearHistory:)), "");
    clear.setEnabled(count.is_some_and(|n| n > 0));
    menu.addItem(&clear);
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
        &format!("Quitter {APP_NAME}"),
        Some(sel!(terminate:)),
        "q",
    ));
}

/// « Rapport final… — Safari, il y a 3 min » avec l'icône du type : un clic le
/// colle dans l'app active ; avec ⌥, son double « en texte brut » le remplace.
fn recent_items(
    mtm: MainThreadMarker,
    item: &ItemSummary,
    now: i64,
) -> (
    objc2::rc::Retained<objc2_app_kit::NSMenuItem>,
    objc2::rc::Retained<objc2_app_kit::NSMenuItem>,
) {
    let preview: String = item
        .preview
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut short: String = preview.chars().take(PREVIEW_CHARS).collect();
    if preview.chars().count() > PREVIEW_CHARS {
        short.push('…');
    }
    if short.is_empty() {
        short = item.kind.label().to_owned();
    }
    let source = item.source_name.as_deref().unwrap_or("?");
    let title = format!("{short}  —  {source}, {}", ago(item.last_copied_at, now));
    let paste = menu_item(mtm, &title, Some(sel!(pasteRecent:)), "");
    let plain = menu_item(
        mtm,
        &format!("{short}  —  autre format (⌥)"),
        Some(sel!(pasteRecentAlternate:)),
        "",
    );
    plain.setKeyEquivalentModifierMask(NSEventModifierFlags::Option);
    plain.setAlternate(true);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(kind_symbol(item.kind)),
        Some(&NSString::from_str(item.kind.label())),
    );
    for entry in [&paste, &plain] {
        entry.setTag(item.id as isize);
        entry.setImage(image.as_deref());
    }
    (paste, plain)
}
