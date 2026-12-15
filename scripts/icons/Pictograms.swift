// Pictogrammes des apps de la boîte à outils, dessinés sur le socle de la charte.

import AppKit

/// NFM : page de calendrier et réveil (boîtier bleu nuit, centre orange).
func drawNFM(_ ctx: CGContext) {
    let card = CGRect(x: 190, y: 235, width: 560, height: 540)
    let cardPath = roundedRect(card, 64)
    fill(ctx, cardPath, Palette.paper, shadow: 30)

    // En-tête bleu nuit, découpé dans les coins arrondis de la page.
    ctx.saveGState()
    ctx.addPath(cardPath)
    ctx.clip()
    ctx.addRect(CGRect(x: card.minX, y: card.minY, width: card.width, height: 140))
    ctx.clip()
    verticalGradient(ctx, [Palette.navy.0, Palette.navy.1], from: card.minY, to: card.minY + 140)
    ctx.restoreGState()

    // Anneaux de reliure.
    for x in [card.minX + 140, card.maxX - 140] {
        let ring = roundedRect(CGRect(x: x - 20, y: card.minY - 45, width: 40, height: 100), 20)
        fill(ctx, ring, (rgb(0xFFFFFF), rgb(0xCBD5E1)), shadow: 8)
    }

    // Grille des jours, « aujourd'hui » en orange vif.
    for row in 0..<3 {
        for col in 0..<4 {
            let cell = CGRect(
                x: card.minX + 52 + CGFloat(col) * 116, y: card.minY + 185 + CGFloat(row) * 116,
                width: 86, height: 86)
            solid(ctx, roundedRect(cell, 22), row == 0 && col == 1 ? Palette.accent : Palette.soft)
        }
    }

    // Réveil.
    let center = CGPoint(x: 690, y: 690)
    let radius: CGFloat = 185
    for angle: CGFloat in [-145, 145] {
        line(
            ctx, onCircle(center, radius * 0.8, angle), onCircle(center, radius + 55, angle),
            width: 38, color: Palette.navyDark)
    }
    line(
        ctx, onCircle(center, radius, 0), onCircle(center, radius + 26, 0), width: 24,
        color: Palette.navyDark)
    fill(ctx, circle(onCircle(center, radius + 34, 0), 22), Palette.navy)
    for angle: CGFloat in [-40, 40] {
        fill(ctx, circle(onCircle(center, radius + 12, angle), 68), Palette.navy, shadow: 14)
    }
    fill(ctx, circle(center, radius), Palette.navy, shadow: 34, shadowAlpha: 0.45)
    fill(ctx, circle(center, 140), Palette.paper)
    for hour in 0..<12 {
        let major = hour % 3 == 0
        let angle = CGFloat(hour) * 30
        line(
            ctx, onCircle(center, major ? 106 : 116, angle), onCircle(center, 128, angle),
            width: major ? 12 : 7, color: major ? Palette.navy.0 : rgb(0xCBD5E1))
    }
    // Aiguilles à 10 h 10.
    line(ctx, center, onCircle(center, 72, -60), width: 22, color: Palette.navyDark)
    line(ctx, center, onCircle(center, 104, 60), width: 15, color: Palette.navyDark)
    solid(ctx, circle(center, 20), Palette.accent)
}

/// NFP (presse-papiers) : planchette avec une copie derrière et un « + ».
func drawNFP(_ ctx: CGContext) {
    fill(
        ctx, roundedRect(CGRect(x: 330, y: 250, width: 440, height: 540), 48),
        (rgb(0xFFE7D3), rgb(0xF9CDA8)), shadow: 20)
    let board = CGRect(x: 250, y: 300, width: 470, height: 580)
    fill(ctx, roundedRect(board, 56), Palette.paper, shadow: 30)
    fill(ctx, roundedRect(CGRect(x: 375, y: 245, width: 220, height: 120), 40), Palette.navy, shadow: 12)
    solid(ctx, circle(CGPoint(x: 485, y: 285), 22), Palette.paper.0)
    for (i, width) in ([300, 340, 260, 320, 200] as [CGFloat]).enumerated() {
        let y = board.minY + 150 + CGFloat(i) * 72
        line(
            ctx, CGPoint(x: board.minX + 70, y: y), CGPoint(x: board.minX + 70 + width, y: y),
            width: 30, color: i == 0 ? Palette.accent : Palette.soft)
    }
    let plus = CGPoint(x: 705, y: 790)
    fill(ctx, circle(plus, 105), Palette.navy, shadow: 30, shadowAlpha: 0.45)
    line(ctx, CGPoint(x: plus.x - 48, y: plus.y), CGPoint(x: plus.x + 48, y: plus.y), width: 30, color: Palette.paper.0)
    line(ctx, CGPoint(x: plus.x, y: plus.y - 48), CGPoint(x: plus.x, y: plus.y + 48), width: 30, color: Palette.paper.0)
}

/// OFA (lanceur) : grille 3 × 3, tuile centrale bleu nuit avec un éclair orange.
func drawLauncher(_ ctx: CGContext) {
    let size: CGFloat = 170
    let gap: CGFloat = 42
    let origin = (1024 - (3 * size + 2 * gap)) / 2
    for row in 0..<3 {
        for col in 0..<3 {
            let rect = CGRect(
                x: origin + CGFloat(col) * (size + gap), y: origin + CGFloat(row) * (size + gap),
                width: size, height: size)
            let isCenter = row == 1 && col == 1
            fill(ctx, roundedRect(rect, 44), isCenter ? Palette.navy : Palette.paper, shadow: 18)
            if isCenter {
                let (x, y) = (rect.midX, rect.midY)
                let bolt = CGMutablePath()
                bolt.move(to: CGPoint(x: x + 14, y: y - 62))
                bolt.addLine(to: CGPoint(x: x - 38, y: y + 10))
                bolt.addLine(to: CGPoint(x: x - 2, y: y + 10))
                bolt.addLine(to: CGPoint(x: x - 16, y: y + 62))
                bolt.addLine(to: CGPoint(x: x + 38, y: y - 10))
                bolt.addLine(to: CGPoint(x: x + 2, y: y - 10))
                bolt.closeSubpath()
                solid(ctx, bolt, Palette.accent)
            } else {
                solid(ctx, circle(CGPoint(x: rect.midX, y: rect.midY), 26), Palette.soft)
            }
        }
    }
}

/// NFF (capture) : viseur aux coins blancs, photo bleu nuit avec soleil orange.
func drawNFF(_ ctx: CGContext) {
    // Coins du viseur.
    let (lo, hi, arm): (CGFloat, CGFloat, CGFloat) = (210, 814, 170)
    for (x, dx) in [(lo, arm), (hi, -arm)] {
        for (y, dy) in [(lo, arm), (hi, -arm)] {
            line(ctx, CGPoint(x: x, y: y), CGPoint(x: x + dx, y: y), width: 46, color: Palette.paper.0)
            line(ctx, CGPoint(x: x, y: y), CGPoint(x: x, y: y + dy), width: 46, color: Palette.paper.0)
        }
    }
    // La photo capturée.
    let photo = CGRect(x: 318, y: 338, width: 388, height: 348)
    fill(ctx, roundedRect(photo, 56), Palette.navy, shadow: 30, shadowAlpha: 0.45)
    ctx.saveGState()
    ctx.addPath(roundedRect(photo, 56))
    ctx.clip()
    // Montagnes douces.
    let hills = CGMutablePath()
    hills.move(to: CGPoint(x: photo.minX, y: photo.maxY))
    hills.addLine(to: CGPoint(x: photo.minX + 120, y: photo.maxY - 150))
    hills.addLine(to: CGPoint(x: photo.minX + 210, y: photo.maxY - 70))
    hills.addLine(to: CGPoint(x: photo.minX + 290, y: photo.maxY - 190))
    hills.addLine(to: CGPoint(x: photo.maxX, y: photo.maxY - 40))
    hills.addLine(to: CGPoint(x: photo.maxX, y: photo.maxY))
    hills.closeSubpath()
    solid(ctx, hills, Palette.soft)
    ctx.restoreGState()
    // Soleil orange vif.
    solid(ctx, circle(CGPoint(x: photo.maxX - 100, y: photo.minY + 100), 48), Palette.accent)
}

/// NCB (barre des menus) : une barre blanche dégagée, ses icônes masquées
/// repliées derrière un chevron bleu nuit, et la barre secondaire qui les montre.
func drawNCB(_ ctx: CGContext) {
    // La barre des menus, avec trois icônes visibles (une orange vif).
    let bar = CGRect(x: 160, y: 300, width: 704, height: 150)
    fill(ctx, roundedRect(bar, 60), Palette.paper, shadow: 26)
    for (i, x) in ([640, 718, 796] as [CGFloat]).enumerated() {
        solid(ctx, circle(CGPoint(x: x, y: bar.midY), 27), i == 1 ? Palette.accent : Palette.soft)
    }
    // La barre secondaire, sous la barre : les icônes masquées, à portée de clic.
    let panel = CGRect(x: 300, y: 520, width: 564, height: 200)
    fill(ctx, roundedRect(panel, 64), Palette.navy, shadow: 34, shadowAlpha: 0.45)
    for x in [400, 520, 640, 760] as [CGFloat] {
        solid(ctx, circle(CGPoint(x: x, y: panel.midY), 34), Palette.paper.0)
    }
}

/// NLS (statistiques) : un panneau blanc, l'histogramme bleu nuit de l'activité
/// du Mac, et le voyant réseau en orange vif.
func drawNLS(_ ctx: CGContext) {
    let panel = CGRect(x: 180, y: 220, width: 664, height: 584)
    fill(ctx, roundedRect(panel, 72), Palette.paper, shadow: 30)
    // Le voyant, en haut à gauche, et sa ligne d'état.
    solid(ctx, circle(CGPoint(x: panel.minX + 120, y: panel.minY + 120), 44), Palette.accent)
    let status = roundedRect(CGRect(x: panel.minX + 200, y: panel.minY + 98, width: 300, height: 44), 22)
    solid(ctx, status, Palette.soft)
    // Histogramme : barres arrondies posées sur la même ligne.
    let base = panel.maxY - 80
    let heights: [CGFloat] = [150, 250, 190, 300, 220]
    for (i, h) in heights.enumerated() {
        let x = panel.minX + 84 + CGFloat(i) * 104
        let bar = roundedRect(CGRect(x: x, y: base - h, width: 72, height: h), 24)
        fill(ctx, bar, Palette.navy, shadow: 0)
    }
}

/// NLF (focus) : une tranche d'orange blanc chaud dont les quartiers forment un
/// cadran, un seul quartier orange vif (la session faite), aiguille et feuille
/// bleu nuit.
func drawNLF(_ ctx: CGContext) {
    let center = CGPoint(x: 512, y: 548)
    // La feuille, derrière la tranche.
    let leaf = CGMutablePath()
    leaf.move(to: CGPoint(x: 520, y: 262))
    leaf.addQuadCurve(to: CGPoint(x: 720, y: 150), control: CGPoint(x: 560, y: 134))
    leaf.addQuadCurve(to: CGPoint(x: 520, y: 262), control: CGPoint(x: 700, y: 276))
    fill(ctx, leaf, Palette.navy, shadow: 16)
    fill(ctx, circle(center, 306), Palette.paper, shadow: 30)
    // Huit quartiers aux coins arrondis, séparés par la membrane blanche.
    for i in 0..<8 {
        let start = CGFloat(i) * 45
        let middle = start + 22.5
        // Décalé vers l'extérieur : l'écart entre quartiers est constant.
        let tip = onCircle(center, 46, middle)
        let wedge = CGMutablePath()
        wedge.move(to: tip)
        for step in 0...12 {
            wedge.addLine(to: onCircle(center, 246, start + 5 + CGFloat(step) * 35 / 12))
        }
        wedge.closeSubpath()
        let color = i == 0 ? Palette.accent : Palette.soft
        solid(ctx, wedge, color)
        // Contour de même couleur à jointures rondes : coins adoucis.
        ctx.setStrokeColor(color)
        ctx.setLineWidth(22)
        ctx.setLineJoin(.round)
        ctx.addPath(wedge)
        ctx.strokePath()
    }
    // L'aiguille, au bout du quartier fait.
    line(ctx, center, onCircle(center, 196, 45), width: 36, color: Palette.navyDark)
    solid(ctx, circle(center, 42), Palette.navyDark)
}
