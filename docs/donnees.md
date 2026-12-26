# Contrat de données

Ce document fixe **ce que chaque outil écrit et ce que guioxide lit** : chemins, noms,
formats, repères. C'est le seul couplage entre les quatre dépôts. Une modification ici se
fait par PR, relue côté outil et côté guioxide.

**Version du contrat : 1.2** (19 décembre 2026 ; 1.1 du 15 décembre, 1.0 du 10 novembre 2026). Elle monte (1.1, 2.0…) quand un fichier « existant » change de nom,
de colonne ou de sens ; le test `crates/guioxide-bids/tests/contrat.rs` la vérifie contre ce texte et lit chaque fichier
« existant » sur le jeu de test fantôme (`scripts/jeu-test/`).

Statut de chaque ligne : **existant** (déjà écrit ainsi par l'outil), **à adapter** (l'outil
écrit autre chose aujourd'hui), **proposé** (n'existe pas encore).

## Règles communes

- **Jeu de données** : BIDS. Les données brutes sous `sub-*/ses-*/anat/` (et `dwi/` plus tard).
- **Racine de l'étude** : la racine BIDS elle-même, ou son parent quand la racine BIDS s'appelle
  `sourcedata/` (convention des buckets Garage : `sourcedata/` et `derivatives/` côte à côte).
- **Dérivées** : `<sortie>/derivatives/<pipeline>/sub-*/ses-*/<modalité>/`, où `<sortie>` est
  la racine de l'étude (mode « étude ») ou un dossier de sortie à part (mode « à part »).
  `<pipeline>` = `<binaire>-<méthode>` : `medx-fetalbet`, `medx-svr`, `medx-bounti`,
  `surfx-surfaces`, `gyroxide`.
- **Chaque dossier `<pipeline>/` contient un `dataset_description.json`** avec
  `DatasetType: "derivative"` et `GeneratedBy` (nom, version, et si possible commit et ligne
  de commande). guioxide en lit la version pour l'afficher dans la barre de provenance.
  *Statut : **existant** pour `medx-fetalbet`, `medx-svr`, `medx-bounti`, `surfx-surfaces` et `gyroxide` (vérifié le
  10 novembre 2026 sur le jeu fantôme : `DatasetType: derivative`, `GeneratedBy` avec `Name`, `Version`, `Commit`, `CodeURL`,
  `CommandLine`).*
- **Noms de fichiers** : on garde les entités de la source (`sub`, `ses`, `acq`, `run`) et on
  ajoute `desc-<…>` pour décrire la dérivée.
- **Images** : NIfTI (`.nii.gz`). Affine : `sform`, sinon `qform` (voir architecture).
- **Surfaces** : GIfTI (`.surf.gii`, `.shape.gii`). **Maillages volumiques** : VTK `.vtu` (`UnstructuredGrid` de
  tétraèdres linéaires, une `Piece`, `DataArray` en `ascii` ou `binary` base64, compressé zlib ou non ; pas `appended`).
- **Champs de vecteurs** (déplacements) : NIfTI `[x, y, z, 1, 3]`, intent `NIFTI_INTENT_VECTOR` (1007), composantes en
  mm dans le repère **RAS** (un outil ITK, qui travaille en LPS, change le signe de x et de y avant d'écrire).
- **Repère des maillages** : monde RAS, mm, celui de l'image source. Faces orientées normales
  sortantes. Jamais de coordonnées normalisées dans un fichier de sortie.
- **Tableaux** : TSV avec ligne d'en-tête, séparateur tabulation, décimal `.`, `n/a` pour une
  valeur absente. Chaque fichier TSV a idéalement un `.json` voisin décrivant ses colonnes.
- **Indices de pile** : une pile est désignée par son **nom de fichier source** (sans
  extension), pas par sa position dans une liste d'arguments.

## 0 · Jeu BIDS (lu par guioxide-bids)

| Fichier | Usage | Statut |
|---|---|---|
| `dataset_description.json` | reconnaissance de la racine, nom du jeu, version BIDS | BIDS |
| `participants.tsv` | liste des sujets | BIDS |
| `sub-*/sub-*_sessions.tsv` (colonne `session_id`), ou `participants.tsv` pour un jeu sans sessions : colonne de l'âge **nommée par le profil** (`ga_weeks` pour le fœtal) | affichage de l'âge, unité du profil (SA pour le fœtal) ; voir [profils.md](profils.md) | **existant** (`fetal-crl2025`) ; `ga_weeks` : même nom que dans `sequence.tsv` de gyroxide |
| `sub-*/ses-*/anat/*_T2w.nii.gz` | piles acquises (une par fichier, `acq-`/`run-` pour les distinguer) | BIDS |
| `derivatives/*/dataset_description.json` | dérivées présentes, versions | **existant** (medoxide `8e7d679`, surfoxide `78f0f23`, gyroxide `7ec21a2`) |

Si l'utilisateur dépose un dossier `sub-*`, `ses-*` ou plus bas, guioxide remonte jusqu'au premier
parent contenant un `dataset_description.json` de jeu brut (ceux des dérivées, `DatasetType:
derivative`, sont ignorés). S'il dépose la racine d'un bucket, la racine BIDS est `sourcedata/`.

## 1 · Examen — medoxide

| Fichier | Contenu | Statut |
|---|---|---|
| `medx-fetalbet/sub-X/ses-Y/anat/<entités de la pile, sans son suffixe>_desc-brain_mask.nii.gz` | masque cérébral d'une pile, même grille que la pile | **existant** (ex. `sub-X_ses-Y_acq-ax_run-1_T2w` → `sub-X_ses-Y_acq-ax_run-1_desc-brain_mask.nii.gz`) |
| `medx-svr/sub-X/ses-Y/anat/sub-X_ses-Y_desc-svr_slicequality.tsv` | qualité par coupe (voir ci-dessous) ; motifs d'exclusion dont `hors_masque` | **existant** (medoxide `f2fbcb6`, `medx … --bids` ; lu par `medoxide_core::sorties`) |
| `medx-svr/…/sub-X_ses-Y_desc-acq_slicequality.tsv` et son `.json` voisin (`…_desc-acq_slicequality.json`) | QC des acquisitions avant reconstruction (voir ci-dessous) | **existant** (`medx svr qc --bids`), déclaré dans `medx --describe` (E58) |

Colonnes de `slicequality.tsv` (reprend `write_quality` de `medoxide-svr`, en ajoutant le nom
de pile et le motif d'exclusion) :

| Colonne | Type | Sens |
|---|---|---|
| `stack` | texte | nom du fichier source de la pile, sans extension |
| `slice` | entier | indice de coupe dans la pile (0 = première) |
| `registered` | 0/1 | coupe recalée |
| `score_before`, `score_after` | réel ∈ [−1, 1] | concordance (s2s) ou corrélation à la référence (s2v) |
| `n_registrations` | entier | nombre de recalages |
| `correction_rms_mm` | réel | amplitude de la correction de mouvement |
| `excluded` | 0/1 | coupe exclue de la reconstruction |
| `reason` | texte | motif d'exclusion (`outlier`, `hors_masque`, …) ou `n/a` |

> Ce fichier est un QC **après** recalage. Le QC des acquisitions **avant** reconstruction est
> `medx-svr/sub-X/ses-Y/anat/sub-X_ses-Y_desc-acq_slicequality.tsv` (`medx svr qc --bids …`, medoxide
> `aa81ee9` ou plus récent), **existant**. Mêmes colonnes, avec `registered` = 0, `score_before` = concordance aux poses
> d'en-tête (`score_after` et `correction_rms_mm` à `n/a`), et trois colonnes de plus (`mask_pixels`, `mean_signal`,
> `n_partners`) que guioxide ne lit pas. `excluded` = 1 pour une coupe **signalée** ; `reason` vaut `hors_masque`,
> `masque_insuffisant`, `sans_partenaire` (le SVR ne recale pas ces trois-là) ou `signal_faible` (creux de signal). Le fichier
> `.json` voisin décrit les colonnes et les seuils.
>
> **Affichage (onglet Examen).** Un seul des deux fichiers existe : c'est lui. Les deux existent : une bascule
> « Avant reconstruction » / « Après reconstruction » (par défaut après). L'histogramme trace `score_before` (concordance
> d'en-tête) pour le contrôle, `score_after` pour la qualité après recalage ; les vignettes sont encadrées dans une couleur par
> motif et la synthèse donne le décompte par motif.

## 2 · Reconstruction — medoxide

| Fichier | Contenu | Statut |
|---|---|---|
| `medx-svr/sub-X/ses-Y/anat/sub-X_ses-Y_desc-svr_T2w.nii.gz` | volume reconstruit (sform et qform écrits) | **existant** (medoxide `f2fbcb6`) |
| `medx-svr/…/sub-X_ses-Y_desc-svr_T2w.json` | paramètres (résolution, mode de mouvement, réglages, piles utilisées, ligne de commande, convention du mouvement) | **existant** (medoxide `f2fbcb6`) |
| `medx-svr/…/sub-X_ses-Y_desc-svr_motion.tsv` | une ligne par coupe : `stack`, `slice`, puis la matrice 4×4 | **existant** (medoxide `f2fbcb6`, `medx … --bids` ; lu par `medoxide_core::sorties`) |
| `medx-svr/…/sub-X_ses-Y_desc-svr_slicequality.tsv` | voir étape 1 | **existant** |
| `medx-bounti/sub-X/ses-Y/anat/sub-X_ses-Y_desc-bounti_dseg.nii.gz` | segmentation, même grille que le volume reconstruit | **existant** (medoxide `f2fbcb6`) |
| `medx-bounti/…/sub-X_ses-Y_desc-bounti_mask.nii.gz` | masque du cerveau (`uint8`, 0 ou 1), même grille que la segmentation | **existant** (`medx bounti --bids`), absent du contrat avant E58 |
| `medx-bounti/…/sub-X_ses-Y_desc-bounti_dseg.tsv` | table des étiquettes : `index`, `name`, `abbreviation`, `color` (19 étiquettes, couleurs de l'atlas KCL) | **existant** (medoxide `f2fbcb6`, `medx … --bids` ; lu par `medoxide_core::sorties`) |

**Mouvement** (medoxide#3, fait) :

- ligne d'en-tête : `stack slice m00 m10 m20 m30 m01 … m33` (ordre colonne) ;
- `stack` = nom de fichier de la pile, sans extension ;
- sens de la matrice documenté dans le `.json` voisin : mouvement rigide `M` de la coupe, absolu par
  rapport à la géométrie d'en-tête et composé dans le repère monde : coupe → monde = `M · A · T(0, 0, k)`.

`medoxide_core::sorties::mouvement_par_coupe` en déduit, par coupe, le déplacement du centre de la coupe `‖M·c − c‖` (mm, `c` = centre
de la coupe `k` dans la géométrie d'en-tête) et l'angle de rotation de `M` (°), pour la courbe de
mouvement de l'onglet 2.

## 3 · Surfaces — surfoxide

Convention de nommage des surfaces : celle des dérivées BIDS de surface (style fMRIPrep).

| Fichier | Contenu | Statut |
|---|---|---|
| `surfx-surfaces/sub-X/ses-Y/anat/sub-X_ses-Y_hemi-{L,R}_white.surf.gii` | surface blanche (SB/SG) | **existant** (surfoxide `dc02bf7`, `surfx run --bids`) |
| `…_hemi-{L,R}_pial.surf.gii` | surface piale (SG/LCS) | **existant** (surfoxide `dc02bf7`, `surfx run --bids`) |
| `…_hemi-{L,R}_midthickness.surf.gii` | surface médiane | proposé, optionnel |
| `…_hemi-{L,R}_{curv,sulc,thickness}.shape.gii` | cartes par sommet ; `sulc` = profondeur DPF* (méthode dans les métadonnées GIfTI) ; signe de `curv` et `sulc` : **crêtes gyrales positives, fonds de sillons négatifs** (convention de l'atlas dHCP, opposée à FreeSurfer), écrit dans la métadonnée GIfTI `SignConvention` (décidé le 22 oct. 2026) | **existant** (surfoxide `dc02bf7`, `surfx run --bids` ; signe documenté `790e75b`) |
| `…_hemi-{L,R}_cortex.shape.gii` | masque du cortex par sommet de la blanche (1 cortex, 0 face médiale : ventricules, noyaux gris) ; lu par `gyroxide mesh` | **existant** (`surfx run --bids`), absent du contrat avant E58 |
| `…_hemi-{L,R}_report.json` | rapport de contrat de l'hémisphère (détail) | **existant**, facultatif (non requis par `--describe`) |
| `…_desc-surfqc.tsv` | **le** contrôle des maillages, une ligne par surface : `surface`, `n_vertices`, `n_faces`, `euler`, `self_intersections`, `area_mm2`, `gi`, `mean_dist_to_seg_mm` ; `report.json` reste un détail facultatif (décidé le 20 oct. 2026) | **existant** (surfoxide `dc02bf7`, `surfx run --bids`), lu par `surfoxide_io::surfqc` |
| `…_hemi-{L,R}_sphere.surf.gii` | sphère conforme relaxée de la blanche (mêmes sommets), `surfx run --sphere` | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_sphere.reg.surf.gii` | sphère recalée par newMSM sur l'atlas fœtal dHCP de la semaine `round(GA)` (21 à 36), `surfx run --register --ga <SA>` | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_desc-atlas.shape.gii` | champs de l'atlas (`sulc`, `curv`) rééchantillonnés sur les sommets du sujet | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_space-dhcpweek{week}.shape.gii` | champs du sujet rééchantillonnés sur les sommets de l'atlas de la semaine `{week}` | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_register.json` | rapport du recalage : semaine, fils de newMSM (`newmsm_threads`, 1 par défaut : seul réglage reproductible au bit, et sur une même machine), retournements, corrélations | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_pits.shape.gii` | puits sulcaux (Auzias et al. 2015) de la blanche : champ `pits` (1 au puits), champ `basins` (numéro du bassin, du plus profond au moins profond ; `-1` sur la paroi médiale, exclue) ; réglages fœtaux (aire minimale 0,4 % de la surface), `surfx run --pits` ; affiché par l'onglet Surfaces (coloration « puits sulcaux et bassins ») | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_pits.json` | puits : position, profondeur (DPF* de `slam`), aire du bassin, réglages | **existant** (surfoxide `a6d0347`), facultatif |
| `…_hemi-{L,R}_desc-multibounti43_regions.shape.gii` | régions corticales de la blanche : champ `regions`, label du lobe de multi-BOUNTI-43 (1 à 12 : frontal, pariétal, occipital, insula, temporal, cingulaire ; impair à droite, pair à gauche ; `0` sur la paroi médiale, exclue) projeté le long de la normale ; `surfx run --regions` ; affiché par l'onglet Surfaces (coloration « lobes ») | **existant** (surfoxide `ada6f13`), facultatif |
| `…_hemi-{L,R}_desc-multibounti43_regions.json` | régions : sommets étiquetés directement ou par voisinage, aire (mm²) et part de chaque lobe | **existant** (surfoxide `ada6f13`), facultatif |

`hemi-` peut être omis si la surface couvre les deux hémisphères. GIfTI : intent
`NIFTI_INTENT_POINTSET` en `float32` pour les sommets, `NIFTI_INTENT_TRIANGLE` en `int32` pour
les faces, encodage `GZipBase64Binary`. La métadonnée `AnatomicalStructurePrimary`
(`CortexLeft` / `CortexRight`) est renseignée.

Le maillage tétraédrique (état initial de gyroxide) n'est **pas** produit par surfoxide : voir la section 4
(décidé le 22 oct. 2026).

## 4 · Simulation — gyroxide

Une simulation = un *run*, identifié par un label court.

```
gyroxide/sub-X/ses-Y/anat/run-<label>/
  config.toml                         paramètres complets (préréglage + surcharges)
  status.json                         état du calcul (voir ci-dessous)
  sequence.tsv                        une ligne par sortie : step, time, file, gi, energy, n_contacts
  sub-X_ses-Y_hemi-L_desc-sim_step-0000000_pial.surf.gii
  sub-X_ses-Y_hemi-L_desc-sim_step-0000000_white.surf.gii
  sub-X_ses-Y_hemi-L_desc-sim_step-0005000_pial.surf.gii
  sub-X_ses-Y_hemi-L_desc-sim_step-0005000_white.surf.gii
  …
```

| Élément | Contenu | Statut |
|---|---|---|
| surfaces de la séquence | GIfTI, **repère monde RAS mm** (transformée inverse de la normalisation appliquée) | **existant** (gyroxide `298a7ce`) |
| blanches simulées | `…_desc-sim_step-<pas>_white.surf.gii`, une par piale de la séquence, même pas (aucune colonne de `sequence.tsv` : le nom se déduit de celui de la piale, `_pial` → `_white`) ; interface entre la couche corticale du modèle et son noyau : ligne de niveau d = H de la distance d à la surface initiale (H, épaisseur de la couche qui croît ; là où bascule l'indicateur cortical g_m), qui suit la déformation ; GIfTI, repère monde RAS mm, faces vers l'extérieur, `AnatomicalStructureSecondary` = `GrayWhite`, plus grande composante connexe ; facultative (absente si H n'est pas défini) ; hors BIDS : `white_<pas>.surf.gii`, `white_final.surf.gii` | **proposé** (gyroxide#37, E144, pas encore fusionnée ; sortie `white_surfaces` de `gyroxide run --describe`) : passera à **existant** à la fusion |
| `sequence.tsv` | index de la séquence ; `time` dans l'unité du modèle ; `ga_weeks` interpolé depuis le paramètre explicite `schedule.ga_weeks` du préréglage (même longueur que `schedule.t`), `n/a` sinon ; `gi` = aire de la surface / aire de son enveloppe convexe ; `energy` = énergie élastique `Ue` (décidé le 20 oct. 2026) | **existant** (gyroxide `298a7ce`, `gyroxide run --bids` ; lu par `gyroxide-io`) |
| `status.json` | `{"state": "running" \| "done" \| "failed", "step": n, "total_steps": N, "started": "<ISO 8601>", "updated": "<ISO 8601>", "message": "…"}` | **existant** (gyroxide `298a7ce`, `gyroxide run --bids` ; lu par `gyroxide-io`) |
| `config.toml` | paramètres (le format TOML de `gyroxide-model` existe déjà) | **existant** (gyroxide `298a7ce`, écrit dans le run) |
| état initial | maillage tétraédrique de la session, `derivatives/gyroxide/sub-X/ses-Y/anat/sub-X_ses-Y_hemi-{L,R}_desc-<…>_tet.vtu` (VTK `UnstructuredGrid`, mm, repère de l'image, appartenance substance grise / blanche par nœud), **produit par gyroxide** à partir de la blanche, de la piale et du masque du cortex de `surfx` ; TetGen en outil externe à court terme, puis isosurface stuffing en Rust dans `gyroxide-mesh` ; chemin relatif dans `config.toml` (décidé le 22 oct. 2026) | **existant** avec TetGen externe (gyroxide `298a7ce`, `gyroxide mesh`) ; isosurface stuffing à venir (gyroxide#5) |

Les traces NPY de validation (`--trace-every`) restent hors contrat : outil de développement,
non lu par guioxide.

## 4 bis · Benchmark, atlas et ajustement — gyroxide

Ajouté en 1.1 (E150, 15 décembre 2026). Rien de ce qui existait en 1.0 ne change. Ce qui suit n'est pas encore lu par
guioxide. La vue Benchmark (E154) lira la partie « existant », et la vue Ajustement (E152) lira la partie « proposé ».

### Atlas et jeux du benchmark (`gyroxide bench`, étape `bids`)

Chaque jeu du benchmark (manifeste `benchmarks/<jeu>.toml` de gyroxide, spécification `docs/benchmark.md`) devient un jeu
BIDS : `<travail>/<jeu>/bids/`.

| Élément | Contenu | Statut |
|---|---|---|
| `sub-<jeu>/ses-<âge>/anat/sub-<jeu>_ses-<âge>_T2w.nii.gz` | un atlas spatio-temporel = **un participant**, une session par âge ; participants `crl`, `macaqueonprc`, `macaquerhesus`, … | **existant** (gyroxide `4ea4a1a`, `tools/bench.py`) ; furet (`furetohsu`) avec la PR gyroxide #32 |
| `derivatives/medx-bounti/…/sub-<jeu>_ses-<âge>_desc-bounti_dseg.nii.gz` | labels de l'atlas convertis vers BOUNTI-19 (table du manifeste) ; hémisphères séparés par le plan médian quand l'atlas ne les distingue pas | **existant** (même commit) |
| `<âge>` | âge dans **l'unité du jeu** : `SG` (semaines de gestation), `JG` (jours de gestation), `JPN` (jours postnatals) ; unité dans le manifeste (`temps.unite`) | **existant** |
| `participants.tsv` (colonne `species`), `sub-<jeu>/sub-<jeu>_sessions.tsv` (colonnes `session_id`, `age`, `age_unit`) | permet à guioxide d'afficher l'âge et l'espèce sans lire le manifeste | **à adapter** (absents aujourd'hui) |
| `dataset_description.json` du jeu | nom du jeu, source de l'atlas, licence | **à adapter** |

Profil guioxide : un profil `atlas` (colonne d'âge `age`, unité lue dans `age_unit`), à créer avec E154.

### Résultats du benchmark

```
<travail>/<jeu>/
  provenance.json        SHA-256 de chaque fichier source et du manifeste, source Garage, commits gyroxide et surfoxide
  mesures/*.json         un scorecard par âge (et bras), écrit par `gyroxide eval`
  rapport.tsv            une ligne par jeu × âge × bras
```

| Élément | Contenu | Statut |
|---|---|---|
| `provenance.json` | voir ci-dessus | **existant** (gyroxide `4ea4a1a`, étape `fetch`) |
| `mesures/*.json` (scorecard) | `{"label", "week" ou "age", "metrics": {…}, "inputs": {…}}` ; 37 grandeurs par âge ; `inputs` dépend de la machine et n'entre pas dans les comparaisons | **existant** (`gyroxide eval`, `tools/scorecard.py`) |
| `rapport.tsv` | colonnes `jeu`, `unite`, `age`, `t` (temps normalisé du manifeste), `label` (bras : `measured`, `estimated`, `persistence`…), puis `dev_rigid_mm.s50.rms`, `dev_rigid_mm.vertex.rms`, `curvature_corr`, `fold_depth_mm.ratio`, `area_mm2.ratio`, `gi.ratio`, `folding_index.ratio`, `thickness_mm.ratio`, `diagnostics.n_inverted` | **existant** ; **à adapter** : valeur absente écrite vide au lieu de `n/a`, pas de `rapport.json` voisin (description, unité et sens de chaque colonne : `bas`, `un` ou `haut` comme dans `tools/scorecard_table.py`) |
| `simulation.tsv`, `simulation.toml` | comparaison à l'atlas âge par âge (PR gyroxide #32), réglage du temps par espèce | **proposé** : forme encore mobile, à figer après le gel des résultats (16 janvier 2027) |

### Ajustement (problème inverse) — proposé, figé après le 16 janvier 2027

Aujourd'hui, l'ajustement écrit des fichiers libres : `eval.json` (`loss`, `reg`, `residual`, `cg_iterations`,
`cg_residual`) et `deviation_mm.json` (`adjoint_week`), `log.tsv` (`eval`, `J`, `R`, `L<semaine>`…, `secondes`),
`params_*.npz`, `depart.npz` (`tools/trajectory_fit.py`), et `fit.json` (`tools/fit_weekly.py`). Le contrat proposé les
range comme un run :

```
gyroxide/sub-X/ses-Y/anat/fit-<label>/
  fit.toml                 ligne de commande, poids de chaque terme, semaines, budget d'évaluations
  status.json              même schéma qu'un run ; step = évaluation, total_steps = budget
  evals.tsv                une ligne par évaluation
  evals.json               description de chaque colonne d'evals.tsv
  deviation.tsv            écart final : colonnes k, mode (absolute, rigid, shape), rms, p50, p95, max (mm)
  sub-X_ses-Y_hemi-L_desc-fit_pial.surf.gii              surface à l'équilibre de la meilleure évaluation (RAS mm)
  sub-X_ses-Y_hemi-L_desc-fit_deviation.shape.gii        écart signé par sommet à la surface observée (mm)
  sub-X_ses-Y_hemi-L_desc-fit_growth.shape.gii           croissance ajustée par sommet
```

`evals.tsv` : colonnes **obligatoires** `eval` (entier), `J` (perte totale), `state` (`ok`, `rate` pour un équilibre non
atteint, `nan`), `seconds` ; toutes les autres sont libres (un terme `L_<nom>`, la régularisation `R`, `grad_norm`,
`residual`…), et guioxide trace chaque colonne numérique décrite dans `evals.json`
(`{"<colonne>": {"Description", "Units", "Groupe": "terme" | "regularisation" | "diagnostic"}}`). Ainsi, la loss peut
changer de termes sans toucher au contrat. Écriture côté gyroxide : E151, après la soumission de l'article.

## 4 ter · Volumes, déformations et directions — tableaux de visualisation

Ajouté en 1.2 (E162, 19 décembre 2026). Rien de ce qui existait en 1.1 ne change. guioxide sait lire ces formats
(`guioxide_data::lire_vtu`, `lire_champ_vectoriel` ; l'exemple `lire_volumique` imprime ce qu'il en lit, pour vérifier
côté outil) ; les tableaux de contrôle qualité (E163) et de neurosciences (E164) les afficheront. Ce qui demande un
calcul scientifique (courbures, déformations, contraintes) est **écrit par l'outil producteur** ; guioxide n'en calcule
que des contrôles légers (volumes signés et retournements, qualité des éléments, normes).

| Fichier | Contenu | Statut |
|---|---|---|
| `gyroxide/…/anat/sub-X_ses-Y_hemi-{L,R}_desc-<…>_tet.vtu` | état initial (section 4) : nœuds en mm RAS, champs par nœud `gray_matter`, `cortex` | **existant** (gyroxide `298a7ce`), **lu** par guioxide depuis 1.2 |
| `gyroxide/…/anat/run-<label>/sub-X_ses-Y_hemi-{L,R}_desc-sim_step-<n>_tet.vtu` | état tétraédrique d'un pas de la séquence (mêmes pas que les surfaces) : nœuds en mm RAS ; par nœud `displacement` (3 composantes, mm, depuis l'état initial) ; par tétraèdre `stress` (9 composantes, tenseur de Cauchy rangé par lignes, unité du modèle donnée dans `config.toml`), `growth` (expansion volumique imposée, det **G**), `jacobian` (det **F** élastique ; ≤ 0 : élément retourné) ; `sequence.tsv` gagne une colonne `tet` (nom du fichier, `n/a` sans état volumique) | proposé, écrit avec E151 (après le 16 janvier 2027) |
| `surfx-surfaces/…/anat/sub-X_ses-Y_hemi-{L,R}_{k1,k2}.shape.gii` | courbures principales par sommet de la surface (1/mm), `k1 ≥ k2`, même convention de signe que `curv` | proposé (surfoxide) |
| `surfx-surfaces/…/anat/sub-X_ses-Y_hemi-{L,R}_desc-{k1,k2}_curvdir.shape.gii` | directions principales par sommet : tableau `N × 3`, intent `NIFTI_INTENT_VECTOR`, vecteurs unitaires tangents, RAS ; non orientées (le signe ne porte pas de sens) : orientation des plis | proposé (surfoxide) |
| `<outil>/sub-X/ses-Y/anat/sub-X_ses-Y_from-<ses>_to-<ses>_mode-image_desc-disp_xfm.nii.gz` | déformation longitudinale entre deux séances d'un sujet (`from-ses09_to-ses10`) : déplacement `u` sur la grille de la séance d'arrivée, `x_départ = x + u(x)` (convention ITK des champs « tirés »), mm, RAS, `[x, y, z, 1, 3]` | proposé (surfoxide I4 ou medoxide) |
| `…_from-<ses>_to-<ses>_desc-logjac.nii.gz` | log du déterminant du jacobien de la même transformation (expansion locale ; > 0 : croissance), même grille ; NaN ou absent hors du cerveau | proposé, facultatif |

Les noms `from-`/`to-`/`mode-image` et le suffixe `xfm` suivent la convention BIDS des transformations ; les valeurs
d'entités ne portent pas de tiret (`ses09`, pas `ses-09`).

## Déduction de l'état d'avancement (guioxide-bids)

| Étape | Terminée si | En cours si |
|---|---|---|
| 1 · Examen | toutes les piles `T2w` de la session ont un masque `medx-fetalbet` | une partie seulement |
| 2 · Reconstruction | `desc-svr_T2w.nii.gz` **et** `desc-bounti_dseg.nii.gz` présents | l'un des deux |
| 3 · Surfaces | `white` et `pial` présents pour les hémisphères attendus | une partie |
| 4 · Simulation | au moins un run avec `status.json` `done` | un run `running` |

Un fichier présent mais illisible marque l'étape en erreur, avec le message de lecture.

## Validation par l'opérateur — guioxide

guioxide n'écrit que ses propres annotations, jamais dans les dérivées des outils.

```
<sortie>/derivatives/guioxide/
  dataset_description.json            GeneratedBy : guioxide et sa version
  qc.tsv                              journal des avis (Examiner, Cohorte)
  comparaisons.tsv                    notes de l'espace Comparer
  sub-X/ses-Y/sub-X_ses-Y_desc-qc.json
  sub-X/ses-Y/sub-X_ses-Y_desc-ajouts.json
  sub-X/ses-Y/essais/<AAAA-MM-JJ_HHMMSS>-<calcul>/   un essai de calcul (voir plus bas)
```

`desc-qc.json` : une entrée par étape (`examen`, `reconstruction`, `surfaces`, `simulation`), chacune
`{"etat": "valide" | "a_revoir" | "rejete", "note": "…", "operateur": "…", "date": "<ISO 8601>",
"outil": "<nom version>"}`, `outil` étant lu dans le `GeneratedBy` de la dérivée validée. Une étape
absente n'est pas encore évaluée. (Décidé le 20 oct. 2026.) Depuis l'espace Cohorte, une entrée peut porter
`"motifs": ["mouvement", "champ coupé"]`, pris dans la liste du profil ; un fichier sans motifs reste valable.

Chaque avis enregistré (Examiner ou Cohorte) ajoute aussi une ligne au journal `derivatives/guioxide/qc.tsv` :

```
date	seance	etape	etat	motifs	note	operateur	outil	graine
2026-12-06T11:50:37Z	sub-01_ses-01	reconstruction	rejete	mouvement,champ coupé		FR	medx 0.1.0	
```

`motifs` séparés par des virgules ; `graine` : celle de l'ordre de revue tiré au hasard dans Cohorte, sinon vide.
Le `desc-qc.json` garde le dernier avis ; le journal garde tous les avis, dans l'ordre.
Un `desc-qc.json` ou un `desc-ajouts.json` illisible n'est jamais remplacé : l'enregistrement échoue avec un message.

### Fiche par séance

« exporter en PDF » et « en TSV » de l'onglet Fiche écrivent dans `derivatives/guioxide/sub-X/ses-Y/anat/` :

| Fichier | Contenu |
|---|---|
| `sub-X_ses-Y_desc-fiche_report.pdf` | la fiche sur une page A4 |
| `sub-X_ses-Y_desc-fiche_volumes.tsv` | une ligne par structure : `structure`, `abbreviations` (étiquettes additionnées), `ga_weeks`, `volume_cm3`, `z`, `centile`, `reference` (source des courbes) ; `n/a` pour ce qui n'est pas mesuré |

**Courbes de croissance.** Fichier TSV lu dans `$GUIOXIDE_COURBES`, sinon `courbes-bounti.tsv` dans le dossier de
données de guioxide (`~/.local/share/guioxide/` sous Linux, `~/Library/Application Support/guioxide/` sous macOS). Une
ligne par structure, les six premières ont un graphique :

| Colonne | Sens |
|---|---|
| `structure` | nom affiché |
| `abreviations` | étiquettes additionnées (colonne `abbreviation` de `dseg.tsv`), séparées par des virgules |
| `a`, `b`, `c` | volume moyen en cm³ : `a·âge² + b·âge + c`, âge en SA |
| `sd_a`, `sd_b`, `sd_c` | écart-type, même forme |
| `age_min`, `age_max` | âges couverts ; aucun centile en dehors |
| `source` | référence, écrite sur la fiche |

`scripts/courbes/bounti.py` écrit celles de BOUNTI à 19 étiquettes (la segmentation de `medx bounti`) : 390 fœtus
témoins de 21 à 38 SA, [Uus et al. 2023](https://doi.org/10.1101/2023.04.18.537347), prépublication. Les coefficients
viennent d'un script de l'équipe SVRTK sous GPL v3 ; ils sont téléchargés sur la machine de l'utilisateur et ne sont pas
dans ce dépôt (MIT). Le centile suppose des volumes de loi normale à chaque âge.

### Fichiers ajoutés à la main

`desc-ajouts.json` liste les fichiers que l'opérateur a ajoutés à la séance pour tester un algorithme
(une sortie d'essai, un masque fait à la main…). Rien n'est copié : la liste garde le chemin absolu.

```json
{
  "fichiers": [
    {"chemin": "/…/essai-s2v/sub-01_ses-01_desc-svr_T2w.nii.gz", "role": "volume",
     "etiquette": "essai-s2v", "date": "2026-12-05T14:02:11Z"},
    {"chemin": "/…/masque-main.nii.gz", "role": "masque", "etiquette": "main",
     "pile": "sub-01_ses-01_run-1_T2w.nii.gz", "date": "…"}
  ],
  "choix": {"volume": 0}
}
```

- `role` : `pile`, `masque`, `volume`, `mouvement`, `qualite`, `qualite_acquisition`, `segmentation`,
  `etiquettes`, `surface:<nom>:<hemi>`, `champ:<nom>:<hemi>`, `controle_surfaces`, `run`, `a_choisir`.
  Deviné au dépôt (d'abord par le nom du contrat, sinon par la géométrie : une image très anisotrope ou
  de moins de 40 coupes est une pile), modifiable ensuite.
- `etiquette` : nom de l'essai, par défaut le dossier parent (sans `anat`, `ses-*`, `sub-*`).
- `pile` : pour un masque, la pile qu'il couvre (rattachée par le nom, sinon par la même grille).
- `choix` : quand plusieurs fichiers ont le même rôle, l'indice de celui qu'affichent les vues.
- Un fichier ajouté passe avant celui du contrat dans les vues et compte pour l'état d'avancement ;
  la couche porte la mention « ajouté ». Un dossier de run (avec `status.json` ou `sequence.tsv`) est
  ajouté comme un seul run. Le fichier est supprimé quand la liste devient vide.

Un *jeu libre* (fichiers ouverts sans jeu BIDS) garde la même liste dans les préférences de guioxide,
pas sur le disque : rien n'y est écrit, et la validation y est indisponible.

### Essais d'un calcul

Un essai exécute un calcul de la chaîne avec d'autres réglages ou d'autres entrées, sans jamais écrire
dans les dérivées de l'étude. Il est rangé avec la séance :

```
derivatives/guioxide/sub-X/ses-Y/essais/2026-12-05_140211-svr/
  derivatives/<pipeline>/sub-X/ses-Y/anat/…   sorties de l'outil, lancé avec --output-dir <dossier de l'essai>
                                              entrées : liens vers les fichiers affichés, sous leur nom du contrat
  commande.txt    ligne de commande exacte
  version.txt     première ligne de « <outil> --version »
  journal.txt     sortie de l'outil
  etiquette.txt   nom lisible, modifiable
  statut.txt      en_cours | reussi | echec | annule
```

- Le nom du dossier donne la date (UTC) et le calcul ; `-ancien` marque le résultat de l'étude remplacé
  par une promotion.
- Entrées : medx, avec `--output-dir`, lit ses entrées (masques, volume) seulement dans ce dossier ;
  guioxide y lie donc les fichiers affichés au moment du lancement (de l'étude, d'un autre essai ou
  ajoutés à la main), sous leur nom du contrat. Une entrée du dossier où l'outil écrit (le maillage
  pour `gyroxide run`) est copiée, pour qu'aucune écriture ne traverse un lien jusqu'à l'étude.
- Échec ou annulation : les sorties (peut-être partielles) sont retirées, le journal et la commande restent.
- Affichage : un fichier de l'essai passe avant celui de l'étude (après les fichiers ajoutés) ; ce qui manque
  à l'essai vient de l'étude. Les fichiers qui décrivent un volume ou une segmentation (paramètres,
  mouvement, qualité par coupe, table des étiquettes) suivent son origine.
- Promotion : les fichiers ordinaires de `derivatives/` de l'essai (pas ses liens) sont copiés dans les
  dérivées de l'étude ; ceux qu'ils remplacent sont d'abord déplacés dans un nouvel essai `-ancien`.

### Comparaisons notées

L'espace Comparer ajoute une ligne par résultat noté à `derivatives/guioxide/comparaisons.tsv` (en-tête écrit
à la première note, jamais réécrit) :

```
date	seance	quoi	lettre	resultat	note	aveugle	graine	operateur	chemin
2026-12-06T11:39:57Z	sub-01_ses-01	volume	B	étude	3	oui	1796557184456410200	alice	/…/desc-svr_T2w.nii.gz
```

- `quoi` : `volume` (volumes reconstruits) ou `segmentation`.
- `resultat` : `étude`, `essai <date> · <étiquette>` ou `ajouté <étiquette>` ; `chemin` : le fichier noté.
- `note` : 1 mauvais, 2 passable, 3 bon, 4 très bon.
- En aveugle, `lettre` est la lettre montrée (A–D) et `graine` celle du tirage : l'ordre se refait à
  l'identique (SplitMix64 puis Fisher-Yates). Hors aveugle, `lettre` est vide.

## 5 · Description des outils — `--describe` (schéma `oxide-describe/1`)

**Statut : validé par François le 18 novembre 2026 (les dix points), implémenté dans les trois outils (E58, 19 novembre
2026 : branche `describe` de medoxide, surfoxide et gyroxide).** Les documents réels s'écartent des exemples ci-dessous
sur ces points, que le code fait foi :

- **Commandes décrites.** `medx` : `fetalbet`, `svr.qc`, `svr.recon`, `bounti` ; `surfx` : `run` ; `gyroxide` : `mesh` (mode
  BIDS `required`) et `run`. Étapes : `fetalbet` → `segmentation`, `svr.qc` → `acquisition`, `svr.recon` → `reconstruction`,
  `bounti` → `segmentation`, `run` (surfx) → `surfaces`, `mesh` et `run` (gyroxide) → `simulation`.
- **Préréglages.** Seul `gyroxide run` en livre un (`session-hemisphere`, défaut) ; `medx` et `surfx` n'en ont aucun
  (`presets: []`, `default_preset: null`) : leur contenu se décidera avec le besoin d'un profil, pas avant.
- **Listes complètes.** Les paramètres du document sont **tous** les arguments clap de la commande hors BIDS et mode libre
  (`medx svr recon` : toutes ses options, pas six) ; un test le vérifie. `min` n'est donné que pour les paramètres dont
  l'outil connaît une borne (`resolution_mm`, `alpha`, `min_stack_coverage`, `sigma`, `edge`, `min_thickness`, `steps`,
  `surface_every`).
- **`surfx run`** : `report` est une sortie facultative ; `cortex` (masque du cortex) est une sortie requise, lue par `gyroxide mesh`.
- **Sources des noms.** `medoxide_core::contrat`, `surfoxide_io::sorties` et `gyroxide_io::contrat` : le code d'écriture et
  `--describe` en tirent les mêmes suffixes. Hors de ces tables, aucun nom de fichier de sortie n'est écrit dans les outils.
- **JSON.** `medx` écrit le document avec `medoxide_core::json::Json` (pas de dépendance JSON dans medoxide).
- **Vérification.** Dans chaque outil, un test compare les motifs aux chemins du code d'écriture, un autre (jeu de test)
  vérifie que chaque sortie `required` est écrite : surfoxide (`crates/surfx/tests/describe_sorties.rs`, `#[ignore]`,
  lance `surfx run` sur le jeu fantôme, `OXIDE_JEU_TEST`), medoxide (test `#[ignore]` de `crates/medx/src/describe.rs` sur
  les dérivées du jeu fantôme, et que chaque fichier de ces dérivées est déclaré), gyroxide
  (`crates/gyroxide-cli/tests/describe_sorties.rs`, petit run sur une boule, dans `cargo test`).

guioxide ne code rien en dur d'une population : ce qu'une commande lit, écrit, accepte comme paramètres et demande
comme ressources, l'outil le dit lui-même. `medx --describe`, `surfx --describe` et `gyroxide --describe` impriment un
document JSON sur la sortie standard et sortent avec le code 0, sans rien lire ni écrire d'autre (ni poids, ni GPU,
ni jeu de données). Les profils de guioxide (P1, partie B) y relient les sorties aux étapes et à l'affichage.

### Règles

- **Version.** `schema` vaut `"oxide-describe/1"`. On ajoute des champs sans changer la version (un lecteur ignore ce qu'il
  ne connaît pas) ; on monte à `/2` quand un champ change de nom, de sens ou disparaît. `contract` donne la version
  du contrat de données (en-tête de ce document) que l'outil respecte.
- **Portée.** Seules les commandes qui ont un mode BIDS (`--bids`, `--participant`) sont décrites : ce sont celles que
  guioxide peut lancer et dont il retrouve les sorties. Les commandes de mise au point ou de mesure (`info`,
  `simulate`, `eval`, `device`, `compare`…) n'y figurent pas. Exception : `medx ulf` est décrit avec
  `"bids": {"mode": "none"}` (sortie hors BIDS, un dossier par exécution) ; guioxide le lance sur une séance Spinloop
  importée et retrouve sa sortie dans `<parent>/derivatives/medx-ulf/<séance>/<horodatage>/`.
- **Clés en anglais**, comme `status.json` ; les textes d'aide gardent la langue de l'outil (celle de clap).
- **Motifs de chemin.** Un motif est relatif à la base de la commande : la racine BIDS pour une entrée `pipeline: null`,
  sinon `<étude>/derivatives/<pipeline>/`. Marques : `{sub}`, `{ses}`, `{acq}`, `{run}` (entités BIDS) ; `{x}` où `x` est
  l'identifiant d'un paramètre (sa valeur) ; `[…]` est un groupe facultatif, supprimé si une marque qu'il contient n'a pas de
  valeur (jeu sans session, pile sans `acq`). Le motif est la **seule** source du chemin : le code d'écriture de l'outil le
  construit à partir de la même table (voir « Vérification »).
- **Cardinalité.** `session` : un fichier par session ; `per_acquisition` : un fichier par acquisition brute de la
  session (un fichier `…[_acq-A][_run-N]_T2w.nii.gz`), `{acq}` et `{run}` prennent ceux de cette acquisition.
- **Développement d'une marque** (`expand`) : `{"hemi": {"param": "hemi", "all": ["L", "R"]}}` signifie que `{hemi}` prend la
  valeur du paramètre `hemi` s'il est donné, toutes les valeurs de `all` sinon (sans `all`, la valeur du paramètre, défaut compris).
- **Série** (`series`) : le nombre de fichiers n'est pas fixé (`{step}`, 7 chiffres) ; `index_output` désigne la sortie
  de nature `table` qui les énumère.

### Document

```
{ "schema": "oxide-describe/1",
  "contract": "1.0",
  "tool": { "name", "version", "commit"|null, "code_url" },
  "commands": [ Commande, … ] }
```

**Commande**

| Champ | Contenu | Origine |
|---|---|---|
| `id` | identifiant stable (`svr.recon`, `run`, `mesh`) | table |
| `argv` | mots à placer après le binaire (`["svr", "recon"]`) | clap (chemin de la sous-commande) |
| `summary` | résumé d'une ligne | clap (`about`, première phrase) |
| `stage` | étape générique nourrie : `acquisition`, `reconstruction`, `segmentation`, `surfaces`, `measures`, `simulation` ; le profil peut la réaffecter | table |
| `pipeline` | dossier des dérivées (`medx-svr`) ; vaut le `Name` du `dataset_description.json` | constante `PIPELINE_*` du code d'écriture |
| `generated_by` | `Name` écrit dans `GeneratedBy` (`medx svr recon`) : relie un dossier de dérivées à sa commande | table |
| `bids` | `{"mode": "required" \| "supported", "root": "--bids", "participant": "--participant", "session": "--session", "output_dir": "--output-dir"}` ; ces quatre arguments sont ceux de clap, dont guioxide fait la ligne de commande BIDS | clap (identifiants `bids`, `participant`, `session`, `output_dir`) + table pour `mode` ; `extra_required` : autres paramètres que clap exige seulement avec `--bids` (`label` pour `gyroxide run`), table |
| `inputs` | entrées (voir ci-dessous) | table |
| `outputs` | sorties (voir ci-dessous) | table |
| `parameters` | paramètres (voir ci-dessous) | clap, complété par la table |
| `presets` | jeux de valeurs nommés ; `default_preset` : celui que guioxide applique en mode BIDS si l'opérateur n'en choisit pas | table |
| `resources` | `{"gpu": "none" \| "optional" \| "required", "device_param": "device" \| null, "memory_gb": null \| {"typical": n}}` | table (`memory_gb` : seulement une valeur mesurée, sinon `null`) |
| `progress` | `{"pattern": …, "format": "status-json"}` (le `status.json` de la section 4) ou `null` tant que la commande n'en écrit pas | table |

**Entrée** : `{"id", "nature", "pipeline": null | "<dérivée>", "pattern", "cardinality", "count": "one" | "many", "required"}`.
`count: "many"` : tous les fichiers qui correspondent (`--input` restreint la liste).

**Sortie** : `{"id", "nature", "pattern", "required", "cardinality", "expand"?, "series"?, "table"?, "contents"?}`.
- `nature` : `volume`, `mask`, `labels`, `surface`, `field` (carte par sommet, `.shape.gii`), `table` (TSV), `mesh`
  (maillage volumique `.vtu`), `metadata` (JSON voisin), `run` (dossier d'une simulation). Elle décide de l'affichage ;
  le format du fichier reste celui de la section « Règles communes ».
- `required` : la commande écrit cette sortie à chaque exécution réussie dans le cas décrit (c'est ce que le test de
  l'outil vérifie). Une sortie facultative (`false`) ne conditionne pas l'état d'avancement.
- `table` (nature `labels`) : identifiant de la sortie `table` qui donne les étiquettes (`index`, `name`, `abbreviation`,
  `color`) : guioxide lit la table que l'outil écrit, il n'en code aucune.
- `contents` (nature `run`) : sorties imbriquées, motifs relatifs au dossier du run.

**Paramètre** : `{"id", "flag", "type", "default", "optional", "list"?, "choices"?, "min"?, "max"?, "unit"?, "level", "help"}`.
- `choices` : les valeurs de `ValueEnum` de clap ; quand l'outil n'a qu'un analyseur `FromStr` (`--hemi` de surfx), la table les donne.
- `type` : `number`, `integer`, `boolean` (drapeau), `string`, `path`, `enum` (alors `choices`). Pour clap : `f64` → `number`,
  entiers → `integer`, `bool` → `boolean`, `PathBuf` → `path`, `ValueEnum` → `enum`.
- `flag` : `--alpha`. `id` : l'identifiant clap (`min_stack_coverage`). `default` : la valeur par défaut de clap, `null` s'il n'y en a pas
  (la valeur dépend alors de la machine ou de l'entrée, ce que dit `help`).
- Ligne de commande d'une valeur : drapeau seul pour un booléen vrai ; sinon `flag valeur` ; pour une liste (`list: true`),
  `flag v1 v2 …`. Le paramètre n'est écrit que s'il diffère du défaut.
- `min`, `max`, `unit` : seulement s'ils sont connus de l'outil (clap n'en a pas) ; absents sinon, jamais devinés.
- `level` : `basic` (affiché d'emblée dans un formulaire) ou `advanced` (replié) ; tout est `advanced` sauf la liste `basic` de la table.
- Ne figurent **pas** parmi les paramètres : les quatre arguments BIDS ci-dessus, et les chemins du mode libre
  (`--input`, `--output`, `--mask`…) : la table les range en `free_io`.

### Exemples

Les exemples sont ceux que produirait l'outil, les listes de paramètres étant abrégées (`medx svr recon` a 44 arguments
clap ; le test de l'étape de code vérifie que le document réel les contient tous). Valeurs par défaut lues sur les binaires
compilés (medx, surfx, gyroxide 0.1.0).

**`medx svr recon`**

```json
{
  "id": "svr.recon",
  "argv": ["svr", "recon"],
  "summary": "Reconstruit un volume 3D à partir de stacks 2D (IRM fœtale) : estime le mouvement de chaque coupe, puis reconstruit",
  "stage": "reconstruction",
  "pipeline": "medx-svr",
  "generated_by": "medx svr recon",
  "bids": {"mode": "supported", "root": "--bids", "participant": "--participant", "session": "--session", "output_dir": "--output-dir"},
  "inputs": [
    {"id": "stacks", "nature": "volume", "pipeline": null,
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}][_acq-{acq}][_run-{run}]_T2w.nii.gz",
     "cardinality": "per_acquisition", "count": "many", "required": true},
    {"id": "masks", "nature": "mask", "pipeline": "medx-fetalbet",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}][_acq-{acq}][_run-{run}]_desc-brain_mask.nii.gz",
     "cardinality": "per_acquisition", "count": "many", "required": true}
  ],
  "outputs": [
    {"id": "volume", "nature": "volume", "required": true, "cardinality": "session",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_desc-svr_T2w.nii.gz"},
    {"id": "volume_sidecar", "nature": "metadata", "required": true, "cardinality": "session",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_desc-svr_T2w.json"},
    {"id": "motion", "nature": "table", "required": true, "cardinality": "session",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_desc-svr_motion.tsv"},
    {"id": "slicequality", "nature": "table", "required": true, "cardinality": "session",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_desc-svr_slicequality.tsv"}
  ],
  "parameters": [
    {"id": "motion", "flag": "--motion", "type": "enum", "choices": ["s2s", "s2v"], "default": "s2s", "optional": true, "level": "basic", "help": "Estimation du mouvement"},
    {"id": "device", "flag": "--device", "type": "enum", "choices": ["wgpu", "cpu", "cuda"], "default": null, "optional": true, "level": "advanced", "help": "Où se font les calculs. Par défaut : le CPU de la machine, choix fait par algorithme (le GPU est aujourd'hui plus lent)"},
    {"id": "resolution_mm", "flag": "--resolution-mm", "type": "number", "default": 0.8, "min": 0, "unit": "mm", "optional": true, "level": "basic", "help": "Côté des voxels du volume reconstruit, en mm"},
    {"id": "alpha", "flag": "--alpha", "type": "number", "default": 0.05, "min": 0, "optional": true, "level": "basic", "help": "Poids de la régularisation (lissage)"},
    {"id": "min_stack_coverage", "flag": "--min-stack-coverage", "type": "integer", "default": 2, "min": 1, "optional": true, "level": "advanced", "help": "Nombre minimal de stacks qui doivent atteindre un voxel pour qu'il soit reconstruit"},
    {"id": "s2s_sweeps", "flag": "--s2s-sweeps", "type": "integer", "default": 3, "min": 1, "optional": true, "level": "advanced", "help": "Avec `--motion s2s` : nombre de balayages de toutes les coupes"}
  ],
  "presets": [
    {"id": "s2v", "label": "Coupe-volume", "params": {"motion": "s2v"}}
  ],
  "default_preset": null,
  "resources": {"gpu": "optional", "device_param": "device", "memory_gb": null},
  "progress": null
}
```

(Le préréglage `s2v` est un exemple : son contenu réel se décide avec le propriétaire de l'outil à l'étape de code, et chaque
préréglage doit être accepté tel quel par clap, ce que le test vérifie.)

**`surfx run`**

```json
{
  "id": "run",
  "argv": ["run"],
  "summary": "Surfaces blanche et piale de chaque hémisphère, épaisseur corticale et rapport de contrat",
  "stage": "surfaces",
  "pipeline": "surfx-surfaces",
  "generated_by": "surfx run",
  "bids": {"mode": "supported", "root": "--bids", "participant": "--participant", "session": "--session", "output_dir": "--output-dir"},
  "inputs": [
    {"id": "segmentation", "nature": "labels", "pipeline": "medx-bounti",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_desc-bounti_dseg.nii.gz",
     "cardinality": "session", "count": "one", "required": true}
  ],
  "outputs": [
    {"id": "white", "nature": "surface", "required": true, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_white.surf.gii"},
    {"id": "pial", "nature": "surface", "required": true, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_pial.surf.gii"},
    {"id": "curv", "nature": "field", "required": true, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_curv.shape.gii"},
    {"id": "sulc", "nature": "field", "required": true, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_sulc.shape.gii"},
    {"id": "thickness", "nature": "field", "required": true, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_thickness.shape.gii"},
    {"id": "cortex", "nature": "field", "required": true, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_cortex.shape.gii"},
    {"id": "report", "nature": "metadata", "required": false, "cardinality": "session",
     "expand": {"hemi": {"param": "hemi", "all": ["L", "R"]}},
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_report.json"},
    {"id": "surfqc", "nature": "table", "required": true, "cardinality": "session",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_desc-surfqc.tsv"}
  ],
  "parameters": [
    {"id": "labels", "flag": "--labels", "type": "enum", "choices": ["bounti19", "multibounti43"], "default": "bounti19", "optional": true, "level": "basic", "help": "Table de labels : bounti19 ou multibounti43"},
    {"id": "hemi", "flag": "--hemi", "type": "enum", "choices": ["L", "R"], "default": null, "optional": true, "level": "basic", "help": "Hémisphère (L ou R) ; les deux par défaut"},
    {"id": "sigma", "flag": "--sigma", "type": "number", "default": 0.25, "min": 0, "unit": "mm", "optional": true, "level": "advanced", "help": "Écart-type (mm) du flou de la distance signée avant extraction"},
    {"id": "edge", "flag": "--edge", "type": "number", "default": 0.5, "min": 0, "unit": "mm", "optional": true, "level": "advanced", "help": "Longueur d'arête visée par le remaillage isotrope (mm) ; 0 : pas de remaillage"},
    {"id": "min_thickness", "flag": "--min-thickness", "type": "number", "default": 0.02, "min": 0, "unit": "mm", "optional": true, "level": "advanced", "help": "Distance minimale exigée entre surface blanche et piale (mm)"}
  ],
  "presets": [],
  "default_preset": null,
  "resources": {"gpu": "none", "device_param": null, "memory_gb": null},
  "progress": null
}
```

**`gyroxide run`**

```json
{
  "id": "run",
  "argv": ["run"],
  "summary": "Runs a simulation.",
  "stage": "simulation",
  "pipeline": "gyroxide",
  "generated_by": "gyroxide run",
  "bids": {"mode": "supported", "root": "--bids", "participant": "--participant", "session": "--session", "output_dir": "--output-dir", "extra_required": ["label"]},
  "inputs": [
    {"id": "mesh", "nature": "mesh", "pipeline": "gyroxide",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/sub-{sub}[_ses-{ses}]_hemi-{hemi}_desc-{mesh_desc}_tet.vtu",
     "expand": {"hemi": {"param": "hemi"}},
     "cardinality": "session", "count": "one", "required": true}
  ],
  "outputs": [
    {"id": "run", "nature": "run", "required": true, "cardinality": "session",
     "pattern": "sub-{sub}[/ses-{ses}]/anat/run-{label}/",
     "contents": [
       {"id": "config", "nature": "metadata", "required": true, "pattern": "config.toml"},
       {"id": "status", "nature": "metadata", "required": true, "pattern": "status.json"},
       {"id": "sequence", "nature": "table", "required": true, "pattern": "sequence.tsv"},
       {"id": "surfaces", "nature": "surface", "required": true,
        "expand": {"hemi": {"param": "hemi"}},
        "series": {"placeholder": "step", "index_output": "sequence"},
        "pattern": "sub-{sub}[_ses-{ses}]_hemi-{hemi}_desc-sim_step-{step}_pial.surf.gii"},
       {"id": "white_surfaces", "nature": "surface", "required": false,
        "expand": {"hemi": {"param": "hemi"}},
        "series": {"placeholder": "step", "index_output": "sequence"},
        "pattern": "sub-{sub}[_ses-{ses}]_hemi-{hemi}_desc-sim_step-{step}_white.surf.gii"}
     ]}
  ],
  "parameters": [
    {"id": "label", "flag": "--label", "type": "string", "default": null, "optional": true, "level": "basic", "help": "Run label (letters and digits): run-<label>/."},
    {"id": "mesh_desc", "flag": "--mesh-desc", "type": "string", "default": "tetgen", "optional": true, "level": "advanced", "help": "desc- entity of the default session mesh in BIDS mode."},
    {"id": "preset", "flag": "--preset", "type": "string", "default": "tallinen2016", "optional": true, "level": "basic", "help": "Parameter preset."},
    {"id": "hemi", "flag": "--hemi", "type": "enum", "choices": ["L", "R"], "default": "L", "optional": true, "level": "basic", "help": "Hemisphere of the surface (GIfTI AnatomicalStructurePrimary, BIDS hemi- entity)."},
    {"id": "steps", "flag": "--steps", "type": "integer", "default": null, "min": 1, "optional": true, "level": "basic", "help": "Stop after this many steps (default: until t_end)."},
    {"id": "surface_every", "flag": "--surface-every", "type": "integer", "default": 0, "min": 0, "optional": true, "level": "advanced", "help": "Write the surface (GIfTI, image space in mm: inverse of the mesh normalisation) every N steps (0 = only the final surface)."},
    {"id": "growth_field", "flag": "--growth-field", "type": "string", "default": null, "optional": true, "level": "advanced", "help": "Growth mask gr read from a node field of the initial .vtu, e.g. `cortex`"},
    {"id": "no_midplane", "flag": "--no-midplane", "type": "boolean", "default": false, "optional": true, "level": "advanced", "help": "No midplane. Needed for a session hemisphere"},
    {"id": "backend", "flag": "--backend", "type": "enum", "choices": ["auto", "wgpu", "cuda", "ndarray"], "default": "auto", "optional": true, "level": "advanced", "help": "The fastest the machine offers…"}
  ],
  "presets": [
    {"id": "session-hemisphere", "label": "Hémisphère d'une session", "params": {"growth_field": "cortex", "no_midplane": true}}
  ],
  "default_preset": "session-hemisphere",
  "resources": {"gpu": "optional", "device_param": "backend", "memory_gb": null},
  "progress": {"pattern": "sub-{sub}[/ses-{ses}]/anat/run-{label}/status.json", "format": "status-json"}
}
```

Le document complet d'un outil enveloppe ces commandes : `{"schema": "oxide-describe/1", "contract": "1.0",
"tool": {"name": "gyroxide", "version": "0.1.0", "commit": "7ec21a2", "code_url": "https://github.com/rousseau/gyroxide"},
"commands": [ … ]}`.

### D'où vient chaque champ

- **clap** (`CommandFactory`, au moment de `--describe`, aucun texte copié) : `argv`, `summary`, `parameters` (`id`, `flag`,
  `type`, `default`, `choices`, `optional`, `list`, `help`), présence des arguments `bids`, `participant`, `session`, `output_dir`.
- **Table des sorties**, une par outil, dans le code qui écrit (`medoxide-svr::sortie`, `surfoxide-io::bids`,
  `gyroxide-io`) : `id`, `stage`, `pipeline`, `generated_by`, `bids.mode`, `inputs`, `outputs`, `presets`, `resources`,
  `progress`, `basic`, `free_io`, bornes et unités des paramètres. Les motifs y sont les chaînes à partir desquelles le code
  d'écriture construit ses chemins.
- **Constantes de compilation** : `tool.version` (`CARGO_PKG_VERSION`), `tool.commit` (`MEDX_COMMIT`, `SURFX_COMMIT`…, la variable que
  lit déjà `GeneratedBy`, `null` si absente), `tool.code_url`, `schema`, `contract`.

### Vérification

- À chaque `cargo test` : pour chaque sortie déclarée, le motif résolu sur un cas type (`sub-01`, `ses-01`, `acq-ax`, `run-1`)
  est comparé au chemin que construit la fonction d'écriture existante (`fichiers_bids`, `bids::derivative_dir`…) ; chaque
  préréglage passe l'analyse de clap ; chaque identifiant de paramètre de la table existe dans clap.
- Test marqué `#[ignore]`, sur le jeu fantôme de P0 ou un cas minimal : l'outil tourne en mode BIDS, et chaque sortie
  `required` du document est présente dans les dérivées.
- Côté guioxide : un test lit les exemples ci-dessus (copiés dans `scripts/jeu-test/` à l'étape de code) avec le même lecteur que
  guioxide, pour que le schéma ne dérive pas de ce texte.

### Ce que fait Boutiques autrement, et pourquoi on s'en écarte

D'après la spécification Boutiques (descripteur JSON : `command-line` en gabarit à clés `[CLÉ]`, `inputs` avec `value-key`
et `command-line-flag`, `output-files` avec `path-template`, `container-image`, `suggested-resources`, `groups`, `error-codes`,
`tests`) ; ces champs sont rappelés de mémoire, à revérifier avant publication.

- **Pas de gabarit de ligne de commande.** Boutiques décrit une ligne par un gabarit écrit à la main ; ici la ligne se
  déduit de clap (`flag valeur`), la même grammaire pour les trois outils, et l'outil ne peut pas décrire un drapeau qui
  n'existe pas (le document est généré, pas rédigé).
- **Sorties par motifs BIDS, pas par gabarits tirés des entrées.** Le `path-template` de Boutiques se construit à partir de
  la valeur d'un paramètre ; ici la sortie se retrouve dans une étude par son pipeline et ses entités (`sub`, `ses`, `acq`, `run`),
  y compris pour une session déjà traitée où aucune ligne de commande n'est rejouée.
- **Nature et étape.** Boutiques ignore ce qu'est un fichier (volume, étiquettes, surface, champ, run) et à quelle étape
  il appartient ; guioxide en a besoin pour afficher et déduire l'avancement.
- **Mode BIDS et mode libre.** Boutiques n'a qu'un mode ; ici les arguments BIDS et ceux du mode libre sont distingués.
- **Pas d'image de conteneur, de tests ni de codes d'erreur** : binaires natifs (Docker est hors du chemin des outils), tests dans
  les dépôts, code de sortie 0 ou non nul.
- **Ajouts propres à l'écosystème** : ressources GPU, fichier de progression, préréglages avec défaut, séries de sorties.
- Ce qu'on garde : identifiants, types, défauts, bornes, choix énumérés, groupe de ressources. Un export vers Boutiques reste
  possible plus tard ; il n'est pas livré.

## Évolutions prévues

- **Multi-contraste** : l'entité de suffixe (`T2w`, `T1w`, …) est conservée dans tous les
  noms ; guioxide liste les contrastes présents et les propose dans l'en-tête.
- **Diffusion** : données sous `dwi/` (`*_dwi.nii.gz`, `.bval`, `.bvec`) ; dérivées à
  définir (`desc-<…>_tensor`, cartes FA/MD) quand medoxide les produira.
