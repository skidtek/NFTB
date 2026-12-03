//! Sortie d'une capture : où l'enregistrer, et quoi faire juste après
//! (menu Options de la barre de capture, partagé avec les Réglages).

/// Dossier d'enregistrement (spec : `saveFolder`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SaveFolder {
    Desktop,
    /// `~/Pictures/NFF` (défaut).
    #[default]
    PicturesNff,
    Documents,
    /// Un autre dossier, choisi par l'utilisateur (chemin absolu).
    Custom(String),
}

impl SaveFolder {
    /// Les choix fixes du menu, dans l'ordre.
    pub const PRESETS: [Self; 3] = [Self::Desktop, Self::PicturesNff, Self::Documents];

    pub fn code(&self) -> String {
        match self {
            Self::Desktop => "desktop".to_owned(),
            Self::PicturesNff => "pictures".to_owned(),
            Self::Documents => "documents".to_owned(),
            Self::Custom(path) => path.clone(),
        }
    }

    /// Un chemin absolu devient un dossier personnalisé ; un code inconnu, le défaut.
    pub fn from_code(code: &str) -> Self {
        match code {
            "desktop" => Self::Desktop,
            "pictures" => Self::PicturesNff,
            "documents" => Self::Documents,
            path if path.starts_with('/') => Self::Custom(path.to_owned()),
            _ => Self::default(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Desktop => "Bureau".to_owned(),
            Self::PicturesNff => "Images ▸ NFF".to_owned(),
            Self::Documents => "Documents".to_owned(),
            Self::Custom(path) => path
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(path)
                .to_owned(),
        }
    }

    /// Chemin absolu, à partir du dossier personnel.
    pub fn path(&self, home: &str) -> String {
        let home = home.trim_end_matches('/');
        match self {
            Self::Desktop => format!("{home}/Desktop"),
            Self::PicturesNff => format!("{home}/Pictures/NFF"),
            Self::Documents => format!("{home}/Documents"),
            Self::Custom(path) => path.clone(),
        }
    }
}

/// Ce qui suit une capture (spec : `afterCapture`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AfterCapture {
    #[default]
    Thumbnail,
    Copy,
    Save,
    Editor,
    /// Épingler dans l'historique (jamais effacée).
    Pin,
    /// Garder au-dessus des autres fenêtres.
    Float,
    /// Envoyer au service de partage choisi (`shareService`).
    Share,
}

impl AfterCapture {
    /// Les choix du menu (« Partager vers ▸ » est un sous-menu à part).
    pub const MENU: [Self; 6] = [
        Self::Thumbnail,
        Self::Copy,
        Self::Save,
        Self::Editor,
        Self::Pin,
        Self::Float,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Thumbnail => "thumbnail",
            Self::Copy => "copy",
            Self::Save => "save",
            Self::Editor => "editor",
            Self::Pin => "pin",
            Self::Float => "float",
            Self::Share => "share",
        }
    }

    pub fn from_code(code: &str) -> Self {
        [
            Self::Thumbnail,
            Self::Copy,
            Self::Save,
            Self::Editor,
            Self::Pin,
            Self::Float,
            Self::Share,
        ]
        .into_iter()
        .find(|a| a.code() == code)
        .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Thumbnail => "Afficher la vignette",
            Self::Copy => "Copier dans le presse-papiers",
            Self::Save => "Enregistrer directement",
            Self::Editor => "Ouvrir l'éditeur",
            Self::Pin => "Épingler dans l'historique",
            Self::Float => "Garder au premier plan",
            Self::Share => "Partager",
        }
    }
}

/// Résolution de l'image produite (spec : `exportScale`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportScale {
    /// Un pixel par point : plus léger, moins fin sur Retina.
    One,
    /// La résolution de l'écran (2× sur Retina). Défaut.
    #[default]
    Two,
}

impl ExportScale {
    pub const ALL: [Self; 2] = [Self::Two, Self::One];

    pub fn code(self) -> &'static str {
        match self {
            Self::One => "1x",
            Self::Two => "2x",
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
            Self::One => "1× (un pixel par point)",
            Self::Two => "2× (résolution de l'écran)",
        }
    }

    /// Taille en pixels de l'image produite. Jamais agrandie : sur un écran 1×,
    /// 2× garde les pixels de l'écran.
    pub fn pixels(self, pixels: (usize, usize), points: (f64, f64)) -> (usize, usize) {
        match self {
            Self::Two => pixels,
            Self::One => {
                let side = |px: usize, pt: f64| (pt.round().max(1.0) as usize).min(px);
                (side(pixels.0, points.0), side(pixels.1, points.1))
            }
        }
    }
}

/// Coin de l'écran où s'affiche la vignette (spec : `thumbnailCorner`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corner {
    #[default]
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::BottomLeft,
        Self::BottomRight,
        Self::TopLeft,
        Self::TopRight,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::BottomLeft => "bottomLeft",
            Self::BottomRight => "bottomRight",
            Self::TopLeft => "topLeft",
            Self::TopRight => "topRight",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|c| c.code() == code)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BottomLeft => "En bas à gauche",
            Self::BottomRight => "En bas à droite",
            Self::TopLeft => "En haut à gauche",
            Self::TopRight => "En haut à droite",
        }
    }

    /// Origine (AppKit) d'une carte de cette taille dans `visible`, à `margin` des bords.
    pub fn origin(
        self,
        visible: crate::geometry::Rect,
        size: (f64, f64),
        margin: f64,
    ) -> (f64, f64) {
        let left = visible.x + margin;
        let right = visible.x + visible.width - size.0 - margin;
        let bottom = visible.y + margin;
        let top = visible.y + visible.height - size.1 - margin;
        match self {
            Self::BottomLeft => (left, bottom),
            Self::BottomRight => (right, bottom),
            Self::TopLeft => (left, top),
            Self::TopRight => (right, top),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_round_trip_and_resolve() {
        for folder in SaveFolder::PRESETS {
            assert_eq!(SaveFolder::from_code(&folder.code()), folder);
        }
        let custom = SaveFolder::from_code("/Volumes/Data/Captures/");
        assert_eq!(custom, SaveFolder::Custom("/Volumes/Data/Captures/".into()));
        assert_eq!(custom.label(), "Captures");
        assert_eq!(SaveFolder::from_code("???"), SaveFolder::PicturesNff);
        assert_eq!(
            SaveFolder::PicturesNff.path("/dossier/"),
            "/dossier/Pictures/NFF"
        );
        assert_eq!(SaveFolder::Desktop.path("/dossier"), "/dossier/Desktop");
    }

    #[test]
    fn export_scale_never_enlarges() {
        assert_eq!(
            ExportScale::Two.pixels((1280, 720), (640.0, 360.0)),
            (1280, 720)
        );
        assert_eq!(
            ExportScale::One.pixels((1280, 720), (640.0, 360.0)),
            (640, 360)
        );
        // Écran 1× : rien à réduire.
        assert_eq!(
            ExportScale::One.pixels((640, 360), (640.0, 360.0)),
            (640, 360)
        );
        // Ombre de fenêtre : l'image est plus grande que ses points ×2, jamais agrandie.
        assert_eq!(ExportScale::One.pixels((10, 10), (50.0, 50.0)), (10, 10));
        for s in ExportScale::ALL {
            assert_eq!(ExportScale::from_code(s.code()), s);
        }
    }

    #[test]
    fn the_thumbnail_stays_in_its_corner() {
        let screen = crate::geometry::Rect::new(100.0, 50.0, 1000.0, 800.0);
        let at = |c: Corner| c.origin(screen, (240.0, 200.0), 20.0);
        assert_eq!(at(Corner::BottomLeft), (120.0, 70.0));
        assert_eq!(at(Corner::TopRight), (840.0, 630.0));
        for c in Corner::ALL {
            assert_eq!(Corner::from_code(c.code()), c);
        }
        assert_eq!(Corner::from_code("?"), Corner::BottomLeft);
    }

    #[test]
    fn after_capture_codes() {
        for a in [
            AfterCapture::Thumbnail,
            AfterCapture::Copy,
            AfterCapture::Save,
            AfterCapture::Editor,
            AfterCapture::Pin,
            AfterCapture::Float,
            AfterCapture::Share,
        ] {
            assert_eq!(AfterCapture::from_code(a.code()), a);
        }
        assert_eq!(AfterCapture::from_code("x"), AfterCapture::Thumbnail);
    }
}
