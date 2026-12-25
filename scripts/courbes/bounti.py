#!/usr/bin/env python3
"""Télécharge les courbes de croissance BOUNTI (19 étiquettes) et les écrit au format lu par la fiche par séance.

Les coefficients viennent du script de compte rendu de l'équipe SVRTK (King's College London), sous GPL v3 : ils ne sont
pas dans ce dépôt (MIT). Ce script les lit à la source, à une révision fixée, et écrit un TSV sur la machine de
l'utilisateur (docs/donnees.md, « Courbes de croissance »). Rien du script téléchargé n'est exécuté.

    python3 scripts/courbes/bounti.py                    # emplacement lu par guioxide
    python3 scripts/courbes/bounti.py --sortie x.tsv     # ailleurs (GUIOXIDE_COURBES=x.tsv pour guioxide)

Référence : Uus et al. 2023, BOUNTI, https://doi.org/10.1101/2023.04.18.537347 (390 fœtus témoins, 21 à 38 SA).
Dépendances : aucune.
"""

import argparse
import ast
import os
import sys
import urllib.request
from pathlib import Path

REVISION = "d3e3dc58489f4b7e9986a04c4daf930604d0779a"
ADRESSE = (
    f"https://raw.githubusercontent.com/SVRTK/auto-proc-svrtk/{REVISION}/scripts/auto-reporting-brain-volumetry-html.py"
)
SOURCE = "BOUNTI (Uus 2023, doi:10.1101/2023.04.18.537347), 390 témoins"
AGES = (21, 38)  # semaines d'aménorrhée couvertes par les témoins

# Abréviations de la table écrite par `medx bounti` (dseg.tsv), par numéro d'étiquette.
ABREVIATIONS = (
    "eCSF_L eCSF_R cGM_L cGM_R fWM_L fWM_R LV_L LV_R CSP BS Cb_L Cb_R Vermis BG_L BG_R Thal_L Thal_R V3 V4".split()
)

# Ordre d'affichage (les six premières ont un graphique) : nom dans le script SVRTK, nom affiché.
STRUCTURES = [
    ("Cortical GM", "Cortex"),
    ("Fetal WM", "Substance blanche"),
    ("Deep GM", "Noyaux gris profonds"),
    ("Cerebellum and vermis", "Cervelet et vermis"),
    ("Lateral ventricle Left", "Ventricule latéral gauche"),
    ("External CSF", "LCS externe"),
    ("Lateral ventricle Right", "Ventricule latéral droit"),
    ("Brainstem", "Tronc cérébral"),
    ("Cavum", "Cavum"),
    ("Third ventricle", "Troisième ventricule"),
    ("Fourth ventricle", "Quatrième ventricule"),
]


def emplacement() -> Path:
    """Fichier lu par guioxide : `GUIOXIDE_COURBES`, sinon son dossier de données."""
    if chemin := os.environ.get("GUIOXIDE_COURBES"):
        return Path(chemin)
    if sys.platform == "darwin":
        base = Path.home() / "Library/Application Support"
    else:
        xdg = Path(os.environ.get("XDG_DATA_HOME", ""))
        base = xdg if xdg.is_absolute() else Path.home() / ".local/share"
    return base / "guioxide" / "courbes-bounti.tsv"


def coefficients(texte: str) -> dict:
    """Dictionnaire `measurements` du script SVRTK, lu sans exécuter le script."""
    for n in ast.walk(ast.parse(texte)):
        if (
            isinstance(n, ast.Assign)
            and isinstance(n.targets[0], ast.Name)
            and n.targets[0].id == "measurements"
            and isinstance(n.value, ast.Dict)
        ):
            return ast.literal_eval(n.value)
    raise SystemExit("coefficients introuvables dans le script SVRTK")


def tableau(mesures: dict) -> str:
    colonnes = "structure abreviations a b c sd_a sd_b sd_c age_min age_max source".split()
    lignes = ["\t".join(colonnes)]
    for cle, nom in STRUCTURES:
        *etiquettes, a, b, c, sa, sb, sc, _ = mesures[cle]
        abreviations = ",".join(ABREVIATIONS[i - 1] for i in etiquettes if i > 0)
        lignes.append("\t".join(map(str, [nom, abreviations, a, b, c, sa, sb, sc, *AGES, SOURCE])))
    return "\n".join(lignes) + "\n"


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--sortie", type=Path, default=None, help="fichier TSV écrit (défaut : celui que lit guioxide)")
    sortie = p.parse_args().sortie or emplacement()
    with urllib.request.urlopen(ADRESSE, timeout=60) as r:
        texte = tableau(coefficients(r.read().decode()))
    sortie.parent.mkdir(parents=True, exist_ok=True)
    sortie.write_text(texte, encoding="utf-8")
    print(f"écrit : {sortie}")


if __name__ == "__main__":
    main()
