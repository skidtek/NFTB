//! Installation d'un outil par OFA (spec : « Installer et mettre à jour ») : son DMG
//! téléchargé depuis GitHub, ou `make place APP=<app>` dans le dossier source, lu
//! ligne à ligne. Dans un fil à part ; l'app suit la progression depuis le thread
//! principal (minuteur).

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use ofa_core::Tool;
use ofa_core::build::{self, BuildState, Stage};
use toolbox_kit::download::{self, Request, Step};

/// Lignes gardées en mémoire pour retrouver l'erreur (le journal a tout).
const KEPT_LINES: usize = 400;

enum Event {
    Line(String),
    /// Étape d'un téléchargement, et pourcentage reçu.
    Step(Stage, u32),
    Done(bool),
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Lancé depuis le Finder, OFA n'a qu'un PATH minimal : on y ajoute rustup et Homebrew.
fn path_env() -> String {
    format!(
        "{}/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
        home().display()
    )
}

/// Date et heure lisibles pour le journal (`date` du système, sans dépendance).
fn now() -> String {
    Command::new("/bin/date")
        .arg("+%d/%m/%Y %H:%M:%S")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Journal complet de la dernière installation d'un outil.
pub fn log_path(tool: &Tool) -> PathBuf {
    home()
        .join("Library/Logs")
        .join(ofa_core::BUNDLE_ID)
        .join(format!("{}.log", tool.initials.to_lowercase()))
}

/// Un journal neuf pour cet outil, avec ce qui va être fait.
fn open_log(tool: &Tool, what: &str) -> Option<File> {
    let path = log_path(tool);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut file = File::create(&path).ok()?;
    let _ = writeln!(file, "# OFA — {what}\n# début : {}\n", now());
    Some(file)
}

fn writable(install_dir: &str) -> Result<(), String> {
    if crate::tools::is_writable(install_dir) {
        return Ok(());
    }
    Err(format!(
        "impossible d'écrire dans {}. Choisissez un autre dossier dans Réglages → Mises à jour",
        crate::tools::short_path(install_dir)
    ))
}

/// Ce qu'il faut pour compiler, vérifié avant de lancer quoi que ce soit : le
/// message dit quoi faire plutôt qu'un bouton qui échoue.
pub fn prerequisites(folder: &Path) -> Result<(), String> {
    if !crate::source::folder_is_valid(folder) {
        return Err(format!(
            "dossier source introuvable ({}). Clonez github.com/skidtek/NFTB à cet endroit, ou choisissez son dossier dans Réglages → Mises à jour",
            folder.display()
        ));
    }
    if let Some(problem) = build::branch_problem(crate::source::branch(folder).as_deref()) {
        return Err(problem);
    }
    let xcode = Command::new("/usr/bin/xcode-select")
        .arg("-p")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !xcode {
        return Err(
            "outils en ligne de commande Xcode absents : lancez « xcode-select --install »".into(),
        );
    }
    let cargo = path_env()
        .split(':')
        .any(|dir| Path::new(dir).join("cargo").is_file());
    if !cargo {
        return Err("Rust introuvable : installez-le depuis rustup.rs".into());
    }
    Ok(())
}

/// Comment arrêter ce qui est en cours.
enum Stop {
    /// Groupe de processus de make, cargo et rustc.
    Group(u32),
    /// Drapeau lu par le téléchargement.
    Flag(Arc<AtomicBool>),
}

/// Un outil à installer : ce qu'on sait de lui avant de commencer.
#[derive(Debug, Clone, Copy)]
pub struct Order<'a> {
    pub tool: &'static Tool,
    pub was_running: bool,
    pub first_install: bool,
    /// Dossier où l'app est, ou sera, installée.
    pub install_dir: &'a str,
}

/// Une installation en cours.
pub struct Job {
    pub tool: &'static Tool,
    pub state: BuildState,
    /// L'outil tournait avant : on le relance après l'installation.
    pub was_running: bool,
    /// L'outil n'était pas installé : on le lance après sa première installation.
    pub first_install: bool,
    /// C'est OFA lui-même : on compile seulement, l'installation se fait après sa sortie.
    pub is_self: bool,
    /// Téléchargé plutôt que compilé.
    pub downloaded: bool,
    /// Dossier où l'app est installée (`INSTALL_DIR`).
    pub install_dir: String,
    pub cancelled: bool,
    rx: Receiver<Event>,
    stop: Stop,
    lines: Vec<String>,
    log: Option<File>,
}

impl Job {
    /// Télécharge la dernière version de cet outil, et de lui seul, puis l'installe.
    /// OFA lui-même est seulement préparé : il se remplace après sa sortie.
    pub fn download(order: Order) -> Result<Self, String> {
        writable(order.install_dir)?;
        let tool = order.tool;
        let is_self = tool.bundle_id == ofa_core::BUNDLE_ID;
        let installed = format!("{}/{}.app", order.install_dir, tool.initials);
        let log = open_log(
            tool,
            &format!("téléchargement, installation dans : {}", order.install_dir),
        );
        let (tx, rx) = mpsc::channel();
        let flag = Arc::new(AtomicBool::new(false));
        let cancel = flag.clone();
        std::thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(event);
            };
            let app = download::app_of(tool.bundle_id);
            let result = download::latest(app)
                .and_then(|v| v.ok_or_else(|| "cet outil n'est pas encore publié".to_owned()))
                .and_then(|version| {
                    let request = Request {
                        bundle_id: tool.bundle_id,
                        name: tool.initials,
                        version,
                        installed: &installed,
                    };
                    download::prepare(request, &cancel, &|step| {
                        send(match step {
                            Step::Download(percent) => Event::Step(Stage::Download, percent),
                            Step::Verification => Event::Step(Stage::Verification, 0),
                        });
                    })
                })
                .and_then(|()| {
                    send(Event::Step(Stage::Installation, 0));
                    if is_self {
                        Ok(())
                    } else {
                        download::install(&installed, tool.bundle_id)
                    }
                });
            let ok = result.is_ok();
            if let Err(message) = result {
                send(Event::Line(message));
            }
            send(Event::Done(ok));
        });
        tracing::info!(outil = tool.initials, "téléchargement lancé");
        Ok(Self {
            tool,
            state: BuildState::start(true),
            was_running: order.was_running,
            first_install: order.first_install,
            is_self,
            downloaded: true,
            install_dir: order.install_dir.to_owned(),
            cancelled: false,
            rx,
            stop: Stop::Flag(flag),
            lines: Vec::new(),
            log,
        })
    }

    /// Compile l'outil dans le dossier source, après `git pull` si demandé.
    pub fn build(order: Order, folder: &Path, pull: bool) -> Result<Self, String> {
        let Order {
            tool,
            was_running,
            first_install,
            install_dir,
        } = order;
        // Avant de compiler : inutile d'attendre plusieurs minutes pour un refus.
        writable(install_dir)?;
        let app = tool.initials.to_lowercase();
        let is_self = tool.bundle_id == ofa_core::BUNDLE_ID;
        // OFA ne peut pas s'arrêter lui-même au milieu de `make place`.
        let target = if is_self { "bundle" } else { "place" };
        let log = open_log(
            tool,
            &format!(
                "{}make {target} APP={app}
# dossier : {}
# installation dans : {install_dir}",
                if pull {
                    "git pull --ff-only, puis "
                } else {
                    ""
                },
                folder.display()
            ),
        );
        let app_arg = format!("APP={app}");
        let mut command = if pull {
            // Sans avance rapide possible, git s'arrête et rien n'est compilé.
            let mut sh = Command::new("/bin/sh");
            sh.args([
                "-c",
                "/usr/bin/git pull --ff-only && exec /usr/bin/make \"$0\" \"$1\"",
                target,
                &app_arg,
            ]);
            sh.env("GIT_TERMINAL_PROMPT", "0");
            sh
        } else {
            let mut make = Command::new("/usr/bin/make");
            make.args([target, &app_arg]);
            make
        };
        let mut child = command
            .current_dir(folder)
            .env("PATH", path_env())
            .env("INSTALL_DIR", install_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Son propre groupe : « Annuler » arrête make, cargo et rustc d'un coup.
            .process_group(0)
            .spawn()
            .map_err(|e| format!("make n'a pas pu démarrer ({e})"))?;
        let pgid = child.id();
        let (tx, rx) = mpsc::channel();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let err_tx = tx.clone();
        std::thread::spawn(move || {
            let errors = stderr.map(|stderr| {
                std::thread::spawn(move || {
                    for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                        let _ = err_tx.send(Event::Line(line));
                    }
                })
            });
            if let Some(stdout) = stdout {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    let _ = tx.send(Event::Line(line));
                }
            }
            if let Some(errors) = errors {
                let _ = errors.join();
            }
            let ok = child.wait().is_ok_and(|s| s.success());
            let _ = tx.send(Event::Done(ok));
        });
        tracing::info!(outil = tool.initials, target, pull, "compilation lancée");
        Ok(Self {
            tool,
            state: BuildState::start(pull),
            was_running,
            first_install,
            is_self,
            downloaded: false,
            install_dir: install_dir.to_owned(),
            cancelled: false,
            rx,
            stop: Stop::Group(pgid),
            lines: Vec::new(),
            log,
        })
    }

    /// Lit ce qui est arrivé. `Some(réussi)` quand la compilation est finie.
    pub fn poll(&mut self) -> Option<bool> {
        loop {
            match self.rx.try_recv() {
                Ok(Event::Line(line)) => {
                    if let Some(file) = self.log.as_mut() {
                        let _ = writeln!(file, "{line}");
                    }
                    self.state.advance(&line);
                    self.lines.push(line);
                    if self.lines.len() > KEPT_LINES {
                        self.lines.drain(..KEPT_LINES / 2);
                    }
                }
                Ok(Event::Step(stage, compiled)) => {
                    self.state = BuildState::Running { stage, compiled };
                }
                Ok(Event::Done(ok)) => {
                    if let Some(file) = self.log.as_mut() {
                        let _ =
                            writeln!(file, "\n# fin : {}", if ok { "réussie" } else { "échec" });
                    }
                    if !ok {
                        let stage = match &self.state {
                            BuildState::Running { stage, .. } => *stage,
                            _ => build::Stage::Compilation,
                        };
                        self.state = BuildState::Failed {
                            stage,
                            message: build::error_line(&self.lines),
                        };
                    }
                    return Some(ok);
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(false),
            }
        }
    }

    /// L'installation (copie dans le dossier d’installation) ne s'interrompt pas : l'app
    /// resterait à moitié remplacée.
    pub fn can_cancel(&self) -> bool {
        !matches!(
            self.state,
            BuildState::Running {
                stage: build::Stage::Installation,
                ..
            }
        )
    }

    pub fn cancel(&mut self) {
        if !self.can_cancel() {
            return;
        }
        self.cancelled = true;
        match &self.stop {
            Stop::Group(pgid) => {
                let _ = Command::new("/bin/kill")
                    .args(["-TERM", "--", &format!("-{pgid}")])
                    .status();
            }
            Stop::Flag(flag) => flag.store(true, Ordering::SeqCst),
        }
        tracing::info!(outil = self.tool.initials, "installation annulée");
    }
}

/// Après la compilation d'OFA lui-même : un petit script, détaché, attend qu'OFA
/// soit sorti, remplace l'app et la relance. L'appelant quitte OFA juste après.
pub fn replace_self(folder: &Path, installed: &str) -> Result<(), String> {
    let plist = std::fs::read_to_string(folder.join("apps/ofa/ofa/Info.plist"))
        .map_err(|e| e.to_string())?;
    let name = build::plist_string(&plist, "CFBundleName").ok_or("CFBundleName absent")?;
    let built = folder.join("target/release").join(format!("{name}.app"));
    let script =
        build::self_replace_script(std::process::id(), &built.to_string_lossy(), installed);
    Command::new("/bin/sh")
        .args(["-c", &script])
        // `open` transmet l'environnement : la nouvelle version ne doit pas recompiler.
        .env_remove("OFA_DEV_BUILD")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
