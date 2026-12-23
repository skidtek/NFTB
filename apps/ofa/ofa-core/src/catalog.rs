//! Catalogue des outils de la boîte à outils SKStudio, compilé dans OFA.
//! Un nouvel outil y est ajouté quand sa spec est prête (décision du 29/11/2026).

/// Où lire le code source des outils : le dépôt public NFTB (Never Forget Toolbox).
pub const SOURCE_URL: &str = "https://github.com/skidtek/NFTB";

/// Un outil de la boîte à outils.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tool {
    /// Identifiant de bundle (`com.skstudio.<sigle>`).
    pub bundle_id: &'static str,
    /// Sigle : nom du bundle, de l'exécutable et du dossier `apps/<sigle>`.
    pub initials: &'static str,
    pub full_name: &'static str,
    pub summary: &'static str,
    /// Schéma d'URL de pilotage (`nfp://…`).
    pub scheme: &'static str,
    /// A au moins une version publiée sur GitHub. Sert tant que rien n'a été vérifié ;
    /// à passer à vrai avec la première publication.
    pub published: bool,
}

impl Tool {
    /// URL d'une action de l'outil, ex. `nfp://settings`.
    pub fn url(&self, action: &str) -> String {
        format!("{}://{action}", self.scheme)
    }

    /// Dossier de l'outil dans le dépôt : `apps/<sigle>`.
    pub fn folder(&self) -> String {
        format!("apps/{}", self.initials.to_lowercase())
    }

    /// Page de l'outil sur GitHub.
    pub fn source_url(&self) -> String {
        format!("{SOURCE_URL}/tree/main/{}", self.folder())
    }

    /// Commande à lancer dans le dépôt pour compiler et installer l'outil.
    pub fn install_command(&self) -> String {
        format!("make install APP={}", self.initials.to_lowercase())
    }
}

/// Les outils connus, dans l'ordre d'affichage.
pub const CATALOG: [Tool; 6] = [
    Tool {
        bundle_id: "com.skstudio.nfm",
        initials: "NFM",
        full_name: "Never Forget Meeting",
        summary: "Alerte plein écran avant chaque réunion, pour ne jamais en rater une.",
        scheme: "nfm",
        published: true,
    },
    Tool {
        bundle_id: "com.skstudio.nfp",
        initials: "NFP",
        full_name: "Never Forget a Paste",
        summary: "Historique du presse-papiers : retrouver et recoller tout ce qui a été copié.",
        scheme: "nfp",
        published: true,
    },
    Tool {
        bundle_id: "com.skstudio.nff",
        initials: "NFF",
        full_name: "Never Forget a Frame",
        summary: "Captures d'écran annotées, pipette et mesure au pixel, au même endroit.",
        scheme: "nff",
        published: true,
    },
    Tool {
        bundle_id: "com.skstudio.ncb",
        initials: "NCB",
        full_name: "Never a Crowded Bar",
        summary: "Une barre des menus jamais encombrée : les icônes utiles visibles, les autres rangées.",
        scheme: "ncb",
        published: true,
    },
    Tool {
        bundle_id: "com.skstudio.nls",
        initials: "NLS",
        full_name: "Never Lose Stats",
        summary: "L’état du Mac dans la barre des menus, à commencer par un voyant réseau.",
        scheme: "nls",
        published: false,
    },
    Tool {
        bundle_id: "com.skstudio.nlf",
        initials: "NLF",
        full_name: "Never Lose Focus",
        summary: "Un minuteur de focus : chaque session terminée donne un fruit.",
        scheme: "nlf",
        published: true,
    },
];

/// OFA lui-même : pas une carte, mais sa mise à jour s'annonce en bandeau.
pub const SELF_TOOL: Tool = Tool {
    bundle_id: "com.skstudio.ofa",
    initials: "OFA",
    full_name: "One For All",
    summary: "Le lanceur : retrouve, pilote et met à jour les outils de la boîte.",
    scheme: "ofa",
    published: true,
};

/// L'outil d'un identifiant de bundle, s'il est au catalogue.
pub fn find(bundle_id: &str) -> Option<&'static Tool> {
    CATALOG.iter().find(|t| t.bundle_id == bundle_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_follows_the_toolbox_contract() {
        for tool in CATALOG {
            let lower = tool.initials.to_lowercase();
            assert_eq!(tool.bundle_id, format!("com.skstudio.{lower}"));
            assert_eq!(tool.scheme, lower);
            assert!(!tool.full_name.is_empty() && !tool.summary.is_empty());
        }
    }

    #[test]
    fn urls_and_commands() {
        let nfp = find("com.skstudio.nfp").unwrap();
        assert_eq!(nfp.url("settings"), "nfp://settings");
        assert_eq!(nfp.install_command(), "make install APP=nfp");
        assert!(find("com.apple.finder").is_none());
        assert_eq!(nfp.folder(), "apps/nfp");
        assert_eq!(
            nfp.source_url(),
            "https://github.com/skidtek/NFTB/tree/main/apps/nfp"
        );
    }
}
