//! Onglet 3 · Surfaces : maillages de surfoxide, contours dans trois coupes, vue 3D colorée par un champ par sommet
//! (relief de la profondeur sulcale en ombre et en courbes de niveau, entaille qui montre le volume) ou par les puits
//! sulcaux et leurs bassins ou par les lobes, contrôle des maillages.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{Color32, RichText, Ui, Vec2};
use egui_wgpu::RenderState;
use guioxide_bids::{CheminsSession, Etape};
use guioxide_data::{Maillage, Puits, SurfQc, TableEtiquettes, lire_controle_surfaces};
use guioxide_geom::{Orientation, PointMonde, Volume};
use guioxide_view::coupe::{Couche, Rendu, Surface, TypeVue, VueCoupe};
use guioxide_view::entaille::faces_entaille;
use guioxide_view::palettes::colorer;
use guioxide_view::theme;
use guioxide_view::vue3d::{
    Entaille, FacesEntaille, Legende, Objet3d, PlanCoupe, Vue3d, barre_de_vues, profondeur_normalisee,
};

use crate::etapes::{Base, Statut, icone_statut, message_central, panneau_curseur};

/// Surfaces du contrat, dans l'ordre d'affichage, avec leur couleur par défaut.
pub(crate) const TYPES: [(&str, &str, [u8; 3]); 3] = [
    ("white", "blanche", [0x7F, 0xB3, 0xE6]),
    ("pial", "piale", [0xF2, 0xD0, 0x4B]),
    ("midthickness", "médiane", [0x7F, 0xE6, 0xA0]),
];
const HEMISPHERES: [Option<&str>; 3] = [Some("L"), Some("R"), None];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Superposition {
    Contours,
    Segmentation,
    Rien,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Coloration {
    Uni,
    Courbure,
    Profondeur,
    Epaisseur,
    /// Puits sulcaux (`surfx pits`) en noir, chaque bassin d'une couleur, paroi médiale en gris.
    Puits,
    /// Régions corticales (`surfx regions`) : les six lobes de multi-BOUNTI-43, paroi médiale en gris.
    Regions,
}

impl Coloration {
    /// Nom du champ (`<prefixe>_hemi-X_<champ>.shape.gii`) et palette divergente ou non.
    pub(crate) fn champ(self) -> Option<(&'static str, bool)> {
        match self {
            Coloration::Uni => None,
            Coloration::Courbure => Some(("curv", true)),
            Coloration::Profondeur => Some(("sulc", true)),
            Coloration::Epaisseur => Some(("thickness", false)),
            Coloration::Puits | Coloration::Regions => None,
        }
    }

    pub(crate) fn libelle(self) -> &'static str {
        match self {
            Coloration::Uni => "uni",
            Coloration::Courbure => "courbure",
            Coloration::Profondeur => "profondeur sulcale",
            Coloration::Epaisseur => "épaisseur (mm)",
            Coloration::Puits => "puits sulcaux et bassins",
            Coloration::Regions => "lobes (multi-BOUNTI)",
        }
    }
}

/// Fichier des puits sulcaux (`<prefixe>_hemi-X_pits.shape.gii`, `surfx pits` ou `surfx run --pits`).
const FICHIER_PUITS: &str = "pits";
/// Couleur des puits (et de leurs voisins immédiats, pour qu'ils se voient) et des sommets hors du cortex.
const COULEUR_PUITS: [u8; 3] = [0x14, 0x14, 0x14];
const COULEUR_EXCLU: [u8; 3] = [0xB4, 0xB4, 0xB4];

/// Couleur du bassin `b` : teintes espacées du nombre d'or, pour que deux bassins voisins se distinguent.
fn couleur_bassin(b: i32) -> [u8; 3] {
    if b < 0 {
        return COULEUR_EXCLU;
    }
    let h = (b as f32 * 0.618_034).fract() * 6.0;
    let (s, v) = (0.55, 0.92);
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, bl) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r, g, bl].map(|t| ((t + m) * 255.0).round() as u8)
}

/// Couleurs par sommet des puits et de leurs bassins sur le maillage `m` (même nombre de sommets).
fn colorer_puits(m: &Maillage, puits: &Puits) -> Vec<[u8; 3]> {
    let mut couleurs: Vec<[u8; 3]> = puits.bassins.iter().map(|&b| couleur_bassin(b)).collect();
    let mut marque = vec![false; couleurs.len()];
    for &s in &puits.sommets {
        marque[s as usize] = true;
    }
    for f in &m.faces {
        if f.iter().any(|&s| marque[s as usize]) {
            for &s in f {
                couleurs[s as usize] = COULEUR_PUITS;
            }
        }
    }
    couleurs
}

/// Fichier des régions corticales (`<prefixe>_hemi-X_desc-multibounti43_regions.shape.gii`, `surfx regions` ou
/// `surfx run --regions`) : label multi-BOUNTI-43 du lobe par sommet, 0 hors du cortex.
const FICHIER_REGIONS: &str = "desc-multibounti43_regions";

/// Lobes corticaux de multi-BOUNTI-43 (labels 1 à 12 : impair à droite, pair à gauche) : nom et couleur, la même
/// pour les deux hémisphères.
const LOBES: [(&str, [u8; 3]); 6] = [
    ("frontal", [0xE0, 0x7B, 0x5A]),
    ("pariétal", [0x5B, 0x9B, 0xD5]),
    ("occipital", [0x9C, 0x6A, 0xC4]),
    ("insula", [0xE8, 0xC1, 0x4F]),
    ("temporal", [0x6B, 0xB5, 0x6E]),
    ("cingulaire", [0xD8, 0x6F, 0xA8]),
];

/// Couleur du label multi-BOUNTI-43 `l` d'un sommet : celle de son lobe, gris hors du cortex ou label inconnu.
fn couleur_lobe(l: f32) -> [u8; 3] {
    let l = l.round() as i32;
    if (1..=12).contains(&l) {
        LOBES[((l - 1) / 2) as usize].1
    } else {
        COULEUR_EXCLU
    }
}

/// Champ de la profondeur sulcale, qui porte le relief (ombre et courbes de niveau).
const CHAMP_RELIEF: &str = "sulc";
/// Assombrissement du fond des sillons quand l'ombre est cochée.
const OMBRE: f32 = 0.55;
/// Nombre de courbes de niveau entre la crête et le fond.
const NIVEAUX: f32 = 8.0;
/// Marge de la boîte des faces de l'entaille autour des maillages (mm).
const MARGE_ENTAILLE: f32 = 1.0;

/// Ce dont dépendent les images de l'entaille : volume, centre, boîte, fenêtre de contraste.
type CleFaces = (usize, [u32; 3], [u32; 6], Option<(u32, u32)>);

/// Couleurs par sommet d'un maillage pour un champ, et bornes de la palette.
type Coloree = (Arc<Vec<[u8; 3]>>, (f32, f32));

/// Une surface du contrat : nom, hémisphère, affichage.
struct LigneSurface {
    nom: &'static str,
    libelle: &'static str,
    hemi: Option<&'static str>,
    couleur: [u8; 3],
    visible: bool,
}

pub struct Surfaces {
    lignes: Vec<LigneSurface>,
    superposition: Superposition,
    coloration: Coloration,
    /// Segmentation source en 2D : opacité, plein ou contour.
    etiquettes: guioxide_view::coupe::Superposition,
    vues: [VueCoupe; 3],
    vue3d: Vue3d,
    /// Surfaces piales en verre (contexte translucide autour de la blanche).
    piale_en_verre: bool,
    /// Vue 3D seule, sans les trois coupes (touche `F`, souris sur la vue 3D).
    vue3d_agrandie: bool,
    /// Plan de coupe 3D, qui passe par le curseur : axe (0 sagittal, 1 coronal, 2 axial), sens.
    coupe: Option<usize>,
    coupe_inverse: bool,
    /// Entaille : le huitième entre le curseur et l'œil est retiré, le volume se voit sur les faces ouvertes.
    entaille: bool,
    /// Relief de la profondeur sulcale : sillons assombris, courbes de niveau.
    ombre: bool,
    niveaux: bool,
    fenetre: Option<(f32, f32)>,
    /// Couleurs par sommet, par (maillage, champ) : recalculées seulement quand l'un change.
    couleurs: BTreeMap<(usize, usize), Coloree>,
    unies: BTreeMap<[u8; 3], Arc<Vec<[u8; 3]>>>,
    /// Relief par sommet, par (maillage, champ de profondeur).
    reliefs: BTreeMap<(usize, usize), Arc<Vec<u8>>>,
    /// Images de l'entaille, refaites seulement quand leur clé change.
    faces: Option<(CleFaces, Arc<FacesEntaille>)>,
    controle: Option<Result<Vec<SurfQc>, String>>,
}

impl Default for Surfaces {
    fn default() -> Self {
        let mut lignes = Vec::new();
        for (nom, libelle, couleur) in TYPES {
            for hemi in HEMISPHERES {
                lignes.push(LigneSurface {
                    nom,
                    libelle,
                    hemi,
                    couleur,
                    visible: nom != "midthickness",
                });
            }
        }
        Surfaces {
            lignes,
            superposition: Superposition::Contours,
            coloration: Coloration::Uni,
            etiquettes: Default::default(),
            vues: Orientation::TOUTES.map(|o| VueCoupe::new(TypeVue::Alignee(o))),
            vue3d: Vue3d::default(),
            piale_en_verre: false,
            vue3d_agrandie: false,
            coupe: None,
            coupe_inverse: false,
            entaille: false,
            ombre: false,
            niveaux: false,
            fenetre: None,
            couleurs: BTreeMap::new(),
            unies: BTreeMap::new(),
            reliefs: BTreeMap::new(),
            faces: None,
            controle: None,
        }
    }
}

fn libelle_hemi(hemi: Option<&str>) -> &'static str {
    match hemi {
        Some("L") => "gauche",
        Some("R") => "droite",
        _ => "deux hémisphères",
    }
}

impl Surfaces {
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        chemins: &CheminsSession,
        rendu: Option<&RenderState>,
        curseur: &mut PointMonde,
    ) {
        // Fichiers : surfaces présentes, champs de la coloration, volume et segmentation sous-jacents.
        let statuts: Vec<Statut<Maillage>> = self
            .lignes
            .iter()
            .map(|l| base.surface(&chemins.surface(l.nom, l.hemi)))
            .collect();
        let presentes: Vec<usize> = (0..self.lignes.len())
            .filter(|&i| !matches!(statuts[i], Statut::Absent))
            .collect();
        let champs: BTreeMap<Option<&str>, Statut<Vec<f32>>> = match self.coloration.champ() {
            Some((nom, _)) => HEMISPHERES
                .iter()
                .map(|h| (*h, base.champ(&chemins.champ(nom, *h))))
                .collect(),
            None => BTreeMap::new(),
        };
        let puits: BTreeMap<Option<&str>, Statut<Puits>> = if self.coloration == Coloration::Puits {
            HEMISPHERES
                .iter()
                .map(|h| (*h, base.puits(&chemins.champ(FICHIER_PUITS, *h))))
                .collect()
        } else {
            BTreeMap::new()
        };
        let regions: BTreeMap<Option<&str>, Statut<Vec<f32>>> = if self.coloration == Coloration::Regions {
            HEMISPHERES
                .iter()
                .map(|h| (*h, base.champ(&chemins.champ(FICHIER_REGIONS, *h))))
                .collect()
        } else {
            BTreeMap::new()
        };
        let avec_relief = self.ombre || self.niveaux;
        let profondeurs: BTreeMap<Option<&str>, Statut<Vec<f32>>> = if avec_relief {
            HEMISPHERES
                .iter()
                .map(|h| (*h, base.champ(&chemins.champ(CHAMP_RELIEF, *h))))
                .collect()
        } else {
            BTreeMap::new()
        };
        let svr = base.statut(&chemins.svr());
        let seg = if self.superposition == Superposition::Segmentation {
            base.statut(&chemins.segmentation())
        } else {
            Statut::Absent
        };
        if let Some(v) = svr.pret() {
            base.placer_curseur(v, curseur);
        }
        if self.superposition == Superposition::Segmentation {
            self.etiquettes.raccourcis(ui.ctx());
        }
        if self.controle.is_none() {
            let c = chemins.controle_surfaces();
            self.controle = c
                .exists()
                .then(|| lire_controle_surfaces(&c).map_err(|e| e.to_string()));
        }

        // Objets : contours 2D et maillages 3D colorés.
        let mut contours = Vec::new();
        let mut objets = Vec::new();
        let mut echelle = None;
        for (i, ligne) in self.lignes.iter().enumerate() {
            let Some(m) = statuts[i].pret() else { continue };
            let id = Arc::as_ptr(m) as usize;
            contours.push(Surface {
                maillage: m.clone(),
                couleur: ligne.couleur,
                visible: ligne.visible && self.superposition == Superposition::Contours,
            });
            let champ = champs
                .get(&ligne.hemi)
                .and_then(Statut::pret)
                .filter(|c| c.len() == m.sommets.len());
            let puits_ligne = puits
                .get(&ligne.hemi)
                .and_then(Statut::pret)
                .filter(|p| p.bassins.len() == m.sommets.len());
            let regions_ligne = regions
                .get(&ligne.hemi)
                .and_then(Statut::pret)
                .filter(|r| r.len() == m.sommets.len());
            let couleurs = match (champ, self.coloration.champ()) {
                _ if regions_ligne.is_some() => {
                    let r = regions_ligne.expect("vérifié");
                    let cle = (id, Arc::as_ptr(r) as usize);
                    self.couleurs
                        .entry(cle)
                        .or_insert_with(|| (Arc::new(r.iter().map(|&l| couleur_lobe(l)).collect()), (0.0, 0.0)))
                        .0
                        .clone()
                }
                _ if puits_ligne.is_some() => {
                    let p = puits_ligne.expect("vérifié");
                    let cle = (id, Arc::as_ptr(p) as usize);
                    self.couleurs
                        .entry(cle)
                        .or_insert_with(|| (Arc::new(colorer_puits(m, p)), (0.0, 0.0)))
                        .0
                        .clone()
                }
                (Some(c), Some((_, divergent))) => {
                    let cle = (id, Arc::as_ptr(c) as usize);
                    let (couleurs, bornes) = self
                        .couleurs
                        .entry(cle)
                        .or_insert_with(|| {
                            let (couleurs, bornes) = colorer(c, divergent);
                            (Arc::new(couleurs), bornes)
                        })
                        .clone();
                    echelle = Some((bornes, divergent));
                    couleurs
                }
                _ => self
                    .unies
                    .entry(ligne.couleur)
                    .or_insert_with(|| Arc::new(vec![ligne.couleur]))
                    .clone(),
            };
            let relief = profondeurs
                .get(&ligne.hemi)
                .and_then(Statut::pret)
                .filter(|c| c.len() == m.sommets.len())
                .map(|c| {
                    self.reliefs
                        .entry((id, Arc::as_ptr(c) as usize))
                        .or_insert_with(|| Arc::new(profondeur_normalisee(c)))
                        .clone()
                });
            let objet = Objet3d {
                visible: ligne.visible,
                relief,
                ombre: if self.ombre { OMBRE } else { 0.0 },
                niveaux: if self.niveaux { NIVEAUX } else { 0.0 },
                ..Objet3d::new(m.clone(), couleurs)
            };
            objets.push(if self.piale_en_verre && ligne.nom == "pial" {
                objet.en_verre(OPACITE_VERRE)
            } else {
                objet
            });
        }
        let mut couches = Vec::new();
        if let Some(v) = svr.pret() {
            couches.push(Couche {
                volume: v.volume.clone(),
                rendu: Rendu::Image { fenetre: self.fenetre },
                visible: true,
            });
        }
        if let Some(v) = seg.pret() {
            let table = TableEtiquettes::lire(&chemins.etiquettes()).unwrap_or_default();
            couches.push(Couche {
                volume: v.volume.clone(),
                rendu: self.etiquettes.etiquettes(table),
                visible: self.etiquettes.visible,
            });
        }

        egui::Panel::left("surfaces_liste")
            .max_size(480.0)
            .resizable(true)
            .default_size(270.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.strong("Maillages");
                    if presentes.is_empty() {
                        ui.label(
                            RichText::new("Aucune surface surfx-surfaces dans la sortie choisie")
                                .color(theme::TEXTE_SECONDAIRE),
                        );
                    }
                    for &i in &presentes {
                        let ligne = &mut self.lignes[i];
                        ui.horizontal(|ui| {
                            icone_statut(ui, &statuts[i]);
                            ui.checkbox(&mut ligne.visible, "");
                            let mut c = Color32::from_rgb(ligne.couleur[0], ligne.couleur[1], ligne.couleur[2]);
                            if ui.color_edit_button_srgba(&mut c).changed() {
                                ligne.couleur = [c.r(), c.g(), c.b()];
                            }
                            ui.label(format!("{} · {}", ligne.libelle, libelle_hemi(ligne.hemi)));
                        });
                        if let Statut::Erreur(e) = &statuts[i] {
                            ui.label(RichText::new(e).small().color(theme::ERREUR));
                        }
                    }
                    ui.add_space(8.0);
                    ui.strong("Superposition 2D");
                    ui.radio_value(
                        &mut self.superposition,
                        Superposition::Contours,
                        "contours des maillages",
                    );
                    ui.radio_value(
                        &mut self.superposition,
                        Superposition::Segmentation,
                        "segmentation source",
                    );
                    ui.radio_value(&mut self.superposition, Superposition::Rien, "rien");
                    if self.superposition == Superposition::Segmentation {
                        self.etiquettes.ui(ui, "Segmentation");
                    }
                });
            });
        egui::Panel::right("surfaces_controle")
            .max_size(480.0)
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.strong("Coloration");
                    for c in [
                        Coloration::Uni,
                        Coloration::Courbure,
                        Coloration::Profondeur,
                        Coloration::Epaisseur,
                        Coloration::Puits,
                        Coloration::Regions,
                    ] {
                        ui.radio_value(&mut self.coloration, c, c.libelle());
                    }
                    if self.coloration == Coloration::Puits {
                        for (hemi, statut) in &puits {
                            if !matches!(statut, Statut::Absent) || hemi.is_some() {
                                ui.horizontal(|ui| {
                                    icone_statut(ui, statut);
                                    let texte = match statut.pret() {
                                        Some(p) => format!("{} puits · {}", p.sommets.len(), libelle_hemi(*hemi)),
                                        None => format!("puits · {}", libelle_hemi(*hemi)),
                                    };
                                    ui.label(RichText::new(texte).small());
                                });
                            }
                        }
                        ui.label(
                            RichText::new("puits en noir, un bassin par couleur, paroi médiale en gris")
                                .small()
                                .color(theme::TEXTE_SECONDAIRE),
                        );
                    }
                    if self.coloration == Coloration::Regions {
                        for (hemi, statut) in &regions {
                            if !matches!(statut, Statut::Absent) || hemi.is_some() {
                                ui.horizontal(|ui| {
                                    icone_statut(ui, statut);
                                    ui.label(RichText::new(format!("lobes · {}", libelle_hemi(*hemi))).small());
                                });
                            }
                        }
                        for (nom, [r, g, b]) in LOBES {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, 2.0, Color32::from_rgb(r, g, b));
                                ui.label(RichText::new(nom).small());
                            });
                        }
                        ui.label(
                            RichText::new("paroi médiale en gris")
                                .small()
                                .color(theme::TEXTE_SECONDAIRE),
                        );
                    }
                    if let Some((nom, _)) = self.coloration.champ() {
                        for (hemi, statut) in &champs {
                            if !matches!(statut, Statut::Absent) || hemi.is_some() {
                                ui.horizontal(|ui| {
                                    icone_statut(ui, statut);
                                    ui.label(RichText::new(format!("{nom} · {}", libelle_hemi(*hemi))).small());
                                });
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.strong("Relief");
                    ui.checkbox(&mut self.ombre, "ombre des sillons").on_hover_text(
                        "Assombrit les sillons selon la profondeur sulcale (sulc), quelle que soit la coloration",
                    );
                    ui.checkbox(&mut self.niveaux, "courbes de niveau")
                        .on_hover_text(format!(
                            "{NIVEAUX:.0} courbes d'égale profondeur sulcale, de la crête au fond (2e au 98e centile)"
                        ));
                    if avec_relief {
                        for (hemi, statut) in &profondeurs {
                            if !matches!(statut, Statut::Absent) || hemi.is_some() {
                                ui.horizontal(|ui| {
                                    icone_statut(ui, statut);
                                    ui.label(
                                        RichText::new(format!("{CHAMP_RELIEF} · {}", libelle_hemi(*hemi))).small(),
                                    );
                                });
                            }
                        }
                    }
                    ui.add_space(8.0);
                    ui.strong("Contrôle des maillages");
                    self.controle_ui(ui, &statuts);
                    ui.add_space(8.0);
                    panneau_curseur(ui, curseur, &[("volume", svr.pret())]);
                    ui.add_space(12.0);
                    base.valider(ui, Etape::Surfaces, chemins);
                });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            if objets.is_empty() && couches.is_empty() {
                message_central(ui, &[("Volume reconstruit", &svr)]);
                return;
            }
            let zone = ui.available_rect_before_wrap();
            let hauteur_coupes = (zone.height() * 0.38).min(zone.width() / 3.0);
            let largeur = (zone.width() - 4.0) / 3.0;
            // Vue 3D agrandie (touche F) : les coupes lui laissent toute la place.
            let avec_coupes = !couches.is_empty() && !self.vue3d_agrandie;
            if avec_coupes {
                for (k, vue) in self.vues.iter_mut().enumerate() {
                    let case = egui::Rect::from_min_size(
                        zone.min + Vec2::new(k as f32 * (largeur + 2.0), 0.0),
                        Vec2::new(largeur, hauteur_coupes),
                    );
                    vue.ui(ui, case, &mut couches, &contours, curseur);
                }
            }
            let haut = if avec_coupes {
                zone.top() + hauteur_coupes + 4.0
            } else {
                zone.top()
            };
            let barre = egui::Rect::from_min_max(egui::pos2(zone.left(), haut), egui::pos2(zone.right(), haut + 26.0));
            let mut enfant = ui.new_child(egui::UiBuilder::new().max_rect(barre));
            enfant.horizontal(|ui| {
                if let Some(action) = barre_de_vues(ui) {
                    self.vue3d.appliquer(action);
                }
                ui.separator();
                ui.checkbox(&mut self.piale_en_verre, "piale en verre")
                    .on_hover_text("Surfaces piales translucides : la blanche se voit au travers");
                ui.checkbox(&mut self.entaille, "entaille").on_hover_text(
                    "Retire le huitième entre le curseur et l'œil : le volume se voit sur les trois faces ouvertes",
                );
                ui.separator();
                controle_coupe(ui, "surfaces_coupe", &mut self.coupe, None, &mut self.coupe_inverse);
            });
            self.vue3d.plan = self
                .coupe
                .map(|axe| plan_au_curseur(axe, curseur.0.map(|c| c as f32), self.coupe_inverse));
            self.vue3d.entaille = self.entaille.then(|| {
                let centre = curseur.0.map(|c| c as f32);
                Entaille {
                    centre,
                    faces: svr.pret().and_then(|v| self.faces_entaille(&v.volume, &objets, centre)),
                }
            });
            self.vue3d.legende = echelle.map(|(bornes, divergente)| Legende {
                titre: self.coloration.libelle().to_string(),
                bornes,
                palette: guioxide_view::palettes::Palette::de(divergente),
            });
            let rect3d = egui::Rect::from_min_max(egui::pos2(zone.left(), barre.bottom() + 2.0), zone.max);
            match rendu {
                Some(rs) => {
                    self.vue3d.ui(ui, rect3d, rs, &objets, curseur);
                    let mut basculer = self.vue3d.demande_agrandir;
                    // Bouton dans le coin de la vue, comme sur une vue en coupe : la barre de vues n'a pas la place.
                    if !couches.is_empty() {
                        let (texte, aide) = if self.vue3d_agrandie {
                            ("3 coupes", "revenir aux trois coupes au-dessus de la vue 3D · touche F")
                        } else {
                            ("Agrandir", "la vue 3D seule, en grand · touche F, souris sur la vue")
                        };
                        let coin = egui::Rect::from_min_max(
                            egui::pos2(rect3d.right() - 90.0, rect3d.top() + 6.0),
                            egui::pos2(rect3d.right() - 6.0, rect3d.top() + 28.0),
                        );
                        let mut enfant = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(coin)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        basculer |= enfant.small_button(texte).on_hover_text(aide).clicked();
                    }
                    if basculer {
                        self.vue3d_agrandie = !self.vue3d_agrandie;
                    }
                }
                None => {
                    ui.painter().text(
                        rect3d.center(),
                        egui::Align2::CENTER_CENTER,
                        "Rendu 3D indisponible (pas de contexte wgpu)",
                        egui::FontId::proportional(13.0),
                        theme::TEXTE_SECONDAIRE,
                    );
                }
            }
        });
        if let Some(Couche {
            rendu: Rendu::Image { fenetre },
            ..
        }) = couches.first()
        {
            self.fenetre = *fenetre;
        }
    }

    /// Images du volume sur les faces de l'entaille, sur la boîte des maillages opaques visibles ; gardées tant que le
    /// volume, le centre, la boîte et la fenêtre de contraste ne changent pas.
    fn faces_entaille(&mut self, volume: &Volume, objets: &[Objet3d], centre: [f32; 3]) -> Option<Arc<FacesEntaille>> {
        let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for o in objets
            .iter()
            .filter(|o| o.visible && o.coupe && !o.maillage.sommets.is_empty())
        {
            let (a, b) = o.maillage.boite();
            for c in 0..3 {
                min[c] = min[c].min(a[c] - MARGE_ENTAILLE);
                max[c] = max[c].max(b[c] + MARGE_ENTAILLE);
            }
        }
        if !min.iter().chain(&max).all(|v| v.is_finite()) {
            return None;
        }
        let cle: CleFaces = (
            std::ptr::from_ref(volume) as usize,
            centre.map(f32::to_bits),
            [min[0], min[1], min[2], max[0], max[1], max[2]].map(f32::to_bits),
            self.fenetre.map(|(n, l)| (n.to_bits(), l.to_bits())),
        );
        match &self.faces {
            Some((c, faces)) if *c == cle => Some(faces.clone()),
            _ => {
                let faces = Arc::new(faces_entaille(volume, self.fenetre, centre, min, max));
                self.faces = Some((cle, faces.clone()));
                Some(faces)
            }
        }
    }

    /// `desc-surfqc.tsv` s'il existe ; sinon la topologie et l'aire calculées par surfoxide à la lecture.
    fn controle_ui(&self, ui: &mut Ui, statuts: &[Statut<Maillage>]) {
        match &self.controle {
            Some(Ok(lignes)) => {
                ui.label(
                    RichText::new("desc-surfqc.tsv (surfx)")
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                let petit = |v: String| RichText::new(v).small().monospace();
                let manque = || "—".to_owned();
                egui::Grid::new("surfqc").striped(true).num_columns(7).show(ui, |ui| {
                    for t in ["surface", "sommets", "χ", "auto-int.", "aire (cm²)", "GI", "dist. (mm)"] {
                        ui.label(RichText::new(t).small().strong());
                    }
                    ui.end_row();
                    for l in lignes {
                        ui.label(RichText::new(&l.surface).small());
                        ui.label(petit(l.n_vertices.map_or_else(manque, |n| n.to_string())));
                        let euler = petit(l.euler.map_or_else(manque, |e| e.to_string()));
                        ui.label(if l.euler == Some(2) {
                            euler.color(theme::TERMINE)
                        } else {
                            euler.color(theme::ACCENT)
                        });
                        let auto = petit(l.self_intersections.map_or_else(manque, |n| n.to_string()));
                        ui.label(if l.self_intersections == Some(0) {
                            auto.color(theme::TERMINE)
                        } else {
                            auto.color(theme::ERREUR)
                        });
                        ui.label(petit(
                            l.area_mm2
                                .map_or_else(manque, |a| format!("{:.1}", a / 100.0).replace('.', ",")),
                        ));
                        ui.label(petit(l.gi.map_or_else(manque, |g| format!("{g:.3}").replace('.', ","))));
                        ui.label(petit(
                            l.mean_dist_to_seg_mm
                                .map_or_else(manque, |d| format!("{d:.3}").replace('.', ",")),
                        ));
                        ui.end_row();
                    }
                });
                return;
            }
            Some(Err(e)) => {
                ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
            }
            None => {
                ui.label(
                    RichText::new("desc-surfqc.tsv absent : topologie et aire calculées par surfoxide")
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
            }
        }
        egui::Grid::new("mesures").striped(true).num_columns(5).show(ui, |ui| {
            for t in ["surface", "sommets", "faces", "χ", "aire (cm²)"] {
                ui.label(RichText::new(t).small().strong());
            }
            ui.end_row();
            for (ligne, statut) in self.lignes.iter().zip(statuts) {
                let Some(m) = statut.pret() else { continue };
                let (Some(topo), Some(aire)) = (&m.topologie, m.aire_mm2) else {
                    continue;
                };
                let hemi = ligne.hemi.unwrap_or("LR");
                ui.label(RichText::new(format!("{} {hemi}", ligne.libelle)).small());
                ui.label(RichText::new(topo.n_vertices.to_string()).small().monospace());
                ui.label(RichText::new(topo.n_faces.to_string()).small().monospace());
                let euler = RichText::new(topo.euler_characteristic.to_string()).small().monospace();
                // Surface fermée, orientée, d'un seul tenant et de genre 0 (sphère) : en bleu.
                let sphere = topo.genus() == Some(0);
                ui.label(if sphere {
                    euler.color(theme::TERMINE)
                } else {
                    euler.color(theme::ACCENT)
                })
                .on_hover_text(format!(
                    "composantes {}, bords {}, arêtes non variétés {}, genre {}",
                    topo.components,
                    topo.boundary_edges,
                    topo.non_manifold_edges,
                    topo.genus().map_or("—".into(), |g| g.to_string())
                ));
                ui.label(
                    RichText::new(format!("{:.1}", aire / 100.0).replace('.', ","))
                        .small()
                        .monospace(),
                );
                ui.end_row();
            }
        });
    }
}

/// Barre de couleur horizontale avec ses bornes.
/// Choix du plan de coupe 3D : axe, position dans la boîte, côté gardé.
/// Choix du plan de coupe 3D. Avec `position`, une glissière place le plan dans la boîte des surfaces (0 à 1) ; sans,
/// le plan passe par le curseur partagé.
pub(crate) fn controle_coupe(
    ui: &mut Ui,
    id: &str,
    coupe: &mut Option<usize>,
    position: Option<&mut f32>,
    inverse: &mut bool,
) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(match coupe {
            None => "sans coupe",
            Some(0) => "coupe sagittale",
            Some(1) => "coupe coronale",
            _ => "coupe axiale",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(coupe, None, "sans coupe");
            ui.selectable_value(coupe, Some(0), "coupe sagittale");
            ui.selectable_value(coupe, Some(1), "coupe coronale");
            ui.selectable_value(coupe, Some(2), "coupe axiale");
        });
    if coupe.is_some() {
        match position {
            Some(position) => {
                ui.spacing_mut().slider_width = 70.0;
                ui.add(egui::Slider::new(position, 0.0..=1.0).show_value(false))
                    .on_hover_text("Position du plan dans la boîte des surfaces");
            }
            None => {
                ui.label(RichText::new("au curseur").small().color(theme::TEXTE_SECONDAIRE))
                    .on_hover_text(
                        "Le plan passe par le curseur : cliquer dans une coupe ou sur la surface le déplace",
                    );
            }
        }
        ui.toggle_value(inverse, "↔")
            .on_hover_text("Garder l'autre côté du plan");
    }
}

/// Plan perpendiculaire à l'axe `axe` qui passe par `curseur` ; garde le côté des coordonnées basses (hautes si
/// `inverse`).
pub(crate) fn plan_au_curseur(axe: usize, curseur: [f32; 3], inverse: bool) -> PlanCoupe {
    let mut normale = [0.0; 3];
    normale[axe] = if inverse { -1.0 } else { 1.0 };
    PlanCoupe::par_point(normale, curseur)
}

/// Opacité des surfaces en verre.
pub(crate) const OPACITE_VERRE: f32 = 0.25;

/// Plan perpendiculaire à l'axe `axe`, à la fraction `position` de la boîte des objets visibles ; garde le côté des
/// coordonnées basses (hautes si `inverse`).
pub(crate) fn plan_de_coupe(objets: &[Objet3d], axe: usize, position: f32, inverse: bool) -> Option<PlanCoupe> {
    let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for o in objets.iter().filter(|o| o.visible && !o.maillage.sommets.is_empty()) {
        let (a, b) = o.maillage.boite();
        for c in 0..3 {
            min[c] = min[c].min(a[c]);
            max[c] = max[c].max(b[c]);
        }
    }
    if !min[axe].is_finite() {
        return None;
    }
    let mut normale = [0.0; 3];
    normale[axe] = if inverse { -1.0 } else { 1.0 };
    let mut point = min;
    point[axe] = min[axe] + position * (max[axe] - min[axe]);
    Some(PlanCoupe::par_point(normale, point))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_plan_de_coupe_passe_par_le_curseur() {
        let curseur = [3.0, -2.0, 7.0];
        for axe in 0..3 {
            let plan = plan_au_curseur(axe, curseur, false);
            let mut avant = curseur;
            avant[axe] -= 1.0;
            let mut apres = curseur;
            apres[axe] += 1.0;
            assert_ne!(plan.garde(avant), plan.garde(apres), "axe {axe}");
            // Inversé : l'autre côté est gardé.
            assert_ne!(plan.garde(avant), plan_au_curseur(axe, curseur, true).garde(avant));
        }
    }

    #[test]
    fn lobes_identiques_des_deux_cotes() {
        assert_eq!(couleur_lobe(1.0), couleur_lobe(2.0));
        assert_eq!(couleur_lobe(9.0), LOBES[4].1);
        assert_ne!(couleur_lobe(1.0), couleur_lobe(3.0));
        assert_eq!(couleur_lobe(0.0), COULEUR_EXCLU);
        assert_eq!(couleur_lobe(13.0), COULEUR_EXCLU);
        let distinctes: std::collections::BTreeSet<[u8; 3]> = LOBES.iter().map(|l| l.1).collect();
        assert_eq!(distinctes.len(), 6);
    }

    #[test]
    fn bassins_distincts_puits_et_paroi_marques() {
        assert_eq!(couleur_bassin(-1), COULEUR_EXCLU);
        let teintes: Vec<[u8; 3]> = (0..8).map(couleur_bassin).collect();
        for i in 0..8 {
            for j in i + 1..8 {
                assert_ne!(teintes[i], teintes[j], "bassins {i} et {j}");
            }
        }
        // Deux triangles (0, 1, 2) et (2, 3, 4) : le puits 0 noircit son triangle, pas l'autre.
        let m = Maillage {
            sommets: vec![[0.0; 3]; 5],
            faces: vec![[0, 1, 2], [2, 3, 4]],
            ..Default::default()
        };
        let p = Puits {
            sommets: vec![0],
            bassins: vec![0, 0, 0, 1, -1],
        };
        let c = colorer_puits(&m, &p);
        assert_eq!(&c[..3], &[COULEUR_PUITS; 3]);
        assert_eq!(c[3], couleur_bassin(1));
        assert_eq!(c[4], COULEUR_EXCLU);
    }
}
