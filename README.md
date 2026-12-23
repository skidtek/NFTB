# NFTB — Never Forget Toolbox

La boîte à outils de SKStudio : des petites apps macOS natives, écrites en Rust, qui font chacune une seule chose bien. Chaque outil est une app indépendante.

| App | Ce qu'elle fait | Version | Télécharger |
| --- | --- | --- | --- |
| [OFA — One For All](apps/ofa) | Le lanceur : retrouve, pilote et met à jour les outils de la boîte. | 0.7.1 | [OFA.dmg](https://github.com/skidtek/NFTB/releases/download/ofa-v0.7.1/OFA-0.7.1.dmg) |
| [NFM — Never Forget Meeting](apps/nfm) | Alerte plein écran avant chaque réunion de votre agenda, avec « Rejoindre » en un clic. | 0.5.1 | [NFM.dmg](https://github.com/skidtek/NFTB/releases/download/nfm-v0.5.1/NFM-0.5.1.dmg) |
| [NFP — Never Forget a Paste](apps/nfp) | Historique du presse-papiers : retrouver au clavier et recoller tout ce qui a été copié. | 0.7.1 | [NFP.dmg](https://github.com/skidtek/NFTB/releases/download/nfp-v0.7.1/NFP-0.7.1.dmg) |
| [NFF — Never Forget a Frame](apps/nff) | Captures d'écran, annotation, pipette à couleurs et règle à pixels. | 0.7.1 | [NFF.dmg](https://github.com/skidtek/NFTB/releases/download/nff-v0.7.1/NFF-0.7.1.dmg) |
| [NCB — Never a Crowded Bar](apps/ncb) | Une barre des menus jamais encombrée : les icônes utiles visibles, les autres rangées. | 0.3.1 | [NCB.dmg](https://github.com/skidtek/NFTB/releases/download/ncb-v0.3.1/NCB-0.3.1.dmg) |
| [NLF — Never Lose Focus](apps/nlf) | Un minuteur de focus dans la barre des menus, où chaque session donne un fruit. | 0.3.0 | [NLF.dmg](https://github.com/skidtek/NFTB/releases/download/nlf-v0.3.0/NLF-0.3.0.dmg) |

D'autres outils arrivent : ils seront ajoutés ici au fil de leur publication.

**[Voir toutes les nouveautés, version par version →](nouveautes/README.md)**

## Aperçu

### OFA — One For All

![La fenêtre One For All : chaque outil, son état et ses mises à jour](docs/screenshots/ofa-grille.png)

*La fenêtre One For All : chaque outil, son état et ses mises à jour*

![La même fenêtre en liste](docs/screenshots/ofa-liste.png)

*La même fenêtre en liste*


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


## Principes

- **Natives :** interface 100 % AppKit (via [`objc2`](https://github.com/madsmtm/objc2)), pas de web view.
- **Privées :** aucun compte, aucun serveur, aucune télémétrie, aucun accès réseau (sauf : chaque app cherche ses mises à jour sur GitHub quand vous le demandez, ou chaque jour si vous cochez l'option ; OFA télécharge les outils que vous installez, et lit la liste des versions publiées sur GitHub à votre demande ; NFP charge l'aperçu des liens copiés, option activée par défaut et décochable).
- **Légères :** une icône dans la barre des menus, pas d'icône dans le Dock.
- **Personnalisables :** chaque comportement visible a un défaut sobre et un réglage.

## Installer sans rien compiler

Il faut un Mac Apple silicon sous macOS 26, et c'est tout.

1. Téléchargez l'app voulue dans le tableau ci-dessus (colonne **Télécharger**), puis ouvrez le fichier `.dmg`.
2. Dans la fenêtre, glissez l'app sur le dossier **Applications**, puis ouvrez-la depuis ce dossier.
3. La première fois, macOS refuse de l'ouvrir : les apps sont signées par SKStudio, mais pas vérifiées par Apple. Cliquez **Terminé**, allez dans **Réglages Système → Confidentialité et sécurité**, descendez jusqu'au message qui nomme l'app, et cliquez **Ouvrir quand même**. N'acceptez que pour une app téléchargée depuis cette page.

**Mettre à jour :** chaque app se met à jour seule, sans les autres et sans OFA : **Rechercher une mise à jour…** dans son menu, ou **Vérifier chaque jour** dans ses Réglages. L'app télécharge sa nouvelle version, vérifie qu'elle est signée par SKStudio, puis se relance. Vos réglages et les autorisations accordées sont conservés. Les versions qui n'ont pas encore cette commande se remplacent une dernière fois à la main, comme à l'installation.

**OFA, le lanceur**, est facultatif : sa fenêtre présente tous les outils, et installe ou met à jour chacun d'un clic.

## Installer depuis le code source

Pour les développeurs : OFA peut aussi compiler les outils sur votre Mac à partir de ce dépôt.

Prérequis : un Mac Apple silicon sous macOS 26, les outils en ligne de commande Xcode (`xcode-select --install`) et Rust ([rustup.rs](https://rustup.rs)).

**1. Installer OFA**

```bash
git clone https://github.com/skidtek/NFTB.git ~/Developer/Toolbox
cd ~/Developer/Toolbox
make install APP=ofa
```

OFA est construit, signé, copié dans `/Applications` et lancé. Pour l'installer ailleurs (sans droits d'administrateur, par exemple), indiquez le dossier : `INSTALL_DIR=~/Applications make install APP=ofa`. Ce dossier est retenu : les autres outils s'y installent aussi, et chaque mise à jour, depuis OFA ou au Terminal, remplace l'app là où elle se trouve. Il se change dans les Réglages d'OFA, onglet **Mises à jour**. OFA cherche le dépôt dans `~/Developer/Toolbox` : si vous l'avez cloné ailleurs, indiquez son dossier dans les Réglages d'OFA, onglet **Mises à jour**.

**2. Installer les outils**

Dans les Réglages d'OFA, onglet **Mises à jour**, choisissez **Le code source, compilé sur ce Mac**. Dans sa fenêtre, la section **À découvrir** présente chaque outil avec son résumé. Cliquez **Installer** sur ceux qui vous intéressent : OFA les compile, les copie dans le dossier d'installation (celui d'OFA, sauf si vous en choisissez un autre) et les lance. Installez-en d'autres quand vous voulez.

**3. Rester à jour**

Dans les Réglages d'OFA, onglet **Mises à jour**, cochez « Vérifier automatiquement » (désactivé par défaut). OFA signale alors les nouvelles versions et les installe d'un clic, lui compris (**Mettre à jour**, **Tout mettre à jour**).

**Signature :** sans certificat, les apps sont signées « ad-hoc » et fonctionnent normalement, mais macOS redemande leurs autorisations après chaque mise à jour. Pour l'éviter, créez une fois dans Trousseau d'accès un certificat de signature de code auto-signé nommé **SKStudio Dev** (Assistant de certification → Créer un certificat, type « Signature de code ») : OFA et `make` s'en servent automatiquement.

**Sans OFA :** chaque outil s'installe aussi seul, depuis le dépôt : `make install APP=<app>` (par exemple `make install APP=nfp`).

## Développer

```bash
make check              # format, lints, tests
make run APP=ofa        # construit et lance depuis target/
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

[PolyForm Shield 1.0.0](LICENSE) © 2026 SKStudio. Le code est consultable, mais ce n'est pas une licence open source :

- **Vous pouvez** utiliser les apps, y compris au travail, lire le code, le compiler, le modifier et le partager avec sa licence.
- **Vous ne pouvez pas** en tirer un produit, même gratuit, qui concurrence ces apps ou les autres produits de SKStudio.

Ce résumé ne remplace pas le texte de la licence. Les versions publiées sous licence MIT, jusqu'au 18 décembre 2026, le restent. Les composants libres utilisés gardent leur propre licence : [LICENCES-TIERCES.txt](LICENCES-TIERCES.txt).
