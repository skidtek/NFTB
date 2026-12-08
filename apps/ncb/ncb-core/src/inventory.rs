//! Inventaire des icônes de la barre des menus (spec : « Identification des
//! icônes »).
//!
//! La couche macOS lit chaque icône par l'API d'accessibilité (`AXExtrasMenuBar`
//! de chaque app) et la liste des fenêtres de la barre ; ce module en fait une
//! liste ordonnée de gauche à droite, où chaque icône a :
//! - une identité stable d'une session à l'autre ([`IconKey`]) ;
//! - sa place réelle (visible, derrière l'encoche, hors de l'écran) ;
//! - le numéro de la fenêtre qui la porte (macOS 26 les attribue toutes au
//!   Centre de contrôle : le propriétaire de la fenêtre ne dit plus rien).

use std::collections::HashMap;

use crate::geometry::Rect;

/// Une icône telle que lue par l'API d'accessibilité.
#[derive(Debug, Clone, PartialEq)]
pub struct RawItem {
    /// Processus qui publie l'icône.
    pub pid: i32,
    /// Identifiant de bundle de ce processus, s'il en a un.
    pub bundle_id: Option<String>,
    /// Nom affiché de l'app.
    pub app_name: String,
    /// `AXIdentifier` (ex. `com.apple.menuextra.battery`), souvent absent.
    pub identifier: Option<String>,
    /// `AXDescription` (ex. « Batterie »), souvent absent hors apps Apple.
    pub description: Option<String>,
    /// `AXTitle` : peut contenir du texte affiché (heure…), jamais journalisé.
    pub title: Option<String>,
    /// Position et taille, en coordonnées globales (origine en haut à gauche).
    pub frame: Rect,
    /// Rangée par macOS derrière son chevron (« Masquer les éléments de la
    /// barre des menus ») : lue en dépliant ce chevron le temps de la lecture.
    pub overflow: bool,
}

/// Une fenêtre de la barre des menus (niveau `kCGStatusWindowLevel`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusWindow {
    pub id: u32,
    pub frame: Rect,
}

/// Un écran : son rectangle global et, s'il en a une, l'étendue horizontale
/// de l'encoche (coordonnées globales).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub frame: Rect,
    pub notch: Option<(f64, f64)>,
}

/// Où se trouve vraiment une icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Dans la barre, à l'écran.
    Visible,
    /// Sous l'encoche : présente, mais invisible.
    BehindNotch,
    /// En dehors de tout écran.
    OffScreen,
    /// Rangée par macOS derrière son chevron : invisible tant qu'on ne le déplie pas.
    Overflow,
}

impl Place {
    pub fn label(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::BehindNotch => "derrière l'encoche",
            Self::OffScreen => "hors de l'écran",
            Self::Overflow => "rangée par macOS",
        }
    }
}

/// Identité d'une icône, stable d'une session à l'autre : son app, et son
/// `AXIdentifier` s'il la distingue des autres icônes de l'app, sinon son rang
/// parmi elles (de gauche à droite).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IconKey {
    /// Identifiant de bundle de l'app (ou `nom:<nom de l'app>` faute de mieux).
    pub app: String,
    pub identifier: Option<String>,
    pub index: usize,
}

impl IconKey {
    /// Forme texte, pour les réglages et les logs : `app#identifiant` ou `app@rang`.
    pub fn code(&self) -> String {
        match &self.identifier {
            Some(identifier) => format!("{}#{identifier}", self.app),
            None => format!("{}@{}", self.app, self.index),
        }
    }

    /// Relit [`IconKey::code`]. Le rang d'une icône à identifiant n'est pas
    /// conservé (il ne sert pas à la retrouver) : il vaut 0.
    pub fn from_code(code: &str) -> Option<Self> {
        if let Some((app, identifier)) = code.split_once('#') {
            return (!app.is_empty() && !identifier.is_empty()).then(|| Self {
                app: app.to_owned(),
                identifier: Some(identifier.to_owned()),
                index: 0,
            });
        }
        let (app, index) = code.rsplit_once('@')?;
        Some(Self {
            app: (!app.is_empty()).then(|| app.to_owned())?,
            identifier: None,
            index: index.parse().ok()?,
        })
    }

    /// Désigne-t-elle la même icône que `other` ? Par identifiant quand les
    /// deux en ont un, sinon par rang.
    pub fn matches(&self, other: &IconKey) -> bool {
        self.app == other.app
            && match (&self.identifier, &other.identifier) {
                (Some(a), Some(b)) => a == b,
                (None, None) => self.index == other.index,
                _ => false,
            }
    }
}

/// Une icône de la barre des menus, prête à afficher.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    pub key: IconKey,
    pub pid: i32,
    pub app_name: String,
    /// Nom lisible : description, titre, fin de l'identifiant, ou nom de l'app.
    pub label: String,
    pub frame: Rect,
    pub place: Place,
    /// Fenêtre de la barre qui porte l'icône, si elle a été retrouvée.
    pub window: Option<u32>,
}

impl Icon {
    /// Ligne de log : identité, position et place, jamais le titre.
    pub fn log_line(&self) -> String {
        format!(
            "{} x={:.0} l={:.0} {}{}",
            self.key.code(),
            self.frame.x,
            self.frame.width,
            self.place.label(),
            self.window
                .map(|w| format!(" fenêtre {w}"))
                .unwrap_or_default()
        )
    }
}

/// Hauteur au-delà de laquelle un point n'est plus dans la barre des menus.
const MENU_BAR_DEPTH: f64 = 50.0;
/// Écart toléré entre le cadre d'une icône et celui de sa fenêtre.
const WINDOW_TOLERANCE: f64 = 2.0;

fn non_empty(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// Un `AXIdentifier` utilisable comme identité : un jeton sans espace. Certaines
/// apps y mettent leur état (« OneDrive\nSauvegardé et synchronisé »), qui
/// change d'un instant à l'autre : on se rabat alors sur le rang.
fn stable_identifier(item: &RawItem) -> Option<&str> {
    non_empty(&item.identifier).filter(|id| !id.chars().any(char::is_whitespace))
}

/// Nom lisible d'une icône.
fn label(item: &RawItem) -> String {
    non_empty(&item.description)
        .or_else(|| non_empty(&item.title))
        .map(str::to_owned)
        .or_else(|| {
            non_empty(&item.identifier)
                .and_then(|id| id.rsplit('.').next())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| item.app_name.clone())
}

/// Place d'un cadre parmi les écrans.
fn place(frame: &Rect, screens: &[Screen]) -> Place {
    let (center_x, _) = frame.center();
    let Some(screen) = screens.iter().find(|s| {
        center_x >= s.frame.x
            && center_x < s.frame.max_x()
            && frame.y >= s.frame.y - 1.0
            && frame.y < s.frame.y + MENU_BAR_DEPTH
    }) else {
        return Place::OffScreen;
    };
    match screen.notch {
        Some((left, right))
            if Rect::new(left, frame.y, right - left, frame.height).horizontal_overlap(frame)
                >= frame.width / 2.0 =>
        {
            Place::BehindNotch
        }
        _ => Place::Visible,
    }
}

/// Construit l'inventaire : icônes non vides, de gauche à droite, chacune avec
/// son identité, sa place et sa fenêtre.
pub fn build(raw: Vec<RawItem>, windows: &[StatusWindow], screens: &[Screen]) -> Vec<Icon> {
    let mut raw: Vec<RawItem> = raw.into_iter().filter(|i| !i.frame.is_empty()).collect();
    raw.sort_by(|a, b| a.frame.x.total_cmp(&b.frame.x));

    let app_of = |item: &RawItem| {
        item.bundle_id
            .clone()
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| format!("nom:{}", item.app_name))
    };
    // Un identifiant ne sert que s'il distingue l'icône des autres de son app.
    let mut identifier_counts: HashMap<(String, String), usize> = HashMap::new();
    for item in &raw {
        if let Some(id) = stable_identifier(item) {
            *identifier_counts
                .entry((app_of(item), id.to_owned()))
                .or_default() += 1;
        }
    }

    let mut ranks: HashMap<String, usize> = HashMap::new();
    let mut free_windows: Vec<StatusWindow> = windows.to_vec();
    raw.into_iter()
        .map(|item| {
            let app = app_of(&item);
            let rank = ranks.entry(app.clone()).or_default();
            let index = *rank;
            *rank += 1;
            let identifier = stable_identifier(&item)
                .filter(|id| identifier_counts.get(&(app.clone(), (*id).to_owned())) == Some(&1))
                .map(str::to_owned);
            let window = free_windows
                .iter()
                .position(|w| w.frame.same_as(&item.frame, WINDOW_TOLERANCE))
                .map(|i| free_windows.swap_remove(i).id);
            Icon {
                label: label(&item),
                place: if item.overflow {
                    Place::Overflow
                } else {
                    place(&item.frame, screens)
                },
                key: IconKey {
                    app,
                    identifier,
                    index,
                },
                pid: item.pid,
                app_name: item.app_name,
                frame: item.frame,
                window,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(bundle: &str, identifier: Option<&str>, x: f64) -> RawItem {
        RawItem {
            pid: 1,
            bundle_id: Some(bundle.to_owned()),
            app_name: bundle.rsplit('.').next().unwrap().to_owned(),
            identifier: identifier.map(str::to_owned),
            description: None,
            title: None,
            frame: Rect::new(x, 0.0, 30.0, 24.0),
            overflow: false,
        }
    }

    /// Un MacBook avec encoche : 1512 points de large, encoche de 680 à 832.
    fn macbook() -> Vec<Screen> {
        vec![Screen {
            frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
            notch: Some((680.0, 832.0)),
        }]
    }

    #[test]
    fn icons_are_ordered_left_to_right_and_ranked_per_app() {
        let icons = build(
            vec![
                item("com.apple.controlcenter", None, 1400.0),
                item("com.example.a", None, 1000.0),
                item("com.apple.controlcenter", None, 1300.0),
                item("com.example.b", None, 900.0),
            ],
            &[],
            &macbook(),
        );
        let codes: Vec<String> = icons.iter().map(|i| i.key.code()).collect();
        assert_eq!(
            codes,
            [
                "com.example.b@0",
                "com.example.a@0",
                "com.apple.controlcenter@0",
                "com.apple.controlcenter@1",
            ]
        );
    }

    #[test]
    fn an_identifier_is_used_only_when_it_is_unique_in_its_app() {
        let icons = build(
            vec![
                item(
                    "com.apple.controlcenter",
                    Some("com.apple.menuextra.wifi"),
                    1300.0,
                ),
                item(
                    "com.apple.controlcenter",
                    Some("com.apple.menuextra.battery"),
                    1340.0,
                ),
                item("com.example.dup", Some("same"), 1000.0),
                item("com.example.dup", Some("same"), 1040.0),
            ],
            &[],
            &macbook(),
        );
        assert_eq!(icons[0].key.code(), "com.example.dup@0");
        assert_eq!(icons[1].key.code(), "com.example.dup@1");
        assert_eq!(
            icons[2].key.code(),
            "com.apple.controlcenter#com.apple.menuextra.wifi"
        );
        assert_eq!(icons[2].label, "wifi");
    }

    #[test]
    fn places_visible_behind_the_notch_and_off_screen() {
        let icons = build(
            vec![
                item("com.example.visible", None, 1000.0),
                item("com.example.notch", None, 700.0),
                item("com.example.edge", None, 815.0),
                item("com.example.away", None, -5000.0),
            ],
            &[],
            &macbook(),
        );
        let place = |app: &str| {
            icons
                .iter()
                .find(|i| i.key.app == app)
                .map(|i| i.place)
                .unwrap()
        };
        assert_eq!(place("com.example.visible"), Place::Visible);
        assert_eq!(place("com.example.notch"), Place::BehindNotch);
        // 17 points sous l'encoche sur 30 : plus de la moitié, donc cachée.
        assert_eq!(place("com.example.edge"), Place::BehindNotch);
        assert_eq!(place("com.example.away"), Place::OffScreen);
    }

    #[test]
    fn an_icon_tucked_away_by_macos_says_so() {
        let mut raw = item("com.example.tucked", None, 572.0);
        raw.overflow = true;
        let icons = build(vec![raw], &[], &macbook());
        assert_eq!(icons[0].place, Place::Overflow);
        assert_eq!(icons[0].place.label(), "rangée par macOS");
    }

    #[test]
    fn an_icon_on_a_second_screen_is_visible() {
        let screens = [
            macbook()[0],
            Screen {
                frame: Rect::new(1512.0, -300.0, 2560.0, 1440.0),
                notch: None,
            },
        ];
        let mut raw = item("com.example.ext", None, 3800.0);
        raw.frame.y = -300.0;
        let icons = build(vec![raw], &[], &screens);
        assert_eq!(icons[0].place, Place::Visible);
    }

    #[test]
    fn each_icon_gets_the_window_with_the_same_frame() {
        let windows = [
            StatusWindow {
                id: 7,
                frame: Rect::new(1000.5, 0.0, 30.0, 24.0),
            },
            StatusWindow {
                id: 8,
                frame: Rect::new(1300.0, 0.0, 30.0, 24.0),
            },
        ];
        let icons = build(
            vec![
                item("com.example.a", None, 1000.0),
                item("com.example.b", None, 1300.0),
                item("com.example.c", None, 1400.0),
            ],
            &windows,
            &macbook(),
        );
        let found: Vec<Option<u32>> = icons.iter().map(|i| i.window).collect();
        assert_eq!(found, [Some(7), Some(8), None]);
    }

    #[test]
    fn empty_items_are_dropped_and_labels_fall_back() {
        let mut described = item("com.example.a", None, 1000.0);
        described.description = Some("Batterie".to_owned());
        let mut titled = item("com.example.b", None, 1100.0);
        titled.title = Some("  ".to_owned());
        let mut empty = item("com.example.c", None, 1200.0);
        empty.frame.width = 0.0;
        let icons = build(vec![described, titled, empty], &[], &macbook());
        assert_eq!(icons.len(), 2);
        assert_eq!(icons[0].label, "Batterie");
        assert_eq!(icons[1].label, "b");
    }

    #[test]
    fn an_identifier_holding_a_status_text_is_not_an_identity() {
        let mut raw = item(
            "com.microsoft.OneDrive-mac",
            Some("OneDrive\nSauvegardé et synchronisé"),
            1000.0,
        );
        raw.description = None;
        let icons = build(vec![raw], &[], &macbook());
        assert_eq!(icons[0].key.code(), "com.microsoft.OneDrive-mac@0");
    }

    #[test]
    fn keys_round_trip_and_match() {
        let ranked = IconKey {
            app: "com.example.a".to_owned(),
            identifier: None,
            index: 2,
        };
        assert_eq!(IconKey::from_code(&ranked.code()), Some(ranked.clone()));
        let named = IconKey {
            app: "com.apple.controlcenter".to_owned(),
            identifier: Some("com.apple.menuextra.wifi".to_owned()),
            index: 4,
        };
        let back = IconKey::from_code(&named.code()).unwrap();
        assert!(back.matches(&named));
        assert!(!back.matches(&ranked));
        assert_eq!(IconKey::from_code("nom:Truc@x"), None);
        assert_eq!(IconKey::from_code("@1"), None);
    }

    #[test]
    fn log_lines_never_show_the_title() {
        let mut raw = item("com.example.clock", None, 1000.0);
        raw.title = Some("mar. 7 déc. 14:02".to_owned());
        let icons = build(vec![raw], &[], &macbook());
        let line = icons[0].log_line();
        assert!(!line.contains("14:02"));
        assert_eq!(line, "com.example.clock@0 x=1000 l=30 visible");
    }
}
