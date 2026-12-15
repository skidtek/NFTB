#!/usr/bin/env python3
"""Historique illustré des nouveautés de toutes les apps : nouveautes/README.md.

Usage : scripts/nouveautes.py           met la page à jour (make nouveautes)
        scripts/nouveautes.py --check   échoue si elle n'est pas à jour (make check)

Sources, pour chaque version :
  - les pages « Nouveautés » de l'app (apps/<app>/<app>-macos/src/news.rs) ;
  - sinon nouveautes/textes/<app>-vX.Y.Z.md : « # Titre », puis le texte.
La date est celle déjà écrite dans la page ; pour une version nouvelle, celle de
son tag ou, à défaut, celle du jour.
"""

import datetime
import plistlib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PAGE = ROOT / "nouveautes" / "README.md"
TEXTS = ROOT / "nouveautes" / "textes"
MONTHS = (
    "janvier février mars avril mai juin juillet août septembre octobre novembre décembre"
).split()


def number(version):
    return tuple(int(part) for part in version.split("."))


def rust_string(source, field):
    found = re.search(field + r':\s*"((?:[^"\\]|\\.)*)"', source, re.S)
    return re.sub(r'\\(["\\])', r"\1", found.group(1)) if found else ""


def from_news(app):
    """Pages de la fenêtre « Nouveautés » : {version: [(titre, corps)]}."""
    path = ROOT / f"apps/{app}/{app}-macos/src/news.rs"
    pages = {}
    if not path.exists():
        return pages
    source = path.read_text()
    for block in source.split("Feature {")[1:]:
        version = rust_string(block, "version")
        image = re.search(r'include_bytes!\("\.\./([^"]+)"\)', block)
        body = rust_string(block, "text")
        if image:
            label = rust_string(block, "image_label")
            body += f"\n\n![{label}](../apps/{app}/{app}-macos/{image.group(1)})"
        pages.setdefault(version, []).append((rust_string(block, "title"), body))
    for version, reason in re.findall(r"// ([\d.]+) : rien à montrer — (.+)", source):
        pages.setdefault(version, [("Rien de visible", reason.strip())])
    return pages


def from_texts(app):
    pages = {}
    for path in TEXTS.glob(f"{app}-v*.md"):
        title, _, body = path.read_text().partition("\n")
        # Les images sont liées depuis le dossier du texte ; la page est au-dessus.
        body = body.strip().replace("](../../", "](../")
        pages[path.stem.split("-v")[1]] = [(title.lstrip("# ").strip(), body)]
    return pages


def known_dates():
    """Dates déjà écrites dans la page : {(app, version): date}."""
    dates, day = {}, None
    if PAGE.exists():
        for line in PAGE.read_text().splitlines():
            if found := re.match(r"<!-- (\d{4}-\d\d-\d\d) -->", line):
                day = found.group(1)
            elif found := re.match(r'<a id="(\w+)-v([\d.]+)"></a>', line):
                dates[found.groups()] = day
    return dates


def new_date(app, version):
    tag = subprocess.run(
        ["git", "log", "-1", "--format=%cs", f"{app}-v{version}", "--"],
        cwd=ROOT, capture_output=True, text=True,
    )
    return tag.stdout.strip() or datetime.date.today().isoformat()


def spoken(day):
    year, month, date = day.split("-")
    return f"{'1er' if date == '01' else int(date)} {MONTHS[int(month) - 1]} {year}"


def build():
    dates = known_dates()
    entries, table, missing = [], [], []
    for folder in sorted((ROOT / "apps").iterdir()):
        app = folder.name
        manifest = folder / app / "Cargo.toml"
        if not manifest.exists():
            continue
        current = re.search(r'^version = "(.+)"', manifest.read_text(), re.M).group(1)
        pages = {**from_news(app), **from_texts(app)}
        if current not in pages:
            missing.append(f"nouveautes/textes/{app}-v{current}.md")
            continue
        info = plistlib.loads((folder / app / "Info.plist").read_bytes())
        name = info.get("ToolboxFullName", app.upper())
        versions = sorted(pages, key=number, reverse=True)
        links = " · ".join(f"[{v}](#{app}-v{v})" for v in versions)
        table.append(f"| {app.upper()} — {name} | {links} |")
        for version in versions:
            day = dates.get((app, version)) or new_date(app, version)
            entries.append((day, app, version, pages[version]))
    if missing:
        sys.exit(
            "Historique des nouveautés : version sans texte. Écrire « # Titre » puis une "
            "ou deux phrases dans :\n  " + "\n  ".join(missing)
        )

    # Du plus récent au plus ancien ; dans une journée, par app.
    entries.sort(key=lambda e: (e[1], [-n for n in number(e[2])]))
    entries.sort(key=lambda e: e[0], reverse=True)
    out = [
        "# Les nouveautés de la boîte à outils",
        "",
        "Tout ce qui a été ajouté, du plus récent au plus ancien.",
        "",
        "<!-- Page écrite par scripts/nouveautes.py (make nouveautes) : ne pas la modifier à la main. -->",
        "",
        "| App | Versions |",
        "| --- | --- |",
        *table,
    ]
    last = None
    for day, app, version, pages in entries:
        if day != last:
            out += ["", f"<!-- {day} -->", f"## {spoken(day)}"]
            last = day
        out += ["", f'<a id="{app}-v{version}"></a>']
        for title, body in pages:
            out += ["", f"### {app.upper()} {version} : {title}", "", body]
    return "\n".join(out) + "\n"


def main():
    page = build()
    if "--check" in sys.argv[1:]:
        if not PAGE.exists() or PAGE.read_text() != page:
            sys.exit("nouveautes/README.md n'est pas à jour : lancer « make nouveautes ».")
    else:
        PAGE.write_text(page)


if __name__ == "__main__":
    main()
