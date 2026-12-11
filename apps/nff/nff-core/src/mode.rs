//! Les modes de NFF, chacun avec son raccourci global par défaut.

/// Modificateurs au format Carbon (ceux de `toolbox-kit::hotkey`).
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

/// Raccourci par défaut : code de touche, modificateurs Carbon, nom de la touche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultShortcut {
    pub key_code: u32,
    pub modifiers: u32,
    pub key: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Barre flottante avec tous les modes et le menu Options (⌃⇧1).
    Bar,
    Area,
    Window,
    Screen,
    /// Capture défilante : une page plus haute que la zone.
    Scroll,
    /// Capture de texte (OCR).
    Text,
    /// Pipette.
    Color,
    Measure,
    /// Rouvre la dernière capture dans l'éditeur.
    Last,
}

impl Mode {
    /// Dans l'ordre du menu et de l'onglet Raccourcis.
    pub const ALL: [Self; 9] = [
        Self::Bar,
        Self::Area,
        Self::Window,
        Self::Screen,
        Self::Scroll,
        Self::Text,
        Self::Color,
        Self::Measure,
        Self::Last,
    ];

    /// Les modes proposés dans la barre de capture (tous sauf la barre elle-même).
    pub const IN_BAR: [Self; 8] = [
        Self::Area,
        Self::Window,
        Self::Screen,
        Self::Scroll,
        Self::Text,
        Self::Color,
        Self::Measure,
        Self::Last,
    ];

    /// Identifiant stable dans le registre des raccourcis de la boîte à outils.
    pub fn id(self) -> &'static str {
        match self {
            Self::Bar => "nff.bar",
            Self::Area => "nff.capture-area",
            Self::Window => "nff.capture-window",
            Self::Screen => "nff.capture-screen",
            Self::Scroll => "nff.capture-scroll",
            Self::Text => "nff.ocr",
            Self::Color => "nff.color",
            Self::Measure => "nff.measure",
            Self::Last => "nff.last",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Bar => "Barre de capture",
            Self::Area => "Capturer une zone",
            Self::Window => "Capturer une fenêtre",
            Self::Screen => "Capturer l'écran",
            Self::Scroll => "Capture défilante",
            Self::Text => "Capturer du texte",
            Self::Color => "Pipette",
            Self::Measure => "Mesurer",
            Self::Last => "Dernière capture",
        }
    }

    /// Libellé court, sous le bouton de la barre.
    pub fn short_title(self) -> &'static str {
        match self {
            Self::Bar => "Barre",
            Self::Area => "Zone",
            Self::Window => "Fenêtre",
            Self::Screen => "Écran",
            Self::Scroll => "Défilante",
            Self::Text => "Texte",
            Self::Color => "Pipette",
            Self::Measure => "Mesure",
            Self::Last => "Dernière",
        }
    }

    /// SF Symbol du mode.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Bar => "camera.viewfinder",
            Self::Area => "rectangle.dashed",
            Self::Window => "macwindow",
            Self::Screen => "display",
            Self::Scroll => "arrow.up.and.down.text.horizontal",
            Self::Text => "text.viewfinder",
            Self::Color => "eyedropper",
            Self::Measure => "ruler",
            Self::Last => "clock.arrow.circlepath",
        }
    }

    /// Action d'URL (`nff://capture/area`…).
    pub fn action(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Area => "capture/area",
            Self::Window => "capture/window",
            Self::Screen => "capture/screen",
            Self::Scroll => "capture/scroll",
            Self::Text => "ocr",
            Self::Color => "color",
            Self::Measure => "measure",
            Self::Last => "last",
        }
    }

    /// Raccourci par défaut (spec), qui évite ⌘⇧3, ⌘⇧4 et ⌘⇧5 de macOS.
    pub fn default_shortcut(self) -> DefaultShortcut {
        let (key_code, modifiers, key) = match self {
            Self::Bar => (18, CONTROL | SHIFT, "1"),
            Self::Area => (21, CONTROL | SHIFT, "4"),
            Self::Window => (23, CONTROL | SHIFT, "5"),
            Self::Screen => (20, CONTROL | SHIFT, "3"),
            Self::Scroll => (22, CONTROL | SHIFT, "6"),
            Self::Text => (17, CONTROL | SHIFT, "T"),
            Self::Color => (8, CONTROL | OPTION, "C"),
            Self::Measure => (46, CONTROL | OPTION, "M"),
            Self::Last => (37, CONTROL | SHIFT, "L"),
        };
        DefaultShortcut {
            key_code,
            modifiers,
            key,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_actions_and_shortcuts_are_unique() {
        let ids: HashSet<_> = Mode::ALL.iter().map(|m| m.id()).collect();
        let actions: HashSet<_> = Mode::ALL.iter().map(|m| m.action()).collect();
        let combos: HashSet<_> = Mode::ALL
            .iter()
            .map(|m| {
                let s = m.default_shortcut();
                (s.key_code, s.modifiers)
            })
            .collect();
        assert_eq!(ids.len(), Mode::ALL.len());
        assert_eq!(actions.len(), Mode::ALL.len());
        assert_eq!(combos.len(), Mode::ALL.len());
        for mode in Mode::ALL {
            assert_eq!(Mode::from_id(mode.id()), Some(mode));
            assert!(mode.id().starts_with("nff."));
        }
    }

    #[test]
    fn defaults_never_take_the_macos_screenshot_shortcuts() {
        const COMMAND: u32 = 1 << 8;
        for mode in Mode::ALL {
            let s = mode.default_shortcut();
            assert_eq!(s.modifiers & COMMAND, 0, "{mode:?} utilise ⌘");
            assert_ne!(s.modifiers, 0);
        }
        assert_eq!(Mode::Bar.default_shortcut().key, "1");
    }
}
