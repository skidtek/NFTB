#!/usr/bin/env bash
# Construit et signe le .app d'une app de la boîte à outils.
#
# Usage : scripts/bundle.sh <app>        (ex. scripts/bundle.sh nfm)
#
# Conventions, dans apps/<app>/<app>/ (le crate binaire) :
#   Info.plist        obligatoire ; CFBundleName et CFBundleExecutable y sont lus
#   *.entitlements    facultatif
#   *.icns            facultatif (icône, cf. scripts/make-icns.sh)
# Résultat : target/release/<CFBundleName>.app, ou BUNDLE_DIR/<CFBundleName>.app
# (scripts/release.sh, pour ne pas toucher à une app lancée depuis target/release).
#
# Identité de signature : variable SIGN_IDENTITY (nom du certificat dans le
# Trousseau). Par défaut « SKStudio Dev » s'il est présent : une identité stable
# évite que macOS redemande les autorisations (agenda…) après chaque recompilation.
# Sans ce certificat, repli sur « - » (signature ad-hoc).
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage : $0 <app>" >&2
  exit 2
fi
APP_ID="$1"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

SRC="apps/$APP_ID/$APP_ID"
PLIST="$SRC/Info.plist"
if [ ! -f "$PLIST" ]; then
  echo "Info.plist introuvable : $PLIST" >&2
  exit 1
fi
plist_value() { /usr/libexec/PlistBuddy -c "Print :$1" "$PLIST"; }
NAME="$(plist_value CFBundleName)"
EXECUTABLE="$(plist_value CFBundleExecutable)"

DEFAULT_IDENTITY="SKStudio Dev"
IDENTITY="${SIGN_IDENTITY:-${NFM_SIGN_IDENTITY:-}}"
if [ -z "$IDENTITY" ]; then
  if security find-identity -p codesigning | grep -qF "\"$DEFAULT_IDENTITY\""; then
    IDENTITY="$DEFAULT_IDENTITY"
  else
    echo "Certificat « $DEFAULT_IDENTITY » absent : signature ad-hoc." >&2
    IDENTITY="-"
  fi
fi

APP="${BUNDLE_DIR:-$ROOT/target/release}/$NAME.app"
VERSION="$(cargo metadata --no-deps --format-version 1 \
  | /usr/bin/python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]==sys.argv[1]))' "$EXECUTABLE")"
BUILD="$(git rev-list --count HEAD 2>/dev/null || echo 0)"

# Les chemins de ce Mac (donc le nom de l'utilisateur) ne doivent pas finir dans le
# binaire. Séparateur 0x1f : le dossier peut contenir des espaces.
SEP=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~${SEP}--remap-path-prefix=$ROOT=."
cargo build --release -p "$EXECUTABLE" --target aarch64-apple-darwin

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/aarch64-apple-darwin/release/$EXECUTABLE" "$APP/Contents/MacOS/$EXECUTABLE"
sed -e "s/__VERSION__/$VERSION/" -e "s/__BUILD__/$BUILD/" "$PLIST" > "$APP/Contents/Info.plist"
plutil -lint -s "$APP/Contents/Info.plist"
# Dernier commit qui touche l'app ou le code partagé : OFA le compare au dépôt
# pour signaler une mise à jour, même sans changement de numéro de version.
COMMIT="$(git log -1 --format=%H -- "apps/$APP_ID" crates/toolbox-kit 2>/dev/null || true)"
if [ -n "$COMMIT" ]; then
  /usr/libexec/PlistBuddy -c "Add :ToolboxSourceCommit string $COMMIT" "$APP/Contents/Info.plist"
fi
for icon in "$SRC"/*.icns; do
  if [ -f "$icon" ]; then
    cp "$icon" "$APP/Contents/Resources/"
  fi
done

# Licence de l'app et mentions des composants libres qu'elle contient.
cp LICENSE LICENCES-TIERCES.txt "$APP/Contents/Resources/"

ENTITLEMENTS=()
for file in "$SRC"/*.entitlements; do
  if [ -f "$file" ]; then
    ENTITLEMENTS=(--entitlements "$file")
  fi
done
codesign --force --options runtime --timestamp=none "${ENTITLEMENTS[@]}" --sign "$IDENTITY" "$APP"
codesign --verify --strict "$APP"
echo "$NAME.app $VERSION ($BUILD) signé avec « $IDENTITY » → $APP"
