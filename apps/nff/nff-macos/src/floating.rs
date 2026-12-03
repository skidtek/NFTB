//! Captures gardées au premier plan : une image qui reste au-dessus des autres fenêtres, sur tous les
//! bureaux. Glisser la déplace, la molette l'agrandit ou la réduit, un double-clic
//! la ferme ; clic droit : copier, enregistrer, annoter, opacité, fermer.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSEvent, NSFloatingWindowLevel, NSImage, NSMenu, NSMenuItem, NSPanel, NSResponder, NSScreen,
    NSView, NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use toolbox_kit::floating_panel::screen_under_mouse;

use crate::{app, prefs};

/// Tailles extrêmes, par rapport à la taille d'origine ; plus petit côté minimal.
const SCALES: (f64, f64) = (0.2, 3.0);
const MIN_SIDE: f64 = 48.0;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

struct Floating {
    id: usize,
    panel: Retained<NSPanel>,
    image: CFRetained<CGImage>,
    points: NSSize,
    png: PathBuf,
}

thread_local! {
    static FLOATS: RefCell<Vec<Floating>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<usize> = const { Cell::new(0) };
}

pub struct FloatIvars {
    id: usize,
    image: Retained<NSImage>,
    base: NSSize,
    scale: Cell<f64>,
}

define_class!(
    // SAFETY: sous-classe de NSView sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFFloatView"]
    #[ivars = FloatIvars]
    struct FloatView;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for FloatView {}

    impl FloatView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.ivars().image.drawInRect(self.bounds());
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if event.clickCount() >= 2 {
                close(self.ivars().id);
            } else if let Some(window) = self.window() {
                window.performWindowDragWithEvent(event);
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let step = if event.hasPreciseScrollingDeltas() { 0.004 } else { 0.05 };
            self.zoom(1.0 + event.scrollingDeltaY() * step);
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self, event: &NSEvent) {
            self.zoom(1.0 + event.magnification());
        }

        #[unsafe(method(menuForEvent:))]
        // Retour d'objet : pointeur « autoreleased » (objc2 n'encode pas Retained ici).
        fn menu_for_event(&self, _event: &NSEvent) -> *mut NSMenu {
            Retained::autorelease_return(self.menu())
        }

        #[unsafe(method(floatCopy:))]
        fn float_copy(&self, _sender: Option<&AnyObject>) {
            with(self.ivars().id, |f| {
                app::with(|a| a.copy_image(&f.image, f.points));
            });
        }

        #[unsafe(method(floatSave:))]
        fn float_save(&self, _sender: Option<&AnyObject>) {
            let png = with(self.ivars().id, |f| f.png.clone());
            if let Some(png) = png {
                app::with(|a| {
                    a.save_capture_file(&png);
                });
            }
        }

        #[unsafe(method(floatAnnotate:))]
        fn float_annotate(&self, _sender: Option<&AnyObject>) {
            let found = with(self.ivars().id, |f| (f.png.clone(), f.points));
            if let Some((png, points)) = found {
                app::with(|a| a.annotate_file(&png, points));
            }
        }

        #[unsafe(method(floatOpacity:))]
        fn float_opacity(&self, sender: &NSMenuItem) {
            let opacity = sender.tag().clamp(10, 100) as u8;
            prefs::set_float_opacity(opacity);
            if let Some(window) = self.window() {
                window.setAlphaValue(f64::from(opacity) / 100.0);
            }
        }

        #[unsafe(method(floatClose:))]
        fn float_close(&self, _sender: Option<&AnyObject>) {
            close(self.ivars().id);
        }

        #[unsafe(method(floatCloseAll:))]
        fn float_close_all(&self, _sender: Option<&AnyObject>) {
            close_all();
        }
    }
);

impl FloatView {
    fn new(
        mtm: MainThreadMarker,
        id: usize,
        image: Retained<NSImage>,
        base: NSSize,
        scale: f64,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(FloatIvars {
            id,
            image,
            base,
            scale: Cell::new(scale),
        });
        // SAFETY: initialiseur désigné de NSView.
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    /// Agrandit ou réduit autour du centre.
    fn zoom(&self, factor: f64) {
        let Some(window) = self.window() else { return };
        let ivars = self.ivars();
        let smallest = MIN_SIDE / ivars.base.width.min(ivars.base.height).max(1.0);
        let low = SCALES.0.max(smallest).min(1.0);
        let scale = (ivars.scale.get() * factor).clamp(low, SCALES.1);
        ivars.scale.set(scale);
        let old = window.frame();
        let size = NSSize::new(
            (ivars.base.width * scale).round(),
            (ivars.base.height * scale).round(),
        );
        let origin = NSPoint::new(
            old.origin.x + (old.size.width - size.width) / 2.0,
            old.origin.y + (old.size.height - size.height) / 2.0,
        );
        window.setFrame_display(NSRect::new(origin, size), true);
    }

    fn menu(&self) -> Retained<NSMenu> {
        let mtm = MainThreadMarker::from(self);
        let menu = NSMenu::new(mtm);
        let add = |title: &str, action: objc2::runtime::Sel, tag: isize| {
            let item = toolbox_kit::menu_bar::menu_item(mtm, title, Some(action), "");
            // SAFETY: la vue vit aussi longtemps que son menu est affiché.
            unsafe { item.setTarget(Some(self)) };
            item.setTag(tag);
            menu.addItem(&item);
            item
        };
        add("Copier", sel!(floatCopy:), 0);
        add("Enregistrer", sel!(floatSave:), 0);
        add("Annoter", sel!(floatAnnotate:), 0);
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        let current = self.window().map_or(100.0, |w| w.alphaValue() * 100.0);
        for opacity in prefs::FLOAT_OPACITIES {
            let item = add(
                &format!("Opacité {opacity} %"),
                sel!(floatOpacity:),
                isize::from(opacity),
            );
            item.setState(if (current - f64::from(opacity)).abs() < 1.0 {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
        }
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        add("Fermer", sel!(floatClose:), 0);
        if count() > 1 {
            add("Fermer toutes", sel!(floatCloseAll:), 0);
        }
        menu
    }
}

fn with<R>(id: usize, f: impl FnOnce(&Floating) -> R) -> Option<R> {
    FLOATS.with(|floats| floats.borrow().iter().find(|p| p.id == id).map(f))
}

pub fn count() -> usize {
    FLOATS.with(|floats| floats.borrow().len())
}

/// Garde une image au premier plan (taille `points`) ; `png` : son fichier, pour l'enregistrer.
pub fn float(mtm: MainThreadMarker, image: CFRetained<CGImage>, points: NSSize, png: PathBuf) {
    let id = NEXT.with(|n| n.replace(n.get() + 1));
    let base = NSSize::new(points.width.max(1.0), points.height.max(1.0));
    let visible = screen_under_mouse(mtm)
        .or_else(|| NSScreen::mainScreen(mtm))
        .map(|s| s.visibleFrame())
        .unwrap_or(NSRect::ZERO);
    // Entière à l'écran : réduite si elle dépasse 80 % de la place.
    let scale = (visible.size.width * 0.8 / base.width)
        .min(visible.size.height * 0.8 / base.height)
        .clamp(0.05, 1.0);
    let size = NSSize::new((base.width * scale).round(), (base.height * scale).round());
    // Les suivantes se décalent un peu, pour rester visibles.
    let shift = (count() % 8) as f64 * 24.0;
    let origin = NSPoint::new(
        visible.origin.x + (visible.size.width - size.width) / 2.0 + shift,
        visible.origin.y + (visible.size.height - size.height) / 2.0 - shift,
    );
    // SAFETY: initialiseur désigné de NSWindow, hérité par NSPanel.
    let panel: Retained<NSPanel> = unsafe {
        msg_send![
            NSPanel::alloc(mtm),
            initWithContentRect: NSRect::new(origin, size),
            styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            backing: NSBackingStoreType::Buffered,
            defer: false
        ]
    };
    // SAFETY: on garde la référence ; AppKit ne doit pas la libérer.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setFloatingPanel(true);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setHidesOnDeactivate(false);
    panel.setAlphaValue(f64::from(prefs::float_opacity()) / 100.0);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setSharingType(sharing());
    let picture = NSImage::initWithCGImage_size(NSImage::alloc(), &image, base);
    let view = FloatView::new(mtm, id, picture, base, scale);
    let name = png
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    view.setAccessibilityElement(true);
    // SAFETY: constante AppKit fournie par le système.
    view.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityImageRole }));
    view.setAccessibilityLabel(Some(&ns(&format!("Capture au premier plan, {name}"))));
    view.setToolTip(Some(&ns(
        "Glisser : déplacer · molette : taille · double-clic : fermer · clic droit : actions",
    )));
    panel.setContentView(Some(&view));
    panel.orderFrontRegardless();
    FLOATS.with(|floats| {
        floats.borrow_mut().push(Floating {
            id,
            panel,
            image,
            points,
            png,
        });
    });
    tracing::info!(nombre = count(), "capture au premier plan");
}

fn sharing() -> NSWindowSharingType {
    if prefs::floats_in_captures() {
        NSWindowSharingType::ReadOnly
    } else {
        NSWindowSharingType::None
    }
}

/// Réglage « Apparaissent dans les captures » changé.
pub fn refresh_sharing() {
    FLOATS.with(|floats| {
        for f in floats.borrow().iter() {
            f.panel.setSharingType(sharing());
        }
    });
}

fn close(id: usize) {
    let removed = FLOATS.with(|floats| {
        let mut floats = floats.borrow_mut();
        let index = floats.iter().position(|p| p.id == id)?;
        Some(floats.remove(index))
    });
    if let Some(f) = removed {
        dismiss(f);
    }
}

pub fn close_all() {
    for f in FLOATS.with(|floats| std::mem::take(&mut *floats.borrow_mut())) {
        dismiss(f);
    }
}

/// La vue est peut-être en train de traiter l'événement : on la masque, et on la
/// rend au tour de boucle suivant.
fn dismiss(f: Floating) {
    f.panel.orderOut(None);
    CLOSED.with(|closed| closed.borrow_mut().push(f));
    toolbox_kit::system::on_main_thread(|| {
        CLOSED.with(|closed| closed.borrow_mut().clear());
    });
}

thread_local! {
    static CLOSED: RefCell<Vec<Floating>> = const { RefCell::new(Vec::new()) };
}
