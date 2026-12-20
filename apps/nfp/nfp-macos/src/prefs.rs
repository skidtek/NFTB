//! Réglages de NFP mémorisés dans NSUserDefaults (spec : tableau « Réglages »).

use nfp_core::policy::{DEFAULT_EXCLUDED_APPS, DEFAULT_MAX_ITEM_MB};
use nfp_core::{PanelBackground, Policy, Retention};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSString, NSUserDefaults};

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn has(key: &str) -> bool {
    defaults().objectForKey(&ns(key)).is_some()
}

pub fn bool_or(key: &str, default: bool) -> bool {
    if has(key) {
        defaults().boolForKey(&ns(key))
    } else {
        default
    }
}

pub fn set_bool(key: &str, value: bool) {
    defaults().setBool_forKey(value, &ns(key));
}

pub fn int_or(key: &str, default: i64) -> i64 {
    if has(key) {
        defaults().integerForKey(&ns(key)) as i64
    } else {
        default
    }
}

pub fn set_int(key: &str, value: i64) {
    defaults().setInteger_forKey(value as isize, &ns(key));
}

pub fn string(key: &str) -> Option<String> {
    defaults().stringForKey(&ns(key)).map(|s| s.to_string())
}

pub fn set_string(key: &str, value: &str) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&ns(value)), &ns(key)) };
}

pub fn remove(key: &str) {
    defaults().removeObjectForKey(&ns(key));
}

fn strings(key: &str) -> Option<Vec<String>> {
    defaults()
        .stringArrayForKey(&ns(key))
        .map(|list| list.iter().map(|s| s.to_string()).collect())
}

fn set_strings(key: &str, values: &[String]) {
    let items: Vec<Retained<NSString>> = values.iter().map(|v| ns(v)).collect();
    let array = NSArray::from_retained_slice(&items);
    // SAFETY: un NSArray de NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&array), &ns(key)) };
}

// --- Clés -------------------------------------------------------------------------

const RETENTION: &str = "retention";
const EXCLUDED_APPS: &str = "excludedApps";
const MAX_ITEM_MB: &str = "maxItemSizeMB";
const POLL_INTERVAL_MS: &str = "pollIntervalMs";
const HIDE_FROM_SHARING: &str = "hideFromScreenSharing";
const SOUND_ON_COPY: &str = "soundOnCopy";
const PANEL_BACKGROUND: &str = "panelBackground";
const LINK_PREVIEWS: &str = "linkPreviews";
const IGNORE_PASSWORDS: &str = "ignorePasswords";
const FORGET_CLEARED: &str = "forgetClearedCopies";
const SPACE_PREVIEWS: &str = "spaceOpensQuickLook";
/// Fin de la pause en cours (secondes depuis 1970), 0 : jusqu'à reprise.
const PAUSED_UNTIL: &str = "pausedUntil";

/// Tailles maximales proposées (spec : 1 à 200 Mo).
pub const MAX_ITEM_CHOICES: [i64; 7] = [1, 5, 10, 20, 50, 100, 200];
/// Intervalles de surveillance proposés (spec : 100 à 1 000 ms).
pub const POLL_CHOICES: [i64; 5] = [100, 150, 250, 500, 1_000];
pub const DEFAULT_POLL_MS: i64 = 150;

pub fn retention() -> Retention {
    string(RETENTION)
        .and_then(|code| Retention::from_code(&code))
        .unwrap_or_default()
}

pub fn set_retention(retention: Retention) {
    set_string(RETENTION, retention.code());
}

/// Apps exclues, dans l'ordre où elles ont été ajoutées.
pub fn excluded_apps() -> Vec<String> {
    strings(EXCLUDED_APPS).unwrap_or_else(|| {
        DEFAULT_EXCLUDED_APPS
            .iter()
            .map(|s| (*s).to_owned())
            .collect()
    })
}

pub fn set_excluded_apps(apps: &[String]) {
    set_strings(EXCLUDED_APPS, apps);
}

pub fn reset_excluded_apps() {
    remove(EXCLUDED_APPS);
}

pub fn max_item_mb() -> i64 {
    int_or(MAX_ITEM_MB, DEFAULT_MAX_ITEM_MB as i64).clamp(1, 200)
}

pub fn set_max_item_mb(mb: i64) {
    set_int(MAX_ITEM_MB, mb);
}

pub fn poll_interval_ms() -> i64 {
    int_or(POLL_INTERVAL_MS, DEFAULT_POLL_MS).clamp(100, 1_000)
}

pub fn set_poll_interval_ms(ms: i64) {
    set_int(POLL_INTERVAL_MS, ms);
}

pub fn hide_from_sharing() -> bool {
    bool_or(HIDE_FROM_SHARING, true)
}

pub fn set_hide_from_sharing(hidden: bool) {
    set_bool(HIDE_FROM_SHARING, hidden);
}

/// Fond du bandeau, derrière les cartes.
pub fn panel_background() -> PanelBackground {
    string(PANEL_BACKGROUND)
        .and_then(|code| PanelBackground::from_code(&code))
        .unwrap_or_default()
}

pub fn set_panel_background(background: PanelBackground) {
    set_string(PANEL_BACKGROUND, background.code());
}

/// Aperçu des liens : charge les pages web des liens affichés (seul accès réseau),
/// sauf si l'utilisateur l'a décoché.
pub fn link_previews() -> bool {
    bool_or(LINK_PREVIEWS, true)
}

pub fn set_link_previews(on: bool) {
    set_bool(LINK_PREVIEWS, on);
}

/// Ignorer les textes qui ont l'allure d'un mot de passe (défaut).
pub fn ignore_passwords() -> bool {
    bool_or(IGNORE_PASSWORDS, true)
}

pub fn set_ignore_passwords(on: bool) {
    set_bool(IGNORE_PASSWORDS, on);
}

/// Oublier une copie que son coffre efface du presse-papiers (défaut).
pub fn forget_cleared() -> bool {
    bool_or(FORGET_CLEARED, true)
}

pub fn set_forget_cleared(on: bool) {
    set_bool(FORGET_CLEARED, on);
}

/// Son joué à chaque copie enregistrée ; `None` : aucun (défaut).
pub fn sound_on_copy() -> Option<String> {
    string(SOUND_ON_COPY).filter(|s| !s.is_empty())
}

pub fn set_sound_on_copy(sound: Option<&str>) {
    match sound {
        Some(name) => set_string(SOUND_ON_COPY, name),
        None => remove(SOUND_ON_COPY),
    }
}

/// Espace ouvre l'aperçu Quick Look quand la recherche est vide (⌘Y marche toujours).
pub fn space_previews() -> bool {
    bool_or(SPACE_PREVIEWS, true)
}

pub fn set_space_previews(on: bool) {
    set_bool(SPACE_PREVIEWS, on);
}

/// Pause mémorisée : `None` pas de pause, `Some(None)` jusqu'à reprise,
/// `Some(Some(t))` jusqu'à l'instant `t`. Survit à un redémarrage du Mac.
pub fn paused_until() -> Option<Option<i64>> {
    has(PAUSED_UNTIL).then(|| Some(int_or(PAUSED_UNTIL, 0)).filter(|t| *t > 0))
}

pub fn set_paused_until(pause: Option<Option<i64>>) {
    match pause {
        None => remove(PAUSED_UNTIL),
        Some(until) => set_int(PAUSED_UNTIL, until.unwrap_or(0)),
    }
}

/// Règles de capture d'après les réglages (la pause est gérée à part).
pub fn policy(paused: bool) -> Policy {
    Policy {
        excluded_apps: excluded_apps().into_iter().collect(),
        max_item_bytes: max_item_mb() as usize * 1024 * 1024,
        paused,
        ignore_passwords: ignore_passwords(),
    }
}
