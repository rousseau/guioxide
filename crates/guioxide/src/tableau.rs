//! Tableau : plusieurs vues 3D liées des surfaces d'un même sujet, une séance (ou une surface, un champ) par vue.
//!
//! Les vues partagent la caméra (si liée), le plan de coupe, le curseur monde et l'échelle de couleur de chaque champ
//! (si commune) ; le curseur d'âge décale toutes les vues ensemble le long des séances, triées par âge. C'est le cadre
//! des tableaux de contrôle qualité et de neurosciences (plan d'implémentation, E161).

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{RichText, Ui, Vec2};
use egui_wgpu::RenderState;
use guioxide_bids::CheminsSession;
use guioxide_data::Maillage;
use guioxide_geom::PointMonde;
use guioxide_view::palettes::{bornes, colorer_entre, echelle};
use guioxide_view::theme;
use guioxide_view::vue3d::{Camera, Legende, Objet3d, Rendu3d, Vue3d, VuePredefinie};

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
}

impl ChoixSurfaces {
    const TOUS: [ChoixSurfaces; 3] = [ChoixSurfaces::Blanche, ChoixSurfaces::Piale, ChoixSurfaces::Les2];

    fn noms(self) -> &'static [&'static str] {
        match self {
            ChoixSurfaces::Blanche => &["white"],
            ChoixSurfaces::Piale => &["pial"],
            ChoixSurfaces::Les2 => &["white", "pial"],
        }
    }

    fn libelle(self) -> &'static str {
        match self {
            ChoixSurfaces::Blanche => "blanche",
            ChoixSurfaces::Piale => "piale",
            ChoixSurfaces::Les2 => "blanche + piale",
        }
    }
}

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
    pub coloration: Coloration,
}

/// Une surface lue d'une vue : maillage, champ par sommet s'il est lu et de la bonne taille, type (`white`, `pial`).
type Morceau = (Arc<Maillage>, Option<Arc<Vec<f32>>>, &'static str);

/// Couleurs déjà calculées : (maillage, champ, borne basse, borne haute).
type CleCouleurs = (usize, usize, u32, u32);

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
            coloration: Coloration::Uni,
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
        let mut attente = Vec::new();
        for case in &self.cases {
            let mut liste = Vec::new();
            let mut en_cours = false;
            if let Some(s) = seances.get(seance_effective(case.seance, self.decalage, seances.len())) {
                for &hemi in case.hemi.hemis() {
                    let champ = case
                        .coloration
                        .champ()
                        .map(|(nom, _)| base.champ(&s.chemins.champ(nom, Some(hemi))));
                    for &nom in case.surfaces.noms() {
                        match base.surface(&s.chemins.surface(nom, Some(hemi))) {
                            Statut::Pret(m) => {
                                let c = champ
                                    .as_ref()
                                    .and_then(Statut::pret)
                                    .filter(|c| c.len() == m.sommets.len())
                                    .cloned();
                                liste.push((m, c, nom));
                            }
                            Statut::EnCours => en_cours = true,
                            _ => {}
                        }
                    }
                }
            }
            champs.push(liste);
            attente.push(en_cours);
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
        let mut communes: BTreeMap<Coloration, (f32, f32)> = BTreeMap::new();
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
            let divergent = case.coloration.champ().is_some_and(|(_, d)| d);
            let b = communes
                .get(&case.coloration)
                .copied()
                .or_else(|| bornes_de(liste, &self.bornes))
                .map(|b| echelle(b, divergent));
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
                        .or_insert_with(|| Arc::new(colorer_entre(c, (bas, haut), divergent)))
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
            self.vues[k].legende = b
                .filter(|_| liste.iter().any(|(_, c, _)| c.is_some()))
                .map(|bornes| Legende {
                    titre: case.coloration.libelle().to_owned(),
                    bornes,
                    divergente: divergent,
                });
            objets.push(vue);
        }
        let tous: Vec<Objet3d> = objets.iter().flatten().cloned().collect();
        let plan = self
            .coupe
            .and_then(|axe| plan_de_coupe(&tous, axe, self.coupe_position, self.coupe_inverse));

        self.panneau(ui, seances, (dmin, dmax));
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
                    for c in Coloration::TOUTES {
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
                coloration: Coloration::Uni,
            })
            .collect();
        assert_eq!(bornes_decalage(&cases, 9), (-8, 8));
    }
}
