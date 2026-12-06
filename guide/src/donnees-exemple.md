# Données d'exemple

Pour essayer la suite sans données de patientes, un **fantôme numérique** est publié : trois piles T2 (axiale,
coronale, sagittale) simulées à partir de l'atlas fœtal CINeMA dHCP à 32 semaines d'aménorrhée, avec un mouvement
connu, du bruit et un biais d'intensité. L'atlas est sous licence CC BY 4.0 (Dannecker et al. 2025, Zenodo
17023473).

## Le récupérer

Depuis le dossier de guioxide :

```bash
scripts/jeu-test/telecharger.sh ~/oxide/exemple
```

Le script télécharge l'archive (jeu public sur Hugging Face, `rousseau/guioxide-jeu-test`), vérifie sa somme de
contrôle et la décompresse. Vous obtenez :

```
~/oxide/exemple/
  jeu/                                     jeu BIDS
    sub-fant01/ses-01/anat/
      sub-fant01_ses-01_acq-simax_run-1_T2w.nii.gz     pile axiale
      sub-fant01_ses-01_acq-simcor_run-1_T2w.nii.gz    pile coronale
      sub-fant01_ses-01_acq-simsag_run-1_T2w.nii.gz    pile sagittale
    derivatives/                           résultats de toute la chaîne, déjà calculés
  verite/                                  mouvement et masques vrais (pour comparer)
```

Les résultats déjà calculés permettent d'ouvrir tout de suite le jeu dans guioxide :

```bash
guioxide ~/oxide/exemple/jeu
```

Pour refaire vous-même chaque étape, suivez [Le pipeline à la main](pipeline.md) : il part des trois piles et écrit
dans un dossier à part.

## Ranger vos propres données

- **Une pile par fichier NIfTI** (`.nii.gz`), avec l'orientation de l'acquisition dans l'en-tête, comme les écrivent
  les convertisseurs DICOM courants (dcm2niix).
- Pour le pipeline à la main, des chemins de fichiers suffisent : pas besoin d'organisation particulière.
- Pour guioxide et les commandes `--bids`, rangez les piles en **BIDS** :
  `sub-<sujet>/ses-<séance>/anat/sub-<sujet>_ses-<séance>_acq-<plan>_run-<n>_T2w.nii.gz`, l'âge gestationnel dans
  `sub-<sujet>/sub-<sujet>_sessions.tsv` (colonne `ga_weeks`). guioxide peut aussi créer ce rangement pour vous :
  bouton « Nouvelle séance… » de l'écran d'ouverture.
