//! La réglette du panneau : on la fait glisser, ou défiler, pour choisir la durée
//! du prochain focus à la minute près. Un point marque la durée par défaut.

use std::cell::{Cell, RefCell};

use nlf_core::ruler::Ruler;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAttributedStringNSStringDrawing, NSBezierPath, NSColor, NSEvent,
    NSEventPhase, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
    NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
    NSHapticFeedbackPerformer, NSView,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use toolbox_kit::accent;

use crate::app;

pub const HEIGHT: f64 = 58.0;
/// Écart entre deux minutes, en points.
const STEP: f64 = 8.0;
const TICK_WIDTH: f64 = 2.5;
const TICK_BOTTOM: f64 = 16.0;
const TICK_SHORT: f64 = 16.0;
const TICK_LONG: f64 = 24.0;
/// En deçà, un appui est un clic et non un glissement.
const CLICK_SLOP: f64 = 3.0;

pub struct Ivars {
    ruler: RefCell<Ruler>,
    default: Cell<i64>,
    /// Abscisse du dernier point du geste, et distance parcourue.
    last_x: Cell<f64>,
    travelled: Cell<f64>,
}

define_class!(
    // SAFETY: sous-classe de NSView sans `Drop`, utilisée sur le thread principal.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NLFRulerView"]
    #[ivars = Ivars]
    pub struct RulerView;

    impl RulerView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().last_x.set(event.locationInWindow().x);
            self.ivars().travelled.set(0.0);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let x = event.locationInWindow().x;
            let dx = x - self.ivars().last_x.replace(x);
            let travelled = self.ivars().travelled.get() + dx.abs();
            self.ivars().travelled.set(travelled);
            // La réglette suit la main : vers la gauche, la durée augmente.
            self.slide(-dx / STEP, false);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if self.ivars().travelled.get() >= CLICK_SLOP {
                self.slide(0.0, true);
            } else if event.clickCount() == 2 {
                app::with(|a| a.choose(self.ivars().default.get(), true));
            } else {
                // Un clic amène la graduation visée sous le repère.
                let at = self.convertPoint_fromView(event.locationInWindow(), None);
                let delta = (at.x - self.bounds().size.width / 2.0) / STEP;
                self.slide(delta, true);
            }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let (dx, dy) = (event.scrollingDeltaX(), event.scrollingDeltaY());
            let sideways = dx.abs() > dy.abs();
            // Vers le haut, la durée augmente, que le défilement soit « naturel » ou non.
            let up = if event.isDirectionInvertedFromDevice() {
                -dy
            } else {
                dy
            };
            let delta = if sideways { -dx } else { up };
            if !event.hasPreciseScrollingDeltas() {
                // Molette à crans : une minute par cran.
                if delta != 0.0 {
                    self.slide(delta.signum(), true);
                }
                return;
            }
            let over = |phase: NSEventPhase| {
                phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled)
            };
            let done = over(event.phase()) || over(event.momentumPhase());
            self.slide(delta / STEP, done);
        }

        // Le panneau vient de s'ouvrir : le premier clic compte déjà.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self) -> bool {
            self.slide(1.0, true);
            true
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self) -> bool {
            self.slide(-1.0, true);
            true
        }
    }
);

impl RulerView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            ruler: RefCell::new(Ruler::new(0)),
            default: Cell::new(0),
            last_x: Cell::new(0.0),
            travelled: Cell::new(0.0),
        });
        // SAFETY: initialiseur désigné de NSView, appelé une seule fois.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setAccessibilityElement(true);
        // SAFETY: constante AppKit fournie par le système.
        view.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilitySliderRole }));
        view.setAccessibilityLabel(Some(&NSString::from_str("Durée du focus, en minutes")));
        view
    }

    /// Affiche `minutes`, et marque la durée par défaut.
    pub fn show(&self, minutes: i64, default: i64) {
        self.ivars().ruler.borrow_mut().follow(minutes);
        if self.ivars().default.replace(default) != default {
            self.setToolTip(Some(&NSString::from_str(&format!(
                "Glisser pour régler la durée. Double-clic : {default}\u{a0}min, la durée par défaut."
            ))));
        }
        // SAFETY: la valeur d'un curseur est un nombre.
        unsafe { self.setAccessibilityValue(Some(&NSNumber::new_i64(minutes))) };
        self.setNeedsDisplay(true);
    }

    /// Fait défiler la réglette ; `done` : le geste est fini, elle se cale.
    fn slide(&self, delta: f64, done: bool) {
        let (changed, minutes) = {
            let mut ruler = self.ivars().ruler.borrow_mut();
            let changed = ruler.slide(delta);
            if done {
                ruler.settle();
            }
            (changed, ruler.minutes())
        };
        self.setNeedsDisplay(true);
        if changed {
            // Un cran sous le doigt à chaque minute (trackpad Force Touch).
            NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
                NSHapticFeedbackPattern::Alignment,
                NSHapticFeedbackPerformanceTime::Now,
            );
        }
        if changed || done {
            app::with(|a| a.choose(minutes, done));
        }
    }

    fn draw(&self) {
        let ruler = *self.ivars().ruler.borrow();
        let width = self.bounds().size.width;
        let middle = width / 2.0;
        let accent = accent::color();
        let quiet = NSColor::tertiaryLabelColor();
        let text = NSColor::secondaryLabelColor();
        for minute in ruler.ticks(middle / STEP) {
            let x = middle + (minute as f64 - ruler.position()) * STEP;
            // Fondu vers les bords.
            let fade = ((middle - (x - middle).abs()) / 44.0).clamp(0.0, 1.0);
            let labelled = minute % 5 == 0;
            let color = if minute <= ruler.minutes() {
                &accent
            } else {
                &quiet
            };
            faded(color, fade).setFill();
            let height = if labelled { TICK_LONG } else { TICK_SHORT };
            let radius = TICK_WIDTH / 2.0;
            let tick = NSRect::new(
                NSPoint::new(x - radius, TICK_BOTTOM),
                NSSize::new(TICK_WIDTH, height),
            );
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(tick, radius, radius).fill();
            if labelled {
                let label = number(minute, &faded(&text, fade));
                let size = label.size();
                label.drawAtPoint(NSPoint::new(
                    x - size.width / 2.0,
                    TICK_BOTTOM + TICK_LONG + 3.0,
                ));
            }
            // La durée par défaut : un point sous sa graduation.
            if minute == self.ivars().default.get() && minute != ruler.minutes() {
                let dot = NSRect::new(NSPoint::new(x - 2.0, 7.0), NSSize::new(4.0, 4.0));
                faded(&text, fade).setFill();
                NSBezierPath::bezierPathWithOvalInRect(dot).fill();
            }
        }
        // Le repère, fixe au milieu.
        let pointer = NSBezierPath::new();
        pointer.moveToPoint(NSPoint::new(middle, 12.0));
        pointer.lineToPoint(NSPoint::new(middle - 5.0, 4.0));
        pointer.lineToPoint(NSPoint::new(middle + 5.0, 4.0));
        pointer.closePath();
        accent.setFill();
        pointer.fill();
    }
}

fn faded(color: &NSColor, alpha: f64) -> Retained<NSColor> {
    // Multiplie l'opacité : les couleurs de texte du système sont déjà translucides.
    color.colorWithAlphaComponent(color.alphaComponent() * alpha)
}

fn number(minute: i64, color: &NSColor) -> Retained<NSAttributedString> {
    use objc2::AnyThread;
    // SAFETY: constantes AppKit fournies par le système.
    let (font_key, color_key, weight) = unsafe {
        (
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            objc2_app_kit::NSFontWeightMedium,
        )
    };
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(11.0, weight);
    let values: [&AnyObject; 2] = [&font, color];
    let attributes = NSDictionary::from_slices(&[font_key, color_key], &values);
    // SAFETY: les attributs sont une police et une couleur, comme attendu.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(&minute.to_string()),
            Some(&attributes),
        )
    }
}
