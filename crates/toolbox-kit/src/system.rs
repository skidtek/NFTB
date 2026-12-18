//! Petits services système : ouverture d'URL, observation de notifications.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString, NSWorkspace};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSObjectProtocol, NSOperationQueue,
    NSString, NSURL,
};

/// Jeton d'observation : l'observation cesse quand il est détruit.
pub struct Observer {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Drop for Observer {
    fn drop(&mut self) {
        // SAFETY: `token` a été rendu par ce même centre de notifications.
        unsafe { self.center.removeObserver(self.token.as_ref()) };
    }
}

/// Appelle `handler` sur le thread principal à chaque notification `name`
/// (filtrée sur `object` s'il est fourni).
pub fn observe(
    center: &NSNotificationCenter,
    name: &NSNotificationName,
    object: Option<&AnyObject>,
    handler: fn(),
) -> Observer {
    let block = RcBlock::new(move |_notification: NonNull<NSNotification>| handler());
    let queue = NSOperationQueue::mainQueue();
    // SAFETY: le bloc ne capture qu'un pointeur de fonction ; la file principale
    // garantit qu'il s'exécute sur le thread principal.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(name), object, Some(&queue), &block)
    };
    Observer {
        center: center.retain(),
        token,
    }
}

/// Le centre de notifications par défaut de l'app.
pub fn default_center() -> Retained<NSNotificationCenter> {
    NSNotificationCenter::defaultCenter()
}

/// Le centre de notifications de NSWorkspace (veille, réveil, apps lancées…).
pub fn workspace_center() -> Retained<NSNotificationCenter> {
    NSWorkspace::sharedWorkspace().notificationCenter()
}

/// Exécute `job` sur le thread principal, plus tard (depuis n'importe quel thread).
pub fn on_main_thread(job: fn()) {
    let block = RcBlock::new(job);
    // SAFETY: le bloc ne capture qu'un pointeur de fonction (`Send`), la file le copie.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&block) };
}

/// Ouvre une URL avec l'app par défaut. Renvoie faux si l'URL est invalide ou refusée.
pub fn open_url(url: &str) -> bool {
    match NSURL::URLWithString(&NSString::from_str(url)) {
        Some(url) => NSWorkspace::sharedWorkspace().openURL(&url),
        None => false,
    }
}

/// Ouvre un fichier ou une app par son chemin.
pub fn open_path(path: &str) -> bool {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSWorkspace::sharedWorkspace().openURL(&url)
}

/// Remplace le contenu du presse-papiers par ce texte. Renvoie faux si macOS refuse.
pub fn copy_text(text: &str) -> bool {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    // SAFETY: type de presse-papiers fourni par AppKit.
    unsafe { pasteboard.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) }
}

/// Minuteur ponctuel sur la boucle principale, actif aussi pendant qu'un menu est
/// ouvert. Il est annulé quand cette valeur est détruite.
pub struct Timer {
    timer: Retained<objc2_foundation::NSTimer>,
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.timer.invalidate();
    }
}

/// Appelle `job` sur le thread principal dans `seconds` secondes.
pub fn after(seconds: f64, job: fn()) -> Timer {
    use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};
    let block = RcBlock::new(move |_timer: NonNull<NSTimer>| job());
    // SAFETY: le bloc ne capture qu'un pointeur de fonction ; le minuteur est ajouté
    // à la boucle du thread courant (principal), en mode commun pour tourner même
    // pendant le suivi d'un menu.
    let timer = unsafe {
        let timer = NSTimer::timerWithTimeInterval_repeats_block(seconds.max(0.0), false, &block);
        timer.setTolerance(0.0);
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        timer
    };
    Timer { timer }
}

/// Horloge continue, en millisecondes depuis une origine quelconque : elle avance
/// pendant la veille et ignore les changements d'heure. (`std::time::Instant`
/// s'arrête pendant la veille sur macOS ; `CLOCK_MONOTONIC` non, voir
/// `man clock_gettime`.)
pub fn continuous_millis() -> i64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` est une structure valide, écrite par l'appel.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) };
    time.tv_sec * 1000 + time.tv_nsec / 1_000_000
}

/// Décalage du fuseau horaire actuel par rapport à UTC, en secondes.
pub fn utc_offset() -> i32 {
    objc2_foundation::NSTimeZone::localTimeZone().secondsFromGMT() as i32
}

/// Vrai si une app installée sait ouvrir cette URL (ex. schéma `msteams:`).
pub fn can_open(url: &str) -> bool {
    NSURL::URLWithString(&NSString::from_str(url)).is_some_and(|url| {
        NSWorkspace::sharedWorkspace()
            .URLForApplicationToOpenURL(&url)
            .is_some()
    })
}
