//! Conversions de couleurs et images teintées.

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSColorSpace, NSImage, NSImageSymbolConfiguration};
use objc2_foundation::{NSArray, NSString};

/// Composantes sRGB (0 à 1) d'une couleur AppKit.
pub fn srgb_components(color: &NSColor) -> Option<(f64, f64, f64)> {
    let srgb = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some((
        srgb.redComponent(),
        srgb.greenComponent(),
        srgb.blueComponent(),
    ))
}

pub fn from_srgb(r: f64, g: f64, b: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0)
}

/// Un SF Symbol peint dans une couleur (non « template »), ex. pastille d'agenda.
pub fn tinted_symbol(symbol: &str, label: &str, color: &NSColor) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(symbol),
        Some(&NSString::from_str(label)),
    )?;
    let config =
        NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_slice(&[color]));
    image.imageWithSymbolConfiguration(&config)
}

/// Couleur sRGB avec opacité : (rouge, vert, bleu, alpha), de 0 à 1.
pub type Rgba = (f64, f64, f64, f64);

/// Fond de fenêtre système, en clair et en sombre (pour les voiles translucides).
pub const WINDOW_BACKGROUND_LIGHT: Rgba = (0.925, 0.925, 0.925, 1.0);
pub const WINDOW_BACKGROUND_DARK: Rgba = (0.196, 0.196, 0.196, 1.0);

/// Couleur qui suit le mode clair / sombre au moment de l'affichage.
///
/// `NSColor::colorWithAlphaComponent` appliqué à une couleur système la fige
/// dans l'apparence courante : une carte créée en mode sombre resterait sombre
/// après le passage en mode clair. Celle-ci choisit sa variante à chaque dessin.
pub fn adaptive(light: Rgba, dark: Rgba) -> Retained<NSColor> {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};

    let provider = RcBlock::new(
        move |appearance: NonNull<NSAppearance>| -> NonNull<NSColor> {
            // SAFETY: AppKit passe une apparence valide pendant l'appel ; les noms
            // d'apparence sont des constantes fournies par AppKit.
            let dark_mode = unsafe {
                let names = NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]);
                appearance
                    .as_ref()
                    .bestMatchFromAppearancesWithNames(&names)
                    .is_some_and(|name| name.isEqualToString(NSAppearanceNameDarkAqua))
            };
            let (r, g, b, a) = if dark_mode { dark } else { light };
            let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a);
            // La couleur rendue est mise dans le pool d'autolibération du dessin en cours.
            NonNull::new(Retained::autorelease_ptr(color)).expect("couleur non nulle")
        },
    );
    // SAFETY: le bloc est valide, AppKit le copie et l'appelle sur le thread principal.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

/// Le fond de fenêtre système, translucide, qui suit le mode clair / sombre.
pub fn translucent_window_background(alpha: f64) -> Retained<NSColor> {
    let with_alpha = |(r, g, b, _): Rgba| (r, g, b, alpha);
    adaptive(
        with_alpha(WINDOW_BACKGROUND_LIGHT),
        with_alpha(WINDOW_BACKGROUND_DARK),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use block2::RcBlock;
    use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};

    use super::*;

    /// Composante rouge de `color` telle que dessinée sous l'apparence `name`.
    fn red_under(color: &NSColor, name: &objc2_app_kit::NSAppearanceName) -> f64 {
        let appearance = NSAppearance::appearanceNamed(name).expect("apparence système");
        let red = Cell::new(-1.0);
        let block = RcBlock::new(|| {
            red.set(srgb_components(color).map_or(-1.0, |(r, _, _)| r));
        });
        appearance.performAsCurrentDrawingAppearance(&block);
        red.get()
    }

    #[test]
    fn adaptive_color_follows_the_appearance() {
        let color = translucent_window_background(0.72);
        // SAFETY: constantes d'apparence fournies par AppKit.
        let (light, dark) = unsafe {
            (
                red_under(&color, NSAppearanceNameAqua),
                red_under(&color, NSAppearanceNameDarkAqua),
            )
        };
        assert!(
            (light - WINDOW_BACKGROUND_LIGHT.0).abs() < 0.01,
            "clair : {light}"
        );
        assert!(
            (dark - WINDOW_BACKGROUND_DARK.0).abs() < 0.01,
            "sombre : {dark}"
        );
    }
}
