//! Tableau : plusieurs vues 3D liées des surfaces d'un même sujet, une séance (ou une surface, un champ) par vue.
//!
//! Les vues partagent la caméra (si liée), le plan de coupe, le curseur monde et l'échelle de couleur de chaque champ
//! (si commune) ; le curseur d'âge décale toutes les vues ensemble le long des séances, triées par âge. C'est le cadre
//! des tableaux de contrôle qualité et de neurosciences (plan d'implémentation, E161).
//!
//! Contrôle qualité (E163) : couleurs calculées à la volée (angle minimal des triangles, distance à l'autre surface),
//! vue des tétraèdres de `gyroxide mesh` colorés par jacobien normalisé, et panneau des indicateurs de la séance de la
//! vue choisie, jugés par les seuils du profil, avec les éléments hors seuil cliquables et l'avis écrit dans `qc.tsv`.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{RichText, Ui, Vec2};
use egui_wgpu::RenderState;
use guioxide_bids::{CheminsSession, Etape};
use guioxide_data::qualite::{angles_minimaux, distances_plus_proches, jacobiens_normalises, minimum_par_sommet};
use guioxide_data::{Maillage, MaillageVolumique};
use guioxide_geom::PointMonde;
use guioxide_profil::SeuilsControle;
use guioxide_view::geometrie3d::{PlanCoupe, Tetraedres};
use guioxide_view::palettes::{Palette, bornes, colorer_palette, echelle};
use guioxide_view::theme;
use guioxide_view::vue3d::{Camera, Legende, Objet3d, Rendu3d, Vue3d, VuePredefinie};

use crate::controle::{Famille, Mesure, constat, mesurer_surface, mesurer_tetras};
use crate::etapes::{Base, Statut};
use crate::surfaces::{Coloration, OPACITE_VERRE, TYPES, controle_coupe, plan_de_coupe};

/// Une séance du sujet, telle que le tableau la montre.
pub struct SeanceTableau {
    /// `ses-03`, ou le sujet s'il n'a pas de niveau session.
    pub libelle: String,
    /// Âge mis en forme avec l'unité du profil.
    pub age: Option<String>,
    pub chemins: CheminsSession,
}

/// Surfaces montrées par une vue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoixSurfaces {
    Blanche,
    Piale,
    Les2,
    /// Maillage tétraédrique de la séance (`gyroxide mesh`), coloré par jacobien normalisé.
    Tetras,
}

impl ChoixSurfaces {
    const TOUS: [ChoixSurfaces; 4] = [
        ChoixSurfaces::Blanche,
        ChoixSurfaces::Piale,
        ChoixSurfaces::Les2,
        ChoixSurfaces::Tetras,
    ];

    fn noms(self) -> &'static [&'static str] {
        match self {
            ChoixSurfaces::Blanche => &["white"],
            ChoixSurfaces::Piale => &["pial"],
            ChoixSurfaces::Les2 => &["white", "pial"],
            ChoixSurfaces::Tetras => &[],
        }
    }

    fn libelle(self) -> &'static str {
        match self {
            ChoixSurfaces::Blanche => "blanche",
            ChoixSurfaces::Piale => "piale",
            ChoixSurfaces::Les2 => "blanche + piale",
            ChoixSurfaces::Tetras => "tétraèdres",
        }
    }
}

/// Couleur d'une vue : un champ lu (courbure…), ou un indicateur de contrôle calculé à la volée.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Couleur {
    Champ(Coloration),
    /// Angle minimal des triangles voisins de chaque sommet (°).
    AngleMin,
    /// Distance de chaque sommet au plus proche sommet de l'autre surface du même hémisphère (mm).
    Contacts,
}

impl Couleur {
    const TOUTES: [Couleur; 6] = [
        Couleur::Champ(Coloration::Uni),
        Couleur::Champ(Coloration::Courbure),
        Couleur::Champ(Coloration::Profondeur),
        Couleur::Champ(Coloration::Epaisseur),
        Couleur::AngleMin,
        Couleur::Contacts,
    ];

    fn libelle(self) -> &'static str {
        match self {
            Couleur::Champ(c) => c.libelle(),
            Couleur::AngleMin => "angle minimal des triangles (°)",
            Couleur::Contacts => "distance à l'autre surface (mm)",
        }
    }

    /// Champ lu, et palette divergente ou non.
    fn champ(self) -> Option<(&'static str, bool)> {
        match self {
            Couleur::Champ(c) => c.champ(),
            _ => None,
        }
    }

    fn divergente(self) -> bool {
        self.champ().is_some_and(|(_, d)| d)
    }

    /// Palette : celle du champ, ou l'alerte (rouge pour les valeurs basses) pour les indicateurs de contrôle.
    fn palette(self) -> Palette {
        match self {
            Couleur::Champ(_) => Palette::de(self.divergente()),
            Couleur::AngleMin | Couleur::Contacts => Palette::Alerte,
        }
    }

    /// Bornes fixes des indicateurs de contrôle : de 0 à deux fois le seuil du profil, qui tombe au milieu de la
    /// palette d'alerte (rouge sous le seuil, vert à deux fois le seuil et au-delà).
    fn bornes_fixes(self, seuils: &SeuilsControle) -> Option<(f32, f32)> {
        match self {
            Couleur::Champ(_) => None,
            Couleur::AngleMin => Some((0.0, 2.0 * seuils.angle_min_deg)),
            Couleur::Contacts => Some((0.0, 2.0 * seuils.distance_min_mm)),
        }
    }
}

/// Maillage tétraédrique lu, avec ses jacobiens normalisés et une couleur par tétraèdre.
struct TetrasControles {
    tetraedres: Tetraedres,
    jacobiens: Vec<f32>,
    couleurs: Vec<[u8; 3]>,
}

/// Bornes de la palette des jacobiens normalisés : de 0 à deux fois le seuil du profil (le seuil au milieu).
fn bornes_jacobien(seuils: &SeuilsControle) -> (f32, f32) {
    (0.0, (2.0 * seuils.jacobien_min).clamp(0.05, 1.0))
}

/// Distance de la caméra à un élément montré depuis la liste du contrôle (mm).
const DISTANCE_ELEMENT: f32 = 40.0;

/// Hémisphères montrés par une vue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoixHemi {
    Gauche,
    Droite,
    Les2,
}

impl ChoixHemi {
    const TOUS: [ChoixHemi; 3] = [ChoixHemi::Gauche, ChoixHemi::Droite, ChoixHemi::Les2];

    fn hemis(self) -> &'static [&'static str] {
        match self {
            ChoixHemi::Gauche => &["L"],
            ChoixHemi::Droite => &["R"],
            ChoixHemi::Les2 => &["L", "R"],
        }
    }

    fn libelle(self) -> &'static str {
        match self {
            ChoixHemi::Gauche => "gauche",
            ChoixHemi::Droite => "droite",
            ChoixHemi::Les2 => "les deux",
        }
    }
}

/// Une vue du tableau : quelle séance, quelles surfaces, quel champ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Case {
    /// Indice dans les séances triées par âge, avant le décalage du curseur d'âge.
    pub seance: usize,
    pub surfaces: ChoixSurfaces,
    pub hemi: ChoixHemi,
    pub coloration: Couleur,
}

/// Une surface lue d'une vue : maillage, champ par sommet s'il est lu et de la bonne taille, type (`white`, `pial`).
type Morceau = (Arc<Maillage>, Option<Arc<Vec<f32>>>, &'static str);

/// Couleurs déjà calculées : (maillage, champ, borne basse, borne haute).
type CleCouleurs = (usize, usize, u32, u32);

/// Bord de tétraèdres affiché : maillage lu, plan de coupe, seuil des seuls tétraèdres hors seuil.
type CleBord = (usize, Option<[u32; 4]>, Option<u32>);

/// Maillage du bord et couleurs par sommet.
type Bord = (Arc<Maillage>, Arc<Vec<[u8; 3]>>);

/// Nombres de vues proposés.
const NOMBRES: [usize; 5] = [1, 2, 3, 4, 6];

pub struct Tableau {
    cases: Vec<Case>,
    vues: Vec<Vue3d>,
    /// Vue dont les réglages sont dans le panneau de gauche.
    choisie: usize,
    /// Nombre de vues demandé dans le panneau, appliqué à l'image suivante (les objets de l'image sont déjà faits).
    demande: Option<usize>,
    /// Décalage commun des séances (curseur d'âge).
    decalage: i64,
    lier_camera: bool,
    camera: Option<Camera>,
    /// Dernier cadrage automatique de la caméra liée : maillages et aspect cadrés, caméra obtenue.
    cadrage: Option<(Vec<usize>, u32, Camera)>,
    echelle_commune: bool,
    piale_en_verre: bool,
    coupe: Option<usize>,
    coupe_position: f32,
    coupe_inverse: bool,
    /// Nombre de séances pour lequel les vues ont été réparties (nouvelle répartition s'il change).
    reparti: Option<usize>,
    /// Bornes robustes de chaque champ lu (par adresse), et couleurs par (maillage, champ, échelle).
    bornes: BTreeMap<usize, (f32, f32)>,
    couleurs: BTreeMap<CleCouleurs, Arc<Vec<[u8; 3]>>>,
    unies: BTreeMap<[u8; 3], Arc<Vec<[u8; 3]>>>,
    /// Indicateurs par sommet calculés : (maillage, indicateur, autre surface) → valeurs.
    indicateurs: BTreeMap<(usize, u8, usize), Arc<Vec<f32>>>,
    /// Maillages tétraédriques contrôlés, par adresse du maillage lu et bornes de couleur.
    tetras: BTreeMap<(usize, [u32; 2]), Arc<TetrasControles>>,
    /// Bords des tétraèdres affichés : (maillage lu, plan de coupe) → maillage et couleurs.
    bords: BTreeMap<CleBord, Bord>,
    /// Vues des tétraèdres : seulement ceux sous le seuil de jacobien du profil (sans coupe : on les voit tous).
    tetras_hors_seuil: bool,
    /// Indicateurs de la séance de la vue choisie : maillages lus et seuils dont ils viennent.
    rapport: Option<(Vec<usize>, SeuilsControle, Vec<Mesure>)>,
}

impl Default for Tableau {
    fn default() -> Self {
        Tableau {
            cases: Vec::new(),
            vues: Vec::new(),
            choisie: 0,
            demande: None,
            decalage: 0,
            lier_camera: true,
            camera: None,
            cadrage: None,
            echelle_commune: true,
            piale_en_verre: false,
            coupe: None,
            coupe_position: 0.5,
            coupe_inverse: false,
            reparti: None,
            bornes: BTreeMap::new(),
            couleurs: BTreeMap::new(),
            unies: BTreeMap::new(),
            indicateurs: BTreeMap::new(),
            tetras: BTreeMap::new(),
            bords: BTreeMap::new(),
            tetras_hors_seuil: false,
            rapport: None,
        }
    }
}

/// `n` vues réparties sur `seances` séances, de la première à la dernière.
pub fn repartir(n: usize, seances: usize) -> Vec<usize> {
    if seances == 0 {
        return vec![0; n];
    }
    if n <= 1 {
        return vec![seances - 1; n];
    }
    (0..n)
        .map(|k| ((k * (seances - 1)) as f64 / (n - 1) as f64).round() as usize)
        .collect()
}

/// Séance effective d'une vue : son indice décalé par le curseur d'âge, borné aux séances existantes.
pub fn seance_effective(seance: usize, decalage: i64, seances: usize) -> usize {
    (seance as i64 + decalage).clamp(0, seances.saturating_sub(1) as i64) as usize
}

/// Bornes du décalage : ce qui garde au moins une vue sur une séance différente aux deux bouts.
fn bornes_decalage(cases: &[Case], seances: usize) -> (i64, i64) {
    let min = cases.iter().map(|c| c.seance).min().unwrap_or(0) as i64;
    let max = cases.iter().map(|c| c.seance).max().unwrap_or(0) as i64;
    (-max, seances.saturating_sub(1) as i64 - min)
}

impl Tableau {
    fn ajuster(&mut self, n: usize, seances: usize) {
        let positions = repartir(n, seances);
        let modele = self.cases.first().copied().unwrap_or(Case {
            seance: 0,
            surfaces: ChoixSurfaces::Les2,
            hemi: ChoixHemi::Les2,
            coloration: Couleur::Champ(Coloration::Uni),
        });
        self.cases = positions
            .into_iter()
            .enumerate()
            .map(|(k, seance)| Case {
                seance,
                ..self.cases.get(k).copied().unwrap_or(modele)
            })
            .collect();
        self.vues.resize_with(n, Vue3d::default);
        // Autre disposition : autre aspect des vues, la caméra commune est recadrée.
        self.vues.iter_mut().for_each(Vue3d::recadrer);
        self.camera = None;
        self.choisie = self.choisie.min(n - 1);
        self.decalage = 0;
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        seances: &[SeanceTableau],
        seuils: &SeuilsControle,
        rendu: Option<&RenderState>,
        curseur: &mut PointMonde,
    ) {
        if self.reparti != Some(seances.len()) {
            let n = if self.cases.is_empty() {
                4.min(seances.len().max(1))
            } else {
                self.cases.len()
            };
            self.ajuster(n, seances.len());
            self.reparti = Some(seances.len());
        }
        if let Some(n) = self.demande.take() {
            self.ajuster(n, seances.len());
        }
        let (dmin, dmax) = bornes_decalage(&self.cases, seances.len());
        self.decalage = self.decalage.clamp(dmin, dmax);

        // Objets de chaque vue, et légendes.
        let mut champs: Vec<Vec<Morceau>> = Vec::new();
        let mut tetras_vues: Vec<Vec<Arc<TetrasControles>>> = Vec::new();
        let mut attente = Vec::new();
        for case in self.cases.clone() {
            let mut liste = Vec::new();
            let mut tetras = Vec::new();
            let mut en_cours = false;
            if let Some(s) = seances.get(seance_effective(case.seance, self.decalage, seances.len())) {
                for &hemi in case.hemi.hemis() {
                    if case.surfaces == ChoixSurfaces::Tetras {
                        match base.volumique(&s.chemins.maillage(hemi)) {
                            Statut::Pret(m) => tetras.push(self.tetras_controles(&m, seuils)),
                            Statut::EnCours => en_cours = true,
                            _ => {}
                        }
                        continue;
                    }
                    let champ = case
                        .coloration
                        .champ()
                        .map(|(nom, _)| base.champ(&s.chemins.champ(nom, Some(hemi))));
                    for &nom in case.surfaces.noms() {
                        match base.surface(&s.chemins.surface(nom, Some(hemi))) {
                            Statut::Pret(m) => {
                                let c = match case.coloration {
                                    Couleur::Champ(_) => champ
                                        .as_ref()
                                        .and_then(Statut::pret)
                                        .filter(|c| c.len() == m.sommets.len())
                                        .cloned(),
                                    Couleur::AngleMin => Some(
                                        self.indicateurs
                                            .entry((Arc::as_ptr(&m) as usize, 0, 0))
                                            .or_insert_with(|| Arc::new(minimum_par_sommet(&m, &angles_minimaux(&m))))
                                            .clone(),
                                    ),
                                    Couleur::Contacts => {
                                        let autre = if nom == "pial" { "white" } else { "pial" };
                                        match base.surface(&s.chemins.surface(autre, Some(hemi))) {
                                            Statut::Pret(a) => Some(
                                                self.indicateurs
                                                    .entry((Arc::as_ptr(&m) as usize, 1, Arc::as_ptr(&a) as usize))
                                                    .or_insert_with(|| {
                                                        Arc::new(distances_plus_proches(&m.sommets, &a.sommets))
                                                    })
                                                    .clone(),
                                            ),
                                            Statut::EnCours => {
                                                en_cours = true;
                                                None
                                            }
                                            _ => None,
                                        }
                                    }
                                };
                                liste.push((m, c, nom));
                            }
                            Statut::EnCours => en_cours = true,
                            _ => {}
                        }
                    }
                }
            }
            champs.push(liste);
            tetras_vues.push(tetras);
            attente.push(en_cours);
        }
        if self.indicateurs.len() > 64 {
            self.indicateurs.clear();
        }
        // Bornes des champs : par vue, ou communes aux vues qui montrent le même champ.
        for liste in &champs {
            for (_, c, _) in liste {
                if let Some(c) = c {
                    self.bornes.entry(Arc::as_ptr(c) as usize).or_insert_with(|| bornes(c));
                }
            }
        }
        let bornes_de = |liste: &[Morceau], b: &BTreeMap<usize, (f32, f32)>| {
            liste
                .iter()
                .filter_map(|(_, c, _)| c.as_ref().and_then(|c| b.get(&(Arc::as_ptr(c) as usize))))
                .fold(None, |acc: Option<(f32, f32)>, &(a, z)| {
                    Some(acc.map_or((a, z), |(x, y)| (x.min(a), y.max(z))))
                })
        };
        let mut communes: BTreeMap<Couleur, (f32, f32)> = BTreeMap::new();
        if self.echelle_commune {
            for (case, liste) in self.cases.iter().zip(&champs) {
                if let Some(b) = bornes_de(liste, &self.bornes) {
                    communes
                        .entry(case.coloration)
                        .and_modify(|(x, y)| (*x, *y) = (x.min(b.0), y.max(b.1)))
                        .or_insert(b);
                }
            }
        }
        if self.couleurs.len() > 256 {
            self.couleurs.clear();
        }
        let mut objets: Vec<Vec<Objet3d>> = Vec::new();
        for (k, (case, liste)) in self.cases.iter().zip(&champs).enumerate() {
            let divergent = case.coloration.divergente();
            let b = case.coloration.bornes_fixes(seuils).or_else(|| {
                communes
                    .get(&case.coloration)
                    .copied()
                    .or_else(|| bornes_de(liste, &self.bornes))
                    .map(|b| echelle(b, divergent))
            });
            let mut vue = Vec::new();
            for (m, c, nom) in liste {
                let couleurs = match (c, b) {
                    (Some(c), Some((bas, haut))) => self
                        .couleurs
                        .entry((
                            Arc::as_ptr(m) as usize,
                            Arc::as_ptr(c) as usize,
                            bas.to_bits(),
                            haut.to_bits(),
                        ))
                        .or_insert_with(|| Arc::new(colorer_palette(c, (bas, haut), case.coloration.palette())))
                        .clone(),
                    _ => {
                        let couleur = TYPES.iter().find(|t| t.0 == *nom).map_or([200; 3], |t| t.2);
                        self.unies
                            .entry(couleur)
                            .or_insert_with(|| Arc::new(vec![couleur]))
                            .clone()
                    }
                };
                let objet = Objet3d::new(m.clone(), couleurs);
                vue.push(
                    if self.piale_en_verre && *nom == "pial" && case.surfaces == ChoixSurfaces::Les2 {
                        objet.en_verre(OPACITE_VERRE)
                    } else {
                        objet
                    },
                );
            }
            self.vues[k].legende = if case.surfaces == ChoixSurfaces::Tetras {
                (!tetras_vues[k].is_empty()).then(|| Legende {
                    titre: "jacobien normalisé des tétraèdres".to_owned(),
                    bornes: bornes_jacobien(seuils),
                    palette: Palette::Alerte,
                })
            } else {
                b.filter(|_| liste.iter().any(|(_, c, _)| c.is_some()))
                    .map(|bornes| Legende {
                        titre: case.coloration.libelle().to_owned(),
                        bornes,
                        palette: case.coloration.palette(),
                    })
            };
            objets.push(vue);
        }
        // Plan de coupe commun : boîte des surfaces et des tétraèdres (ceux-ci par leur seule boîte, avant la coupe).
        let mut boites: Vec<Objet3d> = objets.iter().flatten().cloned().collect();
        for t in tetras_vues.iter().flatten() {
            boites.push(Objet3d::new(
                Arc::new(boite(&t.tetraedres.sommets)),
                Arc::new(vec![[0; 3]]),
            ));
        }
        let plan = self
            .coupe
            .and_then(|axe| plan_de_coupe(&boites, axe, self.coupe_position, self.coupe_inverse));
        // Tétraèdres : coupés « en escalier » (éléments entiers, pas tranchés par le plan du rendu), ou seulement ceux
        // sous le seuil, entiers.
        if self.bords.len() > 16 {
            self.bords.clear();
        }
        let filtre = self.tetras_hors_seuil.then_some(seuils.jacobien_min);
        for (vue, tetras) in objets.iter_mut().zip(&tetras_vues) {
            for t in tetras {
                let cle = (
                    Arc::as_ptr(t) as usize,
                    plan.filter(|_| filtre.is_none()).map(cle_plan),
                    filtre.map(f32::to_bits),
                );
                let (m, c) = self
                    .bords
                    .entry(cle)
                    .or_insert_with(|| {
                        let bord = match (filtre, &plan) {
                            (Some(seuil), _) => t.tetraedres.bord(|k| t.jacobiens[k] < seuil),
                            (None, Some(p)) => t.tetraedres.coupe(p),
                            (None, None) => t.tetraedres.bord(|_| true),
                        };
                        let couleurs = bord.couleurs(&t.couleurs);
                        (Arc::new(bord.maillage), Arc::new(couleurs))
                    })
                    .clone();
                let mut objet = Objet3d::new(m, c);
                objet.coupe = false;
                vue.push(objet);
            }
        }
        let tous: Vec<Objet3d> = objets.iter().flatten().cloned().collect();

        self.panneau(ui, seances, (dmin, dmax));
        if let Some(p) = self.panneau_controle(ui, base, seances, seuils) {
            self.montrer(p, curseur);
        }
        egui::CentralPanel::default().show(ui, |ui| {
            let zone = ui.available_rect_before_wrap();
            let barre = egui::Rect::from_min_max(zone.min, egui::pos2(zone.right(), zone.top() + 26.0));
            let mut enfant = ui.new_child(egui::UiBuilder::new().max_rect(barre));
            enfant.horizontal(|ui| {
                for (vue, nom, gauche) in [
                    (VuePredefinie::Laterale, "latérale G", true),
                    (VuePredefinie::Laterale, "latérale D", false),
                    (VuePredefinie::Dorsale, "dorsale", true),
                ] {
                    if ui.button(nom).clicked() {
                        for v in &mut self.vues {
                            if let Some(c) = &mut v.camera {
                                c.regarder(vue, gauche);
                            }
                        }
                        if let Some(c) = &mut self.camera {
                            c.regarder(vue, gauche);
                        }
                    }
                }
                if ui.button("recadrer").clicked() {
                    self.vues.iter_mut().for_each(Vue3d::recadrer);
                    self.camera = None;
                }
                ui.separator();
                ui.checkbox(&mut self.piale_en_verre, "piale en verre")
                    .on_hover_text("Dans les vues « blanche + piale » : la blanche se voit au travers");
                if self.cases.iter().any(|c| c.surfaces == ChoixSurfaces::Tetras) {
                    ui.checkbox(&mut self.tetras_hors_seuil, "hors seuil seuls").on_hover_text(
                        "Vues des tétraèdres : seulement ceux dont le jacobien normalisé est sous le seuil du profil",
                    );
                }
                ui.separator();
                controle_coupe(
                    ui,
                    "tableau_coupe",
                    &mut self.coupe,
                    &mut self.coupe_position,
                    &mut self.coupe_inverse,
                );
            });
            let grille = egui::Rect::from_min_max(egui::pos2(zone.left(), barre.bottom() + 2.0), zone.max);
            let n = objets.len();
            let colonnes = match n {
                1 => 1,
                2 | 4 => 2,
                _ => 3,
            };
            let lignes = n.div_ceil(colonnes);
            let taille = Vec2::new(
                (grille.width() - 2.0 * (colonnes - 1) as f32) / colonnes as f32,
                (grille.height() - 2.0 * (lignes - 1) as f32) / lignes as f32,
            );
            // Caméra liée : cadrée sur toutes les vues à la fois (la plus grande surface tient, les tailles se
            // comparent), recadrée tant que l'utilisateur ne l'a pas touchée.
            if self.lier_camera && !tous.is_empty() {
                let aspect = taille.x / taille.y.max(1.0);
                let cles: Vec<usize> = tous.iter().map(|o| Arc::as_ptr(&o.maillage) as usize).collect();
                let intacte = match (&self.camera, &self.cadrage) {
                    (None, _) => true,
                    (Some(c), Some((_, _, auto))) => c == auto,
                    (Some(_), None) => false,
                };
                let change = self
                    .cadrage
                    .as_ref()
                    .is_none_or(|(k, a, _)| *k != cles || *a != aspect.to_bits());
                if intacte && (self.camera.is_none() || change) {
                    let c = Rendu3d::cadrer(&tous, aspect);
                    self.camera = Some(c);
                    self.cadrage = Some((cles, aspect.to_bits(), c));
                }
            }
            for k in 0..n {
                let (i, j) = (k / colonnes, k % colonnes);
                let case = egui::Rect::from_min_size(
                    grille.min + Vec2::new(j as f32 * (taille.x + 2.0), i as f32 * (taille.y + 2.0)),
                    taille,
                );
                let vue = &mut self.vues[k];
                vue.plan = plan;
                match (rendu, objets[k].is_empty()) {
                    (Some(rs), false) => {
                        if self.lier_camera
                            && let Some(c) = self.camera
                        {
                            vue.camera = Some(c);
                        }
                        vue.ui(ui, case, rs, &objets[k], curseur);
                        if self.lier_camera && vue.camera != self.camera {
                            self.camera = vue.camera;
                        }
                    }
                    _ => {
                        ui.painter().rect_filled(case, 0.0, theme::FOND);
                        let texte = if rendu.is_none() {
                            "rendu 3D indisponible"
                        } else if attente[k] {
                            "lecture…"
                        } else if self.cases[k].surfaces == ChoixSurfaces::Tetras {
                            "aucun maillage tétraédrique (gyroxide mesh) pour ce choix"
                        } else {
                            "aucune surface pour ce choix"
                        };
                        ui.painter().text(
                            case.center(),
                            egui::Align2::CENTER_CENTER,
                            texte,
                            egui::FontId::proportional(13.0),
                            theme::TEXTE_SECONDAIRE,
                        );
                    }
                }
                // Étiquette de la vue (cliquable : ses réglages passent dans le panneau) et cadre de la vue choisie.
                let s = seances.get(seance_effective(self.cases[k].seance, self.decalage, seances.len()));
                let titre = match s {
                    Some(s) => match &s.age {
                        Some(a) => format!("{} · {a}", s.libelle),
                        None => s.libelle.clone(),
                    },
                    None => "aucune séance".to_owned(),
                };
                let titre = format!("{} · {}", titre, self.cases[k].surfaces.libelle());
                let choisie = k == self.choisie;
                let etiquette =
                    egui::Rect::from_min_size(case.min + Vec2::new(6.0, 6.0), Vec2::new(taille.x - 12.0, 20.0));
                let mut enfant = ui.new_child(egui::UiBuilder::new().max_rect(etiquette));
                let texte = RichText::new(titre)
                    .small()
                    .color(if choisie { theme::ACCENT } else { theme::TEXTE });
                if enfant
                    .add(egui::Label::new(texte).sense(egui::Sense::click()))
                    .on_hover_text("régler cette vue")
                    .clicked()
                {
                    self.choisie = k;
                }
                if choisie && n > 1 {
                    ui.painter().rect_stroke(
                        case,
                        0.0,
                        egui::Stroke::new(1.5, theme::ACCENT),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        });
    }

    /// Maillage tétraédrique contrôlé (jacobiens et couleurs calculés une fois par maillage lu).
    fn tetras_controles(&mut self, m: &Arc<MaillageVolumique>, seuils: &SeuilsControle) -> Arc<TetrasControles> {
        if self.tetras.len() > 8 {
            self.tetras.clear();
        }
        let bornes = bornes_jacobien(seuils);
        self.tetras
            .entry((Arc::as_ptr(m) as usize, [bornes.0.to_bits(), bornes.1.to_bits()]))
            .or_insert_with(|| {
                let jacobiens = jacobiens_normalises(&m.sommets, &m.tetras);
                let couleurs = colorer_palette(&jacobiens, bornes, Palette::Alerte);
                Arc::new(TetrasControles {
                    tetraedres: Tetraedres {
                        sommets: m.sommets.clone(),
                        tetras: m.tetras.clone(),
                    },
                    jacobiens,
                    couleurs,
                })
            })
            .clone()
    }

    /// Montre un point dans toutes les vues : curseur dessus, caméra centrée et rapprochée.
    fn montrer(&mut self, p: [f32; 3], curseur: &mut PointMonde) {
        curseur.0 = p.map(f64::from);
        let viser = |c: &mut Camera| {
            c.cible = p;
            c.distance = DISTANCE_ELEMENT;
        };
        for v in &mut self.vues {
            if let Some(c) = &mut v.camera {
                viser(c);
            }
        }
        if let Some(c) = &mut self.camera {
            viser(c);
        }
    }

    /// Indicateurs de contrôle de la séance `s`, recalculés quand ses maillages lus ou les seuils changent. `None`
    /// tant qu'une lecture est en cours.
    fn rapport(&mut self, base: &mut Base, s: &SeanceTableau, seuils: &SeuilsControle) -> Option<&[Mesure]> {
        let mut lus: Vec<(String, Arc<Maillage>, Option<Arc<Maillage>>)> = Vec::new();
        let mut volumes: Vec<(String, Arc<TetrasControles>, Arc<MaillageVolumique>)> = Vec::new();
        let mut en_cours = false;
        for (hemi, cote) in [("L", "G"), ("R", "D")] {
            let blanche = match base.surface(&s.chemins.surface("white", Some(hemi))) {
                Statut::Pret(m) => Some(m),
                Statut::EnCours => {
                    en_cours = true;
                    None
                }
                _ => None,
            };
            match base.surface(&s.chemins.surface("pial", Some(hemi))) {
                Statut::Pret(m) => lus.push((format!("piale {cote}"), m, blanche.clone())),
                Statut::EnCours => en_cours = true,
                _ => {}
            }
            if let Some(b) = blanche {
                lus.push((format!("blanche {cote}"), b, None));
            }
            match base.volumique(&s.chemins.maillage(hemi)) {
                Statut::Pret(m) => volumes.push((format!("tétraèdres {cote}"), self.tetras_controles(&m, seuils), m)),
                Statut::EnCours => en_cours = true,
                _ => {}
            }
        }
        if en_cours {
            return None;
        }
        let cles: Vec<usize> = lus
            .iter()
            .map(|(_, m, _)| Arc::as_ptr(m) as usize)
            .chain(volumes.iter().map(|(_, t, _)| Arc::as_ptr(t) as usize))
            .collect();
        let a_jour = self
            .rapport
            .as_ref()
            .is_some_and(|(k, sv, _)| *k == cles && sv == seuils);
        if !a_jour {
            let mut mesures = Vec::new();
            for (objet, m, blanche) in &lus {
                mesures.extend(mesurer_surface(objet, m, blanche.as_deref(), seuils));
            }
            for (objet, t, m) in &volumes {
                mesures.extend(mesurer_tetras(objet, m, &t.jacobiens, seuils));
            }
            self.rapport = Some((cles, seuils.clone(), mesures));
        }
        self.rapport.as_ref().map(|(_, _, m)| m.as_slice())
    }

    /// Panneau de gauche : disposition et liens, curseur d'âge, réglages de la vue choisie.
    fn panneau(&mut self, ui: &mut Ui, seances: &[SeanceTableau], (dmin, dmax): (i64, i64)) {
        egui::Panel::left("tableau_reglages")
            .max_size(420.0)
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.strong("Tableau");
                    ui.label(
                        RichText::new(format!("{} séance(s) du sujet, triées par âge", seances.len()))
                            .small()
                            .color(theme::TEXTE_SECONDAIRE),
                    );
                    ui.horizontal(|ui| {
                        ui.label("vues");
                        for n in NOMBRES {
                            if ui.selectable_label(self.cases.len() == n, n.to_string()).clicked()
                                && self.cases.len() != n
                            {
                                self.demande = Some(n);
                                ui.ctx().request_repaint();
                            }
                        }
                    });
                    ui.checkbox(&mut self.lier_camera, "caméra liée")
                        .on_hover_text("Tourner une vue tourne les autres");
                    ui.checkbox(&mut self.echelle_commune, "échelle de couleur commune")
                        .on_hover_text("Un même champ a les mêmes bornes dans toutes les vues");
                    ui.add_space(8.0);
                    ui.strong("Curseur d'âge");
                    if dmax > dmin {
                        ui.add(egui::Slider::new(&mut self.decalage, dmin..=dmax).text("séances"))
                            .on_hover_text("Décale toutes les vues ensemble le long des séances");
                    } else {
                        ui.label(RichText::new("une seule séance").small().color(theme::TEXTE_SECONDAIRE));
                    }
                    ui.add_space(8.0);
                    let k = self.choisie;
                    let Some(case) = self.cases.get_mut(k) else {
                        return;
                    };
                    ui.strong(format!("Vue {}", k + 1));
                    let courante = seance_effective(case.seance, self.decalage, seances.len());
                    egui::ComboBox::from_id_salt("tableau_seance")
                        .selected_text(seances.get(courante).map_or("—".to_owned(), libelle_seance))
                        .show_ui(ui, |ui| {
                            for (i, s) in seances.iter().enumerate() {
                                if ui.selectable_label(i == courante, libelle_seance(s)).clicked() {
                                    // La vue montre `i` au décalage courant.
                                    case.seance = (i as i64 - self.decalage).max(0) as usize;
                                }
                            }
                        });
                    ui.horizontal(|ui| {
                        for c in ChoixSurfaces::TOUS {
                            ui.selectable_value(&mut case.surfaces, c, c.libelle());
                        }
                    });
                    ui.horizontal(|ui| {
                        for h in ChoixHemi::TOUS {
                            ui.selectable_value(&mut case.hemi, h, h.libelle());
                        }
                    });
                    for c in Couleur::TOUTES {
                        ui.radio_value(&mut case.coloration, c, c.libelle());
                    }
                    let modele = *case;
                    if self.cases.len() > 1 && ui.button("appliquer à toutes les vues").clicked() {
                        for c in &mut self.cases {
                            (c.surfaces, c.hemi, c.coloration) = (modele.surfaces, modele.hemi, modele.coloration);
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Clic sur le titre d'une vue : ses réglages ici. Clic sur une surface : curseur.",
                        )
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                    );
                });
            });
    }

    /// Panneau de droite : contrôle qualité de la séance de la vue choisie (indicateurs, éléments hors seuil, avis).
    /// Renvoie la position d'un élément hors seuil cliqué.
    fn panneau_controle(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        seances: &[SeanceTableau],
        seuils: &SeuilsControle,
    ) -> Option<[f32; 3]> {
        let mut clique = None;
        let courante = self
            .cases
            .get(self.choisie)
            .map(|c| seance_effective(c.seance, self.decalage, seances.len()));
        let s = courante.and_then(|i| seances.get(i))?;
        egui::Panel::right("tableau_controle")
            .max_size(460.0)
            .resizable(true)
            .default_size(320.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.strong(format!("Contrôle qualité · {}", libelle_seance(s)));
                    ui.label(
                        RichText::new("séance de la vue choisie ; seuils : table [controle] du profil")
                            .small()
                            .color(theme::TEXTE_SECONDAIRE),
                    );
                    ui.add_space(4.0);
                    let Some(mesures) = self.rapport(base, s, seuils) else {
                        ui.label(RichText::new("lecture des maillages…").color(theme::TEXTE_SECONDAIRE));
                        return;
                    };
                    if mesures.is_empty() {
                        ui.label(RichText::new("aucun maillage pour cette séance").color(theme::TEXTE_SECONDAIRE));
                        return;
                    }
                    let mesures = mesures.to_vec();
                    clique = crate::controle::liste(ui, &mesures);
                    ui.separator();
                    ui.label(RichText::new("Surfaces").strong());
                    base.valider_avec(ui, Etape::Surfaces, &s.chemins, &constat(&mesures, Famille::Surfaces));
                    if mesures.iter().any(|m| m.famille == Famille::Volume) {
                        ui.separator();
                        ui.label(RichText::new("Maillage volumique").strong());
                        base.valider_avec(ui, Etape::Simulation, &s.chemins, &constat(&mesures, Famille::Volume));
                    }
                });
            });
        clique
    }
}

/// Maillage réduit aux deux coins de la boîte des points (pour le plan de coupe commun).
fn boite(points: &[[f32; 3]]) -> Maillage {
    let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in points {
        for c in 0..3 {
            min[c] = min[c].min(p[c]);
            max[c] = max[c].max(p[c]);
        }
    }
    Maillage {
        sommets: if points.is_empty() { Vec::new() } else { vec![min, max] },
        ..Maillage::default()
    }
}

/// Clé d'un plan de coupe dans un cache.
fn cle_plan(p: PlanCoupe) -> [u32; 4] {
    [p.normale[0], p.normale[1], p.normale[2], p.decalage].map(f32::to_bits)
}

fn libelle_seance(s: &SeanceTableau) -> String {
    match &s.age {
        Some(a) => format!("{} · {a}", s.libelle),
        None => s.libelle.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repartition_de_la_premiere_a_la_derniere_seance() {
        assert_eq!(repartir(4, 9), [0, 3, 5, 8]);
        assert_eq!(repartir(2, 9), [0, 8]);
        assert_eq!(repartir(1, 9), [8], "une vue : la dernière séance");
        assert_eq!(repartir(3, 1), [0, 0, 0]);
        assert_eq!(repartir(6, 0), [0; 6]);
    }

    #[test]
    fn curseur_d_age_borne_aux_seances() {
        assert_eq!(seance_effective(3, 2, 9), 5);
        assert_eq!(seance_effective(7, 4, 9), 8);
        assert_eq!(seance_effective(1, -3, 9), 0);
        assert_eq!(seance_effective(0, 0, 0), 0);
        let cases: Vec<Case> = [0, 3, 5, 8]
            .into_iter()
            .map(|seance| Case {
                seance,
                surfaces: ChoixSurfaces::Piale,
                hemi: ChoixHemi::Gauche,
                coloration: Couleur::Champ(Coloration::Uni),
            })
            .collect();
        assert_eq!(bornes_decalage(&cases, 9), (-8, 8));
    }
}
