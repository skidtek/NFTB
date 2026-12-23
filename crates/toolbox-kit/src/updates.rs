//! Mises à jour d'une app par elle-même, sans OFA ni les autres apps.
//!
//! L'app ne regarde que ses propres versions sur GitHub, télécharge son DMG, vérifie
//! la signature et se remplace. Rien ne part sans un clic, sauf si l'utilisateur coche
//! « Vérifier chaque jour » (décochée par défaut). Dans une app :
//! - [`start`] au lancement ;
//! - [`menu_item`] dans son menu ;
//! - [`control`] dans ses Réglages, onglet Général.
//!
//! Version App Store (feature `app-store`) : c'est l'App Store qui met à jour, tout
//! ceci est retiré.

use std::cell::{Cell, RefCell};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSButton, NSColor, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSLayoutAttribute, NSMenuItem, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSBundle, NSDate, NSObjectProtocol, NSString, NSUserDefaults};

use crate::download::{self, Request};
use crate::menu_bar;
use crate::release::{self, Version};
use crate::release_notes::parse_version;
use crate::settings_window::bundle_version;
use crate::system::{self, Timer};
use crate::toast::Toast;

/// Vérifier une fois par jour (faux par défaut : aucun accès réseau sans accord).
const AUTOMATIC: &str = "checkUpdates";
/// Dernière vérification automatique réussie (secondes Unix).
const LAST: &str = "lastUpdateCheck";
/// Version déjà annoncée : une annonce par version suffit.
const ANNOUNCED: &str = "announcedUpdate";

/// Première vérification automatique : après le lancement, pas pendant.
const FIRST_SECONDS: f64 = 20.0;
const EVERY_SECONDS: f64 = 3600.0;

enum Outcome {
    Checked(Result<Option<Version>, String>),
    Prepared(Result<(), String>),
}

static OUTCOME: Mutex<Option<Outcome>> = Mutex::new(None);
/// Une vérification ou un téléchargement est en cours.
static BUSY: AtomicBool = AtomicBool::new(false);

struct State {
    target: Retained<Target>,
    items: RefCell<Vec<Retained<NSMenuItem>>>,
    button: RefCell<Option<Retained<NSButton>>>,
    timer: RefCell<Option<Timer>>,
    toast: Toast,
    /// Version plus récente que celle-ci, si on en connaît une.
    found: Cell<Option<Version>>,
    downloading: Cell<bool>,
    /// L'utilisateur attend la réponse de la vérification en cours.
    asked: Cell<bool>,
    /// Mise à jour acceptée pendant une vérification : elle part juste après.
    waiting: Cell<Option<Version>>,
}

thread_local! {
    static STATE: RefCell<Option<std::rc::Rc<State>>> = const { RefCell::new(None) };
}

fn state(mtm: MainThreadMarker) -> std::rc::Rc<State> {
    STATE.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                std::rc::Rc::new(State {
                    // SAFETY: init de NSObject, sur le thread principal.
                    target: unsafe { msg_send![Target::alloc(mtm), init] },
                    items: RefCell::default(),
                    button: RefCell::default(),
                    timer: RefCell::default(),
                    toast: Toast::new(mtm),
                    found: Cell::new(None),
                    downloading: Cell::new(false),
                    asked: Cell::new(false),
                    waiting: Cell::new(None),
                })
            })
            .clone()
    })
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKUpdatesTarget"]
    struct Target;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(lookForUpdate:))]
        fn look_for_update(&self, _sender: Option<&AnyObject>) {
            look(self.mtm());
        }

        #[unsafe(method(automaticChanged:))]
        fn automatic_changed(&self, sender: &NSButton) {
            let on = sender.state() == NSControlStateValueOn;
            defaults().setBool_forKey(on, &ns(AUTOMATIC));
            tracing::info!(actif = on, "vérification quotidienne des mises à jour");
            if on {
                // Il vient de l'activer : la première a lieu tout de suite.
                check();
            }
        }
    }
);

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn defaults() -> Retained<NSUserDefaults> {
    NSUserDefaults::standardUserDefaults()
}

fn string(key: &str) -> Option<String> {
    defaults().stringForKey(&ns(key)).map(|s| s.to_string())
}

fn set_string(key: &str, value: &str) {
    // SAFETY: un NSString est une valeur de property list valide.
    unsafe { defaults().setObject_forKey(Some(&ns(value)), &ns(key)) };
}

fn now() -> i64 {
    NSDate::now().timeIntervalSince1970() as i64
}

/// Cette app peut-elle se mettre à jour elle-même ? Pas sur l'App Store.
fn available() -> bool {
    !cfg!(feature = "app-store")
}

fn bundle_id() -> String {
    NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|id| id.to_string())
        .unwrap_or_default()
}

fn bundle_name() -> String {
    NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&ns("CFBundleName"))
        .and_then(|name| name.downcast::<NSString>().ok())
        .map(|name| name.to_string())
        .unwrap_or_default()
}

/// À appeler une fois au lancement : prépare la vérification quotidienne, qui n'a lieu
/// que si elle est cochée.
pub fn start(mtm: MainThreadMarker) {
    if available() {
        *state(mtm).timer.borrow_mut() = Some(system::after(FIRST_SECONDS, tick));
    }
}

fn tick() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let last = string(LAST).and_then(|t| t.parse().ok());
    if defaults().boolForKey(&ns(AUTOMATIC)) && release::is_due(last, now()) {
        check();
    }
    *state(mtm).timer.borrow_mut() = Some(system::after(EVERY_SECONDS, tick));
}

/// Élément de menu : « Rechercher une mise à jour… », puis « Mettre à jour vers X.Y.Z… »
/// quand il y en a une.
pub fn menu_item(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let state = state(mtm);
    let item = menu_bar::menu_item(mtm, "", Some(sel!(lookForUpdate:)), "");
    // SAFETY: la cible vit aussi longtemps que l'app (STATE) ; l'action existe.
    unsafe { item.setTarget(Some(&state.target)) };
    item.setHidden(!available());
    // Les menus refaits à chaque ouverture laissent leurs anciens éléments ici.
    state
        .items
        .borrow_mut()
        // SAFETY: lecture simple du menu parent, sur le thread principal.
        .retain(|old| unsafe { old.menu() }.is_some());
    state.items.borrow_mut().push(item.clone());
    refresh(&state);
    item
}

/// Titres et boutons d'après l'état : rien, une version, un téléchargement.
fn refresh(state: &State) {
    let title = match (state.downloading.get(), state.found.get()) {
        (true, _) => "Téléchargement de la mise à jour…".to_owned(),
        (false, Some(version)) => format!("Mettre à jour vers {}…", release::text(version)),
        (false, None) => "Rechercher une mise à jour…".to_owned(),
    };
    for item in state.items.borrow().iter() {
        item.setTitle(&ns(&title));
        // Grisé même dans un menu qui active ses éléments tout seul.
        // SAFETY: l'action est nulle, ou celle de la cible.
        unsafe {
            item.setAction((!state.downloading.get()).then_some(sel!(lookForUpdate:)));
        }
        item.setEnabled(!state.downloading.get());
    }
    if let Some(button) = state.button.borrow().as_ref() {
        button.setTitle(&ns(&title));
        button.setEnabled(!state.downloading.get());
    }
}

/// Demandé par l'utilisateur : il aura toujours une réponse.
fn look(mtm: MainThreadMarker) {
    let state = state(mtm);
    if state.downloading.get() {
        return;
    }
    match state.found.get() {
        Some(version) => propose(mtm, version),
        None => {
            // Une vérification automatique est peut-être déjà partie : elle répondra.
            state.asked.set(true);
            state.toast.show("Recherche d'une mise à jour…");
            check();
        }
    }
}

/// Interroge GitHub dans un fil à part, sauf si c'est déjà en cours.
fn check() {
    if !available() || BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let (id, name) = (bundle_id(), bundle_name());
    let current = parse_version(&bundle_version());
    std::thread::spawn(move || {
        let app = download::app_of(&id);
        let found = download::latest(app).map(|latest| {
            latest
                .filter(|v| current.is_some_and(|c| *v > c))
                // Un tag peut précéder de peu son DMG : ne pas l'annoncer trop tôt.
                .filter(|v| download::is_ready(app, &name, *v))
        });
        finish(Outcome::Checked(found));
    });
}

fn finish(outcome: Outcome) {
    if let Ok(mut slot) = OUTCOME.lock() {
        *slot = Some(outcome);
    }
    BUSY.store(false, Ordering::SeqCst);
    system::on_main_thread(|| {
        if let Some(mtm) = MainThreadMarker::new()
            && let Some(outcome) = OUTCOME.lock().ok().and_then(|mut slot| slot.take())
        {
            finished(mtm, outcome);
        }
    });
}

fn finished(mtm: MainThreadMarker, outcome: Outcome) {
    let state = state(mtm);
    let name = bundle_name();
    match outcome {
        Outcome::Checked(found) => {
            let asked = state.asked.replace(false);
            tracing::info!(
                ok = found.is_ok(),
                nouvelle = matches!(found, Ok(Some(_))),
                "mise à jour recherchée"
            );
            if found.is_ok() {
                set_string(LAST, &now().to_string());
            }
            if let Some(version) = state.waiting.take() {
                download(mtm, version);
                return;
            }
            if let Ok(version) = &found {
                state.found.set(*version);
                refresh(&state);
            }
            match found {
                Ok(Some(version)) if asked => propose(mtm, version),
                Ok(Some(version)) => announce(&state, &name, version),
                Ok(None) if asked => {
                    alert(
                        mtm,
                        &format!("{name} est à jour"),
                        &format!("Vous avez la dernière version, la {}.", bundle_version()),
                        &["OK"],
                    );
                }
                Err(message) if asked => {
                    alert(mtm, "Recherche impossible", &message, &["OK"]);
                }
                // En arrière-plan, hors ligne : on réessaiera.
                _ => {}
            }
        }
        Outcome::Prepared(Ok(())) => {
            let installed = NSBundle::mainBundle().bundlePath().to_string();
            match download::replace_self(&installed, None) {
                Ok(()) => {
                    tracing::info!("mise à jour prête : l'app se relance");
                    NSApplication::sharedApplication(mtm).terminate(None);
                }
                Err(message) => failed(mtm, &state, &message),
            }
        }
        Outcome::Prepared(Err(message)) => failed(mtm, &state, &message),
    }
}

/// Trouvée en arrière-plan : un message discret, une fois par version.
fn announce(state: &State, name: &str, version: Version) {
    let text = release::text(version);
    if string(ANNOUNCED).as_deref() != Some(&text) {
        set_string(ANNOUNCED, &text);
        state.toast.show(&format!(
            "{name} {text} est disponible, dans le menu de {name}"
        ));
    }
}

fn propose(mtm: MainThreadMarker, version: Version) {
    let name = bundle_name();
    let text = release::text(version);
    let installed = NSBundle::mainBundle().bundlePath().to_string();
    let title = format!("{name} {text} est disponible");
    if let Some(problem) = release::place_problem(&installed) {
        alert(mtm, &title, problem, &["OK"]);
        return;
    }
    let message = format!(
        "Vous avez la version {}. {name} télécharge la nouvelle depuis GitHub, vérifie sa signature, puis se relance. Vos réglages sont conservés.",
        bundle_version()
    );
    if alert(mtm, &title, &message, &["Mettre à jour", "Plus tard"]) {
        update(mtm, version);
    }
}

fn update(mtm: MainThreadMarker, version: Version) {
    let state = state(mtm);
    if state.downloading.replace(true) {
        return;
    }
    refresh(&state);
    state.toast.show(&format!(
        "Téléchargement de {} {}…",
        bundle_name(),
        release::text(version)
    ));
    download(mtm, version);
}

/// Télécharge dans un fil à part, ou juste après la vérification en cours.
fn download(mtm: MainThreadMarker, version: Version) {
    if BUSY.swap(true, Ordering::SeqCst) {
        state(mtm).waiting.set(Some(version));
        return;
    }
    let (id, name) = (bundle_id(), bundle_name());
    let installed = NSBundle::mainBundle().bundlePath().to_string();
    tracing::info!("mise à jour téléchargée");
    std::thread::spawn(move || {
        let request = Request {
            bundle_id: &id,
            name: &name,
            version,
            installed: &installed,
        };
        let never = AtomicBool::new(false);
        finish(Outcome::Prepared(download::prepare(
            request,
            &never,
            &|_| {},
        )));
    });
}

/// L'app reste comme elle était ; on dit pourquoi, et comment faire soi-même.
fn failed(mtm: MainThreadMarker, state: &State, message: &str) {
    tracing::warn!("mise à jour impossible");
    state.downloading.set(false);
    refresh(state);
    let Some(version) = state.found.get() else {
        return;
    };
    let text = format!("{message}\n\nVotre version actuelle n'a pas changé.");
    if !alert(
        mtm,
        "Mise à jour impossible",
        &text,
        &["OK", "Ouvrir la page"],
    ) {
        system::open_url(&release::page_url(download::app_of(&bundle_id()), version));
    }
}

/// Vrai si le premier bouton est choisi.
fn alert(mtm: MainThreadMarker, title: &str, message: &str, buttons: &[&str]) -> bool {
    NSApplication::sharedApplication(mtm).activate();
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&ns(title));
    alert.setInformativeText(&ns(message));
    for button in buttons {
        alert.addButtonWithTitle(&ns(button));
    }
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Ligne « Mises à jour » des Réglages.
pub fn control(mtm: MainThreadMarker) -> Retained<NSView> {
    let note = |text: &str| {
        let note = NSTextField::wrappingLabelWithString(&ns(text), mtm);
        note.setFont(Some(&NSFont::systemFontOfSize(
            NSFont::smallSystemFontSize(),
        )));
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        note.setPreferredMaxLayoutWidth(320.0);
        note
    };
    if !available() {
        return Retained::into_super(Retained::into_super(note(
            "L'App Store s'occupe des mises à jour.",
        )));
    }
    let state = state(mtm);
    // SAFETY: la cible vit aussi longtemps que l'app (STATE) ; les actions existent.
    let (automatic, button) = unsafe {
        (
            NSButton::checkboxWithTitle_target_action(
                &ns("Vérifier chaque jour"),
                Some(&state.target),
                Some(sel!(automaticChanged:)),
                mtm,
            ),
            NSButton::buttonWithTitle_target_action(
                &ns(""),
                Some(&state.target),
                Some(sel!(lookForUpdate:)),
                mtm,
            ),
        )
    };
    automatic.setState(if defaults().boolForKey(&ns(AUTOMATIC)) {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    *state.button.borrow_mut() = Some(button.clone());
    refresh(&state);
    let name = bundle_name();
    let note = note(&format!(
        "{name} lit la liste de ses versions sur GitHub, sans rien envoyer sur vous. Décoché : seulement à votre demande."
    ));
    let views: [&NSView; 3] = [&automatic, &button, &note];
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(6.0);
    Retained::into_super(stack)
}
