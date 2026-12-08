//! Rectangles en coordonnées globales d'écran, origine en haut à gauche de
//! l'écran principal (celles de l'API d'accessibilité et de CGWindowList).

/// Un rectangle, en points.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// Le point est-il dans le rectangle (bords gauche et haut inclus) ?
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.max_x() && y >= self.y && y < self.max_y()
    }

    /// Largeur commune aux deux rectangles sur l'axe horizontal.
    pub fn horizontal_overlap(&self, other: &Rect) -> f64 {
        (self.max_x().min(other.max_x()) - self.x.max(other.x)).max(0.0)
    }

    /// Les deux rectangles sont-ils les mêmes, à `tolerance` points près ?
    pub fn same_as(&self, other: &Rect, tolerance: f64) -> bool {
        (self.x - other.x).abs() <= tolerance
            && (self.y - other.y).abs() <= tolerance
            && (self.width - other.width).abs() <= tolerance
            && (self.height - other.height).abs() <= tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_center_and_overlap() {
        let a = Rect::new(10.0, 0.0, 20.0, 24.0);
        assert_eq!(a.max_x(), 30.0);
        assert_eq!(a.center(), (20.0, 12.0));
        assert!(a.contains((10.0, 0.0)));
        assert!(!a.contains((30.0, 5.0)));
        assert_eq!(a.horizontal_overlap(&Rect::new(25.0, 0.0, 20.0, 24.0)), 5.0);
        assert_eq!(a.horizontal_overlap(&Rect::new(40.0, 0.0, 5.0, 24.0)), 0.0);
        assert!(a.same_as(&Rect::new(10.5, 0.0, 19.5, 24.0), 1.0));
        assert!(!a.same_as(&Rect::new(12.0, 0.0, 20.0, 24.0), 1.0));
        assert!(Rect::new(0.0, 0.0, 0.0, 24.0).is_empty());
    }
}
