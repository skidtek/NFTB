//! Actions pilotables par URL `nfp://…` (contrat du lanceur).

use crate::URL_SCHEME;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// `nfp://open` : ouvre le panneau d'historique.
    Open,
    /// `nfp://pause` : met la capture en pause jusqu'à reprise ;
    /// `nfp://pause?minutes=15` : pour 15 minutes (1 à 1 440).
    Pause { minutes: Option<i64> },
    /// `nfp://resume` : reprend la capture.
    Resume,
    /// `nfp://settings` : ouvre les Réglages.
    Settings,
}

impl Command {
    /// Lit une URL `nfp://action` ; `None` si le schéma ou l'action est inconnu.
    pub fn parse(url: &str) -> Option<Self> {
        let (scheme, rest) = url.split_once("://")?;
        if !scheme.eq_ignore_ascii_case(URL_SCHEME) {
            return None;
        }
        let action = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
        match action.as_str() {
            "open" => Some(Self::Open),
            "pause" => Some(Self::Pause {
                minutes: query_minutes(rest),
            }),
            "resume" => Some(Self::Resume),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }
}

/// Valeur de `minutes=` dans la requête, si elle est entre 1 et 1 440 (24 h).
fn query_minutes(rest: &str) -> Option<i64> {
    let query = rest.split_once('?')?.1.split('#').next()?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| key.eq_ignore_ascii_case("minutes"))
        .and_then(|(_, value)| value.parse::<i64>().ok())
        .filter(|m| (1..=1_440).contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_actions() {
        assert_eq!(Command::parse("nfp://open"), Some(Command::Open));
        assert_eq!(
            Command::parse("nfp://pause"),
            Some(Command::Pause { minutes: None })
        );
        assert_eq!(
            Command::parse("nfp://pause?minutes=30"),
            Some(Command::Pause { minutes: Some(30) })
        );
        // Durée absurde : pause jusqu'à reprise, plutôt que rien.
        assert_eq!(
            Command::parse("nfp://pause?minutes=0"),
            Some(Command::Pause { minutes: None })
        );
        assert_eq!(Command::parse("NFP://Resume/"), Some(Command::Resume));
        assert_eq!(
            Command::parse("nfp://settings?from=launcher"),
            Some(Command::Settings)
        );
    }

    #[test]
    fn rejects_unknown_urls() {
        assert_eq!(Command::parse("nfp://wipe"), None);
        assert_eq!(Command::parse("nfm://open"), None);
        assert_eq!(Command::parse("open"), None);
    }
}
