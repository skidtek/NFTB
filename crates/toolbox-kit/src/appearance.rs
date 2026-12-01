//! Apparence de l'app : celle du système, ou toujours claire, ou toujours sombre.
//!
//! Réglage commun à toutes les apps de la boîte à outils (clé `appearance`).
//! OFA peut imposer une apparence à toutes les apps (domaine partagé) : elle
//! l'emporte alors sur le choix de chaque app.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSSegmentSwitchTracking, NSSegmentedControl,
};
use objc2_foundation::{NSArray, NSString, NSUserDefaults};

/// Clé de réglage, identique dans toutes les apps.
const KEY: &str = "appearance";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    /// Suit le réglage de macOS (par défaut).
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Dans l'ordre du contrôle segmenté.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn code(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.code() == code)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Système",
            Self::Light => "Clair",
            Self::Dark => "Sombre",
        }
    }

    fn index(self) -> isize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0) as isize
    }

    /// Le choix correspondant au segment `index`.
    pub fn at(index: isize) -> Self {
        usize::try_from(index)
            .ok()
            .and_then(|i| Self::ALL.get(i).copied())
            .unwrap_or_default()
    }
}

/// Le choix enregistré (Système s'il n'y en a pas).
pub fn load() -> Appearance {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(KEY))
        .and_then(|code| Appearance::from_code(&code.to_string()))
        .unwrap_or_default()
}

pub fn save(appearance: Appearance) {
    let value = NSString::from_str(appearance.code());
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe {
        NSUserDefaults::standardUserDefaults()
            .setObject_forKey(Some(&value), &NSString::from_str(KEY))
    };
}

/// Apparence imposée à toutes les apps par OFA, s'il y en a une.
pub fn shared() -> Option<Appearance> {
    crate::toolbox::appearance_code().and_then(|code| Appearance::from_code(&code))
}

/// Impose `appearance` à toutes les apps (`None` : chaque app choisit).
pub fn set_shared(appearance: Option<Appearance>) {
    crate::toolbox::set_appearance_code(appearance.map(Appearance::code));
}

/// L'apparence à appliquer : celle imposée par OFA, sinon le choix de l'app.
pub fn effective() -> Appearance {
    shared().unwrap_or_else(load)
}

/// Applique le choix à toute l'app : fenêtres, panneaux, menus, alertes.
pub fn apply(mtm: MainThreadMarker, appearance: Appearance) {
    // SAFETY: constantes d'apparence fournies par AppKit.
    let chosen = unsafe {
        match appearance {
            Appearance::System => None,
            Appearance::Light => NSAppearance::appearanceNamed(NSAppearanceNameAqua),
            Appearance::Dark => NSAppearance::appearanceNamed(NSAppearanceNameDarkAqua),
        }
    };
    NSApplication::sharedApplication(mtm).setAppearance(chosen.as_deref());
}

/// Contrôle segmenté « Système | Clair | Sombre », réglé sur `current`.
pub fn control(
    mtm: MainThreadMarker,
    current: Appearance,
    target: &AnyObject,
    action: Sel,
) -> Retained<NSSegmentedControl> {
    let labels: Vec<Retained<NSString>> = Appearance::ALL
        .iter()
        .map(|a| NSString::from_str(a.label()))
        .collect();
    // SAFETY: la cible est gardée vivante par l'app et implémente `action`.
    let control = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&labels),
            NSSegmentSwitchTracking::SelectOne,
            Some(target),
            Some(action),
            mtm,
        )
    };
    control.setSelectedSegment(current.index());
    // Imposée par OFA : le choix de l'app ne compte plus, on le dit.
    if let Some(imposed) = shared() {
        control.setSelectedSegment(imposed.index());
        control.setEnabled(false);
        control.setToolTip(Some(&NSString::from_str(
            "Réglée pour toutes les apps dans OFA (One For All) → Réglages → Général.",
        )));
    }
    control
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_labels_and_segments() {
        for appearance in Appearance::ALL {
            assert_eq!(Appearance::from_code(appearance.code()), Some(appearance));
            assert_eq!(Appearance::at(appearance.index()), appearance);
        }
        assert_eq!(Appearance::default(), Appearance::System);
        assert_eq!(Appearance::at(-1), Appearance::System);
        assert_eq!(Appearance::at(7), Appearance::System);
        assert_eq!(Appearance::Dark.label(), "Sombre");
    }
}
