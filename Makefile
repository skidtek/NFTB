# Boîte à outils SKStudio. Chaque cible agit sur une app : make run APP=nfm
# (NFM par défaut). Les noms sont lus dans apps/<app>/<app>/Info.plist.

APP ?= nfm
# Dossier d'installation, pour n'importe quelle app :
#   INSTALL_DIR=~/Applications make install APP=ofa
# Il est retenu : ensuite, `make install APP=…` suffit, et met à jour l'app là où elle
# est. Sans choix : /Applications. Toute la règle est dans scripts/install.sh.
export INSTALL_DIR
# Crates en Rust pur, testés par make check (un par app).
CORE_CRATES := ofa nfm nfp nff ncb nlf-core
PLIST := apps/$(APP)/$(APP)/Info.plist
NAME = $(shell /usr/libexec/PlistBuddy -c "Print :CFBundleName" $(PLIST))
EXECUTABLE = $(shell /usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" $(PLIST))

.PHONY: bundle place install run stop check nouveautes licences clean

bundle:
	./scripts/bundle.sh $(APP)

# Arrête l'instance en cours et attend qu'elle soit vraiment partie.
stop:
	pkill -x $(EXECUTABLE) || true
	while pgrep -qx $(EXECUTABLE); do sleep 0.2; done

# Construit et remplace l'app, sans la lancer (OFA s'en sert pour qu'un outil arrêté
# reste arrêté).
place:
	@./scripts/install.sh $(APP)

install:
	@./scripts/install.sh --open $(APP)

run: bundle stop
	open "target/release/$(NAME).app"


# Met à jour nouveautes/README.md, l'historique illustré de toutes les apps.
nouveautes:
	./scripts/nouveautes.py

# Met à jour LICENCES-TIERCES.txt, les mentions des composants libres (après un
# changement de dépendance).
licences:
	./scripts/licences.py

# Toutes les apps : page « Nouveautés » de chaque fonction nouvelle, dossier
# d'installation respecté par les mises à jour, licences des composants, format, lints,
# tests des crates en Rust pur (*-core).
check:
	./scripts/check-news.sh
	./scripts/test-install.sh
	./scripts/licences.py --check
	cargo fmt --all
	cargo clippy --all-targets -- -D warnings
	cargo test $(addprefix -p ,$(CORE_CRATES)) -p toolbox-kit

clean:
	cargo clean
