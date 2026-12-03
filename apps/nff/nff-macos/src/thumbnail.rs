//! Vignette après capture : une petite carte dans un coin de l'écran, qui ne
//! prend pas le clavier. L'image se glisse vers une autre app (Mail, Finder,
//! Slack…) ; boutons Copier, Enregistrer, Annoter, Épingler, Supprimer.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSBackingStoreType, NSBezelStyle, NSButton, NSColor, NSDragOperation, NSDraggingContext,
    NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent, NSGlassEffectView,
    NSGlassEffectViewStyle, NSImage, NSImageScaling, NSImageView, NSLayoutAttribute, NSPanel,
    NSPasteboardWriting, NSResponder, NSStackView, NSStatusWindowLevel,
    NSUserInterfaceLayoutOrientation, NSView, NSWindowCollectionBehavior, NSWindowSharingType,
    NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL};
use toolbox_kit::floating_panel::screen_under_mouse;

use crate::app;

/// Largeur de la vignette, et hauteur maximale de son image (points).
const WIDTH: f64 = 240.0;
const MAX_IMAGE_HEIGHT: f64 = 180.0;
const MARGIN: f64 = 20.0;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

#[derive(Default)]
pub struct ThumbIvars {
    /// Fichier PNG glissé vers une autre app.
    file: RefCell<Option<String>>,
}

define_class!(
    // SAFETY: sous-classe de NSImageView sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSImageView, objc2_app_kit::NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFThumbImageView"]
    #[ivars = ThumbIvars]
    pub struct ThumbImageView;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for ThumbImageView {}

    // SAFETY: signature conforme à NSDraggingSource.
    unsafe impl NSDraggingSource for ThumbImageView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operation_mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }
    }

    impl ThumbImageView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {}

        // Glisser l'image : le fichier PNG part vers l'app de destination.
        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let Some(path) = self.ivars().file.borrow().clone() else { return };
            let url = NSURL::fileURLWithPath(&ns(&path));
            let writer: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*url);
            let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
            if let Some(image) = self.image() {
                // SAFETY: le contenu d'un NSDraggingItem peut être une NSImage.
                unsafe { item.setDraggingFrame_contents(self.bounds(), Some(&image)) };
            }
            self.beginDraggingSessionWithItems_event_source(
                &NSArray::from_retained_slice(&[item]),
                event,
                ProtocolObject::from_ref(self),
            );
            app::with(app::App::thumbnail_dragged);
        }
    }
);

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFThumbTarget"]
    pub struct ThumbTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for ThumbTarget {}

    impl ThumbTarget {
        #[unsafe(method(thumbAnnotate:))]
        fn thumb_annotate(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::thumbnail_annotate);
        }

        #[unsafe(method(thumbCopy:))]
        fn thumb_copy(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::thumbnail_copy);
        }

        #[unsafe(method(thumbSave:))]
        fn thumb_save(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::thumbnail_save);
        }

        #[unsafe(method(thumbPin:))]
        fn thumb_pin(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::thumbnail_pin);
        }

        #[unsafe(method(thumbDelete:))]
        fn thumb_delete(&self, _sender: Option<&AnyObject>) {
            app::with(app::App::thumbnail_delete);
        }
    }
);

impl ThumbTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct Thumbnail {
    mtm: MainThreadMarker,
    panel: Retained<NSPanel>,
    target: Retained<ThumbTarget>,
}

fn icon_button(
    mtm: MainThreadMarker,
    symbol: &str,
    tip: &str,
    target: &ThumbTarget,
    action: Option<Sel>,
) -> Retained<NSButton> {
    let image =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&ns(symbol), Some(&ns(tip)))
            .unwrap_or_default();
    // SAFETY: la cible vit aussi longtemps que la vignette ; l'action existe.
    let button =
        unsafe { NSButton::buttonWithImage_target_action(&image, Some(target), action, mtm) };
    button.setBezelStyle(NSBezelStyle::AccessoryBar);
    button.setShowsBorderOnlyWhileMouseInside(true);
    button.setContentTintColor(Some(&NSColor::labelColor()));
    button.setToolTip(Some(&ns(tip)));
    button.setEnabled(action.is_some());
    button
}

impl Thumbnail {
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
        // SAFETY: on garde la référence ; AppKit ne doit pas la libérer.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setFloatingPanel(true);
        panel.setLevel(NSStatusWindowLevel);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setHidesOnDeactivate(false);
        // La vignette n'apparaît jamais dans la capture suivante.
        panel.setSharingType(NSWindowSharingType::None);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        Self {
            mtm,
            panel,
            target: ThumbTarget::new(mtm),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    /// Le pointeur est-il sur la vignette ? (on ne la ferme pas sous la souris)
    pub fn mouse_inside(&self) -> bool {
        let frame = self.panel.frame();
        let mouse = NSEvent::mouseLocation();
        self.is_visible()
            && mouse.x >= frame.origin.x
            && mouse.x <= frame.origin.x + frame.size.width
            && mouse.y >= frame.origin.y
            && mouse.y <= frame.origin.y + frame.size.height
    }

    pub fn dismiss(&self) {
        self.panel.orderOut(None);
    }

    /// Montre l'image (taille `points`) dans le coin choisi de l'écran sous le pointeur ;
    /// `file` : PNG à glisser vers une autre app.
    pub fn show(&self, image: &NSImage, points: NSSize, file: &str) {
        let mtm = self.mtm;
        let scale = (WIDTH / points.width.max(1.0))
            .min(MAX_IMAGE_HEIGHT / points.height.max(1.0))
            .min(1.0);
        let shown = NSSize::new(
            (points.width * scale).round(),
            (points.height * scale).round(),
        );

        let view = ThumbImageView::alloc(mtm).set_ivars(ThumbIvars::default());
        // SAFETY: initialiseur désigné de NSView.
        let view: Retained<ThumbImageView> =
            unsafe { msg_send![super(view), initWithFrame: NSRect::new(NSPoint::ZERO, shown)] };
        view.setImage(Some(image));
        view.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        view.setToolTip(Some(&ns("Glisser vers une autre app")));
        *view.ivars().file.borrow_mut() = Some(file.to_owned());
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.widthAnchor()
            .constraintEqualToConstant(shown.width)
            .setActive(true);
        view.heightAnchor()
            .constraintEqualToConstant(shown.height)
            .setActive(true);

        let target = &self.target;
        let buttons = [
            icon_button(mtm, "doc.on.doc", "Copier", target, Some(sel!(thumbCopy:))),
            icon_button(
                mtm,
                "square.and.arrow.down",
                "Enregistrer",
                target,
                Some(sel!(thumbSave:)),
            ),
            icon_button(
                mtm,
                "pencil.tip.crop.circle",
                "Annoter",
                target,
                Some(sel!(thumbAnnotate:)),
            ),
            icon_button(
                mtm,
                "pin",
                "Épingler dans l'historique",
                target,
                Some(sel!(thumbPin:)),
            ),
            icon_button(mtm, "trash", "Supprimer", target, Some(sel!(thumbDelete:))),
        ];
        let refs: Vec<&NSView> = buttons.iter().map(|b| &**b as &NSView).collect();
        let row = NSStackView::stackViewWithViews(&NSArray::from_slice(&refs), mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setSpacing(2.0);
        let column =
            NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*view as &NSView, &*row]), mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::CenterX);
        column.setSpacing(6.0);

        let padded = NSView::new(mtm);
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        padded.addSubview(&column);
        for constraint in [
            column
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&padded.leadingAnchor(), 8.0),
            padded
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&column.trailingAnchor(), 8.0),
            column
                .topAnchor()
                .constraintEqualToAnchor_constant(&padded.topAnchor(), 8.0),
            padded
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&column.bottomAnchor(), 6.0),
        ] {
            constraint.setActive(true);
        }
        let glass = NSGlassEffectView::new(mtm);
        glass.setStyle(NSGlassEffectViewStyle::Regular);
        glass.setCornerRadius(14.0);
        glass.setContentView(Some(&padded));
        self.panel.setContentView(Some(&glass));

        let size = glass.fittingSize();
        let Some(screen) = screen_under_mouse(mtm) else {
            return;
        };
        let visible = screen.visibleFrame();
        let (x, y) = crate::prefs::thumbnail_corner().origin(
            nff_core::geometry::Rect::new(
                visible.origin.x,
                visible.origin.y,
                visible.size.width,
                visible.size.height,
            ),
            (size.width, size.height),
            MARGIN,
        );
        let origin = NSPoint::new(x, y);
        self.panel.setFrame_display(NSRect::new(origin, size), true);
        self.panel.orderFrontRegardless();
    }
}
