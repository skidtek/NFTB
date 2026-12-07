# NFTB — Never Forget Toolbox

La boîte à outils de SKStudio : des petites apps macOS natives, écrites en Rust, qui font chacune une seule chose bien. Chaque outil est une app indépendante.

| App | Ce qu'elle fait | Version |
| --- | --- | --- |
| [NFM — Never Forget Meeting](apps/nfm) | Alerte plein écran avant chaque réunion de votre agenda, avec « Rejoindre » en un clic. | 0.2.0 |
| [NFP — Never Forget a Paste](apps/nfp) | Historique du presse-papiers : retrouver au clavier et recoller tout ce qui a été copié. | 0.2.0 |
| [NFF — Never Forget a Frame](apps/nff) | Captures d'écran, annotation, pipette à couleurs et règle à pixels. | 0.1.0 |
| [OFA — One For All](apps/ofa) | Le lanceur : retrouve, pilote et met à jour les outils de la boîte. | 0.1.1 |

D'autres outils arrivent : ils seront ajoutés ici au fil de leur publication.

## Aperçu

### NFM — Never Forget Meeting

![L'alerte plein écran, quelques minutes avant la réunion](docs/screenshots/nfm-alerte.png)

*L'alerte plein écran, quelques minutes avant la réunion*


### NFP — Never Forget a Paste

![Le bandeau de l'historique : textes, liens, couleurs, recherche et filtres](docs/screenshots/nfp-historique.png)

*Le bandeau de l'historique : textes, liens, couleurs, recherche et filtres*


### NFF — Never Forget a Frame

![La barre de capture (⌃⇧1) : écran, fenêtre, zone, texte, pipette, mesure](docs/screenshots/nff-barre.png)

*La barre de capture (⌃⇧1) : écran, fenêtre, zone, texte, pipette, mesure*

![L'éditeur d'annotations : flèches, formes, texte, surligneur, flou, numéros](docs/screenshots/nff-editeur.png)

*L'éditeur d'annotations : flèches, formes, texte, surligneur, flou, numéros*


### OFA — One For All

![La fenêtre One For All : chaque outil, son état et ses mises à jour](docs/screenshots/ofa-grille.png)

*La fenêtre One For All : chaque outil, son état et ses mises à jour*

![La même fenêtre en liste](docs/screenshots/ofa-liste.png)

*La même fenêtre en liste*


## Principes

- **Natives :** interface 100 % AppKit (via [`objc2`](https://github.com/madsmtm/objc2)), pas de web view.
- **Privées :** aucun compte, aucun serveur, aucune télémétrie, aucun accès réseau (sauf OFA, sur option désactivée par défaut : la liste des versions publiées sur GitHub).
- **Légères :** une icône dans la barre des menus, pas d'icône dans le Dock.
- **Personnalisables :** chaque comportement visible a un défaut sobre et un réglage.

## Installer depuis le code source

Prérequis : un Mac Apple silicon sous macOS 26, les outils en ligne de commande Xcode (`xcode-select --install`) et Rust ([rustup.rs](https://rustup.rs)).

```bash
git clone https://github.com/skidtek/NFTB.git
cd NFTB
make install APP=nfm
```

L'app est construite, signée et copiée dans `/Applications`, puis lancée.

**Signature :** sans certificat, l'app est signée « ad-hoc » et fonctionne normalement, mais macOS redemande ses autorisations après chaque recompilation. Pour l'éviter, créez une fois un certificat de signature de code auto-signé dans Trousseau d'accès (Assistant de certification → Créer un certificat, type « Signature de code »), puis :

```bash
SIGN_IDENTITY="Nom de votre certificat" make install APP=nfm
```

## Développer

```bash
make check              # format, lints, tests
make run APP=nfm        # construit et lance depuis target/
```

| Dossier | Contenu |
| --- | --- |
| `apps/<app>/<app>-core` | Logique métier en Rust pur, testée, sans framework Apple |
| `apps/<app>/<app>-macos` | Interface et intégration macOS de l'app |
| `apps/<app>/<app>` | Binaire, `Info.plist`, entitlements, icône |
| `apps/<app>/SPEC.md` | Cahier des charges de l'app |
| `crates/toolbox-kit` | Code macOS partagé entre les apps |
| `scripts/` | Construction du `.app` (`bundle.sh`) et des icônes |

## Licence

[MIT](LICENSE) © 2026 SKStudio
