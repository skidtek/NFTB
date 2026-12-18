#!/usr/bin/env python3
"""Mentions de licence des composants libres compilés dans les apps : LICENCES-TIERCES.txt.

Usage : scripts/licences.py           met le fichier à jour (make licences)
        scripts/licences.py --check   échoue s'il n'est pas à jour (make check)

Leurs licences (MIT, Zlib…) demandent de joindre leur texte à toute copie : le
fichier est dans le dépôt et dans chaque .app (scripts/bundle.sh). Seuls comptent les
crates présents dans les binaires, pas les outils de compilation.
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PAGE = ROOT / "LICENCES-TIERCES.txt"
TARGET = "aarch64-apple-darwin"
# Licences compatibles avec des apps vendues ; toute autre arrête le script.
ACCEPTED = ("MIT", "Zlib")
RULE = "=" * 78
HEADER = """Composants libres utilisés par les apps SKStudio
Ils restent sous leur propre licence, reproduite ci-dessous. La licence des apps
elles-mêmes est dans LICENSE.

Les apps contiennent aussi la bibliothèque standard de Rust (Copyright (c) The Rust
Project Contributors, MIT ou Apache-2.0 : https://www.rust-lang.org/policies/licenses)
"""
SQLITE = "et SQLite, pour l'historique de NFP (domaine public : https://sqlite.org/copyright.html)"


def cargo(*args):
    return subprocess.run(
        ["cargo", *args], cwd=ROOT, check=True, capture_output=True, text=True
    ).stdout


def shipped():
    """Les crates externes qui finissent dans les binaires : {(nom, version)}."""
    tree = cargo(
        "tree", "--workspace", "--locked", "--target", TARGET,
        "-e", "normal,no-proc-macro", "--prefix", "none", "-f", "{p}",
    )  # fmt: skip
    found = set()
    for line in tree.splitlines():
        parts = line.split()
        if len(parts) >= 2:
            found.add((parts[0], parts[1].removeprefix("v")))
    return found


def license_text(package):
    """(licence retenue, texte) d'un crate, au choix quand il en propose plusieurs."""
    name, expression = package["name"], package["license"] or ""
    # « A OR B », « A/B » : au choix. Un « AND » est examiné à la main.
    choices = [c.strip() for c in expression.replace("/", " OR ").split(" OR ")]
    chosen = next((c for c in ACCEPTED if c in choices), None)
    if chosen is None:
        sys.exit(f"{name} : licence « {expression} » à examiner avant de distribuer les apps")
    folder = Path(package["manifest_path"]).parent
    for file in (f"LICENSE-{chosen.upper()}", "LICENSE"):
        if (folder / file).is_file():
            return chosen, (folder / file).read_text()
    if "github.com/madsmtm/objc2" in (package["repository"] or "") and chosen == "MIT":
        # Les crates objc2 sont publiés sans leur fichier de licence.
        return chosen, (ROOT / "scripts/licences/objc2-MIT.txt").read_text()
    sys.exit(f"{name} : texte de la licence {chosen} introuvable dans {folder}")


def page():
    names = shipped()
    metadata = json.loads(
        cargo("metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET)
    )
    groups = {}
    sqlite = False
    for package in metadata["packages"]:
        if not package["source"] or (package["name"], package["version"]) not in names:
            continue
        sqlite |= package["name"] == "libsqlite3-sys"
        chosen, text = license_text(package)
        text = "\n".join(line.rstrip() for line in text.strip().splitlines())
        groups.setdefault((chosen, text), []).append(f"{package['name']} {package['version']}")
    parts = [HEADER.rstrip() + (f"\n{SQLITE}." if sqlite else ".")]
    for (chosen, text), crates in sorted(groups.items(), key=lambda g: sorted(g[1])):
        parts.append(f"{RULE}\n{chosen} — {', '.join(sorted(crates))}\n{RULE}\n\n{text}")
    return "\n\n".join(parts) + "\n"


def main():
    wanted = page()
    if sys.argv[1:] == ["--check"]:
        if not PAGE.exists() or PAGE.read_text() != wanted:
            sys.exit("LICENCES-TIERCES.txt n'est pas à jour : lancez make licences.")
        return
    PAGE.write_text(wanted)


main()
