//! État de chaque outil, tel que le menu d'OFA le montre.

use crate::catalog::{CATALOG, Tool};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Stopped,
    NotInstalled,
}

impl ToolState {
    pub fn new(installed: bool, running: bool) -> Self {
        match (installed, running) {
            // Une app en marche est forcément là, même hors /Applications.
            (_, true) => Self::Running,
            (true, false) => Self::Stopped,
            (false, false) => Self::NotInstalled,
        }
    }

    /// Libellé sous le nom de l'outil.
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "En marche",
            Self::Stopped => "Arrêté",
            Self::NotInstalled => "Non installé",
        }
    }

    pub fn is_installed(self) -> bool {
        self != Self::NotInstalled
    }
}

/// Un outil du catalogue et son état.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub tool: &'static Tool,
    pub state: ToolState,
}

/// État de tout le catalogue, d'après deux questions posées au système.
pub fn snapshot(installed: impl Fn(&str) -> bool, running: impl Fn(&str) -> bool) -> Vec<Entry> {
    CATALOG
        .iter()
        .map(|tool| Entry {
            tool,
            state: ToolState::new(installed(tool.bundle_id), running(tool.bundle_id)),
        })
        .collect()
}

/// Les outils installés (pour le menu), puis ceux « à découvrir ».
pub fn split(entries: &[Entry]) -> (Vec<Entry>, Vec<Entry>) {
    entries.iter().partition(|e| e.state.is_installed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_from_installed_and_running() {
        assert_eq!(ToolState::new(true, true), ToolState::Running);
        assert_eq!(ToolState::new(false, true), ToolState::Running);
        assert_eq!(ToolState::new(true, false), ToolState::Stopped);
        assert_eq!(ToolState::new(false, false), ToolState::NotInstalled);
    }

    #[test]
    fn snapshot_splits_installed_from_undiscovered() {
        let entries = snapshot(|id| id.ends_with("nfm"), |id| id.ends_with("nfm"));
        let (installed, undiscovered) = split(&entries);
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].tool.initials, "NFM");
        assert_eq!(installed[0].state, ToolState::Running);
        assert_eq!(undiscovered[0].tool.initials, "NFP");
        assert_eq!(undiscovered[0].state.label(), "Non installé");
    }
}
