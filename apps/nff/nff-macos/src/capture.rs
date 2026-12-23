//! Captures via ScreenCaptureKit : une zone de l'écran (en points, écrans
//! multiples compris) ou une fenêtre seule, avec ou sans ombre. Le résultat arrive
//! sur un fil d'arrière-plan et repart vers le fil principal.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use block2::RcBlock;
use nff_core::geometry::Rect;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSPasteboard, NSPasteboardTypePNG,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSData, NSDictionary, NSError, NSSize};
use objc2_screen_capture_kit::{
    SCCaptureResolutionType, SCContentFilter, SCScreenshotConfiguration, SCScreenshotManager,
    SCScreenshotOutput, SCShareableContent, SCStreamConfiguration,
};
use toolbox_kit::system;

use crate::windows::WindowInfo;

/// Une capture réussie.
pub struct Shot {
    pub image: CFRetained<CGImage>,
    /// Taille en points (l'image est en pixels : 2× sur Retina).
    pub points: NSSize,
    /// Temps écoulé depuis la demande.
    pub elapsed_ms: f64,
}

/// Ce que la capture rend au fil principal.
type Outcome = Result<(CFRetained<CGImage>, NSSize, f64), String>;

static PENDING: Mutex<Option<Outcome>> = Mutex::new(None);

/// Ce qui reçoit, sur le fil principal, le résultat d'une capture.
type DoneHandler = fn(Result<Shot, String>);

/// Appelé sur le fil principal avec le résultat de la dernière capture.
static DONE: Mutex<Option<DoneHandler>> = Mutex::new(None);

/// Où part le résultat d'une capture, depuis un fil d'arrière-plan.
type Deliver = Arc<dyn Fn(Outcome) + Send + Sync>;

/// La destination ordinaire : `DONE`, sur le fil principal.
fn to_done() -> Deliver {
    Arc::new(deliver)
}

fn deliver(outcome: Outcome) {
    if let Ok(mut slot) = PENDING.lock() {
        *slot = Some(outcome);
    }
    system::on_main_thread(|| {
        let outcome = PENDING.lock().ok().and_then(|mut s| s.take());
        let done = DONE.lock().ok().and_then(|d| *d);
        if let (Some(outcome), Some(done)) = (outcome, done) {
            done(outcome.map(|(image, points, elapsed_ms)| Shot {
                image,
                points,
                elapsed_ms,
            }));
        }
    });
}

/// Le gestionnaire commun aux deux captures : image ou erreur.
fn handler(
    start: Instant,
    points: NSSize,
    deliver: Deliver,
) -> RcBlock<dyn Fn(*mut CGImage, *mut NSError)> {
    RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        // SAFETY: ScreenCaptureKit passe une image valide (ou nul) qu'il garde
        // le temps de l'appel : on la retient.
        let image = std::ptr::NonNull::new(image).map(|ptr| unsafe { CFRetained::retain(ptr) });
        match image {
            Some(image) => deliver(Ok((image, points, elapsed))),
            None => {
                // SAFETY: erreur valide, ou nulle.
                let message = unsafe { error.as_ref() }
                    .map_or("capture impossible".to_owned(), |e| {
                        e.localizedDescription().to_string()
                    });
                deliver(Err(message));
            }
        }
    })
}

/// Comme `handler`, pour les captures de fenêtre. Avec l'ombre, l'image déborde de la
/// fenêtre : sa taille en points se déduit de l'échelle de l'écran.
fn window_handler(
    start: Instant,
    scale: f64,
    deliver: Deliver,
) -> RcBlock<dyn Fn(*mut SCScreenshotOutput, *mut NSError)> {
    RcBlock::new(
        move |output: *mut SCScreenshotOutput, error: *mut NSError| {
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            // SAFETY: résultat valide (ou nul) pendant l'appel ; l'image est retenue.
            let image = unsafe { output.as_ref().and_then(|o| o.sdrImage()) };
            match image {
                Some(image) => {
                    let (width, height) = pixel_size(&image);
                    let points = NSSize::new(width as f64 / scale, height as f64 / scale);
                    deliver(Ok((image.into(), points, elapsed)));
                }
                None => {
                    // SAFETY: erreur valide, ou nulle.
                    let message = unsafe { error.as_ref() }
                        .map_or("capture impossible".to_owned(), |e| {
                            e.localizedDescription().to_string()
                        });
                    deliver(Err(message));
                }
            }
        },
    )
}

/// Où envoyer les résultats (une fois, au lancement).
pub fn set_done(done: DoneHandler) {
    if let Ok(mut slot) = DONE.lock() {
        *slot = Some(done);
    }
}

/// Capture `rect` (points, coordonnées AppKit globales). `main_height` : hauteur
/// de l'écran principal, pour passer aux coordonnées de ScreenCaptureKit.
pub fn capture_rect(rect: Rect, main_height: f64) {
    rect_to(rect, main_height, to_done());
}

fn rect_to(rect: Rect, main_height: f64, deliver: Deliver) {
    let start = Instant::now();
    let flipped = rect.flipped(main_height);
    let cg = CGRect::new(
        CGPoint::new(flipped.x, flipped.y),
        CGSize::new(flipped.width, flipped.height),
    );
    let block = handler(start, NSSize::new(rect.width, rect.height), deliver);
    // SAFETY: rectangle en points de l'espace écran ; le bloc est copié.
    unsafe { SCScreenshotManager::captureImageInRect_completionHandler(cg, Some(&block)) };
}

/// Niveau de la fenêtre du Finder qui dessine les icônes du bureau
/// (`kCGDesktopIconWindowLevel`).
const DESKTOP_ICON_LEVEL: isize = -2_147_483_603;

/// Comme `capture_rect`, sans les icônes du bureau (réglage `hideDesktopIcons`) : la
/// fenêtre du Finder qui les dessine est exclue, le bureau lui-même ne change pas.
pub fn capture_rect_without_icons(rect: Rect, main_height: f64) {
    rect_without_icons_to(rect, main_height, to_done());
}

fn rect_without_icons_to(rect: Rect, main_height: f64, deliver: Deliver) {
    let start = Instant::now();
    let flipped = rect.flipped(main_height);
    let block = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: contenu valide (ou nul) pendant l'appel.
            let Some(content) = (unsafe { content.as_ref() }) else {
                // SAFETY: erreur valide, ou nulle.
                let message = unsafe { error.as_ref() }
                    .map_or("écrans indisponibles".to_owned(), |e| {
                        e.localizedDescription().to_string()
                    });
                deliver(Err(message));
                return;
            };
            let center = (
                flipped.x + flipped.width / 2.0,
                flipped.y + flipped.height / 2.0,
            );
            // SAFETY: simples accesseurs sur des objets ScreenCaptureKit valides.
            unsafe {
                let Some(display) = content.displays().iter().find(|d| {
                    let f = d.frame();
                    Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height).contains(center)
                }) else {
                    deliver(Err("écran introuvable".to_owned()));
                    return;
                };
                let icons: Vec<_> = content
                    .windows()
                    .iter()
                    .filter(|w| {
                        w.windowLayer() == DESKTOP_ICON_LEVEL
                            && w.owningApplication().is_some_and(|a| {
                                a.bundleIdentifier().to_string() == "com.apple.finder"
                            })
                    })
                    .collect();
                let filter = SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    &display,
                    &objc2_foundation::NSArray::from_retained_slice(&icons),
                );
                let scale = f64::from(filter.pointPixelScale());
                let origin = display.frame().origin;
                let config = SCStreamConfiguration::new();
                config.setSourceRect(CGRect::new(
                    CGPoint::new(flipped.x - origin.x, flipped.y - origin.y),
                    CGSize::new(flipped.width, flipped.height),
                ));
                config.setWidth((flipped.width * scale).round() as usize);
                config.setHeight((flipped.height * scale).round() as usize);
                config.setCaptureResolution(SCCaptureResolutionType::Best);
                config.setShowsCursor(false);
                let done = handler(start, NSSize::new(rect.width, rect.height), deliver.clone());
                SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                    &filter,
                    &config,
                    Some(&done),
                );
            }
        },
    );
    // SAFETY: le bloc est copié ; fenêtres à l'écran, bureau compris (pour l'exclure).
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            false, true, &block,
        )
    };
}

/// Image telle que l'utilisateur la veut : réduite à 1× et convertie en sRGB, selon
/// les réglages. `None` : rien à changer (l'image d'origine sert telle quelle).
pub fn prepared(
    image: &CGImage,
    points: NSSize,
    scale: nff_core::ExportScale,
    srgb: bool,
) -> Option<CFRetained<CGImage>> {
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext,
        CGImageAlphaInfo, CGInterpolationQuality, kCGColorSpaceSRGB,
    };
    let current = pixel_size(image);
    let wanted = scale.pixels(current, (points.width, points.height));
    let own = CGImage::color_space(Some(image));
    // SAFETY: constante fournie par Core Graphics.
    let srgb_name = unsafe { kCGColorSpaceSRGB };
    let is_srgb = own
        .as_deref()
        .and_then(|s| CGColorSpace::name(Some(s)))
        .is_some_and(|name| *name == *srgb_name);
    if wanted == current && (!srgb || is_srgb) {
        return None;
    }
    let space = match own {
        Some(own) if !srgb => own,
        _ => CGColorSpace::with_name(Some(srgb_name))?,
    };
    // SAFETY: tampon alloué par Core Graphics (pointeur nul, lignes calculées).
    let context = unsafe {
        CGBitmapContextCreate(
            std::ptr::null_mut(),
            wanted.0,
            wanted.1,
            8,
            0,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
    CGContext::draw_image(
        Some(&context),
        CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(wanted.0 as f64, wanted.1 as f64),
        ),
        Some(image),
    );
    CGBitmapContextCreateImage(Some(&context))
}

/// Pixels RGBA 8 bits de l'image, dans son propre espace de couleur.
pub fn rgba(image: &CGImage) -> Option<(Vec<u8>, usize, usize)> {
    use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo};
    let (width, height) = pixel_size(image);
    let space = CGImage::color_space(Some(image))
        .filter(|s| CGColorSpace::supports_output(s))
        .or_else(CGColorSpace::new_device_rgb)?;
    let mut data = vec![0u8; width * height * 4];
    // SAFETY: tampon de `width × height × 4` octets, vivant pendant le dessin.
    let context = unsafe {
        CGBitmapContextCreate(
            data.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    CGContext::draw_image(
        Some(&context),
        CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(width as f64, height as f64),
        ),
        Some(image),
    );
    drop(context);
    Some((data, width, height))
}

/// L'inverse : une image à partir de pixels RGBA 8 bits (`space` : celui d'origine).
pub fn from_rgba(
    data: &[u8],
    width: usize,
    height: usize,
    space: Option<&objc2_core_graphics::CGColorSpace>,
) -> Option<CFRetained<CGImage>> {
    use objc2_core_graphics::{
        CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGImageAlphaInfo,
    };
    if data.len() != width * height * 4 || width == 0 || height == 0 {
        return None;
    }
    let fallback = CGColorSpace::new_device_rgb()?;
    let mut copy = data.to_vec();
    // SAFETY: tampon de `width × height × 4` octets, vivant jusqu'à la copie de l'image.
    let context = unsafe {
        CGBitmapContextCreate(
            copy.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(space.unwrap_or(&fallback)),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    let image = CGBitmapContextCreateImage(Some(&context));
    drop(context);
    drop(copy);
    image
}

/// Relit une image enregistrée par NFF (historique, projet).
pub fn load(path: &std::path::Path) -> Option<CFRetained<CGImage>> {
    let rep = objc2_app_kit::NSImageRep::imageRepWithContentsOfFile(
        &objc2_foundation::NSString::from_str(&path.to_string_lossy()),
    )?
    .downcast::<NSBitmapImageRep>()
    .ok()?;
    rep.CGImage().map(|cg| CFRetained::from(&*cg))
}

/// Capture la fenêtre `window_id` seule (même à moitié cachée), avec ou sans ombre.
pub fn capture_window(window_id: u32, shadow: bool) {
    window_to(window_id, shadow, true, to_done());
}

/// `children` : avec ce qui dépend de la fenêtre (son menu ouvert).
fn window_to(window_id: u32, shadow: bool, children: bool, deliver: Deliver) {
    let start = Instant::now();
    let block = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| {
            // SAFETY: contenu valide (ou nul) pendant l'appel.
            let Some(content) = (unsafe { content.as_ref() }) else {
                // SAFETY: erreur valide, ou nulle.
                let message = unsafe { error.as_ref() }
                    .map_or("fenêtres indisponibles".to_owned(), |e| {
                        e.localizedDescription().to_string()
                    });
                deliver(Err(message));
                return;
            };
            // SAFETY: simples accesseurs sur des objets ScreenCaptureKit valides.
            unsafe {
                let Some(window) = content.windows().iter().find(|w| w.windowID() == window_id)
                else {
                    deliver(Err("fenêtre introuvable".to_owned()));
                    return;
                };
                let filter = SCContentFilter::initWithDesktopIndependentWindow(
                    SCContentFilter::alloc(),
                    &window,
                );
                let scale = f64::from(filter.pointPixelScale()).max(1.0);
                // Aucune taille imposée : macOS rend la fenêtre, ombre comprise, à la
                // résolution de l'écran. Avec une taille imposée (celle de la fenêtre),
                // il réduisait le tout pour y loger l'ombre, et l'image était floue.
                let config = SCScreenshotConfiguration::new();
                config.setShowsCursor(false);
                config.setIgnoreShadows(!shadow);
                config.setIncludeChildWindows(children);
                let done = window_handler(start, scale, deliver.clone());
                SCScreenshotManager::captureScreenshotWithFilter_configuration_completionHandler(
                    &filter,
                    &config,
                    Some(&done),
                );
            }
        },
    );
    // SAFETY: le bloc est copié ; fenêtres à l'écran seulement, sans le bureau.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
            true, true, &block,
        )
    };
}

// --- Écran figé -----------------------------------------------------------------------

/// Tous les écrans tels qu'ils étaient au raccourci, menus ouverts compris.
pub struct Frozen {
    /// Cadre de chaque écran (points AppKit) et son image.
    pub screens: Vec<(Rect, CFRetained<CGImage>)>,
    /// Les menus ouverts, et la fenêtre de devant tant qu'elle était active (sélection
    /// en couleur, boutons allumés), pris seuls : numéro, sans ombre puis avec.
    windows: Vec<(u32, [Shot; 2])>,
}

impl Frozen {
    /// La zone `rect`, découpée dans l'image de son écran.
    pub fn cut(&self, rect: Rect) -> Option<Shot> {
        let center = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
        let (screen, image) = self.screens.iter().find(|(s, _)| s.contains(center))?;
        let size = pixel_size(image);
        let (x, y, width, height) = rect.in_image_of(screen, size)?;
        let part = CGImage::with_image_in_rect(
            Some(image),
            CGRect::new(
                CGPoint::new(x as f64, y as f64),
                CGSize::new(width as f64, height as f64),
            ),
        )?;
        let scale = size.0 as f64 / screen.width;
        Some(Shot {
            image: part,
            points: NSSize::new(width as f64 / scale, height as f64 / scale),
            elapsed_ms: 0.0,
        })
    }

    /// La fenêtre ou le menu `id`, si on l'a pris seul au raccourci.
    pub fn window(self, id: u32, shadow: bool) -> Option<Shot> {
        let (_, [plain, shadowed]) = self.windows.into_iter().find(|(w, _)| *w == id)?;
        Some(if shadow { shadowed } else { plain })
    }

    /// Le cadre visible d'un menu : celui que donne macOS (`rect`) comprend une large
    /// marge transparente, où est son ombre. Pris seul, un menu en verre perd ce qu'il
    /// laisse voir et devient gris : on garde ses pixels à l'écran, et sa forme arrondie.
    pub fn trim(&mut self, id: u32, rect: Rect) -> Rect {
        let Some(index) = self.windows.iter().position(|(w, _)| *w == id) else {
            return rect;
        };
        let alone = &self.windows[index].1[0];
        let Some((shape, width, height)) = rgba(&alone.image) else {
            return rect;
        };
        let Some((x, y, w, h)) = nff_core::geometry::opaque_bounds(&shape, width, height) else {
            return rect;
        };
        let scale = width as f64 / alone.points.width.max(1.0);
        let at = |pixels: usize| pixels as f64 / scale;
        let visible = Rect::new(
            rect.x + at(x),
            rect.y + rect.height - at(y) - at(h),
            at(w),
            at(h),
        );
        let on_screen = || {
            let cut = self.cut(visible)?;
            let (mut data, cut_width, cut_height) = rgba(&cut.image)?;
            if (cut_width, cut_height) == (w, h) {
                nff_core::geometry::keep_shape(&mut data, w, &shape, width, (x, y));
            }
            let space = CGImage::color_space(Some(&cut.image));
            let image = from_rgba(&data, cut_width, cut_height, space.as_deref())?;
            Some(Shot { image, ..cut })
        };
        match (on_screen(), on_screen()) {
            (Some(plain), Some(shadowed)) => self.windows[index].1 = [plain, shadowed],
            // Hors de l'écran figé : il sera pris au clic.
            _ => {
                self.windows.remove(index);
            }
        }
        visible
    }
}

/// Les captures d'un écran figé, à mesure qu'elles arrivent.
type Round = Arc<Mutex<Vec<Option<Outcome>>>>;

/// L'écran figé prêt, en attente du fil principal : cadres, fenêtres seules, images.
type Ready = (Vec<Rect>, Vec<u32>, Vec<Outcome>);

static FROZEN: Mutex<Option<Ready>> = Mutex::new(None);
/// Reçoit l'écran figé, sur le fil principal.
type FrozenHandler = fn(Result<Frozen, String>);

static FROZEN_DONE: Mutex<Option<FrozenHandler>> = Mutex::new(None);

/// Photographie tous les écrans d'un coup, et chaque fenêtre de `alone` seule ; `done` est
/// appelé sur le fil principal quand tout est là.
pub fn freeze(
    screens: Vec<Rect>,
    alone: Vec<WindowInfo>,
    main_height: f64,
    hide_icons: bool,
    done: FrozenHandler,
) {
    if let Ok(mut slot) = FROZEN_DONE.lock() {
        *slot = Some(done);
    }
    let count = screens.len() + 2 * alone.len();
    let round: Round = Arc::new(Mutex::new((0..count).map(|_| None).collect()));
    let asked = Arc::new((
        screens.clone(),
        alone.iter().map(|w| w.id).collect::<Vec<_>>(),
    ));
    let slot = |index: usize| -> Deliver {
        let (round, asked) = (round.clone(), asked.clone());
        Arc::new(move |outcome| {
            let Ok(mut shots) = round.lock() else { return };
            shots[index] = Some(outcome);
            if shots.iter().any(Option::is_none) {
                return;
            }
            let shots = shots.drain(..).flatten().collect();
            if let Ok(mut ready) = FROZEN.lock() {
                *ready = Some((asked.0.clone(), asked.1.clone(), shots));
            }
            system::on_main_thread(frozen_ready);
        })
    };
    for (index, screen) in screens.iter().enumerate() {
        if hide_icons {
            rect_without_icons_to(*screen, main_height, slot(index));
        } else {
            rect_to(*screen, main_height, slot(index));
        }
    }
    for (index, window) in alone.iter().enumerate() {
        let first = screens.len() + 2 * index;
        window_to(window.id, false, !window.menu, slot(first));
        window_to(window.id, true, !window.menu, slot(first + 1));
    }
}

fn frozen_ready() {
    let ready = FROZEN.lock().ok().and_then(|mut r| r.take());
    let done = FROZEN_DONE.lock().ok().and_then(|d| *d);
    let (Some((places, alone, mut shots)), Some(done)) = (ready, done) else {
        return;
    };
    let mut taken = shots.split_off(places.len()).into_iter();
    let shot = |(image, points, elapsed_ms)| Shot {
        image,
        points,
        elapsed_ms,
    };
    // Ces fenêtres seules sont un plus : celle qui manque sera prise au clic.
    let windows = alone
        .into_iter()
        .filter_map(|id| {
            let (plain, shadowed) = (taken.next()?, taken.next()?);
            Some((id, [shot(plain.ok()?), shot(shadowed.ok()?)]))
        })
        .collect();
    let screens: Result<Vec<_>, String> = places
        .into_iter()
        .zip(shots)
        .map(|(place, outcome)| outcome.map(|(image, _, _)| (place, image)))
        .collect();
    done(screens.map(|screens| Frozen { screens, windows }));
}

/// PNG de l'image (pixels réels : 2× sur Retina). La taille en points y est inscrite
/// (144 ppp en 2×), comme le fait macOS : sans elle, Aperçu, Mail ou Pages affichent
/// une capture Retina deux fois trop grande, donc floue.
pub fn png(image: &CGImage, points: NSSize) -> Option<Retained<NSData>> {
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), image);
    if points.width > 0.0 && points.height > 0.0 {
        rep.setSize(points);
    }
    // SAFETY: dictionnaire de propriétés vide, type PNG.
    unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
}

/// Met l'image dans le presse-papiers, en PNG comme les captures de macOS (une NSImage
/// y serait écrite en TIFF, bien plus lourd). Faux si elle est illisible : le contenu
/// d'avant reste alors en place.
pub fn copy(image: &CGImage, points: NSSize, pasteboard: &NSPasteboard) -> bool {
    let Some(png) = png(image, points) else {
        return false;
    };
    pasteboard.clearContents();
    // SAFETY: constante d'AppKit, toujours définie.
    pasteboard.setData_forType(Some(&png), unsafe { NSPasteboardTypePNG })
}

/// Image AppKit à la taille en points (vignette).
pub fn ns_image(shot: &Shot) -> Retained<NSImage> {
    NSImage::initWithCGImage_size(NSImage::alloc(), &shot.image, shot.points)
}

/// Taille en pixels de l'image.
pub fn pixel_size(image: &CGImage) -> (usize, usize) {
    (CGImage::width(Some(image)), CGImage::height(Some(image)))
}

/// Permission « Enregistrement de l'écran » déjà accordée ?
pub fn has_permission() -> bool {
    objc2_core_graphics::CGPreflightScreenCaptureAccess()
}

/// Demande la permission (macOS ouvre sa propre invite, une seule fois).
pub fn request_permission() -> bool {
    objc2_core_graphics::CGRequestScreenCaptureAccess()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sur un presse-papiers à part, jamais celui de l'utilisateur.
    #[test]
    fn a_capture_is_copied_as_png_first() {
        let points = NSSize::new(1720.0, 720.0);
        let space = objc2_core_graphics::CGColorSpace::new_device_rgb();
        // SAFETY: CoreGraphics alloue lui-même la mémoire (pointeur nul, pas de 0).
        let context = unsafe {
            objc2_core_graphics::CGBitmapContextCreate(
                std::ptr::null_mut(),
                3440,
                1440,
                8,
                0,
                space.as_deref(),
                objc2_core_graphics::CGImageAlphaInfo::PremultipliedLast.0,
            )
        };
        let image = objc2_core_graphics::CGBitmapContextCreateImage(context.as_deref()).unwrap();
        let pasteboard = NSPasteboard::pasteboardWithUniqueName();
        let start = std::time::Instant::now();
        assert!(copy(&image, points, &pasteboard));
        println!("copie : {:?}", start.elapsed());
        let types: Vec<String> = pasteboard
            .types()
            .unwrap()
            .iter()
            .map(|t| t.to_string())
            .collect();
        println!("{types:?}");
        assert_eq!(types[0], "public.png");
        // SAFETY: constante d'AppKit, toujours définie.
        let data = pasteboard
            .dataForType(unsafe { NSPasteboardTypePNG })
            .unwrap();
        let rep = NSBitmapImageRep::imageRepWithData(&data).unwrap();
        // Pixels d'origine, et taille en points : 2× reste 2× une fois collé.
        assert_eq!((rep.pixelsWide(), rep.pixelsHigh()), (3440, 1440));
        assert!((rep.size().width - points.width).abs() < 1.0);
        pasteboard.clearContents();
    }
}
