//! Champ d'enregistrement de raccourci, comme dans Réglages Système → Clavier.
//!
//! Un clic le met en écoute (« Tapez le raccourci… ») ; la combinaison suivante
//! est enregistrée si elle contient ⌘, ⌃ ou ⌥ ; ⎋ ou un clic ailleurs annule.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBeep, NSButton, NSControl, NSControlSize, NSEvent, NSEventModifierFlags, NSResponder, NSView,
};
use objc2_foundation::NSString;

use crate::hotkey::{Shortcut, modifiers, special_key_name};

/// Code de la touche ⎋.
const KEY_ESCAPE: u16 = 53;

/// Rappel qui reçoit l'identifiant du champ et la nouvelle combinaison.
type IdentifiedRecord = fn(&str, Shortcut);

#[derive(Default)]
pub struct RecorderIvars {
    shortcut: RefCell<Option<Shortcut>>,
    recording: Cell<bool>,
    /// Appelé quand l'écoute commence (ex. suspendre le raccourci global actuel).
    on_start: Cell<Option<fn()>>,
    /// Appelé avec la nouvelle combinaison.
    on_record: Cell<Option<fn(Shortcut)>>,
    /// Appelé quand l'écoute est abandonnée sans nouvelle combinaison.
    on_cancel: Cell<Option<fn()>>,
    /// Variante pour plusieurs champs (tableau d'OFA) : l'identifiant du champ
    /// (`setIdentifier`) est passé à chaque rappel.
    on_record_id: Cell<Option<IdentifiedRecord>>,
    on_start_id: Cell<Option<fn(&str)>>,
    on_cancel_id: Cell<Option<fn(&str)>>,
}

/// Texte affiché quand aucun raccourci n'est défini.
pub const NONE_TITLE: &str = "Aucun";

define_class!(
    // SAFETY: sous-classe de NSButton sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKShortcutRecorder"]
    #[ivars = RecorderIvars]
    pub struct ShortcutRecorder;

    impl ShortcutRecorder {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            if !self.ivars().recording.get() {
                self.start();
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.ivars().recording.get() {
                self.capture(event);
            } else {
                // SAFETY: appel de l'implémentation de NSResponder, même signature.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        // Les combinaisons avec ⌘ arrivent ici avant keyDown.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
            if self.ivars().recording.get() {
                self.capture(event);
                Bool::YES
            } else {
                // SAFETY: appel de l'implémentation de NSView, même signature.
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        // Clic ailleurs pendant l'écoute : on annule.
        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> Bool {
            if self.ivars().recording.get() {
                self.cancel();
            }
            // SAFETY: appel de l'implémentation de NSResponder, même signature.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }
    }
);

impl ShortcutRecorder {
    pub fn new(mtm: MainThreadMarker, shortcut: &Shortcut) -> Retained<Self> {
        Self::with_optional(mtm, Some(shortcut))
    }

    /// Champ dont le raccourci est facultatif (`None` : « Aucun »).
    pub fn with_optional(mtm: MainThreadMarker, shortcut: Option<&Shortcut>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RecorderIvars::default());
        // SAFETY: `init` de NSView (hérité par NSButton), appelé une seule fois.
        let recorder: Retained<Self> = unsafe { msg_send![super(this), init] };
        recorder.setControlSize(NSControlSize::Large);
        recorder
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(170.0)
            .setActive(true);
        recorder.setToolTip(Some(&NSString::from_str(
            "Cliquez, puis tapez la combinaison (⎋ pour annuler)",
        )));
        recorder.set_optional(shortcut);
        recorder
    }

    /// Rappels qui reçoivent l'identifiant du champ (plusieurs champs, une cible).
    pub fn set_identified_callbacks(
        &self,
        on_start: fn(&str),
        on_record: fn(&str, Shortcut),
        on_cancel: fn(&str),
    ) {
        self.ivars().on_start_id.set(Some(on_start));
        self.ivars().on_record_id.set(Some(on_record));
        self.ivars().on_cancel_id.set(Some(on_cancel));
    }

    fn id(&self) -> String {
        use objc2_app_kit::NSUserInterfaceItemIdentification;
        self.identifier().map(|i| i.to_string()).unwrap_or_default()
    }

    /// Affiche `shortcut`, ou « Aucun ».
    pub fn set_optional(&self, shortcut: Option<&Shortcut>) {
        match shortcut {
            Some(shortcut) => self.set_shortcut(shortcut),
            None => {
                self.ivars().shortcut.borrow_mut().take();
                self.setTitle(&NSString::from_str(NONE_TITLE));
            }
        }
    }

    pub fn set_callbacks(&self, on_start: fn(), on_record: fn(Shortcut), on_cancel: fn()) {
        self.ivars().on_start.set(Some(on_start));
        self.ivars().on_record.set(Some(on_record));
        self.ivars().on_cancel.set(Some(on_cancel));
    }

    /// Affiche `shortcut` (après un enregistrement refusé, par exemple).
    pub fn set_shortcut(&self, shortcut: &Shortcut) {
        *self.ivars().shortcut.borrow_mut() = Some(shortcut.clone());
        self.setTitle(&NSString::from_str(&shortcut.to_string()));
    }

    fn start(&self) {
        self.ivars().recording.set(true);
        self.setTitle(&NSString::from_str("Tapez le raccourci…"));
        if let Some(window) = self.window() {
            window.makeFirstResponder(Some(self));
        }
        if let Some(on_start) = self.ivars().on_start.get() {
            on_start();
        }
        if let Some(on_start) = self.ivars().on_start_id.get() {
            on_start(&self.id());
        }
    }

    fn stop_listening(&self) {
        self.ivars().recording.set(false);
        if let Some(window) = self.window() {
            window.makeFirstResponder(None);
        }
    }

    fn cancel(&self) {
        self.ivars().recording.set(false);
        let current = self.ivars().shortcut.borrow().clone();
        self.set_optional(current.as_ref());
        if let Some(on_cancel) = self.ivars().on_cancel.get() {
            on_cancel();
        }
        if let Some(on_cancel) = self.ivars().on_cancel_id.get() {
            on_cancel(&self.id());
        }
    }

    fn capture(&self, event: &NSEvent) {
        let key_code = event.keyCode();
        if key_code == KEY_ESCAPE {
            self.stop_listening();
            self.cancel();
            return;
        }
        let shortcut = Shortcut {
            key_code: u32::from(key_code),
            modifiers: carbon_modifiers(event),
            key: key_name(event),
        };
        if !shortcut.has_required_modifier() {
            // Une lettre seule gênerait la frappe : on attend une vraie combinaison.
            NSBeep();
            return;
        }
        self.stop_listening();
        self.set_shortcut(&shortcut);
        if let Some(on_record) = self.ivars().on_record_id.get() {
            on_record(&self.id(), shortcut.clone());
        }
        if let Some(on_record) = self.ivars().on_record.get() {
            on_record(shortcut);
        }
    }
}

/// Modificateurs d'un événement, au format Carbon de `hotkey`.
fn carbon_modifiers(event: &NSEvent) -> u32 {
    let flags = event.modifierFlags();
    [
        (NSEventModifierFlags::Command, modifiers::COMMAND),
        (NSEventModifierFlags::Shift, modifiers::SHIFT),
        (NSEventModifierFlags::Option, modifiers::OPTION),
        (NSEventModifierFlags::Control, modifiers::CONTROL),
    ]
    .into_iter()
    .filter(|(flag, _)| flags.contains(*flag))
    .fold(0, |acc, (_, carbon)| acc | carbon)
}

/// Nom de la touche tel qu'imprimé sur le clavier de l'utilisateur.
fn key_name(event: &NSEvent) -> Cow<'static, str> {
    if let Some(name) = special_key_name(event.keyCode()) {
        return Cow::Borrowed(name);
    }
    let typed = event
        .charactersIgnoringModifiers()
        .map(|c| c.to_string())
        .unwrap_or_default();
    let typed = typed.trim().to_uppercase();
    if typed.is_empty() {
        Cow::Owned(format!("#{}", event.keyCode()))
    } else {
        Cow::Owned(typed)
    }
}
