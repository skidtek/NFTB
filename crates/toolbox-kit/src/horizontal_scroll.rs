//! Défilement horizontal pour les rangées (onglets, cartes).
//!
//! Une souris classique n'a qu'une molette verticale : sans aide, elle ne peut
//! pas faire défiler une rangée horizontale. Cette vue convertit le défilement
//! vertical en horizontal ; le trackpad (gestes horizontaux) marche comme avant.

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSResponder, NSScrollView, NSView};
use objc2_foundation::NSRect;

/// Pas d'une molette « à crans » (sans défilement précis), en points.
const LINE_STEP: f64 = 12.0;

define_class!(
    // SAFETY: sous-classe de NSScrollView sans état ni `Drop`, thread principal.
    #[unsafe(super(NSScrollView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKHorizontalScrollView"]
    pub struct HorizontalScrollView;

    impl HorizontalScrollView {
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let (dx, dy) = (event.scrollingDeltaX(), event.scrollingDeltaY());
            if dy.abs() > dx.abs() {
                let step = if event.hasPreciseScrollingDeltas() { 1.0 } else { LINE_STEP };
                self.scroll_by(-dy * step);
            } else {
                // SAFETY: appel de l'implémentation de NSScrollView, même signature.
                let () = unsafe { msg_send![super(self), scrollWheel: event] };
            }
        }
    }
);

impl HorizontalScrollView {
    /// Vue défilante horizontale, sans fond ni défilement vertical, barre discrète.
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: initialiseur désigné de NSView, hérité par NSScrollView.
        let scroll: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        scroll.setHasHorizontalScroller(true);
        scroll.setHasVerticalScroller(false);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll
    }

    /// Décale le contenu de `delta` points vers la droite (négatif : vers la gauche).
    pub fn scroll_by(&self, delta: f64) {
        let clip = self.contentView();
        let mut origin = clip.bounds().origin;
        let content = self.documentView().map_or(0.0, |d| d.frame().size.width);
        let max = (content - clip.bounds().size.width).max(0.0);
        origin.x = (origin.x + delta).clamp(0.0, max);
        clip.scrollToPoint(origin);
        self.reflectScrolledClipView(&clip);
    }
}
