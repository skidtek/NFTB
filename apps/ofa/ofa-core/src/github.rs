//! Versions publiées sur GitHub (spec : « Détection des mises à jour », source 2) :
//! lecture des tags, fréquence des vérifications. Le réseau est dans `ofa-macos`.

use std::collections::BTreeMap;

use crate::catalog::SOURCE_URL;
use crate::update::Version;

/// La version la plus récente de chaque outil (clé : sigle en minuscules).
pub type Published = BTreeMap<String, Version>;

/// Lit la liste des tags (réponse de GitHub, ou `git ls-remote`) : tout ce qui suit
/// `refs/tags/`. Un tag qui ne suit pas `<app>-vX.Y.Z` est ignoré.
pub fn parse_tags(output: &str) -> Published {
    let mut published = Published::new();
    for rest in output.split("refs/tags/").skip(1) {
        let tag = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '^'))
            .next()
            .unwrap_or_default();
        let Some((app, version)) = tag.split_once("-v") else {
            continue;
        };
        // Une préversion (`-beta`) n'est pas une version publiée.
        if version.contains(['-', '+']) {
            continue;
        }
        if let Some(version) = Version::parse(version) {
            let best = published.entry(app.to_owned()).or_insert(version);
            *best = (*best).max(version);
        }
    }
    published
}

/// Forme mémorisée : `nfm=0.1.0,nfp=0.2.0`.
pub fn encode(published: &Published) -> String {
    published
        .iter()
        .map(|(app, version)| format!("{app}={version}"))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn decode(text: &str) -> Published {
    text.split(',')
        .filter_map(|item| {
            let (app, version) = item.split_once('=')?;
            Some((app.to_owned(), Version::parse(version)?))
        })
        .collect()
}

/// Ce dépôt distant est-il celui de NFTB (https) ? Sinon, pas de `git pull` : ce
/// serait un autre historique.
pub fn is_public_remote(url: &str) -> bool {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    url.eq_ignore_ascii_case(SOURCE_URL)
}

/// D'où viennent les outils (réglage `installFrom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Origin {
    /// Les apps prêtes à l'emploi, téléchargées une par une.
    #[default]
    Download,
    /// Le dossier source, compilé sur ce Mac.
    Source,
}

impl Origin {
    pub const ALL: [Self; 2] = [Self::Download, Self::Source];

    pub fn code(self) -> &'static str {
        match self {
            Self::Download => "download",
            Self::Source => "source",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Download => "GitHub, apps prêtes à l'emploi",
            Self::Source => "Le code source, compilé sur ce Mac",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|o| o.code() == code)
            .unwrap_or_default()
    }
}

/// Fréquence des vérifications (réglage `checkInterval`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Interval {
    /// À chaque lancement d'OFA et ouverture de sa fenêtre.
    Opening,
    #[default]
    Daily,
    Weekly,
}

impl Interval {
    pub const ALL: [Self; 3] = [Self::Opening, Self::Daily, Self::Weekly];

    pub fn code(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Opening => "À l'ouverture",
            Self::Daily => "Chaque jour",
            Self::Weekly => "Chaque semaine",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|i| i.code() == code)
            .unwrap_or_default()
    }

    /// Faut-il vérifier maintenant ? `last` : dernière vérification (secondes Unix,
    /// `None` : jamais) ; `opening` : OFA ou sa fenêtre vient de s'ouvrir.
    pub fn is_due(self, last: Option<i64>, now: i64, opening: bool) -> bool {
        const DAY: i64 = 86_400;
        let Some(last) = last else { return true };
        // Une horloge reculée ne doit pas bloquer les vérifications.
        let elapsed = if last > now { i64::MAX } else { now - last };
        match self {
            Self::Opening => opening,
            Self::Daily => elapsed >= DAY,
            Self::Weekly => elapsed >= 7 * DAY,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_tag_of_each_tool_is_kept() {
        let output = "aaa\trefs/tags/nfm-v0.1.0\nbbb\trefs/tags/nfm-v0.10.0\nccc\trefs/tags/nfm-v0.9.0\nddd\trefs/tags/nfp-v0.2.0^{}\neee\trefs/tags/nfp-v1.0.0-beta\nfff\trefs/tags/autre\nn'importe quoi\n";
        let published = parse_tags(output);
        assert_eq!(published.get("nfm"), Some(&Version(0, 10, 0)));
        assert_eq!(published.get("nfp"), Some(&Version(0, 2, 0)));
        assert_eq!(published.len(), 2);
        assert_eq!(decode(&encode(&published)), published);
        assert!(decode("").is_empty());
    }

    #[test]
    fn only_nftb_can_be_pulled() {
        for url in [
            "https://github.com/skidtek/NFTB.git",
            "https://github.com/skidtek/nftb",
        ] {
            assert!(is_public_remote(url), "{url}");
        }
        for url in [
            "",
            "https://github.com/skidtek/NFTB-prive.git",
            "https://exemple.org/skidtek/NFTB.git",
            "https://github.com/autre/NFTB",
        ] {
            assert!(!is_public_remote(url), "{url}");
        }
    }

    #[test]
    fn checks_follow_the_chosen_interval() {
        let day = 86_400;
        assert!(Interval::Daily.is_due(None, 0, false));
        assert!(!Interval::Daily.is_due(Some(0), day - 1, true));
        assert!(Interval::Daily.is_due(Some(0), day, false));
        assert!(!Interval::Weekly.is_due(Some(0), 6 * day, true));
        assert!(Interval::Weekly.is_due(Some(0), 7 * day, false));
        assert!(Interval::Opening.is_due(Some(0), 1, true));
        assert!(!Interval::Opening.is_due(Some(0), 9 * day, false));
        assert!(
            Interval::Daily.is_due(Some(100), 0, false),
            "horloge reculée"
        );
        for interval in Interval::ALL {
            assert_eq!(Interval::from_code(interval.code()), interval);
        }
        assert_eq!(Interval::from_code("?"), Interval::Daily);
    }
}
