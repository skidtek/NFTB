#!/usr/bin/env bash
# Construit une app et l'installe (ou la met à jour) dans le bon dossier.
#
# Usage : scripts/install.sh [--open] <app>     construit, remplace l'app ;
#                                               --open : retient INSTALL_DIR, puis lance l'app
#         scripts/install.sh --dir <app>        dit seulement dans quel dossier
#
# Le dossier, dans l'ordre (même règle que « Mettre à jour » dans OFA) :
#   1. INSTALL_DIR, s'il est donné. Avec --open (`make install`) il est retenu pour
#      toutes les apps : réglage `installDir` du domaine com.skstudio.toolbox, qu'on
#      change aussi dans OFA (Réglages → Mises à jour) ;
#   2. là où l'app est déjà installée : une mise à jour la remplace sur place ;
#   3. le dossier retenu ; 4. celui d'OFA ; 5. /Applications.
# Testé par scripts/test-install.sh (`make check`).
set -euo pipefail
cd "$(dirname "$0")/.."

DOMAIN=com.skstudio.toolbox
KEY=installDir
SYSTEM_DIR="${TOOLBOX_SYSTEM_DIR:-/Applications}" # changé seulement par les tests

OPEN=0
ONLY_DIR=0
case "${1:-}" in
  --open) OPEN=1; shift ;;
  --dir) ONLY_DIR=1; shift ;;
esac
if [ $# -ne 1 ]; then
  echo "usage : $0 [--open | --dir] <app>" >&2
  exit 2
fi
APP_ID="$1"

fail() {
  echo "erreur : $1" >&2
  exit 1
}

plist_value() { /usr/libexec/PlistBuddy -c "Print :$2" "$1" 2>/dev/null; }

# « ~ » développé même entre guillemets, chemin absolu, sans « / » final.
absolute() {
  local dir="$1"
  case "$dir" in
    "~") dir="$HOME" ;;
    "~/"*) dir="$HOME/${dir#"~/"}" ;;
  esac
  case "$dir" in
    /*) ;;
    *) dir="$PWD/$dir" ;;
  esac
  while [ "$dir" != / ] && [ "${dir%/}" != "$dir" ]; do dir="${dir%/}"; done
  printf '%s\n' "$dir"
}

# Le dossier accepte-t-il une app ? S'il n'existe pas encore : son premier parent existant.
writable() {
  local dir="$1"
  while [ ! -e "$dir" ]; do dir="$(dirname "$dir")"; done
  [ -d "$dir" ] && [ -w "$dir" ]
}

# Dossiers où l'app $1 (sigle) est installée, le plus probable d'abord. Ni les copies
# de compilation, ni la corbeille, ni les sauvegardes.
copies() {
  local plist="apps/$1/$1/Info.plist" name exe id path
  [ -f "$plist" ] || return 0
  name="$(plist_value "$plist" CFBundleName)"
  exe="$(plist_value "$plist" CFBundleExecutable)"
  id="$(plist_value "$plist" CFBundleIdentifier)"
  {
    if [ -n "$CHOSEN" ]; then printf '%s\n' "$CHOSEN/$name.app"; fi
    # La copie en marche est celle dont on se sert.
    ps -axo comm= | sed -n "s|^\(/.*/$name\.app\)/Contents/MacOS/$exe\$|\1|p"
    printf '%s\n' "$SYSTEM_DIR/$name.app" "$HOME/Applications/$name.app"
    mdfind "kMDItemCFBundleIdentifier == '$id'" 2>/dev/null || true
  } | awk '!seen[$0]++' | while IFS= read -r path; do
    case "$path" in
      */target/release/* | */target/debug/* | */.Trash/* | */.Trashes/* | */Backups.backupdb/* | */.timemachine/* | */AppTranslocation/*) continue ;;
      *"/$name.app") ;;
      *) continue ;;
    esac
    if [ "$(plist_value "$path/Contents/Info.plist" CFBundleIdentifier)" = "$id" ]; then
      dirname "$path"
    fi
  done
}

# Première copie qu'on a le droit de remplacer.
installed_dir() {
  local dir
  while IFS= read -r dir; do
    if [ -n "$dir" ] && writable "$dir"; then
      printf '%s\n' "$dir"
      return
    fi
  done <<<"$(copies "$1")"
}

PLIST="apps/$APP_ID/$APP_ID/Info.plist"
[ -f "$PLIST" ] || fail "app inconnue : $APP_ID ($PLIST introuvable)"
NAME="$(plist_value "$PLIST" CFBundleName)"
EXECUTABLE="$(plist_value "$PLIST" CFBundleExecutable)"
if [ -z "$NAME" ] || [ -z "$EXECUTABLE" ]; then fail "nom ou exécutable absent de $PLIST"; fi

CHOSEN="$(defaults read "$DOMAIN" "$KEY" 2>/dev/null || true)"
if [ -n "$CHOSEN" ]; then CHOSEN="$(absolute "$CHOSEN")"; fi

if [ -n "${INSTALL_DIR:-}" ]; then
  DEST="$(absolute "$INSTALL_DIR")"
else
  DEST="$(installed_dir "$APP_ID")"
  DEST="${DEST:-$CHOSEN}"
  DEST="${DEST:-$(installed_dir ofa)}"
  DEST="${DEST:-$SYSTEM_DIR}"
fi
if [ "$ONLY_DIR" -eq 1 ]; then
  printf '%s\n' "$DEST"
  exit 0
fi

# Avant de compiler : inutile d'attendre plusieurs minutes pour un refus.
case "$DEST/" in
  */target/release/* | */target/debug/*) fail "$DEST est un dossier de compilation, choisissez-en un autre" ;;
esac
writable "$DEST" || fail "impossible d'écrire dans $DEST. Choisissez un autre dossier : INSTALL_DIR=~/Applications make install APP=$APP_ID"

# OFA suit la progression sur ces lignes (« ./scripts/bundle.sh », « pkill »).
echo "./scripts/bundle.sh $APP_ID"
./scripts/bundle.sh "$APP_ID"

echo "pkill -x $EXECUTABLE"
# Demandé comme ⌘Q, pour que l'app garde ce qui est en cours ; de force après 10 s.
# Seulement cet utilisateur : un autre compte du Mac garde son app ouverte.
running() { pgrep -qx -U "$(id -u)" "$EXECUTABLE"; }
if running; then
  osascript -l JavaScript -e 'ObjC.import("AppKit"); function run(a) {
    const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(a[0]);
    for (let i = 0; i < apps.count; i++) apps.objectAtIndex(i).terminate;
  }' "$(plist_value "$PLIST" CFBundleIdentifier)" >/dev/null 2>&1 || true
  for _ in $(seq 50); do
    if ! running; then break; fi
    sleep 0.2
  done
  pkill -x -U "$(id -u)" "$EXECUTABLE" || true
  for _ in $(seq 50); do
    if ! running; then break; fi
    sleep 0.2
  done
  if running; then fail "$NAME ne s'est pas fermé. Quittez-le, puis réessayez"; fi
fi

# Préparée à côté puis échangée : une copie ratée laisse l'ancienne app en place.
mkdir -p "$DEST"
APP="$DEST/$NAME.app"
rm -rf "${DEST:?}/${NAME:?}.app.new"
cp -R "target/release/$NAME.app" "$APP.new" || fail "copie impossible dans $DEST"
rm -rf "${DEST:?}/${NAME:?}.app"
mv "$APP.new" "$APP"
echo "$NAME installé → $APP"

# Pas de deuxième copie : macOS pourrait lancer celle de compilation à l'ouverture de
# session, à la place de l'app installée (c'est arrivé à NFP).
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
if [ -x "$LSREGISTER" ]; then "$LSREGISTER" -u "$PWD/target/release/$NAME.app" 2>/dev/null || true; fi
rm -rf "target/release/${NAME:?}.app"

if [ "$OPEN" -eq 1 ]; then
  if [ -n "${INSTALL_DIR:-}" ]; then
    defaults write "$DOMAIN" "$KEY" -string "$DEST"
    echo "Dossier retenu pour les prochaines installations : $DEST"
  fi
  while IFS= read -r other; do
    if [ -n "$other" ] && [ "$other" != "$DEST" ]; then
      echo "Attention : une autre copie existe, $other/$NAME.app. Supprimez-la si elle ne sert plus."
    fi
  done <<<"$(copies "$APP_ID")"
  open "$APP"
fi
