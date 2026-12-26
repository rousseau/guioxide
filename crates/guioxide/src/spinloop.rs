//! Séance Spinloop importée (IRM ultra-bas champ) : guioxide lance `medx ulf` sur le dossier de la séance, tel quel, et
//! ouvre la sortie dans le profil ULF quand elle est prête (jalon S1 : de la séance au volume super-résolu sans étape
//! à la main). `medx ulf` ne garde que les acquisitions au contrat multiplane-1 (ADR 0029 de Spinloop) ; guioxide ne
//! lit pas les `raw.h5`.
//!
//! Le dossier de la séance n'est jamais modifié : chaque reconstruction va dans
//! `<parent>/derivatives/medx-ulf/<séance>/<horodatage>/`, à côté des séances, comme les dérivées d'un jeu BIDS.

use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{RichText, Ui};
use guioxide_bids::maintenant_iso;
use guioxide_view::theme;

use crate::chaine::{self, Chaine, Etape, EtatEtape, Outil};

/// Variable des poids de l'a priori de `medx ulf` (non distribués) : sans elle, `medx ulf` refuse de partir.
const A_PRIORI: &str = "MEDOXIDE_ULF_A_PRIORI";

/// Dossier des reconstructions d'une séance : `<parent>/derivatives/medx-ulf/<nom de la séance>`.
pub fn racine_sorties(seance: &Path) -> PathBuf {
    let parent = seance.parent().unwrap_or(Path::new("."));
    let nom = seance.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    parent.join("derivatives").join("medx-ulf").join(nom)
}

/// Nom d'une nouvelle reconstruction à partir d'un horodatage ISO (`2026-12-25T21:04:05Z` → `20261225-210405`).
fn nom_horodate(iso: &str) -> String {
    let chiffres: String = iso.chars().filter(char::is_ascii_digit).collect();
    if chiffres.len() >= 14 {
        format!("{}-{}", &chiffres[..8], &chiffres[8..14])
    } else {
        chiffres
    }
}

/// Les reconstructions déjà faites (sorties de `medx ulf` lisibles), les plus récentes d'abord.
pub fn reconstructions(seance: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(racine_sorties(seance))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| guioxide_profil::est_sortie_ulf(p))
        .collect();
    v.sort();
    v.reverse();
    v
}

/// Arguments de `medx` pour reconstruire `seance` dans `sortie`.
pub fn arguments(seance: &Path, sortie: &Path) -> Vec<String> {
    vec![
        "ulf".to_owned(),
        seance.display().to_string(),
        "-o".to_owned(),
        sortie.display().to_string(),
    ]
}

/// Une reconstruction lancée depuis la fenêtre.
struct Lancement {
    chaine: Chaine,
    sortie: PathBuf,
}

/// Fenêtre « Séance Spinloop ».
#[derive(Default)]
pub struct Seance {
    pub ouverte: bool,
    dossier: Option<PathBuf>,
    acquisitions: Vec<String>,
    faites: Vec<PathBuf>,
    lancement: Option<Lancement>,
    erreur: Option<String>,
}

impl Seance {
    /// Montre la séance `dossier` (une reconstruction en cours sur une autre séance continue, sa fenêtre la remplace).
    pub fn ouvrir(&mut self, dossier: &Path) {
        if self.lancement.as_ref().is_some_and(|l| !l.chaine.finie()) && self.dossier.as_deref() != Some(dossier) {
            self.erreur = Some("une reconstruction tourne déjà sur une autre séance : l'annuler d'abord".to_owned());
            self.ouverte = true;
            return;
        }
        if self.dossier.as_deref() != Some(dossier) {
            self.lancement = None;
        }
        self.dossier = Some(dossier.to_path_buf());
        self.acquisitions = guioxide_profil::acquisitions_spinloop(dossier);
        self.faites = reconstructions(dossier);
        self.erreur = None;
        self.ouverte = true;
    }

    fn lancer(&mut self, ctx: &egui::Context, dossier: &Path) {
        self.erreur = None;
        let Some(medx) = chaine::trouver(Outil::Medx) else {
            self.erreur = Some("medx introuvable (GUIOXIDE_MEDX, PATH, ou ~/Exp/oxide/medoxide/target/release)".into());
            return;
        };
        let sortie = racine_sorties(dossier).join(nom_horodate(&maintenant_iso()));
        if let Err(e) = std::fs::create_dir_all(&sortie) {
            self.erreur = Some(format!("{} : {e}", sortie.display()));
            return;
        }
        let mut etape = Etape::new("medx ulf", &medx, arguments(dossier, &sortie));
        etape.journal = Some(sortie.join("journal.txt"));
        match Chaine::lancer(ctx, vec![etape], sortie.clone()) {
            Ok(chaine) => self.lancement = Some(Lancement { chaine, sortie }),
            Err(e) => self.erreur = Some(e),
        }
    }

    /// La fenêtre ; rend le dossier d'une sortie de `medx ulf` à ouvrir dans le profil ULF (choisie, ou reconstruction
    /// qui vient de finir).
    pub fn afficher(&mut self, ctx: &egui::Context) -> Option<PathBuf> {
        if !self.ouverte {
            return None;
        }
        let mut a_ouvrir = None;
        let mut ouverte = self.ouverte;
        egui::Window::new("Séance Spinloop")
            .open(&mut ouverte)
            .default_width(620.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .show(ctx, |ui| a_ouvrir = self.contenu(ui));
        if let Some(l) = &self.lancement
            && l.chaine.finie()
            && matches!(l.chaine.etats().first(), Some(EtatEtape::Terminee(_)))
            && guioxide_profil::est_sortie_ulf(&l.sortie)
        {
            a_ouvrir = Some(l.sortie.clone());
            self.lancement = None;
        }
        if let Some(l) = &self.lancement
            && !l.chaine.finie()
        {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.ouverte = ouverte && a_ouvrir.is_none();
        if a_ouvrir.is_some()
            && let Some(d) = self.dossier.clone()
        {
            self.faites = reconstructions(&d);
        }
        a_ouvrir
    }

    fn contenu(&mut self, ui: &mut Ui) -> Option<PathBuf> {
        let dossier = self.dossier.clone()?;
        let mut a_ouvrir = None;
        ui.label(RichText::new(dossier.display().to_string()).monospace());
        ui.label(
            RichText::new(
                "medx ulf lit la séance telle quelle et n'en garde que les acquisitions au contrat multiplane-1 \
                 (série trois plans) ; la séance n'est pas modifiée.",
            )
            .small()
            .color(theme::TEXTE_SECONDAIRE),
        );
        ui.add_space(6.0);
        ui.label(format!("{} acquisition(s)", self.acquisitions.len()));
        egui::ScrollArea::vertical()
            .id_salt("acquisitions")
            .max_height(160.0)
            .show(ui, |ui| {
                for a in &self.acquisitions {
                    ui.label(RichText::new(a).monospace().small());
                }
            });
        ui.add_space(6.0);
        ui.separator();
        if !self.faites.is_empty() {
            ui.label("Reconstructions déjà faites");
            for f in self.faites.clone() {
                ui.horizontal(|ui| {
                    if ui.small_button("Ouvrir").clicked() {
                        a_ouvrir = Some(f.clone());
                    }
                    let nom = f.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                    ui.label(RichText::new(nom).monospace())
                        .on_hover_text(f.display().to_string());
                });
            }
            ui.separator();
        }
        let en_cours = self.lancement.as_ref().is_some_and(|l| !l.chaine.finie());
        if let Some(l) = &self.lancement {
            let etat = l.chaine.etats().first().cloned().unwrap_or(EtatEtape::Attente);
            let texte = match &etat {
                EtatEtape::Attente => ("en attente".to_owned(), theme::TEXTE_SECONDAIRE),
                EtatEtape::EnCours => (
                    format!("medx ulf tourne depuis {} min", l.chaine.debut.elapsed().as_secs() / 60),
                    theme::ACCENT,
                ),
                EtatEtape::Terminee(_) => ("terminée, sortie incomplète".to_owned(), theme::ERREUR),
                EtatEtape::Echec(e) => (format!("échec : {e}"), theme::ERREUR),
                EtatEtape::Annulee => ("annulée".to_owned(), theme::TEXTE_SECONDAIRE),
            };
            ui.label(RichText::new(texte.0).color(texte.1));
            ui.label(
                RichText::new(format!("journal : {}", l.chaine.journal(0).display()))
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
            if en_cours && ui.button("Annuler").clicked() {
                l.chaine.annuler();
            }
        }
        if !en_cours {
            if std::env::var_os(A_PRIORI).is_none() {
                ui.label(
                    RichText::new(format!(
                        "⚠ {A_PRIORI} n'est pas défini : medx ulf refusera de partir sans les poids de l'a priori"
                    ))
                    .small()
                    .color(theme::ERREUR),
                );
            }
            if ui.button("Reconstruire avec medx ulf").clicked() {
                self.lancer(ui.ctx(), &dossier);
            }
            ui.label(
                RichText::new(format!("dans {}", racine_sorties(&dossier).display()))
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        }
        if let Some(e) = &self.erreur {
            ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
        }
        a_ouvrir
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorties_a_cote_des_seances() {
        let s = Path::new("/examens/2026-12-28/seance-12");
        assert_eq!(
            racine_sorties(s),
            Path::new("/examens/2026-12-28/derivatives/medx-ulf/seance-12")
        );
        assert_eq!(nom_horodate("2026-12-25T21:04:05Z"), "20261225-210405");
        assert_eq!(
            arguments(s, Path::new("/o")),
            ["ulf", "/examens/2026-12-28/seance-12", "-o", "/o"]
        );
    }

    #[test]
    fn reconstructions_lisibles_les_plus_recentes_d_abord() {
        let d = tempfile::tempdir().unwrap();
        let seance = d.path().join("seance");
        std::fs::create_dir(&seance).unwrap();
        let racine = racine_sorties(&seance);
        for (nom, complete) in [
            ("20261225-100000", true),
            ("20261226-100000", true),
            ("20261227-100000", false),
        ] {
            let s = racine.join(nom);
            std::fs::create_dir_all(&s).unwrap();
            std::fs::write(s.join("provenance.json"), "{}").unwrap();
            if complete {
                std::fs::write(s.join("sr_a1.nii.gz"), "").unwrap();
            }
        }
        let noms: Vec<_> = reconstructions(&seance)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(noms, ["20261226-100000", "20261225-100000"]);
    }
}
