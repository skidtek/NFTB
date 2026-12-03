//! Mesure au pixel : détection des bords d'un élément sous le pointeur, distances
//! entre deux éléments, et texte copié. Travaille sur une image RGBA figée.

/// Une image figée de l'écran, pixels RGBA 8 bits, lignes de haut en bas.
pub struct Pixels<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
}

/// Rectangle en pixels de l'image (origine en haut à gauche).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl PixelRect {
    pub fn right(&self) -> usize {
        self.x + self.width
    }

    pub fn bottom(&self) -> usize {
        self.y + self.height
    }
}

/// Tolérance par défaut (spec : `edgeTolerance`, 0 à 50).
pub const DEFAULT_TOLERANCE: u8 = 8;

impl Pixels<'_> {
    fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    fn close(a: [u8; 3], b: [u8; 3], tolerance: u8) -> bool {
        a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= tolerance)
    }

    /// Le cadre de l'élément sous (x, y) : on part du pixel survolé et on avance
    /// dans les quatre directions tant que la couleur reste proche (de proche en
    /// proche : un dégradé est suivi si chaque pas reste sous la tolérance).
    pub fn element_at(&self, x: usize, y: usize, tolerance: u8) -> Option<PixelRect> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let step = |from: (usize, usize), dx: isize, dy: isize| -> usize {
            let (mut cx, mut cy) = from;
            let mut count = 0;
            loop {
                let nx = cx as isize + dx;
                let ny = cy as isize + dy;
                if nx < 0 || ny < 0 || nx as usize >= self.width || ny as usize >= self.height {
                    return count;
                }
                let (nx, ny) = (nx as usize, ny as usize);
                if !Self::close(self.rgb(cx, cy), self.rgb(nx, ny), tolerance) {
                    return count;
                }
                cx = nx;
                cy = ny;
                count += 1;
            }
        };
        let left = step((x, y), -1, 0);
        let right = step((x, y), 1, 0);
        let up = step((x, y), 0, -1);
        let down = step((x, y), 0, 1);
        Some(PixelRect {
            x: x - left,
            y: y - up,
            width: left + right + 1,
            height: up + down + 1,
        })
    }
}

/// Écarts horizontal et vertical entre deux éléments (0 s'ils se chevauchent
/// sur cet axe).
pub fn gaps(a: PixelRect, b: PixelRect) -> (usize, usize) {
    let horizontal = if b.x >= a.right() {
        b.x - a.right()
    } else if a.x >= b.right() {
        a.x - b.right()
    } else {
        0
    };
    let vertical = if b.y >= a.bottom() {
        b.y - a.bottom()
    } else if a.y >= b.bottom() {
        a.y - b.bottom()
    } else {
        0
    };
    (horizontal, vertical)
}

/// Unité principale (spec : `measureUnit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Unit {
    #[default]
    Points,
    Pixels,
}

impl Unit {
    pub fn code(self) -> &'static str {
        match self {
            Self::Points => "points",
            Self::Pixels => "pixels",
        }
    }

    pub fn from_code(code: &str) -> Self {
        if code == "pixels" {
            Self::Pixels
        } else {
            Self::Points
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Points => "pt",
            Self::Pixels => "px",
        }
    }
}

/// Texte copié au clic (réglable).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CopyFormat {
    /// `240×44`
    #[default]
    Compact,
    /// `240 × 44 pt`
    WithUnit,
    /// `width: 240px; height: 44px;`
    Css,
}

impl CopyFormat {
    pub const ALL: [Self; 3] = [Self::Compact, Self::WithUnit, Self::Css];

    pub fn code(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::WithUnit => "unit",
            Self::Css => "css",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.code() == code)
            .unwrap_or_default()
    }

    /// Le texte pour des dimensions données dans l'unité choisie.
    pub fn text(self, width: u32, height: u32, unit: Unit) -> String {
        match self {
            Self::Compact => format!("{width}×{height}"),
            Self::WithUnit => format!("{width} × {height} {}", unit.suffix()),
            Self::Css => format!("width: {width}px; height: {height}px;"),
        }
    }
}

/// Dimensions d'un cadre en pixels → (points, pixels), selon l'échelle de l'écran.
pub fn dimensions(rect: PixelRect, scale: f64) -> ((u32, u32), (u32, u32)) {
    let points = (
        (rect.width as f64 / scale).round() as u32,
        (rect.height as f64 / scale).round() as u32,
    );
    (points, (rect.width as u32, rect.height as u32))
}

/// Étiquette affichée : « 240 × 44 pt · 480 × 88 px » (l'unité choisie d'abord).
pub fn label(rect: PixelRect, scale: f64, unit: Unit) -> String {
    let ((pw, ph), (xw, xh)) = dimensions(rect, scale);
    match unit {
        Unit::Points => format!("{pw} × {ph} pt · {xw} × {xh} px"),
        Unit::Pixels => format!("{xw} × {xh} px · {pw} × {ph} pt"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Image `w × h` d'un fond gris avec un rectangle bleu.
    fn image(w: usize, h: usize, rect: PixelRect) -> Vec<u8> {
        let mut data = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let inside = x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom();
                data.extend_from_slice(if inside {
                    &[0, 122, 255, 255]
                } else {
                    &[236, 236, 236, 255]
                });
            }
        }
        data
    }

    #[test]
    fn a_retina_button_of_240_by_44_points_is_measured_exactly() {
        let button = PixelRect {
            x: 100,
            y: 60,
            width: 480,
            height: 88,
        };
        let data = image(800, 300, button);
        let pixels = Pixels {
            data: &data,
            width: 800,
            height: 300,
        };
        let found = pixels.element_at(300, 100, DEFAULT_TOLERANCE).unwrap();
        assert_eq!(found, button);
        assert_eq!(dimensions(found, 2.0), ((240, 44), (480, 88)));
        assert_eq!(label(found, 2.0, Unit::Points), "240 × 44 pt · 480 × 88 px");
    }

    #[test]
    fn a_gradient_needs_a_higher_tolerance() {
        // Dégradé horizontal de 0 à 200 sur 101 pixels (pas de 2), dans un cadre blanc.
        let (w, h) = (121, 10);
        let mut data = Vec::new();
        for _y in 0..h {
            for x in 0..w {
                let v = if (10..111).contains(&x) {
                    ((x - 10) * 2) as u8
                } else {
                    255
                };
                data.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let pixels = Pixels {
            data: &data,
            width: w,
            height: h,
        };
        let strict = pixels.element_at(60, 5, 0).unwrap();
        assert_eq!(strict.width, 1);
        let loose = pixels.element_at(60, 5, 8).unwrap();
        assert_eq!((loose.x, loose.width), (10, 101));
    }

    #[test]
    fn gaps_between_elements() {
        let a = PixelRect {
            x: 0,
            y: 0,
            width: 100,
            height: 40,
        };
        let b = PixelRect {
            x: 130,
            y: 60,
            width: 50,
            height: 20,
        };
        assert_eq!(gaps(a, b), (30, 20));
        assert_eq!(gaps(b, a), (30, 20));
        let overlapping = PixelRect {
            x: 50,
            y: 50,
            width: 10,
            height: 10,
        };
        assert_eq!(gaps(a, overlapping), (0, 10));
    }

    #[test]
    fn copy_formats() {
        assert_eq!(CopyFormat::Compact.text(240, 44, Unit::Points), "240×44");
        assert_eq!(
            CopyFormat::WithUnit.text(240, 44, Unit::Points),
            "240 × 44 pt"
        );
        assert_eq!(
            CopyFormat::Css.text(240, 44, Unit::Points),
            "width: 240px; height: 44px;"
        );
        for f in CopyFormat::ALL {
            assert_eq!(CopyFormat::from_code(f.code()), f);
        }
        assert_eq!(Unit::from_code("pixels"), Unit::Pixels);
    }
}
