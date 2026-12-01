//! Couleur d'accentuation : celle du système, une couleur d'accent de macOS, ou
//! une couleur au choix. Utilisée partout où une app dessine elle-même
//! (sélection, surbrillance, outil actif…). OFA peut l'imposer à toutes les apps.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSColor, NSColorSpace, NSColorWell, NSPopUpButton, NSStackView, NSView};
use objc2_foundation::{NSArray, NSRect, NSString, NSUserDefaults};

use crate::toolbox;

/// Clé de réglage, identique dans toutes les apps et dans le domaine partagé.
const KEY: &str = "accentColor";

/// Les couleurs d'accent de macOS, dans l'ordre de Réglages Système.
pub const PRESETS: [(&str, &str); 8] = [
    ("blue", "Bleu"),
    ("purple", "Violet"),
    ("pink", "Rose"),
    ("red", "Rouge"),
    ("orange", "Orange"),
    ("yellow", "Jaune"),
    ("green", "Vert"),
    ("graphite", "Graphite"),
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Accent {
    /// Celle de Réglages Système (par défaut).
    #[default]
    System,
    /// Une couleur d'accent de macOS (rang dans `PRESETS`).
    Preset(usize),
    /// Une couleur au choix, en sRGB.
    Custom(u8, u8, u8),
}

impl Accent {
    pub fn code(&self) -> String {
        match self {
            Self::System => "system".to_owned(),
            Self::Preset(i) => PRESETS.get(*i).map_or("system", |(c, _)| c).to_owned(),
            Self::Custom(r, g, b) => format!("#{r:02X}{g:02X}{b:02X}"),
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        if code == "system" {
            return Some(Self::System);
        }
        if let Some(i) = PRESETS.iter().position(|(c, _)| *c == code) {
            return Some(Self::Preset(i));
        }
        let hex = code.strip_prefix('#').filter(|h| h.len() == 6)?;
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Self::Custom(byte(0)?, byte(2)?, byte(4)?))
    }
}

/// Le choix de l'app (Système s'il n'y en a pas).
pub fn load() -> Accent {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(KEY))
        .and_then(|code| Accent::from_code(&code.to_string()))
        .unwrap_or_default()
}

pub fn save(accent: &Accent) {
    let value = NSString::from_str(&accent.code());
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe {
        NSUserDefaults::standardUserDefaults()
            .setObject_forKey(Some(&value), &NSString::from_str(KEY))
    };
}

/// Accent imposé à toutes les apps par OFA, s'il y en a un.
pub fn shared() -> Option<Accent> {
    toolbox::shared_string(KEY).and_then(|code| Accent::from_code(&code))
}

/// Impose `accent` à toutes les apps (`None` : chaque app choisit).
pub fn set_shared(accent: Option<&Accent>) {
    toolbox::set_shared_string(KEY, accent.map(Accent::code).as_deref());
}

/// L'accent à utiliser : celui imposé par OFA, sinon le choix de l'app.
pub fn effective() -> Accent {
    shared().unwrap_or_else(load)
}

/// La couleur d'un accent (celle du système suit Réglages Système en direct).
pub fn color_of(accent: &Accent) -> Retained<NSColor> {
    match accent {
        Accent::System => NSColor::controlAccentColor(),
        Accent::Preset(i) => match *i {
            0 => NSColor::systemBlueColor(),
            1 => NSColor::systemPurpleColor(),
            2 => NSColor::systemPinkColor(),
            3 => NSColor::systemRedColor(),
            4 => NSColor::systemOrangeColor(),
            5 => NSColor::systemYellowColor(),
            6 => NSColor::systemGreenColor(),
            _ => NSColor::systemGrayColor(),
        },
        Accent::Custom(r, g, b) => NSColor::colorWithSRGBRed_green_blue_alpha(
            f64::from(*r) / 255.0,
            f64::from(*g) / 255.0,
            f64::from(*b) / 255.0,
            1.0,
        ),
    }
}

/// La couleur d'accentuation en vigueur, à utiliser à la place de
/// `NSColor::controlAccentColor()`.
pub fn color() -> Retained<NSColor> {
    color_of(&effective())
}

/// Une couleur choisie dans un `NSColorWell` → accent personnalisé (sRGB).
pub fn from_well(well: &NSColorWell) -> Option<Accent> {
    let srgb = well
        .color()
        .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(Accent::Custom(
        byte(srgb.redComponent()),
        byte(srgb.greenComponent()),
        byte(srgb.blueComponent()),
    ))
}

/// Accent choisi dans le menu de `control` (rang de l'élément) ; `None` :
/// « Personnalisée », réglée par le sélecteur de couleurs.
pub fn from_popup(popup: &NSPopUpButton) -> Option<Accent> {
    match popup.indexOfSelectedItem() {
        0 => Some(Accent::System),
        i if i >= 1 && (i as usize) <= PRESETS.len() => Some(Accent::Preset(i as usize - 1)),
        _ => None,
    }
}

/// Menu « Système, Bleu… Graphite, Personnalisée » et sélecteur de couleurs,
/// réglés sur le choix de l'app ; grisés quand OFA impose un accent.
pub fn control(
    mtm: MainThreadMarker,
    target: &AnyObject,
    popup_action: Sel,
    well_action: Sel,
) -> Retained<NSView> {
    let current = effective();
    let popup =
        NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(mtm), NSRect::ZERO, false);
    let mut titles = vec!["Système".to_owned()];
    titles.extend(PRESETS.iter().map(|(_, l)| (*l).to_owned()));
    titles.push("Personnalisée".to_owned());
    for (i, title) in titles.iter().enumerate() {
        popup.addItemWithTitle(&NSString::from_str(title));
        let accent = match i {
            0 => Some(Accent::System),
            i if i <= PRESETS.len() => Some(Accent::Preset(i - 1)),
            _ => None,
        };
        if let (Some(accent), Some(item)) = (accent, popup.itemAtIndex(i as isize)) {
            item.setImage(
                crate::color::tinted_symbol("circle.fill", title, &color_of(&accent)).as_deref(),
            );
        }
    }
    popup.selectItemAtIndex(match current {
        Accent::System => 0,
        Accent::Preset(i) => i as isize + 1,
        Accent::Custom(..) => titles.len() as isize - 1,
    });
    let well = NSColorWell::new(mtm);
    well.setColor(&color_of(&current));
    // SAFETY: la cible est gardée vivante par l'app et implémente les actions.
    unsafe {
        popup.setTarget(Some(target));
        popup.setAction(Some(popup_action));
        well.setTarget(Some(target));
        well.setAction(Some(well_action));
    }
    if shared().is_some() {
        let tip = NSString::from_str(
            "Réglée pour toutes les apps dans OFA (One For All) → Réglages → Général.",
        );
        popup.setEnabled(false);
        well.setEnabled(false);
        popup.setToolTip(Some(&tip));
    }
    let row =
        NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*popup as &NSView, &*well]), mtm);
    row.setSpacing(8.0);
    Retained::into_super(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for accent in [
            Accent::System,
            Accent::Preset(0),
            Accent::Preset(7),
            Accent::Custom(255, 159, 10),
        ] {
            assert_eq!(Accent::from_code(&accent.code()), Some(accent));
        }
        assert_eq!(Accent::Custom(255, 159, 10).code(), "#FF9F0A");
        assert_eq!(Accent::from_code("#12345"), None);
        assert_eq!(Accent::from_code("teal"), None);
    }
}
