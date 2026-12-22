//! Raccourcis clavier globaux, via l'API Carbon `RegisterEventHotKey`.
//!
//! C'est la technique standard sur macOS (Paste, Raycast, Alfred…) : aucune
//! permission requise, et la combinaison est « avalée » (elle n'atteint pas l'app
//! au premier plan). `objc2` ne couvre pas Carbon : ce module en déclare le strict
//! minimum (5 fonctions), validé avec l'utilisateur.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ffi::c_void;
use std::fmt;

type OSStatus = i32;
type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandlerProc =
    extern "C" fn(call: EventHandlerCallRef, event: EventRef, user_data: *mut c_void) -> OSStatus;

#[repr(C)]
#[derive(Clone, Copy)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandlerProc,
        num_types: u32,
        list: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut EventHandlerRef,
    ) -> OSStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: EventTargetRef,
        options: u32,
        out_ref: *mut EventHotKeyRef,
    ) -> OSStatus;
    fn UnregisterEventHotKey(hot_key: EventHotKeyRef) -> OSStatus;
    fn GetEventParameter(
        event: EventRef,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        buffer_size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OSStatus;
}

const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

const K_EVENT_CLASS_KEYBOARD: u32 = four_cc(b"keyb");
const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
const K_EVENT_PARAM_DIRECT_OBJECT: u32 = four_cc(b"----");
const TYPE_EVENT_HOT_KEY_ID: u32 = four_cc(b"hkid");
/// Signature propre à la boîte à outils, pour reconnaître nos raccourcis.
const SIGNATURE: u32 = four_cc(b"SKST");

/// Touches de modification, au format Carbon.
pub mod modifiers {
    pub const COMMAND: u32 = 1 << 8;
    pub const SHIFT: u32 = 1 << 9;
    pub const OPTION: u32 = 1 << 11;
    pub const CONTROL: u32 = 1 << 12;
}

/// Codes de touches physiques (disposition indépendante : `V` est la touche V sur AZERTY comme QWERTY).
pub mod keys {
    pub const V: u32 = 9;
}

/// Une combinaison : touche physique + modificateurs, et le nom de la touche tel
/// que l'utilisateur la voit sur son clavier (sur AZERTY, la touche « A » n'a pas
/// le même code que sur QWERTY).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub key_code: u32,
    pub modifiers: u32,
    pub key: Cow<'static, str>,
}

impl Shortcut {
    /// Au moins ⌘, ⌃ ou ⌥ : une lettre seule (ou avec ⇧) gênerait la frappe.
    pub fn has_required_modifier(&self) -> bool {
        self.modifiers & (modifiers::COMMAND | modifiers::CONTROL | modifiers::OPTION) != 0
    }

    /// Forme texte pour les réglages : `code|modificateurs|touche`.
    pub fn to_storage(&self) -> String {
        format!("{}|{}|{}", self.key_code, self.modifiers, self.key)
    }

    pub fn from_storage(text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, '|');
        let key_code = parts.next()?.parse().ok()?;
        let modifiers = parts.next()?.parse().ok()?;
        let key = parts.next().filter(|k| !k.is_empty())?.to_owned();
        let shortcut = Self {
            key_code,
            modifiers,
            key: Cow::Owned(key),
        };
        shortcut.has_required_modifier().then_some(shortcut)
    }

    /// Le texte à donner à un élément de menu (`keyEquivalent`) : la touche en
    /// minuscule ; les modificateurs vont dans `keyEquivalentModifierMask`.
    pub fn menu_key(&self) -> String {
        let function_key = |offset: u32| char::from_u32(0xF704 + offset).map(String::from);
        let special = match self.key_code {
            49 => Some(" ".to_owned()),
            36 => Some("\r".to_owned()),
            48 => Some("\t".to_owned()),
            51 => Some("\u{8}".to_owned()),
            126 => Some("\u{F700}".to_owned()),
            125 => Some("\u{F701}".to_owned()),
            123 => Some("\u{F702}".to_owned()),
            124 => Some("\u{F703}".to_owned()),
            122 => function_key(0),
            120 => function_key(1),
            99 => function_key(2),
            118 => function_key(3),
            96 => function_key(4),
            97 => function_key(5),
            98 => function_key(6),
            100 => function_key(7),
            101 => function_key(8),
            109 => function_key(9),
            103 => function_key(10),
            111 => function_key(11),
            _ => None,
        };
        special.unwrap_or_else(|| self.key.to_lowercase())
    }
}

impl fmt::Display for Shortcut {
    /// « ⇧⌘V », dans l'ordre des menus macOS (⌃⌥⇧⌘).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (flag, symbol) in [
            (modifiers::CONTROL, "⌃"),
            (modifiers::OPTION, "⌥"),
            (modifiers::SHIFT, "⇧"),
            (modifiers::COMMAND, "⌘"),
        ] {
            if self.modifiers & flag != 0 {
                f.write_str(symbol)?;
            }
        }
        f.write_str(&self.key)
    }
}

/// Nom affiché des touches qui ne produisent pas de caractère lisible.
/// Code de la touche qui produit la lettre `ch` sur la disposition de clavier
/// en cours (AZERTY, QWERTY, QWERTZ…) : les codes de touche suivent la position
/// physique, pas la lettre. `None` si aucune touche ne la produit sans modificateur.
pub fn key_code_for(ch: char) -> Option<u32> {
    let wanted = ch.to_lowercase().next()?;
    (0u16..128)
        .find(|&code| {
            let Some(event) =
                objc2_core_graphics::CGEvent::new_keyboard_event(None, code, true)
            else {
                return false;
            };
            let mut buffer = [0u16; 4];
            let mut length = 0;
            // SAFETY: tampon de 4 caractères UTF-16 et longueur valides.
            unsafe {
                objc2_core_graphics::CGEvent::keyboard_get_unicode_string(
                    Some(&event),
                    4,
                    &mut length,
                    buffer.as_mut_ptr(),
                )
            };
            let typed = String::from_utf16_lossy(&buffer[..(length as usize).min(4)]);
            let mut chars = typed.chars();
            matches!((chars.next(), chars.next()), (Some(c), None) if c.to_lowercase().next() == Some(wanted))
        })
        .map(u32::from)
}

pub fn special_key_name(key_code: u16) -> Option<&'static str> {
    Some(match key_code {
        36 => "↩",
        48 => "⇥",
        49 => "Espace",
        51 => "⌫",
        117 => "⌦",
        115 => "↖",
        119 => "↘",
        116 => "⇞",
        121 => "⇟",
        123 => "←",
        124 => "→",
        125 => "↓",
        126 => "↑",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        _ => return None,
    })
}

/// Action d'un raccourci, avec l'identifiant Carbon qui la désigne.
type Action = (u32, fn());

thread_local! {
    /// Actions des raccourcis enregistrés, indexées par identifiant.
    static ACTIONS: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
    static HANDLER_INSTALLED: RefCell<bool> = const { RefCell::new(false) };
}

extern "C" fn on_hot_key(
    _call: EventHandlerCallRef,
    event: EventRef,
    _data: *mut c_void,
) -> OSStatus {
    let mut id = EventHotKeyID::default();
    // SAFETY: `event` est l'événement passé par Carbon pendant cet appel ; le
    // tampon a exactement la taille d'un EventHotKeyID.
    let status = unsafe {
        GetEventParameter(
            event,
            K_EVENT_PARAM_DIRECT_OBJECT,
            TYPE_EVENT_HOT_KEY_ID,
            std::ptr::null_mut(),
            size_of::<EventHotKeyID>(),
            std::ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status == 0 && id.signature == SIGNATURE {
        let action = ACTIONS.with(|a| {
            a.borrow()
                .iter()
                .find(|(i, _)| *i == id.id)
                .map(|(_, f)| *f)
        });
        if let Some(action) = action {
            action();
        }
    }
    0
}

/// Un raccourci global enregistré ; il est libéré quand cette valeur est détruite.
pub struct HotKey {
    reference: EventHotKeyRef,
    id: u32,
}

impl Drop for HotKey {
    fn drop(&mut self) {
        // SAFETY: référence rendue par RegisterEventHotKey, libérée une seule fois.
        unsafe { UnregisterEventHotKey(self.reference) };
        // En quittant, le registre peut déjà être détruit : il n'y a plus rien à retirer.
        let _ = ACTIONS.try_with(|a| a.borrow_mut().retain(|(i, _)| *i != self.id));
    }
}

/// Enregistre `shortcut` ; `action` est appelée sur le thread principal à chaque appui.
/// Échoue (code Carbon) si la combinaison est déjà prise par une autre app.
/// À appeler sur le thread principal, après le lancement de NSApplication.
pub fn register(shortcut: &Shortcut, action: fn()) -> Result<HotKey, i32> {
    // SAFETY: appels Carbon sur le thread principal ; le gestionnaire est une
    // fonction `extern "C"` statique, installée une seule fois.
    unsafe {
        let target = GetApplicationEventTarget();
        let installed = HANDLER_INSTALLED.with(|h| *h.borrow());
        if !installed {
            let spec = EventTypeSpec {
                event_class: K_EVENT_CLASS_KEYBOARD,
                event_kind: K_EVENT_HOT_KEY_PRESSED,
            };
            let status = InstallEventHandler(
                target,
                on_hot_key,
                1,
                &spec,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if status != 0 {
                return Err(status);
            }
            HANDLER_INSTALLED.with(|h| *h.borrow_mut() = true);
        }
        let id = ACTIONS.with(|a| a.borrow().iter().map(|(i, _)| *i).max().unwrap_or(0) + 1);
        let mut reference: EventHotKeyRef = std::ptr::null_mut();
        let status = RegisterEventHotKey(
            shortcut.key_code,
            shortcut.modifiers,
            EventHotKeyID {
                signature: SIGNATURE,
                id,
            },
            target,
            0,
            &mut reference,
        );
        if status != 0 {
            return Err(status);
        }
        ACTIONS.with(|a| a.borrow_mut().push((id, action)));
        Ok(HotKey { reference, id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_follows_macos_order() {
        let s = Shortcut {
            key_code: keys::V,
            modifiers: modifiers::COMMAND | modifiers::SHIFT,
            key: Cow::Borrowed("V"),
        };
        assert_eq!(s.to_string(), "⇧⌘V");
        assert_eq!(s.menu_key(), "v");
    }

    #[test]
    fn storage_round_trip_and_validation() {
        let s = Shortcut {
            key_code: 49,
            modifiers: modifiers::CONTROL | modifiers::OPTION,
            key: Cow::Borrowed("Espace"),
        };
        assert_eq!(s.to_string(), "⌃⌥Espace");
        assert_eq!(Shortcut::from_storage(&s.to_storage()), Some(s.clone()));
        // Sans ⌘ ⌃ ⌥ : refusé ; texte abîmé : refusé.
        assert_eq!(Shortcut::from_storage("9|512|V"), None);
        assert_eq!(Shortcut::from_storage("9|256|"), None);
        assert_eq!(Shortcut::from_storage("abc"), None);
        assert_eq!(special_key_name(123), Some("←"));
        assert_eq!(s.menu_key(), " ");
        assert_eq!(special_key_name(9), None);
    }

    #[test]
    fn four_cc_matches_carbon() {
        assert_eq!(K_EVENT_CLASS_KEYBOARD, 0x6B65_7962);
    }
}
