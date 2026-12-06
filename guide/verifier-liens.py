#!/usr/bin/env python3
"""Vérifie les liens internes du guide : chaque lien relatif vers une page ou une image existe, et chaque ancre
(#titre) vers une page du guide correspond à un titre de cette page. Usage : verifier-liens.py guide/src"""
import re
import sys
import unicodedata
from pathlib import Path

LIEN = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
TITRE = re.compile(r"^#{1,6}\s+(.*)$", re.M)


def ancre(titre: str) -> str:
    """Ancre que mdBook donne à un titre : minuscules, ponctuation retirée, espaces en tirets."""
    t = titre.strip().lower()
    t = "".join(c for c in t if c.isalnum() or c in " -_" or unicodedata.category(c).startswith("L"))
    return t.replace(" ", "-")


def main(racine: Path) -> int:
    erreurs = []
    for page in sorted(racine.rglob("*.md")):
        texte = re.sub(r"```.*?```", "", page.read_text(encoding="utf-8"), flags=re.S)
        for cible in LIEN.findall(texte):
            if re.match(r"^[a-z]+:", cible) or cible.startswith("#") and not cible[1:]:
                continue
            chemin, _, fragment = cible.partition("#")
            fichier = (page.parent / chemin).resolve() if chemin else page
            if not fichier.exists():
                erreurs.append(f"{page.relative_to(racine)} : {cible} n'existe pas")
                continue
            if fragment and fichier.suffix == ".md":
                titres = {ancre(t) for t in TITRE.findall(fichier.read_text(encoding="utf-8"))}
                if fragment not in titres:
                    erreurs.append(f"{page.relative_to(racine)} : ancre #{fragment} absente de {chemin or page.name}")
    for e in erreurs:
        print(e)
    print(f"{len(erreurs)} lien(s) cassé(s)")
    return 1 if erreurs else 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1])))
