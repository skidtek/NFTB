//! Capture défilante : NFF capture la zone, fait défiler son contenu (molette
//! simulée), recommence, et assemble les images (`nff_core::stitch`). Elle s'arrête
//! d'elle-même en bas de la page, ou à ⎋, à un clic, ou au bouton du panneau.

use std::cell::RefCell;

use nff_core::geometry::Rect;
use nff_core::stitch::{self, Step, Stitcher};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSEvent, NSFont, NSGlassEffectView,
    NSGlassEffectViewStyle, NSPanel, NSStackView, NSStatusWindowLevel, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindowCollectionBehavior, NSWindowSharingType,
    NSWindowStyleMask,
};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGColorSpace, CGImage};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use toolbox_kit::accessibility::{self, GlobalMonitor, ScrollStyle};
use toolbox_kit::system::{self, Timer};

use crate::{app, capture, prefs};

const ESCAPE: u16 = 53;

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

/// Vitesse de défilement (réglage `scrollSpeed`) : part de la zone parcourue à
/// chaque pas, et pause pour laisser la page se dessiner.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Speed {
    Slow,
    #[default]
    Normal,
    Fast,
}

impl Speed {
    pub const ALL: [Self; 3] = [Self::Slow, Self::Normal, Self::Fast];

    pub fn code(self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Normal => "normal",
            Self::Fast => "fast",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.code() == code)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Slow => "Lente (pages lourdes, animations)",
            Self::Normal => "Normale",
            Self::Fast => "Rapide",
        }
    }

    fn step(self) -> f64 {
        match self {
            Self::Slow => 0.4,
            Self::Normal => 0.6,
            Self::Fast => 0.8,
        }
    }

    fn pause(self) -> f64 {
        match self {
            Self::Slow => 0.45,
            Self::Normal => 0.25,
            Self::Fast => 0.12,
        }
    }
}

struct Session {
    rect: Rect,
    main_height: f64,
    stitcher: Option<Stitcher>,
    space: Option<CFRetained<CGColorSpace>>,
    /// Pixels par point de la zone (2 sur Retina).
    scale: f64,
    /// De combien de pixels le contenu monte à chaque pas (appris au premier).
    expected: usize,
    /// Images d'affilée sans nouveauté (page immobile).
    stalls: u32,
    /// Images d'affilée où le recouvrement n'est pas retrouvé (animation, contenu
    /// qui se charge…) : la première fois on reprend l'image sans défiler, ensuite
    /// on suit le pas habituel.
    lost: u32,
    /// Pas forcés d'affilée (au-delà de 3 : la page change trop, on s'arrête).
    forced: u32,
    stopping: bool,
    _monitor: Option<GlobalMonitor>,
    hud: Retained<NSPanel>,
    status: Retained<NSTextField>,
    _target: Retained<HudTarget>,
    timer: Option<Timer>,
    /// Où était le pointeur (écran, origine en haut) : il y revient à la fin.
    pointer: (f64, f64),
    /// Partie de la zone qui défile vraiment (pixels), repérée au premier mouvement :
    /// dans une fenêtre entière, la barre latérale et la barre d'outils restent
    /// fixes et empêcheraient de raccorder les images. `None` : toute la zone.
    crop: Option<(usize, usize, usize, usize)>,
    /// La partie qui défile a déjà été cherchée.
    fitted: bool,
    /// Molette simple d'abord ; geste de trackpad si la page ne bouge pas (Brave…).
    style: ScrollStyle,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

pub fn is_active() -> bool {
    SESSION.with(|s| s.borrow().is_some())
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NFFScrollHudTarget"]
    struct HudTarget;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for HudTarget {}

    impl HudTarget {
        #[unsafe(method(finish:))]
        fn finish(&self, _sender: Option<&AnyObject>) {
            stop(false);
        }

        #[unsafe(method(cancel:))]
        fn cancel(&self, _sender: Option<&AnyObject>) {
            stop(true);
        }
    }
);

/// Permission « Accessibilité » : NFF en a besoin pour faire défiler une autre app
/// et pour voir ⎋ ou un clic pendant qu'elle a le clavier.
pub fn has_permission(mtm: MainThreadMarker) -> bool {
    if accessibility::is_trusted(false) {
        return true;
    }
    if toolbox_kit::dialogs::confirm(
        mtm,
        "NFF a besoin de l'accessibilité",
        "Pour faire défiler la page à votre place, puis s'arrêter à ⎋ ou à un clic, macOS demande la permission « Accessibilité ». NFF n'envoie que la molette, sous la zone choisie. Une fois NFF autorisé dans Réglages Système, relancez la capture.",
        "Autoriser…",
        false,
    ) && !accessibility::is_trusted(true)
    {
        accessibility::open_settings();
    }
    false
}

/// Commence sur `rect` (points, coordonnées AppKit) : première image tout de suite.
pub fn start(mtm: MainThreadMarker, rect: Rect, main_height: f64) {
    let (hud, status, target) = hud(mtm, rect);
    // La molette va à ce qui est sous le pointeur : on le place au centre de la
    // zone (après un clic sur une fenêtre, il peut être sur sa barre de titre).
    let mouse = NSEvent::mouseLocation();
    let pointer = (mouse.x, main_height - mouse.y);
    let flipped = rect.flipped(main_height);
    accessibility::move_pointer((
        flipped.x + flipped.width / 2.0,
        flipped.y + flipped.height / 2.0,
    ));
    let monitor = GlobalMonitor::keys_and_clicks(|event| {
        // ⎋ ou n'importe quel clic : on garde ce qui est assemblé.
        if event.r#type() != objc2_app_kit::NSEventType::KeyDown || event.keyCode() == ESCAPE {
            system::on_main_thread(|| stop(false));
        }
    });
    SESSION.with(|s| {
        *s.borrow_mut() = Some(Session {
            rect,
            main_height,
            stitcher: None,
            space: None,
            scale: 1.0,
            expected: 0,
            stalls: 0,
            lost: 0,
            forced: 0,
            stopping: false,
            _monitor: monitor,
            hud,
            status,
            _target: target,
            timer: None,
            pointer,
            crop: None,
            fitted: false,
            style: ScrollStyle::Wheel,
        });
    });
    tracing::info!("capture défilante commencée");
    capture::capture_rect(rect, main_height);
}

/// Une image de la zone est arrivée.
pub fn frame(image: &CGImage) {
    let Some((data, full_width, full_height)) = capture::rgba(image) else {
        stop(false);
        return;
    };
    let speed = prefs::scroll_speed();
    let max = prefs::scroll_max_height();
    let next = SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let session = s.as_mut()?;
        if session.stopping {
            return Some(Next::Stop);
        }
        if !session.fitted
            && let Some(stitcher) = session.stitcher.as_ref()
            && stitcher.width() == full_width
            && stitcher.height() == full_height
            && let Some(area) =
                stitch::changed_area(stitcher.previous(), &data, full_width, full_height)
        {
            session.fitted = true;
            let (_, _, w, h) = area;
            let smaller = w * 20 < full_width * 19 || h * 20 < full_height * 19;
            // Assez grande : pas un simple indicateur animé dans un coin.
            if smaller && w * 4 >= full_width && h * 4 >= full_height {
                let first = stitch::crop(stitcher.previous(), full_width, area);
                session.stitcher = Some(Stitcher::new(&first, w, h));
                session.crop = Some(area);
                // La molette doit tomber dans la partie qui défile.
                let flipped = session.rect.flipped(session.main_height);
                let (x, y) = (
                    area.0 as f64 + w as f64 / 2.0,
                    area.1 as f64 + h as f64 / 2.0,
                );
                accessibility::move_pointer((
                    flipped.x + x / session.scale,
                    flipped.y + y / session.scale,
                ));
                tracing::info!(
                    x = area.0,
                    y = area.1,
                    largeur = w,
                    hauteur = h,
                    "partie qui défile repérée"
                );
            }
        }
        let (data, width, height) = match session.crop {
            Some(area) => (stitch::crop(&data, full_width, area), area.2, area.3),
            None => (data, full_width, full_height),
        };
        match session.stitcher.as_mut() {
            None => {
                session.scale = width as f64 / session.rect.width.max(1.0);
                session.space = CGImage::color_space(Some(image));
                session.stitcher = Some(Stitcher::new(&data, width, height));
            }
            Some(stitcher) => {
                let mut step = stitcher.push(&data, session.expected);
                // Deuxième échec : la page a sans doute chargé du contenu ; on
                // garde le pas habituel plutôt que de tout arrêter.
                let mut forced = false;
                // Jamais avant le premier vrai raccord : au début, un carrousel animé peut
                // changer l'image sans que la page ait bougé.
                if step == Step::Lost
                    && session.lost >= 1
                    && session.expected > 0
                    && stitcher.height() > height
                {
                    step = stitcher.force(&data, session.expected);
                    forced = step != Step::Lost;
                }
                // Des nombres seulement : jamais l'image.
                tracing::info!(
                    ?step,
                    attendu = session.expected,
                    concordance = stitcher.last_score().map(|v| (v * 100.0).round()),
                    hauteur = stitcher.height(),
                    "pas"
                );
                if forced {
                    tracing::info!(pas = session.expected, "pas forcé (page rechargée)");
                }
                match step {
                    Step::Added(dy) => {
                        session.stalls = 0;
                        session.lost = 0;
                        session.forced = if forced { session.forced + 1 } else { 0 };
                        if !forced {
                            session.expected = dy;
                        }
                    }
                    Step::Still => {
                        session.stalls += 1;
                        // Rien n'a encore bougé après deux crans : l'app n'écoute
                        // peut-être que le trackpad. On change de manière, on repart.
                        if session.stalls == 2
                            && session.style == ScrollStyle::Wheel
                            && stitcher.height() <= height
                        {
                            session.style = ScrollStyle::Gesture;
                            session.stalls = 0;
                            tracing::info!("molette ignorée : geste de trackpad");
                        }
                    }
                    Step::Lost => session.lost += 1,
                }
            }
        }
        let total = session.stitcher.as_ref().map_or(0, Stitcher::height);
        session
            .status
            .setStringValue(&ns(&format!("Défilement… {total} px")));
        // Deux images sans nouveauté : bas de la page (quatre avant le premier pas
        // réussi : une fenêtre met parfois un instant à réagir au défilement).
        // Trois images perdues d'affilée : la page change trop. Ou assez haut.
        let still_limit = if total > height { 2 } else { 4 };
        let go_on =
            session.stalls < still_limit && session.lost < 3 && session.forced <= 3 && total < max;
        // Premier échec : on laisse la page se stabiliser, et on reprend l'image sans défiler.
        Some(match (go_on, session.lost) {
            (false, _) => Next::Stop,
            (true, 1) => Next::Again,
            (true, _) => Next::Scroll,
        })
    });
    match next {
        Some(Next::Scroll) => scroll_then_capture(speed),
        Some(Next::Again) => capture_again(speed),
        Some(Next::Stop) => stop(false),
        None => {}
    }
}

/// Suite d'une image.
enum Next {
    Scroll,
    /// Reprendre l'image sans défiler (la page se stabilise).
    Again,
    Stop,
}

fn capture_again(speed: Speed) {
    SESSION.with(|s| {
        if let Some(session) = s.borrow_mut().as_mut() {
            session.timer = Some(system::after(speed.pause() * 2.0, || {
                let target = SESSION.with(|s| s.borrow().as_ref().map(|s| (s.rect, s.main_height)));
                if let Some((rect, main_height)) = target {
                    capture::capture_rect(rect, main_height);
                }
            }));
        }
    });
}

fn scroll_then_capture(speed: Speed) {
    SESSION.with(|s| {
        let mut s = s.borrow_mut();
        let Some(session) = s.as_mut() else { return };
        let r = session.rect;
        let step = r.height * speed.step();
        // Centre de la zone, en coordonnées d'écran (origine en haut à gauche).
        let flipped = r.flipped(session.main_height);
        let center = match session.crop {
            Some((x, y, w, h)) => (
                flipped.x + (x as f64 + w as f64 / 2.0) / session.scale,
                flipped.y + (y as f64 + h as f64 / 2.0) / session.scale,
            ),
            None => (
                flipped.x + flipped.width / 2.0,
                flipped.y + flipped.height / 2.0,
            ),
        };
        if session.expected == 0 {
            session.expected = (step * session.scale).round() as usize;
        }
        let posted = accessibility::post_scroll(step, center, session.style);
        tracing::info!(points = step.round(), posted, style = ?session.style, "défilement");
        session.timer = Some(system::after(speed.pause(), || {
            let target = SESSION.with(|s| s.borrow().as_ref().map(|s| (s.rect, s.main_height)));
            if let Some((rect, main_height)) = target {
                capture::capture_rect(rect, main_height);
            }
        }));
    });
}

/// Fin : `cancel` jette tout ; sinon l'image assemblée part comme une capture.
pub fn stop(cancel: bool) {
    let Some(session) = SESSION.with(|s| s.borrow_mut().take()) else {
        return;
    };
    session.hud.orderOut(None);
    accessibility::move_pointer(session.pointer);
    let image = (!cancel)
        .then(|| {
            let (data, width, height) = session.stitcher?.finish();
            capture::from_rgba(&data, width, height, session.space.as_deref())
        })
        .flatten();
    match image {
        Some(image) => {
            let (width, height) = capture::pixel_size(&image);
            let points = NSSize::new(width as f64 / session.scale, height as f64 / session.scale);
            tracing::info!(hauteur = height, "capture défilante terminée");
            app::with(|a| a.scroll_done(image, points));
        }
        None => tracing::info!(cancel, "capture défilante abandonnée"),
    }
}

/// Petit panneau sous la zone (ou au-dessus s'il n'y a pas la place) : état,
/// Terminer, Annuler. Jamais dans la capture.
fn hud(
    mtm: MainThreadMarker,
    rect: Rect,
) -> (
    Retained<NSPanel>,
    Retained<NSTextField>,
    Retained<HudTarget>,
) {
    let target: Retained<HudTarget> = {
        let this = HudTarget::alloc(mtm).set_ivars(());
        // SAFETY: `init` de NSObject, appelé une seule fois.
        unsafe { msg_send![super(this), init] }
    };
    let status = NSTextField::labelWithString(&ns("Défilement…"), mtm);
    status.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        13.0, 0.0,
    )));
    let hint = NSTextField::labelWithString(&ns("⎋ ou clic : terminer"), mtm);
    hint.setTextColor(Some(&NSColor::secondaryLabelColor()));
    hint.setFont(Some(&NSFont::systemFontOfSize(11.0)));
    // SAFETY: la cible vit aussi longtemps que le panneau ; les actions existent.
    let (done, cancel) = unsafe {
        (
            NSButton::buttonWithTitle_target_action(
                &ns("Terminer"),
                Some(&target),
                Some(sel!(finish:)),
                mtm,
            ),
            NSButton::buttonWithTitle_target_action(
                &ns("Annuler"),
                Some(&target),
                Some(sel!(cancel:)),
                mtm,
            ),
        )
    };
    done.setBezelColor(Some(&toolbox_kit::accent::color()));
    let texts =
        NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*status as &NSView, &*hint]), mtm);
    texts.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    texts.setAlignment(objc2_app_kit::NSLayoutAttribute::Leading);
    texts.setSpacing(1.0);
    let row = NSStackView::stackViewWithViews(
        &NSArray::from_slice(&[&*texts as &NSView, &*cancel, &*done]),
        mtm,
    );
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setSpacing(10.0);
    row.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 10.0,
        left: 14.0,
        bottom: 10.0,
        right: 10.0,
    });
    let glass = NSGlassEffectView::new(mtm);
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    glass.setCornerRadius(14.0);
    glass.setContentView(Some(&row));
    let size = glass.fittingSize();

    // SAFETY: initialiseur désigné de NSWindow, hérité par NSPanel.
    let panel: Retained<NSPanel> = unsafe {
        msg_send![
            NSPanel::alloc(mtm),
            initWithContentRect: NSRect::new(NSPoint::ZERO, size),
            styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            backing: NSBackingStoreType::Buffered,
            defer: false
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
    panel.setSharingType(NSWindowSharingType::None);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel.setContentView(Some(&glass));
    // Sous la zone, centré ; au-dessus si l'écran s'arrête là.
    let screen = objc2_app_kit::NSScreen::screens(mtm)
        .iter()
        .map(|s| s.visibleFrame())
        .find(|f| {
            Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height)
                .contains((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0))
        });
    let x = rect.x + (rect.width - size.width) / 2.0;
    let below = rect.y - size.height - 12.0;
    let y = match screen {
        Some(f) if below < f.origin.y => {
            (rect.y + rect.height + 12.0).min(f.origin.y + f.size.height - size.height)
        }
        _ => below,
    };
    panel.setFrameOrigin(NSPoint::new(x, y));
    panel.orderFrontRegardless();
    (panel, status, target)
}
