#!/usr/bin/env bash
# Rejoue les blocs de commandes de la page « Le pipeline à la main » (guide/src/pipeline.md) marqués
# <!-- verifie -->, dans l'ordre et dans un même shell, et note le temps de chacun. À relancer à chaque version des
# outils (pas dans la CI : plusieurs dizaines de minutes). Prérequis : medx, surfx, gyroxide, TetGen dans le PATH, le
# fantôme dans ~/oxide/exemple (scripts/jeu-test/telecharger.sh ~/oxide/exemple).
#
# Usage : guide/verifier-pipeline.sh [dossier de travail]   (défaut : un dossier temporaire ; remplace TRAVAIL)
set -euo pipefail
ICI=$(cd "$(dirname "$0")" && pwd)
PAGE="$ICI/src/pipeline.md"
DOSSIER=${1:-$(mktemp -d)}
SCRIPT=$(mktemp)
python3 -I - "$PAGE" "$DOSSIER" > "$SCRIPT" <<'PY'
import re, sys, shlex
page, dossier = sys.argv[1], sys.argv[2]
texte = open(page, encoding="utf-8").read()
blocs = re.findall(r"<!-- verifie -->\s*```bash\n(.*?)```", texte, re.S)
print("set -euo pipefail")
for n, bloc in enumerate(blocs, 1):
    bloc = re.sub(r"^TRAVAIL=.*$", "TRAVAIL=" + shlex.quote(dossier), bloc, flags=re.M)
    print(f'echo "== bloc {n}/{len(blocs)}"; debut=$SECONDS')
    print(bloc.rstrip())
    print(f'echo "   bloc {n} : $((SECONDS - debut)) s"')
PY
echo "dossier de travail : $DOSSIER"
bash "$SCRIPT"
echo "Sorties attendues :"
for f in masque_simax.nii.gz volume.nii.gz mouvement.tsv segmentation.nii.gz surfaces_hemi-L_white.surf.gii \
  etude/derivatives/gyroxide/sub-fant01/ses-01/anat/sub-fant01_ses-01_hemi-L_desc-tetgen_tet.vtu \
  etude/derivatives/gyroxide/sub-fant01/ses-01/anat/run-court/status.json; do
  if [ -s "$DOSSIER/$f" ]; then echo "  ok      $f"; else echo "  ABSENT  $f"; exit 1; fi
done
STATUT="$DOSSIER/etude/derivatives/gyroxide/sub-fant01/ses-01/anat/run-court/status.json"
if grep -q '"state": *"done"' "$STATUT"; then echo "  ok      simulation terminée"; else echo "  ÉCHEC   simulation : $(cat "$STATUT")"; exit 1; fi
