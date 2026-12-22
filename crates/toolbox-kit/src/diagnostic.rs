//! Diagnostic : de quoi comprendre un problème, pour qui sait chercher.
//!
//! - Dans le Terminal : `--debug` (journal détaillé), `--diagnostic` (le rapport,
//!   puis quitter), `--help`. `RUST_LOG` reste possible.
//! - Dans les Réglages, [`control`] : la case « Journal détaillé » (décochée par
//!   défaut), un bouton qui copie le diagnostic et un autre qui montre le journal.
//!
//! Tout reste sur le Mac, dans `~/Library/Logs/<bundle id>/`. Ni le journal ni le
//! diagnostic ne doivent contenir de donnée personnelle : le dossier personnel y
//! devient « ~ », et un plantage n'est noté que par son endroit dans le code (son
//! message peut citer le texte traité).

use std::cell::RefCell;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSLayoutAttribute, NSScreen, NSStackView, NSTextField, NSUserInterfaceLayoutOrientation,
    NSView, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSBundle, NSNumber, NSObjectProtocol, NSProcessInfo, NSString, NSURL, NSUserDefaults,
};
use tracing_subscriber::EnvFilter;

use crate::diagnostic_text as text;
use crate::settings_window::bundle_version;
use crate::{accessibility, system};

/// Journal détaillé, écrit dans un fichier (faux par défaut).
const DETAILED: &str = "detailedLog";
/// Au-delà, le journal est mis de côté et un nouveau commence.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Lignes de journal jointes au diagnostic.
const REPORT_LINES: usize = 200;

/// Ce qu'une app ajoute au diagnostic : une permission, un état. Rien de personnel.
pub type Details = fn() -> Vec<(&'static str, String)>;

struct Session {
    initials: &'static str,
    details: Details,
    /// Change le niveau de détail du journal en cours de route.
    set_level: Box<dyn Fn(bool) + Send + Sync>,
    /// `--debug` ou `RUST_LOG` : le niveau choisi dans le Terminal l'emporte.
    forced: bool,
}

static SESSION: OnceLock<Session> = OnceLock::new();
/// Le fichier du journal, ouvert seulement quand le journal détaillé est actif.
static LOG: Mutex<Option<File>> = Mutex::new(None);

fn ns(text: &str) -> Retained<NSString> {
    NSString::from_str(text)
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn executable() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn bundle_id() -> String {
    NSBundle::mainBundle()
        .bundleIdentifier()
        .map_or_else(executable, |id| id.to_string())
}

fn log_path() -> PathBuf {
    PathBuf::from(home())
        .join("Library/Logs")
        .join(bundle_id())
        .join("journal.log")
}

fn is_detailed() -> bool {
    NSUserDefaults::standardUserDefaults().boolForKey(&ns(DETAILED))
}

/// À appeler en premier dans `run()` : met en place le journal et répond aux options
/// du Terminal. `--diagnostic` et `--help` quittent le programme.
pub fn start(initials: &'static str, details: Details) {
    let has = |option: &str| std::env::args().skip(1).any(|a| a == option);
    if has("--help") || has("-h") {
        println!("{}", help(initials));
        std::process::exit(0);
    }
    let debug = has("--debug");
    let from_env = EnvFilter::try_from_default_env().ok();
    let forced = debug || from_env.is_some();
    let detailed = debug || is_detailed();
    let filter =
        from_env.unwrap_or_else(|| EnvFilter::new(text::filter(initials, debug || is_detailed())));
    let builder = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(|| Tee)
        .with_env_filter(filter)
        .with_filter_reloading();
    let handle = builder.reload_handle();
    builder.init();
    let _ = SESSION.set(Session {
        initials,
        details,
        set_level: Box::new(move |on| {
            let _ = handle.reload(EnvFilter::new(text::filter(initials, on)));
        }),
        forced,
    });
    if has("--diagnostic") {
        if let Some(mtm) = MainThreadMarker::new() {
            // Sans NSApplication, macOS ne donne pas la liste des écrans.
            let _ = NSApplication::sharedApplication(mtm);
            println!("{}", report(mtm));
        }
        std::process::exit(0);
    }
    if detailed {
        open_log();
    }
    log_panics();
    if io::stderr().is_terminal() {
        eprintln!(
            "{initials} {} est lancé ; Ctrl-C pour le quitter. Options : --help",
            bundle_version()
        );
    }
    tracing::info!(version = bundle_version(), detailed, "journal ouvert");
}

fn help(initials: &str) -> String {
    format!(
        "{initials} {}\n\n\
         --debug       journal détaillé, ici et dans ~/Library/Logs/{}/\n\
         --diagnostic  affiche le diagnostic, puis quitte\n\
         --help        affiche cette aide\n\n\
         Le journal et le diagnostic restent sur ce Mac.",
        bundle_version(),
        bundle_id()
    )
}

/// Le journal va dans le Terminal et, s'il est ouvert, dans le fichier.
struct Tee;

impl Write for Tee {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let line = text::hide_home(&String::from_utf8_lossy(bytes), &home());
        // Le Terminal a pu être fermé : le fichier continue.
        let _ = io::stderr().write_all(line.as_bytes());
        // `try_lock` : un plantage pendant l'écriture ne doit pas bloquer l'app.
        if let Ok(mut log) = LOG.try_lock() {
            let full = log
                .as_ref()
                .and_then(|f| f.metadata().ok())
                .is_some_and(|m| m.len() > MAX_BYTES);
            if full {
                *log = None;
                *log = open_file();
            }
            if let Some(file) = log.as_mut() {
                let _ = file.write_all(line.as_bytes());
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn open_file() -> Option<File> {
    let path = log_path();
    fs::create_dir_all(path.parent()?).ok()?;
    if fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = fs::rename(&path, path.with_extension("ancien.log"));
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| eprintln!("journal impossible à ouvrir : {error}"))
        .ok()
}

fn open_log() {
    let file = open_file();
    if let Ok(mut log) = LOG.lock() {
        *log = file;
    }
}

/// Un plantage laisse toujours une ligne dans le journal, même sans journal détaillé.
fn log_panics() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut log) = LOG.try_lock()
            && log.is_none()
        {
            *log = open_file();
        }
        let place = info
            .location()
            .map_or_else(String::new, |l| format!("{}:{}", l.file(), l.line()));
        tracing::error!(version = bundle_version(), endroit = place, "plantage");
        previous(info);
    }));
}

// --- Diagnostic ---------------------------------------------------------------------

fn sysctl(name: &std::ffi::CStr) -> Option<String> {
    let mut buffer = [0u8; 256];
    let mut size = buffer.len();
    // SAFETY: `size` donne la place de `buffer` ; la fonction n'écrit pas au-delà et
    // y range la longueur écrite.
    let status = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    let bytes = buffer.get(..size)?;
    (status == 0).then(|| {
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_owned()
    })
}

/// Les réglages en nombres ou cases à cocher. Les textes (dossiers, noms d'apps,
/// d'agendas…) sont laissés de côté.
fn settings() -> Vec<String> {
    let defaults = NSUserDefaults::standardUserDefaults();
    let Some(domain) = defaults.persistentDomainForName(&ns(&bundle_id())) else {
        return Vec::new();
    };
    let (keys, values) = domain.to_vecs();
    let mut lines: Vec<String> = keys
        .iter()
        .zip(values)
        .filter_map(|(key, value)| {
            let key = key.to_string();
            let number = value.downcast::<NSNumber>().ok()?;
            text::is_plain_key(&key).then(|| format!("{key} = {number}"))
        })
        .collect();
    lines.sort();
    lines
}

fn crash_reports() -> Vec<String> {
    let executable = executable();
    let folder = PathBuf::from(home()).join("Library/Logs/DiagnosticReports");
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| text::is_crash_report(name, &executable))
        .collect();
    names.sort();
    names.split_off(names.len().saturating_sub(5))
}

/// Le diagnostic, en texte simple.
pub fn report(mtm: MainThreadMarker) -> String {
    let session = SESSION.get();
    let yes_no = |value: bool| if value { "oui" } else { "non" };
    let mut lines = vec![
        format!(
            "Diagnostic de {} {}",
            session.map_or("", |s| s.initials),
            bundle_version()
        ),
        String::new(),
        format!(
            "macOS : {}",
            NSProcessInfo::processInfo().operatingSystemVersionString()
        ),
        format!(
            "Mac : {}, {}",
            sysctl(c"hw.model").unwrap_or_default(),
            sysctl(c"machdep.cpu.brand_string").unwrap_or_default()
        ),
        format!("App : {}", NSBundle::mainBundle().bundlePath()),
    ];
    for (index, screen) in NSScreen::screens(mtm).iter().enumerate() {
        let size = screen.frame().size;
        lines.push(format!(
            "Écran {} : {} × {} points, échelle {}×",
            index + 1,
            size.width,
            size.height,
            screen.backingScaleFactor()
        ));
    }
    if io::stdout().is_terminal() {
        lines.push("Lancé depuis le Terminal : les permissions sont celles du Terminal.".into());
    }
    lines.push(format!(
        "Accessibilité autorisée : {}",
        yes_no(accessibility::is_trusted(false))
    ));
    if let Some(session) = session {
        for (name, value) in (session.details)() {
            lines.push(format!("{name} : {value}"));
        }
    }
    let mut section = |title: &str, content: Vec<String>| {
        lines.push(String::new());
        lines.push(title.to_owned());
        if content.is_empty() {
            lines.push("  aucun".into());
        }
        lines.extend(content.into_iter().map(|line| format!("  {line}")));
    };
    section("Réglages modifiés (hors textes)", settings());
    section("Derniers plantages", crash_reports());
    let log = fs::read_to_string(log_path()).unwrap_or_default();
    section(
        "Fin du journal",
        text::tail(&log, REPORT_LINES)
            .lines()
            .map(str::to_owned)
            .collect(),
    );
    text::hide_home(&lines.join("\n"), &home())
}

// --- Réglages -----------------------------------------------------------------------

thread_local! {
    static TARGET: RefCell<Option<Retained<Target>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject sans état ni `Drop`, utilisé sur le thread principal.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TKDiagnosticTarget"]
    struct Target;

    // SAFETY: NSObjectProtocol n'a aucune exigence supplémentaire.
    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(detailedChanged:))]
        fn detailed_changed(&self, sender: &NSButton) {
            set_detailed(sender.state() == NSControlStateValueOn);
        }

        #[unsafe(method(copyReport:))]
        fn copy_report(&self, sender: &NSButton) {
            if system::copy_text(&report(self.mtm())) {
                sender.setTitle(&ns("Diagnostic copié"));
            }
        }

        #[unsafe(method(showLog:))]
        fn show_log(&self, _sender: Option<&AnyObject>) {
            // Crée le journal s'il n'existe pas encore : il y a toujours quelque
            // chose à montrer.
            drop(open_file());
            let url = NSURL::fileURLWithPath(&ns(&log_path().to_string_lossy()));
            NSWorkspace::sharedWorkspace()
                .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
        }
    }
);

fn set_detailed(on: bool) {
    NSUserDefaults::standardUserDefaults().setBool_forKey(on, &ns(DETAILED));
    let forced = SESSION.get().is_some_and(|s| s.forced);
    if !forced && let Some(session) = SESSION.get() {
        (session.set_level)(on);
    }
    if on {
        open_log();
    }
    tracing::info!(version = bundle_version(), actif = on, "journal détaillé");
    if !on
        && !forced
        && let Ok(mut log) = LOG.lock()
    {
        *log = None;
    }
}

/// Ligne « Diagnostic » des Réglages.
pub fn control(mtm: MainThreadMarker) -> Retained<NSView> {
    let target = TARGET.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                // SAFETY: init de NSObject, sur le thread principal.
                unsafe { msg_send![Target::alloc(mtm), init] }
            })
            .clone()
    });
    // SAFETY: la cible vit aussi longtemps que l'app (TARGET) ; les actions existent.
    let (detailed, copy, show) = unsafe {
        (
            NSButton::checkboxWithTitle_target_action(
                &ns("Journal détaillé"),
                Some(&target),
                Some(sel!(detailedChanged:)),
                mtm,
            ),
            NSButton::buttonWithTitle_target_action(
                &ns("Copier le diagnostic"),
                Some(&target),
                Some(sel!(copyReport:)),
                mtm,
            ),
            NSButton::buttonWithTitle_target_action(
                &ns("Afficher le journal"),
                Some(&target),
                Some(sel!(showLog:)),
                mtm,
            ),
        )
    };
    detailed.setState(if is_detailed() {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    let note = NSTextField::wrappingLabelWithString(
        &ns("Pour signaler un problème. Rien n'est envoyé : à vous de coller le diagnostic."),
        mtm,
    );
    note.setFont(Some(&NSFont::systemFontOfSize(
        NSFont::smallSystemFontSize(),
    )));
    note.setTextColor(Some(&NSColor::secondaryLabelColor()));
    note.setPreferredMaxLayoutWidth(320.0);
    let buttons: [&NSView; 2] = [&copy, &show];
    let buttons = NSStackView::stackViewWithViews(&NSArray::from_slice(&buttons), mtm);
    buttons.setSpacing(8.0);
    let views: [&NSView; 3] = [&detailed, &buttons, &note];
    let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    stack.setSpacing(6.0);
    Retained::into_super(stack)
}
