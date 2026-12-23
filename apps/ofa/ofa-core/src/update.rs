//! Mises à jour des outils : ce que le dépôt local a de plus que l'app installée
//! (spec : « Détection des mises à jour »), et le rangement de la fenêtre.

use std::cmp::Ordering;
use std::fmt;

use crate::catalog::Tool;
use crate::state::ToolState;

/// Clé de l'Info.plist où `scripts/bundle.sh` inscrit le dernier commit compilé.
pub const SOURCE_COMMIT_KEY: &str = "ToolboxSourceCommit";

/// Un numéro de version `X.Y.Z` (les suffixes `-beta…` sont ignorés).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let core = text.trim().trim_start_matches('v');
        let core = core.split(['-', '+']).next()?;
        let mut parts = core.split('.').map(|p| p.parse::<u32>().ok());
        let major = parts.next()??;
        let minor = parts.next().unwrap_or(Some(0))?;
        let patch = parts.next().unwrap_or(Some(0))?;
        parts.next().is_none().then_some(Self(major, minor, patch))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// La version déclarée dans un `Cargo.toml` (section `[package]`).
pub fn cargo_version(toml: &str) -> Option<Version> {
    let mut in_package = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package && let Some(rest) = line.strip_prefix("version") {
            let value = rest.trim_start().strip_prefix('=')?.trim();
            return Version::parse(value.trim_matches('"'));
        }
    }
    None
}

/// Ce que l'on sait de l'app installée.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    pub version: Option<Version>,
    /// Commit inscrit à la compilation (`ToolboxSourceCommit`).
    pub commit: Option<String>,
}

/// Ce que dit le dépôt local.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    pub version: Option<Version>,
    /// Commits de cette app plus récents que celui de l'app installée (`None` :
    /// inconnu — commit absent ou dépôt illisible). Le code partagé ne compte pas :
    /// il lierait les mises à jour des apps entre elles.
    pub changes: Option<u32>,
    /// Date du dernier commit de l'app (secondes Unix), pour le tri.
    pub last_change: Option<i64>,
    /// Version publiée sur GitHub, d'après la dernière vérification.
    pub published: Option<Version>,
    /// OFA peut installer cette version publiée : en la téléchargeant, ou avec
    /// `git pull` si le dossier source est un clone de NFTB.
    pub can_fetch: bool,
}

/// Une mise à jour disponible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Update {
    /// Nouveau numéro de version.
    Version { from: Version, to: Version },
    /// Même numéro, mais du code nouveau.
    Changes(u32),
    /// Version publiée sur GitHub, plus récente que le dossier source.
    Published { from: Version, to: Version },
}

impl Update {
    /// En-tête de la carte : « 0.1.0 → 0.2.0 », ou « 0.1.0 → +3 » (commits).
    pub fn header(&self, installed: Option<Version>) -> String {
        match (self, installed) {
            (Self::Version { from, to } | Self::Published { from, to }, _) => {
                format!("{from} → {to}")
            }
            (Self::Changes(n), Some(v)) => format!("{v} → +{n}"),
            (Self::Changes(_), None) => "mise à jour".to_owned(),
        }
    }

    /// Ce que contient la mise à jour, en clair.
    pub fn detail(&self) -> String {
        match self {
            Self::Version { to, .. } => format!("Version {to} disponible"),
            Self::Published { to, .. } => format!("Version {to} publiée sur GitHub"),
            Self::Changes(1) => "1 changement depuis votre version".to_owned(),
            Self::Changes(n) => format!("{n} changements depuis votre version"),
        }
    }
}

/// Y a-t-il une mise à jour ? Une version publiée plus récente que tout ce qu'on a,
/// si on peut la récupérer ; sinon ce que le dossier source a de plus (numéro, puis
/// commits) ; à défaut, la version publiée est seulement signalée.
pub fn compare(installed: &Installed, source: &Source) -> Option<Update> {
    let published = match (installed.version, source.published) {
        (Some(from), Some(to)) if to > from && source.version.is_none_or(|v| to > v) => {
            Some(Update::Published { from, to })
        }
        _ => None,
    };
    if source.can_fetch && published.is_some() {
        return published;
    }
    local_update(installed, source).or(published)
}

fn local_update(installed: &Installed, source: &Source) -> Option<Update> {
    if let (Some(from), Some(to)) = (installed.version, source.version)
        && to > from
    {
        return Some(Update::Version { from, to });
    }
    match source.changes {
        Some(n) if n > 0 => Some(Update::Changes(n)),
        _ => None,
    }
}

// --- Fenêtre ----------------------------------------------------------------------

/// Une carte de la fenêtre : un outil, son état, sa mise à jour éventuelle, et sa
/// compilation en cours ou ratée.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub tool: &'static Tool,
    pub state: ToolState,
    pub installed: Installed,
    pub source: Source,
    pub update: Option<Update>,
    pub build: Option<crate::build::BuildState>,
}

impl Card {
    pub fn new(
        tool: &'static Tool,
        state: ToolState,
        installed: Installed,
        source: Source,
    ) -> Self {
        let update = state
            .is_installed()
            .then(|| compare(&installed, &source))
            .flatten();
        Self {
            tool,
            state,
            installed,
            source,
            update,
            build: None,
        }
    }

    /// OFA peut-il faire cette mise à jour lui-même ? Sinon (dossier source qui n'est
    /// pas un clone de NFTB) la carte renvoie vers GitHub.
    pub fn can_update(&self) -> bool {
        match self.update {
            Some(Update::Published { .. }) => self.source.can_fetch,
            Some(_) => true,
            None => false,
        }
    }

    /// La mise à jour vient de GitHub.
    pub fn needs_fetch(&self) -> bool {
        matches!(self.update, Some(Update::Published { .. })) && self.source.can_fetch
    }

    /// La version à montrer en en-tête : installée, sinon celle du dépôt.
    pub fn version_label(&self) -> String {
        match (&self.update, self.installed.version, self.source.version) {
            (Some(update), installed, _) => update.header(installed),
            (None, Some(v), _) | (None, None, Some(v)) => format!("v{v}"),
            (None, None, None) => self
                .source
                .published
                .map(|v| format!("v{v}"))
                .unwrap_or_default(),
        }
    }

    /// Phrase lue par VoiceOver pour la carte entière.
    pub fn accessibility_label(&self) -> String {
        let mut text = format!(
            "{}, {}, {}",
            self.tool.initials,
            self.tool.full_name,
            self.state.label().to_lowercase()
        );
        if let Some(update) = &self.update {
            text.push_str(&format!(", {}", update.detail().to_lowercase()));
        }
        text
    }
}

/// Les sections de la fenêtre, dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Updates,
    Installed,
    Undiscovered,
}

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Self::Updates => "Mises à jour",
            Self::Installed => "Installés",
            Self::Undiscovered => "À découvrir",
        }
    }

    fn of(card: &Card) -> Self {
        // Une installation en cours reste avec les mises à jour, sous les yeux.
        if card.update.is_some() || card.build.is_some() {
            Self::Updates
        } else if card.state.is_installed() {
            Self::Installed
        } else {
            Self::Undiscovered
        }
    }
}

/// Tri de la fenêtre (réglage `windowSort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Name,
    State,
    Recent,
}

impl Sort {
    pub const ALL: [Self; 3] = [Self::Name, Self::State, Self::Recent];

    pub fn code(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::State => "state",
            Self::Recent => "recent",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Nom (A-Z)",
            Self::State => "État",
            Self::Recent => "Mise à jour récente",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.code() == code)
            .unwrap_or_default()
    }

    fn compare(self, a: &Card, b: &Card) -> Ordering {
        let by_name = || a.tool.initials.cmp(b.tool.initials);
        match self {
            Self::Name => by_name(),
            Self::State => state_rank(a.state)
                .cmp(&state_rank(b.state))
                .then_with(by_name),
            Self::Recent => b
                .source
                .last_change
                .cmp(&a.source.last_change)
                .then_with(by_name),
        }
    }
}

fn state_rank(state: ToolState) -> u8 {
    match state {
        ToolState::Running => 0,
        ToolState::Stopped => 1,
        ToolState::NotInstalled => 2,
    }
}

/// Minuscules sans accents, pour une recherche tolérante.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            other => other,
        })
        .collect()
}

/// La carte correspond-elle à la recherche (sigle, nom complet, résumé) ?
pub fn matches(tool: &Tool, query: &str) -> bool {
    let haystack = fold(&format!(
        "{} {} {}",
        tool.initials, tool.full_name, tool.summary
    ));
    fold(query)
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

/// Outils ni installés, ni publiés, ni présents dans le dossier source : OFA ne
/// pourrait pas les installer, il ne les propose donc pas. Rend leurs identifiants de
/// bundle. Rien de connu (jamais vérifié) : le catalogue dit ce qui est publié.
pub fn absent(cards: &[Card]) -> Vec<&'static str> {
    let known =
        |c: &Card| c.source.version.is_some() || c.source.can_fetch && c.source.published.is_some();
    let checked = cards.iter().any(known);
    let offered = |c: &Card| if checked { known(c) } else { c.tool.published };
    cards
        .iter()
        .filter(|c| !c.state.is_installed() && !offered(c) && c.build.is_none())
        .map(|c| c.tool.bundle_id)
        .collect()
}

/// Range les cartes : celles qu'OFA peut proposer, filtrées par la recherche, triées,
/// groupées par section (les sections vides disparaissent ; « À découvrir » seulement
/// si voulu).
pub fn arrange(
    cards: &[Card],
    query: &str,
    sort: Sort,
    show_undiscovered: bool,
) -> Vec<(Section, Vec<Card>)> {
    let absent = absent(cards);
    let mut shown: Vec<Card> = cards
        .iter()
        .filter(|c| !absent.contains(&c.tool.bundle_id) && matches(c.tool, query))
        .cloned()
        .collect();
    shown.sort_by(|a, b| sort.compare(a, b));
    [Section::Updates, Section::Installed, Section::Undiscovered]
        .into_iter()
        .filter(|s| show_undiscovered || *s != Section::Undiscovered)
        .map(|section| {
            let group: Vec<Card> = shown
                .iter()
                .filter(|c| Section::of(c) == section)
                .cloned()
                .collect();
            (section, group)
        })
        .filter(|(_, group)| !group.is_empty())
        .collect()
}

/// Nombre de mises à jour disponibles (menu, pastille, « Tout mettre à jour »).
pub fn update_count(cards: &[Card]) -> usize {
    cards.iter().filter(|c| c.update.is_some()).count()
}

/// Celles qu'OFA peut faire lui-même (« Tout mettre à jour »).
pub fn updatable_count(cards: &[Card]) -> usize {
    cards.iter().filter(|c| c.can_update()).count()
}

/// Outils installés dont on ne connaît pas le commit (installés avant le suivi) :
/// seul leur numéro de version est comparé.
pub fn untracked(cards: &[Card]) -> Vec<&'static str> {
    cards
        .iter()
        .filter(|c| c.state.is_installed() && c.installed.commit.is_none())
        .map(|c| c.tool.initials)
        .collect()
}

/// Réponse à « Vérifier » (↻) : toujours un résultat, même s'il n'y a rien de neuf.
pub fn check_summary(count: usize, reached: bool) -> String {
    let found = match count {
        0 => "Aucune mise à jour détectée".to_owned(),
        1 => "1 mise à jour disponible".to_owned(),
        n => format!("{n} mises à jour disponibles"),
    };
    if reached {
        found
    } else {
        format!("GitHub injoignable — {}", found.to_lowercase())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::find;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_parse_and_order() {
        assert_eq!(v("0.1.0"), Version(0, 1, 0));
        assert_eq!(v("v1.2"), Version(1, 2, 0));
        assert_eq!(v("2.0.1-beta.3"), Version(2, 0, 1));
        assert!(v("0.10.0") > v("0.9.9"));
        assert!(Version::parse("abc").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert_eq!(v("0.2.0").to_string(), "0.2.0");
    }

    #[test]
    fn version_read_from_cargo_toml() {
        let toml = "[package]\nname = \"nfp\"\nversion = \"0.2.0\"\n\n[dependencies]\nfoo = { version = \"9\" }\n";
        assert_eq!(cargo_version(toml), Some(Version(0, 2, 0)));
        assert_eq!(cargo_version("[dependencies]\nversion = \"1\""), None);
    }

    #[test]
    fn a_new_version_wins_over_commit_counts() {
        let installed = Installed {
            version: Some(v("0.1.0")),
            commit: Some("abc".into()),
        };
        let newer = Source {
            version: Some(v("0.2.0")),
            changes: Some(4),
            last_change: None,
            ..Source::default()
        };
        assert_eq!(
            compare(&installed, &newer),
            Some(Update::Version {
                from: v("0.1.0"),
                to: v("0.2.0")
            })
        );
        let same = Source {
            version: Some(v("0.1.0")),
            changes: Some(3),
            last_change: None,
            ..Source::default()
        };
        assert_eq!(compare(&installed, &same), Some(Update::Changes(3)));
        let up_to_date = Source {
            changes: Some(0),
            ..same.clone()
        };
        assert_eq!(compare(&installed, &up_to_date), None);
        let unknown = Source {
            changes: None,
            ..same
        };
        assert_eq!(compare(&installed, &unknown), None);
    }

    #[test]
    fn a_published_version_is_pulled_or_only_announced() {
        let installed = Installed {
            version: Some(v("0.1.0")),
            commit: None,
        };
        let source = |published: &str, can_fetch, changes| Source {
            version: Some(v("0.1.0")),
            published: Some(v(published)),
            can_fetch,
            changes,
            ..Source::default()
        };
        let newer = Some(Update::Published {
            from: v("0.1.0"),
            to: v("0.2.0"),
        });
        assert_eq!(compare(&installed, &source("0.2.0", true, Some(3))), newer);
        assert_eq!(compare(&installed, &source("0.2.0", false, None)), newer);
        // Sans clone de NFTB, le code local passe d'abord.
        assert_eq!(
            compare(&installed, &source("0.2.0", false, Some(3))),
            Some(Update::Changes(3))
        );
        assert_eq!(compare(&installed, &source("0.1.0", true, None)), None);
        // Le dossier source est en avance sur GitHub.
        let ahead = Source {
            version: Some(v("0.3.0")),
            ..source("0.2.0", true, None)
        };
        assert!(matches!(
            compare(&installed, &ahead),
            Some(Update::Version { .. })
        ));
        let card = |can_fetch| {
            Card::new(
                find("com.skstudio.nfm").unwrap(),
                ToolState::Running,
                installed.clone(),
                source("0.2.0", can_fetch, None),
            )
        };
        assert!(card(true).can_update() && card(true).needs_fetch());
        assert!(!card(false).can_update() && !card(false).needs_fetch());
        assert_eq!(update_count(&[card(false)]), 1);
        assert_eq!(updatable_count(&[card(false), card(true)]), 1);
    }

    #[test]
    fn downloads_need_no_source_folder() {
        let make = |id, state, installed: Option<&str>, published: Option<&str>| {
            Card::new(
                find(id).unwrap(),
                state,
                Installed {
                    version: installed.map(v),
                    commit: None,
                },
                Source {
                    published: published.map(v),
                    can_fetch: true,
                    ..Source::default()
                },
            )
        };
        let old = make(
            "com.skstudio.nfm",
            ToolState::Running,
            Some("0.1.0"),
            Some("0.2.0"),
        );
        assert!(old.can_update() && old.needs_fetch());
        // Le Mac est en avance sur GitHub : rien à proposer.
        let ahead = make(
            "com.skstudio.nff",
            ToolState::Running,
            Some("0.6.1"),
            Some("0.4.0"),
        );
        assert_eq!(ahead.update, None);
        let new = make(
            "com.skstudio.nfp",
            ToolState::NotInstalled,
            None,
            Some("0.6.0"),
        );
        assert_eq!(new.version_label(), "v0.6.0");
        // Pas encore publié : jamais proposé, même avant la première vérification.
        let secret = make("com.skstudio.nls", ToolState::NotInstalled, None, None);
        assert_eq!(absent(&[old, new, secret.clone()]), ["com.skstudio.nls"]);
        assert_eq!(absent(&[secret]), ["com.skstudio.nls"]);
    }

    #[test]
    fn a_check_always_answers() {
        assert_eq!(check_summary(0, true), "Aucune mise à jour détectée");
        assert_eq!(check_summary(1, true), "1 mise à jour disponible");
        assert!(check_summary(2, false).contains("injoignable"));
        let unknown = card("com.skstudio.nfp", ToolState::Running, None, 0);
        let absent = card("com.skstudio.nff", ToolState::NotInstalled, None, 0);
        assert_eq!(untracked(&[unknown, absent]), ["NFP"]);
    }

    #[test]
    fn update_texts() {
        let up = Update::Version {
            from: v("0.1.0"),
            to: v("0.2.0"),
        };
        assert_eq!(up.header(Some(v("0.1.0"))), "0.1.0 → 0.2.0");
        assert_eq!(up.detail(), "Version 0.2.0 disponible");
        assert_eq!(
            Update::Changes(1).detail(),
            "1 changement depuis votre version"
        );
        assert_eq!(Update::Changes(3).header(Some(v("0.1.0"))), "0.1.0 → +3");
    }

    fn card(id: &str, state: ToolState, changes: Option<u32>, last: i64) -> Card {
        Card::new(
            find(id).unwrap(),
            state,
            Installed {
                version: Some(v("0.1.0")),
                commit: None,
            },
            Source {
                version: Some(v("0.1.0")),
                changes,
                last_change: Some(last),
                ..Source::default()
            },
        )
    }

    #[test]
    fn uninstalled_tools_never_show_an_update() {
        let c = card("com.skstudio.nff", ToolState::NotInstalled, Some(5), 0);
        assert!(c.update.is_none());
        assert_eq!(c.version_label(), "v0.1.0");
    }

    #[test]
    fn a_tool_missing_from_the_source_is_not_offered() {
        let mut cards = vec![
            card("com.skstudio.nfm", ToolState::Running, Some(0), 5),
            card("com.skstudio.nlf", ToolState::NotInstalled, None, 5),
            card("com.skstudio.nls", ToolState::NotInstalled, None, 5),
        ];
        assert!(absent(&cards).is_empty());
        cards[2].source = Source::default();
        assert_eq!(absent(&cards), ["com.skstudio.nls"]);
        let sections = arrange(&cards, "", Sort::Name, true);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[1].1.len(), 1);
        assert_eq!(sections[1].1[0].tool.initials, "NLF");
        // Installé à la main, il garde sa carte.
        cards[2].state = ToolState::Stopped;
        assert!(absent(&cards).is_empty());
        // Dépôt introuvable : le catalogue, sans ce qui n'est pas publié.
        cards[2].state = ToolState::NotInstalled;
        cards.iter_mut().for_each(|c| c.source = Source::default());
        assert_eq!(absent(&cards), ["com.skstudio.nls"]);
    }

    #[test]
    fn cards_are_grouped_sorted_and_filtered() {
        let cards = vec![
            card("com.skstudio.nfp", ToolState::Stopped, Some(0), 10),
            card("com.skstudio.nfm", ToolState::Running, Some(2), 5),
            card("com.skstudio.nff", ToolState::NotInstalled, None, 20),
        ];
        let sections = arrange(&cards, "", Sort::Name, true);
        let titles: Vec<_> = sections.iter().map(|(s, _)| *s).collect();
        assert_eq!(
            titles,
            [Section::Updates, Section::Installed, Section::Undiscovered]
        );
        assert_eq!(sections[0].1[0].tool.initials, "NFM");
        assert_eq!(update_count(&cards), 1);

        assert_eq!(arrange(&cards, "", Sort::Name, false).len(), 2);
        let found = arrange(&cards, "presse papiers", Sort::Name, true);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1[0].tool.initials, "NFP");
        assert!(matches(find("com.skstudio.nff").unwrap(), "CAPTURES ECRAN"));

        let recent = arrange(&cards, "", Sort::Recent, true);
        assert_eq!(recent.last().unwrap().1[0].tool.initials, "NFF");
    }

    #[test]
    fn voiceover_reads_the_whole_card() {
        let c = card("com.skstudio.nfm", ToolState::Running, Some(2), 0);
        assert_eq!(
            c.accessibility_label(),
            "NFM, Never Forget Meeting, en marche, 2 changements depuis votre version"
        );
    }

    #[test]
    fn sort_codes_round_trip() {
        for sort in Sort::ALL {
            assert_eq!(Sort::from_code(sort.code()), sort);
        }
        assert_eq!(Sort::from_code("?"), Sort::Name);
    }
}
