//! Logique métier de NFM, en Rust pur : aucun framework Apple, compile sur Linux.

pub mod agenda;
pub mod command;
pub mod label;
pub mod link;
pub mod meeting;
pub mod scheduler;
pub mod settings;

pub use agenda::{Agenda, Filter};
pub use command::Command;
pub use link::{Service, VideoLink};
pub use meeting::{Meeting, Rgb, TextColor, Timestamp};
pub use scheduler::{Scheduler, Snooze};
pub use settings::{CalendarOverride, Settings};

/// Nom affiché de l'app.
pub const APP_NAME: &str = "NFM";

/// Nom complet, en titre des Réglages.
pub const FULL_NAME: &str = "Never Forget Meeting";

/// Identifiant de bundle, dans l'espace commun `com.skstudio.*`.
pub const BUNDLE_ID: &str = "com.skstudio.nfm";

/// Schéma d'URL utilisé par le lanceur pour piloter NFM.
pub const URL_SCHEME: &str = "nfm";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_id_lives_in_the_skstudio_namespace() {
        assert!(BUNDLE_ID.starts_with("com.skstudio."));
        assert!(BUNDLE_ID.ends_with(&APP_NAME.to_lowercase()));
    }

    #[test]
    fn url_scheme_matches_app_name() {
        assert_eq!(URL_SCHEME, APP_NAME.to_lowercase());
    }
}
