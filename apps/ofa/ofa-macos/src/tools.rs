//! Ce que le système sait des outils : installés ? en marche ? où, et quelle icône ?

use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSRunningApplication, NSWorkspace};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSSize, NSString, NSURL};
use ofa_core::Tool;
use ofa_core::actions::{self, ACTIONS_KEY, Action, GROUP_KEY, RawAction, TITLE_KEY, URL_KEY};
use ofa_core::state::{self, Entry};
use toolbox_kit::{system, toolbox};

/// Chemin d'OFA lui-même (ex. `~/Applications/OFA.app`).
pub fn own_path() -> String {
    NSBundle::mainBundle().bundlePath().to_string()
}

/// L'app installée : `<SIGLE>.app` dans le dossier d'OFA (là où il installe les
/// outils), puis dans `/Applications`. macOS, lui, peut désigner une copie de
/// compilation (`target/release`), qui n'est pas l'app de l'utilisateur.
pub fn app_url(bundle_id: &str) -> Option<Retained<NSURL>> {
    let initials = bundle_id.rsplit('.').next()?.to_uppercase();
    let own_dir = ofa_core::build::install_dir(None, &own_path());
    let mut dirs = vec![own_dir.as_str()];
    if own_dir != "/Applications" {
        dirs.push("/Applications");
    }
    for dir in dirs {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&format!("{dir}/{initials}.app")));
        let matches = NSBundle::bundleWithURL(&url)
            .and_then(|b| b.bundleIdentifier())
            .is_some_and(|id| id.to_string() == bundle_id);
        if matches {
            return Some(url);
        }
    }
    NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))
        .filter(|url| {
            url.path()
                .is_some_and(|p| !ofa_core::build::is_build_copy(&p.to_string()))
        })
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
