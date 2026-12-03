//! Actions pilotables par URL `nff://…` (contrat du lanceur).

use crate::URL_SCHEME;
use crate::mode::Mode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// `nff://capture/area`, `nff://color`… : lance un mode.
    Run(Mode),
    /// `nff://settings`.
    Settings,
    /// `nff://history` : la fenêtre Historique.
    History,
    /// `nff://colors` : palettes et contraste.
    Colors,
}

impl Command {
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
            "settings" => return Some(Self::Settings),
            "history" => return Some(Self::History),
            "colors" => return Some(Self::Colors),
            _ => {}
        }
        Mode::ALL
            .into_iter()
            .find(|m| m.action() == action)
            .map(Self::Run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modes_and_settings() {
        assert_eq!(
            Command::parse("nff://capture/area"),
            Some(Command::Run(Mode::Area))
        );
        assert_eq!(
            Command::parse("NFF://Color/"),
            Some(Command::Run(Mode::Color))
        );
        assert_eq!(Command::parse("nff://bar"), Some(Command::Run(Mode::Bar)));
        assert_eq!(
            Command::parse("nff://settings?from=ofa"),
            Some(Command::Settings)
        );
        assert_eq!(Command::parse("nff://history"), Some(Command::History));
        assert_eq!(Command::parse("nff://colors/"), Some(Command::Colors));
        assert_eq!(Command::parse("nff://capture"), None);
        assert_eq!(Command::parse("nfp://color"), None);
    }
}
