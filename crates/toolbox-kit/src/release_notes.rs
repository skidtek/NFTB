//! Quelles nouveautés montrer après une mise à jour. Pur Rust : testé partout.

/// « 0.3.1 » → (0, 3, 1) ; `None` si ce n'est pas une version.
pub type Version = (u32, u32, u32);

pub fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text.trim().split('.').map(|n| n.parse::<u32>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

/// Rangs des nouveautés à montrer, les plus récentes d'abord.
///
/// `seen` : dernière version lancée sur ce Mac, `None` si elle est inconnue. C'est
/// le cas d'une première installation (rien à montrer : tout est nouveau), mais
/// aussi d'une mise à jour depuis une version qui ne la notait pas (`existing_user`).
pub fn unseen(
    versions: &[&str],
    seen: Option<Version>,
    current: Version,
    existing_user: bool,
) -> Vec<usize> {
    if seen.is_none() && !existing_user {
        return Vec::new();
    }
    newest_first(versions, |v| v <= current && seen.is_none_or(|s| v > s))
}

/// Rangs de toutes les nouveautés jusqu'à `current`, les plus récentes d'abord.
pub fn all(versions: &[&str], current: Version) -> Vec<usize> {
    newest_first(versions, |v| v <= current)
}

fn newest_first(versions: &[&str], keep: impl Fn(Version) -> bool) -> Vec<usize> {
    let mut kept: Vec<(Version, usize)> = versions
        .iter()
        .enumerate()
        .filter_map(|(index, text)| Some((parse_version(text)?, index)))
        .filter(|(version, _)| keep(*version))
        .collect();
    // Tri stable : dans une même version, l'ordre de la liste est gardé.
    kept.sort_by_key(|(version, _)| std::cmp::Reverse(*version));
    kept.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: [&str; 4] = ["0.3.0", "0.3.0", "0.4.0", "0.10.0"];

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(parse_version("0.10.2"), Some((0, 10, 2)));
        assert!(parse_version("0.10.0") > parse_version("0.9.9"));
        for bad in ["?", "", "1.2", "1.2.3.4", "1.2.x"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_update_shows_only_what_is_new() {
        assert_eq!(unseen(&NOTES, Some((0, 2, 0)), (0, 4, 0), true), [2, 0, 1]);
        assert_eq!(unseen(&NOTES, Some((0, 3, 0)), (0, 4, 1), true), [2]);
        // Déjà vue, ou plus récente que l'app : rien.
        assert!(unseen(&NOTES, Some((0, 4, 0)), (0, 4, 0), true).is_empty());
        assert!(unseen(&NOTES, Some((0, 4, 0)), (0, 3, 0), true).is_empty());
    }

    #[test]
    fn a_first_install_shows_nothing_but_an_old_user_sees_everything() {
        assert!(unseen(&NOTES, None, (0, 4, 0), false).is_empty());
        assert_eq!(unseen(&NOTES, None, (0, 4, 0), true), [2, 0, 1]);
        assert_eq!(all(&NOTES, (0, 10, 0)), [3, 2, 0, 1]);
    }
}
