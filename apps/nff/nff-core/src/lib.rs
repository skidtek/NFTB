//! Logique métier de NFF — Never Forget a Frame. Rust pur : aucun framework
//! Apple, compile sur Linux.

pub mod annotate;
pub mod bar_size;
pub mod color;
pub mod command;
pub mod geometry;
pub mod history;
pub mod measure;
pub mod mode;
pub mod output;
pub mod palette;
pub mod stitch;

pub use bar_size::{BarMetrics, BarSize};
pub use command::Command;
pub use mode::{DefaultShortcut, Mode};
pub use output::{AfterCapture, Corner, ExportScale, SaveFolder};

/// Sigle de l'app.
pub const APP_NAME: &str = "NFF";

/// Nom complet, en en-tête du menu et en titre des Réglages.
pub const FULL_NAME: &str = "Never Forget a Frame";

/// Identifiant de bundle, dans l'espace commun `com.skstudio.*`.
pub const BUNDLE_ID: &str = "com.skstudio.nff";

/// Schéma d'URL utilisé par OFA pour piloter NFF.
pub const URL_SCHEME: &str = "nff";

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
