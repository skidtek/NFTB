//! Couleurs prélevées par la pipette : formats de sortie, conversion HSL,
//! historique. Les composantes arrivent déjà converties (sRGB, ou Display P3
//! si l'utilisateur garde l'espace de l'écran).

/// Une couleur, composantes de 0 à 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

/// Espace des composantes : sRGB (défaut) ou Display P3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Space {
    #[default]
    Srgb,
    DisplayP3,
}

/// Formats de sortie (spec : `colorDefaultFormat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    #[default]
    Hex,
    Rgb,
    Css,
    Hsl,
    SwiftUi,
    NsColor,
}

impl Format {
    pub const ALL: [Self; 6] = [
        Self::Hex,
        Self::Rgb,
        Self::Css,
        Self::Hsl,
        Self::SwiftUi,
        Self::NsColor,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Rgb => "rgb",
            Self::Css => "css",
            Self::Hsl => "hsl",
            Self::SwiftUi => "swiftui",
            Self::NsColor => "nscolor",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.code() == code)
            .unwrap_or_default()
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "HEX",
            Self::Rgb => "RGB",
            Self::Css => "CSS",
            Self::Hsl => "HSL",
            Self::SwiftUi => "SwiftUI",
            Self::NsColor => "NSColor",
        }
    }
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

impl Rgb {
    pub fn from_bytes(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: f64::from(r) / 255.0,
            g: f64::from(g) / 255.0,
            b: f64::from(b) / 255.0,
        }
    }

    pub fn bytes(self) -> (u8, u8, u8) {
        (byte(self.r), byte(self.g), byte(self.b))
    }

    /// `#FF9F0A`.
    pub fn hex(self) -> String {
        let (r, g, b) = self.bytes();
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.trim().strip_prefix('#').filter(|h| h.len() == 6)?;
        let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Self::from_bytes(part(0)?, part(2)?, part(4)?))
    }

    /// Teinte (degrés), saturation et luminosité (%), arrondies.
    pub fn hsl(self) -> (u16, u8, u8) {
        let (r, g, b) = (self.r, self.g, self.b);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = (max + min) / 2.0;
        let d = max - min;
        if d.abs() < f64::EPSILON {
            return (0, 0, (l * 100.0).round() as u8);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if (max - r).abs() < f64::EPSILON {
            60.0 * (((g - b) / d).rem_euclid(6.0))
        } else if (max - g).abs() < f64::EPSILON {
            60.0 * ((b - r) / d + 2.0)
        } else {
            60.0 * ((r - g) / d + 4.0)
        };
        (
            (h.round() as u16) % 360,
            (s * 100.0).round() as u8,
            (l * 100.0).round() as u8,
        )
    }

    /// Le texte copié pour ce format. En Display P3, HEX et RGB gardent les
    /// valeurs brutes et le CSS devient `color(display-p3 …)`.
    pub fn format(self, format: Format, space: Space) -> String {
        let (r8, g8, b8) = self.bytes();
        let (h, s, l) = self.hsl();
        let unit = |v: f64| format!("{:.3}", v.clamp(0.0, 1.0));
        match (format, space) {
            (Format::Hex, _) => self.hex(),
            (Format::Rgb, _) => format!("{r8}, {g8}, {b8}"),
            (Format::Css, Space::Srgb) => format!("rgb({r8} {g8} {b8})"),
            (Format::Css, Space::DisplayP3) => format!(
                "color(display-p3 {} {} {})",
                unit(self.r),
                unit(self.g),
                unit(self.b)
            ),
            (Format::Hsl, _) => format!("hsl({h} {s}% {l}%)"),
            (Format::SwiftUi, Space::Srgb) => format!(
                "Color(red: {}, green: {}, blue: {})",
                unit(self.r),
                unit(self.g),
                unit(self.b)
            ),
            (Format::SwiftUi, Space::DisplayP3) => format!(
                "Color(.displayP3, red: {}, green: {}, blue: {})",
                unit(self.r),
                unit(self.g),
                unit(self.b)
            ),
            (Format::NsColor, Space::Srgb) => format!(
                "NSColor(srgbRed: {}, green: {}, blue: {}, alpha: 1)",
                unit(self.r),
                unit(self.g),
                unit(self.b)
            ),
            (Format::NsColor, Space::DisplayP3) => format!(
                "NSColor(displayP3Red: {}, green: {}, blue: {}, alpha: 1)",
                unit(self.r),
                unit(self.g),
                unit(self.b)
            ),
        }
    }
}

/// Contraste WCAG 2 de deux couleurs sRGB, de 1 (identiques) à 21 (noir et blanc).
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let linear = |v: f64| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Verdict WCAG 2 d'un contraste, pour le texte courant et le grand texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Aaa,
    Aa,
    Fail,
}

impl Verdict {
    /// Texte courant : 4,5:1 (AA), 7:1 (AAA). Grand texte : 3:1 et 4,5:1.
    pub fn of(ratio: f64, large: bool) -> Self {
        let (aa, aaa) = if large { (3.0, 4.5) } else { (4.5, 7.0) };
        if ratio >= aaa {
            Self::Aaa
        } else if ratio >= aa {
            Self::Aa
        } else {
            Self::Fail
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Aaa => "AAA",
            Self::Aa => "AA",
            Self::Fail => "insuffisant",
        }
    }
}

/// « 4,53:1 » : tronqué, pour ne jamais annoncer un seuil qui n'est pas atteint.
pub fn contrast_label(ratio: f64) -> String {
    format!("{:.2}:1", (ratio * 100.0).floor() / 100.0).replace('.', ",")
}

/// Historique des couleurs prélevées : la plus récente d'abord, sans doublon.
pub const HISTORY_MAX: usize = 50;

/// Ajoute `hex` en tête (un doublon remonte), et garde les 50 dernières.
pub fn push_history(history: &mut Vec<String>, hex: &str) {
    history.retain(|h| !h.eq_ignore_ascii_case(hex));
    history.insert(0, hex.to_uppercase());
    history.truncate(HISTORY_MAX);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orange() -> Rgb {
        Rgb::from_bytes(255, 159, 10)
    }

    #[test]
    fn spec_examples() {
        let c = orange();
        assert_eq!(c.format(Format::Hex, Space::Srgb), "#FF9F0A");
        assert_eq!(c.format(Format::Rgb, Space::Srgb), "255, 159, 10");
        assert_eq!(c.format(Format::Css, Space::Srgb), "rgb(255 159 10)");
        assert_eq!(c.format(Format::Hsl, Space::Srgb), "hsl(36 100% 52%)");
        assert_eq!(
            c.format(Format::SwiftUi, Space::Srgb),
            "Color(red: 1.000, green: 0.624, blue: 0.039)"
        );
        assert_eq!(
            c.format(Format::NsColor, Space::Srgb),
            "NSColor(srgbRed: 1.000, green: 0.624, blue: 0.039, alpha: 1)"
        );
        assert_eq!(
            c.format(Format::Css, Space::DisplayP3),
            "color(display-p3 1.000 0.624 0.039)"
        );
    }

    #[test]
    fn wcag_contrast_and_verdicts() {
        let black = Rgb::from_bytes(0, 0, 0);
        let white = Rgb::from_bytes(255, 255, 255);
        assert!((contrast(black, white) - 21.0).abs() < 1e-9);
        assert_eq!(contrast(white, black), contrast(black, white));
        assert!((contrast(white, white) - 1.0).abs() < 1e-9);
        // Référence WCAG : #767676 passe AA sur blanc, #777777 le manque de peu.
        let passes = contrast(Rgb::from_hex("#767676").unwrap(), white);
        let misses = contrast(Rgb::from_hex("#777777").unwrap(), white);
        assert_eq!(Verdict::of(passes, false), Verdict::Aa);
        assert_eq!(Verdict::of(misses, false), Verdict::Fail);
        assert_eq!(Verdict::of(misses, true), Verdict::Aa);
        assert_eq!(Verdict::of(21.0, false), Verdict::Aaa);
        assert_eq!(contrast_label(misses), "4,47:1");
        assert_eq!(contrast_label(4.499), "4,49:1");
    }

    #[test]
    fn hsl_of_greys_and_primaries() {
        assert_eq!(Rgb::from_bytes(128, 128, 128).hsl(), (0, 0, 50));
        assert_eq!(Rgb::from_bytes(0, 0, 255).hsl(), (240, 100, 50));
        assert_eq!(Rgb::from_bytes(0, 255, 0).hsl(), (120, 100, 50));
        assert_eq!(Rgb::from_bytes(255, 0, 255).hsl(), (300, 100, 50));
    }

    #[test]
    fn hex_round_trip_and_codes() {
        assert_eq!(Rgb::from_hex("#ff9f0a"), Some(orange()));
        assert_eq!(Rgb::from_hex("FF9F0A"), None);
        for f in Format::ALL {
            assert_eq!(Format::from_code(f.code()), f);
        }
        assert_eq!(Format::from_code("?"), Format::Hex);
    }

    #[test]
    fn history_keeps_fifty_unique_newest_first() {
        let mut history = Vec::new();
        for i in 0..60u8 {
            push_history(&mut history, &Rgb::from_bytes(i, 0, 0).hex());
        }
        assert_eq!(history.len(), HISTORY_MAX);
        assert_eq!(history[0], "#3B0000");
        push_history(&mut history, "#2a0000");
        assert_eq!(history[0], "#2A0000");
        assert_eq!(history.len(), HISTORY_MAX);
        assert_eq!(history.iter().filter(|h| *h == "#2A0000").count(), 1);
    }
}
