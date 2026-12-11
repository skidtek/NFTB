//! Capture défilante : assemble des images successives d'une même zone pendant que
//! son contenu défile vers le haut. Chaque nouvelle image apporte une bande en bas ;
//! on la trouve en cherchant de combien de lignes le contenu a monté. Les bandes
//! fixes (en-tête, pied de page) ne sont gardées qu'une fois.

/// Octets par pixel (RGBA).
const BPP: usize = 4;

/// Part des lignes non vides qui doivent coïncider pour accepter un décalage.
const MATCH: f64 = 0.92;
/// Concordance suffisante quand le décalage est proche du pas attendu : une page
/// qui se charge au fur et à mesure (images, encarts) change une partie des
/// lignes, mais le défilement, lui, a bien eu lieu.
const NEAR_MATCH: f64 = 0.6;

/// Chaque ligne est vue en bandes verticales ; deux lignes « coïncident » si au plus
/// `TOLERATED` bandes diffèrent. Une barre de défilement qui bouge, un curseur de
/// texte qui clignote ou une petite animation n'empêchent donc pas l'assemblage.
const BANDS: usize = 16;
const TOLERATED: usize = 2;

/// Empreinte d'une ligne : une par bande, et si la ligne est d'une seule couleur.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RowKey {
    bands: [u64; BANDS],
    blank: bool,
}

impl RowKey {
    fn like(&self, other: &Self) -> bool {
        self.bands
            .iter()
            .zip(&other.bands)
            .filter(|(a, b)| a != b)
            .count()
            <= TOLERATED
    }
}

/// Ce qu'a apporté une image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Le contenu a monté de ce nombre de lignes ; elles sont ajoutées.
    Added(usize),
    /// Rien n'a bougé : bas de la page, ou contenu qui ne défile pas.
    Still,
    /// Le contenu a changé sans qu'on retrouve le recouvrement (animation…).
    Lost,
}

/// La partie qui a changé entre deux images de même taille (pixels : x, y,
/// largeur, hauteur), en ignorant les colonnes et lignes presque inchangées (bruit,
/// curseur qui clignote). Sert à trouver, dans une fenêtre entière, la zone qui
/// défile (sans barre latérale ni barre d'outils fixes). `None` : rien n'a changé.
pub fn changed_area(
    a: &[u8],
    b: &[u8],
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    if a.len() != b.len() || a.len() != width * height * BPP || width == 0 || height == 0 {
        return None;
    }
    let mut columns = vec![0usize; width];
    let mut rows = vec![0usize; height];
    let lines = a.chunks_exact(width * BPP).zip(b.chunks_exact(width * BPP));
    for (row, (la, lb)) in rows.iter_mut().zip(lines) {
        let pixels = la.as_chunks::<BPP>().0.iter().zip(lb.as_chunks::<BPP>().0);
        for (column, (pa, pb)) in columns.iter_mut().zip(pixels) {
            if pa != pb {
                *column += 1;
                *row += 1;
            }
        }
    }
    // Une colonne compte si au moins 2 % de ses pixels ont changé (idem en ligne).
    let column_min = (height / 50).max(1);
    let row_min = (width / 50).max(1);
    let x0 = columns.iter().position(|&c| c >= column_min)?;
    let x1 = columns.iter().rposition(|&c| c >= column_min)?;
    let y0 = rows.iter().position(|&c| c >= row_min)?;
    let y1 = rows.iter().rposition(|&c| c >= row_min)?;
    Some((x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// Le rectangle `(x, y, largeur, hauteur)` d'une image RGBA de largeur `width`.
pub fn crop(data: &[u8], width: usize, area: (usize, usize, usize, usize)) -> Vec<u8> {
    let (x, y, w, h) = area;
    let mut out = Vec::with_capacity(w * h * BPP);
    for row in y..y + h {
        let start = (row * width + x) * BPP;
        out.extend_from_slice(&data[start..start + w * BPP]);
    }
    out
}

pub struct Stitcher {
    width: usize,
    height: usize,
    /// L'image assemblée, ligne par ligne, sans le pied de page fixe.
    canvas: Vec<u8>,
    rows: usize,
    previous: Vec<u8>,
    /// Pied de page fixe retiré du bas, remis à la fin.
    footer: Vec<u8>,
    /// Meilleure concordance trouvée à la dernière image (pour le journal).
    last_score: Option<f64>,
}

fn hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn row_key(row: &[u8]) -> RowKey {
    let (pixels, _) = row.as_chunks::<BPP>();
    let blank = pixels.iter().all(|p| *p == pixels[0]);
    let mut bands = [0u64; BANDS];
    let per = pixels.len().div_ceil(BANDS).max(1);
    for (band, chunk) in bands.iter_mut().zip(row.chunks(per * BPP)) {
        *band = hash(chunk);
    }
    RowKey { bands, blank }
}

impl Stitcher {
    /// Commence avec la première image (`width` × `height` pixels RGBA).
    pub fn new(first: &[u8], width: usize, height: usize) -> Self {
        assert_eq!(first.len(), width * height * BPP);
        Self {
            width,
            height,
            canvas: first.to_vec(),
            rows: height,
            previous: first.to_vec(),
            footer: Vec::new(),
            last_score: None,
        }
    }

    /// Part des lignes qui coïncidaient au meilleur décalage, à la dernière image.
    pub fn last_score(&self) -> Option<f64> {
        self.last_score
    }

    pub fn width(&self) -> usize {
        self.width
    }

    /// La dernière image reçue (RGBA).
    pub fn previous(&self) -> &[u8] {
        &self.previous
    }

    /// Hauteur de l'image assemblée, pied de page compris.
    pub fn height(&self) -> usize {
        self.rows + self.footer.len() / (self.width * BPP)
    }

    fn keys(&self, frame: &[u8]) -> Vec<RowKey> {
        frame.chunks_exact(self.width * BPP).map(row_key).collect()
    }

    /// Ajoute l'image suivante. `expected` : de combien de lignes le contenu devrait
    /// avoir monté (pour départager un recouvrement ambigu, ex. page blanche).
    pub fn push(&mut self, frame: &[u8], expected: usize) -> Step {
        if frame.len() != self.previous.len() {
            return Step::Lost;
        }
        let h = self.height;
        let old = self.keys(&self.previous);
        let new = self.keys(frame);
        if old.iter().zip(&new).all(|(a, b)| a.like(b)) {
            return Step::Still;
        }
        // Bandes fixes : lignes identiques à la même place, en haut et en bas. Les
        // lignes vides à leur bord ne comptent pas (une marge blanche qui défile
        // ressemble à une bande fixe).
        let mut top = (0..h).take_while(|&i| old[i].like(&new[i])).count();
        while top > 0 && new[top - 1].blank {
            top -= 1;
        }
        let mut bottom = (0..h - top)
            .take_while(|&i| old[h - 1 - i].like(&new[h - 1 - i]))
            .count();
        while bottom > 0 && new[h - bottom].blank {
            bottom -= 1;
        }
        let moving = h - top - bottom;
        // Décalage : les lignes du haut de la nouvelle image se retrouvent `dy` plus
        // bas dans l'ancienne.
        let mut best: Option<(f64, usize)> = None;
        // Meilleur décalage à moins d'un sixième du pas attendu.
        let mut near: Option<(f64, usize)> = None;
        // Le pas attendu, quand presque tout est vide mais que rien ne le contredit.
        let mut expected_fits = false;
        // Bords de la zone ignorés pour l'alignement : un en-tête ou une barre de
        // saisie translucides changent à chaque pas sans défiler (fenêtres d'apps).
        let edge = moving / 8;
        for dy in 1..moving {
            let span = moving - dy;
            let (mut same, mut counted) = (0usize, 0usize);
            for i in 0..span {
                if i < edge || dy + i + edge >= moving {
                    continue;
                }
                let (a, b) = (&new[top + i], &old[top + dy + i]);
                if a.blank && b.blank {
                    continue;
                }
                counted += 1;
                same += usize::from(a.like(b));
            }
            if counted < 4 {
                expected_fits |= dy == expected && same == counted;
                continue;
            }
            let score = same as f64 / counted as f64;
            let closer = |d: usize| d.abs_diff(expected);
            let better = match best {
                None => true,
                Some((s, d)) => {
                    score > s + 1e-9 || ((score - s).abs() < 1e-9 && closer(dy) < closer(d))
                }
            };
            if better {
                best = Some((score, dy));
            }
            if expected > 0
                && dy.abs_diff(expected) <= expected / 6
                && near.is_none_or(|(s, _)| score > s + 1e-9)
            {
                near = Some((score, dy));
            }
        }
        self.last_score = best.map(|(score, _)| score);
        let dy = match best {
            Some((score, dy)) if score >= MATCH => dy,
            // La page se charge en défilant : assez de lignes concordent au pas attendu.
            _ if near.is_some_and(|(score, _)| score >= NEAR_MATCH) => {
                near.map_or(expected, |(_, dy)| dy)
            }
            // Recouvrement presque vide (marge blanche) : on se fie au pas attendu.
            _ if expected_fits => expected,
            _ => return Step::Lost,
        };
        let row = self.width * BPP;
        if bottom > 0 && self.footer.is_empty() {
            // Premier pied de page repéré : il quitte la toile, il reviendra à la fin.
            let keep = self.rows - bottom;
            self.footer = self.canvas[keep * row..self.rows * row].to_vec();
            self.canvas.truncate(keep * row);
            self.rows = keep;
        }
        let band = &frame[(h - bottom - dy) * row..(h - bottom) * row];
        self.canvas.extend_from_slice(band);
        self.rows += dy;
        self.previous = frame.to_vec();
        Step::Added(dy)
    }

    /// Le recouvrement est introuvable (la page a changé de mise en page en
    /// chargeant du contenu) : on fait confiance au pas habituel, `dy` lignes,
    /// et on repart de cette image.
    pub fn force(&mut self, frame: &[u8], dy: usize) -> Step {
        let h = self.height;
        if frame.len() != self.previous.len() || dy == 0 || dy >= h {
            return Step::Lost;
        }
        let row = self.width * BPP;
        let bottom = self.footer.len() / row;
        let dy = dy.min(h - bottom);
        let band = &frame[(h - bottom - dy) * row..(h - bottom) * row];
        self.canvas.extend_from_slice(band);
        self.rows += dy;
        self.previous = frame.to_vec();
        Step::Added(dy)
    }

    /// L'image assemblée (RGBA), pied de page remis en bas.
    pub fn finish(mut self) -> (Vec<u8>, usize, usize) {
        self.canvas.extend_from_slice(&self.footer);
        let rows = self.canvas.len() / (self.width * BPP);
        (self.canvas, self.width, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 6;

    /// Une page de `rows` lignes, chacune d'une couleur à elle et non unie.
    fn page(rows: usize) -> Vec<[u8; W * BPP]> {
        (0..rows)
            .map(|r| {
                let mut line = [0u8; W * BPP];
                for (i, byte) in line.iter_mut().enumerate() {
                    *byte = ((r * 7 + i * 13) % 251) as u8;
                }
                line
            })
            .collect()
    }

    fn blank() -> [u8; W * BPP] {
        [255; W * BPP]
    }

    /// La fenêtre de `h` lignes ouverte à la ligne `at`, avec en-tête et pied fixes.
    fn view(
        content: &[[u8; W * BPP]],
        at: usize,
        h: usize,
        header: &[[u8; W * BPP]],
        footer: &[[u8; W * BPP]],
    ) -> Vec<u8> {
        let inner = h - header.len() - footer.len();
        header
            .iter()
            .chain(&content[at..at + inner])
            .chain(footer)
            .flatten()
            .copied()
            .collect()
    }

    fn flat(rows: &[[u8; W * BPP]]) -> Vec<u8> {
        rows.iter().flatten().copied().collect()
    }

    #[test]
    fn a_scrolled_page_is_rebuilt_exactly() {
        let content = page(100);
        let h = 30;
        let mut s = Stitcher::new(&view(&content, 0, h, &[], &[]), W, h);
        for at in [12, 24, 36, 48, 60, 70] {
            assert_eq!(
                s.push(&view(&content, at, h, &[], &[]), 12),
                Step::Added(
                    at - [0, 12, 24, 36, 48, 60, 70][[12, 24, 36, 48, 60, 70]
                        .iter()
                        .position(|x| *x == at)
                        .unwrap()]
                )
            );
        }
        assert_eq!(s.push(&view(&content, 70, h, &[], &[]), 12), Step::Still);
        let (image, w, rows) = s.finish();
        assert_eq!((w, rows), (W, 100));
        assert_eq!(image, flat(&content));
    }

    #[test]
    fn sticky_header_and_footer_are_kept_once() {
        let content = page(80);
        let header = page(200)[150..153].to_vec();
        let footer = page(300)[250..252].to_vec();
        let h = 25;
        let mut s = Stitcher::new(&view(&content, 0, h, &header, &footer), W, h);
        let mut at = 0;
        while at + 20 < 80 {
            let next = (at + 9).min(80 - 20);
            assert_eq!(
                s.push(&view(&content, next, h, &header, &footer), 9),
                Step::Added(next - at)
            );
            at = next;
        }
        assert_eq!(
            s.push(&view(&content, at, h, &header, &footer), 9),
            Step::Still
        );
        let (image, _, rows) = s.finish();
        let expected: Vec<_> = header
            .iter()
            .chain(&content)
            .chain(&footer)
            .copied()
            .collect();
        assert_eq!(rows, 85);
        assert_eq!(image, flat(&expected));
    }

    #[test]
    fn white_space_inside_the_page_is_not_lost() {
        let mut content = page(60);
        for line in &mut content[20..35] {
            *line = blank();
        }
        let h = 20;
        let mut s = Stitcher::new(&view(&content, 0, h, &[], &[]), W, h);
        for at in [8, 16, 24, 32, 40] {
            let step = s.push(&view(&content, at, h, &[], &[]), 8);
            assert_eq!(step, Step::Added(8), "à la ligne {at}");
        }
        let (image, _, rows) = s.finish();
        assert_eq!(rows, 60);
        assert_eq!(image, flat(&content));
    }

    #[test]
    fn a_moving_scrollbar_does_not_stop_the_capture() {
        // Large de 64 pixels : la barre ne touche qu'une bande sur seize.
        const WIDE: usize = 64;
        let content: Vec<Vec<u8>> = (0..90)
            .map(|r| {
                (0..WIDE * BPP)
                    .map(|i| ((r * 7 + i * 13) % 251) as u8)
                    .collect()
            })
            .collect();
        let h = 30;
        let frame = |at: usize, thumb: usize| {
            let mut f: Vec<u8> = content[at..at + h].concat();
            for row in 0..h {
                let p = (row * WIDE + WIDE - 1) * BPP;
                let c = if (thumb..thumb + 3).contains(&row) {
                    60
                } else {
                    230
                };
                f[p..p + BPP].copy_from_slice(&[c; BPP]);
            }
            f
        };
        let mut s = Stitcher::new(&frame(0, 0), WIDE, h);
        for (n, at) in [10, 20, 30, 40, 50, 60].into_iter().enumerate() {
            assert_eq!(
                s.push(&frame(at, 3 * (n + 1)), 10),
                Step::Added(10),
                "à la ligne {at}"
            );
        }
        assert_eq!(s.push(&frame(60, 25), 10), Step::Still);
        assert_eq!(s.height(), 90);
    }

    #[test]
    fn a_translucent_header_that_changes_does_not_stop_the_capture() {
        // En-tête de 3 lignes qui ne défile pas mais change à chaque pas (flou de
        // ce qui passe dessous) : ni fixe, ni mobile.
        let content = page(120);
        let h = 30;
        let frame = |at: usize, n: usize| {
            let mut rows: Vec<[u8; W * BPP]> = content[at..at + h].to_vec();
            for (k, row) in rows.iter_mut().take(3).enumerate() {
                *row = [((n * 31 + k * 17) % 200) as u8 + 20; W * BPP];
                row[0] = n as u8;
            }
            flat(&rows)
        };
        let mut s = Stitcher::new(&frame(0, 0), W, h);
        for (n, at) in [10, 20, 30, 40].into_iter().enumerate() {
            assert_eq!(
                s.push(&frame(at, n + 1), 10),
                Step::Added(10),
                "à la ligne {at}"
            );
        }
        assert!(s.last_score().is_some_and(|score| score >= MATCH));
    }

    #[test]
    fn a_page_that_changes_while_loading_goes_on_with_the_usual_step() {
        let content = page(100);
        let h = 30;
        let mut s = Stitcher::new(&view(&content, 0, h, &[], &[]), W, h);
        assert_eq!(
            s.push(&view(&content, 10, h, &[], &[]), 10),
            Step::Added(10)
        );
        // Du contenu s'est chargé : l'image suivante ne se raccorde plus.
        let reloaded: Vec<_> = page(500)[300..330].to_vec();
        assert_eq!(s.push(&flat(&reloaded), 10), Step::Lost);
        assert_eq!(s.force(&flat(&reloaded), 10), Step::Added(10));
        assert_eq!(s.height(), 50);
        assert_eq!(s.force(&flat(&reloaded), 0), Step::Lost);
    }

    #[test]
    fn a_page_that_loads_while_scrolling_is_still_joined() {
        let content = page(100);
        let h = 30;
        let mut s = Stitcher::new(&view(&content, 0, h, &[], &[]), W, h);
        // Défilement de 12 lignes ; entre-temps, un tiers des lignes visibles a
        // changé (images chargées).
        let mut next: Vec<_> = content[12..12 + h].to_vec();
        let other = page(500);
        for (i, line) in next.iter_mut().enumerate().skip(4).step_by(3) {
            *line = other[400 + i];
        }
        assert_eq!(s.push(&flat(&next), 12), Step::Added(12));
        assert_eq!(s.height(), 42);
        // Sans pas attendu, rien ne permet de trancher.
        let mut s = Stitcher::new(&view(&content, 0, h, &[], &[]), W, h);
        assert_eq!(s.push(&flat(&next), 0), Step::Lost);
    }

    #[test]
    fn the_scrolling_part_of_a_window_is_found() {
        // Fenêtre 40 × 30 : barre latérale fixe (10 colonnes à gauche), barre
        // d'outils fixe (4 lignes en haut), le reste défile.
        let (w, h) = (40, 30);
        let frame = |shift: usize| {
            let mut f = vec![0u8; w * h * BPP];
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) * BPP;
                    let v = if x < 10 || y < 4 {
                        200
                    } else {
                        ((y + shift) * 7 + x * 3) % 251
                    };
                    f[i..i + BPP].copy_from_slice(&[v as u8; BPP]);
                }
            }
            f
        };
        assert_eq!(
            changed_area(&frame(0), &frame(5), w, h),
            Some((10, 4, 30, 26))
        );
        assert_eq!(changed_area(&frame(0), &frame(0), w, h), None);
        let part = crop(&frame(5), w, (10, 4, 30, 26));
        assert_eq!(part.len(), 30 * 26 * BPP);
        assert_eq!(
            &part[..BPP],
            &frame(5)[(4 * w + 10) * BPP..(4 * w + 11) * BPP]
        );
        assert_eq!(changed_area(&frame(0), &[0; 4], w, h), None);
    }

    #[test]
    fn an_unrelated_frame_is_lost() {
        let h = 10;
        let mut s = Stitcher::new(&flat(&page(10)), W, h);
        let other: Vec<_> = page(500)[400..410].to_vec();
        assert_eq!(s.push(&flat(&other), 4), Step::Lost);
        assert_eq!(s.push(&[0; 8], 4), Step::Lost);
        assert_eq!(s.height(), 10);
    }
}
