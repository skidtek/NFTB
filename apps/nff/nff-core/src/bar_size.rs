//! Taille de la barre de capture (⌃⇧1), au choix : Fine, Standard ou XL.

/// Mesures d'une taille de barre, en points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarMetrics {
    pub button_width: f64,
    pub button_height: f64,
    pub symbol_size: f64,
    /// Nom du mode sous l'icône.
    pub labels: bool,
    pub spacing: f64,
    /// Écart de part et d'autre d'un séparateur.
    pub group_gap: f64,
    pub divider_height: f64,
    pub inset_x: f64,
    pub inset_y: f64,
    pub corner_radius: f64,
    /// Taille du texte des boutons Options et Capturer.
    pub text_size: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarSize {
    /// Compacte et discrète, icônes seules.
    Fine,
    /// Aux dimensions de la barre de ⌘⇧5 (défaut).
    #[default]
    Standard,
    /// Grande et lisible, le nom sous chaque icône.
    Xl,
}

impl BarSize {
    pub const ALL: [Self; 3] = [Self::Fine, Self::Standard, Self::Xl];

    pub fn code(self) -> &'static str {
        match self {
            Self::Fine => "fine",
            Self::Standard => "standard",
            Self::Xl => "xl",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.code() == code)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fine => "Fine",
            Self::Standard => "Standard",
            Self::Xl => "XL",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(1)
    }

    pub fn metrics(self) -> BarMetrics {
        match self {
            Self::Fine => BarMetrics {
                button_width: 28.0,
                button_height: 24.0,
                symbol_size: 13.0,
                labels: false,
                spacing: 2.0,
                group_gap: 6.0,
                divider_height: 16.0,
                inset_x: 8.0,
                inset_y: 7.0,
                corner_radius: 11.0,
                text_size: 11.0,
            },
            Self::Standard => BarMetrics {
                button_width: 36.0,
                button_height: 30.0,
                symbol_size: 16.0,
                labels: false,
                spacing: 4.0,
                group_gap: 10.0,
                divider_height: 22.0,
                inset_x: 11.0,
                inset_y: 11.0,
                corner_radius: 14.0,
                text_size: 13.0,
            },
            Self::Xl => BarMetrics {
                button_width: 46.0,
                button_height: 38.0,
                symbol_size: 20.0,
                labels: true,
                spacing: 6.0,
                group_gap: 14.0,
                divider_height: 46.0,
                inset_x: 14.0,
                inset_y: 10.0,
                corner_radius: 18.0,
                text_size: 15.0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_growing_sizes() {
        for size in BarSize::ALL {
            assert_eq!(BarSize::from_code(size.code()), size);
        }
        assert_eq!(BarSize::from_code("?"), BarSize::Standard);
        let [fine, standard, xl] = BarSize::ALL.map(BarSize::metrics);
        assert!(
            fine.button_height < standard.button_height
                && standard.button_height < xl.button_height
        );
        assert!(fine.symbol_size < standard.symbol_size && standard.symbol_size < xl.symbol_size);
        assert!(xl.labels && !standard.labels && !fine.labels);
    }
}
