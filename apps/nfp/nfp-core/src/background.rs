//! Fond du bandeau d'historique, derrière les cartes.

/// Ce qu'on voit derrière les cartes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelBackground {
    /// Verre dépoli du système (par défaut).
    #[default]
    Frosted,
    /// Verre clair : l'arrière-plan se devine nettement.
    Clear,
    /// Aucun fond : les cartes flottent sur l'écran.
    None,
}

impl PanelBackground {
    pub const ALL: [Self; 3] = [Self::Frosted, Self::Clear, Self::None];

    /// Code stocké dans les réglages (`panelBackground`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Frosted => "frosted",
            Self::Clear => "clear",
            Self::None => "none",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.code() == code)
    }

    /// Libellé du menu « Fond du bandeau ».
    pub fn label(self) -> &'static str {
        match self {
            Self::Frosted => "Verre dépoli",
            Self::Clear => "Verre clair",
            Self::None => "Transparent",
        }
    }

    /// Opacité des cartes : plus forte quand moins de verre les sépare de l'écran,
    /// pour que leur texte reste lisible sur n'importe quelle fenêtre.
    pub fn card_opacity(self) -> f64 {
        match self {
            Self::Frosted => 0.72,
            Self::Clear => 0.92,
            Self::None => 0.96,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for background in PanelBackground::ALL {
            assert_eq!(
                PanelBackground::from_code(background.code()),
                Some(background)
            );
        }
        assert_eq!(PanelBackground::from_code("inconnu"), None);
    }

    #[test]
    fn less_glass_means_more_opaque_cards() {
        let opacities = PanelBackground::ALL.map(PanelBackground::card_opacity);
        assert!(opacities.is_sorted());
    }
}
