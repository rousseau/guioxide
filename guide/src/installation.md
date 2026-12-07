# Installation

Aujourd'hui, chaque outil se compile depuis ses sources, sous Linux ou macOS. Une installation en une seule commande
est prévue pour toute la suite (printemps 2027) ; elle n'est pas encore là.

## Ce qu'il faut

- **Rust**, installé avec [rustup](https://rustup.rs). Chaque dépôt fixe sa version de Rust (fichier
  `rust-toolchain.toml`) : rustup la télécharge tout seul à la première compilation.
- **git**, pour récupérer les sources.
- **Un peu de place** : chaque outil compilé prend quelques gigaoctets dans son dossier `target/` pendant la
  compilation.
- **Facultatif : un GPU.** Les outils choisissent seuls où calculer : CUDA sur une carte NVIDIA (si l'outil a été
  compilé pour), Metal sur un Mac, sinon le processeur. Tout marche sans GPU, plus lentement.
- **Pour `gyroxide mesh` : TetGen**, un programme externe qui découpe l'hémisphère en tétraèdres.
  - Debian, Ubuntu : `sudo apt install tetgen`
  - macOS : `conda create -n tetgen -c conda-forge tetgen` (gyroxide trouve tout seul un environnement conda nommé
    `tetgen`).

## Compiler les quatre outils

```bash
mkdir -p ~/oxide && cd ~/oxide
for depot in medoxide surfoxide gyroxide guioxide; do
  git clone https://github.com/rousseau/$depot.git
done
(cd medoxide  && cargo build --release)   # medx
(cd surfoxide && cargo build --release)   # surfx
(cd gyroxide  && cargo build --release)   # gyroxide
(cd guioxide  && cargo build --release)   # guioxide
```

La première compilation de chaque outil prend plusieurs minutes. Les programmes sont ensuite dans `target/release/`
de chaque dossier. Pour les appeler par leur nom, ajoutez ces dossiers au `PATH` :

```bash
export PATH="$HOME/oxide/medoxide/target/release:$HOME/oxide/surfoxide/target/release:$HOME/oxide/gyroxide/target/release:$HOME/oxide/guioxide/target/release:$PATH"
```

(à mettre dans `~/.bashrc` ou `~/.zshrc` pour la garder). Vérifiez :

```bash
medx --version
surfx --version
gyroxide --version
```

Sur un Mac, guioxide peut aussi s'installer comme une application du Dock : voir le README de guioxide.

## Les poids des réseaux

Certaines commandes utilisent un réseau de neurones (masque du cerveau, segmentation). Leurs poids sont
**téléchargés automatiquement** au premier usage, vérifiés, puis gardés dans `~/.cache/` : il faut le réseau la
première fois seulement. Hors ligne, la page de l'outil dit où les déposer à l'avance.

## Problèmes fréquents

- **`error: linker cc not found`** (Linux) : il manque un compilateur C. `sudo apt install build-essential`.
- **La compilation de medx échoue sur `cmake`** : `sudo apt install cmake` (Linux) ou `brew install cmake` (macOS).
- **`gyroxide mesh` ne trouve pas TetGen** : installez-le comme ci-dessus, ou donnez son chemin avec
  `--tetgen /chemin/vers/tetgen`.
