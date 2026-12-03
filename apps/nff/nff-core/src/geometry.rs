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

#[cfg(test)]
mod tests {
    use super::*;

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
