//! Registre des raccourcis globaux de toute la boîte à outils (Rust pur, testé).
//!
//! macOS refuse un raccourci déjà pris par une app *en marche*, pas celui d'un
//! outil arrêté : le registre, rangé dans le domaine partagé, garde la trace des
//! raccourcis de tous les outils pour qu'ils ne se marchent jamais dessus.

/// Un raccourci global déclaré par une app de la boîte à outils.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
    /// Identifiant de bundle de l'app (`com.skstudio.nfp`).
    pub app: String,
    /// Sigle de l'app, pour les messages (« NFP »).
    pub app_name: String,
    /// Identifiant stable du raccourci (`nfp.open`).
    pub id: String,
    /// Ce qu'il fait (« Ouvrir l'historique »).
    pub title: String,
    /// Combinaison au format de `Shortcut::to_storage` ; `None` : aucun raccourci.
    pub shortcut: Option<String>,
    /// Vrai si l'app a bien pu l'enregistrer auprès de macOS (faux : conflit, ou
    /// combinaison prise par une app hors boîte à outils).
    pub active: bool,
}

const FIELDS: usize = 6;

impl Registration {
    /// Une ligne, champs séparés par des tabulations (le domaine partagé garde
    /// une liste de chaînes).
    pub fn encode(&self) -> String {
        [
            self.app.as_str(),
            self.app_name.as_str(),
            self.id.as_str(),
            self.title.as_str(),
            self.shortcut.as_deref().unwrap_or(""),
            if self.active { "1" } else { "0" },
        ]
        .map(|field| field.replace(['\t', '\n'], " "))
        .join("\t")
    }

    pub fn decode(line: &str) -> Option<Self> {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != FIELDS || fields[..3].iter().any(|f| f.is_empty()) {
            return None;
        }
        Some(Self {
            app: fields[0].to_owned(),
            app_name: fields[1].to_owned(),
            id: fields[2].to_owned(),
            title: fields[3].to_owned(),
            shortcut: Some(fields[4]).filter(|s| !s.is_empty()).map(str::to_owned),
            active: fields[5] == "1",
        })
    }

    /// La combinaison seule (touche + modificateurs), sans le nom affiché.
    pub fn combo(&self) -> Option<&str> {
        self.shortcut.as_deref().map(combo)
    }
}

/// `"9|768|V"` → `"9|768"` : deux raccourcis sont les mêmes s'ils ont la même
/// touche et les mêmes modificateurs, quel que soit le nom imprimé sur la touche.
pub fn combo(storage: &str) -> &str {
    match storage.match_indices('|').nth(1) {
        Some((index, _)) => &storage[..index],
        None => storage,
    }
}

/// Qui, hors `except_id`, utilise déjà cette combinaison ?
pub fn owner<'a>(
    registrations: &'a [Registration],
    storage: &str,
    except_id: &str,
) -> Option<&'a Registration> {
    let wanted = combo(storage);
    registrations
        .iter()
        .find(|r| r.id != except_id && r.combo() == Some(wanted))
}

/// Ajoute ou remplace l'inscription de même identifiant. Vrai si quelque chose a changé.
pub fn upsert(registrations: &mut Vec<Registration>, registration: Registration) -> bool {
    match registrations.iter_mut().find(|r| r.id == registration.id) {
        Some(existing) if *existing == registration => false,
        Some(existing) => {
            *existing = registration;
            true
        }
        None => {
            registrations.push(registration);
            true
        }
    }
}

/// Identifiants des raccourcis en conflit (même combinaison que un autre).
pub fn conflicts(registrations: &[Registration]) -> Vec<&str> {
    registrations
        .iter()
        .filter(|r| {
            r.shortcut
                .as_deref()
                .is_some_and(|s| owner(registrations, s, &r.id).is_some())
        })
        .map(|r| r.id.as_str())
        .collect()
}

/// Retire les inscriptions des apps que `keep` écarte (outils désinstallés).
/// Vrai si quelque chose a été retiré.
pub fn retain_apps(registrations: &mut Vec<Registration>, keep: impl Fn(&str) -> bool) -> bool {
    let before = registrations.len();
    registrations.retain(|r| keep(&r.app));
    registrations.len() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(app: &str, id: &str, shortcut: Option<&str>) -> Registration {
        Registration {
            app: format!("com.skstudio.{app}"),
            app_name: app.to_uppercase(),
            id: id.to_owned(),
            title: format!("Action {id}"),
            shortcut: shortcut.map(str::to_owned),
            active: true,
        }
    }

    #[test]
    fn encode_decode_round_trip() {
        let r = reg("nfp", "nfp.open", Some("9|768|V"));
        assert_eq!(Registration::decode(&r.encode()), Some(r));
        let none = Registration {
            active: false,
            ..reg("nfm", "nfm.join", None)
        };
        assert_eq!(Registration::decode(&none.encode()), Some(none));
        assert_eq!(Registration::decode("pas\tassez"), None);
    }

    #[test]
    fn same_keys_conflict_even_with_another_key_name() {
        let regs = vec![
            reg("nfp", "nfp.open", Some("9|768|V")),
            reg("nfm", "nfm.join", None),
        ];
        // AZERTY ou QWERTY : même touche, même modificateurs = même raccourci.
        let found = owner(&regs, "9|768|W", "nfm.join").unwrap();
        assert_eq!(found.app_name, "NFP");
        // Son propre raccourci n'est pas un conflit.
        assert!(owner(&regs, "9|768|V", "nfp.open").is_none());
        assert!(owner(&regs, "9|256|V", "nfm.join").is_none());
    }

    #[test]
    fn two_tools_same_combo_are_both_flagged_then_freed() {
        let mut regs = vec![
            reg("nfp", "nfp.open", Some("9|768|V")),
            reg("nfm", "nfm.join", Some("9|768|V")),
        ];
        assert_eq!(conflicts(&regs), ["nfp.open", "nfm.join"]);
        assert!(upsert(&mut regs, reg("nfm", "nfm.join", Some("38|768|J"))));
        assert!(conflicts(&regs).is_empty());
        assert!(!upsert(&mut regs, reg("nfm", "nfm.join", Some("38|768|J"))));
    }

    #[test]
    fn uninstalled_apps_are_forgotten() {
        let mut regs = vec![
            reg("nfp", "nfp.open", Some("9|768|V")),
            reg("old", "old.x", Some("1|256|S")),
        ];
        assert!(retain_apps(&mut regs, |app| app != "com.skstudio.old"));
        assert_eq!(regs.len(), 1);
        assert!(!retain_apps(&mut regs, |_| true));
    }
}
