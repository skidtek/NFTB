//! Boîtes de dialogue standard : confirmation, choix d'une app.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSApplicationActivationPolicy,
    NSModalResponseOK, NSOpenPanel, NSWorkspace,
};
use objc2_foundation::{NSBundle, NSString, NSURL};

/// Une app installée, désignée par son identifiant de bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub bundle_id: String,
    pub name: String,
}

/// Demande confirmation. `destructive` colore le bouton d'action en rouge.
/// Vrai si l'utilisateur confirme.
pub fn confirm(
    mtm: MainThreadMarker,
    title: &str,
    message: &str,
    action: &str,
    destructive: bool,
) -> bool {
    NSApplication::sharedApplication(mtm).activate();
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Warning);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    let confirm = alert.addButtonWithTitle(&NSString::from_str(action));
    confirm.setHasDestructiveAction(destructive);
    alert.addButtonWithTitle(&NSString::from_str("Annuler"));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Les apps ouvertes qui ont une fenêtre (Dock), triées par nom.
pub fn running_apps() -> Vec<AppInfo> {
    let mut apps: Vec<AppInfo> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|app| {
            Some(AppInfo {
                bundle_id: app.bundleIdentifier()?.to_string(),
                name: app.localizedName()?.to_string(),
            })
        })
        .collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps.dedup_by(|a, b| a.bundle_id == b.bundle_id);
    apps
}

/// Nom affiché d'une app installée, d'après son identifiant de bundle.
pub fn app_name(bundle_id: &str) -> Option<String> {
    let url = NSWorkspace::sharedWorkspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
    bundle_info(&url).map(|info| info.name)
}

fn bundle_info(url: &NSURL) -> Option<AppInfo> {
    let bundle: Retained<NSBundle> = NSBundle::bundleWithURL(url)?;
    let bundle_id = bundle.bundleIdentifier()?.to_string();
    let name = ["CFBundleDisplayName", "CFBundleName"]
        .iter()
        .find_map(|key| {
            bundle
                .objectForInfoDictionaryKey(&NSString::from_str(key))?
                .downcast::<NSString>()
                .ok()
                .map(|s| s.to_string())
        })
        .or_else(|| {
            url.lastPathComponent()
                .map(|n| n.to_string().trim_end_matches(".app").to_owned())
        })?;
    Some(AppInfo { bundle_id, name })
}

/// Fait choisir une app dans /Applications. `None` si annulé ou si le choix
/// n'est pas une app.
pub fn choose_app(mtm: MainThreadMarker, prompt: &str) -> Option<AppInfo> {
    NSApplication::sharedApplication(mtm).activate();
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(
        "/Applications",
    ))));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let url = panel.URL()?;
    bundle_info(&url)
}

/// Fait choisir un dossier. `None` si annulé.
pub fn choose_folder(mtm: MainThreadMarker, prompt: &str) -> Option<String> {
    NSApplication::sharedApplication(mtm).activate();
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setCanCreateDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(panel.URL()?.path()?.to_string())
}

/// Demande un texte court (nom…). `None` si annulé ou vide.
pub fn prompt(
    mtm: MainThreadMarker,
    title: &str,
    message: &str,
    initial: &str,
    action: &str,
) -> Option<String> {
    use objc2_app_kit::NSTextField;
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    NSApplication::sharedApplication(mtm).activate();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(message));
    alert.addButtonWithTitle(&NSString::from_str(action));
    alert.addButtonWithTitle(&NSString::from_str("Annuler"));
    let field = NSTextField::textFieldWithString(&NSString::from_str(initial), mtm);
    field.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(260.0, 24.0)));
    alert.setAccessoryView(Some(&field));
    // Le champ a le clavier, son texte sélectionné.
    alert.window().setInitialFirstResponder(Some(&field));
    if alert.runModal() != NSAlertFirstButtonReturn {
        return None;
    }
    let text = field.stringValue().to_string().trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Fait choisir où enregistrer un fichier. `None` si annulé.
pub fn choose_save(mtm: MainThreadMarker, name: &str) -> Option<String> {
    NSApplication::sharedApplication(mtm).activate();
    let panel = objc2_app_kit::NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    panel.setCanCreateDirectories(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(panel.URL()?.path()?.to_string())
}

/// Met un fichier à la Corbeille (récupérable). Faux si macOS refuse.
pub fn move_to_trash(path: &str) -> bool {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    objc2_foundation::NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .is_ok()
}
