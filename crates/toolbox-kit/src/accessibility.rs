//! Permission « Accessibilité » et collage simulé dans l'app active.
//!
//! Coller pour de vrai (⌘V) dans une autre app demande cette permission ;
//! sans elle, l'app se contente de copier et le dit à l'utilisateur.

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
