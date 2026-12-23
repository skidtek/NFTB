//! Versions publiées sur GitHub : quel tag, quel fichier, quelle signature, et comment
//! remplacer l'app. Pur Rust, testé partout ; le réseau est dans `updates`.
//!
//! Chaque app est indépendante : ses tags `<app>-vX.Y.Z`, son DMG. Rien ici ne lit la
//! version d'une autre app.

use crate::release_notes::parse_version;

/// Dépôt public des apps.
pub const REPOSITORY: &str = "skidtek/NFTB";

/// Empreinte du certificat « SKStudio Dev », celui des apps téléchargeables
/// (`scripts/release.sh`). Une app signée par quelqu'un d'autre n'est jamais installée.
/// En changer demandera une version intermédiaire qui accepte les deux.
const CERTIFICATE: &str = "81cdcbb2612737ee801351911c279872205412e7";

pub type Version = (u32, u32, u32);

pub fn text(version: Version) -> String {
    format!("{}.{}.{}", version.0, version.1, version.2)
}

/// Adresse qui liste les tags d'une seule app (`None` : ceux de toutes, pour OFA).
pub fn tags_url(app: Option<&str>) -> String {
    let prefix = app.map(|a| format!("{a}-v")).unwrap_or_default();
    format!("https://api.github.com/repos/{REPOSITORY}/git/matching-refs/tags/{prefix}")
}

/// La version la plus récente de `app` dans la réponse de GitHub. Une préversion
/// (`-beta`) et les tags d'une autre app sont ignorés.
pub fn latest(response: &str, app: &str) -> Option<Version> {
    response
        .split("\"refs/tags/")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter_map(|tag| tag.strip_prefix(app)?.strip_prefix("-v"))
        .filter(|v| v.split('.').count() == 3 && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .filter_map(parse_version)
        .max()
}

/// Le DMG d'une version (`scripts/release.sh`).
pub fn dmg_url(app: &str, name: &str, version: Version) -> String {
    let v = text(version);
    format!("https://github.com/{REPOSITORY}/releases/download/{app}-v{v}/{name}-{v}.dmg")
}

/// Page de la version, pour la télécharger soi-même.
pub fn page_url(app: &str, version: Version) -> String {
    format!(
        "https://github.com/{REPOSITORY}/releases/tag/{app}-v{}",
        text(version)
    )
}

/// Exigence de signature (`codesign -R`) : cette app, et ce certificat.
pub fn requirement(bundle_id: &str) -> String {
    format!("=identifier \"{bundle_id}\" and certificate root = H\"{CERTIFICATE}\"")
}

/// L'app peut-elle se remplacer là où elle est ? Sinon, ce qu'il faut faire.
pub fn place_problem(path: &str) -> Option<&'static str> {
    if path.contains("/AppTranslocation/") || path.starts_with("/Volumes/") {
        Some(
            "Glissez d'abord l'app dans votre dossier Applications, puis ouvrez-la depuis ce dossier.",
        )
    } else if path.contains("/target/release/")
        || path.contains("/target/debug/")
        || path.contains("/.Trash/")
    {
        Some("Cette copie n'est pas celle installée : ouvrez l'app du dossier Applications.")
    } else {
        None
    }
}

/// Où préparer la nouvelle app : à côté de l'ancienne, donc sur le même volume (un
/// simple renommage l'échange). Ce nom ne finit pas par `.app` : macOS n'y voit pas
/// une deuxième copie.
/// Un nom par processus : OFA et l'app elle-même peuvent préparer la même mise à jour
/// au même moment, sans effacer le travail de l'autre.
pub fn staged_path(installed: &str) -> String {
    format!("{installed}{STAGED}{}", std::process::id())
}

const STAGED: &str = ".new-";

/// `file` est-il une version préparée de l'app `app` (`NFF.app`), par ce processus ou
/// un autre ?
pub fn is_staged(file: &str, app: &str) -> bool {
    file.strip_prefix(app)
        .and_then(|rest| rest.strip_prefix(STAGED))
        .is_some_and(|pid| !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()))
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Échange `installed` et la version préparée. Si le renommage échoue, l'ancienne
/// revient : il reste toujours une app en place.
pub fn swap_script(installed: &str) -> String {
    let (dest, new, old) = (
        quote(installed),
        quote(&staged_path(installed)),
        quote(&format!("{installed}.old")),
    );
    format!(
        "rm -rf {old}; if [ -e {dest} ]; then mv {dest} {old} || exit 1; fi; \
         if mv {new} {dest}; then rm -rf {old}; else [ -e {old} ] && mv {old} {dest}; exit 1; fi"
    )
}

/// Script détaché qui attend la fin de *ce* processus (30 s au plus), échange l'app et
/// la rouvre, avec `url` s'il y en a une (ex. `ofa://window`).
pub fn replace_self_script(pid: u32, installed: &str, url: Option<&str>) -> String {
    let dest = quote(installed);
    let url = url.map(|u| format!(" {}", quote(u))).unwrap_or_default();
    format!(
        "n=0; while kill -0 {pid} 2>/dev/null; do if [ $n -ge 150 ]; then rm -rf {}; exit 1; fi; \
         n=$((n+1)); sleep 0.2; done; ({}); open -a {dest}{url}",
        quote(&staged_path(installed)),
        swap_script(installed)
    )
}

/// Faut-il vérifier ? Une fois par jour ; une horloge reculée ne bloque rien.
pub fn is_due(last: Option<i64>, now: i64) -> bool {
    last.is_none_or(|last| last > now || now - last >= 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESPONSE: &str = r#"[
  { "ref": "refs/tags/nff-v0.9.1", "url": "https://api.github.com/x/git/refs/tags/nff-v0.9.1" },
  { "ref": "refs/tags/nff-v0.10.0" },
  { "ref": "refs/tags/nff-v0.11.0-beta" },
  { "ref": "refs/tags/nfp-v2.0.0" }
]"#;

    #[test]
    fn each_app_only_sees_its_own_versions() {
        assert_eq!(latest(RESPONSE, "nff"), Some((0, 10, 0)));
        assert_eq!(latest(RESPONSE, "nfp"), Some((2, 0, 0)));
        assert_eq!(latest(RESPONSE, "nfm"), None);
        assert_eq!(latest(RESPONSE, "nf"), None);
        assert_eq!(latest("", "nff"), None);
        assert!(tags_url(Some("nff")).ends_with("/matching-refs/tags/nff-v"));
        assert!(tags_url(None).ends_with("/matching-refs/tags/"));
    }

    #[test]
    fn addresses_match_the_release_script() {
        assert_eq!(
            dmg_url("nff", "NFF", (0, 7, 0)),
            "https://github.com/skidtek/NFTB/releases/download/nff-v0.7.0/NFF-0.7.0.dmg"
        );
        assert!(page_url("nff", (0, 7, 0)).ends_with("/releases/tag/nff-v0.7.0"));
        assert!(requirement("com.skstudio.nff").starts_with("=identifier \"com.skstudio.nff\""));
    }

    #[test]
    fn only_an_installed_copy_replaces_itself() {
        assert!(place_problem("/Applications/NFF.app").is_none());
        assert!(place_problem("/Users/x/Applications/NFF.app").is_none());
        for path in [
            "/Volumes/NFF/NFF.app",
            "/private/var/folders/a/T/AppTranslocation/B/d/NFF.app",
            "/Users/x/Toolbox/target/release/NFF.app",
            "/Users/x/.Trash/NFF.app",
        ] {
            assert!(place_problem(path).is_some(), "{path}");
        }
    }

    #[test]
    fn each_process_prepares_its_own_copy() {
        let staged = staged_path("/Applications/NFF.app");
        let file = staged.strip_prefix("/Applications/").unwrap();
        assert!(is_staged(file, "NFF.app"));
        assert!(!staged.ends_with(".app"));
        for other in [
            "NFF.app",
            "NFF.app.new",
            "NFF.app.new-",
            "NFF.app.new-x",
            "NFP.app.new-1",
        ] {
            assert!(!is_staged(other, "NFF.app"), "{other}");
        }
    }

    #[test]
    fn one_check_a_day() {
        assert!(is_due(None, 0));
        assert!(!is_due(Some(1000), 1000 + 86_399));
        assert!(is_due(Some(1000), 1000 + 86_400));
        assert!(is_due(Some(5000), 1000));
    }

    /// Le script d'échange, pour de vrai, sur de faux dossiers.
    #[test]
    fn swapping_replaces_or_restores() {
        let root = std::env::temp_dir().join(format!("tk-échange d'essai-{}", std::process::id()));
        let app = root.join("NFX.app");
        let new = std::path::PathBuf::from(staged_path(&app.to_string_lossy()));
        let run = || {
            std::process::Command::new("/bin/sh")
                .args(["-c", &swap_script(&app.to_string_lossy())])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        };
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(app.join("v"), "1").unwrap();
        std::fs::write(new.join("v"), "2").unwrap();
        assert!(run());
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "2");
        // Plus rien de préparé : l'échange échoue, l'app reste.
        assert!(!run());
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "2");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
