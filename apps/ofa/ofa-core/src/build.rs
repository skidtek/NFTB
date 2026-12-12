//! Compilation par OFA (spec : « Installer et mettre à jour », J7) : étapes lues
//! dans la sortie de `make`, progression, erreur à montrer, file d'attente.

use std::collections::VecDeque;

/// Étape d'une compilation, dans l'ordre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// `git pull` (seulement pour une version publiée sur GitHub).
    Download,
    Compilation,
    Signature,
    Installation,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Download => "Téléchargement",
            Self::Compilation => "Compilation",
            Self::Signature => "Signature",
            Self::Installation => "Installation",
        }
    }
}

/// Où en est la compilation d'un outil.
#[derive(Debug, Clone, PartialEq)]
pub enum BuildState {
    /// Dans la file, derrière une autre compilation.
    Queued,
    Running {
        stage: Stage,
        /// Crates compilées jusqu'ici (sert à faire avancer la barre).
        compiled: u32,
    },
    Failed {
        stage: Stage,
        /// Ligne d'erreur la plus utile, ou la raison (prérequis manquant).
        message: String,
    },
}

impl BuildState {
    pub fn start(pull: bool) -> Self {
        Self::Running {
            stage: if pull {
                Stage::Download
            } else {
                Stage::Compilation
            },
            compiled: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        !matches!(self, Self::Failed { .. })
    }

    /// Progression de 0 à 1. La compilation n'annonce pas son total : la barre
    /// avance à chaque crate en ralentissant, sans jamais dépasser son étape.
    pub fn progress(&self) -> f64 {
        match self {
            Self::Queued | Self::Failed { .. } => 0.0,
            Self::Running { stage, compiled } => match stage {
                Stage::Download => 0.02,
                Stage::Compilation => {
                    let n = f64::from(*compiled);
                    0.05 + 0.75 * n / (n + 8.0)
                }
                Stage::Signature => 0.85,
                Stage::Installation => 0.95,
            },
        }
    }

    /// Texte de la carte : « Compilation… 42 % », « En attente… », « Échec ».
    pub fn label(&self) -> String {
        match self {
            Self::Queued => "En attente d'une autre compilation…".to_owned(),
            Self::Running { stage, .. } => {
                format!("{}… {} %", stage.label(), (self.progress() * 100.0).round())
            }
            Self::Failed { stage, message } => {
                format!("Échec à l'étape {} : {message}", stage.label())
            }
        }
    }

    /// Une ligne de la sortie de `make` : l'étape avance-t-elle ?
    pub fn advance(&mut self, line: &str) {
        let Self::Running { stage, compiled } = self else {
            return;
        };
        let line = line.trim();
        // `make` commence : le téléchargement est fini.
        if *stage == Stage::Download && line.starts_with("./scripts/bundle.sh") {
            *stage = Stage::Compilation;
        }
        if line.starts_with("Compiling ") {
            *compiled += 1;
        } else if line.starts_with("Finished ") && *stage == Stage::Compilation {
            *stage = Stage::Signature;
        } else if line.contains("signé avec") || line.starts_with("pkill ") {
            *stage = Stage::Installation;
        }
    }
}

/// La ligne qui explique un échec : la première erreur de compilation, sinon la
/// dernière ligne non vide (raccourcie).
pub fn error_line(lines: &[String]) -> String {
    let picked = lines
        .iter()
        .map(|l| l.trim())
        .find(|l| l.starts_with("error") || l.starts_with("fatal:") || l.starts_with("make: ***"))
        .or_else(|| lines.iter().map(|l| l.trim()).rev().find(|l| !l.is_empty()))
        .unwrap_or("raison inconnue");
    let mut text: String = picked.chars().take(160).collect();
    if picked.chars().count() > 160 {
        text.push('…');
    }
    text
}

/// Branche publiée : la seule qu'OFA compile et installe.
pub const RELEASE_BRANCH: &str = "main";

/// Le dossier source est-il sur une autre branche que main ? Une branche de travail
/// installerait une version inachevée, et retirerait ce que main a déjà livré.
/// `None` (pas un dépôt git, ou sur main) : on peut compiler.
pub fn branch_problem(branch: Option<&str>) -> Option<String> {
    let branch = branch?;
    (branch != RELEASE_BRANCH).then(|| {
        if branch == "HEAD" {
            format!("le dossier source n'est sur aucune branche. Repassez-le sur {RELEASE_BRANCH} (git switch {RELEASE_BRANCH})")
        } else {
            format!("le dossier source est sur la branche « {branch} ». OFA n'installe que {RELEASE_BRANCH} : repassez-le sur {RELEASE_BRANCH} (git switch {RELEASE_BRANCH})")
        }
    })
}

/// Lit une valeur `<string>` d'un Info.plist (format XML) : `CFBundleName`…
pub fn plist_string(plist: &str, key: &str) -> Option<String> {
    let after = plist.split(&format!("<key>{key}</key>")).nth(1)?;
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")?;
    Some(after[start..start + end].trim().to_owned())
}

/// Script qui remplace OFA par la version compilée, puis le relance. Il attend la
/// fin de *ce* processus seulement (une autre copie d'OFA peut tourner), au plus
/// 30 s, et prépare la nouvelle app à côté avant d'échanger : une copie ratée laisse
/// l'ancienne en place. La nouvelle version rouvre la fenêtre (`ofa://window`) :
/// la mise à jour a été lancée depuis elle, elle ne doit pas disparaître.
pub fn self_replace_script(pid: u32, built: &str, installed: &str) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let (src, dest, new) = (
        quote(built),
        quote(installed),
        quote(&format!("{installed}.new")),
    );
    format!(
        "n=0; while kill -0 {pid} 2>/dev/null; do [ $n -ge 150 ] && exit 1; n=$((n+1)); sleep 0.2; done; \
         rm -rf {new}; cp -R {src} {new} && rm -rf {dest} && mv {new} {dest}; open -n -a {dest} 'ofa://window'"
    )
}

/// Où installer OFA : là où il tourne, sauf s'il tourne depuis un dossier de
/// compilation (le remplacer effacerait l'app qu'on vient de construire).
pub fn self_install_path(running: &str) -> String {
    if is_build_copy(running) {
        "/Applications/OFA.app".to_owned()
    } else {
        running.to_owned()
    }
}

/// Dossier où installer un outil (`INSTALL_DIR` de `make place`) : là où il est
/// déjà installé (une mise à jour le remplace sur place), sinon à côté d'OFA
/// (ex. `~/Applications` pour qui n'a pas les droits sur `/Applications`).
/// Une copie de compilation ne compte pas : `/Applications` par défaut.
pub fn install_dir(installed_tool: Option<&str>, ofa: &str) -> String {
    let parent = |path: &str| {
        path.trim_end_matches('/')
            .rsplit_once('/')
            .map(|(dir, _)| dir.to_owned())
            .filter(|dir| !dir.is_empty())
    };
    installed_tool
        .filter(|p| !is_build_copy(p))
        .and_then(parent)
        .or_else(|| Some(ofa).filter(|p| !is_build_copy(p)).and_then(parent))
        .unwrap_or_else(|| "/Applications".to_owned())
}

/// Une app dans `target/…` est une copie de compilation, pas une app installée.
pub fn is_build_copy(path: &str) -> bool {
    path.contains("/target/release/") || path.contains("/target/debug/")
}

/// File des compilations : une seule à la fois, dans l'ordre demandé.
#[derive(Debug, Default)]
pub struct Queue {
    waiting: VecDeque<String>,
    current: Option<String>,
}

impl Queue {
    /// Ajoute un outil (une seule fois). Vrai s'il doit démarrer tout de suite.
    pub fn push(&mut self, id: &str) -> bool {
        if self.current.as_deref() == Some(id) || self.waiting.iter().any(|w| w == id) {
            return false;
        }
        if self.current.is_none() {
            self.current = Some(id.to_owned());
            true
        } else {
            self.waiting.push_back(id.to_owned());
            false
        }
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn is_waiting(&self, id: &str) -> bool {
        self.waiting.iter().any(|w| w == id)
    }

    /// La compilation en cours est finie : la suivante, s'il y en a une.
    pub fn finish(&mut self) -> Option<String> {
        self.current = self.waiting.pop_front();
        self.current.clone()
    }

    /// Retire un outil en attente (annulation avant son tour).
    pub fn remove(&mut self, id: &str) {
        self.waiting.retain(|w| w != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_follow_the_make_output() {
        let mut state = BuildState::start(false);
        assert_eq!(state.label(), "Compilation… 5 %");
        for _ in 0..8 {
            state.advance("   Compiling objc2 v0.6.5");
        }
        assert_eq!(state.progress(), 0.05 + 0.75 * 0.5);
        state.advance("    Finished `release` profile [optimized] target(s) in 41.2s");
        assert!(matches!(
            state,
            BuildState::Running {
                stage: Stage::Signature,
                ..
            }
        ));
        state.advance("NFP.app 0.2.0 (312) signé avec « SKStudio Dev » → …");
        assert!(matches!(
            state,
            BuildState::Running {
                stage: Stage::Installation,
                ..
            }
        ));
        assert_eq!(state.label(), "Installation… 95 %");
    }

    #[test]
    fn a_pull_comes_before_the_compilation() {
        let mut state = BuildState::start(true);
        assert_eq!(state.label(), "Téléchargement… 2 %");
        state.advance("Updating 28d604f..7a71526");
        assert!(state.progress() < 0.05);
        state.advance("./scripts/bundle.sh nfp");
        assert_eq!(state.label(), "Compilation… 5 %");
        let failed = ["fatal: Not possible to fast-forward, aborting.".to_owned()];
        assert!(error_line(&failed).starts_with("fatal:"));
    }

    #[test]
    fn progress_never_goes_backwards_or_past_its_stage() {
        let mut state = BuildState::start(false);
        let mut last = state.progress();
        for _ in 0..500 {
            state.advance("Compiling x");
            assert!(state.progress() >= last && state.progress() < 0.8);
            last = state.progress();
        }
    }

    #[test]
    fn the_useful_error_line_is_kept() {
        let lines: Vec<String> = [
            "   Compiling nfp v0.2.0",
            "error[E0425]: cannot find value `x` in this scope",
            "  --> src/lib.rs:3:5",
            "make: *** [bundle] Error 101",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            error_line(&lines),
            "error[E0425]: cannot find value `x` in this scope"
        );
        assert_eq!(error_line(&["".into(), "fin".into(), "".into()]), "fin");
        assert_eq!(error_line(&[]), "raison inconnue");
        assert!(error_line(&["e".repeat(300)]).ends_with('…'));
    }

    #[test]
    fn failed_builds_say_where() {
        let state = BuildState::Failed {
            stage: Stage::Signature,
            message: "codesign a échoué".into(),
        };
        assert_eq!(
            state.label(),
            "Échec à l'étape Signature : codesign a échoué"
        );
        assert!(!state.is_active());
        assert!(BuildState::Queued.is_active());
    }

    #[test]
    fn only_main_is_built() {
        assert_eq!(branch_problem(Some("main")), None);
        assert_eq!(branch_problem(None), None, "pas un dépôt git : on compile");
        let message = branch_problem(Some("nff-j7-defilement")).unwrap();
        assert!(message.contains("« nff-j7-defilement »"));
        assert!(message.contains("git switch main"));
        assert!(
            branch_problem(Some("HEAD"))
                .unwrap()
                .contains("aucune branche")
        );
    }

    #[test]
    fn plist_values_are_read() {
        let plist = "<dict>\n\t<key>CFBundleName</key>\n\t<string>NFP</string>\n\t<key>CFBundleExecutable</key>\n\t<string>nfp</string>\n</dict>";
        assert_eq!(plist_string(plist, "CFBundleName").as_deref(), Some("NFP"));
        assert_eq!(
            plist_string(plist, "CFBundleExecutable").as_deref(),
            Some("nfp")
        );
        assert_eq!(plist_string(plist, "Absent"), None);
    }

    #[test]
    fn ofa_replaces_the_installed_app_never_its_own_build() {
        assert_eq!(
            self_install_path("/dossier/Toolbox/target/release/OFA.app"),
            "/Applications/OFA.app"
        );
        assert_eq!(
            self_install_path("/dossier/Applications/OFA.app"),
            "/dossier/Applications/OFA.app"
        );
        let script = self_replace_script(42, "/a b/OFA.app", "/Applications/l'app.app");
        assert!(script.contains("kill -0 42"));
        assert!(!script.contains("pgrep"), "jamais par nom de processus");
        assert!(script.contains("cp -R '/a b/OFA.app' '/Applications/l'\\''app.app.new'"));
        assert!(
            script.ends_with("open -n -a '/Applications/l'\\''app.app' 'ofa://window'"),
            "la nouvelle version rouvre la fenêtre"
        );
    }

    #[test]
    fn tools_install_where_they_are_or_next_to_ofa() {
        let home_ofa = "/Users/moi/Applications/OFA.app";
        assert_eq!(install_dir(None, home_ofa), "/Users/moi/Applications");
        assert_eq!(
            install_dir(Some("/Applications/NFM.app"), home_ofa),
            "/Applications",
            "une mise à jour remplace l'app sur place"
        );
        assert_eq!(install_dir(None, "/Applications/OFA.app"), "/Applications");
        let build = "/x/Toolbox/target/release/OFA.app";
        assert_eq!(install_dir(None, build), "/Applications");
        assert_eq!(
            install_dir(Some("/x/Toolbox/target/release/NFM.app"), home_ofa),
            "/Users/moi/Applications"
        );
    }

    #[test]
    fn one_build_at_a_time_in_order() {
        let mut queue = Queue::default();
        assert!(queue.push("nfp"));
        assert!(!queue.push("nff"));
        assert!(!queue.push("nfm"));
        assert!(!queue.push("nff"), "jamais deux fois");
        assert!(queue.is_waiting("nff"));
        queue.remove("nff");
        assert_eq!(queue.current(), Some("nfp"));
        assert_eq!(queue.finish().as_deref(), Some("nfm"));
        assert_eq!(queue.finish(), None);
        assert!(queue.push("nfp"), "file vide : démarre tout de suite");
    }
}
