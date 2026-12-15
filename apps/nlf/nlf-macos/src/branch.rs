//! Le décor du panneau : la branche d'oranger du jour, dessinée à partir de
//! [`Scene`], ou sa version sobre (des points).

use std::cell::{Cell, RefCell};
use std::time::Instant;

use nlf_core::scene::BRANCH;
use nlf_core::{Fruit, Scene, Size};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAffineTransformNSAppKitAdditions, NSAppearanceCustomization,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSAttributedStringNSStringDrawing,
    NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSGradient,
    NSGraphicsContext, NSLineCapStyle, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSAffineTransform, NSArray, NSAttributedString, NSDictionary, NSPoint, NSRect, NSSize, NSString,
};
use toolbox_kit::system;

use crate::app;
use crate::prefs::Decor;

pub const WIDTH: f64 = 268.0;
const HEIGHT: f64 = 92.0;
const PLAIN_HEIGHT: f64 = 14.0;
/// Durée du mûrissement final, en secondes.
const POP: f64 = 0.9;
/// Longueur des pédoncules, un par place : la branche ne doit pas être régulière.
const STEMS: [f64; BRANCH + 1] = [8.0, 15.0, 9.0, 17.0, 7.0, 14.0, 10.0, 16.0, 7.0];

/// Comment dessiner, indépendamment de ce qu'on dessine.
pub struct Style {
    pub dark: bool,
    pub decor: Decor,
    /// Couleur des oranges mûres.
    pub ripe: Retained<NSColor>,
    /// Mûrissement final de la dernière orange, de 0 à 1.
    pub pop: Option<f64>,
}

pub struct Ivars {
    scene: RefCell<Scene>,
    decor: Cell<Decor>,
    ripe: RefCell<Retained<NSColor>>,
    popping: Cell<Option<Instant>>,
    frame: RefCell<Option<system::Timer>>,
}

define_class!(
    // SAFETY: sous-classe de NSView, utilisée sur le thread principal ; `Drop`
    // n'est pas implémenté.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NLFBranchView"]
    #[ivars = Ivars]
    pub struct BranchView;

    impl BranchView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let style = Style {
                dark: self.is_dark(),
                decor: self.ivars().decor.get(),
                ripe: self.ivars().ripe.borrow().clone(),
                pop: self.pop(),
            };
            draw(&self.ivars().scene.borrow(), self.bounds().size, &style);
        }
    }
);

impl BranchView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            scene: RefCell::default(),
            decor: Cell::new(Decor::Tree),
            ripe: RefCell::new(orange()),
            popping: Cell::new(None),
            frame: RefCell::default(),
        });
        // SAFETY: initialiseur désigné de NSView, appelé une seule fois.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setAccessibilityElement(true);
        // SAFETY: constante AppKit fournie par le système.
        view.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityImageRole }));
        view
    }

    pub fn show(&self, scene: &Scene, decor: Decor, ripe: Retained<NSColor>) {
        let same = *self.ivars().scene.borrow() == *scene
            && self.ivars().decor.get() == decor
            && *self.ivars().ripe.borrow() == ripe;
        if same {
            return;
        }
        self.setAccessibilityLabel(Some(&NSString::from_str(&scene.spoken())));
        *self.ivars().scene.borrow_mut() = scene.clone();
        self.ivars().decor.set(decor);
        *self.ivars().ripe.borrow_mut() = ripe;
        self.setNeedsDisplay(true);
    }

    /// La dernière orange finit de mûrir sous les yeux. Avec « Réduire les
    /// animations », elle est mûre d'emblée.
    pub fn ripen(&self) {
        if !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
            self.ivars().popping.set(Some(Instant::now()));
            self.step();
        }
    }

    /// Image suivante de l'animation en cours.
    pub fn step(&self) {
        self.setNeedsDisplay(true);
        let next = self
            .pop()
            .map(|_| system::after(1.0 / 60.0, || app::with(app::App::animate)));
        if next.is_none() {
            self.ivars().popping.set(None);
        }
        *self.ivars().frame.borrow_mut() = next;
    }

    fn pop(&self) -> Option<f64> {
        let part = self.ivars().popping.get()?.elapsed().as_secs_f64() / POP;
        (part < 1.0).then_some(part)
    }

    fn is_dark(&self) -> bool {
        // SAFETY: constantes AppKit fournies par le système.
        unsafe {
            let names = NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]);
            self.effectiveAppearance()
                .bestMatchFromAppearancesWithNames(&names)
                .is_some_and(|name| name.isEqualToString(NSAppearanceNameDarkAqua))
        }
    }
}

pub fn height(decor: Decor) -> f64 {
    match decor {
        Decor::Tree => HEIGHT,
        Decor::Plain => PLAIN_HEIGHT,
    }
}

// --- Dessin -------------------------------------------------------------------------

/// L'orange de la charte.
pub fn orange() -> Retained<NSColor> {
    hex(0x00F9_7316)
}

fn hex(value: u32) -> Retained<NSColor> {
    let part = |shift: u32| f64::from((value >> shift) & 0xFF) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.0)
}

fn mix(from: &NSColor, to: &NSColor, part: f64) -> Retained<NSColor> {
    from.blendedColorWithFraction_ofColor(part.clamp(0.0, 1.0), to)
        .unwrap_or_else(|| to.colorWithAlphaComponent(1.0))
}

fn disc(x: f64, y: f64, radius: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
        NSPoint::new(x - radius, y - radius),
        NSSize::new(radius * 2.0, radius * 2.0),
    ))
}

pub fn draw(scene: &Scene, size: NSSize, style: &Style) {
    match style.decor {
        Decor::Tree => draw_tree(scene, size, style),
        Decor::Plain => draw_plain(scene, size, style),
    }
}

/// Hauteur de la branche à l'abscisse `x`.
fn branch_y(x: f64) -> f64 {
    let t = x / WIDTH;
    67.0 + 5.0 * (t * 5.2 + 0.4).sin() - 4.0 * t
}

fn slot_x(index: usize) -> f64 {
    25.0 + 26.0 * index as f64
}

fn radius(size: Size) -> f64 {
    match size {
        Size::Small => 8.5,
        Size::Medium => 11.0,
        Size::Large => 13.0,
    }
}

struct Palette {
    sky: [Retained<NSColor>; 2],
    wood: Retained<NSColor>,
    leaf: Retained<NSColor>,
    vein: Retained<NSColor>,
    young: Retained<NSColor>,
    text: Retained<NSColor>,
}

impl Palette {
    fn new(dark: bool) -> Self {
        let [top, bottom, wood, leaf, vein, young, text] = if dark {
            [
                0x0027_3449,
                0x0017_2033,
                0x0094_A3B8,
                0x005F_A052,
                0x003F_7A3A,
                0x007D_B24F,
                0x00CB_D5E1,
            ]
        } else {
            [
                0x00FF_F9F2,
                0x00FF_E4C9,
                0x0033_4155,
                0x005E_A14E,
                0x003F_7D38,
                0x0078_B046,
                0x0033_4155,
            ]
        };
        Self {
            sky: [hex(top), hex(bottom)],
            wood: hex(wood),
            leaf: hex(leaf),
            vein: hex(vein),
            young: hex(young),
            text: hex(text),
        }
    }
}

fn draw_tree(scene: &Scene, size: NSSize, style: &Style) {
    let colors = Palette::new(style.dark);
    let card = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
        NSRect::new(NSPoint::ZERO, size),
        12.0,
        12.0,
    );
    NSGraphicsContext::saveGraphicsState_class();
    card.addClip();
    if let Some(sky) = NSGradient::initWithStartingColor_endingColor(
        NSGradient::alloc(),
        &colors.sky[1],
        &colors.sky[0],
    ) {
        sky.drawInBezierPath_angle(&card, 90.0);
    }
    draw_branch(&colors);
    let last = scene.oranges.len().saturating_sub(1);
    for (index, size) in scene.oranges.iter().enumerate() {
        let pop = style.pop.filter(|_| index == last && scene.more == 0);
        draw_orange(index, *size, pop, &colors, style);
    }
    if let Some((ripe, size)) = scene.growing {
        draw_growing(scene.oranges.len(), Fruit::at(ripe), size, &colors, style);
    }
    if let Some(drunk) = scene.juice {
        draw_juice(240.0, 7.0, drunk as f64 / 1000.0, &colors, style);
    }
    if scene.more > 0 {
        let label = text(&format!("+{}", scene.more), 12.0, &colors.text);
        label.drawAtPoint(NSPoint::new(12.0, 7.0));
    }
    NSGraphicsContext::restoreGraphicsState_class();
}

fn draw_branch(colors: &Palette) {
    // Le bois : un trait qui s'affine du tronc vers la pointe.
    let tip = slot_x(BRANCH) + 6.0;
    let wood = NSBezierPath::new();
    let edge = |x: f64, side: f64| {
        let thick = 5.0 - 3.8 * (x.max(0.0) / tip);
        NSPoint::new(x, branch_y(x) + side * thick)
    };
    let steps = 40;
    let at = |n: i32| -6.0 + (tip + 6.0) * f64::from(n) / f64::from(steps);
    wood.moveToPoint(edge(at(0), 1.0));
    (1..=steps).for_each(|n| wood.lineToPoint(edge(at(n), 1.0)));
    (0..=steps)
        .rev()
        .for_each(|n| wood.lineToPoint(edge(at(n), -1.0)));
    wood.closePath();
    colors.wood.setFill();
    wood.fill();
    // Le feuillage, au-dessus surtout.
    for index in 0..=BRANCH {
        let x = slot_x(index) - 12.0;
        let up = 52.0 + 26.0 * (index as f64 * 2.1).sin();
        draw_leaf(x, branch_y(x) + 2.0, up, 21.0, colors);
        if index % 2 == 1 {
            draw_leaf(x + 5.0, branch_y(x) + 2.0, up + 62.0, 17.0, colors);
        }
        if index % 3 == 2 {
            draw_leaf(x + 2.0, branch_y(x) - 2.0, -38.0, 14.0, colors);
        }
    }
    draw_leaf(tip - 2.0, branch_y(tip), 12.0, 22.0, colors);
}

/// Une feuille partant de (x, y), orientée à `angle` degrés.
fn draw_leaf(x: f64, y: f64, angle: f64, length: f64, colors: &Palette) {
    let place = NSAffineTransform::transform();
    place.translateXBy_yBy(x, y);
    place.rotateByDegrees(angle);
    let half = length * 0.27;
    let leaf = NSBezierPath::new();
    leaf.moveToPoint(NSPoint::ZERO);
    leaf.curveToPoint_controlPoint1_controlPoint2(
        NSPoint::new(length, 0.0),
        NSPoint::new(length * 0.25, half * 1.5),
        NSPoint::new(length * 0.7, half * 1.3),
    );
    leaf.curveToPoint_controlPoint1_controlPoint2(
        NSPoint::ZERO,
        NSPoint::new(length * 0.7, -half * 1.3),
        NSPoint::new(length * 0.25, -half * 1.5),
    );
    leaf.closePath();
    let vein = NSBezierPath::new();
    vein.moveToPoint(NSPoint::new(1.0, 0.0));
    vein.lineToPoint(NSPoint::new(length * 0.78, 0.0));
    vein.setLineWidth(1.0);
    NSGraphicsContext::saveGraphicsState_class();
    place.concat();
    colors.leaf.setFill();
    leaf.fill();
    colors.vein.setStroke();
    vein.stroke();
    NSGraphicsContext::restoreGraphicsState_class();
}

/// Le pédoncule d'une place ; rend l'abscisse et le bas du pédoncule.
fn draw_stem(index: usize, colors: &Palette) -> (f64, f64) {
    let index = index.min(BRANCH);
    let x = slot_x(index);
    let (top, end) = (branch_y(x), branch_y(x) - STEMS[index]);
    let stem = NSBezierPath::new();
    stem.moveToPoint(NSPoint::new(x, top));
    stem.lineToPoint(NSPoint::new(x, end));
    stem.setLineWidth(1.8);
    stem.setLineCapStyle(NSLineCapStyle::Round);
    colors.wood.setStroke();
    stem.stroke();
    (x, end)
}

fn draw_orange(index: usize, size: Size, pop: Option<f64>, colors: &Palette, style: &Style) {
    let (x, end) = draw_stem(index, colors);
    // Les dernières couleurs arrivent d'abord, puis le fruit rebondit.
    let (color, scale) = pop.map_or((style.ripe.clone(), 1.0), |t| {
        let turned = (t / 0.55).min(1.0);
        let bounce = (t * std::f64::consts::PI * 3.0).sin() * 0.22 * (1.0 - t);
        (
            mix(&almost(colors, style), &style.ripe, turned),
            1.0 + bounce,
        )
    });
    let r = radius(size) * scale;
    draw_round(x, end - r, r, &color, colors);
}

/// La couleur d'un fruit presque mûr.
fn almost(colors: &Palette, style: &Style) -> Retained<NSColor> {
    mix(&colors.young, &style.ripe, 0.6)
}

fn draw_round(x: f64, y: f64, r: f64, color: &NSColor, colors: &Palette) {
    color.setFill();
    disc(x, y, r).fill();
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.32).setFill();
    disc(x - r * 0.36, y + r * 0.34, r * 0.26).fill();
    // Le calice.
    colors.vein.setFill();
    disc(x, y + r - 0.6, (r * 0.2).max(1.4)).fill();
}

fn draw_growing(index: usize, fruit: Fruit, size: Size, colors: &Palette, style: &Style) {
    let (x, end) = draw_stem(index, colors);
    match fruit {
        Fruit::Bud(t) => {
            let (w, h) = (2.6 + 1.2 * t, 3.6 + 2.0 * t);
            colors.young.setFill();
            NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                NSPoint::new(x - w, end - 2.0 * h),
                NSSize::new(2.0 * w, 2.0 * h),
            ))
            .fill();
            // Le blanc des pétales pointe au bout.
            hex(0x00FF_FDF8).setFill();
            disc(x, end - 2.0 * h + w * 0.8, w * (0.35 + 0.45 * t)).fill();
        }
        Fruit::Flower(t) => {
            // Elle s'ouvre, puis reste épanouie.
            let open = (t * 2.0).min(1.0);
            let (reach, petal) = (2.6 + 2.6 * open, 2.8 + 1.5 * open);
            let y = end - reach - petal + 1.0;
            for n in 0..5 {
                let angle =
                    f64::from(n) * std::f64::consts::TAU / 5.0 + std::f64::consts::FRAC_PI_2;
                let shape = disc(x + reach * angle.cos(), y + reach * angle.sin(), petal);
                hex(0x00FF_FDF8).setFill();
                shape.fill();
                hex(0x00E9_B48A).setStroke();
                shape.setLineWidth(0.7);
                shape.stroke();
            }
            hex(0x00FB_BF24).setFill();
            disc(x, y, 2.6).fill();
        }
        Fruit::Green(t) => {
            let r = 4.0 + (radius(size) - 4.0) * t;
            // Vert d'abord, il ne se colore que dans la seconde moitié.
            let color = mix(
                &colors.young,
                &almost(colors, style),
                (t - 0.45).max(0.0) / 0.55,
            );
            draw_round(x, end - r, r, &color, colors);
        }
    }
}

/// Un verre de jus centré sur `x`, posé à `y`, qui se vide avec la pause.
fn draw_juice(x: f64, y: f64, drunk: f64, colors: &Palette, style: &Style) {
    let (top, bottom, height) = (11.0, 8.0, 32.0);
    let glass = |from: f64, to: f64| {
        let half = |h: f64| bottom + (top - bottom) * h / height;
        let path = NSBezierPath::new();
        path.moveToPoint(NSPoint::new(x - half(from), y + from));
        path.lineToPoint(NSPoint::new(x + half(from), y + from));
        path.lineToPoint(NSPoint::new(x + half(to), y + to));
        path.lineToPoint(NSPoint::new(x - half(to), y + to));
        path.closePath();
        path
    };
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, if style.dark { 0.14 } else { 0.6 })
        .setFill();
    glass(0.0, height).fill();
    // La paille, derrière le jus.
    let straw = NSBezierPath::new();
    straw.moveToPoint(NSPoint::new(x - 2.0, y + 4.0));
    straw.lineToPoint(NSPoint::new(x + 8.0, y + height + 9.0));
    straw.setLineWidth(2.2);
    straw.setLineCapStyle(NSLineCapStyle::Round);
    colors.text.setStroke();
    straw.stroke();
    let level = 2.0 + (height - 8.0) * (1.0 - drunk.clamp(0.0, 1.0));
    style.ripe.colorWithAlphaComponent(0.92).setFill();
    glass(1.0, level).fill();
    let rim = glass(0.0, height);
    rim.setLineWidth(1.3);
    colors.text.colorWithAlphaComponent(0.7).setStroke();
    rim.stroke();
}

/// Décor sobre : un point par orange, un anneau pour la session en cours.
fn draw_plain(scene: &Scene, size: NSSize, style: &Style) {
    let (r, y) = (5.0, size.height / 2.0);
    let at = |index: usize| r + 1.0 + 18.0 * index as f64;
    let last = scene.oranges.len().saturating_sub(1);
    for index in 0..scene.oranges.len() {
        let grown = match style.pop {
            Some(t) if index == last && scene.more == 0 => (t * 2.0).min(1.0),
            _ => 1.0,
        };
        style.ripe.setFill();
        disc(at(index), y, r * grown).fill();
    }
    let mut next = at(scene.oranges.len());
    if let Some((ripe, _)) = scene.growing {
        let ring = disc(next, y, r - 0.75);
        ring.setLineWidth(1.5);
        NSColor::tertiaryLabelColor().setStroke();
        ring.stroke();
        let arc = NSBezierPath::new();
        arc.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
            NSPoint::new(next, y),
            r - 0.75,
            90.0,
            90.0 - 0.36 * ripe as f64,
            true,
        );
        arc.setLineWidth(1.5);
        style.ripe.setStroke();
        arc.stroke();
        next += 18.0;
    }
    if scene.more > 0 {
        let label = text(
            &format!("+{}", scene.more),
            11.0,
            &NSColor::secondaryLabelColor(),
        );
        label.drawAtPoint(NSPoint::new(next - r, y - label.size().height / 2.0));
    }
}

fn text(value: &str, size: f64, color: &NSColor) -> Retained<NSAttributedString> {
    // SAFETY: constantes AppKit fournies par le système.
    let (font_key, color_key, weight) = unsafe {
        (
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            objc2_app_kit::NSFontWeightSemibold,
        )
    };
    let font = NSFont::monospacedDigitSystemFontOfSize_weight(size, weight);
    let values: [&AnyObject; 2] = [&font, color];
    let attributes = NSDictionary::from_slices(&[font_key, color_key], &values);
    // SAFETY: les attributs sont une police et une couleur, comme attendu.
    unsafe {
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            &NSString::from_str(value),
            Some(&attributes),
        )
    }
}
