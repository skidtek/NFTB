//! La capsule de la barre des menus. Monochrome (« template ») : chaque état se
//! reconnaît à sa forme, pleine ou en contour, et à son symbole.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSBezierPath, NSColor, NSCompositingOperation, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSGraphicsContext, NSImage,
    NSImageSymbolConfiguration,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSPoint, NSRect, NSSize, NSString};
use toolbox_kit::menu_bar::drawn_image;

const HEIGHT: f64 = 18.0;
const CAPSULE: f64 = 16.0;
const PADDING: f64 = 7.0;
const GLYPH: f64 = 10.0;
const GAP: f64 = 3.0;

/// Ce que montre la capsule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub text: Option<String>,
    pub symbol: Option<&'static str>,
    /// Pleine (texte en creux) ou en contour.
    pub filled: bool,
    /// Textes dont la place est réservée : la largeur ne change pas d'un état à l'autre.
    pub reserve: Vec<String>,
}

fn string(text: &str) -> Retained<NSAttributedString> {
    // SAFETY: constantes AppKit fournies par le système.
    let (font_key, color_key, weight) = unsafe {
        (
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            objc2_app_kit::NSFontWeightSemibold,
        )
    };
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(11.0, weight);
    let color = NSColor::blackColor();
    let values: [&AnyObject; 2] = [&font, &color];
    let attributes = NSDictionary::from_slices(&[font_key, color_key], &values);
    // SAFETY: les attributs sont une police et une couleur, comme attendu.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(text),
            Some(&attributes),
        )
    }
}

fn symbol(name: &str) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        None,
    )?;
    // SAFETY: constante AppKit fournie par le système.
    let weight = unsafe { objc2_app_kit::NSFontWeightSemibold };
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(9.0, weight);
    Some(image.imageWithSymbolConfiguration(&config).unwrap_or(image))
}

pub fn image(look: &Look) -> Retained<NSImage> {
    let text = look.text.as_deref().map(string);
    let glyph = look.symbol.and_then(symbol);
    let widest = look
        .reserve
        .iter()
        .map(|t| string(t).size().width.ceil())
        .fold(0.0, f64::max);
    let width = widest + GLYPH + GAP + 2.0 * PADDING;
    let filled = look.filled;
    drawn_image(width, HEIGHT, move |rect| {
        let frame = NSRect::new(
            NSPoint::new(rect.origin.x, rect.origin.y + (HEIGHT - CAPSULE) / 2.0),
            NSSize::new(rect.size.width, CAPSULE),
        );
        NSColor::blackColor().set();
        if filled {
            let radius = CAPSULE / 2.0;
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, radius, radius).fill();
        } else {
            let line = 1.25;
            let inner = NSRect::new(
                NSPoint::new(frame.origin.x + line / 2.0, frame.origin.y + line / 2.0),
                NSSize::new(frame.size.width - line, frame.size.height - line),
            );
            let radius = inner.size.height / 2.0;
            let path =
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inner, radius, radius);
            path.setLineWidth(line);
            path.stroke();
        }
        // Symbole et texte centrés ensemble ; en creux dans une capsule pleine.
        let glyph_size = glyph.as_ref().map(|g| {
            let size = g.size();
            let scale = (GLYPH / size.width.max(size.height)).min(1.0);
            NSSize::new(size.width * scale, size.height * scale)
        });
        let text_size = text.as_ref().map(|t| t.size());
        let total = glyph_size.map_or(0.0, |s| s.width)
            + text_size.map_or(0.0, |s| s.width)
            + if glyph_size.is_some() && text_size.is_some() {
                GAP
            } else {
                0.0
            };
        let mut x = rect.origin.x + (rect.size.width - total) / 2.0;
        let operation = if filled {
            NSCompositingOperation::DestinationOut
        } else {
            NSCompositingOperation::SourceOver
        };
        if let (Some(glyph), Some(size)) = (&glyph, glyph_size) {
            let place = NSRect::new(
                NSPoint::new(x, rect.origin.y + (HEIGHT - size.height) / 2.0),
                size,
            );
            glyph.drawInRect_fromRect_operation_fraction(place, NSRect::ZERO, operation, 1.0);
            x += size.width + GAP;
        }
        if let (Some(text), Some(size)) = (&text, text_size)
            && let Some(context) = NSGraphicsContext::currentContext()
        {
            context.saveGraphicsState();
            context.setCompositingOperation(operation);
            text.drawAtPoint(NSPoint::new(
                x,
                rect.origin.y + (HEIGHT - size.height) / 2.0,
            ));
            context.restoreGraphicsState();
        }
    })
}
