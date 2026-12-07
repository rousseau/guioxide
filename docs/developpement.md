# Développement : conventions communes

guioxide relie quatre dépôts. Chacun se développe indifféremment sur trois machines, selon
leur charge : un Mac Apple Silicon (Metal), une station Linux x86_64 et une station Linux
aarch64, toutes deux avec GPU NVIDIA (CUDA, Vulkan). Le but n'est pas d'avoir une seule
machine, mais que **chaque outil compile, se teste et produise les mêmes fichiers sur les trois
architectures : macOS arm64, Linux x86_64 et Linux aarch64**.

**Une seule machine active à la fois.** Tout le travail en cours vit sur une machine. Avant de
la quitter, tout est committé et poussé, branches de travail comprises, sans stash ; on reprend
sur la suivante par un `git pull --ff-only`. Les données lourdes ne passent jamais par git :
elles sont rapatriées depuis un stockage S3 commun, traitées en local, puis renvoyées.

## État actuel (novembre 2026)

| | medoxide | surfoxide | gyroxide |
|---|---|---|---|
| Tests CPU | Linux x86_64, macOS arm64 (CI) ; Linux aarch64 | Linux x86_64, macOS arm64 (CI) ; Linux aarch64 | Linux x86_64, macOS arm64 (CI) ; Linux aarch64 |
| Toolchain | **1.99.1** ([PR #7](https://github.com/rousseau/medoxide/pull/7)) | **1.99.1** ([PR #1](https://github.com/rousseau/surfoxide/pull/1)) | **1.99.1** ([PR #1](https://github.com/rousseau/gyroxide/pull/1)) |
| Burn | **0.22.1**, `wgpu` | **0.22.1**, features `wgpu` / `cuda` | **0.22.1**, `wgpu` par défaut, `cuda` prévu (non testé) ; CPU NdArray f64 |
| CI | fmt, clippy, test (tests sur données locales sautés en CI) ; ubuntu + macos | fmt, clippy, test, selftest ; ubuntu + macos | fmt, clippy, test ; ubuntu + macos |

## Ce qu'il faut harmoniser

### 1. Toolchain : une version épinglée, la même partout

Même `rust-toolchain.toml` dans les quatre dépôts, avec une version exacte (la dernière
stable au moment de la montée ; ≥ 1.95, imposée par surfoxide) et les composants `rustfmt` et
`clippy`. On la monte ensemble, par une PR dans chaque dépôt, guioxide compris.

```toml
[toolchain]
channel = "1.99.1"            # même valeur dans les 4 dépôts (octobre 2026)
components = ["rustfmt", "clippy"]
```

### 2. Backends : `wgpu` par défaut, `cuda` en option, CPU pour les tests

| Feature | Rôle | Où |
|---|---|---|
| `wgpu` (défaut) | Metal sur Mac, Vulkan sur Linux | tout le monde, tous les jours |
| `cuda` | performance sur les stations NVIDIA | optionnel |
| backend CPU (`flex` ; `ndarray` dans gyroxide) | oracle, tests en CI | toujours compilé |

Conséquence : chaque outil doit pouvoir tourner sur les trois machines, Metal sur le Mac,
Vulkan ou CUDA sur les deux stations. Les tests de CI tournent sur le backend CPU, puisque les
machines GitHub n'ont pas de GPU.

Sous Linux aarch64, `--features cuda` exige de lier avec `lld` (`-C link-arg=-fuse-ld=lld`) :
le lieur GNU ne résout pas les symboles du LLVM statique embarqué par `cubecl-llvm`. Sous
Linux x86_64, `rust-lld` est déjà le lieur par défaut.

### 3. Burn : une même version stable, montée ensemble

Fait en novembre 2026 : Burn 0.22.1 (CubeCL 0.11.3) dans les trois outils. Pas bloquant pour
guioxide, qui ne lie pas Burn, mais des versions différentes font diverger les comportements
(wgpu, CubeCL) entre outils. Règle : une montée de version se fait dans les trois dépôts à la
fois, chacun avec son critère de validation fixé avant (mêmes tests ; pour gyroxide, une
simulation de référence identique sur CPU).

Reste à faire : le backend CPU de gyroxide est encore NdArray en f64, déprécié depuis Burn
0.22 ; il passera à `flex` en f64, comme medoxide et surfoxide.

### 4. CI identique dans les quatre dépôts

```yaml
strategy:
  matrix:
    os: [ubuntu-latest, macos-latest]
steps:
  - cargo fmt --all --check
  - cargo clippy --all-targets -- -D warnings
  - cargo test --release            # backend CPU
```

- Les tests qui exigent un GPU sont marqués `#[ignore = "gpu"]` et lancés à la main sur
  chaque machine : `cargo test --release -- --ignored`.
- Avant une version, on lance ces tests GPU sur les trois machines (Metal ; CUDA et Vulkan
  sur x86_64 et sur aarch64).
- Plus tard, une des stations peut servir de *runner* auto-hébergé pour automatiser les tests GPU.

### 5. Un jeu de test commun

C'est ce qui permet de développer guioxide sans relancer toute la chaîne, et de vérifier que
le contrat de données tient.

- Un **petit jeu BIDS sans données de patiente** : **fantôme numérique** (décidé le 20 oct. 2026),
  piles simulées à partir d'un atlas fœtal public dont la licence permet la redistribution, avec
  mouvement connu. 1 sujet, 1 session, 3 piles T2w.
- Il contient **les sorties de toutes les étapes** conformes au contrat : masques, volume
  SVR, `motion.tsv`, `slicequality.tsv`, segmentation, surfaces GIfTI, un court run gyroxide.
- Hébergé comme les poids de fetalbet (Hugging Face), avec un script de téléchargement et
  une somme SHA-256. Rien dans les dépôts git.
- Chaque outil a un test d'intégration (ignoré par défaut, lancé avant version) qui
  régénère sa part du jeu et la compare à la référence.

Le guide d'utilisation (`guide/`, publié sur <https://rousseau.github.io/guioxide/>) se vérifie à la main sur ce jeu :
`guide/verifier-pipeline.sh` rejoue les commandes de la page « Le pipeline à la main » (marquées `<!-- verifie -->`)
et contrôle les sorties ; à relancer à chaque version des outils (trop long pour la CI).

### 6. Conventions de code et de documentation

- Même `rustfmt.toml` (`max_width = 120`, réglage déjà en usage dans gyroxide) et mêmes lints
  clippy.
- Documentation et commentaires en français (déjà le cas), noms d'API en anglais ou en
  français mais cohérents dans un même crate.
- Chaque binaire accepte `--version` et écrit sa version dans `dataset_description.json`
  (`GeneratedBy`) de ses dérivées.
- Erreurs : messages destinés à l'utilisateur, avec le chemin du fichier en cause.

## guioxide sur les trois machines

- **Mac** : natif, Metal.
- **Stations Linux (x86_64 et aarch64)** : natif, Vulkan via le pilote NVIDIA. La station
  x86_64 reste la référence Linux : guioxide y est essayé à chaque jalon, en plus de la CI.

## Ordre conseillé

1. Épingler la même toolchain et poser la même CI (une PR par dépôt).
2. Constituer le jeu de test.
3. Aligner les sorties sur le contrat (issues de [issues/](issues/)).
4. ~~Converger les versions de Burn~~ (fait, 0.22.1) ; les monter ensemble par la suite.
