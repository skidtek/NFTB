# Boîte à outils SKStudio. Chaque cible agit sur une app : make run APP=nfm
# (NFM par défaut). Les noms sont lus dans apps/<app>/<app>/Info.plist.

APP ?= nfm
# Dossier d'installation (/Applications par défaut) :
#   INSTALL_DIR=~/Applications make install APP=ofa
# Un « ~ » en tête est remplacé par le dossier personnel, même entre guillemets.
INSTALL_DIR ?= /Applications
DEST = $(patsubst ~%,$(HOME)%,$(INSTALL_DIR))
# Crates en Rust pur, testés par make check (un par app).
CORE_CRATES := ofa nfm nfp nff ncb nlf-core
PLIST := apps/$(APP)/$(APP)/Info.plist
NAME = $(shell /usr/libexec/PlistBuddy -c "Print :CFBundleName" $(PLIST))
EXECUTABLE = $(shell /usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" $(PLIST))

.PHONY: bundle place install run stop check nouveautes clean

bundle:
	./scripts/bundle.sh $(APP)

# Arrête l'instance en cours et attend qu'elle soit vraiment partie.
stop:
	pkill -x $(EXECUTABLE) || true
	while pgrep -qx $(EXECUTABLE); do sleep 0.2; done

# Construit et remplace l'app dans $(INSTALL_DIR), sans la lancer (OFA s'en sert
# pour qu'un outil arrêté reste arrêté).
place: bundle stop
	mkdir -p "$(DEST)"
	rm -rf "$(DEST)/$(NAME).app"
	cp -R "target/release/$(NAME).app" "$(DEST)/$(NAME).app"

install: place
	open "$(DEST)/$(NAME).app"

run: bundle stop
	open "target/release/$(NAME).app"

# Met à jour nouveautes/README.md, l'historique illustré de toutes les apps.
nouveautes:
	./scripts/nouveautes.py

# Toutes les apps : page « Nouveautés » de chaque fonction nouvelle, format, lints,
# tests des crates en Rust pur (*-core).
check:
	./scripts/check-news.sh
	cargo fmt --all
	cargo clippy --all-targets -- -D warnings
	cargo test $(addprefix -p ,$(CORE_CRATES)) -p toolbox-kit

clean:
	cargo clean
