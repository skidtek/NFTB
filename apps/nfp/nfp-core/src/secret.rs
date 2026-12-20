//! Mots de passe que rien ne signale.
//!
//! Une app de coffre marque ses copies, ou figure parmi les apps exclues. Son
//! extension de navigateur, non : elle copie par le navigateur, en texte ordinaire.
//! Restent deux indices : l'allure du texte, et le coffre qui vide le
//! presse-papiers peu après la copie.

use crate::capture::{Capture, Kind, Timestamp, is_hex_color, is_url, uti};

const MIN_LENGTH: usize = 8;
const MAX_LENGTH: usize = 128;
/// Longueur à partir de laquelle deux sortes de caractères suffisent.
const LONG: usize = 12;

/// Ponctuation courante des noms, versions et références : elle ne dit rien.
const ORDINARY: &str = "-_.,:;/\\'’\"()[]{}<>|`°";
/// Ponctuation de code, de chemin ou d'adresse.
const CODE: &str = "=:;/\\'\"()[]{}<>|`,";

/// Mots de deux lettres courants dans les noms de code et de fichier.
const SHORT_WORDS: [&str; 27] = [
    "as", "at", "by", "db", "de", "do", "du", "en", "et", "go", "id", "if", "in", "io", "ip", "is",
    "la", "le", "no", "of", "ok", "on", "or", "os", "to", "ui", "up",
];

/// Délai maximal entre une copie et l'effacement par le coffre : 5 minutes est le
/// plus long réglage courant, plus une marge.
const CLEAR_WINDOW: Timestamp = 5 * 60 + 15;
/// Au-delà, ce n'est pas un mot de passe ni une phrase de passe.
const MAX_SECRET_CHARS: usize = 256;

impl Capture {
    /// Le texte copié a-t-il l'allure d'un mot de passe ?
    pub fn looks_like_password(&self) -> bool {
        matches!(self.kind(), Kind::Text | Kind::RichText)
            && self
                .plain_text()
                .is_some_and(|t| looks_like_password(t.trim()))
    }

    /// Copie vide, ou faite de caractères nuls : c'est ainsi que les coffres
    /// effacent le presse-papiers. Une espace ou une ligne vide n'en est pas une.
    pub fn is_cleared(&self) -> bool {
        self.kind() == Kind::Text
            && !self
                .formats
                .iter()
                .any(|f| uti::IMAGES.contains(&f.uti.as_str()))
            && self
                .plain_text()
                .is_some_and(|t| t.chars().all(|c| c == '\0'))
    }
}

/// Un seul mot, sans allure de nom, d'adresse ni de référence, qui mêle les sortes
/// de caractères. Un tri prudent, qui ne peut pas être parfait : une phrase de
/// passe faite de mots courants lui échappe.
pub fn looks_like_password(text: &str) -> bool {
    let length = text.chars().count();
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&length)
        || text.chars().any(|c| c.is_whitespace() || c.is_control())
        || is_hex_color(text)
        || is_url(text)
        || text.contains("://")
        || is_address(text)
        || is_identifier(text)
    {
        return false;
    }
    let lower = text.contains(char::is_lowercase);
    let upper = text.contains(char::is_uppercase);
    let digit = text.contains(|c: char| c.is_ascii_digit());
    let symbol = text.contains(|c: char| !c.is_alphanumeric() && !ORDINARY.contains(c));
    // Sans minuscule : numéro de série, IBAN, référence de commande.
    if !lower {
        return false;
    }
    let sorts = [lower, upper, digit, symbol].iter().filter(|s| **s).count();
    if is_apple_password(text) {
        return true;
    }
    // Choisi par une personne : « Soleil2024! ». Pas une mention ni un mot-dièse.
    if sorts == 4 && !text.contains(|c| CODE.contains(c)) && !text.starts_with(['@', '#', '$']) {
        return true;
    }
    let (chunks, noise) = noise(text);
    chunks >= 4
        && match sorts {
            2 => length >= LONG && noise >= 0.5,
            _ => noise >= 0.4 || (length >= LONG && noise >= 0.2 && wedged_digits(text) >= 2),
        }
}

/// Adresse e-mail, ou site sans `https://` (`youtu.be/…`).
fn is_address(text: &str) -> bool {
    let is_domain = |host: &str| {
        host.rsplit_once('.').is_some_and(|(name, suffix)| {
            !name.is_empty()
                && suffix.len() >= 2
                && suffix.chars().all(|c| c.is_ascii_lowercase())
                && host
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-".contains(c))
        })
    };
    let host = text.split(['/', '?', '#']).next().unwrap_or(text);
    is_domain(host)
        || text
            .rsplit_once('@')
            .is_some_and(|(name, domain)| !name.is_empty() && is_domain(domain))
}

/// Empreinte (commit Git, SHA-256) ou UUID : de l'hexadécimal d'une seule casse.
fn is_identifier(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
        && !(text.contains(|c: char| c.is_ascii_lowercase())
            && text.contains(|c: char| c.is_ascii_uppercase()))
}

/// Mot de passe proposé par Apple : trois groupes de six, avec majuscule et chiffre.
fn is_apple_password(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 3
        && groups
            .iter()
            .all(|g| g.len() == 6 && g.chars().all(|c| c.is_ascii_alphanumeric()))
        && text.contains(|c: char| c.is_ascii_uppercase())
        && text.contains(|c: char| c.is_ascii_digit())
}

/// Nombre de groupes de chiffres coincés entre deux lettres : `k7Pq42mz` en a deux.
fn wedged_digits(text: &str) -> usize {
    text.split(|c: char| !c.is_alphanumeric())
        .map(|block| {
            let inner = block.trim_matches(|c: char| c.is_ascii_digit());
            inner
                .split(char::is_alphabetic)
                .filter(|digits| !digits.is_empty())
                .count()
        })
        .sum()
}

/// Nombre de morceaux de lettres (`getUserById` en a quatre), et part des lettres
/// qui n'appartiennent pas à un morceau prononçable.
fn noise(text: &str) -> (usize, f64) {
    let mut chunks: Vec<String> = Vec::new();
    let mut previous: Option<char> = None;
    let mut letters = text.chars().peekable();
    while let Some(c) = letters.next() {
        if c.is_alphabetic() {
            // `getUser` → get, User ; `URLSession` → URL, Session.
            let starts_word = c.is_uppercase()
                && previous.is_some_and(|p| {
                    p.is_lowercase() || letters.peek().is_some_and(|next| next.is_lowercase())
                });
            let joins = previous.is_some_and(char::is_alphabetic) && !starts_word;
            match chunks.last_mut() {
                Some(chunk) if joins => chunk.push(c),
                _ => chunks.push(c.to_string()),
            }
        }
        previous = Some(c);
    }
    let letters: usize = chunks.iter().map(|c| c.chars().count()).sum();
    let noisy: usize = chunks
        .iter()
        .filter(|c| !is_pronounceable(c))
        .map(|c| c.chars().count())
        .sum();
    (chunks.len(), noisy as f64 / letters.max(1) as f64)
}

/// Un morceau de mot : mot court connu, ou trois lettres au moins avec une voyelle,
/// jamais quatre consonnes de suite, majuscules au début seulement ou partout.
fn is_pronounceable(chunk: &str) -> bool {
    if chunk.chars().count() < 3 {
        return SHORT_WORDS.contains(&chunk.to_lowercase().as_str());
    }
    let vowel = |c: char| !c.is_ascii() || "aeiouyAEIOUY".contains(c);
    let longest = chunk
        .split(vowel)
        .map(|run| run.chars().count())
        .max()
        .unwrap_or(0);
    let tail_lower = chunk.chars().skip(1).all(char::is_lowercase);
    let all_upper = chunk.chars().all(char::is_uppercase);
    chunk.contains(vowel) && longest < 4 && (tail_lower || all_upper)
}

/// La dernière copie enregistrée, tant qu'elle est encore dans le presse-papiers :
/// si un coffre le vide, c'était un mot de passe.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct LastCopy(Option<(i64, Timestamp)>);

impl LastCopy {
    /// Une copie vient d'être enregistrée sous cet identifiant. Seul un texte court,
    /// d'une ligne, peut être un mot de passe.
    pub fn of(item_id: i64, capture: &Capture, now: Timestamp) -> Self {
        let short_line = matches!(capture.kind(), Kind::Text | Kind::RichText)
            && capture.plain_text().is_some_and(|t| {
                let t = t.trim_end_matches(['\r', '\n']);
                t.chars().count() <= MAX_SECRET_CHARS && !t.contains(['\r', '\n'])
            });
        Self(short_line.then_some((item_id, now)))
    }

    /// Le presse-papiers vient d'être vidé : l'élément à oublier, s'il y en a un.
    pub fn cleared(self, now: Timestamp) -> Option<i64> {
        let (id, at) = self.0?;
        (0..=CLEAR_WINDOW).contains(&(now - at)).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::{format, text};

    /// Suite pseudo-aléatoire reproductible (xorshift).
    fn generated(alphabet: &str, length: usize, count: usize) -> Vec<String> {
        let alphabet: Vec<char> = alphabet.chars().collect();
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        (0..count)
            .map(|_| {
                (0..length)
                    .map(|_| {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        alphabet[(state >> 20) as usize % alphabet.len()]
                    })
                    .collect()
            })
            .collect()
    }

    const LOWER: &str = "abcdefghijkmnopqrstuvwxyz";
    const UPPER: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ";
    const DIGITS: &str = "23456789";

    fn caught(alphabet: &str, length: usize) -> f64 {
        let all = generated(alphabet, length, 5000);
        all.iter().filter(|p| looks_like_password(p)).count() as f64 / all.len() as f64
    }

    #[test]
    fn generated_passwords_are_recognised() {
        let letters_digits = format!("{LOWER}{UPPER}{DIGITS}");
        let with_symbols = format!("{letters_digits}!@#$%^&*");
        for (alphabet, length, floor) in [
            (&letters_digits, 14, 0.90),
            (&letters_digits, 20, 0.95),
            (&with_symbols, 14, 0.95),
            (&with_symbols, 20, 0.99),
        ] {
            let rate = caught(alphabet, length);
            assert!(rate >= floor, "{length} caractères : {rate:.3}");
        }
    }

    #[test]
    fn chosen_and_apple_passwords_are_recognised() {
        for p in [
            "Soleil2024!",
            "P@ssw0rd",
            "wyhxyd-0haqpu-tUjvim",
            "x7Kp!2mW",
            "poa256mydgUQ4j",
        ] {
            assert!(looks_like_password(p), "{p}");
        }
    }

    #[test]
    fn everyday_copies_are_kept() {
        for t in [
            "bonjour",
            "Bonjour!",
            "aujourd'hui",
            "anticonstitutionnellement",
            "un mot de passe : x7Kp!2mW",
            "camille.martin2@exemple.fr",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "youtu.be/dQw4w9WgXcQ",
            "ssh://git@exemple.fr:22/Depot2",
            "/Users/camille/Documents/Facture2024.pdf",
            "~/Library/LaunchAgents/com.exemple.App2.plist",
            "IMG_20241220_101533.HEIC",
            "Capture2024-12-20.png",
            "b32186e4c8f1d0a97e55b32186e4c8f1d0a97e55",
            "550e8400-e29b-41d4-a716-446655440000",
            "#FF8A00",
            "0612345678",
            "+33612345678",
            "1234567,89",
            "2026-12-20T10:15:00Z",
            "FR7630006000011234567890189",
            "1Z999AA10123456784",
            "CMD-2024-00123",
            "M4-Pro-16GB",
            "MacBookPro2024",
            "iPhone15ProMax",
            "iPhone15Pro2Max3Go",
            "getUserById2",
            "x86_64-apple-darwin",
            "aarch64-apple-darwin24",
            "NSPasteboardTypeString",
            "URLSessionConfiguration",
            "NSAttributedStringKeyName",
            "JSONDecoderHTTPResponse2",
            "kCGWindowListOptionAll",
            "application/x-www-form-urlencoded",
            "RTCPeerConnection.createOffer",
            "Ubuntu-24.04.1-LTS",
            "Rechtsschutzversicherung2024",
            "SchemaVersion_v12_Final",
            "user_name_2",
            "CGEventPost()",
            "v0.4.0-beta.2",
            "nfp-v0.4.0",
            "Cargo.toml:42",
            "com.skstudio.nfp",
            "self.last_change.set(change)",
            "#Paris2024!",
            "@Camille_92!",
            "192.168.1.12:8080",
            "密码是什么东西呢朋友",
        ] {
            assert!(!looks_like_password(t), "{t}");
        }
    }

    #[test]
    fn only_text_is_judged() {
        assert!(text(" x7Kp!2mW\n").looks_like_password());
        let file = Capture {
            formats: vec![
                format(uti::FILE_URL, b"file:///tmp/x7Kp!2mW"),
                format(uti::PLAIN_TEXT, b"x7Kp!2mW"),
            ],
            source: None,
        };
        assert!(!file.looks_like_password());
    }

    #[test]
    fn vaults_clear_with_nothing_or_null_characters() {
        assert!(text("").is_cleared());
        assert!(text("\0").is_cleared());
        assert!(!text(" ").is_cleared());
        assert!(!text("\n").is_cleared());
        assert!(!text("a").is_cleared());
        let image = Capture {
            formats: vec![format(uti::PLAIN_TEXT, b""), format("public.png", b"x")],
            source: None,
        };
        assert!(!image.is_cleared());
    }

    #[test]
    fn a_short_copy_cleared_soon_after_is_forgotten() {
        let last = LastCopy::of(7, &text("cheval agrafe pile correct"), 1000);
        assert_eq!(last.cleared(1090), Some(7));
        assert_eq!(last.cleared(1000 + CLEAR_WINDOW + 1), None);
        assert_eq!(LastCopy::default().cleared(1001), None);
        for other in ["deux\nlignes", &"a".repeat(300)] {
            assert_eq!(LastCopy::of(7, &text(other), 1000).cleared(1001), None);
        }
    }
}
