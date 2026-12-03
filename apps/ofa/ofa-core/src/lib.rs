//! Logique métier d'OFA — One For All, le lanceur de la boîte à outils.
//! Rust pur : aucun framework Apple, compile sur Linux.

pub mod actions;
pub mod build;
pub mod catalog;
pub mod github;
pub mod state;
pub mod update;

pub use actions::Action;
pub use catalog::{CATALOG, SELF_TOOL, SOURCE_URL, Tool};
pub use state::{Entry, ToolState};

/// Sigle de l'app.
pub const APP_NAME: &str = "OFA";

/// Nom complet, en en-tête du menu et en titre des Réglages.
pub const FULL_NAME: &str = "One For All";

/// Identifiant de bundle, dans l'espace commun `com.skstudio.*`.
pub const BUNDLE_ID: &str = "com.skstudio.ofa";

/// Schéma d'URL d'OFA.
pub const URL_SCHEME: &str = "ofa";

/// Ce que demande une URL `ofa://…`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlCommand {
    /// `ofa://window` : la fenêtre One For All.
    Window,
    /// `ofa://settings` : les Réglages d'OFA.
    Settings,
}

impl UrlCommand {
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix("ofa://")?;
        let action = rest.split(['?', '#']).next()?.trim_end_matches('/');
        match action {
            "window" | "" => Some(Self::Window),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_commands() {
        assert_eq!(UrlCommand::parse("ofa://window"), Some(UrlCommand::Window));
        assert_eq!(UrlCommand::parse("ofa://"), Some(UrlCommand::Window));
        assert_eq!(
            UrlCommand::parse("ofa://settings?from=nfm"),
            Some(UrlCommand::Settings)
        );
        assert_eq!(UrlCommand::parse("ofa://nope"), None);
        assert_eq!(UrlCommand::parse("nfm://window"), None);
    }

    #[test]
    fn identity_follows_the_toolbox_contract() {
        assert_eq!(
            BUNDLE_ID,
            format!("com.skstudio.{}", APP_NAME.to_lowercase())
        );
        assert_eq!(URL_SCHEME, APP_NAME.to_lowercase());
    }
}
