//! Mise en forme du journal et du diagnostic. Pur Rust : testé partout.

/// Remplace le dossier personnel par « ~ » : il contient le nom du compte.
pub fn hide_home(text: &str, home: &str) -> String {
    let home = home.trim_end_matches('/');
    if home.is_empty() {
        text.to_owned()
    } else {
        text.replace(home, "~")
    }
}

/// Filtre du journal : « info » d'ordinaire ; détaillé, le code de l'app en « debug ».
pub fn filter(initials: &str, detailed: bool) -> String {
    if !detailed {
        return "info".to_owned();
    }
    let app = initials.to_lowercase();
    format!("info,{app}=debug,{app}_core=debug,{app}_macos=debug,toolbox_kit=debug")
}

/// Les `count` dernières lignes.
pub fn tail(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// Un réglage dont le nom vient du code de l'app. Les clés composées (agenda, app
/// exclue, position d'une icône…) peuvent contenir un nom choisi par la personne.
pub fn is_plain_key(key: &str) -> bool {
    key.starts_with(|c: char| c.is_ascii_lowercase())
        && key.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Rapport de plantage de macOS pour ce programme (« nff-2026-12-22-114218.ips »).
pub fn is_crash_report(file: &str, executable: &str) -> bool {
    file.strip_suffix(".ips")
        .and_then(|f| f.strip_prefix(executable))
        .and_then(|f| f.strip_prefix('-'))
        .is_some_and(|date| date.starts_with(|c: char| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_hidden() {
        assert_eq!(
            hide_home(
                "ouvert : /Users/jeanne/Applications/NFF.app",
                "/Users/jeanne/"
            ),
            "ouvert : ~/Applications/NFF.app"
        );
        assert_eq!(hide_home("/tmp", ""), "/tmp");
    }

    #[test]
    fn filter_details_only_our_code() {
        assert_eq!(filter("NFF", false), "info");
        assert!(filter("NFF", true).contains("nff_macos=debug"));
        assert!(filter("NFF", true).starts_with("info,"));
    }

    #[test]
    fn tail_keeps_the_end() {
        assert_eq!(tail("a\nb\nc\n", 2), "b\nc");
        assert_eq!(tail("a", 5), "a");
        assert_eq!(tail("", 5), "");
    }

    #[test]
    fn only_plain_keys() {
        assert!(is_plain_key("exportScale"));
        assert!(!is_plain_key("calendar.Famille"));
        assert!(!is_plain_key("NSStatusItem Preferred Position"));
        assert!(!is_plain_key(""));
    }

    #[test]
    fn crash_reports_of_this_app_only() {
        assert!(is_crash_report("nff-2026-12-22-114218.ips", "nff"));
        assert!(!is_crash_report("nff-essai-2026-12-22.ips", "nff"));
        assert!(!is_crash_report("nfp-2026-12-22-114218.ips", "nff"));
    }
}
