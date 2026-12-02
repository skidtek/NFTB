#!/usr/bin/env bash
# Test d'acceptation du J2 de NFP, rejouable :
#   « 100 copies variées (texte, image, fichier) sont toutes en base ;
#     un mot de passe copié depuis 1Password n'y est pas. »
#
# Lance une instance de NFP sur une base temporaire (NFP_DATA_DIR), fait
# 100 copies variées + une copie marquée « mot de passe » (convention
# nspasteboard.org, celle qu'utilise 1Password), puis interroge la base.
# Le texte du presse-papiers est sauvegardé puis restauré.
#
# Usage : apps/nfp/scripts/test-capture.sh   (après make bundle APP=nfp)
set -euo pipefail
# pbcopy interprète son entrée selon la locale : sans UTF-8, les accents sont abîmés.
export LANG=fr_FR.UTF-8 LC_ALL=fr_FR.UTF-8

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
APP="$ROOT/target/release/NFP.app"
WORK="$(mktemp -d)"
DATA="$WORK/data"
SAVED="$(pbpaste 2>/dev/null || true)"
SECRET="NFP-SECRET-$RANDOM$RANDOM"
PAUSE=0.3    # > intervalle de surveillance (150 ms)

cleanup() {
  pkill -f "$APP/Contents/MacOS/nfp" 2>/dev/null || true
  printf '%s' "$SAVED" | pbcopy
  rm -rf "$WORK"
}
trap cleanup EXIT

[ -d "$APP" ] || { echo "Construisez d'abord : make bundle APP=nfp" >&2; exit 1; }
pkill -x nfp 2>/dev/null || true
while pgrep -qx nfp; do sleep 0.2; done

# Instance de test : même binaire, base temporaire.
NFP_DATA_DIR="$DATA" "$APP/Contents/MacOS/nfp" >"$WORK/nfp.log" 2>&1 &
sleep 1.5

copy_text() { printf '%s' "$1" | pbcopy; sleep "$PAUSE"; }

echo "→ 60 textes, 10 liens, 10 couleurs"
for i in $(seq 1 60); do copy_text "Texte de test numéro $i — été, café, naïve"; done
for i in $(seq 1 10); do copy_text "https://skstudio.example/page/$i"; done
for i in $(seq 1 10); do copy_text "$(printf '#%02X%02X%02X' $((i * 20)) 115 22)"; done

echo "→ 10 images"
mkdir -p "$WORK/img"
for i in $(seq 1 10); do
  size=$((16 + i * 8))
  sips -s format png -z "$size" "$size" "$ROOT/apps/nfp/nfp/NFP.icns" --out "$WORK/img/$i.png" >/dev/null
  osascript -e "set the clipboard to (read (POSIX file \"$WORK/img/$i.png\") as «class PNGf»)"
  sleep "$PAUSE"
done

echo "→ 10 fichiers"
mkdir -p "$WORK/files"
for i in $(seq 1 10); do
  echo "fichier $i" > "$WORK/files/Document de test $i.txt"
  osascript -e "set the clipboard to (POSIX file \"$WORK/files/Document de test $i.txt\")"
  sleep "$PAUSE"
done

echo "→ 1 mot de passe marqué (org.nspasteboard.ConcealedType)"
cat > "$WORK/secret.swift" <<EOF
import AppKit
let pb = NSPasteboard.general
pb.clearContents()
let item = NSPasteboardItem()
item.setString("$SECRET", forType: .string)
item.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
pb.writeObjects([item])
EOF
swift "$WORK/secret.swift"
sleep 1

DB="$DATA/nfp.sqlite"
TOTAL=$(sqlite3 "$DB" "SELECT count(*) FROM items")
LEAKS=$(sqlite3 "$DB" "SELECT (SELECT count(*) FROM items WHERE search_text LIKE '%$SECRET%' OR preview LIKE '%$SECRET%')
                            + (SELECT count(*) FROM item_formats WHERE CAST(data AS TEXT) LIKE '%$SECRET%')")
# Chaque copie attendue est cherchée par son contenu : une copie faite en même
# temps ailleurs sur le Mac (même presse-papiers) ne fausse pas le résultat.
q() { sqlite3 "$DB" "$1"; }
TEXTS=$(q "SELECT count(*) FROM items WHERE kind='text' AND preview LIKE 'Texte de test numéro %'")
LINKS=$(q "SELECT count(*) FROM items WHERE kind='link' AND preview LIKE 'https://skstudio.example/page/%'")
COLORS=$(q "SELECT count(*) FROM items WHERE kind='color' AND preview LIKE '#%7316'")
FILES=$(q "SELECT count(*) FROM items WHERE kind='file' AND preview LIKE 'Document de test %'")
IMAGES=$(q "SELECT count(*) FROM items WHERE kind='image'")
FOUND=$((TEXTS + LINKS + COLORS + FILES + (IMAGES > 10 ? 10 : IMAGES)))
echo
printf 'Textes %s/60 · liens %s/10 · couleurs %s/10 · images %s/10 · fichiers %s/10\n' \
  "$TEXTS" "$LINKS" "$COLORS" "$IMAGES" "$FILES"
echo "Copies attendues retrouvées : $FOUND / 100"
[ "$TOTAL" -gt "$FOUND" ] && echo "(+ $((TOTAL - FOUND)) copie(s) faite(s) ailleurs sur le Mac pendant le test)"
echo "Traces du mot de passe : $LEAKS"

if [ "$FOUND" -eq 100 ] && [ "$LEAKS" -eq 0 ]; then
  echo "✅ Critère J2 rempli"
else
  echo "❌ Critère J2 non rempli"; echo "--- journal ---"; sed 's/\x1b\[[0-9;]*m//g' "$WORK/nfp.log" | tail -20
  exit 1
fi
