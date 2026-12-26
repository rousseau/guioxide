//! guioxide : interface graphique de la suite oxide pour l'IRM fœtale.
//!
//! ```text
//! guioxide [chemin du jeu BIDS ou dossier de medx ulf] [--profil <id|fichier.toml>] [--onglet 1-9|tableau|esquisses|fiche]
//!          [--session <texte>] [--capture <fichier.png>]
//! guioxide <pile.nii.gz>…
//! guioxide <fichier ou dossier>…   [--ajouter <chemin>]…
//! guioxide <dossier de benchmark de gyroxide>
//! ```
//!
//! - un dossier de `gyroxide bench` (un jeu avec `rapport.tsv`, ou le dossier de travail qui en contient) : onglet
//!   Benchmark de l'espace Simuler ;
//! - `--calculs` : ouvre le journal des calculs ;
//! - des piles NIfTI à la place du jeu : fenêtre « Nouvelle séance » ouverte avec ces piles ;
//! - plusieurs chemins, ou un chemin hors d'un jeu BIDS (fichiers de tout type, dossier de sortie d'un outil) : jeu
//!   libre, rien n'est copié ;
//! - `--ajouter <chemin>` (plusieurs fois) : fichiers ajoutés à la séance ouverte (`--session`, sinon la première) ;
//! - `--profil` : profil de population des jeux BIDS (`foetal` par défaut, ou un fichier TOML) ; un dossier de sortie de
//!   `medx ulf` prend toujours le profil `ulf` ;
//! - `--onglet` : ouvre directement une étape du profil (fœtal : 1 Examen … 4 Simulation ; ULF : 1 Acquisition,
//!   2 Super-résolution) ;
//! - `--session` : choisit la session dont le libellé (`sub-01 / ses-02`) ou le préfixe BIDS (`sub-01_ses-02`) contient ce texte ;
//! - `--capture` : enregistre la fenêtre en PNG une fois les données affichées, puis quitte (erreur après 5 min si
//!   la fenêtre ne se redessine pas : écran verrouillé, fenêtre masquée).

mod ajouts;
mod app;
mod benchmark;
mod calculs;
mod capture;
mod chaine;
mod cohorte;
mod comparer;
mod controle;
mod dialogue;
mod esquisses;
mod essais;
mod etapes;
mod examen;
mod fiche;
mod import;
mod neuro;
mod ouverture;
mod pdf;
mod raccourcis;
mod reconstruction;
mod simulation;
mod spinloop;
mod surfaces;
mod tableau;
mod ulf;

use std::path::PathBuf;

use guioxide_profil::Profil;

const USAGE: &str =
    "usage : guioxide [chemin] [--profil <id|fichier.toml>] [--onglet 1-9|tableau|esquisses|fiche] [--session <texte>] \
                     [--capture <fichier.png>]
        guioxide <pile.nii.gz>…   (nouvelle séance à partir de ces piles)
        guioxide <dossier de gyroxide bench>   (onglet Benchmark)
        guioxide <fichier ou dossier>…   (jeu libre)   ;   --ajouter <chemin> : ajout à la séance ouverte
        --essai <dossier> : afficher cet essai de la séance (derivatives/guioxide/…/essais/…)
        profils intégrés : foetal (défaut des jeux BIDS), ulf (dossier de sortie de medx ulf)";

fn options() -> Result<app::Options, String> {
    let mut options = app::Options::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        let mut valeur = |nom: &str| args.next().ok_or_else(|| format!("{nom} attend une valeur\n{USAGE}"));
        match a.to_str() {
            Some("--onglet") => {
                let v = valeur("--onglet")?;
                let n: u8 = match v.to_str() {
                    Some("tableau") => app::ONGLET_TABLEAU,
                    Some("esquisses") => app::ONGLET_ESQUISSES,
                    Some("fiche") => app::ONGLET_FICHE,
                    t => t
                        .and_then(|t| t.parse().ok())
                        .filter(|n| (1..=guioxide_profil::ETAPES_MAX as u8).contains(n))
                        .ok_or(format!(
                            "--onglet : numéro d'étape, 1 à 9, « tableau », « esquisses » ou « fiche »\n{USAGE}"
                        ))?,
                };
                options.onglet = Some(n);
            }
            Some("--profil") => {
                let v = valeur("--profil")?;
                let profil = Profil::demander(&v.to_string_lossy()).map_err(|e| format!("--profil : {e}\n{USAGE}"))?;
                options.profil = Some(profil);
            }
            Some("--session") => options.session = Some(valeur("--session")?.to_string_lossy().into_owned()),
            Some("--calculs") => options.calculs = true,
            Some("--capture") => options.capture = Some(PathBuf::from(valeur("--capture")?)),
            Some("--essai") => options.essai = Some(PathBuf::from(valeur("--essai")?)),
            Some("--ajouter") => options.ajouts.push(PathBuf::from(valeur("--ajouter")?)),
            Some("-h" | "--help") => return Err(USAGE.to_owned()),
            Some(o) if o.starts_with("--") => return Err(format!("option inconnue : {o}\n{USAGE}")),
            _ => options.chemins.push(PathBuf::from(a)),
        }
    }
    Ok(options)
}

/// Icône de l'application (Dock, barre des tâches) ; sans elle, eframe montre celle d'egui. Dessinée par
/// `scripts/macos/icone.py` à partir du logo (`assets/logo.png`).
fn icone() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icone.png")).expect("icône PNG intégrée")
}

fn main() -> eframe::Result {
    let options_guioxide = match options() {
        Ok(o) => o,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("guioxide")
            .with_icon(icone())
            .with_inner_size(capture::TAILLE_FENETRE)
            .with_drag_and_drop(true),
        ..Default::default()
    };
    // `--capture` : rien de l'usage réel (taille et place de la fenêtre, récents, opérateur, dans `app.ron`) ne doit
    // changer l'image. L'état se lit et s'écrit dans un dossier temporaire, effacé à la sortie, et la fenêtre n'est
    // pas mémorisée ; pas de taille minimale, qui sur un écran à l'échelle 2 dépasserait la taille de capture.
    let etat_capture = options_guioxide.capture.as_ref().map(|chemin| {
        capture::surveiller(chemin.clone());
        std::env::temp_dir().join(format!("guioxide-capture-{}", std::process::id()))
    });
    match &etat_capture {
        Some(dossier) => {
            options.persistence_path = Some(dossier.join("app.ron"));
            options.persist_window = false;
        }
        None => options.viewport = options.viewport.with_min_inner_size([900.0, 600.0]),
    }
    let resultat = eframe::run_native(
        "guioxide",
        options,
        Box::new(|cc| {
            guioxide_view::theme::appliquer(&cc.egui_ctx);
            guioxide_view::polices::installer(&cc.egui_ctx);
            Ok(Box::new(app::Application::new(cc, options_guioxide)))
        }),
    );
    if let Some(dossier) = etat_capture {
        let _ = std::fs::remove_dir_all(dossier);
    }
    resultat
}
