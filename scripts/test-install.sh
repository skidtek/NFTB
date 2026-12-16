#!/usr/bin/env bash
# Vérifie où s'installent les apps et leurs mises à jour (scripts/install.sh), pour
# toutes les apps, sans toucher au Mac : dépôt, dossiers, réglages et commandes
# système sont remplacés par des faux, dans un dossier temporaire. Chaque cas a ses
# propres dossiers neufs : rien n'est effacé entre deux cas.
set -euo pipefail
cd "$(dirname "$0")/.."

TMP="$(cd "$(mktemp -d)" && pwd -P)"
case "$TMP" in
  /private/*/* | /var/*/* | /tmp/*) ;;
  *) echo "dossier temporaire inattendu : $TMP" >&2; exit 1 ;;
esac
trap 'rm -rf "${TMP:?}"' EXIT
REPO="$TMP/dépôt"
unset INSTALL_DIR
mkdir -p "$REPO/scripts" "$TMP/bin"
cp Makefile "$REPO/"
cp scripts/install.sh "$REPO/scripts/"
APPS=()
for plist in apps/*/*/Info.plist; do
  app="$(basename "$(dirname "$plist")")"
  mkdir -p "$REPO/apps/$app/$app"
  cp "$plist" "$REPO/apps/$app/$app/"
  APPS+=("$app")
done

# Fausse compilation : une app vide, marquée « nouvelle ».
cat >"$REPO/scripts/bundle.sh" <<'EOF'
#!/usr/bin/env bash
set -eu
plist="apps/$1/$1/Info.plist"
app="target/release/$(/usr/libexec/PlistBuddy -c 'Print :CFBundleName' "$plist").app"
mkdir -p "$app/Contents"
cp "$plist" "$app/Contents/"
echo nouvelle >"$app/version"
echo compilé >"$STATE/compilé"
EOF
fake() { printf '#!/bin/bash\n%s\n' "$2" >"$TMP/bin/$1"; }
fake defaults 'f="$STATE/$2.$3"; case "$1" in read) cat "$f" 2>/dev/null ;; write) printf "%s\n" "$5" >"$f" ;; esac'
fake mdfind 'cat "$STATE/mdfind" 2>/dev/null'
fake ps 'cat "$STATE/ps" 2>/dev/null'
fake pkill 'exit 1'
fake pgrep 'exit 1'
fake open 'echo "$1" >"$STATE/open"'
chmod +x "$TMP"/bin/* "$REPO"/scripts/*
export PATH="$TMP/bin:$PATH"
cd "$REPO"

# Un Mac tout neuf : /Applications ($SYS), dossier personnel ($HOME), un autre dossier.
n=0
new_case() {
  n=$((n + 1))
  SYS="$TMP/cas$n/Applications"
  OTHER="$TMP/cas$n/Mes Apps"
  export HOME="$TMP/cas$n/moi" STATE="$TMP/cas$n/état" TOOLBOX_SYSTEM_DIR="$SYS"
  mkdir -p "$SYS" "$HOME" "$STATE"
}
value() { /usr/libexec/PlistBuddy -c "Print :$2" "apps/$1/$1/Info.plist"; }
# Pose une ancienne copie de l'app $1 dans le dossier $2.
old() {
  local app
  app="$2/$(value "$1" CFBundleName).app"
  mkdir -p "$app/Contents"
  cp "apps/$1/$1/Info.plist" "$app/Contents/"
  echo ancienne >"$app/version"
}
version() { cat "$2/$(value "$1" CFBundleName).app/version" 2>/dev/null || echo absente; }
fail=0
expect() {
  if [ "$2" != "$3" ]; then
    echo "$1 : attendu « $3 », obtenu « $2 »" >&2
    fail=1
  fi
}
run() { make -s "$@" >"$STATE/sortie" 2>&1; }

for app in "${APPS[@]}"; do
  name="$(value "$app" CFBundleName)"

  new_case
  run install APP="$app"
  expect "$app, rien de choisi" "$(version "$app" "$SYS")" nouvelle

  # Dossier choisi, puis une mise à jour sans le redonner.
  new_case
  INSTALL_DIR="~/Applications" run install APP="$app"
  expect "$app, dossier choisi" "$(version "$app" "$HOME/Applications")" nouvelle
  echo ancienne >"$HOME/Applications/$name.app/version"
  run install APP="$app"
  expect "$app, mise à jour" "$(version "$app" "$HOME/Applications")" nouvelle
  expect "$app, pas de doublon" "$(version "$app" "$SYS")" absente
  expect "$app, copie ouverte" "$(cat "$STATE/open")" "$HOME/Applications/$name.app"

  # Dossier quelconque, avec une espace.
  new_case
  run install APP="$app" INSTALL_DIR="$OTHER/"
  echo ancienne >"$OTHER/$name.app/version"
  run install APP="$app"
  expect "$app, espace" "$(version "$app" "$OTHER")" nouvelle
  expect "$app, espace, pas de doublon" "$(version "$app" "$SYS")" absente

  # Installée avant que le choix soit retenu.
  new_case
  old "$app" "$HOME/Applications"
  run install APP="$app"
  expect "$app, ~/Applications sans réglage" "$(version "$app" "$HOME/Applications")" nouvelle
  expect "$app, ~/Applications, pas de doublon" "$(version "$app" "$SYS")" absente

  # Déplacée à la main ; la copie de compilation ne compte pas.
  new_case
  build="$TMP/cas$n/x/target/release"
  old "$app" "$OTHER"
  old "$app" "$build"
  printf '%s\n' "$build/$name.app" "$OTHER/$name.app" >"$STATE/mdfind"
  run install APP="$app"
  expect "$app, déplacée" "$(version "$app" "$OTHER")" nouvelle
  expect "$app, copie de compilation intacte" "$(version "$app" "$build")" ancienne

  # Deux copies : celle qui tourne est celle dont on se sert.
  new_case
  old "$app" "$SYS"
  old "$app" "$HOME/Applications"
  echo "$HOME/Applications/$name.app/Contents/MacOS/$(value "$app" CFBundleExecutable)" >"$STATE/ps"
  run install APP="$app"
  expect "$app, copie en marche" "$(version "$app" "$HOME/Applications")" nouvelle
  expect "$app, autre copie intacte" "$(version "$app" "$SYS")" ancienne
  expect "$app, autre copie signalée" "$(grep -c "autre copie existe, $SYS" "$STATE/sortie")" 1
done

# Un outil nouveau rejoint OFA ; `make place` (OFA) ne change pas le choix retenu.
new_case
old ofa "$HOME/Applications"
run install APP=nfm
expect "nouvel outil à côté d'OFA" "$(version nfm "$HOME/Applications")" nouvelle
INSTALL_DIR="$SYS" run place APP=nfp
expect "place dans le dossier demandé" "$(version nfp "$SYS")" nouvelle
expect "place ne retient rien" "$(defaults read com.skstudio.toolbox installDir || true)" ""

# Dossier interdit : refus avant de compiler, rien de perdu ; puis le dossier choisi.
new_case
old nfm "$SYS"
chmod a-w "$SYS"
if run install APP=nfm; then expect "dossier interdit" accepté refusé; fi
expect "message utile" "$(grep -c '^erreur : impossible' "$STATE/sortie")" 1
expect "rien compilé" "$(cat "$STATE/compilé" 2>/dev/null || true)" ""
expect "ancienne app gardée" "$(version nfm "$SYS")" ancienne
INSTALL_DIR="~/Applications" run install APP=nfm
echo ancienne >"$HOME/Applications/NFM.app/version"
run install APP=nfm
expect "repli sur le dossier choisi" "$(version nfm "$HOME/Applications")" nouvelle
chmod u+w "$SYS"

if [ "$fail" -eq 0 ]; then echo "Installation et mises à jour : ${#APPS[@]} apps vérifiées."; fi
exit "$fail"
