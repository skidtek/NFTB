//! Miniatures des images copiées, calculées une fois à la capture.

use nfp_core::Format;
use nfp_core::capture::uti;
use objc2::AllocAnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBezierPath, NSBitmapFormat, NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSImage,
};
use objc2_foundation::{NSData, NSDictionary, NSPoint, NSRect, NSSize};

/// Plus grand côté d'une miniature, en pixels (cartes de 220 points en Retina).
pub const MAX_SIDE: f64 = 440.0;

/// Image d'une page web sur une carte, en points, et ses coins arrondis.
pub const LINK_IMAGE: NSSize = NSSize {
    width: 192.0,
    height: 98.0,
};
const LINK_CORNER: f64 = 8.0;
/// En deçà, l'image d'une page n'est qu'un pixel de suivi ou un ornement.
const MIN_SIDE: f64 = 16.0;

/// PNG réduit de la première image trouvée dans `formats`.
pub fn make_png(formats: &[Format]) -> Option<Vec<u8>> {
    let source = uti::IMAGES
        .iter()
        .find_map(|u| formats.iter().find(|f| f.uti == *u))?;
    let (image, size) = decode(&source.data)?;
    fit(&image, size, MAX_SIDE)
}

/// Icône d'un site, réduite.
pub fn site_icon(data: &[u8]) -> Option<Vec<u8>> {
    let (image, size) = decode(data)?;
    fit(&image, size, 64.0)
}

/// Image d'une page web : remplit le cadre de la carte (bords rognés), coins arrondis.
pub fn page_image(data: &[u8]) -> Option<Vec<u8>> {
    let (image, size) = decode(data)?;
    if size.width.min(size.height) < MIN_SIDE {
        return None;
    }
    // Deux pixels par point, pour les écrans Retina.
    let (width, height) = (LINK_IMAGE.width * 2.0, LINK_IMAGE.height * 2.0);
    let scale = (width / size.width).max(height / size.height);
    let drawn = NSSize::new(size.width * scale, size.height * scale);
    render(width, height, || {
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            NSRect::new(NSPoint::ZERO, NSSize::new(width, height)),
            LINK_CORNER * 2.0,
            LINK_CORNER * 2.0,
        )
        .addClip();
        image.drawInRect(NSRect::new(
            NSPoint::new((width - drawn.width) / 2.0, (height - drawn.height) / 2.0),
            drawn,
        ));
    })
}

fn decode(data: &[u8]) -> Option<(Retained<NSImage>, NSSize)> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(data))?;
    let size = image.size();
    (size.width > 0.0 && size.height > 0.0).then_some((image, size))
}

/// Réduit l'image pour que son plus grand côté tienne dans `side` pixels.
fn fit(image: &NSImage, size: NSSize, side: f64) -> Option<Vec<u8>> {
    let scale = (side / size.width.max(size.height)).min(1.0);
    let width = (size.width * scale).round().max(1.0);
    let height = (size.height * scale).round().max(1.0);

    render(width, height, || {
        image.drawInRect(NSRect::new(NSPoint::ZERO, NSSize::new(width, height)));
    })
}

/// PNG de `width` × `height` pixels, dessiné par `draw`.
fn render(width: f64, height: f64, draw: impl FnOnce()) -> Option<Vec<u8>> {
    // SAFETY: tampon alloué par AppKit (planes nul), RGBA 8 bits non planaire ;
    // la constante d'espace colorimétrique est fournie par AppKit.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            width as isize,
            height as isize,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::empty(),
            0,
            32,
        )
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    draw();
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();

    // SAFETY: dictionnaire de propriétés vide, type PNG valide.
    let png = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(png.to_vec())
}
