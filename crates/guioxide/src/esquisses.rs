//! Onglet Esquisses (E165) d'Examiner : rendus « créatifs » des données d'un sujet, dans la grammaire des
//! visualisations SIAM (fond sombre, contexte en verre, couleur par âge ou par étiquette) :
//!
//! - **anneaux de croissance** : les piales de toutes les séances, superposées sur leur centre, colorées par âge ; la
//!   séance choisie opaque, les autres en verre ;
//! - **constellation** : les mêmes piales côte à côte, dans l'ordre des âges, à leur taille réelle ;
//! - **atlas éclaté** : les étiquettes de la segmentation de la séance choisie, chacune en surface, écartées du centre.
//!
//! Chaque esquisse s'exporte en glTF binaire (`.glb`, dans `derivatives/guioxide/`) pour une belle image dans Blender
//! (`scripts/blender/rendu_glb.py`). Les coupes SVR qui se rangent attendent les transformations de coupes de medoxide.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{RichText, Ui};
use egui_wgpu::RenderState;
use guioxide_data::{Maillage, couleur_par_defaut};
use guioxide_geom::{PointMonde, Volume};
use guioxide_view::geometrie3d::surface_etiquette;
use guioxide_view::palettes::{Palette, sequentielle};
use guioxide_view::theme;
use guioxide_view::vue3d::{Legende, Objet3d, Vue3d, barre_de_vues};

use crate::etapes::{Base, Statut};
use crate::tableau::SeanceTableau;

/// Opacité des piales en verre des anneaux.
const VERRE: f32 = 0.1;
/// Itérations du lissage des surfaces d'étiquettes.
const LISSAGE: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Esquisse {
    Anneaux,
    Constellation,
    Atlas,
}

impl Esquisse {
    const TOUTES: [Esquisse; 3] = [Esquisse::Anneaux, Esquisse::Constellation, Esquisse::Atlas];

    fn libelle(self) -> &'static str {
        match self {
            Esquisse::Anneaux => "anneaux de croissance",
            Esquisse::Constellation => "constellation",
            Esquisse::Atlas => "atlas éclaté",
        }
    }

    /// Valeur de l'entité `desc` du fichier exporté.
    fn desc(self) -> &'static str {
        match self {
            Esquisse::Anneaux => "anneaux",
            Esquisse::Constellation => "constellation",
            Esquisse::Atlas => "atlas",
        }
    }

    fn aide(self) -> &'static str {
        match self {
            Esquisse::Anneaux => "Piales de toutes les séances superposées sur leur centre : la séance choisie opaque.",
            Esquisse::Constellation => "Piales côte à côte dans l'ordre des âges, à leur taille réelle.",
            Esquisse::Atlas => "Étiquettes de la segmentation de la séance choisie, écartées du centre.",
        }
    }
}

/// Centre (moyenne des sommets) d'un maillage.
fn centre(m: &Maillage) -> [f32; 3] {
    let n = m.sommets.len().max(1) as f32;
    let s = m
        .sommets
        .iter()
        .fold([0.0f32; 3], |a, p| std::array::from_fn(|c| a[c] + p[c]));
    s.map(|x| x / n)
}

/// Copie translatée d'un maillage.
fn translater(m: &Maillage, t: [f32; 3]) -> Maillage {
    Maillage {
        sommets: m.sommets.iter().map(|p| std::array::from_fn(|c| p[c] + t[c])).collect(),
        faces: m.faces.clone(),
        ..Maillage::default()
    }
}

/// Position le long de [0, 1] de chaque séance : par âge si toutes en ont un, sinon par rang.
fn rangs(seances: &[SeanceTableau]) -> Vec<f32> {
    let ages: Option<Vec<f64>> = seances.iter().map(|s| s.age_valeur).collect();
    match ages {
        Some(a) if a.len() > 1 => {
            let (min, max) = a
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(x, y), &v| (x.min(v), y.max(v)));
            let e = (max - min).max(1e-9);
            a.iter().map(|v| ((v - min) / e) as f32).collect()
        }
        _ => {
            let n = (seances.len().max(2) - 1) as f32;
            (0..seances.len()).map(|i| i as f32 / n).collect()
        }
    }
}

/// Étiquettes non nulles présentes dans une segmentation, dans l'ordre.
fn etiquettes(v: &Volume) -> Vec<u32> {
    let mut vues = std::collections::BTreeSet::new();
    for &x in v.voxels() {
        let e = x.round();
        if e > 0.0 && e < 65536.0 {
            vues.insert(e as u32);
        }
    }
    vues.into_iter().collect()
}

/// Surface d'une étiquette : indice, maillage, centre.
type SurfaceEtiquette = (u32, Arc<Maillage>, [f32; 3]);

pub struct Esquisses {
    esquisse: Esquisse,
    hemi: &'static str,
    /// Indice de la séance choisie (opaque dans les anneaux, segmentée dans l'atlas).
    choisie: Option<usize>,
    /// Séance ouverte dans l'application la dernière fois qu'on l'a suivie (voir [`Esquisses::suivre`]).
    ouverte: Option<usize>,
    /// Écartement des étiquettes de l'atlas (0 : en place).
    ecartement: f32,
    /// Atlas : étiquettes rangées côte à côte (tissus emboîtés) plutôt qu'écartées du centre (régions).
    en_ligne: bool,
    vue: Vue3d,
    /// Maillages translatés : (maillage source, décalage) → copie.
    translates: BTreeMap<(usize, [u32; 3]), Arc<Maillage>>,
    /// Surfaces des étiquettes d'une segmentation lue : (volume) → (étiquette, surface, centre).
    atlas: BTreeMap<usize, Arc<Vec<SurfaceEtiquette>>>,
    /// Dernier export : chemin écrit, ou erreur.
    export: Option<Result<PathBuf, String>>,
}

impl Default for Esquisses {
    fn default() -> Self {
        Esquisses {
            esquisse: Esquisse::Anneaux,
            hemi: "L",
            choisie: None,
            ouverte: None,
            ecartement: 1.0,
            en_ligne: true,
            vue: Vue3d::default(),
            translates: BTreeMap::new(),
            atlas: BTreeMap::new(),
            export: None,
        }
    }
}

impl Esquisses {
    fn translate(&mut self, m: &Arc<Maillage>, t: [f32; 3]) -> Arc<Maillage> {
        if t == [0.0; 3] {
            return m.clone();
        }
        if self.translates.len() > 96 {
            self.translates.clear();
        }
        self.translates
            .entry((Arc::as_ptr(m) as usize, t.map(f32::to_bits)))
            .or_insert_with(|| Arc::new(translater(m, t)))
            .clone()
    }

    /// Objets de l'esquisse, leurs noms (pour l'export) et la légende ; `true` si une lecture est en cours.
    fn objets(
        &mut self,
        base: &mut Base,
        seances: &[SeanceTableau],
    ) -> (Vec<Objet3d>, Vec<String>, Option<Legende>, bool) {
        let choisie = self
            .choisie
            .unwrap_or(seances.len().saturating_sub(1))
            .min(seances.len().saturating_sub(1));
        let (mut objets, mut noms, mut en_cours) = (Vec::new(), Vec::new(), false);
        let legende_age = || {
            let ages: Vec<f64> = seances.iter().filter_map(|s| s.age_valeur).collect();
            (ages.len() == seances.len() && ages.len() > 1).then(|| Legende {
                titre: "âge".to_owned(),
                bornes: (ages[0] as f32, ages[ages.len() - 1] as f32),
                palette: Palette::Sequentielle,
            })
        };
        match self.esquisse {
            Esquisse::Anneaux | Esquisse::Constellation => {
                let rang = rangs(seances);
                let mut lues = Vec::new();
                for (i, s) in seances.iter().enumerate() {
                    match base.surface(&s.chemins.surface("pial", Some(self.hemi))) {
                        Statut::Pret(m) => lues.push((i, m)),
                        Statut::EnCours => en_cours = true,
                        _ => {}
                    }
                }
                let reference = lues
                    .iter()
                    .find(|(i, _)| *i == choisie)
                    .or(lues.last())
                    .map(|(_, m)| centre(m))
                    .unwrap_or([0.0; 3]);
                // Constellation : un pas d'une fois et quart la plus grande longueur antéro-postérieure.
                let longueur = lues
                    .iter()
                    .map(|(_, m)| {
                        let (a, b) = m.sommets.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| {
                            (a.min(p[1]), b.max(p[1]))
                        });
                        b - a
                    })
                    .fold(0.0f32, f32::max);
                let n = lues.len();
                for (rang_lu, (i, m)) in lues.iter().enumerate() {
                    let c = centre(m);
                    let t: [f32; 3] = match self.esquisse {
                        Esquisse::Anneaux => std::array::from_fn(|k| reference[k] - c[k]),
                        _ => {
                            // Le long de y (de l'avant vers l'arrière de la vue latérale), centré sur la séance choisie.
                            let decalage = (rang_lu as f32 - (n as f32 - 1.0) / 2.0) * 1.25 * longueur;
                            [reference[0] - c[0], reference[1] - c[1] - decalage, reference[2] - c[2]]
                        }
                    };
                    let maillage = self.translate(m, t);
                    let couleur = sequentielle(0.3 + 0.7 * rang[*i]);
                    let mut o = Objet3d::new(maillage, Arc::new(vec![couleur]));
                    o.coupe = false;
                    if self.esquisse == Esquisse::Anneaux && *i != choisie {
                        o = o.en_verre(VERRE);
                    }
                    objets.push(o);
                    noms.push(format!("{}_hemi-{}_pial", seances[*i].libelle, self.hemi));
                }
                (objets, noms, legende_age(), en_cours)
            }
            Esquisse::Atlas => {
                let Some(s) = seances.get(choisie) else {
                    return (objets, noms, None, false);
                };
                let surfaces = match base.statut(&s.chemins.segmentation()) {
                    Statut::Pret(v) => {
                        if self.atlas.len() > 4 {
                            self.atlas.clear();
                        }
                        self.atlas
                            .entry(Arc::as_ptr(&v.volume) as usize)
                            .or_insert_with(|| {
                                Arc::new(
                                    etiquettes(&v.volume)
                                        .into_iter()
                                        .map(|e| {
                                            let m = surface_etiquette(&v.volume, e, LISSAGE);
                                            let c = centre(&m);
                                            (e, Arc::new(m), c)
                                        })
                                        .filter(|(_, m, _)| !m.faces.is_empty())
                                        .collect(),
                                )
                            })
                            .clone()
                    }
                    Statut::EnCours => return (objets, noms, None, true),
                    _ => return (objets, noms, None, false),
                };
                let n = surfaces.len().max(1) as f32;
                let global = surfaces
                    .iter()
                    .fold([0.0f32; 3], |a, (_, _, c)| std::array::from_fn(|k| a[k] + c[k] / n));
                // Côte à côte : chaque étiquette décalée le long de y (avant–arrière, visible en vue latérale) d'un pas
                // de la plus grande longueur ; sinon écartée du centre, le long de la droite qui joint les centres.
                let longueur = surfaces
                    .iter()
                    .map(|(_, m, _)| {
                        let (a, b) = m.sommets.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), p| {
                            (a.min(p[1]), b.max(p[1]))
                        });
                        b - a
                    })
                    .fold(0.0f32, f32::max);
                for (rang, (e, m, c)) in surfaces.iter().enumerate() {
                    let t: [f32; 3] = if self.en_ligne {
                        let d = self.ecartement * (rang as f32 - (n - 1.0) / 2.0) * 1.1 * longueur;
                        [0.0, -d, 0.0]
                    } else {
                        std::array::from_fn(|k| self.ecartement * (c[k] - global[k]))
                    };
                    let mut o = Objet3d::new(self.translate(m, t), Arc::new(vec![couleur_par_defaut(*e)]));
                    o.coupe = false;
                    objets.push(o);
                    noms.push(format!("{}_label-{e}", s.libelle));
                }
                (objets, noms, None, false)
            }
        }
    }

    /// La séance ouverte dans l'application devient la séance choisie, une fois à chaque changement : le choix fait
    /// ensuite dans l'onglet tient jusqu'à ce qu'on ouvre une autre séance.
    pub fn suivre(&mut self, ouverte: usize) {
        if self.ouverte != Some(ouverte) {
            self.ouverte = Some(ouverte);
            self.choisie = Some(ouverte);
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        seances: &[SeanceTableau],
        rendu: Option<&RenderState>,
        curseur: &mut PointMonde,
    ) {
        let (objets, noms, legende, en_cours) = self.objets(base, seances);
        self.vue.legende = legende;
        let derniere = seances.len().saturating_sub(1);
        egui::Panel::left("esquisses_reglages")
            .max_size(420.0)
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| {
                ui.strong("Esquisses");
                ui.label(
                    RichText::new(format!("{} séance(s) du sujet, triées par âge", seances.len()))
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                ui.add_space(6.0);
                for e in Esquisse::TOUTES {
                    if ui.radio_value(&mut self.esquisse, e, e.libelle()).changed() {
                        self.vue.recadrer();
                    }
                }
                ui.label(
                    RichText::new(self.esquisse.aide())
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                ui.add_space(6.0);
                if self.esquisse != Esquisse::Atlas {
                    ui.horizontal(|ui| {
                        for (h, nom) in [("L", "gauche"), ("R", "droite")] {
                            if ui.selectable_label(self.hemi == h, nom).clicked() {
                                self.hemi = h;
                                self.vue.recadrer();
                            }
                        }
                    });
                }
                if !seances.is_empty() && self.esquisse != Esquisse::Constellation {
                    let mut i = self.choisie.unwrap_or(derniere).min(derniere);
                    ui.label("Séance");
                    ui.horizontal(|ui| {
                        if ui.small_button("◀").clicked() {
                            i = i.saturating_sub(1);
                        }
                        ui.spacing_mut().slider_width = 160.0;
                        ui.add(egui::Slider::new(&mut i, 0..=derniere).show_value(false));
                        if ui.small_button("▶").clicked() {
                            i = (i + 1).min(derniere);
                        }
                    });
                    let s = &seances[i];
                    ui.label(format!(
                        "{}{}",
                        s.libelle,
                        s.age.as_ref().map(|a| format!(" · {a}")).unwrap_or_default()
                    ));
                    if Some(i) != self.choisie {
                        self.choisie = Some(i);
                    }
                }
                if self.esquisse == Esquisse::Atlas {
                    ui.label("Écartement");
                    ui.add(egui::Slider::new(&mut self.ecartement, 0.0..=1.5));
                    if ui
                        .checkbox(&mut self.en_ligne, "côte à côte")
                        .on_hover_text(
                            "Tissus emboîtés : rangés côte à côte ; sinon écartés du centre (régions d'un atlas)",
                        )
                        .changed()
                    {
                        self.vue.recadrer();
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if let Some(action) = barre_de_vues(ui) {
                        self.vue.appliquer(action);
                    }
                });
                ui.add_space(8.0);
                let cible = seances.get(self.choisie.unwrap_or(derniere).min(derniere));
                if ui
                    .add_enabled(
                        !objets.is_empty() && cible.is_some(),
                        egui::Button::new("Exporter la scène (.glb)"),
                    )
                    .on_hover_text(
                        "glTF binaire, en mètres, y vers le haut : pour Blender (scripts/blender/rendu_glb.py)",
                    )
                    .clicked()
                    && let Some(s) = cible
                {
                    self.export = Some(exporter(s, self.esquisse, &objets, &noms));
                }
                match &self.export {
                    Some(Ok(p)) => {
                        let nom = p
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        ui.label(RichText::new(format!("écrit : {nom}")).small().color(theme::TERMINE))
                            .on_hover_text(p.display().to_string());
                    }
                    Some(Err(e)) => {
                        ui.label(RichText::new(e).small().color(theme::ERREUR));
                    }
                    None => {}
                }
            });
        egui::CentralPanel::default().show(ui, |ui| {
            let zone = ui.available_rect_before_wrap();
            match rendu {
                Some(rs) if !objets.is_empty() => {
                    self.vue.ui(ui, zone, rs, &objets, curseur);
                }
                _ => {
                    let texte = if en_cours {
                        "lecture…"
                    } else if self.esquisse == Esquisse::Atlas {
                        "pas de segmentation pour cette séance"
                    } else {
                        "pas de piale pour ce sujet"
                    };
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
                    });
                }
            }
        });
    }
}

/// Écrit la scène dans `derivatives/guioxide/sub-X/ses-Y/anat/<préfixe>_desc-<esquisse>_scene.glb`.
fn exporter(s: &SeanceTableau, e: Esquisse, objets: &[Objet3d], noms: &[String]) -> Result<PathBuf, String> {
    let dossier = s.chemins.anat("guioxide");
    std::fs::create_dir_all(&dossier).map_err(|err| format!("{} : {err}", dossier.display()))?;
    let chemin = dossier.join(format!("{}_desc-{}_scene.glb", s.chemins.prefixe(), e.desc()));
    std::fs::write(&chemin, guioxide_view::gltf::glb(objets, noms))
        .map_err(|err| format!("{} : {err}", chemin.display()))?;
    Ok(chemin)
}

#[cfg(test)]
mod tests_suivi {
    use super::Esquisses;

    #[test]
    fn la_seance_ouverte_est_choisie_une_fois() {
        let mut e = Esquisses::default();
        e.suivre(7);
        assert_eq!(e.choisie, Some(7));
        // Le choix fait dans l'onglet tient tant que la séance ouverte ne change pas.
        e.choisie = Some(2);
        e.suivre(7);
        assert_eq!(e.choisie, Some(2));
        e.suivre(8);
        assert_eq!(e.choisie, Some(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translation_et_centre() {
        let m = Maillage {
            sommets: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0]],
            faces: vec![[0, 1, 2]],
            ..Maillage::default()
        };
        assert_eq!(centre(&m), [0.5, 0.5, 0.5]);
        let t = translater(&m, [1.0, -1.0, 0.0]);
        assert_eq!(centre(&t), [1.5, -0.5, 0.5]);
        assert_eq!(t.faces, m.faces);
    }

    #[test]
    fn etiquettes_presentes() {
        let v = Volume::new([2, 2, 1], guioxide_geom::Affine::IDENTITE, vec![0.0, 3.0, 1.0, 3.0]).unwrap();
        assert_eq!(etiquettes(&v), [1, 3]);
    }
}
