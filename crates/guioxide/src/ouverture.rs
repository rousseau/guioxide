//! Écran d'ouverture : chargement d'un jeu BIDS en arrière-plan, tableau sujets × sessions, choix de la sortie.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use egui::{Align, Layout, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use guioxide_bids::{
    Ajouts, Avis, CheminsSession, Essai, Etape, EtatEtape, JeuBids, Qc, Session, Statut, Sujet, dossier_essais,
    etats_chemins, lister_essais,
};
use guioxide_profil::Profil;
use guioxide_view::{pastille_etat, theme};
use serde::{Deserialize, Serialize};

use crate::dialogue::Dialogue;

/// Répertoire où sont lues les dérivées.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sortie {
    /// `derivatives/` de l'étude.
    Etude,
    /// Répertoire libre, pour les essais : on y lit `<chemin>/derivatives/`.
    Libre(PathBuf),
}

impl Sortie {
    pub fn derivees(&self, jeu: &JeuBids) -> PathBuf {
        match self {
            Sortie::Etude => jeu.derivees_etude(),
            Sortie::Libre(chemin) => chemin.join("derivatives"),
        }
    }
}

/// Un jeu ouvert : l'index, et l'état des quatre étapes pour chaque session, dans la sortie choisie.
pub struct JeuOuvert {
    pub jeu: JeuBids,
    pub lignes: Vec<Ligne>,
    /// Profil de population : âge, contrastes, barre d'étapes.
    pub profil: Profil,
    /// Jeu libre : une séance en mémoire faite de fichiers ajoutés à la main, sans BIDS.
    pub libre: bool,
}

/// Une session du tableau.
pub struct Ligne {
    pub sujet: usize,
    pub session: usize,
    pub etats: [EtatEtape; 4],
    /// Validation par l'opérateur (`derivatives/guioxide/…/desc-qc.json`) ; illisible → aucune.
    pub qc: Qc,
    /// Fichiers ajoutés à la main (`derivatives/guioxide/…/desc-ajouts.json`, ou en mémoire pour un jeu libre).
    pub ajouts: Ajouts,
    /// Essais de calcul de la séance (`derivatives/guioxide/…/essais/`), du plus ancien au plus récent.
    pub essais: Vec<Essai>,
}

impl Ligne {
    /// Essai réussi dont le dossier est `dossier`, s'il est de cette séance.
    pub fn essai(&self, dossier: Option<&Path>) -> Option<&Essai> {
        let d = dossier?;
        self.essais
            .iter()
            .find(|e| e.dossier == d && e.statut == Statut::Reussi)
    }
}

impl JeuOuvert {
    fn calculer(jeu: JeuBids, sortie: &Sortie, profil: Profil) -> JeuOuvert {
        let derivees = sortie.derivees(&jeu);
        let mut lignes = Vec::new();
        for (i, sujet) in jeu.sujets.iter().enumerate() {
            for (j, session) in sujet.sessions.iter().enumerate() {
                let chemins = CheminsSession::new(&derivees, sujet, session);
                let qc = Qc::lire(&chemins.qc()).unwrap_or_default();
                let ajouts = Ajouts::lire(&chemins.fichier_ajouts()).unwrap_or_default();
                let essais = lister_essais(&dossier_essais(&chemins.racine_guioxide(), chemins.dossier_session()));
                let chemins = chemins.avec_ajouts(ajouts.clone());
                lignes.push(Ligne {
                    sujet: i,
                    session: j,
                    etats: etats_chemins(&chemins, session),
                    qc,
                    ajouts,
                    essais,
                });
            }
        }
        JeuOuvert {
            jeu,
            lignes,
            profil,
            libre: false,
        }
    }

    /// Jeu libre : une seule séance, en mémoire, faite des fichiers `ajouts` (les piles ajoutées sont ses piles).
    pub fn libre(ajouts: Ajouts, profil: Profil) -> JeuOuvert {
        let contraste = profil.contrastes.first().map_or("T2w", String::as_str);
        let sujet = Sujet {
            id: "libre".to_owned(),
            sessions: vec![Session {
                id: None,
                age: None,
                piles: ajouts.piles(contraste),
            }],
        };
        let jeu = JeuBids {
            racine: PathBuf::new(),
            racine_etude: PathBuf::new(),
            nom: "jeu libre".to_owned(),
            version_bids: None,
            sujets: vec![sujet],
            derivees: Vec::new(),
            avertissements: Vec::new(),
        };
        let mut ouvert = JeuOuvert {
            jeu,
            lignes: vec![Ligne {
                sujet: 0,
                session: 0,
                etats: Default::default(),
                qc: Qc::default(),
                ajouts,
                essais: Vec::new(),
            }],
            profil,
            libre: true,
        };
        ouvert.relire_ligne(0, &Sortie::Etude);
        ouvert
    }

    /// Chemins de la séance de `ligne` dans la sortie choisie, fichiers ajoutés compris.
    pub fn chemins(&self, ligne: &Ligne, sortie: &Sortie) -> CheminsSession {
        let sujet = &self.jeu.sujets[ligne.sujet];
        let session = &sujet.sessions[ligne.session];
        if self.libre {
            CheminsSession::libre(sujet, session, ligne.ajouts.clone())
        } else {
            CheminsSession::new(&sortie.derivees(&self.jeu), sujet, session).avec_ajouts(ligne.ajouts.clone())
        }
    }

    /// Chemins affichés : ceux de la séance, avec l'essai choisi (s'il est de cette séance et réussi) devant l'étude.
    pub fn chemins_affiches(&self, ligne: &Ligne, sortie: &Sortie, essai: Option<&Path>) -> CheminsSession {
        self.chemins(ligne, sortie)
            .avec_essai(ligne.essai(essai).map(Essai::derivees))
    }

    /// Recalcule les états d'une ligne (après un changement de ses ajouts ou de ses essais) ; jeu libre : ses piles
    /// aussi.
    pub fn relire_ligne(&mut self, i: usize, sortie: &Sortie) {
        if self.libre {
            let contraste = self.profil.contrastes.first().map_or("T2w", String::as_str).to_owned();
            self.jeu.sujets[0].sessions[0].piles = self.lignes[0].ajouts.piles(&contraste);
        }
        let ligne = &self.lignes[i];
        let chemins = self.chemins(ligne, sortie);
        let etats = etats_chemins(&chemins, &self.jeu.sujets[ligne.sujet].sessions[ligne.session]);
        let essais = if self.libre {
            Vec::new()
        } else {
            lister_essais(&dossier_essais(&chemins.racine_guioxide(), chemins.dossier_session()))
        };
        self.lignes[i].etats = etats;
        self.lignes[i].essais = essais;
    }

    /// `sub-X / ses-Y` (ou `sub-X` sans session) ; « jeu libre » pour un jeu libre.
    pub fn libelle(&self, ligne: &Ligne) -> String {
        if self.libre {
            return "jeu libre".to_owned();
        }
        let sujet = &self.jeu.sujets[ligne.sujet];
        match &sujet.sessions[ligne.session].id {
            Some(ses) => format!("{} / {ses}", sujet.id),
            None => sujet.id.clone(),
        }
    }

    pub fn age(&self, ligne: &Ligne) -> Option<f64> {
        self.jeu.sujets[ligne.sujet].sessions[ligne.session].age
    }

    /// Âge de la session écrit selon le profil (« 30,5 SA »).
    pub fn age_ecrit(&self, ligne: &Ligne) -> Option<String> {
        self.age(ligne).map(|a| self.profil.format_age(a))
    }

    /// État de l'étape montrée par l'étape `etape` du profil (jeu BIDS : lu dans les dérivées).
    pub fn etat<'a>(&self, ligne: &'a Ligne, etape: Etape) -> &'a EtatEtape {
        &ligne.etats[usize::from(etape.numero() - 1)]
    }
}

/// Un jeu ouvert récemment, avec la sortie utilisée (le profil se devine à la réouverture).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub chemin: PathBuf,
    pub sortie: Sortie,
}

/// Indexation ou recalcul des états, sur un fil d'arrière-plan.
pub struct Chargement {
    pub description: String,
    recepteur: mpsc::Receiver<Result<JeuOuvert, String>>,
}

impl Chargement {
    /// Indexe le jeu qui contient `chemin`, l'âge lu dans la colonne du profil.
    pub fn ouvrir(ctx: &egui::Context, chemin: PathBuf, sortie: Sortie, profil: Profil) -> Chargement {
        let description = format!("Indexation de {}", chemin.display());
        Chargement::lancer(ctx, description, move || {
            let jeu = guioxide_bids::indexer_avec(&chemin, profil.colonne_age()).map_err(|e| e.to_string())?;
            Ok(JeuOuvert::calculer(jeu, &sortie, profil))
        })
    }

    /// Recalcule les états d'un jeu déjà indexé pour une autre sortie.
    pub fn recalculer(ctx: &egui::Context, ouvert: &JeuOuvert, sortie: Sortie) -> Chargement {
        let (jeu, profil) = (ouvert.jeu.clone(), ouvert.profil.clone());
        Chargement::lancer(ctx, "Lecture des dérivées".to_owned(), move || {
            Ok(JeuOuvert::calculer(jeu, &sortie, profil))
        })
    }

    fn lancer(
        ctx: &egui::Context,
        description: String,
        travail: impl FnOnce() -> Result<JeuOuvert, String> + Send + 'static,
    ) -> Chargement {
        let (emetteur, recepteur) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = emetteur.send(travail());
            ctx.request_repaint();
        });
        Chargement { description, recepteur }
    }

    /// Résultat, s'il est arrivé.
    pub fn resultat(&self) -> Option<Result<JeuOuvert, String>> {
        match self.recepteur.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("le fil d'indexation s'est arrêté".to_owned())),
        }
    }
}

/// Ce que l'utilisateur a demandé sur l'écran d'ouverture ; l'application l'exécute.
pub enum Action {
    Ouvrir(PathBuf, Sortie),
    ChoisirDossier,
    /// Nouvelle séance à partir de piles NIfTI.
    ChoisirPiles,
    ChangerSortie(Sortie),
    OuvrirSession,
    /// Ajouter des fichiers, ou des dossiers, à la séance choisie (ou à un jeu libre).
    AjouterFichiers,
    AjouterDossiers,
    /// Fenêtre des fichiers ajoutés.
    VoirAjouts,
    /// Rouvrir le dernier jeu libre (préférences).
    RouvrirLibre,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tri {
    Session,
    Age,
}

/// État propre à l'écran : filtres, tri, saisie du répertoire libre.
pub struct EcranOuverture {
    recherche: String,
    contraste: Option<String>,
    non_termine_seulement: bool,
    tri: Tri,
    croissant: bool,
    saisie_libre: String,
    /// Fenêtre « Parcourir… » du répertoire libre, ouverte.
    parcourir: Option<Dialogue>,
}

impl Default for EcranOuverture {
    fn default() -> Self {
        EcranOuverture {
            recherche: String::new(),
            contraste: None,
            non_termine_seulement: false,
            tri: Tri::Session,
            croissant: true,
            saisie_libre: String::new(),
            parcourir: None,
        }
    }
}

impl EcranOuverture {
    /// État vide : zone de dépôt et jeux récents.
    /// `dernier_libre` : nombre de fichiers du dernier jeu libre, s'il y en a un à rouvrir.
    pub fn vide(
        &self,
        ui: &mut Ui,
        recents: &[Recent],
        dernier_libre: Option<usize>,
        depot_survole: bool,
        actions: &mut Vec<Action>,
    ) {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            let bordure = if depot_survole { theme::ACCENT } else { theme::BORDURE };
            let zone = egui::Frame::new()
                .stroke((1.0, bordure))
                .corner_radius(8.0)
                .inner_margin(32.0)
                .show(ui, |ui| {
                    ui.set_width(480.0);
                    ui.vertical_centered(|ui| {
                        ui.heading("Ouvrir un jeu BIDS");
                        ui.label(
                            RichText::new("Glisser un dossier ici, ou cliquer pour le choisir")
                                .color(theme::TEXTE_SECONDAIRE),
                        );
                    });
                });
            if zone
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(Action::ChoisirDossier);
            }
            ui.add_space(12.0);
            let piles = egui::Frame::new()
                .stroke((1.0, bordure))
                .corner_radius(8.0)
                .inner_margin(20.0)
                .show(ui, |ui| {
                    ui.set_width(480.0 + 24.0);
                    ui.vertical_centered(|ui| {
                        ui.strong("Nouvelle séance à partir de piles NIfTI");
                        ui.label(
                            RichText::new("Glisser des fichiers .nii / .nii.gz ici, ou cliquer pour les choisir")
                                .color(theme::TEXTE_SECONDAIRE),
                        );
                    });
                });
            if piles
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(Action::ChoisirPiles);
            }
            ui.add_space(12.0);
            let libre = egui::Frame::new()
                .stroke((1.0, bordure))
                .corner_radius(8.0)
                .inner_margin(20.0)
                .show(ui, |ui| {
                    ui.set_width(480.0 + 24.0);
                    ui.vertical_centered(|ui| {
                        ui.strong("Jeu libre : fichiers de tout type");
                        ui.label(
                            RichText::new(
                                "Masques, volumes, segmentations, surfaces, dossier de sortie d'un outil… sans BIDS, \
                                 sans copie",
                            )
                            .color(theme::TEXTE_SECONDAIRE),
                        );
                    });
                });
            if libre
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(Action::AjouterFichiers);
            }
            if let Some(n) = dernier_libre {
                ui.add_space(6.0);
                if ui
                    .link(format!("Rouvrir le dernier jeu libre ({n} fichiers)"))
                    .clicked()
                {
                    actions.push(Action::RouvrirLibre);
                }
            }
            if !recents.is_empty() {
                ui.add_space(24.0);
                ui.label(RichText::new("Récents").color(theme::TEXTE_SECONDAIRE));
                for recent in recents {
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - 480.0).max(0.0) / 2.0);
                        let badge = match recent.sortie {
                            Sortie::Etude => "étude",
                            Sortie::Libre(_) => "test",
                        };
                        ui.label(RichText::new(badge).small().color(theme::TEXTE_SECONDAIRE));
                        if ui.link(recent.chemin.display().to_string()).clicked() {
                            actions.push(Action::Ouvrir(recent.chemin.clone(), recent.sortie.clone()));
                        }
                    });
                }
            }
        });
    }

    /// Jeu chargé : informations à gauche, sortie à droite, tableau au centre.
    pub fn jeu(
        &mut self,
        ui: &mut Ui,
        ouvert: &JeuOuvert,
        sortie: &Sortie,
        selection: &mut Option<usize>,
        actions: &mut Vec<Action>,
    ) {
        egui::Panel::left("ouverture_jeu")
            .max_size(480.0)
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| self.panneau_jeu(ui, ouvert));
        egui::Panel::right("ouverture_sortie")
            .max_size(480.0)
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                self.panneau_sortie(ui, &ouvert.jeu, sortie, actions);
                ui.add_space(12.0);
                ui.separator();
                panneau_ajouts(ui, ouvert, selection.and_then(|i| ouvert.lignes.get(i)), actions);
            });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::Panel::bottom("ouverture_action")
                .show_separator_line(false)
                .show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let ligne = selection.and_then(|i| ouvert.lignes.get(i));
                        let texte = match ligne {
                            Some(l) => format!("Ouvrir {} →", ouvert.libelle(l)),
                            None => "Choisir une séance".to_owned(),
                        };
                        if ui
                            .add_enabled(ligne.is_some(), egui::Button::new(texte))
                            .on_hover_text("ou double-clic sur la ligne")
                            .clicked()
                        {
                            actions.push(Action::OuvrirSession);
                        }
                    });
                });
            self.tableau(ui, ouvert, selection, actions);
        });
    }

    /// Le jeu, rien d'autre : nom, chemin, taille, dérivées, avertissements.
    fn panneau_jeu(&mut self, ui: &mut Ui, ouvert: &JeuOuvert) {
        let jeu = &ouvert.jeu;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.heading(&jeu.nom);
            ui.label(
                RichText::new(jeu.racine.display().to_string())
                    .small()
                    .monospace()
                    .color(theme::TEXTE_SECONDAIRE),
            );
            ui.add_space(6.0);
            let pluriel = |n: usize, mot: &str| format!("{n} {mot}{}", if n > 1 { "s" } else { "" });
            ui.label(format!(
                "BIDS {} · {} · {}",
                jeu.version_bids.as_deref().unwrap_or("version non indiquée"),
                pluriel(jeu.sujets.len(), "sujet"),
                pluriel(jeu.nb_sessions(), "séance"),
            ));
            ui.add_space(8.0);
            ui.strong("Dérivées de l'étude");
            if jeu.derivees.is_empty() {
                ui.label(RichText::new("aucune").color(theme::TEXTE_SECONDAIRE));
            }
            for d in &jeu.derivees {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&d.pipeline).monospace());
                    ui.label(
                        RichText::new(d.generateur.as_deref().unwrap_or("version inconnue"))
                            .color(theme::TEXTE_SECONDAIRE),
                    );
                });
            }
            if !jeu.avertissements.is_empty() {
                ui.add_space(8.0);
                ui.strong(format!("Avertissements ({})", jeu.avertissements.len()));
                for a in &jeu.avertissements {
                    ui.label(RichText::new(format!("⚠ {a}")).color(theme::ACCENT));
                }
            }
        });
    }

    fn panneau_sortie(&mut self, ui: &mut Ui, jeu: &JeuBids, sortie: &Sortie, actions: &mut Vec<Action>) {
        ui.strong("Dossier de sortie");
        ui.add_space(4.0);
        if ui.radio(*sortie == Sortie::Etude, "Étude — dérivées BIDS").clicked() && *sortie != Sortie::Etude {
            actions.push(Action::ChangerSortie(Sortie::Etude));
        }
        ui.label(
            RichText::new(jeu.derivees_etude().display().to_string())
                .small()
                .monospace()
                .color(theme::TEXTE_SECONDAIRE),
        );
        ui.add_space(8.0);
        let libre = matches!(sortie, Sortie::Libre(_));
        if ui.radio(libre, "Dossier de sortie à part").clicked() && !libre && !self.saisie_libre.trim().is_empty() {
            actions.push(Action::ChangerSortie(Sortie::Libre(PathBuf::from(
                self.saisie_libre.trim(),
            ))));
        }
        if let Sortie::Libre(chemin) = sortie
            && self.saisie_libre.is_empty()
        {
            self.saisie_libre = chemin.display().to_string();
        }
        ui.horizontal(|ui| {
            let champ = ui.add(
                egui::TextEdit::singleline(&mut self.saisie_libre)
                    .hint_text("chemin")
                    .desired_width(180.0),
            );
            let valide = champ.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Parcourir…").clicked() && self.parcourir.is_none() {
                self.parcourir = Some(Dialogue::dossier(ui.ctx(), "Dossier de sortie à part"));
            }
            if let Some(resultat) = self.parcourir.as_ref().and_then(Dialogue::resultat) {
                self.parcourir = None;
                if let Some(dossier) = resultat {
                    self.saisie_libre = dossier.display().to_string();
                    actions.push(Action::ChangerSortie(Sortie::Libre(dossier)));
                }
            } else if valide && !self.saisie_libre.trim().is_empty() {
                actions.push(Action::ChangerSortie(Sortie::Libre(PathBuf::from(
                    self.saisie_libre.trim(),
                ))));
            }
        });
        if libre {
            ui.label(
                RichText::new("Les états du tableau sont ceux de ce dossier, pas de l'étude.")
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        }
    }

    /// Filtres du tableau, sur la ligne de la recherche.
    fn filtres(&mut self, ui: &mut Ui, jeu: &JeuBids) {
        egui::ComboBox::from_id_salt("ouverture_contraste")
            .selected_text(format!("Contraste : {}", self.contraste.as_deref().unwrap_or("tous")))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.contraste, None, "tous");
                for c in jeu.contrastes() {
                    ui.selectable_value(&mut self.contraste, Some(c.to_owned()), c);
                }
            });
        ui.checkbox(&mut self.non_termine_seulement, "Non terminé seulement");
    }

    fn lignes_visibles(&self, ouvert: &JeuOuvert) -> Vec<usize> {
        let recherche = self.recherche.to_lowercase();
        let mut visibles: Vec<usize> = (0..ouvert.lignes.len())
            .filter(|&i| {
                let l = &ouvert.lignes[i];
                let session = &ouvert.jeu.sujets[l.sujet].sessions[l.session];
                (recherche.is_empty() || ouvert.libelle(l).to_lowercase().contains(&recherche))
                    && self
                        .contraste
                        .as_ref()
                        .is_none_or(|c| session.contrastes().contains(c.as_str()))
                    && (!self.non_termine_seulement || l.etats.iter().any(|e| *e != EtatEtape::Terminee))
            })
            .collect();
        if self.tri == Tri::Age {
            // Les sessions sans âge restent en fin de liste, dans les deux sens.
            let age = |i: usize| ouvert.age(&ouvert.lignes[i]);
            let (mut datees, sans_age): (Vec<usize>, Vec<usize>) =
                visibles.into_iter().partition(|&i| age(i).is_some());
            datees.sort_by(|&a, &b| age(a).unwrap_or_default().total_cmp(&age(b).unwrap_or_default()));
            if !self.croissant {
                datees.reverse();
            }
            datees.extend(sans_age);
            return datees;
        }
        if !self.croissant {
            visibles.reverse();
        }
        visibles
    }

    fn tableau(&mut self, ui: &mut Ui, ouvert: &JeuOuvert, selection: &mut Option<usize>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.recherche).hint_text("Rechercher un sujet ou une séance"));
            self.filtres(ui, &ouvert.jeu);
        });
        ui.add_space(4.0);
        let visibles = self.lignes_visibles(ouvert);
        let hauteur = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
        // Une colonne par étape du profil : son nom, abrégé s'il est long (nom entier et numéro au survol).
        let etapes_bids: Vec<Etape> = ouvert.profil.etapes.iter().filter_map(|e| e.vue.etape_bids()).collect();
        let etapes: Vec<(usize, &str)> = ouvert
            .profil
            .etapes
            .iter()
            .enumerate()
            .map(|(i, e)| (i + 1, e.nom.as_str()))
            .collect();
        let abrege_age = ouvert
            .profil
            .age
            .as_ref()
            .map_or("Âge", |a| a.abrege.as_str())
            .to_owned();
        TableBuilder::new(ui)
            .striped(true)
            .sense(Sense::click())
            .column(Column::initial(200.0).at_least(120.0))
            .column(Column::initial(80.0))
            .column(Column::initial(120.0))
            .columns(Column::auto().at_least(32.0), etapes.len())
            .column(Column::initial(110.0))
            .column(Column::remainder())
            .header(hauteur, |mut entete| {
                entete.col(|ui| {
                    self.entete_triable(ui, "Séance", Tri::Session);
                });
                entete.col(|ui| {
                    let reponse = self.entete_triable(ui, &abrege_age, Tri::Age);
                    if let Some(age) = &ouvert.profil.age {
                        reponse.on_hover_text(&age.libelle);
                    }
                });
                entete.col(|ui| {
                    ui.strong("Contrastes");
                });
                for (n, nom) in &etapes {
                    entete.col(|ui| {
                        ui.strong(nom_court(nom)).on_hover_text(format!("étape {n} · {nom}"));
                    });
                }
                entete.col(|ui| {
                    ui.strong("Validation")
                        .on_hover_text(format!("avis de l'opérateur, étapes 1 à {}", etapes.len()));
                });
                entete.col(|_| {});
            })
            .body(|corps| {
                corps.rows(hauteur, visibles.len(), |mut rangee| {
                    let i = visibles[rangee.index()];
                    let ligne = &ouvert.lignes[i];
                    let session = &ouvert.jeu.sujets[ligne.sujet].sessions[ligne.session];
                    rangee.set_selected(*selection == Some(i));
                    rangee.col(|ui| {
                        ui.label(ouvert.libelle(ligne));
                    });
                    rangee.col(|ui| {
                        ui.label(ouvert.age_ecrit(ligne).unwrap_or_else(|| "—".to_owned()));
                    });
                    rangee.col(|ui| {
                        ui.label(session.contrastes().into_iter().collect::<Vec<_>>().join(" "));
                    });
                    for etape in &etapes_bids {
                        rangee.col(|ui| pastille_etat(ui, ouvert.etat(ligne, *etape)));
                    }
                    rangee.col(|ui| avis_session(ui, &ligne.qc, &etapes_bids));
                    rangee.col(|_| {});
                    let reponse = rangee.response();
                    if reponse.clicked() {
                        *selection = Some(i);
                    }
                    if reponse.double_clicked() {
                        actions.push(Action::OuvrirSession);
                    }
                });
            });
    }

    fn entete_triable(&mut self, ui: &mut Ui, titre: &str, tri: Tri) -> egui::Response {
        let fleche = match (self.tri == tri, self.croissant) {
            (false, _) => "",
            (true, true) => " ⏶",
            (true, false) => " ⏷",
        };
        let reponse = ui.add(egui::Button::new(RichText::new(format!("{titre}{fleche}")).strong()).frame(false));
        if reponse.clicked() {
            if self.tri == tri {
                self.croissant = !self.croissant;
            } else {
                (self.tri, self.croissant) = (tri, true);
            }
        }
        reponse
    }
}

/// Avis de l'opérateur pour les étapes du profil : ✓ validé, ? à revoir, ✗ rejeté, · non évalué.
/// Fichiers ajoutés à la main à la séance choisie (ou au jeu libre) : sous le dossier de sortie, avec le nom de la
/// séance, pour que l'on sache à quoi ils s'ajoutent.
fn panneau_ajouts(ui: &mut Ui, ouvert: &JeuOuvert, ligne: Option<&Ligne>, actions: &mut Vec<Action>) {
    ui.strong(match (ouvert.libre, ligne) {
        (true, _) => "Fichiers du jeu libre".to_owned(),
        (false, Some(l)) => format!("Fichiers ajoutés à {}", ouvert.libelle(l)),
        (false, None) => "Fichiers ajoutés".to_owned(),
    });
    let n = ligne.map_or(0, |l| l.ajouts.fichiers.len());
    ui.label(
        RichText::new(match (ligne, n) {
            (None, _) if !ouvert.libre => "choisir une séance".to_owned(),
            (_, 0) => "aucun".to_owned(),
            (_, 1) => "1 fichier".to_owned(),
            (_, n) => format!("{n} fichiers"),
        })
        .color(theme::TEXTE_SECONDAIRE),
    );
    ui.horizontal_wrapped(|ui| {
        if ui.button("Ajouter des fichiers…").clicked() {
            actions.push(Action::AjouterFichiers);
        }
        if ui.button("Ajouter un dossier…").clicked() {
            actions.push(Action::AjouterDossiers);
        }
        if n > 0 && ui.button("Voir la liste").clicked() {
            actions.push(Action::VoirAjouts);
        }
    });
}

/// Nom d'étape en tête de colonne : entier jusqu'à 10 lettres, sinon ses 8 premières et un point.
fn nom_court(nom: &str) -> String {
    if nom.chars().count() <= 10 {
        nom.to_owned()
    } else {
        format!("{}.", nom.chars().take(8).collect::<String>())
    }
}

fn avis_session(ui: &mut Ui, qc: &Qc, etapes: &[Etape]) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for &etape in etapes {
            let (signe, couleur, detail) = match qc.evaluation(etape) {
                Some(e) => {
                    let (s, c) = match e.avis {
                        Avis::Valide => ("✓", theme::TERMINE),
                        Avis::ARevoir => ("?", theme::ACCENT),
                        Avis::Rejete => ("✗", theme::ERREUR),
                    };
                    let note = if e.note.is_empty() {
                        String::new()
                    } else {
                        format!(" : {}", e.note)
                    };
                    (
                        s,
                        c,
                        format!("{etape} : {} par {}{note}", e.avis.libelle(), e.operateur),
                    )
                }
                None => ("·", theme::TEXTE_SECONDAIRE, format!("{etape} : non évaluée")),
            };
            ui.label(RichText::new(signe).monospace().color(couleur))
                .on_hover_text(detail);
        }
    });
}

/// Dossiers et fichiers déposés dans la fenêtre pendant cette image.
pub fn depot(ctx: &egui::Context) -> Vec<PathBuf> {
    ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path())
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .collect()
    })
}

/// Vrai si l'utilisateur survole la fenêtre avec un fichier.
pub fn depot_survole(ctx: &egui::Context) -> bool {
    ctx.input(|i| !i.raw.hovered_files.is_empty())
}

/// Ajoute `recent` en tête de liste (sans doublon), dix au plus.
pub fn memoriser(recents: &mut Vec<Recent>, recent: Recent) {
    recents.retain(|r| r.chemin != recent.chemin);
    recents.insert(0, recent);
    recents.truncate(10);
}

/// Racine à mémoriser : celle de l'étude, pour retrouver le même jeu quel que soit le dossier déposé.
pub fn chemin_recent(jeu: &JeuBids) -> &Path {
    &jeu.racine_etude
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_d_etapes_en_tete_de_colonne() {
        assert_eq!(nom_court("Examen"), "Examen");
        assert_eq!(nom_court("Simulation"), "Simulation");
        assert_eq!(nom_court("Reconstruction"), "Reconstr.");
        assert_eq!(nom_court("Super-résolution"), "Super-ré.");
    }

    #[test]
    fn recents_sans_doublon_et_bornes() {
        let r = |n: usize| Recent {
            chemin: PathBuf::from(format!("/j{n}")),
            sortie: Sortie::Etude,
        };
        let mut recents = Vec::new();
        for n in 0..12 {
            memoriser(&mut recents, r(n));
        }
        memoriser(&mut recents, r(5));
        assert_eq!(recents.len(), 10);
        assert_eq!(recents[0], r(5));
        assert_eq!(recents.iter().filter(|x| **x == r(5)).count(), 1);
    }
}
