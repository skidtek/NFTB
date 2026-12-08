//! Pilotage par URL : `ncb://toggle`, `ncb://expand-all`, `ncb://search`,
//! `ncb://settings`.

use crate::URL_SCHEME;

/// Une commande reçue par URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Déplier ou replier la zone Masquée.
    Toggle,
    /// Déplier aussi la zone Toujours masquée.
    ExpandAll,
    /// Rechercher une icône.
    Search,
    /// Ouvrir les Réglages.
    Settings,
}

impl Command {
    /// Lit une URL `ncb://…` ; `None` si elle n'est pas pour NCB ou inconnue.
    pub fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.split_once("://")?;
        if !scheme.eq_ignore_ascii_case(URL_SCHEME) {
            return None;
        }
        let action = rest
            .split(['?', '#'])
            .next()?
            .trim_matches('/')
            .to_ascii_lowercase();
        match action.as_str() {
            "toggle" => Some(Self::Toggle),
            "expand-all" => Some(Self::ExpandAll),
            "search" => Some(Self::Search),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_urls() {
        assert_eq!(Command::parse("ncb://toggle"), Some(Command::Toggle));
        assert_eq!(
            Command::parse("NCB://Expand-All/"),
            Some(Command::ExpandAll)
        );
        assert_eq!(Command::parse("ncb://search?q=x"), Some(Command::Search));
        assert_eq!(Command::parse("ncb://settings"), Some(Command::Settings));
    }

    #[test]
    fn other_urls_are_ignored() {
        assert_eq!(Command::parse("nff://settings"), None);
        assert_eq!(Command::parse("ncb://nothing"), None);
        assert_eq!(Command::parse("settings"), None);
    }
}
