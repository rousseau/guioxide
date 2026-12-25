//! Espace Simuler · Benchmark : les jeux du benchmark de gyroxide (atlas dHCP, CRL, macaque, furet, Babofet…) côte à
//! côte. Une mesure choisie en fonction du temps normalisé de chaque jeu (une couleur par jeu, un trait par bras), et le
//! tableau de toutes les mesures, où le meilleur bras de chaque âge est marqué. Une ligne ouvre la session BIDS de
//! l'atlas à cet âge (`docs/donnees.md`, section 4 bis).

use std::path::{Path, PathBuf};

use egui::{Color32, RichText, Ui};
use egui_plot::{HLine, Legend, Line, LineStyle, Plot, PlotPoints, Points};
use guioxide_data::{JeuBenchmark, LigneBenchmark, Sens, lire_benchmark};
use guioxide_view::theme;

/// Couleurs des jeux, dans l'ordre fixe des jeux (palette catégorielle de `tools/scorecard_table.py` de gyroxide).
const SERIES: [Color32; 8] = [
    Color32::from_rgb(0x2a, 0x78, 0xd6),
    Color32::from_rgb(0xeb, 0x68, 0x34),
    Color32::from_rgb(0x1b, 0xaf, 0x7a),
    Color32::from_rgb(0xed, 0xa1, 0x00),
    Color32::from_rgb(0xe8, 0x7b, 0xa4),
    Color32::from_rgb(0x00, 0x83, 0x00),
    Color32::from_rgb(0x62, 0x50, 0xd6),
    Color32::from_rgb(0xe3, 0x49, 0x48),
];

/// Ce que l'écran demande à l'application.
pub enum Action {
    /// Choisir un autre dossier de benchmark.
    Choisir,
    /// Ouvrir le jeu BIDS de l'atlas sur une session (`sub-crl / ses-26`).
    OuvrirSession { bids: PathBuf, session: String },
}

/// Un jeu lu, ou son erreur.
struct Jeu {
    lu: Result<JeuBenchmark, String>,
    visible: bool,
}

/// Benchmark ouvert et choix d'affichage.
#[derive(Default)]
pub struct EcranBenchmark {
    dossier: Option<PathBuf>,
    jeux: Vec<Jeu>,
    erreur: Option<String>,
    /// Colonne de la mesure tracée.
    mesure: Option<String>,
    /// Bras masqués.
    bras_masques: Vec<String>,
}

impl EcranBenchmark {
    /// Lit (ou relit) un dossier de benchmark.
    pub fn ouvrir(&mut self, dossier: &Path) {
        self.dossier = Some(dossier.to_path_buf());
        self.jeux.clear();
        self.erreur = None;
        match lire_benchmark(dossier) {
            Ok(jeux) => {
                self.jeux = jeux
                    .into_iter()
                    .map(|j| Jeu {
                        lu: j.map_err(|e| e.to_string()),
                        visible: true,
                    })
                    .collect();
            }
            Err(e) => self.erreur = Some(e.to_string()),
        }
        let colonnes: Vec<&str> = self
            .lus()
            .flat_map(|j| j.mesures.iter().map(|m| m.colonne.as_str()))
            .collect();
        if self.mesure.as_deref().is_none_or(|m| !colonnes.contains(&m)) {
            // Par défaut : l'écart rigide, sinon la première mesure.
            self.mesure = colonnes
                .iter()
                .find(|c| c.starts_with("dev_rigid_mm"))
                .or(colonnes.first())
                .map(|c| (*c).to_owned());
        }
    }

    fn lus(&self) -> impl Iterator<Item = &JeuBenchmark> {
        self.jeux.iter().filter_map(|j| j.lu.as_ref().ok())
    }

    pub fn ui(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        if self.dossier.is_none() {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(ui.available_height() * 0.35);
                    ui.label(
                        RichText::new(
                            "Benchmark de gyroxide : dossier de travail de `gyroxide bench`, ou un de ses jeux",
                        )
                        .color(theme::TEXTE_SECONDAIRE),
                    );
                    ui.add_space(8.0);
                    if ui.button("Ouvrir un dossier de benchmark…").clicked() {
                        action = Some(Action::Choisir);
                    }
                });
            });
            return action;
        }
        egui::Panel::left("benchmark_jeux")
            .resizable(true)
            .default_size(270.0)
            .max_size(420.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(a) = self.panneau(ui) {
                        action = Some(a);
                    }
                });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(e) = &self.erreur {
                ui.label(RichText::new(e).color(theme::ERREUR));
                return;
            }
            let hauteur = (ui.available_height() * 0.45).max(180.0);
            self.courbe(ui, hauteur);
            ui.add_space(8.0);
            ui.separator();
            if let Some(a) = self.tableau(ui) {
                action = Some(a);
            }
        });
        action
    }

    /// Jeux (visibles ou non), bras, mesure tracée.
    fn panneau(&mut self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.strong("Benchmark");
            if ui.small_button("Changer…").clicked() {
                action = Some(Action::Choisir);
            }
            if ui.small_button("Relire").clicked()
                && let Some(d) = self.dossier.clone()
            {
                self.ouvrir(&d);
            }
        });
        if let Some(d) = &self.dossier {
            ui.label(
                RichText::new(d.display().to_string())
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        }
        ui.add_space(6.0);
        ui.strong("Jeux");
        for (i, jeu) in self.jeux.iter_mut().enumerate() {
            match &jeu.lu {
                Ok(j) => {
                    let texte = RichText::new(format!("{} · {} âges · {}", j.nom, ages(j).len(), j.unite))
                        .color(SERIES[i % SERIES.len()]);
                    let commits = j
                        .commits
                        .iter()
                        .map(|(o, c)| format!("{o} {}", &c[..c.len().min(7)]))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let aide = if commits.is_empty() {
                        format!("{}\nprovenance.json absent", j.dossier.display())
                    } else {
                        format!("{}\n{commits}", j.dossier.display())
                    };
                    ui.checkbox(&mut jeu.visible, texte).on_hover_text(aide);
                }
                Err(e) => {
                    ui.label(RichText::new(format!("✗ {e}")).small().color(theme::ERREUR));
                }
            }
        }
        let bras = self.tous_bras();
        if bras.len() > 1 {
            ui.add_space(6.0);
            ui.strong("Bras");
            for (k, b) in bras.iter().enumerate() {
                let mut visible = !self.bras_masques.contains(b);
                let texte = format!("{b} {}", trait_du_bras(k).1);
                if ui.checkbox(&mut visible, texte).changed() {
                    if visible {
                        self.bras_masques.retain(|x| x != b);
                    } else {
                        self.bras_masques.push(b.clone());
                    }
                }
            }
        }
        ui.add_space(6.0);
        ui.strong("Mesure tracée");
        let mut vues: Vec<(String, String, Sens)> = Vec::new();
        for j in self.lus() {
            for m in &j.mesures {
                if !vues.iter().any(|(c, _, _)| *c == m.colonne) {
                    vues.push((m.colonne.clone(), m.titre.clone(), m.sens));
                }
            }
        }
        for (colonne, titre, sens) in vues {
            let choisie = self.mesure.as_deref() == Some(colonne.as_str());
            if ui
                .selectable_label(choisie, titre)
                .on_hover_text(format!("{colonne} · {}", libelle_sens(sens)))
                .clicked()
            {
                self.mesure = Some(colonne);
            }
        }
        action
    }

    /// La mesure choisie en fonction du temps normalisé : une couleur par jeu, un trait par bras.
    fn courbe(&self, ui: &mut Ui, hauteur: f32) {
        let Some(colonne) = self.mesure.clone() else {
            ui.label(RichText::new("aucune mesure dans les rapports").color(theme::TEXTE_SECONDAIRE));
            return;
        };
        let titre = self
            .lus()
            .flat_map(|j| j.mesures.iter())
            .find(|m| m.colonne == colonne)
            .map(|m| (m.titre.clone(), m.sens));
        let (titre, sens) = titre.unwrap_or((colonne.clone(), Sens::Neutre));
        ui.horizontal(|ui| {
            ui.strong(&titre);
            ui.label(RichText::new(libelle_sens(sens)).small().color(theme::TEXTE_SECONDAIRE));
        });
        let tous_bras = self.tous_bras();
        Plot::new("benchmark_courbe")
            .height(hauteur)
            .x_axis_label("temps normalisé du jeu (0 : premier âge du manifeste, 1 : dernier)")
            .legend(Legend::default())
            .show_background(false)
            .show(ui, |p| {
                if sens == Sens::Un {
                    p.hline(HLine::new("atlas (1)", 1.0).color(theme::TEXTE_SECONDAIRE));
                }
                for (i, jeu) in self.jeux.iter().enumerate() {
                    let (Ok(j), true) = (&jeu.lu, jeu.visible) else {
                        continue;
                    };
                    let Some(m) = j.indice_mesure(&colonne) else {
                        continue;
                    };
                    let couleur = SERIES[i % SERIES.len()];
                    for bras in j.bras() {
                        if self.bras_masques.iter().any(|b| b == bras) {
                            continue;
                        }
                        let k = tous_bras.iter().position(|b| b == bras).unwrap_or(0);
                        let mut points: Vec<[f64; 2]> = j
                            .lignes
                            .iter()
                            .filter(|l| l.bras == bras)
                            .filter_map(|l| Some([l.t?, l.valeurs[m]?]))
                            .collect();
                        points.sort_by(|a, b| a[0].total_cmp(&b[0]));
                        let nom = format!("{} · {bras}", j.nom);
                        p.line(
                            Line::new(nom.clone(), PlotPoints::new(points.clone()))
                                .color(couleur)
                                .style(trait_du_bras(k).0),
                        );
                        p.points(Points::new(nom, PlotPoints::new(points)).color(couleur).radius(2.5));
                    }
                }
            });
    }

    fn tous_bras(&self) -> Vec<String> {
        let mut b: Vec<String> = Vec::new();
        for j in self.lus() {
            for x in j.bras() {
                if !b.iter().any(|y| y == x) {
                    b.push(x.to_owned());
                }
            }
        }
        b
    }

    /// Toutes les mesures, une ligne par jeu, âge et bras ; le meilleur bras de chaque âge en couleur.
    fn tableau(&self, ui: &mut Ui) -> Option<Action> {
        let mut action = None;
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            for (i, jeu) in self.jeux.iter().enumerate() {
                let (Ok(j), true) = (&jeu.lu, jeu.visible) else {
                    continue;
                };
                ui.add_space(4.0);
                ui.label(RichText::new(&j.nom).strong().color(SERIES[i % SERIES.len()]));
                egui::Grid::new(("benchmark_tableau", i))
                    .striped(true)
                    .spacing([14.0, 3.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("âge ({})", j.unite)).small().strong());
                        ui.label(RichText::new("bras").small().strong());
                        for m in &j.mesures {
                            let choisie = self.mesure.as_deref() == Some(m.colonne.as_str());
                            let t = RichText::new(court(&m.colonne)).small().strong();
                            ui.label(if choisie { t.color(theme::ACCENT) } else { t })
                                .on_hover_text(format!("{} · {}", m.titre, libelle_sens(m.sens)));
                        }
                        ui.label("");
                        ui.end_row();
                        let lignes = lignes_triees(j, &self.bras_masques);
                        for l in &lignes {
                            ui.label(&l.age);
                            ui.label(&l.bras);
                            for (k, m) in j.mesures.iter().enumerate() {
                                let texte = match l.valeurs[k] {
                                    Some(v) => format_valeur(v),
                                    None => "n/a".to_owned(),
                                };
                                let texte = RichText::new(texte).monospace();
                                let meilleur = l.valeurs[k].is_some() && meilleur_bras(&lignes, l, k, m.sens);
                                ui.label(if meilleur {
                                    texte.color(theme::TERMINE).strong()
                                } else {
                                    texte
                                });
                            }
                            match j.libelle_session(l) {
                                Some(session) => {
                                    if ui
                                        .small_button("Ouvrir")
                                        .on_hover_text(format!("{session} dans Examiner (atlas, surfaces, simulation)"))
                                        .clicked()
                                        && let Some(bids) = j.bids.clone()
                                    {
                                        action = Some(Action::OuvrirSession { bids, session });
                                    }
                                }
                                None => {
                                    ui.label(RichText::new("pas de BIDS").small().color(theme::TEXTE_SECONDAIRE));
                                }
                            }
                            ui.end_row();
                        }
                    });
            }
        });
        action
    }
}

/// Lignes visibles d'un jeu, triées par âge puis par bras.
fn lignes_triees<'a>(j: &'a JeuBenchmark, masques: &[String]) -> Vec<&'a LigneBenchmark> {
    let mut lignes: Vec<&LigneBenchmark> = j.lignes.iter().filter(|l| !masques.contains(&l.bras)).collect();
    lignes.sort_by(|a, b| {
        a.age_num()
            .unwrap_or(f64::INFINITY)
            .total_cmp(&b.age_num().unwrap_or(f64::INFINITY))
            .then_with(|| a.bras.cmp(&b.bras))
    });
    lignes
}

/// Vrai si `l` a la valeur la plus proche de l'idéal pour la mesure `k` parmi les bras visibles du même âge, et fait
/// strictement mieux qu'au moins un autre (une égalité générale ne marque personne).
fn meilleur_bras(lignes: &[&LigneBenchmark], l: &LigneBenchmark, k: usize, sens: Sens) -> bool {
    let rivaux: Vec<f64> = lignes
        .iter()
        .filter(|x| x.age == l.age)
        .filter_map(|x| sens.ecart(x.valeurs[k]?))
        .collect();
    let (Some(e), true) = (l.valeurs[k].and_then(|v| sens.ecart(v)), rivaux.len() > 1) else {
        return false;
    };
    rivaux.iter().all(|r| e <= *r) && rivaux.iter().any(|r| e < *r)
}

fn ages(j: &JeuBenchmark) -> Vec<&str> {
    let mut a: Vec<&str> = Vec::new();
    for l in &j.lignes {
        if !a.contains(&l.age.as_str()) {
            a.push(&l.age);
        }
    }
    a
}

/// Trait du k-ième bras : plein, tirets, pointillés.
fn trait_du_bras(k: usize) -> (LineStyle, &'static str) {
    match k % 3 {
        0 => (LineStyle::Solid, "───"),
        1 => (LineStyle::dashed_loose(), "─ ─"),
        _ => (LineStyle::dotted_loose(), "· · ·"),
    }
}

fn libelle_sens(sens: Sens) -> &'static str {
    match sens {
        Sens::Bas => "plus bas = mieux",
        Sens::Un => "viser 1 (atlas)",
        Sens::Haut => "plus haut = mieux",
        Sens::Neutre => "sens non décrit",
    }
}

/// En-tête court d'une colonne : `dev_rigid_mm.s50.rms` → `dev_rigid s50`, `gi.ratio` → `gi`.
fn court(colonne: &str) -> String {
    let c = colonne
        .trim_end_matches(".ratio")
        .trim_end_matches(".rms")
        .trim_start_matches("diagnostics.")
        .replace("_mm", "");
    c.replace('.', " ")
}

fn format_valeur(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e6 {
        format!("{v:.0}")
    } else if v.abs() >= 100.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ligne(age: &str, bras: &str, v: f64) -> LigneBenchmark {
        LigneBenchmark {
            age: age.into(),
            t: Some(0.0),
            bras: bras.into(),
            valeurs: vec![Some(v)],
        }
    }

    #[test]
    fn meilleur_bras_par_age() {
        let a = ligne("26", "measured", 0.97);
        let b = ligne("26", "persistence", 0.88);
        let c = ligne("30", "measured", 1.4);
        let lignes = vec![&a, &b, &c];
        assert!(meilleur_bras(&lignes, &a, 0, Sens::Un));
        assert!(!meilleur_bras(&lignes, &b, 0, Sens::Un));
        assert!(meilleur_bras(&lignes, &b, 0, Sens::Bas));
        assert!(
            !meilleur_bras(&lignes, &c, 0, Sens::Un),
            "seul à son âge : rien à comparer"
        );
        assert!(!meilleur_bras(&lignes, &a, 0, Sens::Neutre));
        let d = ligne("30", "persistence", 1.4);
        let egales = vec![&c, &d];
        assert!(
            !meilleur_bras(&egales, &c, 0, Sens::Un),
            "égalité : personne n'est marqué"
        );
    }

    #[test]
    fn en_tetes_courts_et_valeurs() {
        assert_eq!(court("dev_rigid_mm.s50.rms"), "dev_rigid s50");
        assert_eq!(court("gi.ratio"), "gi");
        assert_eq!(court("diagnostics.n_inverted"), "n_inverted");
        assert_eq!(format_valeur(3.0), "3");
        assert_eq!(format_valeur(0.97321), "0.973");
        assert_eq!(format_valeur(1234.56), "1234.6");
    }
}
