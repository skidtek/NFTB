// Générateur d'icônes de la boîte à outils SKStudio.
// Usage : icons <app> <sortie.png>   (app : nfm, nfp, ofa, nff, ncb, nls, nlf)
// Appelé par scripts/make-icns.sh ; voir Charte.swift pour les règles communes.

import AppKit

let pictograms: [String: (CGContext) -> Void] = [
    "nfm": drawNFM,
    "nfp": drawNFP,
    "ofa": drawLauncher,
    "nff": drawNFF,
    "ncb": drawNCB,
    "nls": drawNLS,
    "nlf": drawNLF,
]

let args = CommandLine.arguments
guard args.count == 3, let pictogram = pictograms[args[1]] else {
    let apps = pictograms.keys.sorted().joined(separator: ", ")
    FileHandle.standardError.write("usage : icons <\(apps)> <sortie.png>\n".data(using: .utf8)!)
    exit(2)
}
try renderIcon(pictogram, to: args[2])
print("icône « \(args[1]) » écrite : \(args[2])")
