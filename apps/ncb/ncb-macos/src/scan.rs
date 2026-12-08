//! Lecture de la barre des menus : icônes par l'API d'accessibilité, fenêtres
//! de la barre par CGWindowList, écrans et encoche par NSScreen.
//!
//! La lecture d'accessibilité interroge chaque app ouverte : une app qui ne
//! répond pas pourrait bloquer. Elle tourne donc sur un fil à part, avec un
//! délai de réponse court, et rend son résultat au thread principal.

use std::ptr::NonNull;
use std::sync::Mutex;

use ncb_core::{RawItem, Rect, Screen, StatusWindow};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSScreen, NSWorkspace};
use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFRetained, CFString, CFType, CGPoint, CGSize};
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};

/// Délai de réponse accordé à chaque app, en secondes.
const AX_TIMEOUT: f32 = 0.25;
/// Niveau des fenêtres de la barre des menus (`kCGStatusWindowLevel`).
const STATUS_WINDOW_LEVEL: f64 = 25.0;
/// Processus de macOS 26 qui dessine la barre et ses icônes système.
const MENU_BAR_AGENT: &str = "com.apple.MenuBarAgent";
/// Identifiant du chevron de macOS, suivi de [`EXPANDED`] quand il est déplié.
const OVERFLOW_INDICATOR: &str = "menu-bar-overflow-indicator";
const EXPANDED: &str = "-expanded";

/// Une app ouverte, vue depuis le thread principal.
#[derive(Debug, Clone)]
pub struct AppRef {
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub name: String,
}

/// Toutes les apps ouvertes, y compris sans fenêtre (la plupart des icônes de
/// la barre viennent d'apps « accessoires » ou d'agents).
pub fn running_apps() -> Vec<AppRef> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.processIdentifier() > 0)
        .map(|app| AppRef {
            pid: app.processIdentifier(),
            bundle_id: app.bundleIdentifier().map(|b| b.to_string()),
            name: app
                .localizedName()
                .map(|n| n.to_string())
                .unwrap_or_default(),
        })
        .collect()
}

/// Résultat d'une lecture en cours, déposé par le fil de lecture.
static RESULT: Mutex<Option<Vec<RawItem>>> = Mutex::new(None);

/// Lance la lecture d'accessibilité sur un fil à part ; `done` est appelé sur
/// le thread principal, qui récupère les icônes avec [`take_result`].
pub fn start(apps: Vec<AppRef>, done: fn()) {
    std::thread::Builder::new()
        .name("ncb-inventaire".to_owned())
        .spawn(move || {
            let items = read_items(&apps);
            if let Ok(mut slot) = RESULT.lock() {
                *slot = Some(items);
            }
            toolbox_kit::system::on_main_thread(done);
        })
        .expect("fil de lecture de la barre des menus");
}

/// Les icônes lues par le dernier fil terminé.
pub fn take_result() -> Option<Vec<RawItem>> {
    RESULT.lock().ok()?.take()
}

/// Lit un attribut d'un élément d'accessibilité.
fn attribute(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: `value` est un pointeur valide vers une variable locale ; en cas de
    // succès, AXUIElementCopyAttributeValue y dépose une référence +1 (règle « Copy »)
    // que `from_raw` prend en charge.
    unsafe {
        let error =
            element.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut value));
        if error != AXError::Success {
            return None;
        }
        NonNull::new(value.cast_mut()).map(|v| CFRetained::from_raw(v))
    }
}

fn string_attribute(element: &AXUIElement, name: &str) -> Option<String> {
    attribute(element, name)?
        .downcast::<CFString>()
        .ok()
        .map(|s| s.to_string())
}

/// Lit un attribut `AXValue` (point ou taille) dans `T`.
fn value_attribute<T: Default>(element: &AXUIElement, name: &str, kind: AXValueType) -> Option<T> {
    let value = attribute(element, name)?.downcast::<AXValue>().ok()?;
    let mut out = T::default();
    // SAFETY: `kind` correspond au type Rust `T` (CGPoint ou CGSize), et `out` est
    // une variable locale de ce type, assez grande pour recevoir la valeur.
    let ok = unsafe { value.value(kind, NonNull::from(&mut out).cast()) };
    ok.then_some(out)
}

/// Les icônes de la barre des menus publiées par une app.
fn items_of(app: &AppRef) -> Vec<RawItem> {
    // SAFETY: crée un élément d'accessibilité pour un pid, sans autre précondition.
    let element = unsafe { AXUIElement::new_application(app.pid) };
    // SAFETY: réglage du délai de réponse de cet élément, sans précondition.
    unsafe { element.set_messaging_timeout(AX_TIMEOUT) };
    let Some(bar) =
        attribute(&element, "AXExtrasMenuBar").and_then(|b| b.downcast::<AXUIElement>().ok())
    else {
        return Vec::new();
    };
    children_of(&bar)
        .into_iter()
        .filter_map(|child| {
            let position: CGPoint = value_attribute(&child, "AXPosition", AXValueType::CGPoint)?;
            let size: CGSize = value_attribute(&child, "AXSize", AXValueType::CGSize)?;
            // macOS 26 : les icônes système (MenuBarAgent) sont des groupes
            // anonymes ; leur nom et leur identifiant sont sur l'élément qu'ils
            // contiennent. Le cadre reste celui du groupe.
            let named = if string_attribute(&child, "AXRole").as_deref() == Some("AXGroup") {
                children_of(&child).into_iter().next().unwrap_or(child)
            } else {
                child
            };
            Some(RawItem {
                pid: app.pid,
                bundle_id: app.bundle_id.clone(),
                app_name: app.name.clone(),
                identifier: string_attribute(&named, "AXIdentifier").map(|id| {
                    // Le chevron de macOS change d'identifiant selon qu'il est
                    // déplié ou non : une seule identité pour les deux états.
                    match id.strip_suffix(EXPANDED) {
                        Some(base) if base == OVERFLOW_INDICATOR => base.to_owned(),
                        _ => id,
                    }
                }),
                description: string_attribute(&named, "AXDescription"),
                title: string_attribute(&named, "AXTitle"),
                frame: Rect::new(position.x, position.y, size.width, size.height),
                overflow: false,
            })
        })
        .collect()
}

/// Les enfants d'un élément d'accessibilité.
fn children_of(element: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    let Some(children) =
        attribute(element, "AXChildren").and_then(|c| c.downcast::<CFArray>().ok())
    else {
        return Vec::new();
    };
    // SAFETY: les enfants d'un élément d'accessibilité sont des AXUIElement.
    let children: &CFArray<AXUIElement> = unsafe { children.cast_unchecked() };
    children.iter().collect()
}

fn read_all(apps: &[AppRef]) -> Vec<RawItem> {
    let own = std::process::id() as i32;
    apps.iter()
        .filter(|app| app.pid != own)
        .flat_map(items_of)
        .collect()
}

/// Le chevron de macOS (« Masquer les éléments de la barre des menus »), avec
/// son état : vrai s'il est déplié.
fn overflow_indicator(apps: &[AppRef]) -> Option<(CFRetained<AXUIElement>, bool)> {
    let agent = apps
        .iter()
        .find(|app| app.bundle_id.as_deref() == Some(MENU_BAR_AGENT))?;
    // SAFETY: crée un élément d'accessibilité pour un pid, sans autre précondition.
    let element = unsafe { AXUIElement::new_application(agent.pid) };
    // SAFETY: réglage du délai de réponse de cet élément, sans précondition.
    unsafe { element.set_messaging_timeout(AX_TIMEOUT) };
    let bar = attribute(&element, "AXExtrasMenuBar")?
        .downcast::<AXUIElement>()
        .ok()?;
    children_of(&bar).into_iter().find_map(|child| {
        let id = string_attribute(&child, "AXIdentifier")?;
        id.starts_with(OVERFLOW_INDICATOR)
            .then(|| (child, id.ends_with(EXPANDED)))
    })
}

fn press(element: &AXUIElement) -> bool {
    // SAFETY: action standard sur un élément valide, sans précondition.
    unsafe { element.perform_action(&CFString::from_str("AXPress")) == AXError::Success }
}

/// Lit toutes les icônes, y compris celles que macOS a rangées derrière son
/// chevron : elles n'existent alors plus pour l'accessibilité. Le chevron est
/// déplié le temps de la lecture, puis replié.
fn read_items(apps: &[AppRef]) -> Vec<RawItem> {
    let first = read_all(apps);
    let Some((indicator, false)) = overflow_indicator(apps) else {
        return first;
    };
    if !press(&indicator) {
        return first;
    }
    // Le dépliage est presque immédiat ; on attend au plus une demi-seconde.
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if matches!(overflow_indicator(apps), Some((_, true))) {
            break;
        }
    }
    let mut expanded = read_all(apps);
    if let Some((indicator, true)) = overflow_indicator(apps) {
        press(&indicator);
    }
    tracing::debug!("chevron de macOS déplié le temps de la lecture");
    // macOS range les icônes les plus à gauche : pour chaque app, celles qui
    // dépassent du compte de la première lecture sont les plus à gauche.
    expanded.sort_by(|a, b| a.frame.x.total_cmp(&b.frame.x));
    let mut extra: std::collections::HashMap<i32, usize> = std::collections::HashMap::new();
    for item in &expanded {
        *extra.entry(item.pid).or_default() += 1;
    }
    for item in &first {
        if let Some(count) = extra.get_mut(&item.pid) {
            *count = count.saturating_sub(1);
        }
    }
    for item in &mut expanded {
        if let Some(count) = extra.get_mut(&item.pid).filter(|c| **c > 0) {
            item.overflow = true;
            *count -= 1;
        }
    }
    expanded
}

fn number(dict: &NSDictionary<NSString, AnyObject>, key: &str) -> Option<f64> {
    dict.objectForKey(&NSString::from_str(key))?
        .downcast::<NSNumber>()
        .ok()
        .map(|n| n.doubleValue())
}

/// Les fenêtres de la barre des menus, à l'écran ou non.
pub fn status_windows() -> Vec<StatusWindow> {
    let Some(list) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionAll, 0) else {
        return Vec::new();
    };
    // SAFETY: un CFArray de CFDictionary est « toll-free bridged » avec NSArray de
    // NSDictionary ; `list` reste vivant pendant toute la lecture.
    let array: &NSArray<NSDictionary<NSString, AnyObject>> =
        unsafe { &*(std::ptr::from_ref(&*list).cast()) };
    array
        .iter()
        .filter_map(|window: Retained<NSDictionary<NSString, AnyObject>>| {
            if number(&window, "kCGWindowLayer")? != STATUS_WINDOW_LEVEL {
                return None;
            }
            let bounds = window
                .objectForKey(&NSString::from_str("kCGWindowBounds"))?
                .downcast::<NSDictionary>()
                .ok()?;
            // SAFETY: le dictionnaire des bornes contient des NSString → NSNumber.
            let bounds: &NSDictionary<NSString, AnyObject> =
                unsafe { &*(std::ptr::from_ref(&*bounds).cast()) };
            Some(StatusWindow {
                id: number(&window, "kCGWindowNumber")? as u32,
                frame: Rect::new(
                    number(bounds, "X")?,
                    number(bounds, "Y")?,
                    number(bounds, "Width")?,
                    number(bounds, "Height")?,
                ),
            })
        })
        .collect()
}

/// Les écrans, en coordonnées globales origine en haut à gauche, avec l'étendue
/// de leur encoche.
pub fn screens(mtm: MainThreadMarker) -> Vec<Screen> {
    let screens = NSScreen::screens(mtm);
    let Some(main_height) = screens.iter().next().map(|s| s.frame().size.height) else {
        return Vec::new();
    };
    screens
        .iter()
        .map(|screen| {
            let frame = screen.frame();
            let top = main_height - (frame.origin.y + frame.size.height);
            let left = screen.auxiliaryTopLeftArea();
            let right = screen.auxiliaryTopRightArea();
            // Avec encoche, les deux zones de part et d'autre ne sont pas vides ;
            // elles sont exprimées dans les coordonnées de l'écran.
            let notch = (left.size.width > 0.0 && right.size.width > 0.0).then_some((
                frame.origin.x + left.origin.x + left.size.width,
                frame.origin.x + right.origin.x,
            ));
            Screen {
                frame: Rect::new(frame.origin.x, top, frame.size.width, frame.size.height),
                notch,
            }
        })
        .collect()
}
