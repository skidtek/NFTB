//! Sons d'alerte : sons de macOS et sons de l'utilisateur.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use objc2_app_kit::NSSound;
use objc2_foundation::NSString;

const SYSTEM_SOUNDS: &str = "/System/Library/Sounds";
const EXTENSIONS: [&str; 6] = ["aiff", "aif", "wav", "caf", "mp3", "m4a"];

/// Noms des sons disponibles (sans extension), triés, sans doublons.
/// Sources : `/System/Library/Sounds` et `~/Library/Sounds`.
pub fn available() -> Vec<String> {
    let mut dirs = vec![PathBuf::from(SYSTEM_SOUNDS)];
    if let Some(home) = std::env::var_os("HOME") {
        dirs.push(Path::new(&home).join("Library/Sounds"));
    }
    let names: BTreeSet<String> = dirs.iter().flat_map(|dir| sound_names(dir)).collect();
    names.into_iter().collect()
}

fn sound_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .filter_map(|path| path.file_stem()?.to_str().map(str::to_owned))
        .collect()
}

/// Joue un son par son nom. Faux s'il est introuvable.
pub fn play(name: &str) -> bool {
    NSSound::soundNamed(&NSString::from_str(name)).is_some_and(|sound| {
        sound.stop();
        sound.play()
    })
}
