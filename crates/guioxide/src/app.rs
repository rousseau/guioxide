//! État global et gabarit commun des écrans : en-tête, onglets, panneaux, barre de pied (`docs/interface.md`).

use std::path::PathBuf;

use egui::{Align, FontFamily, FontId, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui};
use guioxide_bids::{CheminsSession, Etape, EtatEtape, maintenant_iso};
use guioxide_geom::PointMonde;
use guioxide_profil::{Profil, SortieUlf, Vue};
use guioxide_view::{pastille_etat, polices, theme};

use crate::calculs::{self as calc, Calculs, Contexte};
use crate::capture::Capture;
use crate::dialogue::Dialogue;
use crate::etapes::Visualisation;
use crate::import::{self, Demande, Import};
use crate::ouverture::{self, Action, Chargement, EcranOuverture, JeuOuvert, Recent, Sortie};

/// Clé des jeux récents dans le stockage d'eframe.
const CLE_RECENTS: &str = "recents";
/// Clé du nom de l'opérateur (validation).
const CLE_OPERATEUR: &str = "operateur";
/// Clés des réglages des calculs et des durées mesurées des étapes.
const CLE_REGLAGES: &str = "calculs_reglages";
const CLE_DUREES: &str = "calculs_durees";

/// Ce qu'on fera du chemin choisi dans la fenêtre ouverte.
enum Choix {
    Jeu,
    Capture,
}

/// Un onglet : l'écran d'ouverture ou une étape de la barre du profil, désignée par la vue qui la montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onglet {
    Ouverture,
    Vue(Vue),
}

pub struct Application {
    ouvert: Option<JeuOuvert>,
    /// Dossier de sortie de `medx ulf` ouvert (profil ULF), à la place d'un jeu BIDS.
    ulf: Option<SortieUlf>,
    /// Profil du jeu ou du dossier ouvert : barre d'étapes, âge, contrastes.
    profil: Profil,
    /// Profil demandé par `--profil`, pour les jeux BIDS ; sinon le fœtal.
    profil_demande: Option<Profil>,
    chargement: Option<Chargement>,
    /// Dernière erreur d'ouverture, affichée jusqu'à la prochaine tentative.
    erreur: Option<String>,
    sortie: Sortie,
    /// Indice de la session choisie dans `ouvert.lignes`.
    selection: Option<usize>,
    onglet: Onglet,
    ecran_ouverture: EcranOuverture,
    recents: Vec<Recent>,
    /// Curseur partagé par toutes les vues (monde, RAS, mm).
    curseur: PointMonde,
    visualisation: Visualisation,
    /// Contexte wgpu d'eframe, pour la vue 3D.
    rendu: Option<egui_wgpu::RenderState>,
    /// Options de la ligne de commande appliquées à l'ouverture du jeu (`--onglet` : numéro d'étape, `--session`).
    onglet_initial: Option<u8>,
    session_initiale: Option<String>,
    capture: Option<Capture>,
    /// `--capture` : jeu ouvert seulement quand la fenêtre a sa taille de capture (le cadrage des vues se fixe à la
    /// première image affichée).
    jeu_differe: Option<PathBuf>,
    /// Message de la barre de pied (capture enregistrée…).
    message: Option<String>,
    /// Fenêtre de choix de fichier ouverte (une seule à la fois).
    dialogue: Option<(Dialogue, Choix)>,
    /// Nouvelle séance à partir de piles NIfTI, et chaîne de calcul lancée.
    import: Import,
    /// Calculs de la session choisie (barre d'étapes), chaîne lancée, journal.
    calculs: Calculs,
}

/// Options de la ligne de commande.
#[derive(Default)]
pub struct Options {
    pub jeu: Option<PathBuf>,
    /// Numéro de l'étape à ouvrir (1 à 9, selon le profil).
    pub onglet: Option<u8>,
    /// Profil des jeux BIDS (`--profil`) ; un dossier de `medx ulf` prend toujours le profil ULF.
    pub profil: Option<Profil>,
    /// Texte contenu dans le libellé de la session à ouvrir (`sub-01 / ses-02`).
    pub session: Option<String>,
    /// Capturer la fenêtre dans ce fichier une fois les données affichées, puis quitter.
    pub capture: Option<PathBuf>,
    /// Piles NIfTI d'une nouvelle séance.
    pub piles: Vec<PathBuf>,
    /// Ouvrir le journal des calculs.
    pub calculs: bool,
}

impl Application {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        let Options {
            jeu,
            onglet,
            session,
            capture,
            piles,
            calculs,
            profil,
        } = options;
        let recents = cc
            .storage
            .and_then(|s| eframe::get_value(s, CLE_RECENTS))
            .unwrap_or_default();
        let mut app = Self {
            ouvert: None,
            ulf: None,
            profil: profil.clone().unwrap_or_else(Profil::foetal),
            profil_demande: profil,
            chargement: None,
            erreur: None,
            sortie: Sortie::Etude,
            selection: None,
            onglet: Onglet::Ouverture,
            ecran_ouverture: EcranOuverture::default(),
            recents,
            curseur: PointMonde::default(),
            visualisation: Visualisation::new(&cc.egui_ctx),
            rendu: cc.wgpu_render_state.clone(),
            onglet_initial: onglet,
            session_initiale: session,
            capture: capture.map(|c| Capture::new(c, true, true).a_l_echelle_un(crate::capture::TAILLE_FENETRE)),
            jeu_differe: None,
            message: None,
            dialogue: None,
            import: Import::default(),
            calculs: Calculs::default(),
        };
        if let Some(s) = cc.storage {
            app.calculs.reglages = eframe::get_value(s, CLE_REGLAGES).unwrap_or_default();
            app.calculs.durees = eframe::get_value(s, CLE_DUREES).unwrap_or_default();
        }
        app.calculs.journal = calculs;
        // Opérateur : celui de la dernière validation, sinon le compte de la session.
        let operateur: Option<String> = cc.storage.and_then(|s| eframe::get_value(s, CLE_OPERATEUR));
        *app.visualisation.operateur() = operateur.or_else(|| std::env::var("USER").ok()).unwrap_or_default();
        if !piles.is_empty() {
            app.import.ajouter(piles);
        }
        if let Some(chemin) = jeu {
            if app.capture.is_some() {
                app.jeu_differe = Some(chemin);
            } else {
                app.ouvrir(&cc.egui_ctx, chemin, Sortie::Etude);
            }
        }
        app
    }

    /// Ouvre un dossier : sortie de `medx ulf` (profil ULF, lue tout de suite : fichiers légers), sinon jeu BIDS
    /// (indexé en arrière-plan, avec le profil demandé ou le fœtal).
    fn ouvrir(&mut self, ctx: &egui::Context, chemin: PathBuf, sortie: Sortie) {
        self.erreur = None;
        if guioxide_profil::est_sortie_ulf(&chemin) {
            self.ouvrir_ulf(&chemin);
            return;
        }
        let profil = self.profil_demande.clone().unwrap_or_else(Profil::foetal);
        self.chargement = Some(Chargement::ouvrir(ctx, chemin, sortie.clone(), profil));
        self.sortie = sortie;
    }

    fn ouvrir_ulf(&mut self, chemin: &std::path::Path) {
        let sortie = SortieUlf::lire(chemin);
        let profil = Profil::ulf();
        // Onglet demandé, sinon la dernière étape (le volume reconstruit).
        let vue = self
            .onglet_initial
            .take()
            .and_then(|n| profil.etape(n))
            .or(profil.etapes.last())
            .map_or(profil.premiere_vue(), |e| e.vue);
        self.onglet = Onglet::Vue(vue);
        ouverture::memoriser(
            &mut self.recents,
            Recent {
                chemin: sortie.dossier.clone(),
                sortie: Sortie::Etude,
            },
        );
        self.ouvert = None;
        self.selection = None;
        self.session_initiale = None;
        self.ulf = Some(sortie);
        self.profil = profil;
    }

    fn choisir_dossier(&mut self, ctx: &egui::Context) {
        if self.dialogue.is_none() {
            self.dialogue = Some((Dialogue::dossier(ctx, "Ouvrir un jeu BIDS"), Choix::Jeu));
        }
    }

    /// Reçoit le chemin choisi dans la fenêtre de choix, une fois celle-ci fermée.
    fn suivre_dialogue(&mut self, ctx: &egui::Context) {
        let Some(resultat) = self.dialogue.as_ref().and_then(|(d, _)| d.resultat()) else {
            return;
        };
        let Some((_, choix)) = self.dialogue.take() else {
            return;
        };
        let Some(chemin) = resultat else {
            return; // annulée
        };
        match choix {
            Choix::Jeu => self.ouvrir(ctx, chemin, Sortie::Etude),
            Choix::Capture => {
                if self.capture.is_none() {
                    self.capture = Some(Capture::new(chemin, false, false));
                }
            }
        }
    }

    /// Reçoit le résultat d'un chargement terminé.
    fn suivre_chargement(&mut self) {
        let Some(resultat) = self.chargement.as_ref().and_then(Chargement::resultat) else {
            return;
        };
        self.chargement = None;
        match resultat {
            Ok(ouvert) => {
                let meme_jeu = self.ouvert.as_ref().is_some_and(|o| o.jeu.racine == ouvert.jeu.racine);
                if !meme_jeu {
                    self.selection = match self.session_initiale.take() {
                        Some(texte) => ouvert.lignes.iter().position(|l| ouvert.libelle(l).contains(&texte)),
                        None if self.onglet_initial.is_some() => (!ouvert.lignes.is_empty()).then_some(0),
                        None => (ouvert.lignes.len() == 1).then_some(0),
                    };
                    self.onglet = self
                        .onglet_initial
                        .take()
                        .and_then(|n| ouvert.profil.etape(n))
                        .map_or(Onglet::Ouverture, |e| Onglet::Vue(e.vue));
                }
                self.ulf = None;
                self.profil = ouvert.profil.clone();
                let chemin = ouverture::chemin_recent(&ouvert.jeu).to_path_buf();
                ouverture::memoriser(
                    &mut self.recents,
                    Recent {
                        chemin,
                        sortie: self.sortie.clone(),
                    },
                );
                self.ouvert = Some(ouvert);
            }
            Err(message) => self.erreur = Some(message),
        }
    }

    fn executer(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Ouvrir(chemin, sortie) => self.ouvrir(ctx, chemin, sortie),
            Action::ChoisirDossier => self.choisir_dossier(ctx),
            Action::ChoisirPiles => self.import.choisir_piles(ctx),
            Action::ChangerSortie(sortie) => {
                if let Some(ouvert) = &self.ouvert {
                    self.chargement = Some(Chargement::recalculer(ctx, ouvert, sortie.clone()));
                }
                self.sortie = sortie;
            }
            Action::OuvrirSession => {
                if self.selection.is_some() {
                    self.onglet = Onglet::Vue(self.profil.premiere_vue());
                }
            }
        }
    }

    fn etat(&self, etape: Etape) -> Option<&EtatEtape> {
        let ouvert = self.ouvert.as_ref()?;
        Some(ouvert.etat(ouvert.lignes.get(self.selection?)?, etape))
    }

    /// État de l'étape montrée par `vue` : dans le dossier ULF, ou dans les dérivées de la session choisie.
    fn etat_vue(&self, vue: Vue) -> Option<EtatEtape> {
        match &self.ulf {
            Some(ulf) => Some(ulf.etat(vue)),
            None => self.etat(vue.etape_bids()?).cloned(),
        }
    }

    /// `1`…`9` changent d'onglet (étapes du profil) ; `Ctrl/Cmd + O` ouvre un jeu ; un dossier déposé est ouvert, des fichiers NIfTI
    /// déposés vont dans une nouvelle séance.
    fn raccourcis(&mut self, ctx: &egui::Context) {
        let depose = ouverture::depot(ctx);
        let (nifti, autres): (Vec<PathBuf>, Vec<PathBuf>) = depose.into_iter().partition(|p| import::est_nifti(p));
        if !nifti.is_empty() {
            self.import.ajouter(nifti);
        } else if let Some(chemin) = autres.into_iter().next() {
            self.ouvrir(ctx, chemin, Sortie::Etude);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O))) {
            self.choisir_dossier(ctx);
        }
        let capturer = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
        if self.capture.is_none() && self.dialogue.is_none() && ctx.input_mut(|i| i.consume_shortcut(&capturer)) {
            let fenetre = rfd::AsyncFileDialog::new()
                .set_title("Enregistrer une capture de la fenêtre")
                .set_file_name(format!("guioxide-{}.png", maintenant_iso().replace(':', "-")))
                .add_filter("PNG", &["png"]);
            self.dialogue = Some((Dialogue::enregistrer(ctx, fenetre), Choix::Capture));
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return; // un champ de saisie a le focus : les chiffres lui reviennent
        }
        let touches = [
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
        for (n, touche) in (1..).zip(touches) {
            if ctx.input(|i| i.key_pressed(touche))
                && let Some(etape) = self.profil.etape(n)
            {
                self.onglet = Onglet::Vue(etape.vue);
            }
        }
    }

    fn en_tete(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("guioxide").font(FontId::new(16.0, FontFamily::Name(polices::SEMI_GRAS.into()))));
            ui.separator();
            match (&self.ouvert, &self.ulf) {
                (_, Some(ulf)) => {
                    ui.label(RichText::new(&self.profil.nom).color(theme::TEXTE_SECONDAIRE))
                        .on_hover_text(&self.profil.description);
                    ui.label(RichText::new("/").color(theme::TEXTE_SECONDAIRE));
                    ui.strong(&ulf.nom).on_hover_text(ulf.dossier.display().to_string());
                    let plans = ulf.plans().join(" ");
                    if !plans.is_empty() {
                        ui.label(RichText::new(format!("Plans : {plans}")).color(theme::TEXTE_SECONDAIRE));
                    }
                }
                (Some(ouvert), None) => {
                    ui.label(&ouvert.jeu.nom);
                    if let Some(ligne) = self.selection.and_then(|i| ouvert.lignes.get(i)) {
                        ui.label(RichText::new("/").color(theme::TEXTE_SECONDAIRE));
                        ui.strong(ouvert.libelle(ligne));
                        if let Some(age) = ouvert.age_ecrit(ligne) {
                            ui.label(RichText::new(age).color(theme::TERMINE));
                        }
                        let session = &ouvert.jeu.sujets[ligne.sujet].sessions[ligne.session];
                        let contrastes = session.contrastes().into_iter().collect::<Vec<_>>().join(" ");
                        ui.label(RichText::new(format!("Contrastes : {contrastes}")).color(theme::TEXTE_SECONDAIRE));
                    }
                }
                (None, None) => {
                    ui.label(RichText::new("aucun jeu ouvert").color(theme::TEXTE_SECONDAIRE));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let raccourci = ui
                    .ctx()
                    .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::O));
                if ui.button("Ouvrir un jeu BIDS").on_hover_text(raccourci).clicked() {
                    self.choisir_dossier(ui.ctx());
                }
                if ui
                    .button("Nouvelle séance…")
                    .on_hover_text("À partir de piles NIfTI : création d'un jeu BIDS, vérification des piles")
                    .clicked()
                {
                    self.import.ouvrir();
                }
                let pastille = match self.sortie {
                    Sortie::Etude => "Sortie : étude",
                    Sortie::Libre(_) => "Sortie : test",
                };
                if ui
                    .button(pastille)
                    .on_hover_text("Choisir le répertoire de sortie")
                    .clicked()
                {
                    self.onglet = Onglet::Ouverture;
                }
            });
        });
    }

    /// Barre d'étapes : sessions, puis les étapes du profil avec leurs calculs (état, avancement, menu pour les
    /// lancer) ; à droite, réglages et « Lancer la suite » (ou « Arrêter »).
    fn barre_etapes(&mut self, ui: &mut Ui) {
        let etats: Vec<EtatEtape> = self
            .profil
            .etapes
            .iter()
            .map(|e| self.etat_vue(e.vue).unwrap_or(EtatEtape::NonFaite))
            .collect();
        let choisie = self
            .ouvert
            .as_ref()
            .zip(self.selection)
            .and_then(|(o, i)| Some((o, o.lignes.get(i)?)));
        let prepare = choisie.map(|(ouvert, ligne)| {
            let sortie = match &self.sortie {
                Sortie::Etude => None,
                Sortie::Libre(p) => Some(p.as_path()),
            };
            let seance = calc::seance(&ouvert.jeu, ligne.sujet, ligne.session, sortie);
            let sujet = &ouvert.jeu.sujets[ligne.sujet];
            let session = &sujet.sessions[ligne.session];
            let chemins = CheminsSession::new(&self.sortie.derivees(&ouvert.jeu), sujet, session);
            (seance, session, chemins)
        });
        let contexte = prepare.as_ref().map(|(seance, session, chemins)| Contexte {
            seance,
            session,
            chemins,
        });
        // Commandes à droite d'abord (elles gardent leur place), étapes dans le reste, qui défile si la fenêtre est
        // étroite.
        let hauteur = ui.spacing().interact_size.y + 8.0;
        let taille = egui::vec2(ui.available_width(), hauteur);
        ui.allocate_ui_with_layout(taille, Layout::right_to_left(Align::Center), |ui| {
            if let Some(cx) = &contexte {
                self.calculs.commandes(ui, cx);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                egui::ScrollArea::horizontal()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            etapes(
                                &mut self.onglet,
                                &mut self.calculs,
                                ui,
                                &self.profil,
                                &etats,
                                contexte.as_ref(),
                            )
                        });
                    });
            });
        });
    }

    fn barre_pied(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let outil = match self.onglet {
                Onglet::Ouverture => concat!("guioxide ", env!("CARGO_PKG_VERSION")),
                Onglet::Vue(vue) => self
                    .profil
                    .numero(vue)
                    .and_then(|n| self.profil.etape(n))
                    .map_or("", |e| e.outil.as_str()),
            };
            ui.label(RichText::new(outil).monospace().color(theme::TEXTE_SECONDAIRE));
            ui.separator();
            let derivees = match (&self.ouvert, &self.ulf) {
                (_, Some(ulf)) => ulf.dossier.display().to_string(),
                (Some(o), None) => self.sortie.derivees(&o.jeu).display().to_string(),
                (None, None) => "aucune dérivée affichée".to_owned(),
            };
            ui.label(RichText::new(derivees).monospace().color(theme::TEXTE_SECONDAIRE));
            if let Some(chargement) = &self.chargement {
                ui.separator();
                ui.spinner();
                ui.label(RichText::new(&chargement.description).color(theme::TEXTE_SECONDAIRE));
            }
            self.calculs.pied(ui);
            if let Some(m) = &self.message {
                ui.separator();
                ui.label(RichText::new(m).color(theme::TEXTE_SECONDAIRE));
            }
        });
    }

    /// Capture en cours : la demande quand c'est le moment, puis en rend compte (et ferme pour `--capture`).
    fn suivre_capture(&mut self, ctx: &egui::Context) {
        if self.capture.as_mut().is_some_and(|c| c.echelle_prete(ctx))
            && let Some(chemin) = self.jeu_differe.take()
        {
            self.ouvrir(ctx, chemin, Sortie::Etude);
        }
        let occupe = self.visualisation.occupe() || self.chargement.is_some();
        let Some(capture) = &mut self.capture else { return };
        capture.suivre(ctx, occupe);
        let Some(resultat) = capture.resultat() else { return };
        let quitter = capture.quitter;
        self.capture = None;
        match resultat {
            Ok(chemin) => {
                self.message = Some(format!("capture : {}", chemin.display()));
                eprintln!("capture enregistrée : {}", chemin.display());
            }
            Err(e) => {
                self.message = Some(format!("⚠ capture : {e}"));
                eprintln!("capture impossible : {e}");
            }
        }
        if quitter {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ecran_ouverture(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if let Some(erreur) = &self.erreur {
            egui::Panel::top("erreur_ouverture").show(ui, |ui| {
                ui.label(RichText::new(format!("⚠ {erreur}")).color(theme::ERREUR));
            });
        }
        match &self.ouvert {
            Some(ouvert) => self
                .ecran_ouverture
                .jeu(ui, ouvert, &self.sortie, &mut self.selection, actions),
            None => {
                let survole = ouverture::depot_survole(ui.ctx());
                egui::CentralPanel::default()
                    .show(ui, |ui| self.ecran_ouverture.vide(ui, &self.recents, survole, actions));
            }
        }
    }

    /// Onglets des étapes : écran de l'étape pour le dossier ULF ou la session choisie, ou gabarit vide.
    fn ecran_etape(&mut self, ui: &mut Ui, vue: Vue) {
        if let Some(ulf) = &self.ulf {
            self.visualisation.suivre(&ulf.dossier, 0);
            self.visualisation.ulf(ui, ulf, vue, &mut self.curseur);
            return;
        }
        let Some(etape) = vue.etape_bids() else {
            self.gabarit_vide(ui, vue);
            return;
        };
        let session = self
            .ouvert
            .as_ref()
            .zip(self.selection)
            .and_then(|(o, i)| Some((o, o.lignes.get(i)?, i)));
        if let Some((ouvert, ligne, i)) = session {
            let derivees = self.sortie.derivees(&ouvert.jeu);
            let sujet = &ouvert.jeu.sujets[ligne.sujet];
            let session = &sujet.sessions[ligne.session];
            let chemins = CheminsSession::new(&derivees, sujet, session);
            self.visualisation.suivre(&derivees, i);
            match etape {
                Etape::Examen => self.visualisation.examen(ui, session, &chemins, &mut self.curseur),
                Etape::Reconstruction => self
                    .visualisation
                    .reconstruction(ui, session, &chemins, &mut self.curseur),
                Etape::Surfaces => self
                    .visualisation
                    .surfaces(ui, &chemins, self.rendu.as_ref(), &mut self.curseur),
                Etape::Simulation => self.visualisation.simulation(
                    ui,
                    &ouvert.jeu,
                    (ligne.sujet, ligne.session),
                    &derivees,
                    &chemins,
                    self.rendu.as_ref(),
                    &mut self.curseur,
                ),
            }
            return;
        }
        self.gabarit_vide(ui, vue);
    }

    /// Gabarit des onglets d'étape : données de l'étape à gauche, visualiseur au centre, qualité à droite.
    fn gabarit_vide(&self, ui: &mut Ui, vue: Vue) {
        let numero = self.profil.numero(vue).unwrap_or(0);
        let (libelle, outil) = match self.profil.etape(numero) {
            Some(e) => (format!("{numero} {}", e.nom), e.outil.as_str()),
            None => (format!("{vue:?}"), ""),
        };
        egui::Panel::left(("donnees", numero))
            .max_size(480.0)
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| {
                ui.strong("Données de l'étape");
                ui.label(RichText::new(format!("fichiers {outil}")).color(theme::TEXTE_SECONDAIRE));
            });
        egui::Panel::right(("qualite", numero))
            .max_size(480.0)
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.strong("Qualité et paramètres");
                if let Some(EtatEtape::Erreur(message)) = self.etat_vue(vue) {
                    ui.label(RichText::new(message).color(theme::ERREUR));
                }
            });
        egui::CentralPanel::default().show(ui, |ui| {
            ui.centered_and_justified(|ui| {
                let texte = match self.selection {
                    Some(_) => format!("Visualiseur · {libelle}"),
                    None => "Choisir une session sur l'écran d'ouverture".to_owned(),
                };
                ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
            });
        });
    }
}

impl eframe::App for Application {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.suivre_chargement();
        self.suivre_dialogue(&ctx);
        self.raccourcis(&ctx);
        egui::Panel::top("en_tete").show(ui, |ui| {
            ui.add_space(4.0);
            self.en_tete(ui);
            ui.add_space(2.0);
        });
        egui::Panel::top("etapes").show(ui, |ui| {
            ui.add_space(3.0);
            self.barre_etapes(ui);
            ui.add_space(3.0);
        });
        egui::Panel::bottom("pied").show(ui, |ui| self.barre_pied(ui));
        if self.calculs.journal {
            egui::Panel::bottom("journal")
                .resizable(true)
                .default_size(220.0)
                .show(ui, |ui| self.calculs.tiroir(ui));
        }
        let mut actions = Vec::new();
        match self.onglet {
            Onglet::Ouverture => self.ecran_ouverture(ui, &mut actions),
            Onglet::Vue(vue) => self.ecran_etape(ui, vue),
        }
        // Une validation enregistrée met à jour la ligne du tableau des sessions.
        if let Some(qc) = self.visualisation.validation_modifiee()
            && let Some(ligne) = self
                .ouvert
                .as_mut()
                .zip(self.selection)
                .and_then(|(o, i)| o.lignes.get_mut(i))
        {
            ligne.qc = qc;
        }
        for action in actions {
            self.executer(&ctx, action);
        }
        if let Some(Demande::Ouvrir(racine)) = self.import.afficher(&ctx) {
            self.onglet_initial = Some(1);
            self.ouvrir(&ctx, racine, Sortie::Etude);
        }
        self.calculs.actualiser(&ctx);
        // Une étape de calcul terminée : états du tableau et vues relus.
        if self.chargement.is_none() && self.calculs.a_relire() {
            if let Some(ouvert) = &self.ouvert {
                self.chargement = Some(Chargement::recalculer(&ctx, ouvert, self.sortie.clone()));
            }
            self.visualisation.relire();
        }
        self.suivre_capture(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, CLE_REGLAGES, &self.calculs.reglages);
        eframe::set_value(storage, CLE_DUREES, &self.calculs.durees);
        eframe::set_value(storage, CLE_RECENTS, &self.recents);
        eframe::set_value(storage, CLE_OPERATEUR, self.visualisation.operateur());
    }
}

/// « Sessions », puis chaque étape du profil (état, numéro et nom, pastilles de ses calculs).
fn etapes(
    onglet: &mut Onglet,
    calculs: &mut Calculs,
    ui: &mut Ui,
    profil: &Profil,
    etats: &[EtatEtape],
    contexte: Option<&Contexte>,
) {
    ui.selectable_value(onglet, Onglet::Ouverture, "Sessions")
        .on_hover_text("jeu ouvert, choix de la session et de la sortie");
    for ((n, etape), etat) in (1..).zip(&profil.etapes).zip(etats) {
        ui.label(RichText::new("›").color(theme::TEXTE_SECONDAIRE));
        let actif = *onglet == Onglet::Vue(etape.vue);
        egui::Frame::new()
            .fill(if actif {
                theme::ACCENT_DOUX
            } else {
                egui::Color32::TRANSPARENT
            })
            .stroke(egui::Stroke::new(
                1.0,
                if actif { theme::ACCENT } else { theme::BORDURE },
            ))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    pastille_etat(ui, etat);
                    let titre = RichText::new(format!("{n} {}", etape.nom)).strong();
                    let titre = if actif { titre.color(theme::ACCENT) } else { titre };
                    if ui
                        .add(egui::Label::new(titre).sense(egui::Sense::click()))
                        .on_hover_text(format!("voir les résultats · touche {n}"))
                        .clicked()
                    {
                        *onglet = Onglet::Vue(etape.vue);
                    }
                    if let (Some(cx), Some(etape)) = (contexte, etape.vue.etape_bids()) {
                        for c in calc::calculs_de(etape) {
                            calculs.pastille(ui, *c, cx);
                        }
                    }
                });
            });
    }
}
