//! Logique métier de NLF — Never Lose Focus. Rust pur : aucun framework Apple,
//! compile sur Linux. Aucune horloge n'est lue ici : l'heure est toujours reçue.

pub mod clock;
pub mod command;
pub mod format;
pub mod rhythm;
pub mod ruler;
pub mod scene;
pub mod store;
pub mod task;
pub mod timer;

pub use clock::{Now, Wall};
pub use command::Command;
pub use rhythm::{Config, Durations, Rhythm};
pub use scene::{Fruit, Scene, Size};
pub use store::Store;
pub use task::{Step, Task};
pub use timer::{BreakKind, Chime, Event, Outcome, Phase, Session, Timer};

/// Sigle de l'app.
pub const APP_NAME: &str = "NLF";

/// Nom complet, en en-tête des menus et en titre des Réglages.
pub const FULL_NAME: &str = "Never Lose Focus";

/// Identifiant de bundle, dans l'espace commun `com.skstudio.*`.
pub const BUNDLE_ID: &str = "com.skstudio.nlf";

/// Schéma d'URL utilisé par OFA pour piloter NLF.
pub const URL_SCHEME: &str = "nlf";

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
