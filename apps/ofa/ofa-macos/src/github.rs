//! Versions publiées sur GitHub : OFA lit les tags du dépôt public, sans identifiants,
//! quand on le lui demande (↻) ou de temps en temps si l'option `checkGitHub` est
//! cochée (elle ne l'est pas par défaut).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2_foundation::{NSDate, NSString, NSUserDefaults};
use ofa_core::github::{self, Interval, Origin, Published};

const CHECK_KEY: &str = "checkGitHub";
const ORIGIN_KEY: &str = "installFrom";
const INTERVAL_KEY: &str = "checkInterval";
/// Dernière vérification réussie (secondes Unix) et ce qu'elle a trouvé.
const LAST_KEY: &str = "lastGitHubCheck";
const PUBLISHED_KEY: &str = "publishedVersions";

static RUNNING: AtomicBool = AtomicBool::new(false);
static RESULT: Mutex<Option<Option<Published>>> = Mutex::new(None);

fn ns(text: &str) -> objc2::rc::Retained<NSString> {
    NSString::from_str(text)
}

fn string(key: &str) -> Option<String> {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&ns(key))
        .map(|s| s.to_string())
}

fn set_string(key: &str, value: &str) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe {
        NSUserDefaults::standardUserDefaults().setObject_forKey(Some(&ns(value)), &ns(key));
    }
}

/// Vérifier tout seul, de temps en temps. Faux par défaut : aucune requête tant que
/// l'utilisateur ne l'a pas demandé.
pub fn enabled() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&ns(CHECK_KEY))
}

pub fn set_enabled(on: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(on, &ns(CHECK_KEY));
}

/// D'où OFA installe les outils (réglage `installFrom`) : GitHub par défaut.
pub fn origin() -> Origin {
    string(ORIGIN_KEY).map_or_else(Origin::default, |c| Origin::from_code(&c))
}

pub fn set_origin(origin: Origin) {
    set_string(ORIGIN_KEY, origin.code());
}

pub fn interval() -> Interval {
    string(INTERVAL_KEY).map_or_else(Interval::default, |c| Interval::from_code(&c))
}

pub fn set_interval(interval: Interval) {
    set_string(INTERVAL_KEY, interval.code());
}

pub fn last_check() -> Option<i64> {
    string(LAST_KEY).and_then(|t| t.parse().ok())
}

/// Les versions trouvées par la dernière vérification.
pub fn published() -> Published {
    string(PUBLISHED_KEY).map_or_else(Published::new, |t| github::decode(&t))
}

fn now() -> i64 {
    NSDate::now().timeIntervalSince1970() as i64
}

/// Vérifie si c'est le moment (réglage `checkInterval`).
pub fn check_if_due(opening: bool) {
    if enabled() && interval().is_due(last_check(), now(), opening) {
        check();
    }
}

/// Vérifie maintenant, dans un fil à part ; `App::github_checked` est appelé à la
/// fin. Faux si une vérification est déjà en cours.
pub fn check() -> bool {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return false;
    }
    tracing::info!("vérification GitHub");
    std::thread::spawn(|| {
        let found = toolbox_kit::download::tags(None)
            .ok()
            .map(|output| github::parse_tags(&output));
        if let Ok(mut result) = RESULT.lock() {
            *result = Some(found);
        }
        RUNNING.store(false, Ordering::SeqCst);
        toolbox_kit::system::on_main_thread(|| {
            crate::app::with(crate::app::App::github_checked);
        });
    });
    true
}

/// Range le résultat de la dernière vérification. Vrai si elle a réussi.
pub fn take_result() -> bool {
    let found = RESULT.lock().ok().and_then(|mut r| r.take()).flatten();
    match found {
        Some(published) => {
            set_string(PUBLISHED_KEY, &github::encode(&published));
            set_string(LAST_KEY, &now().to_string());
            true
        }
        _ => false,
    }
}
