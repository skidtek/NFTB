#!/usr/bin/env bash
# Vérifie que chaque fonction nouvelle est annoncée dans la fenêtre « Nouveautés ».
#
# Usage : scripts/check-news.sh [app…]     (toutes les apps par défaut)
#
# Lancé par `make check` et par la publication. Pour une app dont la version
# mineure a monté (X.Y.0 : fonction nouvelle), apps/<app>/<app>-macos/src/news.rs
# doit contenir une page de cette version : `version: "X.Y.0"`. Si la version
# n'apporte vraiment rien à montrer, l'écrire dans ce fichier avec la raison :
#   // 0.5.0 : rien à montrer — raison
set -euo pipefail
cd "$(dirname "$0")/.."

# Versions mineures livrées avant cette règle : la suivante devra avoir sa page.
# Une app absente de la liste a droit à une 0.1 sans page (tout y est nouveau).
before_rule() {
  case "$1" in
    nfp | nls) echo 4 ;;
    ofa | nff) echo 3 ;;
    nfm) echo 2 ;;
    *) echo 1 ;;
  esac
}

if [ $# -eq 0 ]; then
  for dir in apps/*/; do
    app="$(basename "$dir")"
    if [ -f "apps/$app/$app/Cargo.toml" ]; then set -- "$@" "$app"; fi
  done
fi

# L'historique global (nouveautes/README.md) connaît la version de chaque app.
fail=0
./scripts/nouveautes.py --check || fail=1

problem() {
  echo "$1" >&2
  fail=1
}

for app in "$@"; do
  version="$(sed -n 's/^version = "\(.*\)"/\1/p' "apps/$app/$app/Cargo.toml" | head -1)"
  IFS=. read -r major minor _ <<<"$version"
  src="apps/$app/$app-macos/src"
  news="$src/news.rs"
  if [ "$major" -gt 0 ] || [ "$minor" -gt "$(before_rule "$app")" ]; then
    if ! grep -qsE "version: \"$major\.$minor\.[0-9]+\"|// $major\.$minor\.0 : rien à montrer" "$news"; then
      problem "$app $version : pas de page « Nouveautés » pour la version $major.$minor.0 dans $news (titre, texte, capture)."
    fi
  fi
  [ -f "$news" ] || continue
  # La fenêtre doit s'ouvrir après une mise à jour, se rouvrir et se désactiver.
  for call in show_after_update control show; do
    if ! grep -rqE "whats_new::$call\(" "$src"; then
      problem "$app : whats_new::$call n'est appelé nulle part dans $src (modèle : NFP)."
    fi
  done
  for image in "apps/$app/$app-macos/nouveautes/"*; do
    [ -f "$image" ] || continue
    if ! grep -qF "$(basename "$image")" "$news"; then
      problem "$app : capture inutilisée, $image."
    fi
    if command -v sips >/dev/null; then
      size="$(sips -g pixelWidth -g pixelHeight "$image" | awk '/pixel/ {print $2}' | paste -sd x -)"
      if [ "$size" != 960x480 ]; then
        problem "$app : $image fait $size pixels au lieu de 960x480."
      fi
    fi
  done
done
if [ "$fail" -ne 0 ]; then
  echo "Nouveautés à compléter : voir « Toute fonction nouvelle… » dans CLAUDE.md." >&2
fi
exit "$fail"
