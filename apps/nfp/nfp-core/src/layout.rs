//! Disposition des deux barres du bandeau (onglets des tableaux, recherche et
//! filtres), choisie par l'utilisateur en mode édition.

/// Une des deux barres.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    /// Onglets : Historique et tableaux.
    Tabs,
    /// Recherche, filtres de type et d'app.
    Search,
}

impl Bar {
    pub fn code(self) -> &'static str {
        match self {
            Self::Tabs => "tabs",
            Self::Search => "search",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        [Self::Tabs, Self::Search]
            .into_iter()
            .find(|b| b.code() == code)
    }

    fn other(self) -> Self {
        match self {
            Self::Tabs => Self::Search,
            Self::Search => Self::Tabs,
        }
    }
}

/// Où une barre a été déposée sur l'autre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    Above,
    Below,
}

impl Zone {
    /// Zone d'un point dans un rectangle `width × height`, origine en bas à gauche
    /// (repère AppKit) : les quarts gauche et droit donnent « à côté », le reste
    /// « au-dessus » ou « en dessous » selon la moitié.
    pub fn at(x: f64, y: f64, width: f64, height: f64) -> Self {
        if x < width * 0.25 {
            Self::Left
        } else if x > width * 0.75 {
            Self::Right
        } else if y > height / 2.0 {
            Self::Above
        } else {
            Self::Below
        }
    }
}

/// Les quatre dispositions possibles des deux barres.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarLayout {
    /// Empilées, onglets en haut (par défaut).
    #[default]
    TabsAbove,
    /// Empilées, recherche en haut.
    SearchAbove,
    /// Côte à côte, onglets à gauche.
    TabsLeft,
    /// Côte à côte, recherche à gauche.
    SearchLeft,
}

impl BarLayout {
    pub const ALL: [Self; 4] = [
        Self::TabsAbove,
        Self::SearchAbove,
        Self::TabsLeft,
        Self::SearchLeft,
    ];

    /// Code stocké dans les réglages (`panelLayout`).
    pub fn code(self) -> &'static str {
        match self {
            Self::TabsAbove => "tabs-above",
            Self::SearchAbove => "search-above",
            Self::TabsLeft => "tabs-left",
            Self::SearchLeft => "search-left",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Libellé du menu « Disposition ».
    pub fn label(self) -> &'static str {
        match self {
            Self::TabsAbove => "Empilées, onglets en haut",
            Self::SearchAbove => "Empilées, recherche en haut",
            Self::TabsLeft => "Côte à côte, onglets à gauche",
            Self::SearchLeft => "Côte à côte, recherche à gauche",
        }
    }

    pub fn side_by_side(self) -> bool {
        matches!(self, Self::TabsLeft | Self::SearchLeft)
    }

    /// La barre placée en premier (en haut, ou à gauche).
    pub fn first(self) -> Bar {
        match self {
            Self::TabsAbove | Self::TabsLeft => Bar::Tabs,
            Self::SearchAbove | Self::SearchLeft => Bar::Search,
        }
    }

    /// Disposition obtenue en déposant `dragged` dans la `zone` de l'autre barre.
    /// `None` si la barre est déposée sur elle-même.
    pub fn after_drop(dragged: Bar, target: Bar, zone: Zone) -> Option<Self> {
        if dragged == target {
            return None;
        }
        let dragged_first = matches!(zone, Zone::Left | Zone::Above);
        let first = if dragged_first {
            dragged
        } else {
            dragged.other()
        };
        let side = matches!(zone, Zone::Left | Zone::Right);
        Some(match (side, first) {
            (false, Bar::Tabs) => Self::TabsAbove,
            (false, Bar::Search) => Self::SearchAbove,
            (true, Bar::Tabs) => Self::TabsLeft,
            (true, Bar::Search) => Self::SearchLeft,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_the_search_bar_on_the_tabs() {
        use BarLayout::*;
        let drop = |zone| BarLayout::after_drop(Bar::Search, Bar::Tabs, zone);
        assert_eq!(drop(Zone::Left), Some(SearchLeft));
        assert_eq!(drop(Zone::Right), Some(TabsLeft));
        assert_eq!(drop(Zone::Above), Some(SearchAbove));
        assert_eq!(drop(Zone::Below), Some(TabsAbove));
    }

    #[test]
    fn dropping_the_tabs_on_the_search_bar() {
        use BarLayout::*;
        let drop = |zone| BarLayout::after_drop(Bar::Tabs, Bar::Search, zone);
        assert_eq!(drop(Zone::Left), Some(TabsLeft));
        assert_eq!(drop(Zone::Right), Some(SearchLeft));
        assert_eq!(drop(Zone::Above), Some(TabsAbove));
        assert_eq!(drop(Zone::Below), Some(SearchAbove));
    }

    #[test]
    fn dropping_a_bar_on_itself_changes_nothing() {
        assert_eq!(
            BarLayout::after_drop(Bar::Tabs, Bar::Tabs, Zone::Left),
            None
        );
    }

    #[test]
    fn zones_of_a_bar() {
        // Barre de 800 × 40, origine en bas à gauche.
        assert_eq!(Zone::at(50.0, 20.0, 800.0, 40.0), Zone::Left);
        assert_eq!(Zone::at(750.0, 20.0, 800.0, 40.0), Zone::Right);
        assert_eq!(Zone::at(400.0, 35.0, 800.0, 40.0), Zone::Above);
        assert_eq!(Zone::at(400.0, 5.0, 800.0, 40.0), Zone::Below);
    }

    #[test]
    fn codes_round_trip_and_default() {
        for layout in BarLayout::ALL {
            assert_eq!(BarLayout::from_code(layout.code()), Some(layout));
        }
        assert_eq!(BarLayout::default(), BarLayout::TabsAbove);
        assert_eq!(BarLayout::from_code("??"), None);
        assert!(BarLayout::TabsLeft.side_by_side());
        assert_eq!(BarLayout::SearchAbove.first(), Bar::Search);
        assert_eq!(Bar::from_code("tabs"), Some(Bar::Tabs));
    }
}
