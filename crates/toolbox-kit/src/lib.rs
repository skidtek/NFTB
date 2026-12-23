//! Code macOS partagé par les apps de la boîte à outils SKStudio.
//!
//! Rien de propre à une app ici : barre des menus, Réglages, lancement à
//! l'ouverture de session, sons, couleurs.

#[cfg(target_os = "macos")]
pub mod accent;
#[cfg(target_os = "macos")]
pub mod accessibility;
#[cfg(target_os = "macos")]
pub mod appearance;
#[cfg(target_os = "macos")]
pub mod color;
#[cfg(target_os = "macos")]
pub mod diagnostic;
/// Pur Rust : testé partout.
pub mod diagnostic_text;
#[cfg(target_os = "macos")]
pub mod dialogs;
/// Télécharge et vérifie une version publiée (hors du thread principal).
#[cfg(target_os = "macos")]
pub mod download;
#[cfg(target_os = "macos")]
pub mod floating_panel;
#[cfg(target_os = "macos")]
pub mod global_shortcut;
#[cfg(target_os = "macos")]
pub mod horizontal_scroll;
#[cfg(target_os = "macos")]
pub mod hotkey;
#[cfg(target_os = "macos")]
pub mod login_item;
#[cfg(target_os = "macos")]
pub mod main_menu;
#[cfg(target_os = "macos")]
pub mod menu_bar;
#[cfg(target_os = "macos")]
pub mod quick_look;
/// Pur Rust : testé partout.
pub mod release;
/// Pur Rust : testé partout.
pub mod release_notes;
#[cfg(target_os = "macos")]
pub mod screen_overlay;
#[cfg(target_os = "macos")]
pub mod settings_window;
#[cfg(target_os = "macos")]
pub mod shortcut_recorder;
/// Pur Rust : testé partout.
pub mod shortcut_registry;
#[cfg(target_os = "macos")]
pub mod sounds;
#[cfg(target_os = "macos")]
pub mod system;
#[cfg(target_os = "macos")]
pub mod toast;
#[cfg(target_os = "macos")]
pub mod toolbox;
#[cfg(target_os = "macos")]
pub mod updates;
#[cfg(target_os = "macos")]
pub mod whats_new;
