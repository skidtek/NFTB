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

/// Un quart de tour de l'image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Left,
    Right,
}

impl Turn {
    /// Où va le point `p` d'une image de `width` × `height`.
    fn point(self, p: Point, width: f64, height: f64) -> Point {
        match self {
            Self::Right => Point::new(height - p.y, p.x),
            Self::Left => Point::new(p.y, width - p.x),
        }
    }

    /// Où va un cadre : il reste droit, largeur et hauteur échangées.
    pub fn frame(self, f: Frame, width: f64, height: f64) -> Frame {
        Frame::between(
            self.point(Point::new(f.x, f.y), width, height),
            self.point(f.corner(), width, height),
        )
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

    /// Même couleur à l'œil : écart d'au plus un cran sur 255 par composante
    /// (le nuancier rend parfois une couleur à peine différente de celle choisie).
    pub fn same_as(self, other: Self) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() <= 1.0 / 255.0;
        close(self.r, other.r) && close(self.g, other.g) && close(self.b, other.b)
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
    /// Pastille numérotée. Les numéros se suivent par couleur et par série :
    /// une autre couleur, ou « Recommencer à 1 » (nouvelle série), repart de 1.
    Number {
        center: Point,
        value: u32,
        /// Série de numérotation (0 pour les projets d'avant les séries).
        #[serde(default)]
        series: u32,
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

    /// Suit un quart de tour de l'image (`width` × `height` : sa taille d'avant).
    /// Textes et pastilles changent de place mais restent droits, donc lisibles.
    fn turn(&mut self, turn: Turn, width: f64, height: f64) {
        let bounds = self.bounds();
        match &mut self.shape {
            Shape::Arrow { from, to } | Shape::Line { from, to } => {
                *from = turn.point(*from, width, height);
                *to = turn.point(*to, width, height);
            }
            Shape::Rect { frame, .. }
            | Shape::Ellipse { frame, .. }
            | Shape::Blur { frame, .. } => *frame = turn.frame(*frame, width, height),
            Shape::Text { origin, .. } => {
                let center = Point::new(
                    bounds.x + bounds.width / 2.0,
                    bounds.y + bounds.height / 2.0,
                );
                let center = turn.point(center, width, height);
                // Près d'un bord, un texte resté droit déborderait : on le ramène.
                let within = |at: f64, size: f64, room: f64| at.min(room - size).max(0.0);
                *origin = Point::new(
                    within(center.x - bounds.width / 2.0, bounds.width, height),
                    within(center.y - bounds.height / 2.0, bounds.height, width),
                );
            }
            Shape::Highlight { points } => {
                for p in points {
                    *p = turn.point(*p, width, height);
                }
            }
            Shape::Number { center, .. } => *center = turn.point(*center, width, height),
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

/// Le document : taille de l'image telle qu'affichée (points), annotations,
/// recadrage, rotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub width: f64,
    pub height: f64,
    pub items: Vec<Item>,
    pub crop: Option<Frame>,
    /// Quarts de tour vers la droite depuis l'image d'origine, de 0 à 3 (0 pour
    /// les projets d'avant la rotation). Tout le reste est dans le repère tourné.
    #[serde(default)]
    pub turns: u8,
}

impl Document {
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            width,
            height,
            items: Vec::new(),
            crop: None,
            turns: 0,
        }
    }

    /// Tourne l'image d'un quart de tour, avec ses annotations et son recadrage.
    pub fn rotate(&mut self, turn: Turn) {
        let (width, height) = (self.width, self.height);
        for item in &mut self.items {
            item.turn(turn, width, height);
        }
        self.crop = self.crop.map(|c| turn.frame(c, width, height));
        (self.width, self.height) = (height, width);
        self.turns = match turn {
            Turn::Right => self.turns + 1,
            Turn::Left => self.turns + 3,
        } % 4;
    }

    /// L'objet le plus au-dessus sous `p`.
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.items
            .iter()
            .rposition(|item| item.bounds().contains(p, 4.0))
    }

    /// Prochain numéro d'une pastille de cette couleur dans cette série :
    /// le plus grand déjà posé plus un, ou `start` si la série est vide.
    pub fn next_number(&self, color: Rgba, series: u32, start: u32) -> u32 {
        self.items
            .iter()
            .filter_map(|i| match i.shape {
                Shape::Number {
                    value, series: s, ..
                } if s == series && i.color.same_as(color) => Some(value),
                _ => None,
            })
            .max()
            .map_or(start.max(1), |v| v + 1)
    }

    /// Série de numérotation la plus récente du document (0 s'il n'y en a pas).
    pub fn last_series(&self) -> u32 {
        self.number_series(None).unwrap_or(0)
    }

    /// Série la plus récente des pastilles de cette couleur.
    pub fn last_series_of(&self, color: Rgba) -> Option<u32> {
        self.number_series(Some(color))
    }

    fn number_series(&self, color: Option<Rgba>) -> Option<u32> {
        self.items
            .iter()
            .filter(|i| color.is_none_or(|c| i.color.same_as(c)))
            .filter_map(|i| match i.shape {
                Shape::Number { series, .. } => Some(series),
                _ => None,
            })
            .max()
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

/// Numérotation en cours de l'éditeur : une suite par couleur.
///
/// Chaque couleur continue sa dernière série. Choisir un autre numéro (champ,
/// flèches, ⌥↓ pour 1) ouvre pour cette couleur une nouvelle série qui part de
/// ce numéro ; les autres couleurs ne bougent pas.
#[derive(Clone, Debug, Default)]
pub struct Numbering {
    /// (couleur, série, premier numéro) choisis pendant la séance.
    chosen: Vec<(Rgba, u32, u32)>,
}

impl Numbering {
    fn series_of(&self, doc: &Document, color: Rgba) -> (u32, u32) {
        self.chosen
            .iter()
            .find(|(c, ..)| c.same_as(color))
            .map(|&(_, series, start)| (series, start))
            .unwrap_or_else(|| (doc.last_series_of(color).unwrap_or(0), 1))
    }

    /// Série et numéro de la prochaine pastille de cette couleur.
    pub fn next(&self, doc: &Document, color: Rgba) -> (u32, u32) {
        let (series, start) = self.series_of(doc, color);
        (series, doc.next_number(color, series, start))
    }

    /// La prochaine pastille de cette couleur portera `value` (au moins 1).
    pub fn set_next(&mut self, doc: &Document, color: Rgba, value: u32) {
        let value = value.max(1);
        if self.next(doc, color).1 == value {
            return;
        }
        let series = self
            .chosen
            .iter()
            .map(|&(_, s, _)| s)
            .chain([doc.last_series()])
            .max()
            .unwrap_or(0)
            + 1;
        self.chosen.retain(|(c, ..)| !c.same_as(color));
        self.chosen.push((color, series, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(doc: &mut Document, color: Rgba, series: u32) -> u32 {
        let value = doc.next_number(color, series, 1);
        doc.items.push(Item {
            shape: Shape::Number {
                center: Point::new(0.0, 0.0),
                value,
                series,
            },
            color,
            width: 4.0,
        });
        value
    }

    #[test]
    fn each_colour_counts_on_its_own() {
        let blue = Rgba {
            r: 0.0,
            g: 0.4,
            b: 1.0,
            a: 1.0,
        };
        let mut doc = Document::new(100.0, 100.0);
        assert_eq!(badge(&mut doc, Rgba::RED, 0), 1);
        assert_eq!(badge(&mut doc, Rgba::RED, 0), 2);
        assert_eq!(badge(&mut doc, blue, 0), 1, "une autre couleur repart de 1");
        assert_eq!(badge(&mut doc, blue, 0), 2);
        assert_eq!(
            badge(&mut doc, Rgba::RED, 0),
            3,
            "le rouge reprend où il en était"
        );
        let almost_red = Rgba {
            g: Rgba::RED.g + 0.5 / 255.0,
            ..Rgba::RED
        };
        assert_eq!(
            doc.next_number(almost_red, 0, 1),
            4,
            "même couleur à un cran près"
        );
    }

    #[test]
    fn a_new_series_starts_again_at_one() {
        let mut doc = Document::new(100.0, 100.0);
        assert_eq!(doc.last_series(), 0);
        badge(&mut doc, Rgba::RED, 0);
        badge(&mut doc, Rgba::RED, 0);
        let series = doc.last_series() + 1;
        assert_eq!(badge(&mut doc, Rgba::RED, series), 1);
        assert_eq!(badge(&mut doc, Rgba::RED, series), 2);
        assert_eq!(doc.last_series(), 1);
    }

    #[test]
    fn choosing_the_next_number_only_moves_that_colour() {
        let blue = Rgba {
            r: 0.0,
            g: 0.4,
            b: 1.0,
            a: 1.0,
        };
        let mut doc = Document::new(100.0, 100.0);
        let mut numbering = Numbering::default();
        let place = |doc: &mut Document, numbering: &Numbering, color: Rgba| {
            let (series, value) = numbering.next(doc, color);
            doc.items.push(Item {
                shape: Shape::Number {
                    center: Point::new(0.0, 0.0),
                    value,
                    series,
                },
                color,
                width: 4.0,
            });
            value
        };
        assert_eq!(place(&mut doc, &numbering, Rgba::RED), 1);
        assert_eq!(place(&mut doc, &numbering, Rgba::RED), 2);
        assert_eq!(place(&mut doc, &numbering, blue), 1);
        assert_eq!(place(&mut doc, &numbering, blue), 2);
        numbering.set_next(&doc, Rgba::RED, 7);
        assert_eq!(place(&mut doc, &numbering, Rgba::RED), 7);
        assert_eq!(place(&mut doc, &numbering, Rgba::RED), 8);
        assert_eq!(place(&mut doc, &numbering, blue), 3, "le bleu continue");
        numbering.set_next(&doc, Rgba::RED, 1);
        assert_eq!(place(&mut doc, &numbering, Rgba::RED), 1, "⌥↓ : retour à 1");
        numbering.set_next(&doc, Rgba::RED, 0);
        assert_eq!(numbering.next(&doc, Rgba::RED).1, 1, "jamais moins de 1");
    }

    #[test]
    fn a_reopened_project_continues_each_colour() {
        let mut doc = Document::new(100.0, 100.0);
        let mut numbering = Numbering::default();
        numbering.set_next(&doc, Rgba::RED, 5);
        let (series, value) = numbering.next(&doc, Rgba::RED);
        doc.items.push(Item {
            shape: Shape::Number {
                center: Point::new(0.0, 0.0),
                value,
                series,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        let reopened = Document::from_json(&doc.to_json()).expect("relu");
        assert_eq!(Numbering::default().next(&reopened, Rgba::RED).1, 6);
    }

    #[test]
    fn badges_saved_before_series_still_open() {
        let json = r#"{"width":10.0,"height":10.0,"crop":null,"items":[{"shape":{"type":"number","center":{"x":1.0,"y":1.0},"value":3},"color":{"r":1.0,"g":0.231,"b":0.188,"a":1.0},"width":4.0}]}"#;
        let doc = Document::from_json(json).expect("ancien projet lisible");
        assert_eq!(doc.next_number(Rgba::RED, 0, 1), 4);
    }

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
                series: 0,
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
    fn a_quarter_turn_moves_everything_with_the_image() {
        let mut doc = Document::new(200.0, 100.0);
        doc.items.push(rect(10.0, 20.0));
        doc.items.push(Item {
            shape: Shape::Arrow {
                from: Point::new(0.0, 0.0),
                to: Point::new(200.0, 0.0),
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.crop = Some(Frame {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 40.0,
        });
        doc.rotate(Turn::Right);
        assert_eq!((doc.width, doc.height, doc.turns), (100.0, 200.0, 1));
        // Le haut de l'image passe à droite.
        let b = doc.items[0].bounds();
        assert_eq!((b.x, b.y, b.width, b.height), (50.0, 10.0, 30.0, 50.0));
        assert_eq!(
            doc.items[1].shape,
            Shape::Arrow {
                from: Point::new(100.0, 0.0),
                to: Point::new(100.0, 200.0),
            }
        );
        let c = doc.crop.unwrap();
        assert_eq!((c.x, c.y, c.width, c.height), (60.0, 0.0, 40.0, 100.0));
    }

    #[test]
    fn left_undoes_right_and_four_turns_come_back() {
        let mut doc = Document::new(400.0, 300.0);
        doc.items.push(rect(10.0, 20.0));
        doc.items.push(Item {
            shape: Shape::Text {
                origin: Point::new(150.0, 140.0),
                text: "Bonjour".into(),
                size: 18.0,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.items.push(Item {
            shape: Shape::Number {
                center: Point::new(30.0, 40.0),
                value: 1,
                series: 0,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        let close = |a: &Document, b: &Document| {
            assert_eq!((a.width, a.height, a.turns), (b.width, b.height, b.turns));
            for (x, y) in a.items.iter().zip(&b.items) {
                let (x, y) = (x.bounds(), y.bounds());
                assert!((x.x - y.x).abs() < 1e-9 && (x.y - y.y).abs() < 1e-9);
                assert!((x.width - y.width).abs() < 1e-9);
            }
        };
        let start = doc.clone();
        doc.rotate(Turn::Right);
        doc.rotate(Turn::Left);
        close(&doc, &start);
        for _ in 0..4 {
            doc.rotate(Turn::Left);
        }
        close(&doc, &start);
    }

    #[test]
    fn a_text_near_an_edge_stays_inside_after_a_turn() {
        let mut doc = Document::new(600.0, 200.0);
        doc.items.push(Item {
            shape: Shape::Text {
                origin: Point::new(5.0, 170.0),
                text: "Au bord".into(),
                size: 20.0,
            },
            color: Rgba::RED,
            width: 4.0,
        });
        doc.rotate(Turn::Right);
        let b = doc.items[0].bounds();
        assert!(b.x >= 0.0 && b.y >= 0.0);
        assert!(b.x + b.width <= doc.width && b.y + b.height <= doc.height);
    }

    #[test]
    fn projects_saved_before_rotation_still_open() {
        let doc = Document::from_json(r#"{"width":10.0,"height":20.0,"crop":null,"items":[]}"#);
        assert_eq!(doc.expect("ancien projet lisible").turns, 0);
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
        assert_eq!(doc.next_number(Rgba::RED, 0, 1), 1);
        doc.items.push(Item {
            shape: Shape::Number {
                center: Point::new(0.0, 0.0),
                value: 3,
                series: 0,
            },
            color: Rgba::RED,
            width: 2.0,
        });
        assert_eq!(doc.next_number(Rgba::RED, 0, 1), 4);
        assert_eq!(Tool::from_key('R'), Some(Tool::Rect));
        assert_eq!(Tool::from_key('z'), None);
        let head = arrow_head(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 4.0);
        assert_eq!(head[0], Point::new(100.0, 0.0));
        assert!(head[1].x < 100.0 && head[2].x < 100.0);
        assert!((head[1].y + head[2].y).abs() < 1e-9);
    }
}
