//! Fenêtres visibles, de la plus en avant à la plus en arrière, pour le mode
//! « fenêtre » (survol puis clic). Simple liste : la capture elle-même passe par
//! ScreenCaptureKit.

use nff_core::geometry::Rect;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

/// Une fenêtre qu'on peut capturer.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowInfo {
    pub id: u32,
    /// Cadre en points, coordonnées AppKit globales.
    pub rect: Rect,
    /// Un menu ouvert : il se ferme dès qu'on clique ailleurs, on ne peut le prendre
    /// que dans l'écran figé.
    pub menu: bool,
}

/// Niveau des menus ouverts (`kCGPopUpMenuWindowLevel`).
const MENU_LEVEL: f64 = 101.0;

fn number(dict: &NSDictionary<NSString, AnyObject>, key: &str) -> Option<f64> {
    dict.objectForKey(&NSString::from_str(key))?
        .downcast::<NSNumber>()
        .ok()
        .map(|n| n.doubleValue())
}

/// Les fenêtres des apps (niveau normal), hors NFF, de l'avant vers l'arrière.
pub fn on_screen(main_height: f64) -> Vec<WindowInfo> {
    let mut windows = with_menus(main_height);
    windows.retain(|w| !w.menu);
    windows
}

/// Les mêmes, précédées des menus ouverts.
pub fn with_menus(main_height: f64) -> Vec<WindowInfo> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, 0) else {
        return Vec::new();
    };
    // SAFETY: un CFArray de CFDictionary est « toll-free bridged » avec NSArray de
    // NSDictionary ; `list` reste vivant pendant toute la lecture.
    let array: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*(std::ptr::from_ref(&*list).cast()) };
    let own_pid = std::process::id() as f64;
    array
        .iter()
        .filter_map(|window: Retained<NSDictionary<NSString, AnyObject>>| {
            let level = number(&window, "kCGWindowLayer")?;
            let menu = level == MENU_LEVEL;
            if (level != 0.0 && !menu) || number(&window, "kCGWindowOwnerPID")? == own_pid {
                return None;
            }
            if number(&window, "kCGWindowAlpha").unwrap_or(1.0) <= 0.0 {
                return None;
            }
            let bounds = window
                .objectForKey(&NSString::from_str("kCGWindowBounds"))?
                .downcast::<NSDictionary>()
                .ok()?;
            // SAFETY: le dictionnaire des bornes contient des NSString → NSNumber.
            let bounds: &NSDictionary<NSString, AnyObject> =
                unsafe { &*(std::ptr::from_ref(&*bounds).cast()) };
            let cg = Rect::new(
                number(bounds, "X")?,
                number(bounds, "Y")?,
                number(bounds, "Width")?,
                number(bounds, "Height")?,
            );
            (cg.width >= 40.0 && cg.height >= 30.0).then(|| WindowInfo {
                id: number(&window, "kCGWindowNumber").unwrap_or(0.0) as u32,
                rect: cg.flipped(main_height),
                menu,
            })
        })
        .collect()
}
