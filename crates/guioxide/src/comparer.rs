//! Espace Comparer : 2 à 4 résultats d'une même étape d'une séance (étude, essais, fichiers ajoutés) en vues de coupe
//! synchronisées (curseur et cadrage), en aveugle si on veut, notés de 1 à 4 ; notes ajoutées à
//! `derivatives/guioxide/comparaisons.tsv`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::{Rect, RichText, Ui, Vec2};
use guioxide_bids::comparaison::{self, Candidat, Note, Quoi};
use guioxide_bids::{CheminsSession, Essai, maintenant_iso};
use guioxide_data::TableEtiquettes;
use guioxide_geom::{Orientation, PointMonde};
use guioxide_view::coupe::{Couche, Superposition, TypeVue, VueCoupe};
use guioxide_view::theme;

use crate::etapes::{Base, Statut};

/// Nombre maximal de résultats côte à côte.
pub const MAX: usize = 4;

pub struct Comparer {
    quoi: Quoi,
    /// Résultats cochés, par libellé (gardés quand la liste est relue).
    choisis: Vec<String>,
    aveugle: bool,
    graine: u64,
    orientation: Orientation,
    vues: Vec<VueCoupe>,
    /// Note de chaque résultat affiché, par libellé.
    notes: BTreeMap<String, u8>,
    superposition: Superposition,
    etiquettes: BTreeMap<PathBuf, Option<TableEtiquettes>>,
    message: Option<String>,
}

impl Default for Comparer {
    fn default() -> Self {
        Comparer {
            quoi: Quoi::Volume,
            choisis: Vec::new(),
            aveugle: false,
            graine: graine_du_moment(),
            orientation: Orientation::Axiale,
            vues: Vec::new(),
            notes: BTreeMap::new(),
            superposition: Superposition::default(),
            etiquettes: BTreeMap::new(),
            message: None,
        }
    }
}

pub(crate) fn graine_du_moment() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

impl Comparer {
    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        chemins: &CheminsSession,
        essais: &[Essai],
        seance: &str,
        curseur: &mut PointMonde,
    ) {
        let candidats = comparaison::candidats(chemins, essais, self.quoi);
        // Par défaut : les premiers résultats, jusqu'à quatre.
        self.choisis.retain(|l| candidats.iter().any(|c| c.libelle == *l));
        if self.choisis.is_empty() {
            self.choisis = candidats.iter().take(MAX).map(|c| c.libelle.clone()).collect();
        }
        let affiches: Vec<&Candidat> = candidats.iter().filter(|c| self.choisis.contains(&c.libelle)).collect();
        // Case i → résultat ordre[i] (identité hors aveugle).
        let ordre = if self.aveugle {
            comparaison::ordre_aveugle(affiches.len(), self.graine)
        } else {
            (0..affiches.len()).collect()
        };

        egui::Panel::left("comparer_choix")
            .resizable(true)
            .max_size(340.0)
            .default_size(280.0)
            .show(ui, |ui| {
                self.panneau(ui, base, &candidats, &affiches, &ordre, chemins, seance)
            });

        egui::CentralPanel::default().show(ui, |ui| {
            if affiches.len() < 2 {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new(match candidats.len() {
                            0 | 1 => format!(
                                "{} : il faut au moins deux résultats (étude, essais, fichiers ajoutés) pour comparer",
                                self.quoi.libelle()
                            ),
                            _ => "cocher au moins deux résultats".to_owned(),
                        })
                        .color(theme::TEXTE_SECONDAIRE),
                    );
                });
                return;
            }
            self.vues_ui(ui, base, &affiches, &ordre, curseur);
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn panneau(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        candidats: &[Candidat],
        affiches: &[&Candidat],
        ordre: &[usize],
        chemins: &CheminsSession,
        seance: &str,
    ) {
        theme::titre_section(ui, "Comparer");
        ui.horizontal(|ui| {
            for q in [Quoi::Volume, Quoi::Segmentation] {
                if ui.selectable_label(self.quoi == q, q.libelle()).clicked() && self.quoi != q {
                    self.quoi = q;
                    self.choisis.clear();
                    self.notes.clear();
                }
            }
        });
        ui.add_space(4.0);
        theme::titre_section(ui, &format!("Résultats · {} sur {} au plus", self.choisis.len(), MAX));
        for c in candidats {
            let mut coche = self.choisis.contains(&c.libelle);
            let plein = self.choisis.len() >= MAX && !coche;
            let texte = if self.aveugle {
                "résultat masqué".to_owned()
            } else {
                c.libelle.clone()
            };
            if ui
                .add_enabled(!plein, egui::Checkbox::new(&mut coche, texte))
                .on_hover_text(if self.aveugle {
                    String::new()
                } else {
                    c.volume.display().to_string()
                })
                .changed()
            {
                if coche {
                    self.choisis.push(c.libelle.clone());
                } else {
                    self.choisis.retain(|l| *l != c.libelle);
                }
            }
        }
        ui.add_space(6.0);
        theme::titre_section(ui, "Aveugle");
        if ui
            .checkbox(&mut self.aveugle, "étiquettes A–D tirées au hasard")
            .on_hover_text("les noms des résultats sont masqués jusqu'à l'enregistrement des notes")
            .changed()
            && self.aveugle
        {
            self.graine = graine_du_moment();
        }
        if self.aveugle {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("graine {}", self.graine))
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                if ui.small_button("Nouveau tirage").clicked() {
                    self.graine = graine_du_moment();
                }
            });
        }
        ui.add_space(6.0);
        theme::titre_section(ui, "Plan");
        ui.horizontal(|ui| {
            for (o, nom) in Orientation::TOUTES.into_iter().zip(["axial", "coronal", "sagittal"]) {
                if ui.selectable_label(self.orientation == o, nom).clicked() && self.orientation != o {
                    self.orientation = o;
                    self.vues.clear();
                }
            }
        });
        if self.quoi == Quoi::Segmentation {
            ui.add_space(4.0);
            self.superposition.ui(ui, "Segmentation");
        }
        ui.add_space(6.0);
        theme::titre_section(ui, "Notes");
        ui.label(
            RichText::new("1 mauvais · 2 passable · 3 bon · 4 très bon, sous chaque vue")
                .small()
                .color(theme::TEXTE_SECONDAIRE),
        );
        let notes: Vec<(usize, &Candidat, u8)> = ordre
            .iter()
            .enumerate()
            .filter_map(|(case, &i)| {
                let c = affiches.get(i)?;
                Some((case, *c, *self.notes.get(&c.libelle)?))
            })
            .collect();
        let toutes = !affiches.is_empty() && notes.len() == affiches.len();
        if ui
            .add_enabled(toutes, egui::Button::new("Enregistrer"))
            .on_hover_text(
                "écrit les notes dans derivatives/guioxide/comparaisons.tsv ; les résultats sont alors révélés",
            )
            .on_disabled_hover_text("noter chaque résultat affiché")
            .clicked()
        {
            let date = maintenant_iso();
            let lignes: Vec<Note> = notes
                .iter()
                .map(|(case, c, note)| Note {
                    seance: seance.to_owned(),
                    quoi: self.quoi,
                    lettre: if self.aveugle {
                        comparaison::lettre(*case).to_string()
                    } else {
                        String::new()
                    },
                    resultat: c.libelle.clone(),
                    chemin: c.segmentation.clone().unwrap_or_else(|| c.volume.clone()),
                    note: *note,
                    aveugle: self.aveugle,
                    graine: self.graine,
                    operateur: base.operateur.clone(),
                    date: date.clone(),
                })
                .collect();
            let fichier = comparaison::fichier_comparaisons(&chemins.racine_guioxide());
            self.message = Some(match comparaison::ajouter_notes(&fichier, &lignes) {
                Ok(()) => {
                    let revele: Vec<String> = notes
                        .iter()
                        .map(|(case, c, n)| {
                            if self.aveugle {
                                format!("{} = {} : {n}", comparaison::lettre(*case), c.libelle)
                            } else {
                                format!("{} : {n}", c.libelle)
                            }
                        })
                        .collect();
                    self.aveugle = false;
                    format!("notes enregistrées ({}) · {}", fichier.display(), revele.join(" · "))
                }
                Err(e) => format!("⚠ {e}"),
            });
            self.notes.clear();
        }
        if chemins.est_libre() {
            ui.label(
                RichText::new("jeu libre : rien n'est écrit")
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        }
        if let Some(m) = &self.message {
            ui.add_space(4.0);
            ui.label(RichText::new(m).small().color(theme::TEXTE_SECONDAIRE));
        }
    }

    fn vues_ui(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        affiches: &[&Candidat],
        ordre: &[usize],
        curseur: &mut PointMonde,
    ) {
        let n = affiches.len();
        while self.vues.len() < n {
            self.vues.push(VueCoupe::new(TypeVue::Alignee(self.orientation)));
        }
        let zone = ui.available_rect_before_wrap();
        let (colonnes, rangees) = if n <= 2 { (n, 1) } else { (2, 2) };
        let ecart = 4.0;
        let pied = 30.0;
        let (l, h) = (
            (zone.width() - ecart * (colonnes as f32 - 1.0)) / colonnes as f32,
            (zone.height() - ecart * (rangees as f32 - 1.0)) / rangees as f32,
        );
        let mut survolee = None;
        for (case, &i) in ordre.iter().enumerate() {
            let c = affiches[i];
            let (x, y) = ((case % colonnes) as f32, (case / colonnes) as f32);
            let cellule = Rect::from_min_size(zone.min + Vec2::new(x * (l + ecart), y * (h + ecart)), Vec2::new(l, h));
            let vue_rect = Rect::from_min_max(cellule.min, cellule.max - Vec2::new(0.0, pied));
            let mut couches = self.couches(base, c, curseur);
            let reponse = self.vues[case].ui(ui, vue_rect, &mut couches, &[], curseur);
            if reponse.hovered() {
                survolee = Some(case);
            }
            // Titre : lettre (aveugle) ou libellé.
            let titre = if self.aveugle {
                comparaison::lettre(case).to_string()
            } else {
                format!("{} · {}", comparaison::lettre(case), c.libelle)
            };
            ui.painter().text(
                vue_rect.left_top() + Vec2::new(8.0, 22.0),
                egui::Align2::LEFT_TOP,
                titre,
                egui::FontId::proportional(15.0),
                theme::ACCENT,
            );
            // Note sous la vue.
            let pied_rect = Rect::from_min_max(egui::pos2(cellule.min.x, vue_rect.max.y), cellule.max);
            let mut enfant = ui.new_child(egui::UiBuilder::new().max_rect(pied_rect.shrink2(Vec2::new(6.0, 3.0))));
            enfant.horizontal(|ui| {
                ui.label(RichText::new("note").color(theme::TEXTE_SECONDAIRE));
                let note = self.notes.get(&c.libelle).copied();
                for v in 1..=4u8 {
                    if ui.selectable_label(note == Some(v), v.to_string()).clicked() {
                        self.notes.insert(c.libelle.clone(), v);
                    }
                }
            });
        }
        // Cadrage commun : celui de la vue survolée (zoom, déplacement) est imposé aux autres.
        if let Some(s) = survolee {
            let cadrage = self.vues[s].cadrage();
            for (k, v) in self.vues.iter_mut().enumerate() {
                if k != s {
                    v.imposer_cadrage(cadrage);
                }
            }
        }
        ui.advance_cursor_after_rect(zone);
    }

    /// Couches d'un résultat : son volume, et sa segmentation pour une comparaison de segmentations.
    fn couches(&mut self, base: &mut Base, c: &Candidat, curseur: &mut PointMonde) -> Vec<Couche> {
        let mut couches = Vec::new();
        if let Statut::Pret(v) = base.statut(&c.volume) {
            base.placer_curseur(&v, curseur);
            couches.push(Couche::image(v.volume.clone()));
        }
        if let (Some(seg), Some(tsv)) = (&c.segmentation, &c.etiquettes)
            && let Statut::Pret(s) = base.statut(seg)
        {
            let table = self
                .etiquettes
                .entry(tsv.clone())
                .or_insert_with(|| TableEtiquettes::lire(tsv).ok())
                .clone()
                .unwrap_or_default();
            couches.push(Couche {
                volume: s.volume.clone(),
                rendu: self.superposition.etiquettes(table),
                visible: self.superposition.visible,
            });
        }
        couches
    }
}
