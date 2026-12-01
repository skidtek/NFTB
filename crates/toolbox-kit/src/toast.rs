//! Notification flottante discrète (« Copié — faites ⌘V »).
//!
//! Elle ne prend jamais le clavier ni la souris : l'app de travail garde la
//! main, et un ⌘V tapé juste après y arrive bien. Elle disparaît seule.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFont, NSFontWeightMedium, NSGlassEffectView, NSPanel,
    NSPopUpMenuWindowLevel, NSTextField, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::floating_panel::screen_under_mouse;

/// Durée d'affichage, en secondes.
const VISIBLE_SECONDS: f64 = 2.2;

pub struct Toast {
    panel: Retained<NSPanel>,
    label: Retained<NSTextField>,
    mtm: MainThreadMarker,
}

impl Toast {
    pub fn new(mtm: MainThreadMarker) -> Self {
        // SAFETY: initialiseur désigné de NSWindow, hérité par NSPanel.
        let panel: Retained<NSPanel> = unsafe {
            msg_send![
                NSPanel::alloc(mtm),
                initWithContentRect: NSRect::ZERO,
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: true
            ]
        };
        // SAFETY: on garde la référence (Retained) ; AppKit ne doit pas la libérer.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(NSPopUpMenuWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setIgnoresMouseEvents(true);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);

        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        // SAFETY: constante de graisse fournie par AppKit.
        label.setFont(Some(&NSFont::systemFontOfSize_weight(14.0, unsafe {
            NSFontWeightMedium
        })));
        label.setTranslatesAutoresizingMaskIntoConstraints(false);
        let container = NSView::new(mtm);
        container.addSubview(&label);
        label
            .centerXAnchor()
            .constraintEqualToAnchor(&container.centerXAnchor())
            .setActive(true);
        label
            .centerYAnchor()
            .constraintEqualToAnchor(&container.centerYAnchor())
            .setActive(true);
        let glass = NSGlassEffectView::new(mtm);
        glass.setCornerRadius(18.0);
        glass.setContentView(Some(&container));
        panel.setContentView(Some(&glass));
        Self { panel, label, mtm }
    }

    /// Affiche `text` en bas de l'écran du pointeur, sans prendre la main.
    pub fn show(&self, text: &str) {
        self.label.setStringValue(&NSString::from_str(text));
        let width = self.label.fittingSize().width + 44.0;
        let height = 40.0;
        if let Some(screen) = screen_under_mouse(self.mtm) {
            let visible = screen.visibleFrame();
            let origin = NSPoint::new(
                visible.origin.x + (visible.size.width - width) / 2.0,
                visible.origin.y + 72.0,
            );
            self.panel
                .setFrame_display(NSRect::new(origin, NSSize::new(width, height)), true);
        }
        // Jamais makeKey : le clavier reste à l'app de travail.
        self.panel.orderFrontRegardless();
        let panel: &AnyObject = &self.panel;
        // SAFETY: méthodes de NSObject ; `orderOut:` accepte un expéditeur nul.
        unsafe {
            let () =
                msg_send![objc2::class!(NSObject), cancelPreviousPerformRequestsWithTarget: panel];
            let none: Option<&AnyObject> = None;
            let () = msg_send![panel, performSelector: sel!(orderOut:), withObject: none, afterDelay: VISIBLE_SECONDS];
        }
    }
}
