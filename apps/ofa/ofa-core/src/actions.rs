//! Actions rapides qu'un outil déclare dans son Info.plist (`ToolboxActions`) :
//! une liste de { `Title`, `URL`, `Group` facultatif }, ex. { « 15 min »,
//! `nfp://pause?minutes=15`, « Mettre en pause » }. Les actions d'un même
//! groupe forment un sous-menu dans OFA.

use crate::catalog::Tool;

/// Clés de l'Info.plist (contrat boîte à outils v2).
pub const ACTIONS_KEY: &str = "ToolboxActions";
pub const TITLE_KEY: &str = "Title";
pub const URL_KEY: &str = "URL";
pub const GROUP_KEY: &str = "Group";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub title: String,
    pub url: String,
    /// Sous-menu où ranger l'action ; `None` : directement dans le menu de l'outil.
    pub group: Option<String>,
}

/// Une action telle que lue dans l'Info.plist, avant validation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawAction {
    pub title: String,
    pub url: String,
    pub group: Option<String>,
}

/// Garde les actions bien formées, qui visent le schéma de l'outil lui-même :
/// OFA ne doit pas devenir un moyen d'ouvrir n'importe quelle URL. `settings`
/// est écartée (OFA propose toujours « Réglages… » en tête), et les doublons aussi.
pub fn validate(tool: &Tool, raw: &[RawAction]) -> Vec<Action> {
    let prefix = format!("{}://", tool.scheme);
    let mut actions: Vec<Action> = Vec::new();
    for entry in raw {
        let title = entry.title.trim();
        let url = entry.url.trim();
        let Some(action) = url
            .get(..prefix.len())
            .filter(|p| p.eq_ignore_ascii_case(&prefix))
            .map(|_| &url[prefix.len()..])
        else {
            continue;
        };
        let name = action.split(['/', '?', '#']).next().unwrap_or("");
        if title.is_empty() || name.is_empty() || name.eq_ignore_ascii_case("settings") {
            continue;
        }
        if actions.iter().any(|a| a.url.eq_ignore_ascii_case(url)) {
            continue;
        }
        actions.push(Action {
            title: title.to_owned(),
            url: url.to_owned(),
            group: entry
                .group
                .as_deref()
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(str::to_owned),
        });
    }
    actions
}

/// Ce que le menu d'un outil affiche : une action, ou un sous-menu d'actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    Action(Action),
    Group { title: String, actions: Vec<Action> },
}

/// Range les actions dans l'ordre du plist ; un groupe prend la place de sa
/// première action.
pub fn arrange(actions: &[Action]) -> Vec<MenuEntry> {
    let mut entries: Vec<MenuEntry> = Vec::new();
    for action in actions {
        match &action.group {
            None => entries.push(MenuEntry::Action(action.clone())),
            Some(group) => {
                let existing = entries.iter_mut().find_map(|e| match e {
                    MenuEntry::Group { title, actions } if title == group => Some(actions),
                    _ => None,
                });
                match existing {
                    Some(actions) => actions.push(action.clone()),
                    None => entries.push(MenuEntry::Group {
                        title: group.clone(),
                        actions: vec![action.clone()],
                    }),
                }
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::find;

    fn raw(pairs: &[(&str, &str)]) -> Vec<RawAction> {
        pairs
            .iter()
            .map(|(t, u)| RawAction {
                title: (*t).to_owned(),
                url: (*u).to_owned(),
                group: None,
            })
            .collect()
    }

    #[test]
    fn grouped_actions_form_one_submenu_in_place() {
        let nfp = find("com.skstudio.nfp").unwrap();
        let mut list = raw(&[
            ("Ouvrir l'historique", "nfp://open"),
            ("5 min", "nfp://pause?minutes=5"),
            ("Jusqu'à reprise", "nfp://pause"),
            ("Reprendre", "nfp://resume"),
        ]);
        list[1].group = Some("Mettre en pause".into());
        list[2].group = Some(" Mettre en pause ".into());
        let entries = arrange(&validate(nfp, &list));
        assert_eq!(entries.len(), 3);
        match &entries[1] {
            MenuEntry::Group { title, actions } => {
                assert_eq!(title, "Mettre en pause");
                assert_eq!(actions.len(), 2);
                assert_eq!(actions[0].url, "nfp://pause?minutes=5");
            }
            other => panic!("groupe attendu, reçu {other:?}"),
        }
        assert!(matches!(&entries[2], MenuEntry::Action(a) if a.title == "Reprendre"));
    }

    #[test]
    fn keeps_the_tools_own_actions_in_order() {
        let nfp = find("com.skstudio.nfp").unwrap();
        let actions = validate(
            nfp,
            &raw(&[
                ("Ouvrir l'historique", "nfp://open"),
                ("Mettre en pause", "NFP://pause"),
                ("Reprendre", "nfp://resume"),
            ]),
        );
        let titles: Vec<&str> = actions.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Ouvrir l'historique", "Mettre en pause", "Reprendre"]
        );
    }

    #[test]
    fn rejects_foreign_empty_duplicate_and_settings() {
        let nfm = find("com.skstudio.nfm").unwrap();
        let actions = validate(
            nfm,
            &raw(&[
                ("Ailleurs", "https://example.com"),
                ("Autre outil", "nfp://pause"),
                ("", "nfm://join-next"),
                ("Vide", "nfm://"),
                ("Réglages", "nfm://settings"),
                ("Rejoindre", "nfm://join-next"),
                ("Encore", "nfm://join-next"),
            ]),
        );
        assert_eq!(
            actions,
            [Action {
                title: "Rejoindre".into(),
                url: "nfm://join-next".into(),
                group: None,
            }]
        );
    }
}
