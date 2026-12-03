//! Palettes de couleurs nommées (HEX sRGB), avec leur export JSON.

use serde::{Deserialize, Serialize};

use crate::color::Rgb;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    pub name: String,
    /// `#FF9F0A`…, dans l'ordre d'ajout.
    pub colors: Vec<String>,
}

/// Toutes les palettes de l'utilisateur.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palettes {
    pub list: Vec<Palette>,
}

impl Palettes {
    pub fn from_json(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Un nom propre et libre : « Palette », « Palette 2 »…
    pub fn free_name(&self, wanted: &str) -> String {
        self.free_name_except(wanted, None)
    }

    /// `own` : la palette qu'on renomme (son nom actuel lui reste permis).
    fn free_name_except(&self, wanted: &str, own: Option<usize>) -> String {
        let base = match wanted.trim() {
            "" => "Palette",
            name => name,
        };
        let taken = |name: &str| {
            self.list
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != own && p.name == name)
        };
        if !taken(base) {
            return base.to_owned();
        }
        (2..)
            .map(|n| format!("{base} {n}"))
            .find(|name| !taken(name))
            .unwrap_or_else(|| base.to_owned())
    }

    /// Crée une palette ; rend son rang.
    pub fn create(&mut self, name: &str) -> usize {
        let name = self.free_name(name);
        self.list.push(Palette {
            name,
            colors: Vec::new(),
        });
        self.list.len() - 1
    }

    pub fn rename(&mut self, index: usize, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.list.get(index).is_none_or(|p| p.name == name) {
            return;
        }
        let name = self.free_name_except(name, Some(index));
        if let Some(palette) = self.list.get_mut(index) {
            palette.name = name;
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
        }
    }

    /// Ajoute une couleur (une seule fois). Faux si elle est invalide ou déjà là.
    pub fn add_color(&mut self, index: usize, hex: &str) -> bool {
        let (Some(palette), Some(rgb)) = (self.list.get_mut(index), Rgb::from_hex(hex)) else {
            return false;
        };
        let hex = rgb.hex();
        if palette.colors.contains(&hex) {
            return false;
        }
        palette.colors.push(hex);
        true
    }

    pub fn remove_color(&mut self, index: usize, color: usize) {
        if let Some(palette) = self.list.get_mut(index)
            && color < palette.colors.len()
        {
            palette.colors.remove(color);
        }
    }
}

impl Palette {
    /// Le fichier JSON d'une palette seule.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_round_trip_with_unique_names() {
        let mut palettes = Palettes::default();
        assert_eq!(palettes.create("Marque"), 0);
        palettes.create("Marque");
        palettes.create("  ");
        let names: Vec<_> = palettes.list.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Marque", "Marque 2", "Palette"]);
        palettes.rename(1, "Marque");
        assert_eq!(palettes.list[1].name, "Marque 2", "nom déjà pris");
        palettes.rename(1, "Site");
        palettes.rename(1, "   ");
        assert_eq!(palettes.list[1].name, "Site");
        assert_eq!(Palettes::from_json(&palettes.to_json()), Some(palettes));
        assert_eq!(Palettes::from_json("{"), None);
    }

    #[test]
    fn colors_are_valid_and_unique() {
        let mut palettes = Palettes::default();
        let i = palettes.create("A");
        assert!(palettes.add_color(i, "#ff9f0a"));
        assert!(!palettes.add_color(i, "#FF9F0A"), "déjà là");
        assert!(!palettes.add_color(i, "orange"));
        assert!(!palettes.add_color(9, "#000000"));
        assert!(palettes.list[i].to_json().contains("#FF9F0A"));
        palettes.remove_color(i, 5);
        palettes.remove_color(i, 0);
        assert!(palettes.list[i].colors.is_empty());
        palettes.remove(9);
        palettes.remove(i);
        assert!(palettes.list.is_empty());
    }
}
