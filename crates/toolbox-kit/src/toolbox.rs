//! Contrat boîte à outils v2 : ce que les apps partagent avec OFA (One For All).
//!
//! Un domaine de réglages commun, `com.skstudio.toolbox`, et une notification
//! distribuée, `com.skstudio.toolbox.changed`, qui dit à toutes les apps de le
//! relire. Tout reste local au Mac.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSDistributedNotificationCenter, NSString, NSUserDefaults};

use crate::shortcut_registry::{self, Registration};
use crate::system::{self, Observer};

/// Domaine de réglages partagé par toutes les apps de la boîte à outils.
pub const SUITE: &str = "com.skstudio.toolbox";
/// Notification « relisez le domaine partagé », sans contenu.
pub const CHANGED: &str = "com.skstudio.toolbox.changed";

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn shared() -> Option<Retained<NSUserDefaults>> {
    NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(&ns(SUITE)))
}

fn icon_key(bundle_id: &str) -> String {
    format!("menuBarIcons.{bundle_id}")
}

fn status_key(bundle_id: &str) -> String {
    format!("status.{bundle_id}")
}

/// Prévient toutes les apps de la boîte à outils (OFA compris).
fn post_changed() {
    let center = NSDistributedNotificationCenter::defaultCenter();
    // SAFETY: nom de notification et objet nil, sans dictionnaire : rien d'autre
    // n'est transmis entre les processus.
    unsafe {
        center.postNotificationName_object_userInfo_deliverImmediately(
            &ns(CHANGED),
            None,
            None,
            true,
        )
    };
}

/// Icône séparée dans la barre des menus ? `None` : personne n'a encore choisi.
pub fn icon_visible(bundle_id: &str) -> Option<bool> {
    let defaults = shared()?;
    let key = ns(&icon_key(bundle_id));
    defaults
        .objectForKey(&key)
        .is_some()
        .then(|| defaults.boolForKey(&key))
}

/// Choisit l'icône séparée (vrai) ou regroupée dans OFA (faux), et prévient.
pub fn set_icon_visible(bundle_id: &str, visible: bool) {
    if icon_visible(bundle_id) == Some(visible) {
        return;
    }
    if let Some(defaults) = shared() {
        defaults.setBool_forKey(visible, &ns(&icon_key(bundle_id)));
        post_changed();
    }
}

/// État court publié par une app (ex. « dans 12 min »).
pub fn status(bundle_id: &str) -> Option<String> {
    shared()?
        .stringForKey(&ns(&status_key(bundle_id)))
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// Publie (ou efface) l'état court de l'app ; ne prévient que s'il a changé.
pub fn set_status(bundle_id: &str, text: Option<&str>) {
    let text = text.filter(|t| !t.is_empty());
    if status(bundle_id).as_deref() == text {
        return;
    }
    let Some(defaults) = shared() else { return };
    let key = ns(&status_key(bundle_id));
    match text {
        // SAFETY: un NSString est une valeur de property list valide.
        Some(text) => unsafe { defaults.setObject_forKey(Some(&ns(text)), &key) },
        None => defaults.removeObjectForKey(&key),
    }
    post_changed();
}

/// Clé de l'apparence imposée à toutes les apps par OFA (absente : chaque app choisit).
const APPEARANCE: &str = "appearance";

/// Une valeur texte du domaine partagé (ex. apparence ou accent imposés par OFA).
pub fn shared_string(key: &str) -> Option<String> {
    shared()?
        .stringForKey(&ns(key))
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// Écrit (ou efface) une valeur texte du domaine partagé, et prévient.
pub fn set_shared_string(key: &str, value: Option<&str>) {
    if shared_string(key).as_deref() == value {
        return;
    }
    let Some(defaults) = shared() else { return };
    match value {
        // SAFETY: un NSString est une valeur de property list valide.
        Some(value) => unsafe { defaults.setObject_forKey(Some(&ns(value)), &ns(key)) },
        None => defaults.removeObjectForKey(&ns(key)),
    }
    post_changed();
}

/// Code d'apparence imposé par OFA (`system`, `light`, `dark`), s'il y en a un.
pub fn appearance_code() -> Option<String> {
    shared_string(APPEARANCE)
}

/// Impose une apparence à toutes les apps (`None` : chacune choisit), et prévient.
pub fn set_appearance_code(code: Option<&str>) {
    set_shared_string(APPEARANCE, code);
}

/// Clé du registre des raccourcis globaux (une ligne par raccourci).
const SHORTCUTS: &str = "shortcuts";

/// Le registre des raccourcis de toute la boîte à outils.
pub fn registrations() -> Vec<Registration> {
    shared()
        .and_then(|d| d.stringArrayForKey(&ns(SHORTCUTS)))
        .map(|lines| {
            lines
                .iter()
                .filter_map(|line| Registration::decode(&line.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn save_registrations(registrations: &[Registration]) {
    let Some(defaults) = shared() else { return };
    let lines: Vec<Retained<NSString>> = registrations.iter().map(|r| ns(&r.encode())).collect();
    let array = NSArray::from_retained_slice(&lines);
    // SAFETY: un NSArray de NSString est une valeur de property list valide.
    unsafe { defaults.setObject_forKey(Some(&array), &ns(SHORTCUTS)) };
    post_changed();
}

/// Inscrit (ou met à jour) un raccourci dans le registre ; prévient s'il a changé.
pub fn register_shortcut(registration: Registration) {
    let mut all = registrations();
    if shortcut_registry::upsert(&mut all, registration) {
        save_registrations(&all);
    }
}

/// L'inscription d'un raccourci, par son identifiant (`nfp.open`).
pub fn registration(id: &str) -> Option<Registration> {
    registrations().into_iter().find(|r| r.id == id)
}

/// Retire les raccourcis des apps que `keep` écarte (outils désinstallés).
pub fn forget_apps(keep: impl Fn(&str) -> bool) {
    let mut all = registrations();
    if shortcut_registry::retain_apps(&mut all, keep) {
        save_registrations(&all);
    }
}

/// Appelle `handler` (sur le thread principal) quand une app a changé le domaine.
pub fn observe(handler: fn()) -> Observer {
    let center = NSDistributedNotificationCenter::defaultCenter();
    system::observe(&center, &ns(CHANGED), None, handler)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_namespaced_by_bundle() {
        assert_eq!(
            icon_key("com.skstudio.nfp"),
            "menuBarIcons.com.skstudio.nfp"
        );
        assert_eq!(status_key("com.skstudio.nfm"), "status.com.skstudio.nfm");
    }
}
