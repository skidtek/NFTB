//! Calque plein écran sur chaque écran, pour choisir une zone ou une fenêtre
//! (captures de NFF, mesure au J4) : tout est légèrement assombri sauf la
//! sélection, encadrée, avec ses dimensions. Les événements de souris et de
//! clavier repartent vers l'app (coordonnées globales AppKit).

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSBezierPath, NSColor, NSCursor, NSEvent, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSImage, NSImageScaling, NSImageView,
    NSPanel, NSPopUpMenuWindowLevel, NSResponder, NSScreen, NSScreenSaverWindowLevel,
    NSStringDrawing, NSView, NSWindingRule, NSWindow, NSWindowCollectionBehavior,
    NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSAttributedStringKey, NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// Ce que l'utilisateur fait sur le calque (points globaux AppKit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OverlayEvent {
    Down(NSPoint),
    Dragged(NSPoint),
    Up(NSPoint),
    Moved(NSPoint),
    /// Touche : code et modificateurs (`NSEventModifierFlags`).
    Key(u16, usize),
}

pub type OverlayHandler = fn(OverlayEvent);

thread_local! {
    static HANDLER: Cell<Option<OverlayHandler>> = const { Cell::new(None) };
}

fn send(event: OverlayEvent) {
    // `try_with` : rien à faire si l'app est en train de se fermer.
    if let Some(handler) = HANDLER.try_with(Cell::get).ok().flatten() {
        handler(event);
    }
}

/// Un cadre à dessiner (coordonnées de la vue) et son étiquette.
type Mark = (NSRect, Option<String>);
/// Un repère : segment et sa mesure.
type Guide = (NSPoint, NSPoint, String);

#[derive(Default)]
pub struct ViewIvars {
    /// Cadres clairs, encadrés.
    marks: RefCell<Vec<Mark>>,
    guides: RefCell<Vec<Guide>>,
    /// Voile assombrissant (sélection de capture) ou non (mesure).
    no_veil: Cell<bool>,
}

define_class!(
    // SAFETY: sous-classe de NSView sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKOverlayView"]
    #[ivars = ViewIvars]
    pub struct OverlayView;

    impl OverlayView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            self.addCursorRect_cursor(self.bounds(), &NSCursor::crosshairCursor());
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            send(OverlayEvent::Down(NSEvent::mouseLocation()));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            send(OverlayEvent::Dragged(NSEvent::mouseLocation()));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            send(OverlayEvent::Up(NSEvent::mouseLocation()));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, _event: &NSEvent) {
            send(OverlayEvent::Moved(NSEvent::mouseLocation()));
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            send(OverlayEvent::Key(event.keyCode(), event.modifierFlags().0));
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }
    }
);

impl OverlayView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ViewIvars::default());
        // SAFETY: initialiseur désigné de NSView.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn draw(&self) {
        let bounds = self.bounds();
        let marks = self.ivars().marks.borrow();
        let veil = !self.ivars().no_veil.get();
        if veil {
            // Voile sur tout l'écran, percé par les cadres.
            let path = NSBezierPath::bezierPathWithRect(bounds);
            for (rect, _) in marks.iter() {
                path.appendBezierPathWithRect(*rect);
            }
            path.setWindingRule(NSWindingRule::EvenOdd);
            NSColor::colorWithWhite_alpha(0.0, 0.28).setFill();
            path.fill();
        }
        // Capture : cadre blanc. Mesure : couleur d'accentuation, avec un contour
        // sombre pour rester visible sur fond clair comme sombre.
        let stroke = if veil {
            NSColor::whiteColor()
        } else {
            crate::accent::color()
        };
        for (rect, _) in marks.iter() {
            if !veil {
                let halo = NSBezierPath::bezierPathWithRect(*rect);
                halo.setLineWidth(3.0);
                NSColor::colorWithWhite_alpha(0.0, 0.45).setStroke();
                halo.stroke();
            }
            let border = NSBezierPath::bezierPathWithRect(*rect);
            border.setLineWidth(1.0);
            stroke.setStroke();
            border.stroke();
        }
        for (a, b, text) in self.ivars().guides.borrow().iter() {
            let line = NSBezierPath::bezierPath();
            line.moveToPoint(*a);
            line.lineToPoint(*b);
            line.setLineWidth(1.0);
            let dash: [f64; 2] = [4.0, 3.0];
            // SAFETY: tableau de deux longueurs, compte exact.
            unsafe { line.setLineDash_count_phase(dash.as_ptr(), 2, 0.0) };
            stroke.setStroke();
            line.stroke();
            let middle = NSPoint::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            draw_label(text, middle, bounds, true);
        }
        for (rect, label) in marks.iter() {
            if let Some(text) = label {
                // Sous le cadre (ou dedans s'il touche le bas de l'écran).
                let mut origin = NSPoint::new(rect.origin.x, rect.origin.y - 30.0);
                if origin.y < bounds.origin.y + 4.0 {
                    origin.y = rect.origin.y + 6.0;
                }
                draw_label(text, origin, bounds, false);
            }
        }
    }
}

/// Une étiquette blanche sur fond sombre arrondi ; `centered` : centrée sur `at`.
fn draw_label(text: &str, at: NSPoint, bounds: NSRect, centered: bool) {
    let font = NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0);
    let white = NSColor::whiteColor();
    // SAFETY: constantes AppKit fournies par le système.
    let keys: [&NSAttributedStringKey; 2] =
        unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let values: [&AnyObject; 2] = [font.as_ref(), white.as_ref()];
    let attributes = NSDictionary::from_slices(&keys, &values);
    let text = NSString::from_str(text);
    // SAFETY: dictionnaire d'attributs aux types attendus.
    let size = unsafe { text.sizeWithAttributes(Some(&attributes)) };
    let pad = NSSize::new(8.0, 4.0);
    let box_size = NSSize::new(size.width + 2.0 * pad.width, size.height + 2.0 * pad.height);
    let mut origin = if centered {
        NSPoint::new(at.x - box_size.width / 2.0, at.y - box_size.height / 2.0)
    } else {
        at
    };
    origin.x = origin.x.clamp(
        bounds.origin.x + 4.0,
        bounds.origin.x + bounds.size.width - box_size.width - 4.0,
    );
    let back = NSRect::new(origin, box_size);
    NSColor::colorWithWhite_alpha(0.0, 0.72).setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(back, 6.0, 6.0).fill();
    // SAFETY: idem.
    unsafe {
        text.drawAtPoint_withAttributes(
            NSPoint::new(origin.x + pad.width, origin.y + pad.height),
            Some(&attributes),
        )
    };
}

define_class!(
    // SAFETY: sous-classe de NSPanel sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKOverlayWindow"]
    pub struct OverlayWindow;

    impl OverlayWindow {
        // Sans bordure, une fenêtre refuse d'être clé : il faut le clavier (⎋).
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key_window(&self) -> bool {
            true
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            send(OverlayEvent::Key(53, 0));
        }

        #[unsafe(method(acceptsMouseMovedEvents))]
        fn accepts_mouse_moved_events(&self) -> Bool {
            Bool::YES
        }
    }
);

struct Layer {
    window: Retained<OverlayWindow>,
    view: Retained<OverlayView>,
}

/// Une fenêtre vide qui couvre un écran.
fn cover(mtm: MainThreadMarker, frame: NSRect) -> Retained<OverlayWindow> {
    let this = OverlayWindow::alloc(mtm).set_ivars(());
    // SAFETY: initialiseur désigné de NSWindow, hérité par NSPanel.
    let window: Retained<OverlayWindow> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: frame,
            styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    // SAFETY: on garde la référence ; AppKit ne doit pas la libérer.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(false);
    window.setIgnoresMouseEvents(false);
    // Jamais dans une capture ni un partage d'écran.
    window.setSharingType(NSWindowSharingType::None);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary,
    );
    window
}

/// L'image d'un écran, étirée à sa taille en points.
fn picture(mtm: MainThreadMarker, image: &NSImage, size: NSSize) -> Retained<NSImageView> {
    let view = NSImageView::imageViewWithImage(image, mtm);
    view.setImageScaling(NSImageScaling::ScaleAxesIndependently);
    view.setFrame(NSRect::new(NSPoint::ZERO, size));
    view
}

/// Des écrans figés, sous un panneau flottant (barre d'outils, palette) qu'on affiche
/// ensuite. Un clic dessus lui prend le clavier, et le panneau se ferme donc comme
/// après un clic ailleurs. Les images partent avec la valeur.
pub struct FrozenBackdrop(Vec<Retained<OverlayWindow>>);

impl FrozenBackdrop {
    /// `images` : cadre de l'écran en points globaux, et son image.
    pub fn show(mtm: MainThreadMarker, images: &[(NSRect, Retained<NSImage>)]) -> Self {
        let windows = images.iter().map(|(frame, image)| {
            let window = cover(mtm, *frame);
            window.setLevel(NSPopUpMenuWindowLevel);
            window.setContentView(Some(&picture(mtm, image, frame.size)));
            window.setFrame_display(*frame, true);
            window.orderFrontRegardless();
            window
        });
        Self(windows.collect())
    }
}

impl Drop for FrozenBackdrop {
    fn drop(&mut self) {
        for window in &self.0 {
            window.orderOut(None);
        }
    }
}

/// Le calque, un par écran, créé à chaque présentation.
pub struct ScreenOverlay {
    mtm: MainThreadMarker,
    layers: RefCell<Vec<Layer>>,
}

impl ScreenOverlay {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self {
            mtm,
            layers: RefCell::default(),
        }
    }

    pub fn is_visible(&self) -> bool {
        !self.layers.borrow().is_empty()
    }

    /// Couvre tous les écrans et envoie les événements à `handler`.
    pub fn show(&self, handler: OverlayHandler) {
        self.show_with(handler, true);
    }

    /// `veil` : assombrir l'écran autour des cadres (capture) ou non (mesure).
    pub fn show_with(&self, handler: OverlayHandler, veil: bool) {
        self.show_frozen(handler, veil, &[]);
    }

    /// Comme `show_with`, par-dessus une image figée des écrans (cadre en points
    /// globaux, image) : ce qui bouge ou se ferme dessous (menu ouvert, survol) reste
    /// visible comme au moment de l'image. Un écran sans image reste en direct.
    pub fn show_frozen(
        &self,
        handler: OverlayHandler,
        veil: bool,
        images: &[(NSRect, Retained<NSImage>)],
    ) {
        self.hide();
        HANDLER.with(|h| h.set(Some(handler)));
        let mtm = self.mtm;
        let mut layers = Vec::new();
        for screen in NSScreen::screens(mtm).iter() {
            let frame = screen.frame();
            let window = cover(mtm, frame);
            window.setLevel(NSScreenSaverWindowLevel);
            let view = OverlayView::new(mtm, NSRect::new(NSPoint::ZERO, frame.size));
            view.ivars().no_veil.set(!veil);
            match images.iter().find(|(place, _)| same_place(*place, frame)) {
                Some((_, image)) => {
                    // L'image dans sa propre vue : elle n'est pas redessinée quand la
                    // sélection bouge.
                    let back = picture(mtm, image, frame.size);
                    let both = NSView::initWithFrame(NSView::alloc(mtm), view.frame());
                    both.addSubview(&back);
                    both.addSubview(&view);
                    window.setContentView(Some(&both));
                }
                None => window.setContentView(Some(&view)),
            }
            window.setFrame_display(frame, true);
            window.orderFrontRegardless();
            layers.push(Layer { window, view });
        }
        // Le clavier va au calque de l'écran sous le pointeur.
        let mouse = NSEvent::mouseLocation();
        if let Some(layer) = layers
            .iter()
            .find(|l| contains(l.window.frame(), mouse))
            .or(layers.first())
        {
            layer.window.makeKeyWindow();
            layer.window.makeFirstResponder(Some(&layer.view));
        }
        NSApplication::sharedApplication(mtm).activate();
        NSCursor::crosshairCursor().set();
        *self.layers.borrow_mut() = layers;
    }

    /// Retire le calque de tous les écrans.
    pub fn hide(&self) {
        for layer in self.layers.borrow_mut().drain(..) {
            layer.window.orderOut(None);
        }
        let _ = HANDLER.try_with(|h| h.set(None));
        NSCursor::arrowCursor().set();
    }

    /// Zone claire (points globaux) et son étiquette ; `None` : tout est voilé.
    pub fn set_selection(&self, rect: Option<NSRect>, label: Option<&str>) {
        let marks: Vec<(NSRect, Option<String>)> = rect
            .map(|r| (r, label.map(str::to_owned)))
            .into_iter()
            .collect();
        self.set_marks(&marks, &[]);
    }

    /// Cadres et repères (points globaux), sur l'écran où ils tombent.
    pub fn set_marks(
        &self,
        marks: &[(NSRect, Option<String>)],
        guides: &[(NSPoint, NSPoint, String)],
    ) {
        for layer in self.layers.borrow().iter() {
            let frame = layer.window.frame();
            let local = |p: NSPoint| NSPoint::new(p.x - frame.origin.x, p.y - frame.origin.y);
            *layer.view.ivars().marks.borrow_mut() = marks
                .iter()
                .filter(|(r, _)| intersects(frame, *r))
                .map(|(r, label)| (NSRect::new(local(r.origin), r.size), label.clone()))
                .collect();
            *layer.view.ivars().guides.borrow_mut() = guides
                .iter()
                .filter(|(a, _, _)| contains(frame, *a))
                .map(|(a, b, text)| (local(*a), local(*b), text.clone()))
                .collect();
            layer.view.setNeedsDisplay(true);
        }
    }
}

fn same_place(a: NSRect, b: NSRect) -> bool {
    (a.origin.x - b.origin.x).abs() < 1.0
        && (a.origin.y - b.origin.y).abs() < 1.0
        && (a.size.width - b.size.width).abs() < 1.0
        && (a.size.height - b.size.height).abs() < 1.0
}

fn contains(frame: NSRect, point: NSPoint) -> bool {
    point.x >= frame.origin.x
        && point.x <= frame.origin.x + frame.size.width
        && point.y >= frame.origin.y
        && point.y <= frame.origin.y + frame.size.height
}

fn intersects(a: NSRect, b: NSRect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}
