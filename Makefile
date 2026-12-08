# Boîte à outils SKStudio. Chaque cible agit sur une app : make run APP=nfm
# (NFM par défaut). Les noms sont lus dans apps/<app>/<app>/Info.plist.

APP ?= nfm
# Crates en Rust pur, testés par make check (un par app).
CORE_CRATES := ofa nfm nfp nff ncb-core
PLIST := apps/$(APP)/$(APP)/Info.plist
NAME = $(shell /usr/libexec/PlistBuddy -c "Print :CFBundleName" $(PLIST))
EXECUTABLE = $(shell /usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" $(PLIST))

.PHONY: bundle place install run stop check clean

bundle:
	./scripts/bundle.sh $(APP)

# Arrête l'instance en cours et attend qu'elle soit vraiment partie.
stop:
	pkill -x $(EXECUTABLE) || true
	while pgrep -qx $(EXECUTABLE); do sleep 0.2; done

# Construit et remplace l'app dans /Applications, sans la lancer (OFA s'en sert
# pour qu'un outil arrêté reste arrêté).
place: bundle stop
	rm -rf "/Applications/$(NAME).app"
	cp -R "target/release/$(NAME).app" "/Applications/$(NAME).app"

install: place
	open "/Applications/$(NAME).app"

run: bundle stop
	open "target/release/$(NAME).app"

# Toutes les apps : format, lints, tests des crates en Rust pur (*-core).
check:
	cargo fmt --all
	cargo clippy --all-targets -- -D warnings
	cargo test $(addprefix -p ,$(CORE_CRATES)) -p toolbox-kit

clean:
	cargo clean
