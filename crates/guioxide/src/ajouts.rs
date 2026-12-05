//! Fenêtre « Fichiers ajoutés » : fichiers ajoutés à la main à la séance (ou au jeu libre), rôle, pile d'un masque,
//! étiquette d'essai, essai affiché quand un rôle a plusieurs fichiers, retrait.

use egui::{RichText, Ui};
use guioxide_bids::{Ajouts, Pile, Role};
use guioxide_view::theme;

/// Ce que l'utilisateur a demandé dans la fenêtre.
#[derive(Default)]
pub struct Reponse {
    /// La liste a changé : à enregistrer, et les vues à relire.
    pub modifiee: bool,
    pub ajouter_fichiers: bool,
    pub ajouter_dossiers: bool,
}

/// Fenêtre des ajouts de la séance ; `libre` : jeu libre (rien n'est enregistré dans un jeu).
pub fn fenetre(ctx: &egui::Context, ouverte: &mut bool, ajouts: &mut Ajouts, piles: &[Pile], libre: bool) -> Reponse {
    let mut reponse = Reponse::default();
    egui::Window::new("Fichiers ajoutés")
        .open(ouverte)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .default_width(760.0)
        .resizable(true)
        .show(ctx, |ui| contenu(ui, ajouts, piles, libre, &mut reponse));
    reponse
}

fn contenu(ui: &mut Ui, ajouts: &mut Ajouts, piles: &[Pile], libre: bool, reponse: &mut Reponse) {
    ui.horizontal(|ui| {
        reponse.ajouter_fichiers = ui.button("Ajouter des fichiers…").clicked();
        reponse.ajouter_dossiers = ui
            .button("Ajouter un dossier…")
            .on_hover_text("dossier de sortie d'un outil : parcouru sur quatre niveaux")
            .clicked();
    });
    let note = if libre {
        "Jeu libre : la liste est gardée dans les préférences ; validation par l'opérateur indisponible."
    } else {
        "Les fichiers ne sont ni copiés ni modifiés ; la liste est gardée dans derivatives/guioxide (desc-ajouts.json)."
    };
    ui.label(RichText::new(note).small().color(theme::TEXTE_SECONDAIRE));
    ui.add_space(6.0);
    if ajouts.is_empty() {
        ui.label(
            RichText::new(
                "Aucun fichier ajouté. Glisser des fichiers ou un dossier dans la fenêtre, ou utiliser les boutons.",
            )
            .color(theme::TEXTE_SECONDAIRE),
        );
        return;
    }
    let mut retirer = None;
    let mut choisir = None;
    let mut role_change = None;
    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
        egui::Grid::new("ajouts")
            .num_columns(6)
            .striped(true)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.strong("affiché");
                ui.strong("fichier");
                ui.strong("rôle");
                ui.strong("pile");
                ui.strong("étiquette d'essai");
                ui.label("");
                ui.end_row();
                for i in 0..ajouts.fichiers.len() {
                    let rivaux = ajouts.rivaux(i);
                    let choisi = ajouts.est_choisi(i);
                    if rivaux.len() > 1 {
                        if ui
                            .radio(choisi, "")
                            .on_hover_text("essai affiché pour ce rôle (le curseur ne bouge pas)")
                            .clicked()
                        {
                            choisir = Some(i);
                        }
                    } else {
                        ui.label(RichText::new(if choisi { "●" } else { "" }).color(theme::TERMINE));
                    }
                    let a = &mut ajouts.fichiers[i];
                    let nom = a.chemin.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let texte = if a.present() {
                        RichText::new(nom).monospace()
                    } else {
                        RichText::new(format!("⚠ {nom} (disparu)"))
                            .monospace()
                            .color(theme::ERREUR)
                    };
                    ui.label(texte).on_hover_text(a.chemin.display().to_string());
                    let mut role = a.role.clone();
                    egui::ComboBox::from_id_salt(("role", i))
                        .selected_text(role.to_string())
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            let mut proposes = Role::proposes();
                            if !proposes.contains(&role) {
                                proposes.insert(0, role.clone());
                            }
                            for r in proposes {
                                let libelle = r.to_string();
                                ui.selectable_value(&mut role, r, libelle);
                            }
                        });
                    if role != a.role {
                        role_change = Some((i, role));
                    }
                    if a.role == Role::Masque {
                        let mut pile = a.pile.clone();
                        egui::ComboBox::from_id_salt(("pile", i))
                            .selected_text(pile.as_deref().unwrap_or("à choisir"))
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for p in piles {
                                    ui.selectable_value(&mut pile, Some(p.nom.clone()), &p.nom);
                                }
                            });
                        if pile != a.pile {
                            a.pile = pile;
                            reponse.modifiee = true;
                        }
                    } else {
                        ui.label("");
                    }
                    if ui
                        .add(egui::TextEdit::singleline(&mut a.etiquette).desired_width(140.0))
                        .lost_focus()
                    {
                        reponse.modifiee = true;
                    }
                    if ui.small_button("Retirer").clicked() {
                        retirer = Some(i);
                    }
                    ui.end_row();
                }
            });
    });
    let a_choisir = ajouts.fichiers.iter().filter(|a| a.role == Role::AChoisir).count();
    if a_choisir > 0 {
        ui.label(
            RichText::new(format!(
                "{a_choisir} fichier(s) au rôle à choisir : ils ne s'affichent nulle part."
            ))
            .color(theme::ACCENT),
        );
    }
    if let Some(i) = choisir {
        ajouts.choisir(i);
        reponse.modifiee = true;
    }
    if let Some((i, role)) = role_change {
        ajouts.changer_role(i, role, piles);
        reponse.modifiee = true;
    }
    if let Some(i) = retirer {
        ajouts.retirer(i);
        reponse.modifiee = true;
    }
}
