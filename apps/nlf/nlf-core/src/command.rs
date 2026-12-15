//! Pilotage par URL : `nlf://panel`, `nlf://start`, `nlf://settings`…
//!
//! Aucune URL n'annule ni n'efface : n'importe quelle page web peut en ouvrir une,
//! elle ne doit pas pouvoir faire perdre une session.

use crate::URL_SCHEME;

/// Une commande reçue par URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Panel,
    Start,
    Pause,
    Toggle,
    Extend,
    Skip,
    Settings,
}

impl Command {
    /// Lit une URL `nlf://…` ; `None` si elle n'est pas pour NLF ou inconnue.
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
        Some(match action.as_str() {
            "panel" | "" => Self::Panel,
            "start" => Self::Start,
            "pause" => Self::Pause,
            "toggle" => Self::Toggle,
            "extend" => Self::Extend,
            "skip" => Self::Skip,
            "settings" => Self::Settings,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_urls() {
        assert_eq!(Command::parse("nlf://panel"), Some(Command::Panel));
        assert_eq!(Command::parse("NLF://Start/"), Some(Command::Start));
        assert_eq!(Command::parse("nlf://extend?x=1"), Some(Command::Extend));
        assert_eq!(Command::parse("nls://settings"), None);
    }

    #[test]
    fn nothing_destructive_by_url() {
        for action in ["cancel", "restart", "delete", "quit"] {
            assert_eq!(Command::parse(&format!("nlf://{action}")), None);
        }
    }
}
