//! Ce que le système sait des outils : installés ? en marche ? où, et quelle icône ?

use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSFileManager, NSSize, NSString, NSURL};
use std::path::Path;

use ofa_core::Tool;
use ofa_core::actions::{self, ACTIONS_KEY, Action, GROUP_KEY, RawAction, TITLE_KEY, URL_KEY};
use ofa_core::build;
use ofa_core::state::{self, Entry};
use toolbox_kit::{system, toolbox};

/// Chemin d'OFA lui-même (ex. `~/Applications/OFA.app`).
pub fn own_path() -> String {
    NSBundle::mainBundle().bundlePath().to_string()
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// Dossier d'installation choisi pour toutes les apps, s'il y en a un.
pub fn chosen_dir() -> Option<String> {
    build::clean_dir(&toolbox::shared_string(build::INSTALL_DIR_KEY)?, &home())
}

/// Choisit le dossier d'installation (`None` : à côté d'OFA).
pub fn set_chosen_dir(path: Option<&str>) {
    toolbox::set_shared_string(build::INSTALL_DIR_KEY, path);
}

/// Où iront les nouveaux outils.
pub fn new_tools_dir() -> String {
    build::install_dir(None, chosen_dir().as_deref(), &replaceable_own_path())
}

/// Chemin d'OFA s'il est dans un dossier où l'on peut installer ; vide sinon (ouvert
/// depuis son DMG, par exemple) : les outils vont alors dans `/Applications`.
fn replaceable_own_path() -> String {
    let own = own_path();
    if build::parent(&own).is_some_and(|dir| is_writable(&dir)) {
        own
    } else {
        String::new()
    }
}

/// Où installer ou mettre à jour cet outil. Une copie qu'on n'a pas le droit de
/// remplacer (posée par un administrateur) laisse la place au dossier choisi.
pub fn install_dir(tool: &Tool) -> String {
    let installed = app_path(tool.bundle_id)
        .filter(|path| build::parent(path).is_some_and(|dir| is_writable(&dir)));
    build::install_dir(
        installed.as_deref(),
        chosen_dir().as_deref(),
        &replaceable_own_path(),
    )
}

/// Peut-on écrire dans ce dossier ? S'il n'existe pas encore : son premier parent.
pub fn is_writable(dir: &str) -> bool {
    let Some(existing) = Path::new(dir).ancestors().find(|p| p.exists()) else {
        return false;
    };
    existing.is_dir()
        && NSFileManager::defaultManager()
            .isWritableFileAtPath(&NSString::from_str(&existing.to_string_lossy()))
}

/// Le chemin tel qu'on le montre (« ~/Applications »).
pub fn short_path(path: &str) -> String {
    build::short_path(path, &home())
}

/// L'app installée, cherchée dans les dossiers de `build::candidates`, puis partout
/// où macOS en connaît une copie (app déplacée à la main). Jamais une copie de
/// compilation. OFA lui-même : la copie qui tourne.
pub fn app_url(bundle_id: &str) -> Option<Retained<NSURL>> {
    let initials = bundle_id.rsplit('.').next()?.to_uppercase();
    let id = NSString::from_str(bundle_id);
    let path_of = |url: &NSURL| url.path().map(|p| p.to_string());
    let file_url = |path: &str| NSURL::fileURLWithPath(&NSString::from_str(path));
    let own = own_path();
    if bundle_id == ofa_core::BUNDLE_ID && !build::is_stray_copy(&own) {
        return Some(file_url(&own));
    }
    let running: Vec<String> = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id)
        .iter()
        .filter_map(|app| path_of(&*app.bundleURL()?))
        .collect();
    build::candidates(&initials, chosen_dir().as_deref(), &running, &own, &home())
        .iter()
        .map(|path| file_url(path))
        .find(|url| {
            NSBundle::bundleWithURL(url)
                .and_then(|b| b.bundleIdentifier())
                .is_some_and(|found| found.to_string() == bundle_id)
        })
        .or_else(|| {
            NSWorkspace::sharedWorkspace()
                .URLsForApplicationsWithBundleIdentifier(&id)
                .iter()
                .find(|url| path_of(url).is_some_and(|p| !build::is_stray_copy(&p)))
        })
}

/// Chemin de l'app installée.
pub fn app_path(bundle_id: &str) -> Option<String> {
    app_url(bundle_id)?.path().map(|p| p.to_string())
}

/// Ferme les autres copies d'OFA (ex. celle de `target/release`), pas celle-ci.
pub fn quit_other_copies() {
    let own = std::process::id() as i32;
    let id = NSString::from_str(ofa_core::BUNDLE_ID);
    for app in NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).iter() {
        if app.processIdentifier() != own {
            app.terminate();
        }
    }
}

fn is_running(bundle_id: &str) -> bool {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle_id))
        .iter()
        .any(|app| !app.isTerminated())
}

/// L'app de cet identifiant de bundle est-elle installée ?
pub fn is_installed(bundle_id: &str) -> bool {
    app_url(bundle_id).is_some()
}

/// État de tout le catalogue, maintenant.
pub fn snapshot() -> Vec<Entry> {
    state::snapshot(|id| app_url(id).is_some(), is_running)
}

/// Icône de l'app installée, à la taille d'un élément de menu.
pub fn icon(bundle_id: &str) -> Option<Retained<NSImage>> {
    let path = app_url(bundle_id)?.path()?;
    let image = NSWorkspace::sharedWorkspace().iconForFile(&path);
    image.setSize(NSSize::new(18.0, 18.0));
    Some(image)
}

/// Actions rapides déclarées par l'outil installé (`ToolboxActions`), validées.
pub fn actions(tool: &Tool) -> Vec<Action> {
    let Some(bundle) = app_url(tool.bundle_id).and_then(|url| NSBundle::bundleWithURL(&url)) else {
        return Vec::new();
    };
    let Some(list) = bundle
        .objectForInfoDictionaryKey(&NSString::from_str(ACTIONS_KEY))
        .and_then(|value| value.downcast::<NSArray>().ok())
    else {
        return Vec::new();
    };
    let text = |entry: &NSDictionary, key: &str| -> Option<String> {
        entry
            .objectForKey(&NSString::from_str(key))?
            .downcast::<NSString>()
            .ok()
            .map(|s| s.to_string())
    };
    let raw: Vec<RawAction> = list
        .iter()
        .filter_map(|item| item.downcast::<NSDictionary>().ok())
        .filter_map(|entry| {
            Some(RawAction {
                title: text(&entry, TITLE_KEY)?,
                url: text(&entry, URL_KEY)?,
                group: text(&entry, GROUP_KEY),
            })
        })
        .collect();
    actions::validate(tool, &raw)
}

/// Lance l'outil installé.
pub fn launch(tool: &Tool) -> bool {
    app_url(tool.bundle_id)
        .and_then(|url| url.path())
        .is_some_and(|path| system::open_path(&path.to_string()))
}

/// Demande à l'outil de quitter (comme ⌘Q : il range ses affaires avant).
pub fn quit(tool: &Tool) -> bool {
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str(tool.bundle_id),
    );
    let mut asked = false;
    for app in running.iter() {
        asked |= app.terminate();
    }
    asked
}

/// Icône séparée dans la barre des menus (vrai par défaut), choix partagé.
pub fn icon_visible(tool: &Tool) -> bool {
    toolbox::icon_visible(tool.bundle_id).unwrap_or(true)
}

/// État court publié par l'outil (ex. « dans 12 min »), s'il tourne.
pub fn status(entry: &Entry) -> Option<String> {
    (entry.state == state::ToolState::Running)
        .then(|| toolbox::status(entry.tool.bundle_id))
        .flatten()
}
