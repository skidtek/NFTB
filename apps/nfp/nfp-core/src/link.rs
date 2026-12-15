//! Quels liens peuvent être ouverts pour en tirer un aperçu.
//!
//! Charger une page la fait savoir à son site et peut consommer un lien à usage
//! unique. Dans le doute on s'abstient : la carte garde alors son affichage sans
//! réseau (domaine et adresse).

use crate::capture::{PREVIEW_CHARS, link_domain};

/// Domaines réservés aux réseaux locaux ou privés.
const PRIVATE_SUFFIXES: [&str; 11] = [
    "local",
    "localhost",
    "localdomain",
    "internal",
    "intranet",
    "lan",
    "home",
    "corp",
    "private",
    "test",
    "arpa",
];

/// Mots d'un lien privé ou qui agit quand on l'ouvre, où qu'ils soient.
const ACTION_WORDS: [&str; 26] = [
    "activate",
    "activation",
    "auth",
    "confirm",
    "confirmation",
    "invitation",
    "invite",
    "login",
    "logout",
    "magiclink",
    "oauth",
    "optout",
    "otp",
    "passwd",
    "password",
    "reset",
    "secret",
    "signin",
    "sso",
    "token",
    "unsubscribe",
    "validate",
    "verification",
    "verify",
    "webhook",
    "webhooks",
];

/// Noms de paramètres qui portent un secret. Dans un chemin, ce sont des mots courants
/// (`/magic-keyboard/`, `/code/`).
const SECRET_WORDS: [&str; 21] = [
    "access",
    "accesstoken",
    "apikey",
    "authkey",
    "code",
    "credential",
    "credentials",
    "jwt",
    "key",
    "magic",
    "nonce",
    "oobcode",
    "pass",
    "passcode",
    "pwd",
    "session",
    "sessionid",
    "sid",
    "sig",
    "signature",
    "ticket",
];

/// Paramètres de suivi publicitaire : longs et aléatoires, mais pas secrets.
const TRACKERS: [&str; 9] = [
    "fbclid", "gclid", "dclid", "msclkid", "igshid", "igsh", "gbraid", "wbraid", "si",
];

/// Longueur à partir de laquelle un bloc mêlant lettres et chiffres ressemble à un jeton.
const TOKEN_LENGTH: usize = 16;

/// Vrai si l'adresse peut être chargée pour un aperçu : `https`, site public, et
/// rien qui ressemble à un secret ou à un lien à usage unique.
pub fn previewable(url: &str) -> bool {
    let url = url.trim();
    // Une adresse tronquée par l'aperçu de la carte n'est plus la bonne.
    if url.chars().count() >= PREVIEW_CHARS || url.contains(char::is_whitespace) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    // Identifiants (`https://nom:motdepasse@site`), ou adresse trompeuse.
    if authority.contains(['@', '\\', '[', '%']) {
        return false;
    }
    link_domain(url).is_some_and(is_public_host) && !looks_secret(tail)
}

/// Un nom de domaine public : pas une adresse IP, pas une machine du réseau local.
fn is_public_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let Some((_, suffix)) = host.rsplit_once('.') else {
        return false;
    };
    // Un domaine de premier niveau contient une lettre ; une adresse IP, non
    // (y compris sous sa forme hexadécimale `0x7f.0x1`).
    let numeric = suffix.starts_with(|c: char| c.is_ascii_digit());
    !suffix.is_empty() && !numeric && !PRIVATE_SUFFIXES.contains(&suffix)
}

/// Le chemin, les paramètres ou l'ancre contiennent-ils un secret probable ?
fn looks_secret(tail: &str) -> bool {
    let (tail, fragment) = tail.split_once('#').unwrap_or((tail, ""));
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
    path.split('/').any(|segment| {
        // Un titre d'article (« how-to-reset-a-password ») n'est pas un lien d'action.
        let words: Vec<&str> = words(segment).collect();
        (words.len() <= 3 && words.iter().any(|w| is_in(w, &ACTION_WORDS))) || has_token(segment)
    }) || [query, fragment]
        .into_iter()
        .flat_map(|part| part.split(['&', ';']))
        .any(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or(("", pair));
            !TRACKERS.contains(&name.to_ascii_lowercase().as_str())
                && (words(name).any(|w| is_in(w, &ACTION_WORDS) || is_in(w, &SECRET_WORDS))
                    || has_token(value))
        })
}

/// Découpe `accessToken`, `access_token` et `access-token` en mots.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .flat_map(|chunk| {
            let mut cuts = vec![0];
            let mut previous_lower = false;
            for (at, c) in chunk.char_indices() {
                if c.is_uppercase() && previous_lower {
                    cuts.push(at);
                }
                previous_lower = c.is_lowercase();
            }
            cuts.push(chunk.len());
            cuts.windows(2)
                .map(|w| &chunk[w[0]..w[1]])
                .collect::<Vec<_>>()
        })
        .filter(|word| !word.is_empty())
}

fn is_in(word: &str, list: &[&str]) -> bool {
    list.contains(&word.to_lowercase().as_str())
}

/// Un bloc long mêlant lettres et chiffres, ou un identifiant unique (UUID).
fn has_token(text: &str) -> bool {
    let mixed = |block: &str| {
        block.contains(|c: char| c.is_ascii_digit()) && block.contains(char::is_alphabetic)
    };
    let uuid = || {
        let lengths: Vec<usize> = text
            .split('-')
            .filter(|b| b.chars().all(|c| c.is_ascii_hexdigit()))
            .map(str::len)
            .collect();
        lengths.windows(4).any(|w| w == [4, 4, 4, 12])
    };
    text.split(|c: char| !c.is_alphanumeric())
        .any(|block| block.len() >= TOKEN_LENGTH && mixed(block))
        || uuid()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn all(expected: bool, urls: &[&str]) {
        for url in urls {
            assert_eq!(previewable(url), expected, "{url}");
        }
    }

    #[test]
    fn ordinary_public_pages_are_previewed() {
        all(
            true,
            &[
                "https://www.apple.com/fr/macos/",
                "https://apple.com",
                "https://www.apple.com/fr/shop/product/magic-keyboard",
                " https://github.com/skidtek/NFTB/issues/1 ",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42",
                "https://youtu.be/dQw4w9WgXcQ?si=AbCdEf0123456789xyz",
                "https://fr.wikipedia.org/wiki/Macintosh#Histoire",
                "https://exemple.fr/blog/comment-choisir-un-mac-en-2026",
                "https://exemple.com/how-to-reset-your-password-safely",
                "https://exemple.fr/page?utm_source=lettre&fbclid=IwAR0123456789abcdefghij",
                "https://x.com/apple/status/1234567890123456789",
                "https://exemple.fr:8443/page",
            ],
        );
    }

    #[test]
    fn secrets_and_one_time_links_are_left_alone() {
        all(
            false,
            &[
                "https://exemple.fr/reset?token=abc",
                "https://exemple.fr/?accessToken=abc",
                "https://exemple.fr/cb?access_token=abc",
                "https://exemple.fr/#id_token=abc",
                "https://exemple.fr/reset-password/42",
                "https://exemple.fr/verify/42",
                "https://exemple.fr/unsubscribe?u=1",
                "https://exemple.fr/invite/abc",
                "https://exemple.fr/l/8f3kd92mfk20dkf93mdk",
                "https://exemple.fr/r/123e4567-e89b-12d3-a456-426614174000",
                "https://seau.s3.amazonaws.com/f.pdf?X-Amz-Signature=abc",
                "https://nom:secret@exemple.fr/",
            ],
        );
    }

    #[test]
    fn local_and_unsafe_addresses_are_left_alone() {
        all(
            false,
            &[
                "http://exemple.fr/",
                "ftp://exemple.fr/",
                "https://localhost:3000/",
                "https://192.168.1.1/",
                "https://0x7f.0x1/",
                "https://2130706433/",
                "https://[::1]/",
                "https://imprimante/",
                "https://nas.local/",
                "https://wiki.corp/",
                "https://127.0.0.1./",
                "https://exemple.fr\\@192.168.1.1/",
                "pas une adresse",
                "",
            ],
        );
        let long = format!("https://exemple.fr/{}", "a/".repeat(PREVIEW_CHARS));
        assert!(!previewable(&long));
    }
}
