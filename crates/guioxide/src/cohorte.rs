//! Espace Cohorte : revue d'une étape sur toutes les séances d'une étude, l'une après l'autre, au clavier.
//!
//! L'écran de l'étape est celui d'Examiner, pour la séance courante de la file ; une barre au-dessus donne la place
//! dans la file, l'avis, les motifs du profil et la note. Chaque avis enregistré va dans le `desc-qc.json` de la séance
//! et une ligne de `derivatives/guioxide/qc.tsv` (avec la graine de l'ordre s'il est tiré au hasard).

use std::collections::BTreeSet;

use egui::{Key, RichText, Ui};
use guioxide_bids::comparaison::ordre_aveugle;
use guioxide_bids::{Avis, EtatEtape, Evaluation, maintenant_iso};
use guioxide_profil::{Espace, Profil, Vue};
use guioxide_view::theme;

use crate::ouverture::Ligne;

/// Ce que la barre demande à l'application.
pub enum Action {
    /// Enregistrer l'évaluation de la séance courante (ligne du tableau), puis passer à la suivante.
    Enregistrer { ligne: usize, evaluation: Evaluation },
}

pub struct Cohorte {
    /// Étape revue ; `None` : la première étape d'Examiner qui a des sorties BIDS.
    pub vue: Option<Vue>,
    /// Lignes du tableau des sessions, dans l'ordre de revue.
    ordre: Vec<usize>,
    pos: usize,
    aleatoire: bool,
    graine: u64,
    /// Seulement les séances dont l'étape n'est pas encore évaluée.
    a_faire: bool,
    /// File à refaire (étape, réglages ou jeu changés).
    a_refaire: bool,
    avis: Option<Avis>,
    motifs: BTreeSet<String>,
    note: String,
    message: Option<String>,
}

impl Default for Cohorte {
    fn default() -> Self {
        Cohorte {
            vue: None,
            ordre: Vec::new(),
            pos: 0,
            aleatoire: false,
            graine: crate::comparer::graine_du_moment(),
            a_faire: true,
            a_refaire: true,
            avis: None,
            motifs: BTreeSet::new(),
            note: String::new(),
            message: None,
        }
    }
}

/// Étapes qu'on peut revoir : celles d'Examiner qui ont des sorties dans un jeu BIDS.
pub fn etapes_revues(profil: &Profil) -> Vec<(u8, Vue, String)> {
    profil
        .etapes_de(Espace::Examiner)
        .filter(|(_, e)| e.vue.etape_bids().is_some())
        .map(|(n, e)| (n, e.vue, e.nom.clone()))
        .collect()
}

impl Cohorte {
    /// À appeler quand le jeu ouvert change : la file sera refaite.
    pub fn oublier(&mut self) {
        self.a_refaire = true;
        self.ordre.clear();
        self.pos = 0;
        self.message = None;
        self.vider_brouillon();
    }

    fn vider_brouillon(&mut self) {
        self.avis = None;
        self.motifs.clear();
        self.note.clear();
    }

    /// Étape revue (celle choisie, sinon la première possible).
    pub fn vue(&mut self, profil: &Profil) -> Option<Vue> {
        let etapes = etapes_revues(profil);
        if self.vue.is_none_or(|v| !etapes.iter().any(|(_, e, _)| *e == v)) {
            self.vue = etapes.first().map(|(_, v, _)| *v);
        }
        self.vue
    }

    /// Refait la file si besoin : séances dont l'étape est faite (et pas encore évaluée, si demandé), dans l'ordre du
    /// tableau ou tirées au hasard avec la graine.
    pub fn preparer(&mut self, profil: &Profil, lignes: &[Ligne]) {
        if !self.a_refaire {
            return;
        }
        self.a_refaire = false;
        let Some(vue) = self.vue(profil) else {
            self.ordre.clear();
            return;
        };
        let (Some(n), Some(etape)) = (profil.numero(vue), vue.etape_bids()) else {
            self.ordre.clear();
            return;
        };
        let retenues: Vec<usize> = lignes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.etats.get(usize::from(n) - 1) == Some(&EtatEtape::Terminee))
            .filter(|(_, l)| !self.a_faire || l.qc.evaluation(etape).is_none())
            .map(|(i, _)| i)
            .collect();
        self.ordre = if self.aleatoire {
            ordre_aveugle(retenues.len(), self.graine)
                .into_iter()
                .map(|k| retenues[k])
                .collect()
        } else {
            retenues
        };
        self.pos = 0;
        self.vider_brouillon();
    }

    /// Ligne du tableau à afficher.
    pub fn courante(&self) -> Option<usize> {
        self.ordre.get(self.pos).copied()
    }

    fn aller(&mut self, pos: usize) {
        if pos < self.ordre.len() && pos != self.pos {
            self.pos = pos;
            self.vider_brouillon();
        }
    }

    /// Barre de revue au-dessus de l'écran de l'étape.
    #[allow(clippy::too_many_arguments)]
    pub fn barre(
        &mut self,
        ui: &mut Ui,
        profil: &Profil,
        lignes: &[Ligne],
        nom_seance: &dyn Fn(usize) -> String,
        operateur: &mut String,
        libre: bool,
    ) -> Option<Action> {
        let mut action = None;
        let etapes = etapes_revues(profil);
        let vue = self.vue(profil);
        ui.horizontal(|ui| {
            theme::titre_section(ui, "Revoir");
            for (n, v, nom) in &etapes {
                if ui.selectable_label(vue == Some(*v), format!("{n} {nom}")).clicked() && vue != Some(*v) {
                    self.vue = Some(*v);
                    self.a_refaire = true;
                }
            }
            ui.separator();
            if ui
                .checkbox(&mut self.a_faire, "pas encore évaluées")
                .on_hover_text("sinon : toutes les séances dont l'étape est faite")
                .changed()
            {
                self.a_refaire = true;
            }
            if ui
                .checkbox(&mut self.aleatoire, "ordre au hasard")
                .on_hover_text("graine notée dans qc.tsv : l'ordre se refait à l'identique")
                .changed()
            {
                self.a_refaire = true;
            }
            if self.aleatoire {
                ui.label(
                    RichText::new(format!("graine {}", self.graine))
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                if ui.small_button("Nouveau tirage").clicked() {
                    self.graine = crate::comparer::graine_du_moment();
                    self.a_refaire = true;
                }
            }
        });
        self.preparer(profil, lignes);
        let Some(ligne) = self.courante() else {
            ui.label(
                RichText::new(if self.a_faire {
                    "aucune séance à évaluer pour cette étape (décocher « pas encore évaluées » pour tout revoir)"
                } else {
                    "aucune séance n'a cette étape faite"
                })
                .color(theme::TEXTE_SECONDAIRE),
            );
            return None;
        };
        let etape = vue.and_then(Vue::etape_bids)?;
        let deja = lignes.get(ligne).and_then(|l| l.qc.evaluation(etape));
        ui.horizontal(|ui| {
            if ui.small_button("◀").on_hover_text("séance précédente · P").clicked() {
                self.aller(self.pos.saturating_sub(1));
            }
            ui.label(RichText::new(format!("{} / {}", self.pos + 1, self.ordre.len())).strong());
            if ui.small_button("▶").on_hover_text("séance suivante · N").clicked() {
                self.aller(self.pos + 1);
            }
            ui.label(RichText::new(nom_seance(ligne)).strong().color(theme::ACCENT));
            match deja {
                Some(e) => ui.label(
                    RichText::new(format!("déjà : {} par {}", e.avis.libelle(), e.operateur))
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                ),
                None => ui.label(
                    RichText::new("pas encore évaluée")
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                ),
            };
            ui.separator();
            for (a, touche) in [(Avis::Valide, "V"), (Avis::ARevoir, "D"), (Avis::Rejete, "X")] {
                if ui
                    .selectable_label(self.avis == Some(a), format!("{} · {touche}", a.libelle()))
                    .clicked()
                {
                    self.avis = Some(a);
                }
            }
        });
        ui.horizontal(|ui| {
            let actifs = matches!(self.avis, Some(Avis::ARevoir | Avis::Rejete));
            for (k, m) in (1..).zip(&profil.motifs) {
                let mut coche = self.motifs.contains(m);
                if ui
                    .add_enabled(actifs, egui::Checkbox::new(&mut coche, format!("{k} {m}")))
                    .on_disabled_hover_text("pour « à revoir » ou « rejeté »")
                    .changed()
                {
                    basculer(&mut self.motifs, m);
                }
            }
            ui.separator();
            ui.add(
                egui::TextEdit::singleline(&mut self.note)
                    .hint_text("note")
                    .desired_width(220.0),
            );
            ui.label("Opérateur");
            ui.add(egui::TextEdit::singleline(operateur).desired_width(80.0));
            let manque = match (self.avis, operateur.trim().is_empty(), libre) {
                (_, _, true) => Some("jeu libre : rien n'est écrit"),
                (None, _, _) => Some("choisir un avis (V, D ou X)"),
                (_, true, _) => Some("indiquer l'opérateur"),
                _ => None,
            };
            let bouton = ui
                .add_enabled(manque.is_none(), egui::Button::new("Enregistrer"))
                .on_hover_text("écrit l'avis dans qc.tsv et passe à la séance suivante · touche Entrée")
                .on_disabled_hover_text(manque.unwrap_or_default());
            let entree = manque.is_none() && raccourci(ui, Key::Enter);
            if (bouton.clicked() || entree)
                && let Some(avis) = self.avis
            {
                action = Some(self.evaluation(ligne, avis, operateur, profil));
            }
        });
        if let Some(m) = &self.message {
            ui.label(RichText::new(m).small().color(theme::TEXTE_SECONDAIRE));
        }
        // Clavier, sans champ de saisie actif : V enregistre tout de suite une étape validée.
        if ui.ctx().memory(|m| m.focused().is_none()) {
            if raccourci(ui, Key::V) && !libre && !operateur.trim().is_empty() {
                self.avis = Some(Avis::Valide);
                self.motifs.clear();
                action = Some(self.evaluation(ligne, Avis::Valide, operateur, profil));
            }
            if raccourci(ui, Key::D) {
                self.avis = Some(Avis::ARevoir);
            }
            if raccourci(ui, Key::X) {
                self.avis = Some(Avis::Rejete);
            }
            if raccourci(ui, Key::N) {
                self.aller(self.pos + 1);
            }
            if raccourci(ui, Key::P) {
                self.aller(self.pos.saturating_sub(1));
            }
            let chiffres = [
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ];
            if matches!(self.avis, Some(Avis::ARevoir | Avis::Rejete)) {
                for (m, touche) in profil.motifs.iter().zip(chiffres) {
                    if raccourci(ui, touche) {
                        basculer(&mut self.motifs, m);
                    }
                }
            }
        }
        action
    }

    fn evaluation(&mut self, ligne: usize, avis: Avis, operateur: &str, profil: &Profil) -> Action {
        // Motifs dans l'ordre du profil ; aucun pour une étape validée.
        let motifs = match avis {
            Avis::Valide => Vec::new(),
            _ => profil
                .motifs
                .iter()
                .filter(|m| self.motifs.contains(*m))
                .cloned()
                .collect(),
        };
        Action::Enregistrer {
            ligne,
            evaluation: Evaluation {
                avis,
                note: self.note.trim().to_owned(),
                operateur: operateur.trim().to_owned(),
                date: maintenant_iso(),
                outil: None,
                motifs,
            },
        }
    }

    /// Graine à noter dans `qc.tsv` pour une évaluation faite ici.
    pub fn graine(&self) -> Option<u64> {
        self.aleatoire.then_some(self.graine)
    }

    /// Après l'enregistrement de la séance courante : message, puis séance suivante (la file reste la même).
    pub fn enregistre(&mut self, resultat: Result<String, String>) {
        match resultat {
            Ok(m) => {
                self.message = Some(m);
                if self.pos + 1 < self.ordre.len() {
                    self.pos += 1;
                } else {
                    self.message = Some(format!(
                        "{} · fin de la file ({} séances)",
                        self.message.take().unwrap_or_default(),
                        self.ordre.len()
                    ));
                }
                self.vider_brouillon();
            }
            Err(e) => self.message = Some(format!("⚠ {e}")),
        }
    }
}

fn basculer(motifs: &mut BTreeSet<String>, m: &str) {
    if !motifs.remove(m) {
        motifs.insert(m.to_owned());
    }
}

fn raccourci(ui: &Ui, touche: Key) -> bool {
    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, touche))
}
