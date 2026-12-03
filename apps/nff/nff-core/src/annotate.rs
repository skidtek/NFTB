//! Éditeur d'annotations : chaque annotation est un objet qu'on peut resélectionner,
//! déplacer, redimensionner et supprimer jusqu'à l'export. Coordonnées en points
//! de l'image, origine en haut à gauche (y vers le bas).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn offset(self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
}

/// Rectangle de la toile (origine en haut à gauche).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    pub fn between(a: Point, b: Point) -> Self {
        Self {
            x: a.x.min(b.x),
            y: a.y.min(b.y),
            width: (a.x - b.x).abs(),
            height: (a.y - b.y).abs(),
        }
    }

    pub fn contains(&self, p: Point, margin: f64) -> bool {
        p.x >= self.x - margin
            && p.x <= self.x + self.width + margin
            && p.y >= self.y - margin
            && p.y <= self.y + self.height + margin
    }

    fn offset(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }

    /// Coin en bas à droite (poignée de redimensionnement).
    /// Les quatre coins, dans l'ordre : haut gauche, haut droit, bas droit, bas gauche.
    pub fn corners(&self) -> [Point; 4] {
        let (x2, y2) = (self.x + self.width, self.y + self.height);
        [
            Point::new(self.x, self.y),
            Point::new(x2, self.y),
            Point::new(x2, y2),
            Point::new(self.x, y2),
        ]
    }

    /// Partie commune de deux cadres (vide : largeur ou hauteur nulle).
    pub fn intersection(&self, other: &Frame) -> Frame {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let x2 = (self.x + self.width).min(other.x + other.width);
        let y2 = (self.y + self.height).min(other.y + other.height);
        Frame {
            x,
            y,
            width: (x2 - x).max(0.0),
            height: (y2 - y).max(0.0),
        }
    }

    pub fn corner(&self) -> Point {
        Point::new(self.x + self.width, self.y + self.height)
    }
}

/// Couleur RGBA, composantes de 0 à 1 (sRGB).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub const RED: Self = Self {
        r: 1.0,
        g: 0.231,
        b: 0.188,
        a: 1.0,
    };

    /// Luminance relative (WCAG 2), sur les composantes sRGB.
    pub fn luminance(self) -> f64 {
        let lin = |c: f64| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(self.r) + 0.7152 * lin(self.g) + 0.0722 * lin(self.b)
    }

    /// Texte noir plutôt que blanc sur ce fond : le blanc reste tant qu'il atteint
    /// 3:1 (seuil WCAG du texte gras, celui des pastilles), sinon le noir.
    pub fn wants_dark_text(self) -> bool {
        1.05 / (self.luminance() + 0.05) < 3.0
    }

    pub fn with_alpha(self, a: f64) -> Self {
        Self { a, ..self }
    }
}

/// Les outils, avec leur touche (spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    Select,
    #[default]
    Arrow,
    Rect,
    Ellipse,
    Line,
    Text,
    Highlight,
    Blur,
    Number,
    Crop,
}

impl Tool {
    pub const ALL: [Self; 10] = [
        Self::Select,
        Self::Arrow,
        Self::Rect,
        Self::Ellipse,
        Self::Line,
        Self::Text,
        Self::Highlight,
        Self::Blur,
        Self::Number,
        Self::Crop,
    ];

    pub fn key(self) -> char {
        match self {
            Self::Select => 'v',
            Self::Arrow => 'a',
            Self::Rect => 'r',
            Self::Ellipse => 'o',
            Self::Line => 'l',
            Self::Text => 't',
            Self::Highlight => 'h',
            Self::Blur => 'b',
            Self::Number => 'n',
            Self::Crop => 'c',
        }
    }

    pub fn from_key(key: char) -> Option<Self> {
        let key = key.to_ascii_lowercase();
        Self::ALL.into_iter().find(|t| t.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Sélection",
            Self::Arrow => "Flèche",
            Self::Rect => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Line => "Ligne",
            Self::Text => "Texte",
            Self::Highlight => "Surligneur",
            Self::Blur => "Flou",
            Self::Number => "Numéros",
            Self::Crop => "Recadrer",
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Select => "cursorarrow",
            Self::Arrow => "arrow.up.right",
            Self::Rect => "rectangle",
            Self::Ellipse => "circle",
            Self::Line => "line.diagonal",
            Self::Text => "textformat",
            Self::Highlight => "highlighter",
            Self::Blur => "drop.halffull",
            Self::Number => "1.circle",
            Self::Crop => "crop",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Shape {
    Arrow {
        from: Point,
        to: Point,
    },
    Line {
        from: Point,
        to: Point,
    },
    Rect {
        frame: Frame,
        filled: bool,
    },
    Ellipse {
        frame: Frame,
        filled: bool,
    },
    Text {
        origin: Point,
        text: String,
        size: f64,
    },
    /// Trait translucide à main levée.
    Highlight {
        points: Vec<Point>,
    },
    /// Zone rendue illisible : flou ou pixellisation.
    Blur {
        frame: Frame,
        pixelate: bool,
    },
    Number {
        center: Point,
        value: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub shape: Shape,
    pub color: Rgba,
    pub width: f64,
}

/// Rayon d'une pastille numérotée, selon l'épaisseur.
pub fn number_radius(width: f64) -> f64 {
    10.0 + width * 2.0
}

impl Item {
    /// Cadre englobant (pour la sélection).
    pub fn bounds(&self) -> Frame {
        let pad = self.width / 2.0 + 2.0;
        let around = |points: &[Point]| {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for p in points {
                x0 = x0.min(p.x);
                y0 = y0.min(p.y);
                x1 = x1.max(p.x);
                y1 = y1.max(p.y);
            }
            Frame {
                x: x0 - pad,
                y: y0 - pad,
                width: x1 - x0 + 2.0 * pad,
                height: y1 - y0 + 2.0 * pad,
            }
        };
        match &self.shape {
            Shape::Arrow { from, to } | Shape::Line { from, to } => around(&[*from, *to]),
            Shape::Rect { frame, .. }
            | Shape::Ellipse { frame, .. }
            | Shape::Blur { frame, .. } => *frame,
            Shape::Text { origin, text, size } => {
                let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(1) as f64;
                let lines = text.lines().count().max(1) as f64;
                Frame {
                    x: origin.x,
                    y: origin.y,
                    width: longest * size * 0.6,
                    height: lines * size * 1.25,
                }
            }
            Shape::Highlight { points } => around(points),
            Shape::Number { center, .. } => {
                let r = number_radius(self.width);
                Frame {
                    x: center.x - r,
                    y: center.y - r,
                    width: 2.0 * r,
                    height: 2.0 * r,
                }
            }
        }
    }

    pub fn translate(&mut self, dx: f64, dy: f64) {
        match &mut self.shape {
            Shape::Arrow { from, to } | Shape::Line { from, to } => {
                *from = from.offset(dx, dy);
                *to = to.offset(dx, dy);
            }
            Shape::Rect { frame, .. }
            | Shape::Ellipse { frame, .. }
            | Shape::Blur { frame, .. } => {
                *frame = frame.offset(dx, dy);
            }
            Shape::Text { origin, .. } => *origin = origin.offset(dx, dy),
            Shape::Highlight { points } => {
                for p in points {
                    *p = p.offset(dx, dy);
                }
            }
            Shape::Number { center, .. } => *center = center.offset(dx, dy),
        }
    }

    /// Redimensionne en tirant le coin en bas à droite (ou la pointe d'une flèche).
    pub fn resize_to(&mut self, corner: Point) {
        match &mut self.shape {
            Shape::Arrow { to, .. } | Shape::Line { to, .. } => *to = corner,
            Shape::Rect { frame, .. }
            | Shape::Ellipse { frame, .. }
            | Shape::Blur { frame, .. } => {
                frame.width = (corner.x - frame.x).max(4.0);
                frame.height = (corner.y - frame.y).max(4.0);
            }
            Shape::Text { origin, size, .. } => *size = (corner.y - origin.y).clamp(8.0, 200.0),
            Shape::Highlight { .. } | Shape::Number { .. } => {}
        }
    }

    /// Poignée de redimensionnement, s'il y en a une.
    pub fn handle(&self) -> Option<Point> {
        match &self.shape {
            Shape::Arrow { to, .. } | Shape::Line { to, .. } => Some(*to),
            Shape::Rect { frame, .. }
            | Shape::Ellipse { frame, .. }
            | Shape::Blur { frame, .. } => Some(frame.corner()),
            Shape::Text { .. } => Some(self.bounds().corner()),
            _ => None,
        }
    }
}

/// Les trois points de la pointe d'une flèche (de `from` vers `to`).
pub fn arrow_head(from: Point, to: Point, width: f64) -> [Point; 3] {
    let angle = (to.y - from.y).atan2(to.x - from.x);
    let length = 10.0 + width * 3.0;
    let spread = 0.45;
    let back = |a: f64| Point::new(to.x - length * a.cos(), to.y - length * a.sin());
    [to, back(angle - spread), back(angle + spread)]
}

/// Le document : taille de l'image (points), annotations, recadrage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
    pub crop: Option<Frame>,
}

impl Document {
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            items: Vec::new(),
            crop: None,
        }
    }

    /// L'objet le plus au-dessus sous `p`.
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.items
            .iter()
            .rposition(|item| item.bounds().contains(p, 4.0))
    }

    /// Prochain numéro des pastilles (1, 2, 3…).
    pub fn next_number(&self) -> u32 {
        self.items
            .iter()
            .filter_map(|i| match i.shape {
                Shape::Number { value, .. } => Some(value),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

/// Annuler / Rétablir illimités : instantanés du document.
#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
}

impl History {
    /// À appeler avec l'état d'avant chaque modification.
    pub fn record(&mut self, before: &Document) {
        self.undo.push(before.clone());
        self.redo.clear();
    }

    pub fn undo(&mut self, current: &Document) -> Option<Document> {
        let previous = self.undo.pop()?;
        self.redo.push(current.clone());
        Some(previous)
    }

    pub fn redo(&mut self, current: &Document) -> Option<Document> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn badge_text_stays_readable() {
        let yellow = Rgba {
            r: 1.0,
            g: 0.839,
            b: 0.039,
            a: 1.0,
        };
        assert!(yellow.wants_dark_text());
        assert!(!Rgba::RED.wants_dark_text());
        let navy = Rgba {
            r: 0.05,
            g: 0.1,
            b: 0.3,
            a: 1.0,
        };
        assert!(!navy.wants_dark_text());
    }

    #[test]
    fn corners_and_intersection() {
        let a = Frame {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 50.0,
        };
        let b = Frame {
            x: 80.0,
            y: 20.0,
            width: 100.0,
            height: 100.0,
        };
        assert_eq!(a.corners()[2], Point::new(100.0, 50.0));
        let i = a.intersection(&b);
        assert_eq!((i.x, i.y, i.width, i.height), (80.0, 20.0, 20.0, 30.0));
        let far = Frame {
            x: 500.0,
            y: 500.0,
            width: 1.0,
            height: 1.0,
        };
        assert_eq!(a.intersection(&far).width, 0.0);
    }

    use super::*;

    fn rect(x: f64, y: f64) -> Item {
        Item {
            shape: Shape::Rect {
                frame: Frame {
                    x,
                    y,
                    width: 50.0,
                    height: 30.0,
                },
                filled: false,
            },
            color: Rgba::RED,
            width: 4.0,
        }
    }

    #[test]
    fn ten_objects_survive_a_json_round_trip() {
        let mut doc = Document::new(800.0, 600.0);
        for i in 0..4 {
            doc.items.push(rect(10.0 * f64::from(i), 20.0));
        }
        doc.items.push(Item {
            shape: Shape::Arrow {
                from: Point::new(0.0, 0.0),
                to: Point::new(100.0, 80.0),
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.items.push(Item {
            shape: Shape::Text {
                origin: Point::new(5.0, 5.0),
                text: "Bonjour\nNFF".into(),
                size: 18.0,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.items.push(Item {
            shape: Shape::Highlight {
                points: vec![Point::new(1.0, 1.0), Point::new(9.0, 2.0)],
            },
            color: Rgba::RED.with_alpha(0.4),
            width: 14.0,
        });
        doc.items.push(Item {
            shape: Shape::Blur {
                frame: Frame {
                    x: 1.0,
                    y: 1.0,
                    width: 40.0,
                    height: 20.0,
                },
                pixelate: true,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.items.push(Item {
            shape: Shape::Number {
                center: Point::new(50.0, 50.0),
                value: 1,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.items.push(Item {
            shape: Shape::Ellipse {
                frame: Frame {
                    x: 1.0,
                    y: 1.0,
                    width: 40.0,
                    height: 20.0,
                },
                filled: true,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.crop = Some(Frame {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
        });
        assert_eq!(doc.items.len(), 10);
        assert_eq!(Document::from_json(&doc.to_json()), Some(doc));
    }

    #[test]
    fn hit_picks_the_topmost_and_objects_move_and_resize() {
        let mut doc = Document::new(800.0, 600.0);
        doc.items.push(rect(0.0, 0.0));
        doc.items.push(rect(20.0, 10.0));
        assert_eq!(doc.hit(Point::new(30.0, 20.0)), Some(1));
        assert_eq!(doc.hit(Point::new(5.0, 5.0)), Some(0));
        assert_eq!(doc.hit(Point::new(500.0, 500.0)), None);
        doc.items[0].translate(100.0, 50.0);
        assert_eq!(doc.items[0].bounds().x, 100.0);
        doc.items[0].resize_to(Point::new(300.0, 150.0));
        assert_eq!(doc.items[0].bounds().width, 200.0);
    }

    #[test]
    fn unlimited_undo_and_redo() {
        let mut doc = Document::new(100.0, 100.0);
        let mut history = History::default();
        for i in 0..5 {
            history.record(&doc);
            doc.items.push(rect(f64::from(i), 0.0));
        }
        for expected in (0..5).rev() {
            doc = history.undo(&doc).unwrap();
            assert_eq!(doc.items.len(), expected);
        }
        assert!(history.undo(&doc).is_none());
        doc = history.redo(&doc).unwrap();
        assert_eq!(doc.items.len(), 1);
        history.record(&doc);
        doc.items.clear();
        assert!(history.redo(&doc).is_none());
    }

    #[test]
    fn numbers_tools_and_arrow_heads() {
        let mut doc = Document::new(100.0, 100.0);
        assert_eq!(doc.next_number(), 1);
        doc.items.push(Item {
            shape: Shape::Number {
                center: Point::new(0.0, 0.0),
                value: 3,
            },
            color: Rgba::RED,
            width: 2.0,
        });
        assert_eq!(doc.next_number(), 4);
        assert_eq!(Tool::from_key('R'), Some(Tool::Rect));
        assert_eq!(Tool::from_key('z'), None);
        let head = arrow_head(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 4.0);
        assert_eq!(head[0], Point::new(100.0, 0.0));
        assert!(head[1].x < 100.0 && head[2].x < 100.0);
        assert!((head[1].y + head[2].y).abs() < 1e-9);
    }
}
