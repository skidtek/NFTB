//! Pipette : la loupe système de macOS (`NSColorSampler`), puis conversion de la
//! couleur prélevée en sRGB et en Display P3.

use block2::RcBlock;
use nff_core::color::Rgb;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};

/// Une couleur prélevée, dans les deux espaces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Picked {
    pub srgb: Rgb,
    pub p3: Rgb,
}

fn components(color: &NSColor, space: &NSColorSpace) -> Option<Rgb> {
    let c = color.colorUsingColorSpace(space)?;
    Some(Rgb {
        r: c.redComponent(),
        g: c.greenComponent(),
        b: c.blueComponent(),
    })
}

/// Une couleur dans les deux espaces (sRGB d'abord : c'est la référence du HEX).
pub fn convert(color: &NSColor) -> Option<Picked> {
    Some(Picked {
        srgb: components(color, &NSColorSpace::sRGBColorSpace())?,
        p3: components(color, &NSColorSpace::displayP3ColorSpace())?,
    })
}

/// Une couleur de l'historique (HEX sRGB), dans les deux espaces.
pub fn from_hex(hex: &str) -> Option<Picked> {
    let srgb = Rgb::from_hex(hex)?;
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(srgb.r, srgb.g, srgb.b, 1.0);
    convert(&color)
}

/// Couleur AppKit d'une couleur sRGB (pastilles du panneau).
pub fn ns_color(rgb: Rgb) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(rgb.r, rgb.g, rgb.b, 1.0)
}

/// Affiche la loupe système ; `done` reçoit la couleur, ou `None` si ⎋.
pub fn pick(done: fn(Option<Picked>)) {
    let block = RcBlock::new(move |color: *mut NSColor| {
        // SAFETY: AppKit passe une couleur valide, ou nil si l'utilisateur annule.
        let color = unsafe { color.as_ref() };
        done(color.and_then(convert));
    });
    let sampler = NSColorSampler::new();
    // SAFETY: le bloc est copié par AppKit ; l'échantillonneur est retenu par
    // AppKit jusqu'à la fin de la session.
    unsafe { sampler.showSamplerWithSelectionHandler(&block) };
}
