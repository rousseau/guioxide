# Interface

Spécification des écrans, d'après la maquette (5 écrans : Ouverture + 4 onglets). Ce
document décrit **ce que chaque écran montre et d'où viennent les données** ; la maquette fait
foi pour la disposition.

La barre d'étapes, l'âge de l'en-tête et du tableau des sessions viennent du **profil** du jeu ouvert
([profils.md](profils.md)). Les onglets 1 à 4 décrits ici sont ceux du profil fœtal ; le profil ULF a ses
propres écrans (1 Acquisition, 2 Super-résolution).

## Espaces de travail

Quatre espaces en tête de fenêtre (décision du 27 novembre 2026), avec `Ctrl/Cmd + 1…4` dans l'ordre affiché.
La séance choisie, le curseur et l'essai affiché restent les mêmes d'un espace à l'autre.

- **Examiner** : une séance étape par étape, la barre d'étapes du profil sans la simulation (onglets 1 à 3 du
  profil fœtal). On y revient au dernier onglet quitté.
- **Simuler** : l'étape de simulation, avec ses calculs (maillage, simulation). Présent seulement si le profil a
  une étape de simulation (pas pour l'ULF).
- **Comparer** : 2 à 4 résultats d'une même étape de la séance côte à côte, en aveugle si on veut (voir plus bas).
- **Cohorte** : revue d'une étape sur les séances de l'étude, l'une après l'autre, au clavier (voir plus bas).

Les numéros d'étape ne changent pas : la touche `4` et `--onglet 4` ouvrent la simulation, donc l'espace Simuler.

## Comparer

```
┌──────────────────┬───────────────────────────┬───────────────────────────┐
│ Volumes │ Segm.  │ A · étude                 │ B · essai 12-05 13:59 · … │
│ Résultats ☑☑☑☐   │        (vue de coupe)     │        (vue de coupe)     │
│ Aveugle ☐ graine │ note 1 2 3 4              │ note 1 2 3 4              │
│ Plan axial …     ├───────────────────────────┼───────────────────────────┤
│ Notes            │ C · …                     │ D · …                     │
│ [Enregistrer]    │ note 1 2 3 4              │ note 1 2 3 4              │
└──────────────────┴───────────────────────────┴───────────────────────────┘
```

- **Résultats** : ceux de la séance choisie pour l'étape, dans l'ordre étude, essais réussis (du plus ancien au plus
  récent), fichiers ajoutés du même rôle ; un essai n'apparaît que s'il a son propre résultat. Les quatre premiers
  sont cochés ; on en coche 2 à 4.
- **Volumes reconstruits** ou **Segmentations** (la segmentation sur le volume de son origine, avec le réglage de
  superposition habituel).
- Les vues partagent le curseur ; le zoom et le déplacement de la vue survolée sont repris par les autres.
- **Aveugle** : les noms sont masqués et l'ordre tiré au hasard (graine affichée, « Nouveau tirage ») ; les vues
  s'appellent A, B, C, D.
- **Notes** de 1 (mauvais) à 4 (très bon) sous chaque vue ; « Enregistrer », actif quand chaque vue est
  notée, les ajoute à `derivatives/guioxide/comparaisons.tsv` ([donnees.md](donnees.md)) et révèle les résultats.
  Rien n'est écrit pour un jeu libre.
- Une planche de la comparaison s'enregistre avec la capture de la fenêtre (`Ctrl/Cmd + Maj + S`).

## Cohorte

Une barre de revue au-dessus de l'écran de l'étape (le même que dans Examiner), pour la séance courante de la file :

```
│ REVOIR  1 Examen  [2 Reconstruction]  3 Surfaces │ ☑ pas encore évaluées  ☐ ordre au hasard          │
│ ◀ 1 / 40 ▶  sub-012 / ses-01  pas encore évaluée │ validé · V   à revoir · D   rejeté · X            │
│ ☐ 1 mouvement ☐ 2 repliement … │ [note] │ Opérateur [FR] │ Enregistrer (Entrée)                      │
```

- **File** : les séances dont l'étape est faite, seulement celles pas encore évaluées si la case est cochée, dans
  l'ordre du tableau ou tirées au hasard (graine affichée, « Nouveau tirage » ; la graine est notée dans `qc.tsv`).
  À la première visite, l'étape revue est celle qu'on regardait dans Examiner.
- **Clavier** (sans champ de saisie actif) : `V` enregistre « validé » et passe à la suivante ; `D` (à revoir) et
  `X` (rejeté) choisissent l'avis, `1`…`9` cochent les motifs du profil, `Entrée` enregistre et passe à la suivante ;
  `N` et `P` passent à la séance suivante ou précédente sans rien écrire.
- **Motifs** : ceux du profil ([profils.md](profils.md)), pour « à revoir » et « rejeté ».
- Chaque avis va dans le `desc-qc.json` de la séance et une ligne de `derivatives/guioxide/qc.tsv`
  ([donnees.md](donnees.md)) ; la colonne « Validation » du tableau des sessions suit.

## Gabarit commun aux onglets 1 à 4

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ guioxide │Examiner│Comparer│Cohorte│Simuler│ [jeu] / sub-X / ses-Y [AG] │ Sortie │ … │ Ouvrir │
├──────────────────────────────────────────────────────────────────────────────┤
│ Séances  › 1 Examen ✓masques ○contrôle › 2 Reconstruction ▶SVR 45 % … │ Réglages │ Lancer la suite │
├───────────────┬──────────────────────────────────────────┬───────────────────┤
│ Données de    │ Visualiseur                              │ Qualité /         │
│ l'étape       │ (barre d'outils + vues)                  │ paramètres /      │
│               │                                          │ « Valider → »     │
├───────────────┴──────────────────────────────────────────┴───────────────────┤
│ outil [version] · chemin des dérivées · tâches · mémoire GPU                 │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **En-tête** : espaces de travail (voir plus bas), fil d'Ariane (jeu, sujet, session ; contrastes au survol),
  âge gestationnel, pastille « Sortie : étude / test » (rappel permanent du répertoire de sortie ; clic → écran
  d'ouverture), bouton « Ouvrir un jeu BIDS ».
- **Barre d'étapes** (à la place des onglets et des anciennes fenêtres « Calculs » et « Suivi », voir
  [conception-visualiseur.md](conception-visualiseur.md)) : « Séances », puis une étape par écran, avec l'état déduit
  du contrat et les pastilles de ses calculs (✓ fait, ○ à faire, ▶ avancement et temps restant, ✗ échec). Un clic sur
  une pastille ouvre son menu : lancer ce calcul, lancer jusqu'ici (ce qui manque avant), voir le journal. À droite,
  « Réglages » (résolution, mouvement, piles utilisées, hémisphère, pas) et « Lancer la suite » (tout ce qui manque,
  dans l'ordre), qui devient « Arrêter » pendant un calcul. Un écran dont l'étape n'est pas faite reste accessible et
  affiche ce qui manque.
- **Barre de pied** : provenance — outil et version (lus dans `dataset_description.json` de
  la dérivée), chemin des dérivées affichées, calcul en cours et temps restant ; « Journal » ouvre en tiroir, au bas de
  la fenêtre, la sortie de l'outil de chaque étape lancée.
- **Panneaux latéraux** de largeur réglable (jusqu'à 340 à 480 px selon l'écran), sans repli : la fenêtre accepte 900 × 600, mais
  les écrans à deux panneaux sont faits pour 1400 px de large ou plus. Le repli en tiroirs sous ~1100 px, prévu à
  la conception, n'est pas codé.
- **Raccourcis** : la touche `?` (ou le bouton « ? » de l'en-tête) ouvre la liste des touches et des gestes :
  partout, vue en coupe, vue 3D, Cohorte. Les listes des vues sont celles du code (`coupe::GESTES`,
  `vue3d::GESTES`).

## 0 · Ouverture

**État vide**

- Zone de dépôt : on y glisse un dossier ; un clic ouvre le sélecteur natif.
- Si le dossier n'est pas une racine BIDS, remonter jusqu'au parent qui contient
  `dataset_description.json` ; sinon, message d'erreur explicite.
- Liste des jeux récents (stockée dans les préférences), avec badge « étude » ou « test ».

**Jeu chargé**

- Colonne gauche : nom du jeu, chemin, version BIDS, nombre de sujets/sessions, dérivées
  trouvées, avertissements de validation ; filtres (contraste, « non terminé seulement »).
- Centre : tableau sujets × sessions — AG, contrastes disponibles, 4 pastilles d'état ; tri,
  recherche, sélection d'une ligne.
- Colonne droite : **répertoire de sortie**, deux choix exclusifs :
  1. *Étude — dérivées BIDS* (proposé par défaut) : `racine/derivatives/<pipeline>/` ;
  2. *Dossier de sortie à part* : chemin saisi ou parcouru ; options « partir des dérivées
     de l'étude » et « garder une arborescence BIDS ».
  Les états du tableau sont recalculés quand on change de sortie.
- Bouton « Ouvrir sub-X / ses-Y → » : onglet 1.

**Essais**

Pour comparer des réglages (s2s contre s2v, une autre résolution) ou des entrées (un masque fait à la main)
sans toucher aux résultats de l'étude.

- Menu d'un calcul de la barre d'étapes → « Lancer comme essai… » : réglages préremplis par ceux de
  l'étude et modifiables, liste des entrées (les fichiers affichés, avec leur origine), étiquette proposée
  d'après les réglages. Un seul calcul à la fois, comme pour l'étude.
- Les entrées sont celles qu'on voit : pour partir d'un autre essai ou d'un fichier ajouté, l'afficher
  d'abord.
- À la fin, un essai réussi est affiché ; en échec, son journal est dans la fenêtre « Essais ».
- En-tête (quand la séance a des essais) : sélecteur « Affiché : étude / Essai <date> », dont la liste se termine
  par « Gérer les essais (n)… ».
  Changer d'essai garde le curseur ; les couches de l'essai portent la mention « essai », le reste vient
  de l'étude, et la barre de pied nomme l'essai affiché.
- Fenêtre « Essais » : date, calcul, statut, étiquette modifiable, commande et version, journal dépliable,
  « Promouvoir… » (copie dans l'étude après confirmation ; l'ancien résultat devient un essai) et
  « Supprimer… » (après confirmation).
- `guioxide <jeu> --essai <dossier>` ouvre la séance avec cet essai affiché.

**Fichiers ajoutés et jeu libre**

Pour tester un algorithme, on ajoute des fichiers à la main, sans les copier ni les renommer.

- Ce qu'on dépose décide de ce qui se passe :
  - des piles seules, rien d'ouvert : nouvelle séance (comme avant) ;
  - un dossier de `medx ulf`, une racine BIDS, ou un dossier d'un jeu BIDS sans séance choisie : il est ouvert ;
  - un dossier de séance Spinloop importée (`manifest.json`, `acq-NN_<slug>/raw.h5`) : fenêtre « Séance Spinloop »,
    qui lance `medx ulf` sur la séance telle quelle et ouvre la sortie dans le profil ULF quand elle est prête ;
  - tout le reste (fichiers de tout type, dossier d'essai) : ajouté à la séance choisie, ou, si rien
    n'est ouvert, un **jeu libre** en mémoire.
- Un dossier est parcouru sur 4 niveaux ; un dossier de run de gyroxide compte pour un seul run.
- Fenêtre « Fichiers ajoutés » (bouton « Ajouts (n) » de l'en-tête, ou « Voir la liste ») :
  une ligne par fichier avec son rôle (deviné, modifiable), la pile d'un masque, une étiquette d'essai
  et « Retirer ». Quand plusieurs fichiers ont le même rôle, un bouton radio choisit celui qu'affichent
  les vues ; les autres restent dans la liste.
- La liste d'une séance BIDS est écrite dans `derivatives/guioxide/…_desc-ajouts.json`
  (voir [Contrat de données](donnees.md#fichiers-ajoutés-à-la-main)).
- Jeu libre : rien n'est écrit, pas de calcul ni de validation ; « Rouvrir le dernier jeu libre » sur
  l'écran vide le retrouve.
- En ligne de commande : `guioxide <fichiers ou dossiers…>` ouvre un jeu libre (sauf des piles seules),
  `guioxide <jeu BIDS> --ajouter <chemin>` ajoute à la première séance.

## 1 · Examen

- **Gauche** : piles `T2w` de la session (une ligne par fichier) : plan des coupes **dans le repère
  du scanner**, déduit de l'affine (axial / coronal / sagittal ; pas le plan anatomique du fœtus), nombre de coupes, résolution, score qualité
  (part de coupes conservées), badge si à revoir.
- **Centre** : la pile sélectionnée dans son plan natif ; curseur de coupe ; bande de
  vignettes des coupes, coupes signalées encadrées ; modes « pile », « mosaïque »,
  « comparer 2 piles » ; fenêtrage automatique.
- **Droite** : synthèse (piles utilisables, coupes exclues), histogramme du score par coupe
  avec seuil, masque `fetalbet` superposable, note de l'opérateur, « Valider → ».
- Source : piles brutes, masques `medx-fetalbet`, `*_slicequality.tsv`.

## 2 · Reconstruction

- **Sous-étapes** en tête : 2a masque, 2b reconstruction et mouvement, 2c segmentation. Chaque
  sous-étape a son état et ses paramètres (lus dans le `.json` voisin).
- **Gauche** : couches (volume, contour du masque, segmentation, pile source projetée) avec
  opacité ; table des étiquettes (couleur, nom, volume en cm³ calculé à l'affichage).
- **Centre** : vue triplanaire 2×2 (axial, coronal, sagittal + courbe de mouvement) ; curseur
  lié ; disposition 1×3 possible.
- **Courbe de mouvement** : par coupe, translation (mm) et rotation (°) tirées de
  `desc-svr_motion.tsv` ; coupes exclues surlignées ; sélection d'une pile.
- **Droite** : paramètres de la sous-étape, export NIfTI, « Valider → ».

## 3 · Surfaces

- **Gauche** : maillages trouvés (blanche, piale, médiane, par hémisphère) avec visibilité et
  couleur ; superposition 2D : contours des maillages, ou segmentation source, ou rien.
- **Centre** : trois coupes (contours = intersection maillage/plan) + grande vue 3D ;
  barre de vues commune aux écrans 3D (Latérale G, Latérale D, Dorsale, Recadrer ; la vue
  médiale d'un hémisphère est la latérale de l'autre côté) ; curseur 2D ↔ 3D lié (clic sur un sommet
  → curseur monde ; déplacement du curseur → marqueur sur la surface) ; double-clic ou R : recadrer ; piale en verre (la
  blanche se voit au travers) ; plan de coupe sagittal, coronal ou axial, qui passe par le curseur,
  côté gardé inversable (l'intérieur ouvert est assombri) ; entaille (le huitième entre le
  curseur et l'œil est retiré ; les trois faces ouvertes montrent le volume reconstruit avec le
  contraste des coupes, et suivent le curseur) ; légende du champ dans la vue ; capture d'écran.
- **Droite** : coloration (courbure, profondeur sulcale, épaisseur, puits sulcaux et bassins, lobes de multi-BOUNTI, uni), la barre de
  couleur étant la légende de la vue 3D ;
  relief tiré de `sulc`, quelle que soit la coloration : ombre des sillons et courbes de niveau
  (8 niveaux entre les 2e et 98e centiles ; `sulc` n'est pas en mm) ;
  contrôle du maillage (sommets, faces, caractéristique d'Euler, auto-intersections, aire,
  indice de gyrification, distance à la segmentation), lu dans `desc-surfqc.tsv`.

## Tableau (Examiner)

Après les étapes, l'onglet **Tableau** montre 1 à 6 vues 3D des surfaces du sujet choisi, une séance par vue,
séances triées par âge (réparties de la première à la dernière). Les vues sont liées : caméra (cadrée sur toutes les
surfaces à la fois, pour comparer les tailles), plan de coupe, curseur monde, échelle de couleur de chaque champ.
Le **curseur d'âge** décale toutes les vues ensemble le long des séances. Clic sur le titre d'une vue : ses réglages
(séance, blanche/piale, hémisphère, coloration) passent dans le panneau de gauche ; « appliquer à toutes les vues ».
`guioxide <jeu> --session <texte> --onglet tableau` l'ouvre directement. C'est le cadre des tableaux de contrôle
qualité et de neurosciences.

**Contrôle qualité** (E163). Chaque vue peut aussi montrer :

- deux couleurs calculées à la volée : l'**angle minimal des triangles** voisins de chaque sommet, et la **distance à
  l'autre surface** du même hémisphère (piale ↔ blanche, au plus proche sommet) ; palette d'alerte de 0 à deux fois
  le seuil du profil, le seuil au milieu (rouge en dessous) ;
- les **tétraèdres** de `gyroxide mesh` (`desc-tetgen_tet.vtu`), colorés par **jacobien normalisé** (« scaled
  Jacobian », rapporté à l'orientation majoritaire : ≤ 0 = retourné), coupés en escalier par le plan commun, ou
  seulement ceux **hors seuil** (case de la barre).

Le panneau de droite contrôle la séance de la vue choisie : pour chaque piale, blanche et maillage tétraédrique, la
caractéristique d'Euler, la part de triangles aplatis, la part de sommets de la piale en contact avec la blanche, les
tétraèdres retournés et la part de jacobiens faibles, chacun jugé par les seuils de la table `[controle]` du profil
(✓ ou ⚠), avec son histogramme (seuil en trait). Les éléments hors seuil sont listés, les pires d'abord : un clic place
le curseur sur l'élément et y porte la caméra de toutes les vues. En bas, l'avis de l'étape Surfaces (et de la
Simulation s'il y a des tétraèdres) : un premier avis reçoit le constat automatique (indicateurs hors seuil) comme note,
qu'on garde ou corrige ; il est écrit dans `desc-qc.json` et `qc.tsv` comme ailleurs. Rien d'autre n'est écrit : ces
indicateurs sont recalculés à chaque ouverture.

**Neurosciences** (E164). Les couches du contrat 1.2 ([donnees.md](donnees.md), section 4 ter) s'ajoutent aux
couleurs et aux tétraèdres ; guioxide les lit et les échantillonne, il ne les calcule pas :

- **courbures principales** k1 et k2 (`k1.shape.gii`, `k2.shape.gii`), palette divergente ;
- **expansion** et **déplacement depuis la séance précédente** (dans l'ordre des âges) : le log du jacobien
  (`desc-logjac`, > 0 : croissance) et la norme du déplacement (`desc-disp_xfm`) sont lus, par interpolation
  trilinéaire, aux sommets de la surface de la séance ; rien hors de la grille ou du cerveau ;
- des **glyphes** sur un sommet sur n (environ 3 000 par surface, décollés de 0,4 mm le long de la normale) :
  l'**orientation des plis** sur la blanche (direction principale de plus petite courbure en valeur absolue, tirée de
  `desc-{k1,k2}_curvdir`), ou la **direction du déplacement** sur la première surface montrée ;
- pour les tétraèdres, la source « simulation » (dernier pas du dernier run, `run-*/…_desc-sim_step-<n>_tet.vtu`) et
  une couleur par tétraèdre : contrainte (von Mises de `stress`), déplacement, croissance imposée (`growth`) ou det F
  (`jacobian`), entre bornes robustes (centiles 2–98 %) ; un champ absent donne des tétraèdres gris et le dit.

Tant que surfoxide et gyroxide n'écrivent pas ces couches, `scripts/adaptateur-maquette/adaptateur.py` (temporaire)
les écrit dans `derivatives/adaptateur-maquette/`, que guioxide lit en dernier recours.

## Esquisses (Examiner)

L'onglet **Esquisses** montre les séances du sujet choisi (les mêmes que le Tableau, triées par âge) dans la grammaire
des visualisations SIAM : fond sombre, contexte en verre, couleur par âge ou par étiquette. Trois esquisses :

- **anneaux de croissance** : les piales de toutes les séances superposées sur leur centre (sans recalage), colorées
  par âge ; la séance choisie (curseur, ◀ ▶) est opaque, les autres en verre ;
- **constellation** : les mêmes piales côte à côte, dans l'ordre des âges, à leur taille réelle ;
- **atlas éclaté** : chaque étiquette de la segmentation de la séance choisie en surface (« surface nets » lissée,
  pour l'affichage seulement), rangées côte à côte (tissus emboîtés) ou écartées du centre (régions d'un atlas),
  avec un curseur d'écartement.

« exporter la scène (.glb) » écrit la scène en glTF binaire (mètres, y vers le haut, couleurs par sommet, matériaux
opaque ou verre) dans `derivatives/guioxide/sub-X/ses-Y/anat/sub-X_ses-Y_desc-<esquisse>_scene.glb`.
`scripts/blender/rendu_glb.py` en fait une belle image (ou une orbite, `--tour N`) :

    blender --background --python scripts/blender/rendu_glb.py -- scene.glb image.png [--tour 120]

`guioxide <jeu> --session <texte> --onglet esquisses` ouvre l'onglet directement. Les coupes SVR qui se rangent
attendent les transformations de coupes de medoxide.

## Fiche (Examiner)

L'onglet **Fiche** résume la séance choisie sur une page :

- **volumes selon l'âge** : cortex, substance blanche, noyaux gris profonds, cervelet et vermis, ventricule latéral
  gauche, LCS externe, chacun sur sa courbe de croissance (bande du 5e au 95e centile, médiane) ; point plein : cette
  séance (vert dans la bande, rouge dehors) ; points creux : les autres séances du sujet ;
- **toutes les structures** : volume (cm³), place dans la bande, centile, z ;
- **qualité** : coupes exclues de la reconstruction, contrôle des surfaces, avis de l'opérateur, lus dans les fichiers
  des outils ; trois coupes de la segmentation sur le volume reconstruit.

Règles : ce qui n'est pas dans la séance s'écrit « non mesuré », jamais une valeur par défaut. Le centile n'est donné
que si les étiquettes sont exactement celles des courbes, si l'âge est un âge gestationnel et s'il est dans
l'intervalle des courbes (21 à 38 SA) ; sinon la fiche garde les volumes et dit ce qui manque. Le centile dépend de la
segmentation : pour un même âge, le volume cortical médian varie de plus de 40 % d'un protocole publié à l'autre.
Recherche seulement, pas d'usage clinique.

Les courbes s'installent une fois, avec `python3 scripts/courbes/bounti.py` (voir « Courbes de croissance » dans
[donnees.md](donnees.md)). « exporter en PDF » écrit une page A4, « en TSV » le tableau, à côté des autres fichiers de
guioxide. `guioxide <jeu> --session <texte> --onglet fiche` ouvre l'onglet directement.

## 4 · Simulation

- **Gauche** : runs de la session (`run-<label>`) avec état (`status.json`) ; paramètres du run
  sélectionné (lecture de `config.toml`).
- **Centre** : trois vues 3D synchronisées : état initial, pas courant, surface observée d'une
  session ultérieure du même sujet si elle existe ; frise temporelle (pas ↔ temps ↔ AG) avec
  lecture/pause ; barre de progression si le run est en cours.
- **Droite** : temps écoulé/restant, courbe de l'indice de gyrification simulé (et points
  observés), énergie, auto-contacts, distance simulé ↔ observé, fin du journal.
- Un run en cours est relu périodiquement (`status.json`, `sequence.tsv`) : les nouvelles
  surfaces apparaissent sans recharger.

## Interactions communes

Les mêmes dans toutes les vues de coupe ; le bouton `?` de chaque vue (en haut à droite, au survol) les affiche sur la vue ; un clic dans la vue ou Échap les referme.

| Action | Effet |
|---|---|
| Clic, glisser | place le curseur monde (toutes les vues suivent) |
| Molette, ↑ ↓, PageUp PageDown | coupe suivante / précédente |
| Pincer, Cmd + molette, `+` `−` | zoom |
| Maj + glisser, bouton du milieu | déplacer l'image |
| Option + glisser, bouton droit | contraste (horizontal : largeur, vertical : niveau) |
| Double-clic, `R` | recadrer la vue |
| `A` | contraste automatique |
| `F` | agrandir la vue survolée (vues triplanaires, vue 3D de l'onglet Surfaces) ou revenir à la disposition de départ |
| `O` | montrer ou cacher la superposition (masque, segmentation) |
| `C` | superposition pleine ou en contour |
| Glisser en 3D | rotation ; Maj + glisser : translation |
| `1`…`4` | changer d'étape |
| `Ctrl/Cmd + 1`…`4` | changer d'espace de travail |
| `Ctrl/Cmd + O` | ouvrir un jeu BIDS |

Annotations aux coins de chaque vue : plan en haut à gauche ; valeur sous la souris (et étiquette) et numéro de coupe
en bas à gauche ; fenêtre (niveau N, largeur L) et zoom en bas à droite.

## Apparence

Coupes en **convention radiologique** (droite de la patiente à gauche de l'écran), lettres
d'orientation (R/L, A/P, S/I) sur les bords de chaque vue.


Thème sombre (lecture d'images) : fond `#111316`, panneaux `#181B20`, texte `#E6E8EB`, texte
secondaire `#9AA1AB`, accent rouille `#E07B39`, état « terminé » bleu `#7FB3E6`. Les états ne
reposent jamais sur la couleur seule (icône ou libellé). Polices : IBM Plex Sans et IBM Plex
Mono (licence OFL, embarquées dans le binaire).
