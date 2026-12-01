//! Actions pilotables par URL `nfm://…` (contrat du lanceur).

use crate::URL_SCHEME;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// `nfm://settings`
    Settings,
    /// `nfm://test-alert`
    TestAlert,
    /// `nfm://join-next`
    JoinNext,
}

impl Command {
    /// Lit une URL `nfm://action` ; `None` si le schéma ou l'action est inconnu.
    pub fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.split_once("://")?;
        if !scheme.eq_ignore_ascii_case(URL_SCHEME) {
            return None;
        }
        let action = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
        match action.as_str() {
            "settings" => Some(Self::Settings),
            "test-alert" => Some(Self::TestAlert),
            "join-next" => Some(Self::JoinNext),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_actions() {
        assert_eq!(Command::parse("nfm://settings"), Some(Command::Settings));
        assert_eq!(Command::parse("nfm://test-alert"), Some(Command::TestAlert));
        assert_eq!(Command::parse("NFM://Join-Next/"), Some(Command::JoinNext));
        assert_eq!(
            Command::parse("nfm://test-alert?from=launcher"),
            Some(Command::TestAlert)
        );
    }

    #[test]
    fn rejects_unknown_urls() {
        assert_eq!(Command::parse("nfm://delete-everything"), None);
        assert_eq!(Command::parse("https://settings"), None);
        assert_eq!(Command::parse("settings"), None);
    }
}
