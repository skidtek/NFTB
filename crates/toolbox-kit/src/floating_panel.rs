//! Panneau flottant non activant (palettes, sélecteurs au clavier).
//!
//! Il reçoit le clavier sans activer l'app : l'app de travail reste au premier
//! plan, ce qui permet d'y coller ensuite. Il se ferme quand il perd le clavier
//! (clic ailleurs) ou avec ⎋.

use std::cell::{Cell, RefCell};

use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSEventType, NSPanel, NSPopUpMenuWindowLevel, NSScreen,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect};
use objc2_quick_look_ui::QLPreviewPanel;

use crate::quick_look::{self, PreviewSource};

/// Gestionnaire de raccourcis : rend vrai s'il a traité l'événement.
pub type KeyHandler = fn(&NSEvent) -> bool;

#[derive(Default)]
pub struct Ivars {
    key_handler: Cell<Option<KeyHandler>>,
    on_close: Cell<Option<fn()>>,
    /// Source de l'aperçu Quick Look, si le panneau en propose un.
    preview: RefCell<Option<Retained<PreviewSource>>>,
}

define_class!(
    // SAFETY: sous-classe de NSPanel sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSPanel, objc2_app_kit::NSWindow, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKFloatingPanel"]
    #[ivars = Ivars]
    pub struct FloatingPanel;

    impl FloatingPanel {
        // Sans bordure, un panneau refuse d'être key : il ne recevrait pas le clavier.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main_window(&self) -> bool {
            false
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> Bool {
            if let Some(handler) = self.ivars().key_handler.get()
                && handler(event)
            {
                return Bool::YES;
            }
            // SAFETY: appel de l'implémentation de NSWindow, même signature.
            unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        // Touches sans modificateur (ex. Espace) : le gestionnaire les voit avant
        // le champ qui a le clavier. Les raccourcis avec ⌘ passent par
        // `performKeyEquivalent:` ci-dessus.
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            if event.r#type() == NSEventType::KeyDown
                && let Some(handler) = self.ivars().key_handler.get()
                && handler(event)
            {
                return;
            }
            // SAFETY: appel de l'implémentation de NSWindow, même signature.
            let () = unsafe { msg_send![super(self), sendEvent: event] };
        }

        // Contrôleur de l'aperçu Quick Look (cherché dans la chaîne des répondeurs).
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn accepts_preview_panel_control(&self, _panel: Option<&QLPreviewPanel>) -> bool {
            self.ivars().preview.borrow().is_some()
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin_preview_panel_control(&self, panel: &QLPreviewPanel) {
            quick_look::attach(panel, self.ivars().preview.borrow().as_deref());
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn end_preview_panel_control(&self, panel: &QLPreviewPanel) {
            quick_look::attach(panel, None);
        }

        // ⎋ quand aucun contrôle ne l'a traité.
        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            self.dismiss();
        }

        // Clic ailleurs : le panneau perd le clavier et se ferme.
        #[unsafe(method(resignKeyWindow))]
        fn resign_key_window(&self) {
            // SAFETY: appel de l'implémentation de NSWindow, même signature.
            let () = unsafe { msg_send![super(self), resignKeyWindow] };
            self.dismiss();
        }
    }
);

impl FloatingPanel {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: initialiseur désigné de NSWindow, hérité par NSPanel.
        let panel: Retained<Self> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: NSRect::ZERO,
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: true
            ]
        };
        // SAFETY: on garde la référence (Retained) ; AppKit ne doit pas la libérer.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(false);
        panel.setHidesOnDeactivate(false);
        panel.setLevel(NSPopUpMenuWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel
    }

    /// Raccourcis propres à l'app (ex. ⌘1 à ⌘9), consultés avant ceux du système.
    pub fn set_key_handler(&self, handler: KeyHandler) {
        self.ivars().key_handler.set(Some(handler));
    }

    /// Fait de ce panneau le contrôleur de l'aperçu Quick Look, avec cette source.
    pub fn set_preview_source(&self, source: &PreviewSource) {
        *self.ivars().preview.borrow_mut() = Some(source.retain());
    }

    /// Appelé quand le panneau se ferme (⎋, clic ailleurs, `dismiss`).
    pub fn set_on_close(&self, on_close: fn()) {
        self.ivars().on_close.set(Some(on_close));
    }

    /// Masque le panneau des partages et enregistrements d'écran.
    pub fn set_hidden_from_screen_sharing(&self, hidden: bool) {
        self.setSharingType(if hidden {
            NSWindowSharingType::None
        } else {
            NSWindowSharingType::ReadOnly
        });
    }

    /// Montre le panneau et lui donne le clavier, sans activer l'app.
    pub fn present(&self, frame: NSRect) {
        self.setFrame_display(frame, true);
        self.makeKeyAndOrderFront(None);
    }

    /// Montre le panneau sans lui donner le clavier : la saisie en cours ailleurs
    /// continue. Un clic dedans le lui donne. Sans clavier, il ne se ferme pas de
    /// lui-même au clic ailleurs : à l'app de prévoir quand le fermer.
    pub fn present_quietly(&self, frame: NSRect) {
        self.setFrame_display(frame, true);
        self.orderFrontRegardless();
    }

    pub fn dismiss(&self) {
        if self.isVisible() {
            quick_look::close(self.mtm());
            self.orderOut(None);
            if let Some(on_close) = self.ivars().on_close.get() {
                on_close();
            }
        }
    }
}

/// L'écran où se trouve le pointeur : l'« écran actif » pour l'utilisateur.
pub fn screen_under_mouse(mtm: MainThreadMarker) -> Option<Retained<NSScreen>> {
    let mouse: NSPoint = NSEvent::mouseLocation();
    NSScreen::screens(mtm)
        .iter()
        .find(|screen| {
            let f = screen.frame();
            mouse.x >= f.origin.x
                && mouse.x <= f.origin.x + f.size.width
                && mouse.y >= f.origin.y
                && mouse.y <= f.origin.y + f.size.height
        })
        .or_else(|| NSScreen::mainScreen(mtm))
}
