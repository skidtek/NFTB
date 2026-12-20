//! Logique métier de NFP, en Rust pur : aucun framework Apple, compile sur Linux.

pub mod background;
pub mod capture;
pub mod command;
pub mod layout;
pub mod link;
pub mod policy;
pub mod retention;
pub mod secret;
pub mod store;

pub use background::PanelBackground;
pub use capture::{Capture, Format, Kind, SourceApp, Timestamp};
pub use command::Command;
pub use layout::{Bar, BarLayout, Zone};
pub use policy::{Policy, Skip};
pub use retention::{PauseFor, Retention};
pub use secret::LastCopy;
pub use store::{
    Inserted, ItemSummary, LinkPreview, PINBOARD_COLORS, Pinboard, Query, Store, StoreError,
};

/// Nom affiché de l'app.
pub const APP_NAME: &str = "NFP";

/// Nom complet, en titre des Réglages.
pub const FULL_NAME: &str = "Never Forget a Paste";

/// Identifiant de bundle, dans l'espace commun `com.skstudio.*`.
pub const BUNDLE_ID: &str = "com.skstudio.nfp";

/// Schéma d'URL utilisé par le lanceur pour piloter NFP.
pub const URL_SCHEME: &str = "nfp";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_follows_the_toolbox_contract() {
        assert_eq!(
            BUNDLE_ID,
            format!("com.skstudio.{}", APP_NAME.to_lowercase())
        );
        assert_eq!(URL_SCHEME, APP_NAME.to_lowercase());
    }
}
