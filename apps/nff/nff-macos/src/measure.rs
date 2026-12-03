//! Mesure au pixel (⌃⌥M) : l'écran sous le pointeur est figé (capturé), puis le
//! calque montre le cadre de l'élément survolé et ses dimensions. Glisser trace
//! une mesure à la main ; ⇧ maintenu mesure l'écart avec un second élément ;
//! un clic copie les dimensions ; ⎋ quitte.

use nff_core::geometry::Rect;
use nff_core::measure::{self, CopyFormat, PixelRect, Pixels, Unit};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// L'écran figé : ses pixels RGBA et sa place en points.
pub struct Frozen {
    data: Vec<u8>,
    width: usize,
    height: usize,
    /// Pixels par point (2 sur Retina).
    pub scale: f64,
    /// Cadre de l'écran en points (coordonnées AppKit globales).
    frame: Rect,
}

/// Ordre des octets : RGBA dans l'ordre de la mémoire.
const BYTE_ORDER_32_BIG: u32 = 4 << 12;

impl Frozen {
    /// Redessine l'image capturée dans un tampon RGBA 8 bits connu.
    pub fn new(image: &CGImage, frame: Rect) -> Option<Self> {
        let width = CGImage::width(Some(image));
        let height = CGImage::height(Some(image));
        let mut data = vec![0u8; width * height * 4];
        let space = CGColorSpace::new_device_rgb()?;
        // SAFETY: tampon de `width × height × 4` octets, vivant pendant le dessin.
        let context = unsafe {
            CGBitmapContextCreate(
                data.as_mut_ptr().cast(),
                width,
                height,
                8,
                width * 4,
                Some(&space),
                CGImageAlphaInfo::PremultipliedLast.0 | BYTE_ORDER_32_BIG,
            )
        }?;
        CGContext::draw_image(
            Some(&context),
            CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(width as f64, height as f64),
            ),
            Some(image),
        );
        drop(context);
        Some(Self {
            data,
            width,
            height,
            scale: width as f64 / frame.width.max(1.0),
            frame,
        })
    }

    fn pixels(&self) -> Pixels<'_> {
        Pixels {
            data: &self.data,
            width: self.width,
            height: self.height,
        }
    }

    /// Point global → pixel de l'image (origine en haut à gauche).
    pub fn to_pixel(&self, p: NSPoint) -> Option<(usize, usize)> {
        let x = (p.x - self.frame.x) * self.scale;
        let y = (self.frame.y + self.frame.height - p.y) * self.scale;
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.width && (y as usize) < self.height)
            .then_some((x as usize, y as usize))
    }

    /// Pixels → cadre global en points.
    pub fn to_points(&self, r: PixelRect) -> NSRect {
        let s = self.scale;
        NSRect::new(
            NSPoint::new(
                self.frame.x + r.x as f64 / s,
                self.frame.y + self.frame.height - r.bottom() as f64 / s,
            ),
            NSSize::new(r.width as f64 / s, r.height as f64 / s),
        )
    }

    /// Cadre global en points → pixels.
    pub fn rect_to_pixels(&self, r: Rect) -> PixelRect {
        let s = self.scale;
        let x = ((r.x - self.frame.x) * s).max(0.0) as usize;
        let y = ((self.frame.y + self.frame.height - r.y - r.height) * s).max(0.0) as usize;
        PixelRect {
            x,
            y,
            width: ((r.width * s) as usize).min(self.width.saturating_sub(x)),
            height: ((r.height * s) as usize).min(self.height.saturating_sub(y)),
        }
    }

    pub fn element_at(&self, p: NSPoint, tolerance: u8) -> Option<PixelRect> {
        let (x, y) = self.to_pixel(p)?;
        self.pixels().element_at(x, y, tolerance)
    }
}

/// Un cadre à dessiner (points globaux) et son étiquette.
pub type Mark = (NSRect, Option<String>);
/// Un repère : segment et sa mesure.
pub type Guide = (NSPoint, NSPoint, String);

/// Ce que fait la mesure.
pub struct Session {
    pub frozen: Frozen,
    /// Élément (ou mesure à la main) en cours.
    pub current: Option<PixelRect>,
    /// Premier élément quand ⇧ est maintenu, pour l'écart.
    pub anchor: Option<PixelRect>,
    /// Second élément (⇧).
    pub other: Option<PixelRect>,
    /// Début d'un glisser (points globaux).
    pub drag_start: Option<NSPoint>,
    /// Le glisser a vraiment bougé (sinon c'est un clic).
    pub dragged: bool,
}

impl Session {
    pub fn new(frozen: Frozen) -> Self {
        Self {
            frozen,
            current: None,
            anchor: None,
            other: None,
            drag_start: None,
            dragged: false,
        }
    }

    /// Cadres et repères à dessiner.
    pub fn marks(&self, unit: Unit) -> (Vec<Mark>, Vec<Guide>) {
        let scale = self.frozen.scale;
        let mut marks = Vec::new();
        let mut guides = Vec::new();
        if let Some(rect) = self.current {
            marks.push((
                self.frozen.to_points(rect),
                Some(measure::label(rect, scale, unit)),
            ));
        }
        if let (Some(a), Some(b)) = (self.anchor, self.other) {
            marks.push((
                self.frozen.to_points(b),
                Some(measure::label(b, scale, unit)),
            ));
            let (dx, dy) = measure::gaps(a, b);
            let pa = self.frozen.to_points(a);
            let pb = self.frozen.to_points(b);
            let amount = |px: usize| match unit {
                Unit::Points => format!("{} pt", (px as f64 / scale).round()),
                Unit::Pixels => format!("{px} px"),
            };
            if dx > 0 {
                let y = pa.origin.y + pa.size.height / 2.0;
                let (from, to) = if pb.origin.x >= pa.origin.x + pa.size.width {
                    (pa.origin.x + pa.size.width, pb.origin.x)
                } else {
                    (pb.origin.x + pb.size.width, pa.origin.x)
                };
                guides.push((NSPoint::new(from, y), NSPoint::new(to, y), amount(dx)));
            }
            if dy > 0 {
                let x = pa.origin.x + pa.size.width / 2.0;
                let (from, to) = if pb.origin.y + pb.size.height <= pa.origin.y {
                    (pa.origin.y, pb.origin.y + pb.size.height)
                } else {
                    (pa.origin.y + pa.size.height, pb.origin.y)
                };
                guides.push((NSPoint::new(x, from), NSPoint::new(x, to), amount(dy)));
            }
        }
        (marks, guides)
    }

    /// Texte copié pour la mesure en cours.
    pub fn copy_text(&self, unit: Unit, format: CopyFormat) -> Option<String> {
        let rect = self.current?;
        let (points, pixels) = measure::dimensions(rect, self.frozen.scale);
        let (w, h) = match unit {
            Unit::Points => points,
            Unit::Pixels => pixels,
        };
        Some(format.text(w, h, unit))
    }
}
