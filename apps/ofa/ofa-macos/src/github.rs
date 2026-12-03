//! Vérification des versions publiées sur GitHub : le seul accès réseau de la boîte
//! à outils, désactivé par défaut (réglage `checkGitHub`). `git ls-remote` lit les
//! tags du dépôt public, sans identifiants ni configuration personnelle.

use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2_foundation::{NSDate, NSString, NSUserDefaults};
use ofa_core::github::{self, Interval, Published};

const CHECK_KEY: &str = "checkGitHub";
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

/// Faux par défaut : aucune requête tant que l'utilisateur ne l'a pas demandé.
pub fn enabled() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&ns(CHECK_KEY))
}

pub fn set_enabled(on: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(on, &ns(CHECK_KEY));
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

/// Les versions connues ; aucune si la vérification est coupée.
pub fn published() -> Published {
    if !enabled() {
        return Published::new();
    }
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
/// fin. Faux si l'option est coupée ou si une vérification est déjà en cours.
pub fn check() -> bool {
    if !enabled() || RUNNING.swap(true, Ordering::SeqCst) {
        return false;
    }
    tracing::info!("vérification GitHub");
    std::thread::spawn(|| {
        let found = list_tags().map(|output| github::parse_tags(&output));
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

/// Range le résultat de la dernière vérification. Vrai si elle a réussi. L'option
/// coupée entre-temps : le résultat est jeté.
pub fn take_result() -> bool {
    let found = RESULT.lock().ok().and_then(|mut r| r.take()).flatten();
    match found {
        Some(published) if enabled() => {
            set_string(PUBLISHED_KEY, &github::encode(&published));
            set_string(LAST_KEY, &now().to_string());
            true
        }
        _ => false,
    }
}

fn list_tags() -> Option<String> {
    let output = Command::new("/usr/bin/git")
        .args([
            "-c",
            "credential.helper=",
            // Réseau muet : on abandonne au bout de 10 s.
            "-c",
            "http.lowSpeedLimit=1",
            "-c",
            "http.lowSpeedTime=10",
            "ls-remote",
            "--tags",
            ofa_core::SOURCE_URL,
        ])
        .current_dir("/")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "/usr/bin/true")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}
