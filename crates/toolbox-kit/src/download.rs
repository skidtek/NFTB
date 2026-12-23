//! Télécharger une version publiée et la préparer à côté de l'app installée.
//!
//! Tout bloque : à appeler hors du thread principal. Le réseau passe par
//! `/usr/bin/curl`, en https seulement, vers GitHub, sans identifiants ni rien qui
//! désigne l'utilisateur. Une app n'est gardée que si sa signature est celle de
//! SKStudio, pour cette app et cette version.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;

use crate::release::{self, Version};

/// Message d'une annulation demandée par l'utilisateur.
pub const CANCELLED: &str = "annulé";
const OFFLINE: &str = "GitHub ne répond pas. Vérifiez la connexion, puis réessayez.";

/// Où en est un téléchargement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Pourcentage reçu.
    Download(u32),
    Verification,
}

/// Une app à télécharger.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    /// Identifiant de bundle (`com.skstudio.nff`).
    pub bundle_id: &'a str,
    /// Nom du bundle et du DMG (`NFF`).
    pub name: &'a str,
    pub version: Version,
    /// L'app à remplacer, ou à créer (`/Applications/NFF.app`).
    pub installed: &'a str,
}

/// « com.skstudio.nff » → « nff », le préfixe des tags.
pub fn app_of(bundle_id: &str) -> &str {
    bundle_id.rsplit('.').next().unwrap_or(bundle_id)
}

fn curl() -> Command {
    let mut command = Command::new("/usr/bin/curl");
    // `-q` : ignorer un ~/.curlrc.
    command
        .args(["-q", "--silent", "--fail", "--location"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", "10"])
        // Réseau muet : on abandonne au bout de 20 s.
        .args(["--speed-limit", "1", "--speed-time", "20"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// La liste des versions publiées d'une app (`None` : de toutes, pour OFA).
pub fn tags(app: Option<&str>) -> Result<String, String> {
    let output = curl()
        .args(["--max-time", "30"])
        .arg(release::tags_url(app))
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(OFFLINE.to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Dernière version publiée d'une app ; `None` si elle ne l'est pas encore.
pub fn latest(app: &str) -> Result<Option<Version>, String> {
    Ok(release::latest(&tags(Some(app))?, app))
}

/// Taille du DMG ; une erreur s'il n'est pas (encore) en ligne.
fn size(url: &str) -> Result<u64, String> {
    let output = curl()
        .args(["--max-time", "30", "--head", "--output", "/dev/null"])
        .args(["--write-out", "%{http_code} %header{content-length}", url])
        .output()
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let (code, length) = text.split_once(' ').unwrap_or((&text, ""));
    match code {
        "200" => Ok(length.trim().parse().unwrap_or(0)),
        "404" => {
            Err("Cette version n'est pas encore prête à télécharger. Réessayez plus tard.".into())
        }
        _ => Err(OFFLINE.to_owned()),
    }
}

/// Le DMG d'une version est-il en ligne ? (Un tag peut le précéder de peu.)
pub fn is_ready(app: &str, name: &str, version: Version) -> bool {
    size(&release::dmg_url(app, name, version)).is_ok()
}

/// Dossier de travail, effacé avec le DMG démonté, même en cas d'erreur.
struct Workspace {
    dir: PathBuf,
    mounted: bool,
}

impl Workspace {
    fn new() -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "skstudio-maj-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dmg")).map_err(|e| e.to_string())?;
        Ok(Self {
            dir,
            mounted: false,
        })
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        if self.mounted {
            let mount = self.dir.join("dmg");
            if !run(Command::new("/usr/bin/hdiutil")
                .args(["detach", "-quiet"])
                .arg(&mount))
            {
                run(Command::new("/usr/bin/hdiutil")
                    .args(["detach", "-quiet", "-force"])
                    .arg(&mount));
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn run(command: &mut Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Télécharge la version, vérifie l'app et la prépare à côté de `installed`
/// (`release::staged_path`). Rien n'est remplacé ici.
pub fn prepare(
    request: Request,
    cancel: &AtomicBool,
    progress: &dyn Fn(Step),
) -> Result<(), String> {
    let staged = PathBuf::from(release::staged_path(request.installed));
    clean_abandoned(request.installed);
    let result = prepare_in(request, &staged, cancel, progress);
    if result.is_err() {
        let _ = fs::remove_dir_all(&staged);
    }
    result
}

/// Abandonne une version préparée qui ne servira pas.
pub fn discard(installed: &str) {
    let _ = fs::remove_dir_all(release::staged_path(installed));
}

/// Versions préparées par un processus quitté en route : effacées une heure après,
/// pour ne jamais toucher à celle qu'un autre est en train d'installer.
fn clean_abandoned(installed: &str) {
    use std::os::unix::fs::MetadataExt;
    let path = Path::new(installed);
    let (Some(parent), Some(app)) = (path.parent(), path.file_name()) else {
        return;
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
        let staged =
            release::is_staged(&entry.file_name().to_string_lossy(), &app.to_string_lossy());
        if staged
            && entry
                .metadata()
                .is_ok_and(|m| m.is_dir() && now - m.ctime() > 3600)
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn prepare_in(
    request: Request,
    staged: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(Step),
) -> Result<(), String> {
    let mut work = Workspace::new()?;
    let url = release::dmg_url(app_of(request.bundle_id), request.name, request.version);
    let dmg = work.dir.join("app.dmg");
    progress(Step::Download(0));
    receive(&url, &dmg, size(&url)?, cancel, progress)?;

    progress(Step::Verification);
    let mount = work.dir.join("dmg");
    work.mounted = run(Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-quiet",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(&dmg));
    if !work.mounted {
        return Err("Le fichier reçu est illisible. Réessayez.".into());
    }
    let source = mount.join(format!("{}.app", request.name));
    let _ = fs::remove_dir_all(staged);
    if let Some(parent) = staged.parent() {
        fs::create_dir_all(parent).map_err(|_| cannot_write())?;
    }
    if !run(Command::new("/usr/bin/ditto").arg(&source).arg(staged)) {
        return Err(cannot_write());
    }
    // La copie, pas l'original : c'est elle qui sera lancée.
    verify(staged, request.bundle_id, request.version)?;
    if cancel.load(Ordering::SeqCst) {
        return Err(CANCELLED.into());
    }
    Ok(())
}

fn cannot_write() -> String {
    "Impossible d'écrire dans le dossier de l'app. Remplacez-la à la main depuis le Finder.".into()
}

fn receive(
    url: &str,
    file: &Path,
    size: u64,
    cancel: &AtomicBool,
    progress: &dyn Fn(Step),
) -> Result<(), String> {
    let mut child = curl()
        .arg("--output")
        .arg(file)
        .arg(url)
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    loop {
        if cancel.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CANCELLED.into());
        }
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => return Err(OFFLINE.to_owned()),
            None => {}
        }
        let received = fs::metadata(file).map_or(0, |m| m.len());
        if let Some(percent) = (received * 100).checked_div(size) {
            progress(Step::Download(percent.min(100) as u32));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Signée par SKStudio, pour cette app, intacte, et à la version annoncée.
fn verify(app: &Path, bundle_id: &str, version: Version) -> Result<(), String> {
    let signed = run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep", "-R"])
        .arg(release::requirement(bundle_id))
        .arg(app));
    if !signed {
        return Err("La signature n'est pas celle de SKStudio : rien n'a été installé.".into());
    }
    if plist(app, "CFBundleShortVersionString").as_deref() != Some(&release::text(version)) {
        return Err(
            "Le fichier reçu n'est pas la version annoncée : rien n'a été installé.".into(),
        );
    }
    Ok(())
}

fn plist(app: &Path, key: &str) -> Option<String> {
    let output = Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Met en place la version préparée d'une *autre* app, après l'avoir fait quitter.
pub fn install(installed: &str, bundle_id: &str) -> Result<(), String> {
    if !quit(bundle_id) {
        discard(installed);
        return Err("L'app ne s'est pas fermée. Quittez-la, puis réessayez.".into());
    }
    if run(Command::new("/bin/sh").args(["-c", &release::swap_script(installed)])) {
        Ok(())
    } else {
        discard(installed);
        Err(cannot_write())
    }
}

/// Demande à l'app de quitter, comme ⌘Q : elle garde ce qui était en cours. Seulement
/// dans cette session du Mac. Faux si elle tourne encore au bout de 10 s.
fn quit(bundle_id: &str) -> bool {
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str(bundle_id),
    );
    let pids: Vec<i32> = running
        .iter()
        .map(|app| {
            app.terminate();
            app.processIdentifier()
        })
        .filter(|pid| *pid > 0)
        .collect();
    let alive = |pid: &i32| run(Command::new("/bin/kill").args(["-0", &pid.to_string()]));
    for _ in 0..50 {
        if !pids.iter().any(alive) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    !pids.iter().any(alive)
}

/// Lance le script qui remplacera l'app en cours par la version préparée, une fois
/// qu'elle aura quitté. L'appelant quitte juste après.
pub fn replace_self(installed: &str, url: Option<&str>) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    Command::new("/bin/sh")
        .args([
            "-c",
            &release::replace_self_script(std::process::id(), installed, url),
        ])
        // `open` transmet l'environnement : pas de deuxième essai d'installation.
        .env_remove("OFA_DEV_BUILD")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Télécharge pour de vrai une version publiée, dans un dossier temporaire :
    /// `cargo test -p toolbox-kit -- --ignored --nocapture`.
    #[test]
    #[ignore = "réseau"]
    fn a_published_version_is_downloaded_and_verified() {
        let dir = std::env::temp_dir().join(format!("tk-telechargement-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("NFF.app").to_string_lossy().into_owned();
        let staged = PathBuf::from(release::staged_path(&installed));
        let never = AtomicBool::new(false);
        let request = |bundle_id, version| Request {
            bundle_id,
            name: "NFF",
            version,
            installed: &installed,
        };
        let version = latest("nff").unwrap().unwrap();
        println!("dernière version : {}", release::text(version));
        assert_eq!(latest("inconnue").unwrap(), None);
        assert!(is_ready("nff", "NFF", version));

        prepare(request("com.skstudio.nff", version), &never, &|_| {}).unwrap();
        // Une autre app, une autre version, une app modifiée : refusées.
        assert!(verify(&staged, "com.skstudio.nfp", version).is_err());
        assert!(verify(&staged, "com.skstudio.nff", (9, 9, 9)).is_err());
        let program = staged.join("Contents/MacOS/nff");
        let original = fs::read(&program).unwrap();
        fs::write(staged.join("Contents/Resources/ajout.txt"), "x").unwrap();
        assert!(verify(&staged, "com.skstudio.nff", version).is_err());
        fs::remove_file(staged.join("Contents/Resources/ajout.txt")).unwrap();
        let mut changed = original.clone();
        let middle = changed.len() / 2;
        changed[middle] ^= 1;
        fs::write(&program, changed).unwrap();
        assert!(verify(&staged, "com.skstudio.nff", version).is_err());
        fs::write(&program, original).unwrap();
        verify(&staged, "com.skstudio.nff", version).unwrap();

        // Version jamais publiée, puis annulation : rien ne reste.
        let error = prepare(request("com.skstudio.nff", (99, 0, 0)), &never, &|_| {}).unwrap_err();
        println!("absente : {error}");
        assert!(!staged.exists());
        let stop = AtomicBool::new(true);
        let error = prepare(request("com.skstudio.nff", version), &stop, &|_| {}).unwrap_err();
        assert_eq!(error, CANCELLED);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}
