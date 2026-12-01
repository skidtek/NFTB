#!/usr/bin/env bash
# Régénère l'icône .icns d'une app de la boîte à outils, selon la charte commune
# (scripts/icons). À relancer seulement si le dessin change : les .icns sont versionnés.
#
# Usage : scripts/make-icns.sh <app> <sortie.icns>
#   ex. : scripts/make-icns.sh nfm apps/nfm/nfm/NFM.icns
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage : $0 <app> <sortie.icns>" >&2
  exit 2
fi
APP="$1"
OUT="$2"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

swiftc -O -o "$WORK/icons" "$ROOT"/scripts/icons/*.swift
"$WORK/icons" "$APP" "$WORK/icon-1024.png"

ICONSET="$WORK/icon.iconset"
mkdir "$ICONSET"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" "$WORK/icon-1024.png" --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" "$WORK/icon-1024.png" --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$OUT"
echo "icône « $APP » → $OUT"
