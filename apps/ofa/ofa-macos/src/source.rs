//! Ce que disent le dépôt local et les apps installées, pour la détection des
//! mises à jour (spec : « Détection des mises à jour », source 1). Aucun réseau :
//! seulement des fichiers et `git` en lecture.

use std::path::{Path, PathBuf};
use std::process::Command;

use objc2_foundation::{NSString, NSUserDefaults};
use ofa_core::Tool;
use ofa_core::build;
use ofa_core::github::Origin;
use ofa_core::state::{Entry, ToolState};
use ofa_core::update::{self, Card, Installed, SOURCE_COMMIT_KEY, Source, Version};

/// Réglage `sourceFolder` (spec, onglet Mises à jour).
const SOURCE_FOLDER_KEY: &str = "sourceFolder";

/// Dossier du dépôt : réglé, sinon `~/Developer/Toolbox`.
pub fn folder() -> PathBuf {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str(SOURCE_FOLDER_KEY))
        .map(|s| PathBuf::from(s.to_string()))
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("Developer/Toolbox")
        })
}

/// Choisit le dossier source (`None` : retour au dossier par défaut).
pub fn set_folder(path: Option<&str>) {
    let defaults = NSUserDefaults::standardUserDefaults();
    let key = NSString::from_str(SOURCE_FOLDER_KEY);
    match path {
        // SAFETY: un NSString est une valeur de property list valide.
        Some(path) => unsafe {
            defaults.setObject_forKey(Some(&NSString::from_str(path)), &key);
        },
        None => defaults.removeObjectForKey(&key),
    }
}

/// Le dossier est un clone de NFTB : `git pull` y récupère les versions publiées.
pub fn can_pull(folder: &Path) -> bool {
    git(folder, &["remote", "get-url", "origin"])
        .is_some_and(|url| ofa_core::github::is_public_remote(&url))
}

/// Branche du dossier source (`HEAD` s'il n'est sur aucune) ; `None` hors dépôt git.
pub fn branch(folder: &Path) -> Option<String> {
    git(folder, &["rev-parse", "--abbrev-ref", "HEAD"])
}

/// Ce qu'OFA compare et compile : la branche main si elle existe (le dossier peut
/// être sur une branche de travail), sinon ce qui est extrait.
fn release_ref(folder: &Path) -> &'static str {
    let main = build::RELEASE_BRANCH;
    if git(folder, &["rev-parse", "--verify", "--quiet", main]).is_some() {
        main
    } else {
        "HEAD"
    }
}

/// Le dossier contient-il bien la boîte à outils ?
pub fn folder_is_valid(folder: &Path) -> bool {
    folder.join("scripts/bundle.sh").is_file()
}

fn git(folder: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

/// Version et commit de l'app installée, lus dans son Info.plist.
///
/// Lu sur le disque à chaque fois (plutil) : NSBundle garde l'Info.plist en
/// cache pendant toute la vie d'OFA, et une app tout juste remplacée par une
/// mise à jour garderait son ancienne version à l'écran.
pub fn installed(tool: &Tool) -> Installed {
    let Some(url) = crate::tools::app_url(tool.bundle_id) else {
        return Installed::default();
    };
    let Some(path) = url.path().map(|p| p.to_string()) else {
        return Installed::default();
    };
    let plist = format!("{path}/Contents/Info.plist");
    let text = |key: &str| {
        let output = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-", &plist])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    Installed {
        version: text("CFBundleShortVersionString").and_then(|v| Version::parse(&v)),
        commit: text(SOURCE_COMMIT_KEY).filter(|c| !c.is_empty()),
    }
}

/// Ce que le dépôt a pour cet outil, comparé au commit de l'app installée.
pub fn source(folder: &Path, tool: &Tool, installed_commit: Option<&str>) -> Source {
    let published = crate::github::published()
        .get(&tool.initials.to_lowercase())
        .copied();
    // Téléchargement : seul compte ce qui est publié, le dossier source n'est pas lu.
    if crate::github::origin() == Origin::Download {
        return Source {
            published,
            can_fetch: true,
            ..Source::default()
        };
    }
    let app = tool.folder();
    let toml = folder
        .join(&app)
        .join(tool.initials.to_lowercase())
        .join("Cargo.toml");
    let release = release_ref(folder);
    // La version annoncée est celle de main, même si une autre branche est extraite.
    let rel_toml = format!("{app}/{}/Cargo.toml", tool.initials.to_lowercase());
    let version = git(folder, &["show", &format!("{release}:{rel_toml}")])
        .or_else(|| std::fs::read_to_string(toml).ok())
        .and_then(|t| update::cargo_version(&t));
    let changes = installed_commit.and_then(|commit| {
        let range = format!("{commit}..{release}");
        // Cette app seulement : une correction du code partagé ne met pas à jour
        // toutes les autres.
        let args = ["rev-list", "--count", range.as_str(), "--", app.as_str()];
        git(folder, &args)?.parse().ok()
    });
    let last_change = git(
        folder,
        &["log", "-1", "--format=%ct", release, "--", app.as_str()],
    )
    .and_then(|t| t.parse().ok());
    Source {
        version,
        changes,
        last_change,
        can_fetch: published.is_some() && can_pull(folder),
        published,
    }
}

/// Toutes les cartes de la fenêtre, d'après l'état des outils.
pub fn cards(entries: &[Entry]) -> Vec<Card> {
    let folder = folder();
    entries
        .iter()
        .map(|entry| card(&folder, entry.tool, entry.state))
        .collect()
}

fn card(folder: &Path, tool: &'static Tool, state: ToolState) -> Card {
    let installed = installed(tool);
    let source = source(folder, tool, installed.commit.as_deref());
    Card::new(tool, state, installed, source)
}

/// OFA lui-même (pour le bandeau « One For All x.y est disponible »).
pub fn self_card() -> Card {
    card(&folder(), &ofa_core::SELF_TOOL, ToolState::Running)
}
