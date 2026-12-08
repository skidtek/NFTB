//! Logique métier de NCB — Never a Crowded Bar. Rust pur : aucun framework
//! Apple, compile sur Linux.

pub mod command;
pub mod geometry;
pub mod inventory;

pub use command::Command;
pub use geometry::Rect;
pub use inventory::{Icon, IconKey, Place, RawItem, Screen, StatusWindow};

/// Sigle de l'app.
pub const APP_NAME: &str = "NCB";

/// Nom complet, en en-tête du menu et en titre des Réglages.
pub const FULL_NAME: &str = "Never a Crowded Bar";

/// Identifiant de bundle, dans l'espace commun `com.skstudio.*`.
pub const BUNDLE_ID: &str = "com.skstudio.ncb";

/// Schéma d'URL utilisé par OFA pour piloter NCB.
pub const URL_SCHEME: &str = "ncb";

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
