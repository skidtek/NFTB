//! Rectangles de sélection : normalisation d'un glisser, et passage des
//! coordonnées AppKit (origine en bas à gauche) à celles de l'écran de
//! ScreenCaptureKit (origine en haut à gauche de l'écran principal).

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Le rectangle tracé entre deux points, dans n'importe quel sens, arrondi au point.
    pub fn from_drag(start: (f64, f64), end: (f64, f64)) -> Self {
        let (x0, x1) = (start.0.min(end.0).round(), start.0.max(end.0).round());
        let (y0, y1) = (start.1.min(end.1).round(), start.1.max(end.1).round());
        Self::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// Trop petit pour être une capture (un simple clic).
    pub fn is_tiny(&self) -> bool {
        self.width < 4.0 || self.height < 4.0
    }

    /// La partie du rectangle qui tient dans `bounds` (une zone ne déborde jamais
    /// d'un écran à l'autre).
    pub fn clamped(&self, bounds: &Rect) -> Self {
        let x0 = self.x.max(bounds.x);
        let y0 = self.y.max(bounds.y);
        let x1 = (self.x + self.width).min(bounds.x + bounds.width);
        let y1 = (self.y + self.height).min(bounds.y + bounds.height);
        Self::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    pub fn contains(&self, point: (f64, f64)) -> bool {
        point.0 >= self.x
            && point.0 <= self.x + self.width
            && point.1 >= self.y
            && point.1 <= self.y + self.height
    }

    /// AppKit (origine en bas à gauche) → écran ScreenCaptureKit (origine en haut
    /// à gauche de l'écran principal, de hauteur `main_height`). Et inversement :
    /// l'opération est son propre inverse.
    pub fn flipped(&self, main_height: f64) -> Self {
        Self::new(
            self.x,
            main_height - self.y - self.height,
            self.width,
            self.height,
        )
    }

    /// Où tombe ce rectangle dans l'image d'un écran (`screen`, en points AppKit) de
    /// `pixels` de large et de haut : x, y (depuis le haut), largeur, hauteur.
    pub fn in_image_of(
        &self,
        screen: &Rect,
        pixels: (usize, usize),
    ) -> Option<(usize, usize, usize, usize)> {
        let part = self.clamped(screen);
        if part.width <= 0.0 || part.height <= 0.0 {
            return None;
        }
        let (sx, sy) = (
            pixels.0 as f64 / screen.width,
            pixels.1 as f64 / screen.height,
        );
        let top = screen.y + screen.height - part.y - part.height;
        let x0 = ((part.x - screen.x) * sx).round() as usize;
        let y0 = (top * sy).round() as usize;
        let x1 = (((part.x - screen.x + part.width) * sx).round() as usize).min(pixels.0);
        let y1 = (((top + part.height) * sy).round() as usize).min(pixels.1);
        (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
    }

    /// « 640 × 360 ».
    pub fn size_label(&self) -> String {
        format!(
            "{} × {}",
            self.width.round() as i64,
            self.height.round() as i64
        )
    }
}

/// Nom de fichier d'une capture : `NFF {date} à {heure}` → `NFF 2026-11-28 à 22.15.03.png`.
/// Les champs de date viennent de l'appelant (heure locale).
pub fn file_name(template: &str, date: (i32, u32, u32), time: (u32, u32, u32)) -> String {
    let date = format!("{:04}-{:02}-{:02}", date.0, date.1, date.2);
    let time = format!("{:02}.{:02}.{:02}", time.0, time.1, time.2);
    let name = template.replace("{date}", &date).replace("{heure}", &time);
    // Pas de « / » ni « : » dans un nom de fichier macOS.
    let name: String = name
        .chars()
        .map(|c| if c == '/' || c == ':' { '-' } else { c })
        .collect();
    format!("{}.png", name.trim())
}

/// Modèle par défaut (spec : `fileNameTemplate`).
pub const DEFAULT_TEMPLATE: &str = "NFF {date} à {heure}";

/// Le cadre (x, y, largeur, hauteur) des pixels presque opaques d'une image RGBA : un
/// menu sans l'ombre qui l'entoure.
pub fn opaque_bounds(
    data: &[u8],
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    const OPAQUE: u8 = 200;
    let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0, 0);
    for (y, row) in data.chunks_exact(width.max(1) * 4).take(height).enumerate() {
        for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] >= OPAQUE {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    (x1 > x0 && y1 > y0).then(|| (x0, y0, x1 - x0, y1 - y0))
}

/// Découpe `data` (RGBA prémultiplié, large de `width`) selon l'opacité de `shape`, lue
/// à partir de `at` : coins arrondis transparents, bord lissé, intérieur intact.
pub fn keep_shape(
    data: &mut [u8],
    width: usize,
    shape: &[u8],
    shape_width: usize,
    at: (usize, usize),
) {
    // En dessous : l'ombre du menu. Au-dessus : le menu.
    const SHADOW: f64 = 90.0;
    const SOLID: f64 = 200.0;
    const EDGE: f64 = (SHADOW + SOLID) / 2.0;
    for (y, row) in data.chunks_exact_mut(width.max(1) * 4).enumerate() {
        let alpha = |x: usize| {
            let index = ((at.1 + y) * shape_width + at.0 + x) * 4 + 3;
            f64::from(shape.get(index).copied().unwrap_or(0))
        };
        // Entre les deux bords, tout est au menu : le liseré d'un menu en verre a un
        // pixel plus transparent que ses voisins.
        let first = (0..width).find(|x| alpha(*x) >= EDGE);
        let last = (0..width).rev().find(|x| alpha(*x) >= EDGE);
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let inside = first.is_some_and(|f| x > f) && last.is_some_and(|l| x < l);
            let cover = if inside {
                1.0
            } else {
                ((alpha(x) - SHADOW) / (SOLID - SHADOW)).clamp(0.0, 1.0)
            };
            for value in pixel {
                *value = (f64::from(*value) * cover).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_keeps_its_pixels_and_loses_its_corners() {
        // Forme de 3 × 1 décalée d'un pixel : ombre, bord à moitié, intérieur.
        let shape: Vec<u8> = [0, 40, 145, 230]
            .iter()
            .flat_map(|a| [9, 9, 9, *a])
            .collect();
        let mut data = [100, 200, 50, 255].repeat(3);
        keep_shape(&mut data, 3, &shape, 4, (1, 0));
        assert_eq!(data[..4], [0, 0, 0, 0]);
        assert_eq!(data[4..8], [50, 100, 25, 128]);
        assert_eq!(data[8..], [100, 200, 50, 255]);
        // Un creux entre deux bords opaques reste au menu.
        let shape: Vec<u8> = [230, 120, 230].iter().flat_map(|a| [9, 9, 9, *a]).collect();
        let mut data = [100, 200, 50, 255].repeat(3);
        keep_shape(&mut data, 3, &shape, 3, (0, 0));
        assert_eq!(data, [100, 200, 50, 255].repeat(3));
    }

    #[test]
    fn a_menu_is_trimmed_of_its_shadow() {
        // 5 × 4 : ombre légère partout, menu opaque en (1, 1) de 3 × 2.
        let mut data = vec![0u8; 5 * 4 * 4];
        for y in 0..4 {
            for x in 0..5 {
                let inside = (1..4).contains(&x) && (1..3).contains(&y);
                data[(y * 5 + x) * 4 + 3] = if inside { 255 } else { 40 };
            }
        }
        assert_eq!(opaque_bounds(&data, 5, 4), Some((1, 1, 3, 2)));
        assert_eq!(opaque_bounds(&[0; 80], 5, 4), None);
    }

    #[test]
    fn a_zone_is_found_in_the_image_of_its_screen() {
        // Écran Retina à droite et plus bas que l'écran principal.
        let screen = Rect::new(1000.0, -200.0, 1500.0, 1000.0);
        let zone = Rect::new(1010.0, 700.0, 300.0, 50.0);
        assert_eq!(
            zone.in_image_of(&screen, (3000, 2000)),
            Some((20, 100, 600, 100))
        );
        // Écran entier, écran 1×, et zone hors de l'écran.
        assert_eq!(
            screen.in_image_of(&screen, (1500, 1000)),
            Some((0, 0, 1500, 1000))
        );
        assert_eq!(
            Rect::new(0.0, 0.0, 50.0, 50.0).in_image_of(&screen, (1500, 1000)),
            None
        );
    }

    #[test]
    fn drag_in_any_direction() {
        let r = Rect::from_drag((300.4, 200.0), (100.0, 50.6));
        assert_eq!(r, Rect::new(100.0, 51.0, 200.0, 149.0));
        assert_eq!(r.size_label(), "200 × 149");
        assert!(Rect::from_drag((5.0, 5.0), (7.0, 40.0)).is_tiny());
    }

    #[test]
    fn clamp_to_one_screen() {
        let screen = Rect::new(0.0, 0.0, 1512.0, 982.0);
        let r = Rect::new(1400.0, 900.0, 300.0, 200.0).clamped(&screen);
        assert_eq!(r, Rect::new(1400.0, 900.0, 112.0, 82.0));
    }

    #[test]
    fn flip_round_trips() {
        let r = Rect::new(10.0, 20.0, 100.0, 50.0);
        assert_eq!(r.flipped(982.0), Rect::new(10.0, 912.0, 100.0, 50.0));
        assert_eq!(r.flipped(982.0).flipped(982.0), r);
    }

    #[test]
    fn file_names_follow_the_template() {
        assert_eq!(
            file_name(DEFAULT_TEMPLATE, (2026, 11, 28), (22, 15, 3)),
            "NFF 2026-11-28 à 22.15.03.png"
        );
        assert_eq!(
            file_name("a/b:{date}", (2026, 1, 2), (3, 4, 5)),
            "a-b-2026-01-02.png"
        );
    }
}
