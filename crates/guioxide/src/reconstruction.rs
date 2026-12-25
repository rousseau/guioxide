//! Onglet 2 · Reconstruction : sous-étapes (masques, SVR et mouvement, segmentation), vue triplanaire, courbe de
//! mouvement par coupe, table des étiquettes avec leurs volumes.

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{RichText, Ui};
use egui_plot::{Legend, Line, Plot, PlotPoints, Points, VLine};
use guioxide_bids::{CheminsSession, Etape, EtatEtape, Session};
use guioxide_data::{PointMouvement, TableEtiquettes, mouvement_par_coupe};
use guioxide_geom::{PointMonde, Volume};
use guioxide_view::coupe::{Couche, Rendu, Superposition, Triplanaire};
use guioxide_view::{pastille_etat, theme};

use crate::etapes::{
    Base, CONTOUR, DonneesSession, Fichier, Statut, ligne_couche, message_central, nom_court, panneau_curseur,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SousEtape {
    Masques,
    Svr,
    Segmentation,
}

impl SousEtape {
    const TOUTES: [SousEtape; 3] = [SousEtape::Masques, SousEtape::Svr, SousEtape::Segmentation];

    fn libelle(self) -> &'static str {
        match self {
            SousEtape::Masques => "2a Masques",
            SousEtape::Svr => "2b Reconstruction et mouvement",
            SousEtape::Segmentation => "2c Segmentation",
        }
    }

    /// Ce que montre la sous-étape, sous les onglets.
    fn description(self) -> &'static str {
        match self {
            SousEtape::Masques => "masque du cerveau de chaque pile (medx fetalbet), en contour sur la pile",
            SousEtape::Svr => "volume reconstruit (medx svr) et mouvement estimé de chaque coupe",
            SousEtape::Segmentation => "étiquettes (medx bounti) sur le volume reconstruit, et leurs volumes",
        }
    }
}

pub struct Reconstruction {
    sous_etape: SousEtape,
    /// Une vue triplanaire par sous-étape (cadrage propre à chacune : piles et volume n'ont pas la même boîte).
    triplanaires: [Triplanaire; 3],
    /// Pile montrée en 2a, son fenêtrage, volume de son masque (cm³) par volume lu.
    pile_masque: usize,
    fenetre_pile: Option<(f32, f32)>,
    volume_masque: Option<(usize, f64)>,
    fenetre: Option<(f32, f32)>,
    /// Masque (2a) ou segmentation (2c) : visible, opacité, plein ou contour.
    superposition: Superposition,
    etiquettes: Option<Fichier<TableEtiquettes>>,
    /// Volume (cm³) de chaque étiquette, calculé une fois par segmentation lue.
    volumes: Option<(usize, BTreeMap<u32, f64>)>,
    /// Pile montrée sur la courbe de mouvement ; `None` : toutes, bout à bout.
    pile_mouvement: Option<String>,
    mouvement: Option<Vec<PointMouvement>>,
}

impl Default for Reconstruction {
    fn default() -> Self {
        Reconstruction {
            // `GUIOXIDE_SOUS_ETAPE=a|b|c` : sous-étape d'emblée (captures de contrôle).
            sous_etape: match std::env::var("GUIOXIDE_SOUS_ETAPE").as_deref() {
                Ok("a") => SousEtape::Masques,
                Ok("c") => SousEtape::Segmentation,
                _ => SousEtape::Svr,
            },
            triplanaires: Default::default(),
            pile_masque: 0,
            fenetre_pile: None,
            volume_masque: None,
            fenetre: None,
            superposition: Superposition::default(),
            etiquettes: None,
            volumes: None,
            pile_mouvement: None,
            mouvement: None,
        }
    }
}

/// Mouvement par coupe de la session (voir [`guioxide_data::mouvement_par_coupe`]).
fn mouvement_session(donnees: &DonneesSession) -> Vec<PointMouvement> {
    let Some(lignes) = donnees.mouvement.lu() else {
        return Vec::new();
    };
    let geometrie = |pile: &str| {
        let (dims, affine) = donnees.geometries.get(pile)?.as_ref().ok()?;
        Some((*dims, affine.0))
    };
    mouvement_par_coupe(lignes, geometrie, donnees.qualite.lu().map(Vec::as_slice))
}

/// Volume (cm³) de chaque étiquette non nulle.
pub(crate) fn volumes_etiquettes(volume: &Volume) -> BTreeMap<u32, f64> {
    let mut comptes = BTreeMap::<u32, usize>::new();
    for v in volume.voxels() {
        let i = v.round();
        if i >= 1.0 {
            *comptes.entry(i as u32).or_default() += 1;
        }
    }
    let voxel_cm3 = volume.affine().volume_voxel() / 1000.0;
    comptes.into_iter().map(|(i, n)| (i, n as f64 * voxel_cm3)).collect()
}

impl Reconstruction {
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        base: &mut Base,
        donnees: &DonneesSession,
        session: &Session,
        chemins: &CheminsSession,
        curseur: &mut PointMonde,
    ) {
        let (svr, seg) = (base.statut(&chemins.svr()), base.statut(&chemins.segmentation()));
        let total_t2w = session.piles.iter().filter(|p| p.contraste == "T2w").count();
        let masques_presents = session
            .piles
            .iter()
            .filter(|p| p.contraste == "T2w" && chemins.masque(p).exists())
            .count();
        let etiquettes = self.etiquettes.get_or_insert_with(|| {
            let tsv = chemins.etiquettes();
            if tsv.exists() {
                match TableEtiquettes::lire(&tsv) {
                    Ok(t) => Fichier::Lu(t),
                    Err(e) => Fichier::Erreur(e.to_string()),
                }
            } else {
                Fichier::Absent
            }
        });
        let table = etiquettes.lu().cloned().unwrap_or_default();
        let erreur_etiquettes = etiquettes.erreur().map(str::to_owned);
        if let Some(v) = svr.pret().or(seg.pret()) {
            base.placer_curseur(v, curseur);
        }
        if let Some(v) = seg.pret()
            && self
                .volumes
                .as_ref()
                .is_none_or(|(p, _)| *p != Arc::as_ptr(&v.volume) as usize)
        {
            self.volumes = Some((Arc::as_ptr(&v.volume) as usize, volumes_etiquettes(&v.volume)));
        }
        let mouvement = self.mouvement.get_or_insert_with(|| mouvement_session(donnees));
        self.superposition.raccourcis(ui.ctx());

        // Couches de la sous-étape : pile et contour de son masque (2a), volume reconstruit (2b), volume et
        // étiquettes (2c).
        let t2w: Vec<&guioxide_bids::Pile> = session.piles.iter().filter(|p| p.contraste == "T2w").collect();
        self.pile_masque = self.pile_masque.min(t2w.len().saturating_sub(1));
        let (pile, masque) = match t2w.get(self.pile_masque) {
            Some(p) => (base.statut(&p.chemin), base.statut(&chemins.masque(p))),
            None => (Statut::Absent, Statut::Absent),
        };
        // Origine affichée de chaque couche : l'outil, ou « ajouté » pour un fichier ajouté à la main.
        let chemin_masque = t2w.get(self.pile_masque).map(|p| chemins.masque(p)).unwrap_or_default();
        let origine_pile = t2w
            .get(self.pile_masque)
            .map_or("sourcedata", |p| chemins.origine(&p.chemin, "sourcedata"));
        let origine_svr = chemins.origine(&chemins.svr(), "medx-svr");
        let mut couches = Vec::new();
        match self.sous_etape {
            SousEtape::Masques => {
                if let Some(v) = pile.pret() {
                    couches.push(Couche {
                        volume: v.volume.clone(),
                        rendu: Rendu::Image {
                            fenetre: self.fenetre_pile,
                        },
                        visible: true,
                    });
                }
                if let Some(v) = masque.pret() {
                    couches.push(Couche {
                        volume: v.volume.clone(),
                        rendu: Rendu::Contour { couleur: CONTOUR },
                        visible: self.superposition.visible,
                    });
                }
            }
            SousEtape::Svr | SousEtape::Segmentation => {
                if let Some(v) = svr.pret() {
                    couches.push(Couche {
                        volume: v.volume.clone(),
                        rendu: Rendu::Image { fenetre: self.fenetre },
                        visible: true,
                    });
                }
                if let (SousEtape::Segmentation, Some(v)) = (self.sous_etape, seg.pret()) {
                    couches.push(Couche {
                        volume: v.volume.clone(),
                        rendu: self.superposition.etiquettes(table.clone()),
                        visible: self.superposition.visible,
                    });
                }
            }
        }

        let etat = |s: SousEtape| match s {
            SousEtape::Masques => match masques_presents {
                0 => EtatEtape::NonFaite,
                n if n == total_t2w => EtatEtape::Terminee,
                _ => EtatEtape::EnCours,
            },
            SousEtape::Svr => match (&svr, donnees.mouvement.erreur()) {
                (Statut::Erreur(e), _) => EtatEtape::Erreur(e.clone()),
                (_, Some(e)) => EtatEtape::Erreur(e.to_owned()),
                (Statut::Absent, _) => EtatEtape::NonFaite,
                _ => EtatEtape::Terminee,
            },
            SousEtape::Segmentation => match &seg {
                Statut::Erreur(e) => EtatEtape::Erreur(e.clone()),
                Statut::Absent => EtatEtape::NonFaite,
                _ => EtatEtape::Terminee,
            },
        };

        egui::Panel::top("reco_sous_etapes").show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                for s in SousEtape::TOUTES {
                    pastille_etat(ui, &etat(s));
                    ui.selectable_value(&mut self.sous_etape, s, s.libelle());
                    ui.add_space(12.0);
                }
                ui.separator();
                ui.label(
                    RichText::new(self.sous_etape.description())
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
            });
            ui.add_space(2.0);
        });
        egui::Panel::left("reco_couches")
            .max_size(480.0)
            .resizable(true)
            .default_size(290.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    theme::titre_section(ui, "Couches");
                    match self.sous_etape {
                        SousEtape::Masques => {
                            ligne_couche(ui, "Pile", origine_pile, &pile);
                            ligne_couche(ui, "Masque", chemins.origine(&chemin_masque, "medx-fetalbet"), &masque);
                            if masque.pret().is_some() {
                                ui.checkbox(&mut self.superposition.visible, "Contour du masque")
                                    .on_hover_text("touche O");
                            }
                        }
                        SousEtape::Svr => ligne_couche(ui, "Volume reconstruit", origine_svr, &svr),
                        SousEtape::Segmentation => {
                            ligne_couche(ui, "Volume reconstruit", origine_svr, &svr);
                            ligne_couche(
                                ui,
                                "Segmentation",
                                chemins.origine(&chemins.segmentation(), "medx-bounti"),
                                &seg,
                            );
                            if seg.pret().is_some() {
                                self.superposition.ui(ui, "Segmentation");
                            }
                            if let Some(e) = &erreur_etiquettes {
                                ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
                            }
                        }
                    }
                    if self.sous_etape == SousEtape::Masques {
                        ui.add_space(8.0);
                        theme::titre_section(ui, &format!("Piles · masques {masques_presents} / {total_t2w}"));
                        for (i, p) in t2w.iter().enumerate() {
                            let present = chemins.masque(p).exists();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(if present { "✓" } else { "○" }).color(if present {
                                    theme::TERMINE
                                } else {
                                    theme::TEXTE_SECONDAIRE
                                }));
                                if ui
                                    .selectable_label(
                                        i == self.pile_masque,
                                        RichText::new(nom_court(&p.nom, chemins.prefixe())).monospace(),
                                    )
                                    .clicked()
                                {
                                    self.pile_masque = i;
                                    self.fenetre_pile = None;
                                    self.triplanaires[0].recadrer();
                                }
                            });
                        }
                    }
                });
            });
        egui::Panel::right("reco_parametres")
            .max_size(480.0)
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    theme::titre_section(ui, self.sous_etape.libelle());
                    match self.sous_etape {
                        SousEtape::Masques => {
                            ui.label(format!("Masques fetalbet : {masques_presents} / {total_t2w} piles T2w"));
                            if let Some(v) = masque.pret() {
                                let cle = Arc::as_ptr(&v.volume) as usize;
                                if self.volume_masque.is_none_or(|(c, _)| c != cle) {
                                    let voxels = v.volume.voxels().iter().filter(|x| **x > 0.5).count();
                                    let cm3 = voxels as f64 * v.volume.affine().volume_voxel() / 1000.0;
                                    self.volume_masque = Some((cle, cm3));
                                }
                                if let Some((_, cm3)) = self.volume_masque {
                                    ui.label(format!("Volume du masque (pile affichée) : {} cm³", virgule(cm3)));
                                }
                            }
                            ui.label(
                                RichText::new(
                                    "Le contour orange doit suivre le cerveau sur toutes les coupes qui le montrent : \
                                     une coupe hors du masque n'entre pas dans la reconstruction.",
                                )
                                .small()
                                .color(theme::TEXTE_SECONDAIRE),
                            );
                        }
                        SousEtape::Svr => {
                            parametres(ui, &donnees.parametres);
                            ui.add_space(6.0);
                            resume_mouvement(ui, mouvement, donnees);
                        }
                        SousEtape::Segmentation => {
                            if let Some((_, volumes)) = &self.volumes {
                                let total: f64 = volumes.values().sum();
                                ui.label(format!(
                                    "Volume segmenté : {} cm³",
                                    format!("{total:.1}").replace('.', ",")
                                ));
                            } else {
                                ui.label(RichText::new("pas de segmentation lue").color(theme::TEXTE_SECONDAIRE));
                            }
                        }
                    }
                    ui.add_space(8.0);
                    match self.sous_etape {
                        SousEtape::Masques => {
                            panneau_curseur(ui, curseur, &[("pile", pile.pret()), ("masque", masque.pret())])
                        }
                        _ => panneau_curseur(ui, curseur, &[("volume", svr.pret()), ("segmentation", seg.pret())]),
                    }
                    ui.add_space(12.0);
                    base.valider(ui, Etape::Reconstruction, chemins);
                });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            if couches.is_empty() {
                match self.sous_etape {
                    SousEtape::Masques => message_central(ui, &[("Pile", &pile), ("Masque", &masque)]),
                    SousEtape::Svr => message_central(ui, &[("Volume reconstruit", &svr)]),
                    SousEtape::Segmentation => {
                        message_central(ui, &[("Volume reconstruit", &svr), ("Segmentation", &seg)])
                    }
                }
                return;
            }
            let pile_mouvement = &mut self.pile_mouvement;
            let sous_etape = self.sous_etape;
            let volumes = self.volumes.as_ref().map(|(_, v)| v);
            let triplanaire = &mut self.triplanaires[sous_etape as usize];
            triplanaire.ui(ui, &mut couches, &[], curseur, |ui, case| {
                let mut enfant = ui.new_child(egui::UiBuilder::new().max_rect(case.shrink(8.0)));
                match sous_etape {
                    SousEtape::Masques => {
                        enfant.label(
                            RichText::new("Contour orange : masque du cerveau de la pile (medx fetalbet)")
                                .color(theme::TEXTE_SECONDAIRE),
                        );
                    }
                    SousEtape::Svr => {
                        courbe_mouvement(&mut enfant, mouvement, pile_mouvement, chemins.prefixe(), donnees)
                    }
                    SousEtape::Segmentation => match volumes {
                        Some(v) => {
                            theme::titre_section(&mut enfant, "Étiquettes");
                            egui::ScrollArea::vertical().show(&mut enfant, |ui| table_etiquettes(ui, &table, v));
                        }
                        None => {
                            enfant.label(RichText::new("pas de segmentation lue").color(theme::TEXTE_SECONDAIRE));
                        }
                    },
                }
            });
        });
        if let Some(Couche {
            rendu: Rendu::Image { fenetre },
            ..
        }) = couches.first()
        {
            match self.sous_etape {
                SousEtape::Masques => self.fenetre_pile = *fenetre,
                _ => self.fenetre = *fenetre,
            }
        }
    }
}

/// Paramètres de la reconstruction (`desc-svr_T2w.json`), clé par clé.
fn parametres(ui: &mut Ui, fichier: &Fichier<serde_json::Value>) {
    match fichier {
        Fichier::Absent => {
            ui.label(RichText::new("Paramètres : desc-svr_T2w.json absent").color(theme::TEXTE_SECONDAIRE));
        }
        Fichier::Erreur(e) => {
            ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
        }
        Fichier::Lu(valeur) => {
            egui::Grid::new("parametres_svr")
                .num_columns(2)
                .striped(true)
                .show(ui, |ui| {
                    let entrees: Vec<(String, &serde_json::Value)> = match valeur.as_object() {
                        Some(o) => o.iter().map(|(k, v)| (k.clone(), v)).collect(),
                        None => vec![("valeur".to_owned(), valeur)],
                    };
                    for (cle, v) in entrees {
                        ui.label(RichText::new(cle).monospace());
                        let complet = match v {
                            serde_json::Value::String(s) => s.clone(),
                            autre => autre.to_string(),
                        };
                        // Valeur courte : les chemins réduits à leur nom de fichier, le reste au survol.
                        ui.add(egui::Label::new(valeur_courte(v)).truncate())
                            .on_hover_text(complet);
                        ui.end_row();
                    }
                });
        }
    }
}

fn resume_mouvement(ui: &mut Ui, mouvement: &[PointMouvement], donnees: &DonneesSession) {
    match &donnees.mouvement {
        Fichier::Absent => {
            ui.label(RichText::new("Mouvement : desc-svr_motion.tsv absent").color(theme::TEXTE_SECONDAIRE));
        }
        Fichier::Erreur(e) => {
            ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
        }
        Fichier::Lu(lignes) => {
            let max_t = mouvement.iter().map(|p| p.translation_mm).fold(0.0, f64::max);
            let max_r = mouvement.iter().map(|p| p.rotation_deg).fold(0.0, f64::max);
            let moy_t = mouvement.iter().map(|p| p.translation_mm).sum::<f64>() / mouvement.len().max(1) as f64;
            ui.label(format!(
                "{} coupes · translation moyenne {} mm, maximale {} mm",
                mouvement.len(),
                virgule(moy_t),
                virgule(max_t)
            ));
            ui.label(format!("rotation maximale {}°", virgule(max_r)));
            let omises = lignes.len() - mouvement.len();
            if omises > 0 {
                ui.label(
                    RichText::new(format!(
                        "{omises} coupe(s) omise(s) : pile inconnue ou géométrie illisible"
                    ))
                    .color(theme::ACCENT),
                );
            }
        }
    }
}

/// Valeur d'un paramètre en une ligne : chemins réduits à leur nom de fichier, listes à leurs éléments.
fn valeur_courte(v: &serde_json::Value) -> String {
    // Un chemin seul (sans espace) : son nom de fichier ; une ligne de commande reste entière.
    let nom = |s: &str| match s.contains(char::is_whitespace) {
        true => s.to_owned(),
        false => s.rsplit('/').next().unwrap_or(s).to_owned(),
    };
    match v {
        serde_json::Value::String(s) => nom(s),
        serde_json::Value::Array(a) => a
            .iter()
            .map(|x| match x {
                serde_json::Value::String(s) => nom(s),
                autre => autre.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", "),
        autre => autre.to_string(),
    }
}

fn virgule(x: f64) -> String {
    format!("{x:.1}").replace('.', ",")
}

/// Courbe de mouvement : translation (mm) et rotation (°) par coupe ; coupes exclues en couleur ; une pile ou toutes.
fn courbe_mouvement(
    ui: &mut Ui,
    mouvement: &[PointMouvement],
    pile: &mut Option<String>,
    prefixe: &str,
    donnees: &DonneesSession,
) {
    if mouvement.is_empty() {
        let texte = match &donnees.mouvement {
            Fichier::Lu(_) => "Mouvement : aucune coupe d'une pile connue",
            Fichier::Erreur(_) => "Mouvement illisible (voir les paramètres)",
            Fichier::Absent => "Pas de mouvement (desc-svr_motion.tsv) dans la sortie choisie",
        };
        ui.centered_and_justified(|ui| ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE)));
        return;
    }
    let mut piles: Vec<&str> = mouvement.iter().map(|p| p.stack.as_str()).collect();
    piles.dedup();
    ui.horizontal(|ui| {
        ui.label("Mouvement");
        egui::ComboBox::from_id_salt("pile_mouvement")
            .selected_text(pile.as_deref().map_or("toutes les piles", |p| nom_court(p, prefixe)))
            .show_ui(ui, |ui| {
                ui.selectable_value(pile, None, "toutes les piles");
                for p in &piles {
                    ui.selectable_value(pile, Some((*p).to_owned()), nom_court(p, prefixe));
                }
            });
    });
    // Abscisse : indice de coupe dans la pile, ou rang global quand toutes les piles sont mises bout à bout.
    let choisis: Vec<(f64, &PointMouvement)> = match pile {
        Some(p) => mouvement
            .iter()
            .filter(|m| &m.stack == p)
            .map(|m| (m.slice as f64, m))
            .collect(),
        None => mouvement.iter().enumerate().map(|(i, m)| (i as f64, m)).collect(),
    };
    let serie = |f: fn(&PointMouvement) -> f64| PlotPoints::new(choisis.iter().map(|(x, m)| [*x, f(m)]).collect());
    let exclues: Vec<[f64; 2]> = choisis
        .iter()
        .filter(|(_, m)| m.excluded)
        .map(|(x, m)| [*x, m.translation_mm])
        .collect();
    let limites: Vec<f64> = if pile.is_none() {
        choisis
            .windows(2)
            .filter(|w| w[0].1.stack != w[1].1.stack)
            .map(|w| w[1].0 - 0.5)
            .collect()
    } else {
        Vec::new()
    };
    Plot::new("courbe_mouvement")
        .legend(Legend::default())
        .x_axis_label(if pile.is_some() {
            "coupe"
        } else {
            "coupe (piles bout à bout)"
        })
        .show_background(false)
        .show(ui, |p| {
            p.line(Line::new("translation (mm)", serie(|m| m.translation_mm)).color(theme::TERMINE));
            p.line(Line::new("rotation (°)", serie(|m| m.rotation_deg)).color(theme::ACCENT));
            if !exclues.is_empty() {
                p.points(Points::new("exclues", exclues).color(theme::ERREUR).radius(3.0));
            }
            for x in limites {
                p.vline(VLine::new("", x).color(theme::BORDURE));
            }
        });
}

/// Étiquettes : couleur, indice, nom, volume (cm³).
fn table_etiquettes(ui: &mut Ui, table: &TableEtiquettes, volumes: &BTreeMap<u32, f64>) {
    let mut indices: std::collections::BTreeSet<u32> = table.etiquettes.keys().copied().filter(|&i| i > 0).collect();
    indices.extend(volumes.keys());
    egui::Grid::new("etiquettes")
        .num_columns(4)
        .spacing([6.0, 2.0])
        .show(ui, |ui| {
            for i in indices {
                let [r, g, b] = table.couleur(i);
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(12.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
                ui.label(RichText::new(i.to_string()).monospace());
                let e = table.etiquettes.get(&i);
                let nom = e
                    .map(|e| e.abreviation.clone().unwrap_or_else(|| e.nom.clone()))
                    .unwrap_or_default();
                let reponse = ui.label(nom);
                if let Some(e) = e {
                    reponse.on_hover_text(&e.nom);
                }
                let v = volumes.get(&i).copied().unwrap_or(0.0);
                ui.label(
                    RichText::new(format!("{} cm³", format!("{v:.2}").replace('.', ",")))
                        .monospace()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                ui.end_row();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use guioxide_geom::Affine;

    use guioxide_data::{MouvementCoupe, QualiteCoupe};
    use std::collections::HashMap;

    #[test]
    fn mouvement_par_coupe_au_centre_de_chaque_coupe() {
        // Pile 3 × 3 × 2 de voxels 1 mm, centre de la coupe k en (1, 1, k).
        let geometries = HashMap::from([("p".to_owned(), Ok(([3, 3, 2], Affine::IDENTITE)))]);
        // Coupe 0 : translation (3, 4, 0) ; coupe 1 : rotation de 90° autour de z (autour de l'origine monde).
        let mut t = Affine::IDENTITE;
        (t.0[0][3], t.0[1][3]) = (3.0, 4.0);
        let r = Affine([
            [0.0, -1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let ligne = |stack: &str, slice, matrice: Affine| MouvementCoupe {
            stack: stack.into(),
            slice,
            matrice: matrice.0,
        };
        let qualite = |slice, excluded| QualiteCoupe {
            stack: "p".into(),
            slice,
            registered: true,
            score_before: None,
            score_after: None,
            n_registrations: None,
            correction_rms_mm: None,
            excluded,
            reason: None,
        };
        let donnees = DonneesSession {
            qualite: Fichier::Lu(vec![qualite(0, false), qualite(1, true)]),
            qualite_acquisition: Fichier::Absent,
            mouvement: Fichier::Lu(vec![ligne("p", 0, t), ligne("p", 1, r), ligne("inconnue", 0, t)]),
            parametres: Fichier::Absent,
            geometries,
        };
        let m = mouvement_session(&donnees);
        assert_eq!(m.len(), 2, "la pile sans géométrie est omise");
        assert!((m[0].translation_mm - 5.0).abs() < 1e-12 && m[0].rotation_deg == 0.0 && !m[0].excluded);
        // (1, 1, 1) → (−1, 1, 1) : déplacement 2 mm, rotation 90°.
        assert!((m[1].translation_mm - 2.0).abs() < 1e-12 && (m[1].rotation_deg - 90.0).abs() < 1e-9 && m[1].excluded);
    }

    #[test]
    fn volumes_des_etiquettes_en_cm3() {
        let mut a = Affine::IDENTITE;
        (a.0[0][0], a.0[1][1], a.0[2][2]) = (2.0, 5.0, 10.0); // 100 mm³ = 0,1 cm³ par voxel
        let vol = Volume::new([4, 1, 1], a, vec![0.0, 1.0, 1.0, 3.0]).unwrap();
        let v = volumes_etiquettes(&vol);
        assert_eq!(v.len(), 2);
        assert!((v[&1] - 0.2).abs() < 1e-12 && (v[&3] - 0.1).abs() < 1e-12);
    }
}
