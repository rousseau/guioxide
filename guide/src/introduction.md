# Introduction

<p align="center"><img src="images/logo.png" alt="logo de la suite oxide" width="128"></p>

*oxide* est une suite d'outils pour l'IRM fœtale. Elle mène des piles d'images T2 acquises pendant la grossesse
jusqu'à une simulation du plissement du cortex :

1. **medx** (dépôt [medoxide](https://github.com/rousseau/medoxide)) trouve le cerveau dans chaque pile, corrige le
   mouvement du fœtus et reconstruit un volume 3D net, puis le segmente en tissus ;
2. **surfx** ([surfoxide](https://github.com/rousseau/surfoxide)) en tire les surfaces du cortex (surface blanche et
   surface piale) ;
3. **gyroxide** ([gyroxide](https://github.com/rousseau/gyroxide)) maille l'hémisphère et simule sa croissance ;
4. **guioxide** ([guioxide](https://github.com/rousseau/guioxide)) montre chaque résultat, étape par étape, pour le
   vérifier.

Chaque outil est un programme qu'on lance depuis le terminal. Ce guide explique comment s'en servir : les installer,
récupérer des données d'exemple, enchaîner les commandes à la main, puis, outil par outil, les options qu'on change
vraiment.

Ce guide n'est pas une documentation des algorithmes. Pour savoir comment marche la reconstruction et ce qu'elle
vaut, voir le [livre de medoxide](https://github.com/rousseau/medoxide/tree/main/book/src).

## Par où commencer

- Vous voulez voir ce que fait la suite sans vos données : [Installation](installation.md), puis
  [Données d'exemple](donnees-exemple.md), puis ouvrir le jeu d'exemple dans guioxide.
- Vous avez des piles à traiter : [Le pipeline à la main](pipeline.md) enchaîne les commandes de la pile brute à la
  simulation.
- Vous cherchez une option : la page de l'outil, puis `--help` de la commande.
