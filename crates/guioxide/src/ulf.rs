//! Profil ULF (ébauche) : écrans d'un dossier de sortie de `medx ulf`. « Acquisition » liste les acquisitions
//! ISMRMRD, l'étape 1 de chaque plan, le recalage et la provenance ; « Super-résolution » montre les volumes
//! `sr_a1` et `sr_a0.5` en vue triplanaire, avec les écarts aux données de `sr.tsv`.

use egui::{RichText, Ui};
use guioxide_geom::PointMonde;
use guioxide_profil::{Lu, SortieUlf, VOLUMES_SR, Vue};
use guioxide_view::coupe::{Couche, Rendu, Triplanaire};
use guioxide_view::theme;

use crate::etapes::{Base, Statut, ligne_couche, message_central, panneau_curseur};

/// Outil qui écrit le dossier (colonne « pipeline » des couches).
const PIPELINE: &str = "medx ulf";

#[derive(Default)]
pub struct EcranUlf {
    /// Indice du volume montré dans [`VOLUMES_SR`].
    alpha: usize,
    triplanaire: Triplanaire,
    fenetre: Option<(f32, f32)>,
}

impl EcranUlf {
    pub fn ui(&mut self, ui: &mut Ui, base: &mut Base, sortie: &SortieUlf, vue: Vue, curseur: &mut PointMonde) {
        match vue {
            Vue::AcquisitionUlf => acquisition(ui, sortie),
            Vue::SuperResolution => self.super_resolution(ui, base, sortie, curseur),
            _ => {}
        }
    }

    fn super_resolution(&mut self, ui: &mut Ui, base: &mut Base, sortie: &SortieUlf, curseur: &mut PointMonde) {
        let statuts: Vec<Statut> = (0..VOLUMES_SR.len()).map(|i| base.statut(&sortie.volume(i))).collect();
        let statut = &statuts[self.alpha];
        if let Some(v) = statut.pret() {
            base.placer_curseur(v, curseur);
        }
        egui::Panel::left("ulf_couches")
            .max_size(480.0)
            .resizable(true)
            .default_size(290.0)
            .show(ui, |ui| {
                theme::titre_section(ui, "Volume super-résolu");
                for (i, (alpha, _)) in VOLUMES_SR.iter().enumerate() {
                    if ui.radio(self.alpha == i, format!("α = {alpha}")).clicked() && self.alpha != i {
                        self.alpha = i;
                        self.fenetre = None;
                    }
                    ligne_couche(ui, VOLUMES_SR[i].1, PIPELINE, &statuts[i]);
                    ui.add_space(4.0);
                }
                ui.label(
                    RichText::new(
                        "Deux mélanges u + α (z − u) de la même reconstruction (medoxide, docs/ULF.md) : α = 1 et \
                         α = 0,5. Grille à 1 mm ; l'affine est encore diagonale (repère de la machine à venir).",
                    )
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
                );
            });
        egui::Panel::right("ulf_table")
            .max_size(480.0)
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    table_sr(ui, sortie);
                    ui.add_space(8.0);
                    panneau_curseur(ui, curseur, &[("volume", statut.pret())]);
                });
            });
        let mut couches: Vec<Couche> = statut
            .pret()
            .map(|v| Couche {
                volume: v.volume.clone(),
                rendu: Rendu::Image { fenetre: self.fenetre },
                visible: true,
            })
            .into_iter()
            .collect();
        egui::CentralPanel::default().show(ui, |ui| {
            if couches.is_empty() {
                message_central(ui, &[("Volume super-résolu", statut)]);
                return;
            }
            self.triplanaire.ui(ui, &mut couches, &[], curseur, |ui, case| {
                let mut enfant = ui.new_child(egui::UiBuilder::new().max_rect(case.shrink(8.0)));
                theme::titre_section(&mut enfant, "Écart aux données par plan");
                ecarts(&mut enfant, sortie, "ulf_ecarts");
            });
        });
        if let Some(Couche {
            rendu: Rendu::Image { fenetre },
            ..
        }) = couches.first()
        {
            self.fenetre = *fenetre;
        }
    }
}

/// Écrans « Acquisition » : plans et recalage à gauche, provenance à droite, acquisitions au centre.
fn acquisition(ui: &mut Ui, sortie: &SortieUlf) {
    let provenance = sortie.provenance.lu();
    egui::Panel::left("ulf_plans")
        .max_size(480.0)
        .resizable(true)
        .default_size(260.0)
        .show(ui, |ui| {
            theme::titre_section(ui, "Étape 1 par plan");
            let plans = sortie.plans();
            if plans.is_empty() {
                ui.label(RichText::new("aucun plan trouvé").color(theme::TEXTE_SECONDAIRE));
            }
            for plan in plans {
                present(ui, &format!("{plan} · etape1/{plan}.h5"), sortie.etape1(&plan).exists());
            }
            ui.add_space(8.0);
            theme::titre_section(ui, "Recalage des plans");
            present(ui, "recalage.h5", sortie.recalage().exists());
            ui.add_space(8.0);
            ui.label(
                RichText::new("Cartes de l'étape 1 (b0, u) et recalage en HDF5 : pas encore affichés.")
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        });
    egui::Panel::right("ulf_provenance")
        .max_size(480.0)
        .resizable(true)
        .default_size(300.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                theme::titre_section(ui, "Provenance");
                match &sortie.provenance {
                    Lu::Absent => {
                        ui.label(RichText::new("provenance.json absent").color(theme::TEXTE_SECONDAIRE));
                    }
                    Lu::Erreur(e) => {
                        ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
                    }
                    Lu::Lu(p) => {
                        egui::Grid::new("ulf_provenance_grille")
                            .num_columns(2)
                            .striped(true)
                            .show(ui, |ui| {
                                let mut ligne = |cle: &str, valeur: &str| {
                                    ui.label(cle);
                                    ui.label(RichText::new(valeur).monospace());
                                    ui.end_row();
                                };
                                ligne("outil", &p.outil);
                                ligne("version", &p.version);
                                ligne("commit", p.commit.as_deref().unwrap_or("—"));
                                ligne("dispositif", &p.dispositif);
                            });
                        if !p.durees.is_empty() {
                            ui.add_space(8.0);
                            theme::titre_section(ui, "Durées");
                            egui::Grid::new("ulf_durees")
                                .num_columns(2)
                                .striped(true)
                                .show(ui, |ui| {
                                    for (etape, s) in &p.durees {
                                        ui.label(etape);
                                        ui.label(RichText::new(duree(*s)).monospace());
                                        ui.end_row();
                                    }
                                });
                        }
                    }
                }
            });
        });
    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            theme::titre_section(ui, "Acquisitions ISMRMRD");
            match provenance {
                Some(p) if !p.entrees.is_empty() => {
                    egui::Grid::new("ulf_entrees")
                        .num_columns(2)
                        .striped(true)
                        .show(ui, |ui| {
                            for (chemin, sha) in &p.entrees {
                                let nom = chemin.file_name().unwrap_or_default().to_string_lossy();
                                ui.label(RichText::new(nom).monospace())
                                    .on_hover_text(chemin.display().to_string());
                                ui.label(
                                    RichText::new(format!("sha256 {}", &sha[..sha.len().min(12)]))
                                        .monospace()
                                        .color(theme::TEXTE_SECONDAIRE),
                                )
                                .on_hover_text(sha);
                                ui.end_row();
                            }
                        });
                }
                _ => {
                    ui.label(
                        RichText::new("pas d'acquisition listée dans la provenance").color(theme::TEXTE_SECONDAIRE),
                    );
                }
            }
            if let Some(p) = provenance.filter(|p| !p.ligne_de_commande.is_empty()) {
                ui.add_space(12.0);
                theme::titre_section(ui, "Ligne de commande");
                let mut texte = p.ligne_de_commande.join(" ");
                ui.add(
                    egui::TextEdit::multiline(&mut texte)
                        .code_editor()
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
            }
            ui.add_space(12.0);
            ui.label(
                RichText::new(format!("Dossier : {}", sortie.dossier.display()))
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        });
    });
}

/// Tables de `sr.tsv` hors écarts aux données (ceux-ci sont dans la case libre de la vue) : grandeurs par plan,
/// grandeurs globales.
fn table_sr(ui: &mut Ui, sortie: &SortieUlf) {
    match &sortie.table {
        Lu::Absent => {
            theme::titre_section(ui, "sr.tsv");
            ui.label(RichText::new("sr.tsv absent").color(theme::TEXTE_SECONDAIRE));
            return;
        }
        Lu::Erreur(e) => {
            theme::titre_section(ui, "sr.tsv");
            ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
            return;
        }
        Lu::Lu(_) => {}
    }
    let par_plan = sortie.par_plan();
    if !par_plan.is_empty() {
        theme::titre_section(ui, "Par plan");
        egui::Grid::new("ulf_par_plan")
            .num_columns(3)
            .striped(true)
            .show(ui, |ui| {
                for g in par_plan {
                    ui.label(&g.plan);
                    ui.label(&g.nom);
                    ui.label(RichText::new(nombre(g.valeur)).monospace());
                    ui.end_row();
                }
            });
    }
    let globales = sortie.globales();
    if !globales.is_empty() {
        ui.add_space(8.0);
        theme::titre_section(ui, "Global");
        egui::Grid::new("ulf_globales")
            .num_columns(2)
            .striped(true)
            .show(ui, |ui| {
                for g in globales {
                    ui.label(&g.nom);
                    let valeur = if g.nom.starts_with("secondes") {
                        duree(g.valeur)
                    } else {
                        nombre(g.valeur)
                    };
                    ui.label(RichText::new(valeur).monospace());
                    ui.end_row();
                }
            });
    }
}

/// Écarts aux données : une ligne par plan, une colonne par α.
fn ecarts(ui: &mut Ui, sortie: &SortieUlf, id: &str) {
    let ecarts = sortie.ecarts();
    if ecarts.is_empty() {
        ui.label(RichText::new("pas d'écart dans sr.tsv").color(theme::TEXTE_SECONDAIRE));
        return;
    }
    let mut alphas: Vec<&str> = Vec::new();
    let mut plans: Vec<&str> = Vec::new();
    for g in &ecarts {
        if !alphas.contains(&g.alpha.as_str()) {
            alphas.push(&g.alpha);
        }
        if !plans.contains(&g.plan.as_str()) {
            plans.push(&g.plan);
        }
    }
    egui::Grid::new(id)
        .num_columns(alphas.len() + 1)
        .striped(true)
        .show(ui, |ui| {
            ui.label("plan");
            for a in &alphas {
                ui.strong(format!("α = {}", a.replace('.', ",")));
            }
            ui.end_row();
            for p in &plans {
                ui.label(*p);
                for a in &alphas {
                    let v = ecarts.iter().find(|g| g.plan == *p && g.alpha == *a);
                    ui.label(RichText::new(v.map_or("—".to_owned(), |g| nombre(g.valeur))).monospace());
                }
                ui.end_row();
            }
        });
}

fn present(ui: &mut Ui, texte: &str, present: bool) {
    ui.horizontal(|ui| {
        let (signe, couleur) = if present {
            ("✓", theme::TERMINE)
        } else {
            ("○", theme::TEXTE_SECONDAIRE)
        };
        ui.label(RichText::new(signe).color(couleur));
        ui.label(RichText::new(texte).monospace());
    });
}

/// Nombre à quatre chiffres significatifs, virgule décimale.
fn nombre(x: f64) -> String {
    let texte = if x != 0.0 && (x.abs() < 1e-3 || x.abs() >= 1e5) {
        format!("{x:.3e}")
    } else {
        let decimales = (3 - x.abs().log10().floor().max(0.0) as usize).min(3);
        format!("{x:.decimales$}")
    };
    texte.replace('.', ",")
}

/// Durée en secondes, écrite en h, min, s.
fn duree(s: f64) -> String {
    let s = s.round() as u64;
    match (s / 3600, (s % 3600) / 60, s % 60) {
        (0, 0, s) => format!("{s} s"),
        (0, m, s) => format!("{m} min {s:02} s"),
        (h, m, _) => format!("{h} h {m:02} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_et_durees() {
        assert_eq!(nombre(0.1234), "0,123");
        assert_eq!(nombre(12.3456), "12,35");
        assert_eq!(nombre(0.00012), "1,200e-4");
        assert_eq!(nombre(0.0), "0,000");
        assert_eq!(duree(42.4), "42 s");
        assert_eq!(duree(3781.0), "1 h 03 min");
        assert_eq!(duree(179.0), "2 min 59 s");
    }
}
