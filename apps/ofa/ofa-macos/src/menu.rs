//! Contenu du menu de la barre des menus.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, sel};
use objc2_app_kit::{
    NSColor, NSControlStateValueOff, NSControlStateValueOn, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSMenu, NSMenuItem,
};
use objc2_foundation::{
    NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString, NSString,
};
use ofa_core::actions::{self, Action, MenuEntry};
use ofa_core::state::{self, Entry, ToolState};
use ofa_core::{CATALOG, FULL_NAME};
use toolbox_kit::menu_bar::{info_item, menu_item, section_header, separator};

use crate::tools;

/// Un morceau de texte avec sa police et sa couleur.
fn run(text: &str, font: &NSFont, color: &NSColor) -> Retained<NSAttributedString> {
    // SAFETY: constantes AppKit fournies par le système.
    let keys: [&NSAttributedStringKey; 2] =
        unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &values);
    // SAFETY: dictionnaire d'attributs aux types attendus (police, couleur).
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attributes),
        )
    }
}

/// « Never Forget a Paste » puis, en dessous, « ● En marche » : pastille verte en
/// marche, grise à l'arrêt.
fn tool_title(entry: &Entry) -> Retained<NSAttributedString> {
    let title = NSMutableAttributedString::new();
    let name_font = NSFont::menuFontOfSize(0.0);
    let small = NSFont::menuFontOfSize(NSFont::smallSystemFontSize());
    let dot = match entry.state {
        ToolState::Running => NSColor::systemGreenColor(),
        _ => NSColor::systemGrayColor(),
    };
    title.appendAttributedString(&run(
        entry.tool.full_name,
        &name_font,
        &NSColor::labelColor(),
    ));
    title.appendAttributedString(&run("\n● ", &small, &dot));
    let mut detail = entry.state.label().to_owned();
    if let Some(status) = tools::status(entry) {
        detail = format!("{detail} · {status}");
    }
    title.appendAttributedString(&run(&detail, &small, &NSColor::secondaryLabelColor()));
    Retained::into_super(title)
}

/// Remplit le menu : en-tête, outils installés, outils à découvrir, Quitter.
/// `show_status` : état de la case « Afficher l'état à côté de l'icône ».
pub fn fill(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    entries: &[Entry],
    version: &str,
    show_status: bool,
    show_undiscovered: bool,
    updates: usize,
) {
    menu.removeAllItems();
    menu.addItem(&section_header(mtm, &format!("{FULL_NAME}  {version}")));
    menu.addItem(&menu_item(
        mtm,
        &format!("Ouvrir {FULL_NAME}…"),
        Some(sel!(openWindow:)),
        "o",
    ));
    if updates > 0 {
        let text = if updates == 1 {
            "1 mise à jour disponible".to_owned()
        } else {
            format!("{updates} mises à jour disponibles")
        };
        let item = menu_item(mtm, &text, Some(sel!(openWindow:)), "");
        item.setImage(
            objc2_app_kit::NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str("arrow.down.circle"),
                Some(&NSString::from_str("Mise à jour")),
            )
            .as_deref(),
        );
        menu.addItem(&item);
    }
    menu.addItem(&separator(mtm));
    let (installed, undiscovered) = state::split(entries);
    if installed.is_empty() {
        menu.addItem(&info_item(mtm, "Aucun outil installé"));
    }
    for entry in &installed {
        menu.addItem(&tool_item(mtm, entry));
    }
    if show_undiscovered && !undiscovered.is_empty() {
        menu.addItem(&separator(mtm));
        menu.addItem(&section_header(mtm, "À découvrir"));
        for entry in &undiscovered {
            let item = info_item(mtm, entry.tool.full_name);
            item.setSubtitle(Some(&NSString::from_str(entry.tool.summary)));
            menu.addItem(&item);
        }
    }
    menu.addItem(&separator(mtm));
    let status = menu_item(
        mtm,
        "Afficher l'état à côté de l'icône",
        Some(sel!(toggleStatusInMenuBar:)),
        "",
    );
    status.setState(if show_status {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    status.setToolTip(Some(&NSString::from_str(
        "Montre l'état d'un outil regroupé (ex. « dans 12 min ») à côté de l'icône d'OFA.",
    )));
    menu.addItem(&status);
    menu.addItem(&separator(mtm));
    menu.addItem(&menu_item(
        mtm,
        "Nouveautés d'OFA…",
        Some(sel!(openWhatsNew:)),
        "",
    ));
    menu.addItem(&menu_item(
        mtm,
        "Réglages d'OFA…",
        Some(sel!(openSettings:)),
        ",",
    ));
    menu.addItem(&menu_item(
        mtm,
        &format!("Quitter {FULL_NAME}"),
        Some(sel!(terminate:)),
        "q",
    ));
}

/// Une action rapide : un clic ouvre son URL (validée à la lecture du plist).
fn action_item(mtm: MainThreadMarker, action: &Action, index: isize) -> Retained<NSMenuItem> {
    let item = menu_item(mtm, &action.title, Some(sel!(runToolAction:)), "");
    item.setTag(index);
    let url = NSString::from_str(&action.url);
    // SAFETY: un NSString, gardé par l'élément de menu.
    unsafe { item.setRepresentedObject(Some(&url)) };
    item
}

/// Un outil installé et son sous-menu : Réglages…, ses actions rapides, puis
/// Lancer ou Quitter.
fn tool_item(mtm: MainThreadMarker, entry: &Entry) -> Retained<NSMenuItem> {
    let item = menu_item(mtm, entry.tool.full_name, None, "");
    item.setAttributedTitle(Some(&tool_title(entry)));
    item.setImage(tools::icon(entry.tool.bundle_id).as_deref());
    let index = CATALOG
        .iter()
        .position(|t| t.bundle_id == entry.tool.bundle_id)
        .unwrap_or(0) as isize;

    let submenu = NSMenu::new(mtm);
    let settings = menu_item(mtm, "Réglages…", Some(sel!(openToolSettings:)), "");
    settings.setTag(index);
    submenu.addItem(&settings);
    let actions = tools::actions(entry.tool);
    if !actions.is_empty() {
        submenu.addItem(&separator(mtm));
    }
    for entry in actions::arrange(&actions) {
        match entry {
            MenuEntry::Action(action) => submenu.addItem(&action_item(mtm, &action, index)),
            MenuEntry::Group { title, actions } => {
                let parent = menu_item(mtm, &title, None, "");
                let group = NSMenu::new(mtm);
                for action in &actions {
                    group.addItem(&action_item(mtm, action, index));
                }
                parent.setSubmenu(Some(&group));
                submenu.addItem(&parent);
            }
        }
    }
    submenu.addItem(&separator(mtm));
    let icon = menu_item(
        mtm,
        "Icône séparée dans la barre des menus",
        Some(sel!(toggleToolIcon:)),
        "",
    );
    icon.setTag(index);
    icon.setState(if tools::icon_visible(entry.tool) {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    submenu.addItem(&icon);
    submenu.addItem(&separator(mtm));
    let (title, action) = match entry.state {
        ToolState::Running => (format!("Quitter {}", entry.tool.initials), sel!(quitTool:)),
        _ => (format!("Lancer {}", entry.tool.initials), sel!(launchTool:)),
    };
    let toggle = menu_item(mtm, &title, Some(action), "");
    toggle.setTag(index);
    submenu.addItem(&toggle);
    item.setSubmenu(Some(&submenu));
    item
}
