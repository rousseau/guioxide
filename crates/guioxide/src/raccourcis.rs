//! Fenêtre « Raccourcis » (touche `?`) : toutes les touches et tous les gestes de guioxide au même endroit. Les listes
//! des vues viennent des tables de `guioxide-view`, celles que les vues affichent elles-mêmes.

use egui::{Key, KeyboardShortcut, Modifiers, RichText, Ui};
use guioxide_view::{coupe, theme, vue3d};

/// Raccourcis valables partout : (touches, effet). `Cmd` est écrit comme la plateforme l'écrit (Ctrl ailleurs que sous
/// macOS).
fn generaux(ctx: &egui::Context) -> Vec<(String, &'static str)> {
    let cmd = |modificateurs, touche| ctx.format_shortcut(&KeyboardShortcut::new(modificateurs, touche));
    let espaces = cmd(Modifiers::COMMAND, Key::Num1);
    vec![
        ("?".to_owned(), "montrer ou cacher cette fenêtre"),
        (cmd(Modifiers::COMMAND, Key::O), "ouvrir un jeu BIDS"),
        (
            cmd(Modifiers::COMMAND | Modifiers::SHIFT, Key::S),
            "enregistrer une capture de la fenêtre",
        ),
        (format!("{espaces} à 4"), "espace de travail, dans l'ordre de l'en-tête"),
        (
            "1 à 9".to_owned(),
            "étape du profil, dans l'ordre de la barre (sauf dans Cohorte)",
        ),
    ]
}

/// Touches de l'espace Cohorte, où les chiffres cochent les motifs au lieu de changer d'étape.
pub const COHORTE: [(&str, &str); 5] = [
    ("V", "valider et passer à la séance suivante"),
    ("D, X", "à revoir, rejeté"),
    ("1 à 9", "cocher un motif"),
    ("Entrée", "enregistrer l'avis et passer à la séance suivante"),
    ("N, P", "séance suivante, précédente"),
];

fn section<T: AsRef<str>>(ui: &mut Ui, titre: &str, lignes: &[(T, &str)]) {
    ui.add_space(6.0);
    ui.strong(titre);
    egui::Grid::new(titre)
        .num_columns(2)
        .spacing([18.0, 4.0])
        .show(ui, |ui| {
            for (touches, effet) in lignes {
                ui.label(RichText::new(touches.as_ref()).color(theme::TEXTE));
                ui.label(RichText::new(*effet).color(theme::TEXTE_SECONDAIRE));
                ui.end_row();
            }
        });
}

/// La fenêtre, si `ouverte`.
pub fn fenetre(ctx: &egui::Context, ouverte: &mut bool) {
    egui::Window::new("Raccourcis")
        .open(ouverte)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            // Deux colonnes, pour que la liste se lise d'un coup sans défilement.
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    section(ui, "Partout", &generaux(ui.ctx()));
                    section(ui, "Vue 3D (souris sur la vue)", &vue3d::GESTES);
                    section(ui, "Cohorte", &COHORTE);
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    section(ui, "Vue en coupe (souris sur la vue)", &coupe::GESTES);
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_tables_n_ont_ni_ligne_vide_ni_doublon() {
        for table in [&coupe::GESTES[..], &vue3d::GESTES[..], &COHORTE[..]] {
            let mut touches: Vec<&str> = table.iter().map(|(t, _)| *t).collect();
            assert!(table.iter().all(|(t, e)| !t.is_empty() && !e.is_empty()));
            touches.sort_unstable();
            touches.dedup();
            assert_eq!(touches.len(), table.len());
        }
    }
}
