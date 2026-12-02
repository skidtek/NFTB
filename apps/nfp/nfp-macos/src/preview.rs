//! Fichiers d'aperçu Quick Look : Quick Look montre des fichiers, donc chaque
//! élément prévisualisé est écrit dans `~/Library/Caches/com.skstudio.nfp/preview/`.
//! Le dossier est vidé à la fermeture de l'aperçu et au lancement.

use std::fs;
use std::path::PathBuf;

use nfp_core::capture::{file_url_to_path, uti};
use nfp_core::{BUNDLE_ID, Format, Kind};

fn dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Caches").join(BUNDLE_ID).join("preview")
}

/// Efface les fichiers d'aperçu.
pub fn clean() {
    let _ = fs::remove_dir_all(dir());
}

/// Le fichier à montrer pour cet élément : le fichier lui-même pour une copie de
/// fichier, sinon une copie temporaire du meilleur format (image, RTF, HTML, texte).
pub fn file_for(id: i64, kind: Kind, formats: &[Format]) -> Option<PathBuf> {
    let find = |wanted: &str| formats.iter().find(|f| f.uti == wanted);
    if kind == Kind::File {
        return find(uti::FILE_URL)
            .and_then(|f| file_url_to_path(&String::from_utf8_lossy(&f.data)))
            .map(PathBuf::from);
    }
    let choice: &[(&str, &str)] = match kind {
        Kind::Image => &[
            (uti::PNG, "png"),
            (uti::TIFF, "tiff"),
            (uti::JPEG, "jpg"),
            (uti::HEIC, "heic"),
        ],
        Kind::RichText => &[
            (uti::RTF, "rtf"),
            (uti::HTML, "html"),
            (uti::PLAIN_TEXT, "txt"),
        ],
        _ => &[(uti::PLAIN_TEXT, "txt")],
    };
    let (format, extension) = choice
        .iter()
        .find_map(|(wanted, ext)| find(wanted).map(|f| (f, *ext)))?;
    let dir = dir();
    fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{id}.{extension}"));
    fs::write(&path, &format.data).ok()?;
    Some(path)
}
