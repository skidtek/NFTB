//! Une copie capturée : ses formats bruts, son type, son empreinte et son texte cherchable.

use sha2::{Digest, Sha256};

/// Horodatage en secondes depuis l'epoch Unix (UTC).
pub type Timestamp = i64;

/// Identifiants pasteboard (UTI) reconnus.
pub mod uti {
    pub const PLAIN_TEXT: &str = "public.utf8-plain-text";
    pub const RTF: &str = "public.rtf";
    pub const RTFD: &str = "com.apple.flat-rtfd";
    pub const HTML: &str = "public.html";
    pub const PNG: &str = "public.png";
    pub const TIFF: &str = "public.tiff";
    pub const JPEG: &str = "public.jpeg";
    pub const HEIC: &str = "public.heic";
    pub const FILE_URL: &str = "public.file-url";
    pub const URL: &str = "public.url";
    pub const COLOR: &str = "com.apple.cocoa.pasteboard.color";

    pub const IMAGES: [&str; 4] = [PNG, TIFF, JPEG, HEIC];
    pub const RICH_TEXT: [&str; 3] = [RTF, RTFD, HTML];
}

/// Un format brut d'un élément du presse-papiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    /// Rang de l'élément dans le presse-papiers (plusieurs fichiers = plusieurs éléments).
    pub item_index: u32,
    pub uti: String,
    pub data: Vec<u8>,
}

/// L'app au premier plan au moment de la copie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceApp {
    pub bundle_id: String,
    pub name: String,
}

/// Type d'un élément de l'historique (spec : filtres par type).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Text,
    RichText,
    Image,
    File,
    Link,
    Color,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Text,
        Kind::RichText,
        Kind::Image,
        Kind::File,
        Kind::Link,
        Kind::Color,
    ];

    /// Code stocké en base.
    pub fn code(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::RichText => "rich",
            Self::Image => "image",
            Self::File => "file",
            Self::Link => "link",
            Self::Color => "color",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.code() == code)
    }

    /// Libellé affiché.
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Texte",
            Self::RichText => "Texte riche",
            Self::Image => "Image",
            Self::File => "Fichier",
            Self::Link => "Lien",
            Self::Color => "Couleur",
        }
    }
}

/// Une copie telle que lue dans le presse-papiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capture {
    pub formats: Vec<Format>,
    pub source: Option<SourceApp>,
}

/// Longueur maximale de l'aperçu stocké.
pub(crate) const PREVIEW_CHARS: usize = 500;
/// Longueur maximale du texte indexé pour la recherche.
const SEARCH_CHARS: usize = 20_000;

impl Capture {
    fn first(&self, uti: &str) -> Option<&Format> {
        self.formats.iter().find(|f| f.uti == uti)
    }

    fn has(&self, uti: &str) -> bool {
        self.first(uti).is_some()
    }

    /// Le texte brut du premier élément, s'il y en a un.
    pub fn plain_text(&self) -> Option<String> {
        self.formats
            .iter()
            .find(|f| f.uti == uti::PLAIN_TEXT && f.item_index == 0)
            .map(|f| String::from_utf8_lossy(&f.data).into_owned())
    }

    /// Les chemins des fichiers copiés.
    pub fn file_paths(&self) -> Vec<String> {
        self.formats
            .iter()
            .filter(|f| f.uti == uti::FILE_URL)
            .filter_map(|f| file_url_to_path(&String::from_utf8_lossy(&f.data)))
            .collect()
    }

    /// Taille totale des formats, en octets.
    pub fn byte_size(&self) -> usize {
        self.formats.iter().map(|f| f.data.len()).sum()
    }

    /// Type de l'élément, du plus spécifique au plus général.
    pub fn kind(&self) -> Kind {
        if self.has(uti::FILE_URL) {
            return Kind::File;
        }
        let text = self.plain_text();
        let text = text.as_deref().map(str::trim);
        if self.has(uti::COLOR) || text.is_some_and(is_hex_color) {
            return Kind::Color;
        }
        if uti::IMAGES.iter().any(|u| self.has(u)) && text.is_none() {
            return Kind::Image;
        }
        if text.is_some_and(is_url) || (text.is_none() && self.has(uti::URL)) {
            return Kind::Link;
        }
        if uti::RICH_TEXT.iter().any(|u| self.has(u)) {
            return Kind::RichText;
        }
        if text.is_some() {
            return Kind::Text;
        }
        if uti::IMAGES.iter().any(|u| self.has(u)) {
            return Kind::Image;
        }
        Kind::Text
    }

    /// Le contenu qui définit l'élément : deux copies de même contenu sont un doublon,
    /// même si l'app d'origine ou les formats annexes diffèrent.
    fn primary_content(&self, kind: Kind) -> Vec<u8> {
        let text = || self.plain_text().map(String::into_bytes);
        let first_of = |utis: &[&str]| {
            utis.iter()
                .find_map(|u| self.first(u))
                .map(|f| f.data.clone())
        };
        let content = match kind {
            Kind::Text | Kind::RichText | Kind::Link => text()
                .or_else(|| first_of(&uti::RICH_TEXT))
                .or_else(|| first_of(&[uti::URL])),
            Kind::Color => text().or_else(|| first_of(&[uti::COLOR])),
            Kind::Image => first_of(&uti::IMAGES),
            Kind::File => Some(self.file_paths().join("\n").into_bytes()),
        };
        content.unwrap_or_else(|| self.formats.iter().flat_map(|f| f.data.clone()).collect())
    }

    /// Empreinte SHA-256 (hexadécimal) du contenu, pour le dédoublonnage.
    pub fn fingerprint(&self) -> String {
        let kind = self.kind();
        // Texte, texte riche et lien partagent une même famille : le même texte
        // copié depuis une page web puis depuis un terminal reste un seul élément.
        let family = match kind {
            Kind::Text | Kind::RichText | Kind::Link | Kind::Color => "text",
            Kind::Image => "image",
            Kind::File => "file",
        };
        let mut hasher = Sha256::new();
        hasher.update(family.as_bytes());
        hasher.update([0]);
        hasher.update(self.primary_content(kind));
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Aperçu court affiché dans les cartes.
    pub fn preview(&self) -> String {
        let text = match self.kind() {
            Kind::File => self
                .file_paths()
                .iter()
                .map(|p| file_name(p).to_owned())
                .collect::<Vec<_>>()
                .join(", "),
            Kind::Image => String::new(),
            _ => self.plain_text().unwrap_or_default(),
        };
        truncate(text.trim(), PREVIEW_CHARS)
    }

    /// Texte indexé pour la recherche plein texte.
    pub fn search_text(&self) -> String {
        let text = match self.kind() {
            Kind::File => self.file_paths().join("\n"),
            Kind::Image => String::new(),
            _ => self.plain_text().unwrap_or_default(),
        };
        truncate(&text, SEARCH_CHARS)
    }
}

/// Coupe à `max` caractères sans casser un caractère.
fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

/// `#RRGGBB` (le `#` est obligatoire).
pub fn is_hex_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Une URL web seule (http ou https, sans espace).
pub fn is_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    rest.is_some_and(|r| r.contains('.') && !r.starts_with('.'))
        && !text.chars().any(char::is_whitespace)
}

/// Domaine d'une URL web, sans `www.` : `https://www.apple.com/fr/` → `apple.com`.
pub fn link_domain(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then_some(host)
}

/// Composantes d'une couleur `#RRGGBB`.
pub fn hex_rgb(text: &str) -> Option<(u8, u8, u8)> {
    let text = text.trim();
    if !is_hex_color(text) {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(&text[i..i + 2], 16).ok();
    Some((channel(1)?, channel(3)?, channel(5)?))
}

/// `file:///tmp/Mon%20fichier.pdf` → `/tmp/Mon fichier.pdf`.
pub fn file_url_to_path(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    Some(percent_decode(path))
}

/// Dernier composant d'un chemin.
pub fn file_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(byte) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn format(uti: &str, data: &[u8]) -> Format {
        Format {
            item_index: 0,
            uti: uti.into(),
            data: data.to_vec(),
        }
    }

    pub fn text(content: &str) -> Capture {
        Capture {
            formats: vec![format(uti::PLAIN_TEXT, content.as_bytes())],
            source: None,
        }
    }

    #[test]
    fn classifies_each_kind() {
        assert_eq!(text("bonjour").kind(), Kind::Text);
        assert_eq!(text("https://skstudio.fr/nfp").kind(), Kind::Link);
        assert_eq!(text("#F97316").kind(), Kind::Color);
        let rich = Capture {
            formats: vec![
                format(uti::PLAIN_TEXT, b"gras"),
                format(uti::RTF, b"{\\rtf1 gras}"),
            ],
            source: None,
        };
        assert_eq!(rich.kind(), Kind::RichText);
        let image = Capture {
            formats: vec![format(uti::PNG, &[137, 80, 78, 71])],
            source: None,
        };
        assert_eq!(image.kind(), Kind::Image);
        let file = Capture {
            formats: vec![format(uti::FILE_URL, b"file:///tmp/Rapport%20final.pdf")],
            source: None,
        };
        assert_eq!(file.kind(), Kind::File);
        assert_eq!(file.preview(), "Rapport final.pdf");
        let color = Capture {
            formats: vec![format(uti::COLOR, &[1, 2, 3])],
            source: None,
        };
        assert_eq!(color.kind(), Kind::Color);
    }

    #[test]
    fn text_with_spaces_is_not_a_link_and_partial_hex_is_not_a_color() {
        assert_eq!(text("voir https://skstudio.fr").kind(), Kind::Text);
        assert_eq!(text("https://").kind(), Kind::Text);
        assert_eq!(text("#F9731").kind(), Kind::Text);
        assert_eq!(text("F97316").kind(), Kind::Text);
    }

    #[test]
    fn same_text_from_rich_and_plain_sources_is_one_item() {
        let rich = Capture {
            formats: vec![
                format(uti::HTML, b"<b>Bonjour</b>"),
                format(uti::PLAIN_TEXT, b"Bonjour"),
            ],
            source: Some(SourceApp {
                bundle_id: "com.apple.Safari".into(),
                name: "Safari".into(),
            }),
        };
        assert_eq!(rich.fingerprint(), text("Bonjour").fingerprint());
        assert_ne!(text("Bonjour").fingerprint(), text("Bonsoir").fingerprint());
    }

    #[test]
    fn file_paths_are_decoded() {
        assert_eq!(
            file_url_to_path("file:///tmp/%C3%A9t%C3%A9.txt").as_deref(),
            Some("/tmp/été.txt")
        );
        assert_eq!(file_url_to_path("https://x"), None);
        assert_eq!(file_name("/a/b/c.txt"), "c.txt");
    }

    #[test]
    fn percent_followed_by_accent_does_not_panic() {
        assert_eq!(
            file_url_to_path("file:///tmp/100%é.txt").as_deref(),
            Some("/tmp/100%é.txt")
        );
    }

    #[test]
    fn link_domains_and_hex_colors() {
        assert_eq!(
            link_domain("https://www.apple.com/fr/mac/"),
            Some("apple.com")
        );
        assert_eq!(
            link_domain("https://user@example.org:8443/x?y"),
            Some("example.org")
        );
        assert_eq!(link_domain("pas une url"), None);
        assert_eq!(hex_rgb("#F97316"), Some((0xF9, 0x73, 0x16)));
        assert_eq!(hex_rgb(" #f97316 "), Some((0xF9, 0x73, 0x16)));
        assert_eq!(hex_rgb("#F9731"), None);
    }

    #[test]
    fn preview_is_truncated_on_char_boundaries() {
        let long = "é".repeat(800);
        assert_eq!(text(&long).preview().chars().count(), PREVIEW_CHARS);
    }
}
