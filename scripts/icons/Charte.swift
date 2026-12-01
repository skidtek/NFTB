// Charte d'icônes de la boîte à outils SKStudio.
//
// Toutes les icônes partagent : la forme macOS (824 px dans 1024), un fond en
// dégradé orange, des pictogrammes blanc chaud à détails bleu nuit et une
// seule touche d'orange vif. Chaque app ne dessine que son pictogramme.
// Repère : 1024 × 1024, origine en haut à gauche, y vers le bas.

import AppKit

enum Palette {
    /// Fond : pêche → orange → orange brûlé.
    static let tile = [rgb(0xFFB054), rgb(0xFB7A1E), rgb(0xD9480F)]
    /// Pictogrammes : blanc chaud.
    static let paper = (rgb(0xFFFFFF), rgb(0xFDEFE3))
    /// Détails structurants : bleu nuit.
    static let navy = (rgb(0x334155), rgb(0x0F172A))
    static let navyDark = rgb(0x0F172A)
    /// Détails discrets (lignes, cases).
    static let soft = rgb(0xF6C9A8)
    /// La touche d'orange vif.
    static let accent = rgb(0xF97316)
    /// Couleur des ombres portées sur le fond orange.
    static let shadow = rgb(0x7C2D12)
}

func rgb(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(
        srgbRed: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
        blue: CGFloat(hex & 0xFF) / 255, alpha: alpha)
}

func roundedRect(_ rect: CGRect, _ radius: CGFloat) -> CGPath {
    CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

func circle(_ center: CGPoint, _ radius: CGFloat) -> CGPath {
    CGPath(
        ellipseIn: CGRect(
            x: center.x - radius, y: center.y - radius, width: 2 * radius, height: 2 * radius),
        transform: nil)
}

/// Point sur un cercle ; angle en degrés, 0 = midi, sens horaire.
func onCircle(_ center: CGPoint, _ radius: CGFloat, _ degrees: CGFloat) -> CGPoint {
    let a = degrees * .pi / 180
    return CGPoint(x: center.x + radius * sin(a), y: center.y - radius * cos(a))
}

func verticalGradient(_ ctx: CGContext, _ colors: [CGColor], from y0: CGFloat, to y1: CGFloat) {
    let gradient = CGGradient(
        colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors as CFArray,
        locations: nil)!
    ctx.drawLinearGradient(
        gradient, start: CGPoint(x: 0, y: y0), end: CGPoint(x: 0, y: y1), options: [])
}

/// Remplit `path` d'un dégradé vertical, avec une ombre portée si `shadow` > 0.
func fill(
    _ ctx: CGContext, _ path: CGPath, _ colors: (CGColor, CGColor), shadow: CGFloat = 0,
    shadowAlpha: CGFloat = 0.35
) {
    if shadow > 0 {
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -shadow / 2.2), blur: shadow,
            color: Palette.shadow.copy(alpha: shadowAlpha))
        ctx.addPath(path)
        ctx.setFillColor(colors.1)
        ctx.fillPath()
        ctx.restoreGState()
    }
    ctx.saveGState()
    ctx.addPath(path)
    ctx.clip()
    verticalGradient(ctx, [colors.0, colors.1], from: path.boundingBox.minY, to: path.boundingBox.maxY)
    ctx.restoreGState()
}

func solid(_ ctx: CGContext, _ path: CGPath, _ color: CGColor) {
    ctx.addPath(path)
    ctx.setFillColor(color)
    ctx.fillPath()
}

func line(_ ctx: CGContext, _ a: CGPoint, _ b: CGPoint, width: CGFloat, color: CGColor) {
    ctx.setStrokeColor(color)
    ctx.setLineWidth(width)
    ctx.setLineCap(.round)
    ctx.move(to: a)
    ctx.addLine(to: b)
    ctx.strokePath()
}

/// Le socle commun : forme d'icône macOS, dégradé orange, reflet doux en haut.
func drawTile(_ ctx: CGContext) {
    let shape = roundedRect(CGRect(x: 100, y: 100, width: 824, height: 824), 185)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: rgb(0x000000, 0.3))
    solid(ctx, shape, Palette.tile[2])
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(shape)
    ctx.clip()
    verticalGradient(ctx, Palette.tile, from: 100, to: 924)
    verticalGradient(ctx, [rgb(0xFFFFFF, 0.22), rgb(0xFFFFFF, 0)], from: 100, to: 520)
    ctx.restoreGState()
}

/// Rend une icône 1024 × 1024 (socle + pictogramme) en PNG.
func renderIcon(_ pictogram: (CGContext) -> Void, to path: String) throws {
    let ctx = CGContext(
        data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.translateBy(x: 0, y: 1024)
    ctx.scaleBy(x: 1, y: -1)
    drawTile(ctx)
    pictogram(ctx)
    let rep = NSBitmapImageRep(cgImage: ctx.makeImage()!)
    try rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
}
