//! Miniatures des images copiées, calculées une fois à la capture.

use nfp_core::Format;
use nfp_core::capture::uti;
use objc2::AllocAnyThread;
use objc2_app_kit::{
    NSBitmapFormat, NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSImage,
};
use objc2_foundation::{NSData, NSDictionary, NSRect};

/// Plus grand côté d'une miniature, en pixels (cartes de 220 points en Retina).
pub const MAX_SIDE: f64 = 440.0;

/// PNG réduit de la première image trouvée dans `formats`.
pub fn make_png(formats: &[Format]) -> Option<Vec<u8>> {
    let source = uti::IMAGES
        .iter()
        .find_map(|u| formats.iter().find(|f| f.uti == *u))?;
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&source.data))?;
    let size = image.size();
    if size.width <= 0.0 || size.height <= 0.0 {
        return None;
    }
    let scale = (MAX_SIDE / size.width.max(size.height)).min(1.0);
    let width = (size.width * scale).round().max(1.0);
    let height = (size.height * scale).round().max(1.0);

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
    image.drawInRect(NSRect::new(
        objc2_foundation::NSPoint::ZERO,
        objc2_foundation::NSSize::new(width, height),
    ));
    context.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();

    // SAFETY: dictionnaire de propriétés vide, type PNG valide.
    let png = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(png.to_vec())
}
