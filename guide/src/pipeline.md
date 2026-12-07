# Le pipeline à la main

Cette page enchaîne les commandes, de trois piles T2 brutes à une simulation courte du plissement, sur le
[fantôme d'exemple](donnees-exemple.md). Chaque bloc se copie tel quel dans un terminal.

```
piles T2 ──medx fetalbet──▶ masques
piles + masques ──medx svr recon──▶ volume 3D
volume 3D ──medx bounti──▶ segmentation ──surfx run──▶ surfaces
surfaces ──gyroxide mesh──▶ maillage ──gyroxide run──▶ plissement simulé
```

Les étapes 1 à 4 travaillent sur des **fichiers**, avec des chemins écrits en entier : c'est ce qu'il faut pour vos
propres piles, où qu'elles soient. Les étapes 5 et 6 (gyroxide) lisent une **séance BIDS** ; on la range à
l'étape 5.

## Avant de commencer

Il faut les quatre outils [installés](installation.md) et le fantôme [téléchargé](donnees-exemple.md) dans
`~/oxide/exemple`. Une variable donne le dossier de travail, où tout sera écrit :

<!-- verifie -->
```bash
TRAVAIL=~/oxide/travail
PILES=~/oxide/exemple/jeu/sub-fant01/ses-01/anat
mkdir -p "$TRAVAIL"
ls "$PILES"/*_T2w.nii.gz
```

Vous devez voir les trois piles (`acq-simax`, `acq-simcor`, `acq-simsag`).

## 1. Masque du cerveau de chaque pile

**À quoi ça sert.** Un réseau de neurones trouve le cerveau dans chaque pile. Le masque limite la reconstruction au
cerveau et accélère l'estimation du mouvement.

**Entrée.** Une pile NIfTI. **Commande**, une fois par pile :

<!-- verifie -->
```bash
for plan in simax simcor simsag; do
  medx fetalbet \
    --input  "$PILES/sub-fant01_ses-01_acq-${plan}_run-1_T2w.nii.gz" \
    --output "$TRAVAIL/masque_${plan}.nii.gz"
done
```

**Ce qu'on obtient.** Trois masques `masque_*.nii.gz`, de la taille de leur pile. La première fois, les poids du
réseau (121 Mo) sont téléchargés dans `~/.cache/medoxide/`. Temps : environ 40 s pour les trois piles sur une station
de calcul.

**Vérifier.** Ouvrez une pile et son masque dans guioxide (voir la fin de la page) : le contour doit suivre le
cerveau sur toutes les coupes, sans déborder sur le liquide amniotique ni couper le cervelet.

**Problèmes fréquents.**
- *Pas de réseau* : téléchargez les poids à l'avance (voir le [livre de medoxide](https://github.com/rousseau/medoxide/blob/main/book/src/installation.md))
  et donnez-les avec `--model attunet.bpk`.
- *Masque vide ou décalé* sur vos propres piles : vérifiez l'orientation dans l'en-tête NIfTI (une pile convertie
  sans orientation donne un masque faux).

## 2. Reconstruction du volume 3D

**À quoi ça sert.** Le fœtus bouge entre les coupes. `medx svr recon` estime le mouvement de chaque coupe, puis
reconstruit un volume 3D net à partir de toutes les piles.

**Entrée.** Au moins deux piles de plans différents et leurs masques, **dans le même ordre**. **Commande :**

<!-- verifie -->
```bash
medx svr recon \
  --input "$PILES"/sub-fant01_ses-01_acq-sim{ax,cor,sag}_run-1_T2w.nii.gz \
  --mask  "$TRAVAIL"/masque_sim{ax,cor,sag}.nii.gz \
  --output  "$TRAVAIL/volume.nii.gz" \
  --poses   "$TRAVAIL/mouvement.tsv" \
  --quality "$TRAVAIL/qualite_coupes.tsv"
```

**Ce qu'on obtient.** Le volume `volume.nii.gz` (voxels de 0,8 mm), le mouvement estimé de chaque coupe
(`mouvement.tsv`) et un score de qualité par coupe (`qualite_coupes.tsv`). Temps : environ 9 min sur le processeur
d'une station de calcul.

**Options utiles.**
- `--resolution-mm 0.5` : voxels plus fins (plus long ; nécessaire pour `medx multibounti`).
- `--motion s2v` : estimation coupe-volume, plus lente, pour les piles très agitées.
- `--alpha 0.05` : lissage du volume (plus grand : plus lisse).
- `--device wgpu` ou `cuda` : calcul sur GPU (par défaut, le processeur, aujourd'hui le plus rapide pour cette étape).

**Vérifier.** Le volume doit être net dans les trois plans, sans dédoublement des contours ni stries. Dans guioxide,
l'onglet Reconstruction montre aussi le mouvement par coupe.

**Problèmes fréquents.**
- *« deux stacks au moins »* : il faut au moins deux piles de plans différents.
- *Volume flou ou dédoublé* : une pile très agitée peut gêner ; essayez `--motion s2v`, ou retirez la pile en cause.

## 3. Segmentation des tissus

**À quoi ça sert.** `medx bounti` étiquette 19 tissus du cerveau fœtal (substance blanche, cortex, ventricules,
cervelet…) dans le volume reconstruit.

**Entrée.** Le volume de l'étape 2. **Commande :**

<!-- verifie -->
```bash
medx bounti \
  --input  "$TRAVAIL/volume.nii.gz" \
  --output "$TRAVAIL/segmentation.nii.gz" \
  --brain-mask "$TRAVAIL/masque_cerveau.nii.gz"
```

**Ce qu'on obtient.** `segmentation.nii.gz` (une étiquette par voxel), la table des étiquettes
`segmentation.tsv` écrite à côté, et le masque du cerveau. Les poids du réseau sont téléchargés au premier usage.
Temps : environ 2 min 30.

**Options utiles.** `--device cpu` si la mémoire du GPU ne suffit pas. Pour 43 étiquettes plus fines, `medx
multibounti` sur un volume reconstruit à 0,5 mm (voir la page de [medx](outils/medx.md)).

**Vérifier.** Superposez la segmentation au volume : le cortex (ruban gris) doit être continu, sans trou ni
débordement sur le liquide.

**Problème fréquent.** *Mémoire insuffisante* : relancez avec `--device cpu`.

## 4. Surfaces du cortex

**À quoi ça sert.** `surfx run` tire de la segmentation la **surface blanche** (limite substance blanche / cortex)
et la **surface piale** (limite extérieure du cortex) de chaque hémisphère, avec l'épaisseur corticale, la courbure
et la profondeur des sillons.

**Entrée.** La segmentation de l'étape 3. **Commande :**

<!-- verifie -->
```bash
surfx run "$TRAVAIL/segmentation.nii.gz" -o "$TRAVAIL/surfaces"
```

**Ce qu'on obtient.** Pour chaque hémisphère (`hemi-L`, `hemi-R`) : `surfaces_hemi-L_white.surf.gii`,
`surfaces_hemi-L_pial.surf.gii`, des champs par sommet (`.shape.gii` : épaisseur, courbure, profondeur, masque du
cortex) et un rapport de contrôle. Temps : environ 1 min 30.

**Options utiles.** `--hemi L` pour un seul hémisphère ; `--labels multibounti43` pour une segmentation de
`medx multibounti`.

**Vérifier.** Dans guioxide, la surface blanche doit rester dans la substance blanche et la piale épouser le bord
extérieur du cortex, sans croisement entre les deux.

**Problème fréquent.** *Surface trouée ou collée entre deux gyrus* : le plus souvent un défaut de la segmentation
(cortex interrompu) ; regardez-la à cet endroit.

## 5. Maillage d'un hémisphère

**À quoi ça sert.** `gyroxide mesh` remplit l'hémisphère de tétraèdres, en gardant la surface piale telle quelle :
c'est l'état de départ de la simulation.

gyroxide lit une séance BIDS. On en fait une dans le dossier de travail, en recopiant les piles, puis on lance
`medx` et `surfx` en mode `--bids` (même calcul qu'aux étapes 1 à 4, rangé comme gyroxide l'attend) :

<!-- verifie -->
```bash
ETUDE="$TRAVAIL/etude"
mkdir -p "$ETUDE/sub-fant01/ses-01/anat"
cp ~/oxide/exemple/jeu/dataset_description.json ~/oxide/exemple/jeu/participants.tsv "$ETUDE/"
cp ~/oxide/exemple/jeu/sub-fant01/sub-fant01_sessions.tsv "$ETUDE/sub-fant01/"
cp "$PILES"/*_T2w.* "$ETUDE/sub-fant01/ses-01/anat/"
SEANCE=(--bids "$ETUDE" --participant fant01 --session 01)
medx fetalbet  "${SEANCE[@]}"
medx svr recon "${SEANCE[@]}"
medx bounti    "${SEANCE[@]}"
surfx run      "${SEANCE[@]}"
gyroxide mesh  "${SEANCE[@]}" --hemi L
```

**Ce qu'on obtient.** Les résultats de chaque outil dans `etude/derivatives/<outil>/sub-fant01/ses-01/anat/`, et le
maillage `etude/derivatives/gyroxide/sub-fant01/ses-01/anat/sub-fant01_ses-01_hemi-L_desc-tetgen_tet.vtu`. Temps :
environ 13 min pour tout le bloc, dont 9 min de reconstruction.

**Vérifier.** gyroxide affiche le nombre de nœuds et de tétraèdres ; le fichier `.vtu` s'ouvre aussi dans ParaView.

**Problème fréquent.** *TetGen introuvable* : voir [Installation](installation.md), ou `--tetgen /chemin/vers/tetgen`.

## 6. Simulation courte du plissement

**À quoi ça sert.** `gyroxide run` fait croître le cortex plus vite que la substance blanche : l'hémisphère se plisse.
Ici, une simulation courte (200 pas, environ 2 min 30 sur le processeur d'une station de calcul) pour vérifier que
tout marche.

<!-- verifie -->
```bash
gyroxide run "${SEANCE[@]}" --hemi L --label court --steps 200 \
  --growth-field cortex --no-midplane --backend ndarray
```

**Ce qu'on obtient.** Un dossier `etude/derivatives/gyroxide/sub-fant01/ses-01/anat/run-court/` : paramètres
(`config.toml`), état (`status.json`), suite des surfaces simulées (`sequence.tsv` et une surface GIfTI par sortie).

**Options utiles.**
- `--steps N` : durée de la simulation (sans elle, jusqu'à la fin prévue par le préréglage : beaucoup plus long).
- `--surface-every N` : une surface tous les N pas, pour voir le plissement se former.
- `--backend ndarray` : calcul sur le processeur en double précision. C'est le réglage conseillé pour un hémisphère
  réel aujourd'hui : en simple précision sur GPU (le défaut, `auto`), la simulation peut diverger sur les tétraèdres
  très petits d'un maillage de séance.

**Vérifier.** Dans guioxide, l'espace Simuler montre la suite des surfaces.

**Mesures.** `gyroxide eval` compare un run à l'atlas dHCP de la même semaine (courbure, profondeur des plis, indice
de gyrification) ; il demande Python et les surfaces de l'atlas : voir `gyroxide eval --help`.

## 7. Tout voir dans guioxide

La séance BIDS des étapes 5 et 6 s'ouvre directement :

```bash
guioxide "$TRAVAIL/etude"
```

Pour les fichiers des étapes 1 à 4, ouvrez guioxide, choisissez la séance, puis glissez les fichiers dans la fenêtre
(ou bouton « Ajouts ») : guioxide devine leur rôle (masque, volume, segmentation, surface) et les affiche à leur
étape.

## Le même pipeline en une commande par outil

Avec un jeu BIDS, chaque outil trouve ses entrées tout seul (`--bids`, `--participant`, `--session`) et range ses
sorties dans `derivatives/` : c'est le bloc de l'étape 5. guioxide peut aussi lancer toute la chaîne lui-même :
bouton « Lancer la suite » de la barre d'étapes.
