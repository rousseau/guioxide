# Profils de population

Un profil dit ce que la population change à l'interface, sans code propre à chaque population hors du profil :

- **les données** : un jeu BIDS (`donnees = "bids"`) ou le dossier de sortie d'une exécution de `medx ulf`
  (`donnees = "sortie-medx-ulf"`) ;
- **l'âge** : colonne lue dans `sub-*_sessions.tsv` ou `participants.tsv`, unité, décimales, en-tête de colonne ;
- **les contrastes** attendus (le premier est celui de la chaîne) ;
- **les motifs** proposés quand une étape est « à revoir » ou « rejetée » (espace Cohorte) ;
- **les seuils du contrôle qualité** des maillages (onglet Tableau), table `[controle]` facultative ;
- **la barre d'étapes** : ordre, nom, outil de chaque étape, et la *vue* (l'écran) qui la montre.

Le crate `guioxide-profil` (sans egui) lit et valide les profils ; les profils intégrés sont dans
`crates/guioxide-profil/profils/`.

## Choix du profil

- Un dossier de sortie de `medx ulf` (un `provenance.json` et un volume `sr_a*.nii.gz` ou le dossier `etape1/`) prend
  toujours le profil `ulf`, qu'il soit déposé, choisi ou passé en ligne de commande.
- Un jeu BIDS prend le profil `foetal`, ou celui de `--profil <id>` / `--profil <fichier.toml>`.
- `--onglet N` désigne la N-ième étape du profil (1 à 9).

## Profils intégrés

| Profil | Données | Âge | Étapes |
|---|---|---|---|
| `foetal` | BIDS | `ga_weeks`, « 30,5 SA » | 1 Examen, 2 Reconstruction, 3 Surfaces, 4 Simulation |
| `ulf` (ébauche) | sortie de `medx ulf` | aucun | 1 Acquisition, 2 Super-résolution |

Le profil fœtal reproduit la chaîne d'avant les profils : les captures de référence des tests visuels n'ont pas
changé (vérifié au pixel près, avant et après, sur un jeu synthétique sous lavapipe).

Le profil ULF lit les fichiers de `medx ulf` (medoxide, `docs/ULF.md`, S1.1) :

- *Acquisition* : acquisitions ISMRMRD et leur SHA-256, étape 1 de chaque plan (`etape1/<plan>.h5`), recalage
  (`recalage.h5`), provenance (outil, version, commit, dispositif, durées, ligne de commande). Les fichiers HDF5 ne sont
  pas encore affichés.
- *Séance Spinloop* : un dossier de séance importée (`manifest.json`) ouvre une fenêtre qui lance `medx ulf` sur la séance
  telle quelle (medoxide n'en garde que les acquisitions au contrat multiplane-1), sans la modifier, vers
  `<parent>/derivatives/medx-ulf/<séance>/<horodatage>/` ; la sortie s'ouvre dans le profil ULF quand elle est prête. Les
  reconstructions déjà faites se rouvrent depuis la même fenêtre.
- *Super-résolution* : `sr_a1.nii.gz` et `sr_a0.5.nii.gz` en vue triplanaire, écarts aux données par plan et par α,
  σ, poids et gain par plan, grandeurs globales (`sr.tsv`).

## Écrire un profil

```toml
id = "adulte"                     # minuscules, chiffres, tirets
nom = "Adulte"
description = "IRM adulte T1w"
donnees = "bids"                  # ou "sortie-medx-ulf"
contrastes = ["T1w"]
motifs = ["mouvement", "repliement", "champ coupé"]   # facultatif, 9 au plus, sans virgule

[age]                             # facultatif
colonne = "age"
unite = "ans"
libelle = "âge à l'examen"
abrege = "Âge"                    # en-tête de colonne (défaut : « Âge »)
decimales = 0                     # défaut : 1

[controle]                        # facultatif ; valeurs par défaut (provisoires) ci-dessous
angle_min_deg = 15.0              # triangle aplati sous cet angle (°)
angles_faibles_max_pct = 0.5      # part tolérée de triangles aplatis (%)
euler = 2                         # caractéristique d'Euler attendue par surface d'hémisphère
distance_min_mm = 0.2             # contact piale–blanche sous cette distance (mm)
contacts_max_pct = 10.0           # part tolérée de sommets de la piale en contact (%)
jacobien_min = 0.2                # tétraèdre aplati sous ce jacobien normalisé
jacobiens_faibles_max_pct = 10.0  # part tolérée de tétraèdres aplatis (%)
tetras_retournes_max = 0          # tétraèdres retournés tolérés

[[etapes]]
vue = "examen"                    # examen, reconstruction, surfaces, simulation ; acquisition-ulf, super-resolution
nom = "Examen"
outil = "medoxide"
```

Règles vérifiées à la lecture : 1 à 9 étapes, une vue au plus une fois, chaque vue compatible avec les données du
profil, au moins un contraste pour un profil BIDS, champs inconnus refusés.

## Pas encore fait

- Profils néonatal et adulte intégrés (jeux d'essai à choisir) ; le profil adulte ci-dessus s'écrit déjà sans code.
- Les écrans BIDS restent ceux du fœtal (T2w, BOUNTI) : les rendre paramétrables par le profil (contraste de la chaîne,
  table d'étiquettes) est l'étape suivante.
- Validation par l'opérateur pour le profil ULF ; choisir la série quand une séance Spinloop en tient plusieurs.
