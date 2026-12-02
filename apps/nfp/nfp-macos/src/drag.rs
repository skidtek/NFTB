//! Cartes glissables et onglets où les déposer.
//!
//! Une carte se glisse sur l'onglet d'un tableau pour l'y épingler, ou dans
//! n'importe quelle app (elle emporte ses formats, comme un copier-coller).
//! Le clic droit (ou ⌃-clic) sur une carte ouvre son menu contextuel.

use std::cell::Cell;

use nfp_core::{Bar, BarLayout, Format, Zone};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{
    AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSDragOperation, NSDraggingContext, NSDraggingDestination,
    NSDraggingInfo, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent,
    NSEventModifierFlags, NSImage, NSMenu, NSPasteboardItem, NSPasteboardWriting, NSView,
};
use objc2_foundation::{NSArray, NSData, NSObjectProtocol, NSPoint, NSSize, NSString};

use crate::app;
use crate::history_panel::PanelAction;

/// Type pasteboard privé : identifiant de l'élément glissé depuis le bandeau.
pub const ITEM_TYPE: &str = "com.skstudio.nfp.item";

#[derive(Default)]
pub struct CardIvars {
    index: Cell<usize>,
    /// Un glisser est déjà parti pour ce clic.
    dragging: Cell<bool>,
}

define_class!(
    // SAFETY: sous-classe de NSBox sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSBox, NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFPCardView"]
    #[ivars = CardIvars]
    pub struct CardView;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for CardView {}

    // SAFETY: signature conforme à NSDraggingSource.
    unsafe impl NSDraggingSource for CardView {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operation_mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }
    }

    impl CardView {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().dragging.set(false);
            // ⌃-clic : même menu que le clic droit.
            if event.modifierFlags().contains(NSEventModifierFlags::Control) {
                self.show_context_menu(event);
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if !self.ivars().dragging.replace(true) {
                let index = self.ivars().index.get();
                app::with(|a| a.begin_card_drag(self, index, event));
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.show_context_menu(event);
        }
    }
);

impl CardView {
    fn show_context_menu(&self, event: &NSEvent) {
        let index = self.ivars().index.get();
        let mut menu = None;
        app::with(|a| menu = a.card_context_menu(index));
        if let Some(menu) = menu {
            NSMenu::popUpContextMenu_withEvent_forView(&menu, event, self);
        }
    }

    pub fn new(mtm: MainThreadMarker, index: usize) -> Retained<Self> {
        let ivars = CardIvars::default();
        ivars.index.set(index);
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: `init` de NSView (hérité par NSBox), appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    }

    /// Démarre le glisser : l'élément emporte son identifiant (pour les onglets)
    /// et ses formats (pour les autres apps), avec l'image de la carte.
    pub fn begin_drag(&self, event: &NSEvent, item_id: i64, formats: &[Format]) {
        let item = NSPasteboardItem::new();
        item.setString_forType(
            &NSString::from_str(&item_id.to_string()),
            &NSString::from_str(ITEM_TYPE),
        );
        for format in formats.iter().filter(|f| f.item_index == 0) {
            item.setData_forType(
                &NSData::with_bytes(&format.data),
                &NSString::from_str(&format.uti),
            );
        }
        let writer: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*item);
        let dragged = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
        let bounds = self.bounds();
        if let Some(rep) = self.bitmapImageRepForCachingDisplayInRect(bounds) {
            self.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
            let image = NSImage::initWithSize(NSImage::alloc(), bounds.size);
            image.addRepresentation(&rep);
            // SAFETY: le contenu d'un NSDraggingItem peut être une NSImage.
            unsafe { dragged.setDraggingFrame_contents(bounds, Some(&image)) };
        }
        self.beginDraggingSessionWithItems_event_source(
            &NSArray::from_retained_slice(&[dragged]),
            event,
            ProtocolObject::from_ref(self),
        );
    }
}

/// Lit l'identifiant d'élément d'un glisser venu du bandeau.
fn dragged_item(info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<i64> {
    info.draggingPasteboard()
        .stringForType(&NSString::from_str(ITEM_TYPE))
        .and_then(|id| id.to_string().parse().ok())
}

#[derive(Default)]
pub struct TabIvars {
    /// Tableau de l'onglet ; `None` pour l'Historique (pas une cible de dépôt).
    board: Cell<Option<i64>>,
}

define_class!(
    // SAFETY: sous-classe de NSButton sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(
        NSButton,
        objc2_app_kit::NSControl,
        NSView,
        objc2_app_kit::NSResponder,
        NSObject
    ))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFPTabButton"]
    #[ivars = TabIvars]
    pub struct TabButton;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for TabButton {}

    // SAFETY: signatures conformes à NSDraggingDestination.
    unsafe impl NSDraggingDestination for TabButton {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            let accepts = self.ivars().board.get().is_some() && dragged_item(info).is_some();
            self.highlight(accepts);
            if accepts {
                NSDragOperation::Copy
            } else {
                NSDragOperation::None
            }
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.highlight(false);
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.highlight(false);
            let target = self.ivars().board.get().zip(dragged_item(info));
            if let Some((board, item)) = target {
                app::with(|a| a.panel_action(PanelAction::DropOnBoard { item, board }));
            }
            target.is_some()
        }
    }
);

impl TabButton {
    pub fn new(mtm: MainThreadMarker, board: Option<i64>) -> Retained<Self> {
        let ivars = TabIvars::default();
        ivars.board.set(board);
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: `init` de NSView (hérité par NSButton), appelé une seule fois.
        let button: Retained<Self> = unsafe { msg_send![super(this), init] };
        if board.is_some() {
            button.registerForDraggedTypes(&NSArray::from_retained_slice(&[NSString::from_str(
                ITEM_TYPE,
            )]));
        }
        button
    }
}

/// Type pasteboard privé : barre du bandeau déplacée en mode édition.
pub const BAR_TYPE: &str = "com.skstudio.nfp.bar";

pub struct BarIvars {
    bar: Cell<Bar>,
    editing: Cell<bool>,
    dragging: Cell<bool>,
}

define_class!(
    // SAFETY: sous-classe de NSBox sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSBox, NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFPBarBox"]
    #[ivars = BarIvars]
    pub struct BarBox;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for BarBox {}

    // SAFETY: signature conforme à NSDraggingSource.
    unsafe impl NSDraggingSource for BarBox {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operation_mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Move
        }
    }

    // SAFETY: signatures conformes à NSDraggingDestination.
    unsafe impl NSDraggingDestination for BarBox {
        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.drag_feedback(info)
        }

        #[unsafe(method(draggingUpdated:))]
        fn dragging_updated(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            self.drag_feedback(info)
        }

        #[unsafe(method(draggingExited:))]
        fn dragging_exited(&self, _info: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            self.show_drop_zone(None);
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            self.show_drop_zone(None);
            let layout = self.layout_for(info);
            if let Some(layout) = layout {
                app::with(|a| a.panel_action(PanelAction::ArrangeBars(layout)));
            }
            layout.is_some()
        }
    }

    impl BarBox {
        // En mode édition, la barre entière s'attrape : ses contrôles ne reçoivent
        // plus la souris. Hors édition, comportement normal.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if self.ivars().editing.get() {
                let frame = self.frame();
                let inside = point.x >= frame.origin.x
                    && point.x <= frame.origin.x + frame.size.width
                    && point.y >= frame.origin.y
                    && point.y <= frame.origin.y + frame.size.height;
                if inside { (self as *const Self).cast_mut().cast() } else { std::ptr::null_mut() }
            } else {
                // SAFETY: appel de l'implémentation de NSView, même signature.
                unsafe { msg_send![super(self), hitTest: point] }
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.ivars().dragging.set(false);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            if self.ivars().editing.get() && !self.ivars().dragging.replace(true) {
                self.begin_drag(event);
            }
        }
    }
);

impl BarBox {
    pub fn new(mtm: MainThreadMarker, bar: Bar, content: &NSView) -> Retained<Self> {
        let ivars = BarIvars {
            bar: Cell::new(bar),
            editing: Cell::new(false),
            dragging: Cell::new(false),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: `init` de NSView (hérité par NSBox), appelé une seule fois.
        let bar_box: Retained<Self> = unsafe { msg_send![super(this), init] };
        bar_box.setBoxType(NSBoxType::Custom);
        bar_box.setBorderWidth(0.0);
        bar_box.setCornerRadius(12.0);
        bar_box.setFillColor(&NSColor::clearColor());
        // Le contenu est accroché au cadre par contraintes : sans elles, le cadre
        // n'a pas de taille propre dans la pile et les deux barres se superposent.
        bar_box.setContentViewMargins(NSSize::new(0.0, 0.0));
        if let Some(inner) = bar_box.contentView() {
            content.setTranslatesAutoresizingMaskIntoConstraints(false);
            inner.addSubview(content);
            for constraint in [
                content
                    .leadingAnchor()
                    .constraintEqualToAnchor_constant(&inner.leadingAnchor(), 6.0),
                inner
                    .trailingAnchor()
                    .constraintEqualToAnchor_constant(&content.trailingAnchor(), 6.0),
            ] {
                constraint.setActive(true);
            }
            for constraint in [
                content
                    .topAnchor()
                    .constraintEqualToAnchor_constant(&inner.topAnchor(), 4.0),
                inner
                    .bottomAnchor()
                    .constraintEqualToAnchor_constant(&content.bottomAnchor(), 4.0),
            ] {
                constraint.setActive(true);
            }
        }
        bar_box.registerForDraggedTypes(&NSArray::from_retained_slice(&[NSString::from_str(
            BAR_TYPE,
        )]));
        bar_box
    }

    pub fn bar(&self) -> Bar {
        self.ivars().bar.get()
    }

    /// Mode édition : cadre en pointillés d'accent, barre attrapable.
    pub fn set_editing(&self, editing: bool) {
        self.ivars().editing.set(editing);
        self.setBorderWidth(if editing { 1.5 } else { 0.0 });
        self.setBorderColor(&toolbox_kit::accent::color());
        self.show_drop_zone(None);
    }

    fn begin_drag(&self, event: &NSEvent) {
        let item = NSPasteboardItem::new();
        item.setString_forType(
            &NSString::from_str(self.bar().code()),
            &NSString::from_str(BAR_TYPE),
        );
        let writer: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*item);
        let dragged = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), writer);
        let bounds = self.bounds();
        if let Some(rep) = self.bitmapImageRepForCachingDisplayInRect(bounds) {
            self.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
            let image = NSImage::initWithSize(NSImage::alloc(), bounds.size);
            image.addRepresentation(&rep);
            // SAFETY: le contenu d'un NSDraggingItem peut être une NSImage.
            unsafe { dragged.setDraggingFrame_contents(bounds, Some(&image)) };
        }
        self.beginDraggingSessionWithItems_event_source(
            &NSArray::from_retained_slice(&[dragged]),
            event,
            ProtocolObject::from_ref(self),
        );
    }

    /// Disposition que donnerait le dépôt en cours, s'il vient de l'autre barre.
    fn layout_for(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> Option<BarLayout> {
        let code = info
            .draggingPasteboard()
            .stringForType(&NSString::from_str(BAR_TYPE))?;
        let dragged = Bar::from_code(&code.to_string())?;
        let point = self.convertPoint_fromView(info.draggingLocation(), None);
        let size = self.bounds().size;
        BarLayout::after_drop(
            dragged,
            self.bar(),
            Zone::at(point.x, point.y, size.width, size.height),
        )
    }

    fn drag_feedback(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
        let layout = self.layout_for(info);
        self.show_drop_zone(layout);
        if layout.is_some() {
            NSDragOperation::Move
        } else {
            NSDragOperation::None
        }
    }

    /// Teinte la barre cible pendant qu'on survole une zone de dépôt valide.
    fn show_drop_zone(&self, layout: Option<BarLayout>) {
        let fill = match layout {
            Some(_) => toolbox_kit::accent::color().colorWithAlphaComponent(0.18),
            None => NSColor::clearColor(),
        };
        self.setFillColor(&fill);
        self.setToolTip(layout.map(|l| NSString::from_str(l.label())).as_deref());
    }
}
