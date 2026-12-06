//! Essais d'une séance dans l'interface : sélecteur de l'essai affiché (en-tête) et fenêtre « Essais » (étiquette,
//! journal, commande, promotion en résultat de l'étude, suppression).

use std::path::{Path, PathBuf};

use egui::RichText;
use guioxide_bids::{Essai, Statut};
use guioxide_view::theme;

use crate::chaine;

/// Ce que l'utilisateur a demandé dans la fenêtre ou le sélecteur.
pub enum Action {
    /// Afficher cet essai (`None` : l'étude).
    Afficher(Option<PathBuf>),
    Etiquette(PathBuf, String),
    Promouvoir(PathBuf),
    Supprimer(PathBuf),
    /// Ouvrir la fenêtre « Essais ».
    Gerer,
}

/// Sélecteur de l'en-tête : « étude », puis les essais réussis. Rend le choix s'il a changé.
pub fn selecteur(ui: &mut egui::Ui, essais: &[Essai], affiche: Option<&Path>) -> Option<Action> {
    let courant = essais
        .iter()
        .find(|e| Some(e.dossier.as_path()) == affiche && e.statut == Statut::Reussi);
    // Court : l'en-tête est étroit ; le libellé complet est dans la liste et au survol.
    let texte = courant.map_or("Affiché : étude".to_owned(), |e| {
        format!("Essai {}", e.date.get(5..16).unwrap_or(&e.date))
    });
    let mut choix = None;
    egui::ComboBox::from_id_salt("essai_affiche")
        .selected_text(texte)
        .width(150.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(courant.is_none(), "étude").clicked() && courant.is_some() {
                choix = Some(Action::Afficher(None));
            }
            for e in essais.iter().filter(|e| e.statut == Statut::Reussi).rev() {
                let choisi = courant.is_some_and(|c| c.dossier == e.dossier);
                if ui
                    .selectable_label(choisi, format!("essai {}", e.libelle()))
                    .on_hover_text(&e.commande)
                    .clicked()
                    && !choisi
                {
                    choix = Some(Action::Afficher(Some(e.dossier.clone())));
                }
            }
            ui.separator();
            if ui
                .selectable_label(false, format!("Gérer les essais ({})…", essais.len()))
                .clicked()
            {
                choix = Some(Action::Gerer);
            }
        })
        .response
        .on_hover_text(
            "couches de l'étude, ou celles d'un essai (le reste vient de l'étude) ; le curseur ne bouge pas",
        );
    choix
}

/// Fenêtre « Essais » : une ligne par essai, du plus récent au plus ancien.
#[derive(Default)]
pub struct FenetreEssais {
    pub ouverte: bool,
    /// Essai dont la promotion ou la suppression attend une confirmation (vrai : promotion).
    confirmer: Option<(PathBuf, bool)>,
    /// Essai dont le journal est déplié.
    journal: Option<PathBuf>,
    /// Étiquette en cours de modification.
    edition: Option<(PathBuf, String)>,
}

impl FenetreEssais {
    pub fn afficher(
        &mut self,
        ctx: &egui::Context,
        essais: &[Essai],
        affiche: Option<&Path>,
        occupe: bool,
    ) -> Vec<Action> {
        let mut actions = Vec::new();
        if !self.ouverte {
            return actions;
        }
        let mut ouverte = true;
        egui::Window::new("Essais")
            .open(&mut ouverte)
            .collapsible(false)
            // Hauteur ajustée au contenu : un journal déplié agrandit la fenêtre.
            .resizable([true, false])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(760.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Chaque essai est un dossier de derivatives/guioxide/…/essais/ : sorties de l'outil, commande, \
                         version et journal. Promouvoir copie ses sorties dans l'étude ; l'ancien résultat devient un essai.",
                    )
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
                );
                if essais.is_empty() {
                    ui.label(
                        RichText::new("Aucun essai : « Lancer comme essai… » dans le menu d'un calcul de la barre d'étapes.")
                            .color(theme::TEXTE_SECONDAIRE),
                    );
                }
                egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                    for e in essais.iter().rev() {
                        self.ligne(ui, e, affiche, occupe, &mut actions);
                        ui.separator();
                    }
                });
            });
        if !ouverte {
            self.ouverte = false;
            self.confirmer = None;
        }
        actions
    }

    fn ligne(&mut self, ui: &mut egui::Ui, e: &Essai, affiche: Option<&Path>, occupe: bool, actions: &mut Vec<Action>) {
        let reussi = e.statut == Statut::Reussi;
        let choisi = affiche == Some(e.dossier.as_path());
        ui.horizontal(|ui| {
            let couleur = match e.statut {
                Statut::Reussi => theme::TERMINE,
                Statut::EnCours => theme::ACCENT,
                Statut::Echec | Statut::Annule => theme::ERREUR,
            };
            ui.label(RichText::new(&e.date).monospace().color(theme::TEXTE_SECONDAIRE));
            ui.label(RichText::new(&e.calcul).strong());
            ui.label(RichText::new(e.statut.to_string()).color(couleur));
            // Étiquette : modifiable, écrite quand on quitte le champ.
            let mut texte = match &self.edition {
                Some((d, t)) if *d == e.dossier => t.clone(),
                _ => e.etiquette.clone(),
            };
            let champ = ui.add(egui::TextEdit::singleline(&mut texte).desired_width(200.0));
            if champ.changed() {
                self.edition = Some((e.dossier.clone(), texte.clone()));
            }
            if champ.lost_focus()
                && let Some((d, t)) = self.edition.take()
                && t.trim() != e.etiquette
            {
                actions.push(Action::Etiquette(d, t));
            }
        });
        ui.horizontal(|ui| {
            if reussi
                && ui
                    .selectable_label(choisi, "Affiché")
                    .on_hover_text("afficher cet essai devant l'étude ; un second clic revient à l'étude")
                    .clicked()
            {
                actions.push(Action::Afficher((!choisi).then(|| e.dossier.clone())));
            }
            let deplie = self.journal.as_ref() == Some(&e.dossier);
            if ui.selectable_label(deplie, "Journal").clicked() {
                self.journal = if deplie { None } else { Some(e.dossier.clone()) };
            }
            let attente = self.confirmer.as_ref().filter(|(d, _)| *d == e.dossier).map(|(_, p)| *p);
            match attente {
                Some(promouvoir) => {
                    let texte = if promouvoir {
                        "Confirmer : copier dans l'étude"
                    } else {
                        "Confirmer la suppression"
                    };
                    if ui
                        .add(egui::Button::new(RichText::new(texte).strong()).fill(theme::ERREUR.gamma_multiply(0.25)))
                        .clicked()
                    {
                        actions.push(if promouvoir {
                            Action::Promouvoir(e.dossier.clone())
                        } else {
                            Action::Supprimer(e.dossier.clone())
                        });
                        self.confirmer = None;
                    }
                    if ui.button("Annuler").clicked() {
                        self.confirmer = None;
                    }
                }
                None => {
                    let libre = !occupe && e.statut != Statut::EnCours;
                    if reussi
                        && ui
                            .add_enabled(libre, egui::Button::new("Promouvoir…"))
                            .on_hover_text("copier ses sorties dans les dérivées de l'étude (l'ancien résultat est gardé dans un essai)")
                            .clicked()
                    {
                        self.confirmer = Some((e.dossier.clone(), true));
                    }
                    if ui.add_enabled(libre, egui::Button::new("Supprimer…")).clicked() {
                        self.confirmer = Some((e.dossier.clone(), false));
                    }
                }
            }
            if !e.version.is_empty() {
                ui.label(RichText::new(&e.version).small().color(theme::TEXTE_SECONDAIRE));
            }
        });
        if !e.commande.is_empty() {
            ui.label(
                RichText::new(&e.commande)
                    .monospace()
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        }
        if self.journal.as_ref() == Some(&e.dossier) {
            let fin = chaine::fin_du_journal(&e.journal(), 20);
            let fin = if fin.is_empty() {
                "(journal vide)".to_owned()
            } else {
                fin
            };
            egui::ScrollArea::vertical()
                .id_salt(("journal_essai", &e.dossier))
                .max_height(160.0)
                .stick_to_bottom(true)
                .show(ui, |ui| ui.label(RichText::new(fin).monospace().size(11.5)));
        }
    }
}
