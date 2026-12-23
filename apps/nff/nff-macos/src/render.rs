//! Dessin d'un document annoté, dans le contexte graphique courant, en
//! coordonnées du document (points, origine en haut à gauche : contexte
//! « retourné »). Le même code sert à l'écran et à l'export : ce qu'on voit est
//! ce qu'on exporte.

use nff_core::annotate::{Document, Frame, Item, Point, Rgba, Shape, arrow_head, number_radius};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSBezierPath, NSColor, NSCompositingOperation, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSGraphicsContext, NSImage, NSImageInterpolation,
    NSLineCapStyle, NSLineJoinStyle, NSStringDrawing, NSWindingRule,
};
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage,
    CGImageAlphaInfo, CGInterpolationQuality,
};
use objc2_foundation::{NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// L'image de fond et son échelle (pixels par point).
pub struct Base<'a> {
    pub image: &'a NSImage,
    pub cg: &'a CGImage,
    pub scale: f64,
}

fn intersection(a: NSRect, b: NSRect) -> Option<NSRect> {
    let x0 = a.origin.x.max(b.origin.x);
    let y0 = a.origin.y.max(b.origin.y);
    let x1 = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let y1 = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    (x1 > x0 && y1 > y0).then(|| NSRect::new(NSPoint::new(x0, y0), NSSize::new(x1 - x0, y1 - y0)))
}

fn ns_rect(f: Frame) -> NSRect {
    NSRect::new(NSPoint::new(f.x, f.y), NSSize::new(f.width, f.height))
}

fn ns_point(p: Point) -> NSPoint {
    NSPoint::new(p.x, p.y)
}

pub fn ns_color(c: Rgba) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c.r, c.g, c.b, c.a)
}

fn draw_image(image: &NSImage, rect: NSRect, interpolation: Option<NSImageInterpolation>) {
    let context = NSGraphicsContext::currentContext();
    if let (Some(context), Some(i)) = (&context, interpolation) {
        context.setImageInterpolation(i);
    }
    // SAFETY: image valide, rectangles en points, pas d'indices.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            rect,
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            1.0,
            true,
            None,
        )
    };
    if let Some(context) = context {
        context.setImageInterpolation(NSImageInterpolation::Default);
    }
}

/// Zone floutée ou pixellisée : réduite puis agrandie, lissée ou en blocs.
/// Force du flou ou taille des blocs, en points, selon l'épaisseur choisie
/// (Fin, Moyen, Épais) : réglable dans l'éditeur même, sans passer par les Réglages.
fn blur_amount(width: f64, pixelate: bool) -> f64 {
    if pixelate {
        (width * 4.0).clamp(6.0, 40.0)
    } else {
        (width * 6.0).clamp(10.0, 60.0)
    }
}

fn draw_blur(base: &Base, frame: Frame, pixelate: bool, width: f64) {
    let pixels = CGRect::new(
        CGPoint::new(frame.x * base.scale, frame.y * base.scale),
        CGSize::new(frame.width * base.scale, frame.height * base.scale),
    );
    let Some(region) = CGImage::with_image_in_rect(Some(base.cg), pixels) else {
        return;
    };
    let amount = blur_amount(width, pixelate);
    let factor = amount * base.scale;
    let width = ((pixels.size.width / factor).ceil() as usize).max(1);
    let height = ((pixels.size.height / factor).ceil() as usize).max(1);
    let Some(space) = CGColorSpace::new_device_rgb() else {
        return;
    };
    // SAFETY: tampon alloué par Core Graphics (pointeur nul).
    let Some(small) = (unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            width,
            height,
            8,
            0,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }) else {
        return;
    };
    CGContext::draw_image(
        Some(&small),
        CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(width as f64, height as f64),
        ),
        Some(&region),
    );
    let Some(reduced) = CGBitmapContextCreateImage(Some(&small)) else {
        return;
    };
    let image = NSImage::initWithCGImage_size(
        NSImage::alloc(),
        &reduced,
        NSSize::new(frame.width, frame.height),
    );
    if pixelate {
        draw_image(&image, ns_rect(frame), Some(NSImageInterpolation::None));
        return;
    }
    // Flou : l'image réduite, agrandie et superposée en 5 × 5 positions décalées
    // (moyenne progressive : la k-ième à 1/k) ; un flou de boîte doux, sans
    // les carrés d'un simple agrandissement. Rien ne déborde du cadre.
    let Some(context) = NSGraphicsContext::currentContext() else {
        return;
    };
    context.saveGraphicsState();
    NSBezierPath::clipRect(ns_rect(frame));
    context.setImageInterpolation(NSImageInterpolation::High);
    let step = amount / 4.0;
    // D'abord la copie centrée, opaque : les bords du cadre restent couverts.
    let offsets = std::iter::once((0, 0)).chain(
        (-2..=2_i32)
            .flat_map(|i| (-2..=2_i32).map(move |j| (i, j)))
            .filter(|&(i, j)| (i, j) != (0, 0)),
    );
    let mut k = 0.0;
    for (i, j) in offsets {
        {
            k += 1.0;
            let shifted = NSRect::new(
                NSPoint::new(frame.x + f64::from(i) * step, frame.y + f64::from(j) * step),
                NSSize::new(frame.width, frame.height),
            );
            // SAFETY: image valide, rectangles en points, pas d'indices.
            unsafe {
                image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                    shifted,
                    NSRect::ZERO,
                    NSCompositingOperation::SourceOver,
                    1.0 / k,
                    true,
                    None,
                )
            };
        }
    }
    context.setImageInterpolation(NSImageInterpolation::Default);
    context.restoreGraphicsState();
}

fn text_attributes(
    size: f64,
    color: &NSColor,
    bold: bool,
) -> Retained<NSDictionary<NSAttributedStringKey, AnyObject>> {
    let font = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    };
    // SAFETY: constantes AppKit fournies par le système.
    let keys: [&NSAttributedStringKey; 2] =
        unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
    NSDictionary::from_slices(&keys, &values)
}

/// Un objet annoté.
pub fn draw_item(base: &Base, item: &Item) {
    let color = ns_color(item.color);
    match &item.shape {
        Shape::Arrow { from, to } => {
            let head = arrow_head(*from, *to, item.width);
            // La ligne s'arrête au pied de la pointe, qui reste nette.
            let foot = Point::new((head[1].x + head[2].x) / 2.0, (head[1].y + head[2].y) / 2.0);
            let line = NSBezierPath::bezierPath();
            line.moveToPoint(ns_point(*from));
            line.lineToPoint(ns_point(foot));
            line.setLineWidth(item.width);
            line.setLineCapStyle(NSLineCapStyle::Round);
            color.setStroke();
            line.stroke();
            let tip = NSBezierPath::bezierPath();
            tip.moveToPoint(ns_point(head[0]));
            tip.lineToPoint(ns_point(head[1]));
            tip.lineToPoint(ns_point(head[2]));
            tip.closePath();
            color.setFill();
            tip.fill();
        }
        Shape::Line { from, to } => {
            let line = NSBezierPath::bezierPath();
            line.moveToPoint(ns_point(*from));
            line.lineToPoint(ns_point(*to));
            line.setLineWidth(item.width);
            line.setLineCapStyle(NSLineCapStyle::Round);
            color.setStroke();
            line.stroke();
        }
        Shape::Rect { frame, filled } => {
            let path =
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(ns_rect(*frame), 3.0, 3.0);
            if *filled {
                color.setFill();
                path.fill();
            } else {
                path.setLineWidth(item.width);
                color.setStroke();
                path.stroke();
            }
        }
        Shape::Ellipse { frame, filled } => {
            let path = NSBezierPath::bezierPathWithOvalInRect(ns_rect(*frame));
            if *filled {
                color.setFill();
                path.fill();
            } else {
                path.setLineWidth(item.width);
                color.setStroke();
                path.stroke();
            }
        }
        Shape::Text { origin, text, size } => {
            let attributes = text_attributes(*size, &color, true);
            // SAFETY: dictionnaire d'attributs aux types attendus.
            unsafe {
                NSString::from_str(text)
                    .drawAtPoint_withAttributes(ns_point(*origin), Some(&attributes))
            };
        }
        Shape::Highlight { points } => {
            let Some(first) = points.first() else { return };
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(ns_point(*first));
            for p in &points[1..] {
                path.lineToPoint(ns_point(*p));
            }
            path.setLineWidth(item.width * 4.0);
            path.setLineCapStyle(NSLineCapStyle::Round);
            path.setLineJoinStyle(NSLineJoinStyle::Round);
            ns_color(item.color.with_alpha(0.35)).setStroke();
            path.stroke();
        }
        Shape::Blur { frame, pixelate } => draw_blur(base, *frame, *pixelate, item.width),
        Shape::Number { center, value, .. } => {
            let r = number_radius(item.width);
            let disc = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                NSPoint::new(center.x - r, center.y - r),
                NSSize::new(2.0 * r, 2.0 * r),
            ));
            color.setFill();
            disc.fill();
            // Chiffre noir ou blanc selon la couleur : toujours lisible (≥ 3:1).
            let ink = if item.color.wants_dark_text() {
                NSColor::blackColor()
            } else {
                NSColor::whiteColor()
            };
            let attributes = text_attributes(r * 1.1, &ink, true);
            let text = NSString::from_str(&value.to_string());
            // SAFETY: idem.
            let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
            // SAFETY: idem.
            unsafe {
                text.drawAtPoint_withAttributes(
                    NSPoint::new(center.x - size.width / 2.0, center.y - size.height / 2.0),
                    Some(&attributes),
                )
            };
        }
    }
}

/// Le document : image, objets, et (à l'écran) sélection et recadrage.
/// `visible` : la partie à redessiner (vue retournée, origine en haut). Seule
/// cette partie de l'image est dessinée : une capture défilante de plusieurs
/// milliers de points reste fluide. `None` : tout (export).
pub fn draw_document(
    base: &Base,
    doc: &Document,
    live: Option<&Item>,
    selected: Option<usize>,
    visible: Option<NSRect>,
) {
    let whole = NSRect::new(NSPoint::ZERO, NSSize::new(doc.width, doc.height));
    match visible.map(|v| intersection(v, whole)) {
        Some(Some(part)) => {
            // L'image, elle, a son origine en bas.
            let from = NSRect::new(
                NSPoint::new(part.origin.x, doc.height - part.origin.y - part.size.height),
                part.size,
            );
            // SAFETY: image valide, rectangles en points dans ses limites.
            unsafe {
                base.image
                    .drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                        part,
                        from,
                        NSCompositingOperation::SourceOver,
                        1.0,
                        true,
                        None,
                    )
            };
        }
        Some(None) => {}
        None => draw_image(base.image, whole, None),
    }
    for item in doc.items.iter().chain(live) {
        draw_item(base, item);
    }
    if let Some(item) = selected.and_then(|i| doc.items.get(i)) {
        let bounds = item.bounds();
        let outline = NSBezierPath::bezierPathWithRect(ns_rect(bounds));
        outline.setLineWidth(1.0);
        let dash: [f64; 2] = [4.0, 3.0];
        // SAFETY: tableau de deux longueurs, compte exact.
        unsafe { outline.setLineDash_count_phase(dash.as_ptr(), 2, 0.0) };
        toolbox_kit::accent::color().setStroke();
        outline.stroke();
        if let Some(handle) = item.handle() {
            let square = NSBezierPath::bezierPathWithRect(NSRect::new(
                NSPoint::new(handle.x - 4.0, handle.y - 4.0),
                NSSize::new(8.0, 8.0),
            ));
            NSColor::whiteColor().setFill();
            square.fill();
            toolbox_kit::accent::color().setStroke();
            square.stroke();
        }
    }
}

/// Sélection de recadrage en attente de validation : voile autour, cadre, poignées
/// aux coins et consigne. `s` = points d'écran par unité du document, pour garder
/// des traits fins quel que soit le zoom.
pub fn draw_crop_selection(area: Frame, selection: Frame, s: f64) {
    let veil = NSBezierPath::bezierPathWithRect(ns_rect(area));
    veil.appendBezierPathWithRect(ns_rect(selection));
    veil.setWindingRule(NSWindingRule::EvenOdd);
    NSColor::colorWithWhite_alpha(0.0, 0.55).setFill();
    veil.fill();
    let border = NSBezierPath::bezierPathWithRect(ns_rect(selection));
    border.setLineWidth(1.5 / s);
    NSColor::whiteColor().setStroke();
    border.stroke();
    let h = 5.0 / s;
    for corner in selection.corners() {
        let square = NSBezierPath::bezierPathWithRect(NSRect::new(
            NSPoint::new(corner.x - h, corner.y - h),
            NSSize::new(2.0 * h, 2.0 * h),
        ));
        NSColor::whiteColor().setFill();
        square.fill();
        toolbox_kit::accent::color().setStroke();
        square.setLineWidth(1.0 / s);
        square.stroke();
    }
    // Consigne sous la sélection (au-dessus si elle touche le bas).
    let white = NSColor::whiteColor();
    let attributes = text_attributes(12.0 / s, &white, true);
    let text = NSString::from_str("↩ Recadrer   ⎋ Abandonner");
    // SAFETY: chaîne et attributs valides, dessin dans le contexte courant.
    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
    let pad = 6.0 / s;
    let below = selection.y + selection.height + pad;
    let y = if below + size.height + 2.0 * pad <= area.y + area.height {
        below
    } else {
        (selection.y - size.height - 3.0 * pad).max(area.y)
    };
    let x = selection.x + (selection.width - size.width) / 2.0 - pad;
    let pill = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        NSRect::new(
            NSPoint::new(x, y),
            NSSize::new(size.width + 2.0 * pad, size.height + pad),
        ),
        6.0 / s,
        6.0 / s,
    );
    NSColor::colorWithWhite_alpha(0.0, 0.75).setFill();
    pill.fill();
    // SAFETY: idem.
    unsafe {
        text.drawAtPoint_withAttributes(NSPoint::new(x + pad, y + pad / 2.0), Some(&attributes))
    };
}

/// L'image tournée de `turns` quarts de tour vers la droite, pixel pour pixel.
pub fn turned(cg: &CGImage, turns: u8) -> Option<objc2_core_foundation::CFRetained<CGImage>> {
    let width = CGImage::width(Some(cg));
    let height = CGImage::height(Some(cg));
    let (w, h) = (width as f64, height as f64);
    // Repère de Core Graphics : origine en bas à gauche.
    let (a, b, c, d, tx, ty) = match turns % 4 {
        0 => return Some(cg.into()),
        1 => (0.0, -1.0, 1.0, 0.0, 0.0, w),
        2 => (-1.0, 0.0, 0.0, -1.0, w, h),
        _ => (0.0, 1.0, -1.0, 0.0, h, 0.0),
    };
    let size = if turns % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };
    let space = CGImage::color_space(Some(cg))
        .filter(|s| CGColorSpace::supports_output(s))
        .or_else(CGColorSpace::new_device_rgb)?;
    // SAFETY: tampon alloué par Core Graphics (pointeur nul, lignes calculées).
    let context = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            size.0,
            size.1,
            8,
            0,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::None);
    CGContext::concat_ctm(Some(&context), CGAffineTransform { a, b, c, d, tx, ty });
    CGContext::draw_image(
        Some(&context),
        CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w, h)),
        Some(cg),
    );
    CGBitmapContextCreateImage(Some(&context))
}

/// L'image exportée : objets aplatis sur l'image, recadrée, en pixels réels.
pub fn export(base: &Base, doc: &Document) -> Option<objc2_core_foundation::CFRetained<CGImage>> {
    let crop = doc.crop.unwrap_or(Frame {
        x: 0.0,
        y: 0.0,
        width: doc.width,
        height: doc.height,
    });
    let width = (crop.width * base.scale).round().max(1.0) as usize;
    let height = (crop.height * base.scale).round().max(1.0) as usize;
    let space = CGColorSpace::new_device_rgb()?;
    // SAFETY: tampon alloué par Core Graphics (pointeur nul).
    let context = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            width,
            height,
            8,
            0,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    // Repère du document : origine en haut à gauche, en points, recadré.
    CGContext::translate_ctm(Some(&context), 0.0, height as f64);
    CGContext::scale_ctm(Some(&context), base.scale, -base.scale);
    CGContext::translate_ctm(Some(&context), -crop.x, -crop.y);
    let graphics = NSGraphicsContext::graphicsContextWithCGContext_flipped(&context, true);
    let previous = NSGraphicsContext::currentContext();
    NSGraphicsContext::setCurrentContext(Some(&graphics));
    draw_document(base, doc, None, None, None);
    graphics.flushGraphics();
    NSGraphicsContext::setCurrentContext(previous.as_deref());
    CGBitmapContextCreateImage(Some(&context))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 3 × 2 pixels tous différents.
    fn sample() -> (Vec<u8>, objc2_core_foundation::CFRetained<CGImage>) {
        let data: Vec<u8> = (0..6u8)
            .flat_map(|i| [i * 40, 255 - i * 40, 7, 255])
            .collect();
        let image = crate::capture::from_rgba(&data, 3, 2, None).expect("image");
        (data, image)
    }

    fn reds(image: &CGImage) -> (Vec<u8>, usize, usize) {
        let (data, width, height) = crate::capture::rgba(image).expect("pixels");
        (data.chunks(4).map(|p| p[0] / 40).collect(), width, height)
    }

    #[test]
    fn quarter_turns_move_each_pixel_exactly() {
        let (_, image) = sample();
        assert_eq!(reds(&image), (vec![0, 1, 2, 3, 4, 5], 3, 2));
        let right = turned(&image, 1).unwrap();
        assert_eq!(reds(&right), (vec![3, 0, 4, 1, 5, 2], 2, 3));
        let half = turned(&image, 2).unwrap();
        assert_eq!(reds(&half), (vec![5, 4, 3, 2, 1, 0], 3, 2));
        let left = turned(&image, 3).unwrap();
        assert_eq!(reds(&left), (vec![2, 5, 1, 4, 0, 3], 2, 3));
    }

    #[test]
    fn four_turns_give_the_same_pixels_back() {
        let (data, image) = sample();
        let mut turning = image;
        for _ in 0..4 {
            turning = turned(&turning, 1).unwrap();
        }
        assert_eq!(crate::capture::rgba(&turning).unwrap().0, data);
    }
}
