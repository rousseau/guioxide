# Adaptateur de maquette (temporaire)

Écrit, au format du contrat 1.2 ([docs/donnees.md](../../docs/donnees.md), section 4 ter), les couches du tableau
Neurosciences (E164) que les outils producteurs n'écrivent pas encore : courbures principales et directions (surfoxide),
déformation longitudinale entre deux séances et log du jacobien (surfoxide I4 ou medoxide), état tétraédrique d'une
simulation avec contrainte et det F (gyroxide, E151). Usage et conventions : en tête de `adaptateur.py`.

Sorties dans `derivatives/adaptateur-maquette/`, jamais dans les dérivées des outils ; guioxide n'y va qu'en dernier
recours. À supprimer quand les outils écriront ces fichiers eux-mêmes.

Conventions vérifiées sur Babofet (séances 9 → 10) :

- courbure positive sur les parties convexes (crêtes gyrales), comme surfoxide ;
- déplacement en RAS, champ « tiré » (`x_départ = x + u(x)`) : la distance moyenne piale 10 → piale 9 passe de
  0,41 mm sans `u` à 0,28 mm avec `u` (0,64 mm avec `−u`) ;
- `logjac` = log du rapport des volumes arrivée / départ (> 0 : croissance), soit l'opposé du log du jacobien du champ
  tiré ;
- tétraèdres de gyroxide (`mesh.mesh`, repère normalisé) remis en mm RAS par `mesh.json`, orientés positivement.
