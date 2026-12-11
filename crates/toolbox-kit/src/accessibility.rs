//! Permission « Accessibilité », et ce qu'elle permet : coller (⌘V) ou faire
//! défiler dans une autre app, et voir le clavier et les clics hors de l'app.
//!
//! Sans elle, l'app fait moins (copier au lieu de coller…) et le dit.

use objc2_application_services::{
    AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};

use crate::system;

/// Réglages Système → Confidentialité et sécurité → Accessibilité.
const SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Code de la touche V (physique : V sur AZERTY comme sur QWERTY).
const KEY_V: u16 = 9;

/// Vrai si l'app peut envoyer des frappes aux autres apps.
/// `prompt` : si la permission manque, afficher l'invite système (une fois).
pub fn is_trusted(prompt: bool) -> bool {
    // SAFETY: fonctions d'ApplicationServices sans précondition ; le dictionnaire
    // associe la clé documentée à un booléen CoreFoundation.
    unsafe {
        if !prompt {
            return AXIsProcessTrusted();
        }
        let key: &CFString = kAXTrustedCheckOptionPrompt;
        let options =
            CFDictionary::<CFString, CFBoolean>::from_slices(&[key], &[CFBoolean::new(true)]);
        AXIsProcessTrustedWithOptions(Some(options.as_opaque()))
    }
}

/// Ouvre le volet Accessibilité de Réglages Système.
pub fn open_settings() {
    system::open_url(SETTINGS_URL);
}

/// Envoie ⌘V à l'app au premier plan. Rend faux si les événements n'ont pas pu
/// être créés (permission absente : ils sont alors ignorés par le système).
pub fn post_paste() -> bool {
    let Some(down) = CGEvent::new_keyboard_event(None, KEY_V, true) else {
        return false;
    };
    let Some(up) = CGEvent::new_keyboard_event(None, KEY_V, false) else {
        return false;
    };
    CGEvent::set_flags(Some(&down), CGEventFlags::MaskCommand);
    CGEvent::set_flags(Some(&up), CGEventFlags::MaskCommand);
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&down));
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&up));
    true
}

/// Comment simuler la molette : certaines apps (navigateurs Chromium : Brave,
/// Chrome…) ignorent un simple cran de molette et n'écoutent qu'un geste de
/// trackpad complet (début, mouvements, fin).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollStyle {
    /// Un seul évènement de molette, en pixels.
    Wheel,
    /// Un geste de trackpad : pointeur annoncé, puis début, mouvements, fin.
    Gesture,
}

fn scroll_event(pixels: i32, at: (f64, f64), phase: Option<i64>) -> bool {
    use objc2_core_graphics::CGEventField;
    let Some(event) = CGEvent::new_scroll_wheel_event2(
        None,
        objc2_core_graphics::CGScrollEventUnit::Pixel,
        1,
        pixels,
        0,
        0,
    ) else {
        return false;
    };
    CGEvent::set_location(
        Some(&event),
        objc2_core_foundation::CGPoint::new(at.0, at.1),
    );
    if let Some(phase) = phase {
        CGEvent::set_integer_value_field(
            Some(&event),
            CGEventField::ScrollWheelEventScrollPhase,
            phase,
        );
    }
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    true
}

/// Fait défiler de `points` vers le bas le contenu sous `at` (coordonnées de
/// l'écran, origine en haut à gauche de l'écran principal), sans bouger le pointeur.
pub fn post_scroll(points: f64, at: (f64, f64), style: ScrollStyle) -> bool {
    let amount = -(points.round() as i32);
    match style {
        ScrollStyle::Wheel => scroll_event(amount, at, None),
        ScrollStyle::Gesture => {
            // Phases de défilement (CGScrollPhase) : début, changement, fin.
            const BEGAN: i64 = 1;
            const CHANGED: i64 = 2;
            const ENDED: i64 = 4;
            // Le pointeur « entre » dans la vue : Chromium cible ce qu'il survole.
            if let Some(moved) = CGEvent::new_mouse_event(
                None,
                objc2_core_graphics::CGEventType::MouseMoved,
                objc2_core_foundation::CGPoint::new(at.0, at.1),
                objc2_core_graphics::CGMouseButton::Left,
            ) {
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&moved));
            }
            const PARTS: i32 = 10;
            let mut ok = scroll_event(0, at, Some(BEGAN));
            let mut sent = 0;
            for i in 1..=PARTS {
                let target = amount * i / PARTS;
                ok &= scroll_event(target - sent, at, Some(CHANGED));
                sent = target;
            }
            ok & scroll_event(0, at, Some(ENDED))
        }
    }
}

/// Place le pointeur à `at` (coordonnées de l'écran, origine en haut à gauche de
/// l'écran principal). macOS envoie la molette à ce qui est sous le pointeur.
pub fn move_pointer(at: (f64, f64)) {
    let _ = objc2_core_graphics::CGWarpMouseCursorPosition(objc2_core_foundation::CGPoint::new(
        at.0, at.1,
    ));
}

/// Surveille le clavier et les clics dans les autres apps (sans les intercepter).
/// La surveillance s'arrête quand la valeur est détruite.
pub struct GlobalMonitor {
    token: objc2::rc::Retained<objc2::runtime::AnyObject>,
}

impl GlobalMonitor {
    /// `on_event` reçoit chaque touche enfoncée et chaque clic (gauche, droit, autre).
    pub fn keys_and_clicks(on_event: fn(&objc2_app_kit::NSEvent)) -> Option<Self> {
        use objc2_app_kit::{NSEvent, NSEventMask};
        let mask = NSEventMask::KeyDown
            | NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::OtherMouseDown;
        let block = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
            // SAFETY: AppKit passe un événement valide pendant l'appel.
            on_event(unsafe { event.as_ref() });
        });
        let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block)?;
        Some(Self { token })
    }
}

impl Drop for GlobalMonitor {
    fn drop(&mut self) {
        // SAFETY: jeton rendu par `addGlobalMonitorForEventsMatchingMask:handler:`.
        unsafe { objc2_app_kit::NSEvent::removeMonitor(&self.token) };
    }
}
