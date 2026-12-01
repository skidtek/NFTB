//! Icône de barre des menus et construction de menus `NSMenu` standard.

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::NSString;

/// Une icône dans la barre des menus, dessinée avec un SF Symbol « template »
/// (elle suit donc automatiquement le mode clair/sombre).
///
/// L'icône disparaît quand cette valeur est détruite : gardez-la vivante.
pub struct MenuBarIcon {
    item: Retained<NSStatusItem>,
    mtm: MainThreadMarker,
}

impl MenuBarIcon {
    /// Crée l'icône. `symbol` est le nom d'un SF Symbol (ex. `calendar.badge.clock`),
    /// `label` sert de description VoiceOver et d'info-bulle.
    pub fn new(mtm: MainThreadMarker, symbol: &str, label: &str) -> Self {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let icon = Self { item, mtm };
        icon.set_symbol(symbol, label);
        icon
    }

    /// Change le symbole affiché (ex. état d'avertissement) et sa description.
    pub fn set_symbol(&self, symbol: &str, label: &str) {
        let Some(button) = self.item.button(self.mtm) else {
            return;
        };
        let label = NSString::from_str(label);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&label),
        );
        // Rendu par défaut : un symbole de 13 pt aux traits fins, à cheval sur deux
        // pixels sur un écran 1× (gris et flou). En 15 pt « medium », taille
        // arrondie au point, il est net et blanc comme les autres icônes.
        // SAFETY: constante AppKit fournie par le système.
        let config = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
            15.0,
            unsafe { objc2_app_kit::NSFontWeightMedium },
        );
        let image = image.map(|i| i.imageWithSymbolConfiguration(&config).unwrap_or(i));
        match image {
            Some(image) => {
                let size = image.size();
                image.setSize(objc2_foundation::NSSize::new(
                    size.width.round(),
                    size.height.round(),
                ));
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            // Symbole inconnu sur ce système : un texte plutôt qu'une icône vide.
            None => button.setTitle(&label),
        }
        button.setToolTip(Some(&label));
    }

    /// Attache le menu affiché au clic sur l'icône.
    pub fn set_menu(&self, menu: &NSMenu) {
        self.item.setMenu(Some(menu));
    }

    /// Texte court à droite de l'icône (ex. « dans 12 min ») ; `None` pour l'icône seule.
    pub fn set_title(&self, title: Option<&str>) {
        if let Some(button) = self.item.button(self.mtm) {
            button.setTitle(&NSString::from_str(title.unwrap_or("")));
        }
    }

    /// Estompe l'icône (ex. capture en pause) ou lui rend son aspect normal.
    pub fn set_dimmed(&self, dimmed: bool) {
        if let Some(button) = self.item.button(self.mtm) {
            button.setAppearsDisabled(dimmed);
        }
    }

    /// Affiche ou masque l'icône sans la détruire.
    pub fn set_visible(&self, visible: bool) {
        self.item.setVisible(visible);
    }
}

/// Un élément de menu. `action` est envoyé au premier répondeur (cible nulle),
/// `key` est le raccourci (ex. `"q"` pour ⌘Q, `""` pour aucun).
pub fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: `action` est un sélecteur valide ; la cible nulle délègue l'envoi à la
    // chaîne des répondeurs d'AppKit, qui ignore les sélecteurs que personne ne gère.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    }
}

/// Un élément de menu grisé, purement informatif.
pub fn info_item(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    let item = menu_item(mtm, title, None, "");
    item.setEnabled(false);
    item
}

/// Un titre de section de menu (style macOS 14+).
pub fn section_header(mtm: MainThreadMarker, title: &str) -> Retained<NSMenuItem> {
    NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(title), mtm)
}

/// Un séparateur de menu standard.
pub fn separator(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    NSMenuItem::separatorItem(mtm)
}
