//! État global et gabarit commun des écrans : en-tête, onglets, panneaux, barre de pied (`docs/interface.md`).

use std::path::PathBuf;

use egui::{Align, FontFamily, FontId, Key, KeyboardShortcut, Layout, Modifiers, RichText, Ui};
use guioxide_bids::{Ajouts, Essai, Etape, EtatEtape, Role, Statut, dossier_essais, maintenant_iso};
use guioxide_geom::PointMonde;
use guioxide_profil::{Espace, Profil, SortieUlf, Vue};
use guioxide_view::{pastille_etat, polices, theme};

use crate::benchmark::{self, EcranBenchmark};
use crate::calculs::{self as calc, Calculs, Contexte};
use crate::capture::Capture;
use crate::dialogue::Dialogue;
use crate::essais::{self, FenetreEssais};
use crate::etapes::Visualisation;
use crate::import::{self, Demande, Import};
use crate::ouverture::{self, Action, Chargement, EcranOuverture, JeuOuvert, Recent, Sortie};

/// Clé des jeux récents dans le stockage d'eframe.
const CLE_RECENTS: &str = "recents";
/// Clé du nom de l'opérateur (validation).
const CLE_OPERATEUR: &str = "operateur";
/// Clé du dernier jeu libre (liste des fichiers ajoutés, au format de `desc-ajouts.json`).
const CLE_LIBRE: &str = "jeu_libre";
/// Clés des réglages des calculs et des durées mesurées des étapes.
const CLE_REGLAGES: &str = "calculs_reglages";
const CLE_DUREES: &str = "calculs_durees";

/// Ce qu'on fera du chemin choisi dans la fenêtre ouverte.
enum Choix {
    Jeu,
    Capture,
    Benchmark,
}

/// Un onglet : l'écran d'ouverture ou une étape de la barre du profil, désignée par la vue qui la montre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Onglet {
    Ouverture,
    Vue(Vue),
    /// Espace Comparer, sur la séance choisie.
    Comparer,
    /// Espace Cohorte : revue d'une étape, séance après séance.
    Cohorte,
    /// Benchmark de gyroxide (espace Simuler) : indépendant de la séance choisie.
    Benchmark,
    /// Tableau de vues 3D liées sur les séances du sujet choisi (espace Examiner).
    Tableau,
    /// Esquisses (anneaux de croissance, constellation, atlas éclaté) du sujet choisi (espace Examiner).
    Esquisses,
    /// Fiche de la séance choisie : volumes sur les courbes de croissance, qualité (espace Examiner).
    Fiche,
}

/// Valeur de `--onglet tableau` (les étapes sont numérotées à partir de 1).
pub const ONGLET_TABLEAU: u8 = 0;
/// Valeur de `--onglet esquisses`.
pub const ONGLET_ESQUISSES: u8 = 255;
/// Valeur de `--onglet fiche`.
pub const ONGLET_FICHE: u8 = 254;

/// Écrans qui montrent toutes les séances du sujet choisi.
#[derive(Clone, Copy)]
enum EcranSujet {
    Tableau,
    Esquisses,
    Fiche,
}

pub struct Application {
    /// Dernier onglet d'Examiner, pour y revenir depuis un autre espace.
    retour_examiner: Onglet,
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
    cohorte: crate::cohorte::Cohorte,
    /// Contexte wgpu d'eframe, pour la vue 3D.
    rendu: Option<egui_wgpu::RenderState>,
    /// Options de la ligne de commande appliquées à l'ouverture du jeu (`--onglet` : numéro d'étape, `--session`).
    onglet_initial: Option<u8>,
    session_initiale: Option<String>,
    capture: Option<Capture>,
    /// `--capture` : jeu (un chemin) ou jeu libre (plusieurs) ouvert seulement quand la fenêtre a sa taille de capture
    /// (le cadrage des vues se fixe à la première image affichée).
    jeu_differe: Option<Vec<PathBuf>>,
    /// `--ajouter` : fichiers à ajouter à la séance choisie, une fois le jeu ouvert.
    ajouts_differes: Vec<PathBuf>,
    /// Fenêtre de choix de fichiers ou de dossiers à ajouter.
    dialogue_ajout: Option<Dialogue<Vec<PathBuf>>>,
    /// Fenêtre « Fichiers ajoutés » ouverte.
    fenetre_ajouts: bool,
    /// Fenêtre « Raccourcis » (touche `?`).
    fenetre_raccourcis: bool,
    /// Essai affiché (son dossier) ; `None` ou un essai d'une autre séance : l'étude.
    essai_affiche: Option<PathBuf>,
    fenetre_essais: FenetreEssais,
    /// Dernier jeu libre, gardé dans les préférences pour le rouvrir.
    dernier_libre: Option<Ajouts>,
    /// Message de la barre de pied (capture enregistrée…).
    message: Option<String>,
    /// Fenêtre de choix de fichier ouverte (une seule à la fois).
    dialogue: Option<(Dialogue, Choix)>,
    /// Nouvelle séance à partir de piles NIfTI, et chaîne de calcul lancée.
    import: Import,
    /// Fenêtre d'une séance Spinloop importée : lance `medx ulf`, ouvre sa sortie.
    seance_spinloop: crate::spinloop::Seance,
    /// Calculs de la session choisie (barre d'étapes), chaîne lancée, journal.
    calculs: Calculs,
    /// Benchmark de gyroxide ouvert (onglet Benchmark de Simuler).
    benchmark: EcranBenchmark,
}

/// Options de la ligne de commande.
#[derive(Default)]
pub struct Options {
    /// Chemins en argument : un jeu BIDS ou un dossier de `medx ulf` ; plusieurs chemins, ou un chemin qu'on ne
    /// peut ouvrir comme jeu, font un jeu libre.
    pub chemins: Vec<PathBuf>,
    /// `--ajouter` : fichiers ajoutés à la séance ouverte (`--session`, sinon la première).
    pub ajouts: Vec<PathBuf>,
    /// Numéro de l'étape à ouvrir (1 à 9, selon le profil).
    pub onglet: Option<u8>,
    /// Profil des jeux BIDS (`--profil`) ; un dossier de `medx ulf` prend toujours le profil ULF.
    pub profil: Option<Profil>,
    /// Texte contenu dans le libellé de la session à ouvrir (`sub-01 / ses-02`).
    pub session: Option<String>,
    /// Capturer la fenêtre dans ce fichier une fois les données affichées, puis quitter.
    pub capture: Option<PathBuf>,
    /// Ouvrir le journal des calculs.
    pub calculs: bool,
    /// `--essai` : essai affiché (dossier d'un essai de la séance ouverte).
    pub essai: Option<PathBuf>,
}

impl Application {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        let Options {
            chemins,
            ajouts,
            onglet,
            session,
            capture,
            calculs,
            profil,
            essai,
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
            retour_examiner: Onglet::Ouverture,
            ecran_ouverture: EcranOuverture::default(),
            recents,
            curseur: PointMonde::default(),
            visualisation: Visualisation::new(&cc.egui_ctx),
            cohorte: crate::cohorte::Cohorte::default(),
            rendu: cc.wgpu_render_state.clone(),
            onglet_initial: onglet,
            session_initiale: session,
            capture: capture.map(|c| Capture::new(c, true, true).a_l_echelle_un(crate::capture::TAILLE_FENETRE)),
            jeu_differe: None,
            ajouts_differes: ajouts,
            dialogue_ajout: None,
            fenetre_ajouts: false,
            fenetre_raccourcis: false,
            essai_affiche: essai.map(|e| e.canonicalize().unwrap_or(e)),
            fenetre_essais: FenetreEssais::default(),
            dernier_libre: None,
            message: None,
            dialogue: None,
            import: Import::default(),
            seance_spinloop: crate::spinloop::Seance::default(),
            calculs: Calculs::default(),
            benchmark: EcranBenchmark::default(),
        };
        if let Some(s) = cc.storage {
            let libre: Option<String> = eframe::get_value(s, CLE_LIBRE);
            app.dernier_libre = libre
                .and_then(|t| serde_json::from_str(&t).ok())
                .and_then(|v| Ajouts::depuis_json(&v).ok())
                .filter(|a| !a.is_empty());
            app.calculs.reglages = eframe::get_value(s, CLE_REGLAGES).unwrap_or_default();
            app.calculs.durees = eframe::get_value(s, CLE_DUREES).unwrap_or_default();
        }
        app.calculs.journal = calculs;
        // Opérateur : celui de la dernière validation, sinon le compte de la session.
        let operateur: Option<String> = cc.storage.and_then(|s| eframe::get_value(s, CLE_OPERATEUR));
        *app.visualisation.operateur() = operateur.or_else(|| std::env::var("USER").ok()).unwrap_or_default();
        if !chemins.is_empty() {
            if app.ajouts_differes.is_empty() && seulement_des_piles(&chemins) {
                // Des piles seules : nouvelle séance, comme avant le jeu libre.
                app.import.ajouter(chemins);
            } else if app.capture.is_some() {
                app.jeu_differe = Some(chemins);
            } else {
                app.ouvrir_chemins(&cc.egui_ctx, chemins);
            }
        }
        app
    }

    /// Un chemin qu'on peut ouvrir comme jeu (BIDS, dossier de `medx ulf`) est ouvert ; sinon, ou s'il y en a
    /// plusieurs, ils font un nouveau jeu libre.
    fn ouvrir_chemins(&mut self, ctx: &egui::Context, chemins: Vec<PathBuf>) {
        match &chemins[..] {
            [un] if guioxide_data::est_benchmark(un) => self.ouvrir_benchmark(un),
            [un] if ouvrable(un) => self.ouvrir(ctx, un.clone(), Sortie::Etude),
            _ => {
                let sans_description = match &chemins[..] {
                    [un] => jeu_sans_description(un),
                    _ => None,
                };
                self.jeu_libre(Ajouts::default(), &chemins);
                // Après l'ouverture, qui efface l'erreur précédente.
                self.erreur = sans_description;
            }
        }
    }

    /// Ouvre un jeu libre fait de `ajouts` complétés de `chemins`.
    fn jeu_libre(&mut self, mut ajouts: Ajouts, chemins: &[PathBuf]) {
        ajouts.ajouter(chemins, &[]);
        let profil = self.profil_demande.clone().unwrap_or_else(Profil::foetal);
        let ouvert = JeuOuvert::libre(ajouts, profil);
        self.erreur = None;
        self.ulf = None;
        self.profil = ouvert.profil.clone();
        self.selection = Some(0);
        self.sortie = Sortie::Etude;
        // Onglet demandé, sinon la première étape qui a quelque chose à montrer.
        let numero = self.onglet_initial.take().or_else(|| {
            let ligne = &ouvert.lignes[0];
            ouvert
                .profil
                .etapes
                .iter()
                .position(|e| {
                    e.vue
                        .etape_bids()
                        .is_some_and(|et| *ouvert.etat(ligne, et) != EtatEtape::NonFaite)
                })
                .map(|i| i as u8 + 1)
        });
        self.onglet = match numero {
            Some(ONGLET_TABLEAU) => Onglet::Tableau,
            Some(ONGLET_ESQUISSES) => Onglet::Esquisses,
            Some(ONGLET_FICHE) => Onglet::Fiche,
            n => n
                .and_then(|n| ouvert.profil.etape(n))
                .map_or(Onglet::Ouverture, |e| Onglet::Vue(e.vue)),
        };
        self.dernier_libre = Some(ouvert.lignes[0].ajouts.clone());
        self.ouvert = Some(ouvert);
        self.visualisation.relire();
    }

    /// Ajoute des fichiers à la séance choisie d'un jeu BIDS (liste enregistrée dans `derivatives/guioxide`), au jeu
    /// libre ouvert, ou à un nouveau jeu libre.
    fn ajouter_fichiers(&mut self, chemins: Vec<PathBuf>) {
        if chemins.is_empty() {
            return;
        }
        let sortie = self.sortie.clone();
        let cible = self
            .ouvert
            .as_mut()
            .filter(|_| self.ulf.is_none())
            .zip(self.selection)
            .filter(|(o, i)| *i < o.lignes.len() || o.libre);
        match cible {
            Some((ouvert, i)) => {
                let i = if ouvert.libre { 0 } else { i };
                let piles = ouvert.jeu.sujets[ouvert.lignes[i].sujet].sessions[ouvert.lignes[i].session]
                    .piles
                    .clone();
                let n = ouvert.lignes[i].ajouts.ajouter(&chemins, &piles);
                self.message = Some(if n > 0 {
                    format!("{n} fichier(s) ajouté(s)")
                } else {
                    "déjà dans la liste des fichiers ajoutés".to_owned()
                });
                self.fenetre_ajouts = true;
                self.ajouts_modifies(i, &sortie);
            }
            None => {
                self.onglet_initial = None;
                self.jeu_libre(Ajouts::default(), &chemins);
                self.fenetre_ajouts = true;
            }
        }
    }

    /// Les ajouts de la ligne `i` ont changé : enregistrés (séance BIDS) ou mémorisés (jeu libre), états et vues relus.
    fn ajouts_modifies(&mut self, i: usize, sortie: &Sortie) {
        let Some(ouvert) = self.ouvert.as_mut() else { return };
        ouvert.relire_ligne(i, sortie);
        let ligne = &ouvert.lignes[i];
        if ouvert.libre {
            self.dernier_libre = Some(ligne.ajouts.clone());
        } else {
            let chemins = ouvert.chemins(ligne, sortie);
            if let Err(e) = ligne
                .ajouts
                .ecrire(&chemins.fichier_ajouts(), &chemins.racine_guioxide())
            {
                self.message = Some(format!("⚠ liste des ajouts : {e}"));
            }
        }
        self.visualisation.rafraichir();
    }

    /// Ouvre un dossier : sortie de `medx ulf` (profil ULF, lue tout de suite : fichiers légers), séance Spinloop
    /// importée (fenêtre qui lance `medx ulf`), sinon jeu BIDS
    /// (indexé en arrière-plan, avec le profil demandé ou le fœtal).
    fn ouvrir(&mut self, ctx: &egui::Context, chemin: PathBuf, sortie: Sortie) {
        self.erreur = None;
        if guioxide_profil::est_sortie_ulf(&chemin) {
            self.ouvrir_ulf(&chemin);
            return;
        }
        if guioxide_profil::est_seance_spinloop(&chemin) {
            self.seance_spinloop.ouvrir(&chemin);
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

    /// Ouvre un dossier de benchmark de gyroxide dans l'onglet Benchmark.
    fn ouvrir_benchmark(&mut self, dossier: &std::path::Path) {
        self.benchmark.ouvrir(dossier);
        self.onglet = Onglet::Benchmark;
    }

    fn action_benchmark(&mut self, ctx: &egui::Context, action: benchmark::Action) {
        match action {
            benchmark::Action::Choisir => {
                if self.dialogue.is_none() {
                    self.dialogue = Some((
                        Dialogue::dossier(ctx, "Ouvrir un dossier de benchmark de gyroxide"),
                        Choix::Benchmark,
                    ));
                }
            }
            benchmark::Action::OuvrirSession { bids, session } => {
                // Atlas : on montre d'abord ses surfaces (étape du profil qui les affiche), sinon l'écran d'ouverture.
                let surfaces = self.profil.numero(Vue::Surfaces);
                let deja = self.ouvert.as_ref().filter(|o| !o.libre).and_then(|o| {
                    let meme = guioxide_bids::trouver_racine(&bids).is_ok_and(|r| r == o.jeu.racine);
                    meme.then(|| o.lignes.iter().position(|l| o.libelle(l).contains(&session)))
                        .flatten()
                });
                match deja {
                    Some(i) => {
                        self.selection = Some(i);
                        self.onglet = surfaces
                            .and_then(|n| self.profil.etape(n))
                            .map_or(Onglet::Ouverture, |e| Onglet::Vue(e.vue));
                    }
                    None => {
                        self.session_initiale = Some(session);
                        self.onglet_initial = surfaces;
                        self.ouvrir(ctx, bids, Sortie::Etude);
                    }
                }
            }
        }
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
            Choix::Benchmark => self.ouvrir_benchmark(&chemin),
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
                    self.cohorte.oublier();
                    self.selection = match self.session_initiale.take() {
                        Some(texte) => {
                            // Libellé (`sub-01 / ses-02`) ou préfixe BIDS (`sub-01_ses-02`), celui des fichiers.
                            let trouvee = ouvert.lignes.iter().position(|l| {
                                ouvert.libelle(l).contains(&texte)
                                    || ouvert.chemins(l, &self.sortie).prefixe().contains(&texte)
                            });
                            if trouvee.is_none() {
                                let message = format!("⚠ aucune séance ne correspond à « {texte} »");
                                eprintln!("{message}");
                                self.message = Some(message);
                            }
                            trouvee
                        }
                        None if self.onglet_initial.is_some() => (!ouvert.lignes.is_empty()).then_some(0),
                        None => (ouvert.lignes.len() == 1).then_some(0),
                    };
                    self.onglet = match self.onglet_initial.take() {
                        Some(ONGLET_TABLEAU) => Onglet::Tableau,
                        Some(ONGLET_ESQUISSES) => Onglet::Esquisses,
                        Some(ONGLET_FICHE) => Onglet::Fiche,
                        n => n
                            .and_then(|n| ouvert.profil.etape(n))
                            .map_or(Onglet::Ouverture, |e| Onglet::Vue(e.vue)),
                    };
                }
                self.ulf = None;
                self.profil = ouvert.profil.clone();
                if !self.ajouts_differes.is_empty() {
                    self.selection = self.selection.or((!ouvert.lignes.is_empty()).then_some(0));
                }
                let chemin = ouverture::chemin_recent(&ouvert.jeu).to_path_buf();
                ouverture::memoriser(
                    &mut self.recents,
                    Recent {
                        chemin,
                        sortie: self.sortie.clone(),
                    },
                );
                self.ouvert = Some(ouvert);
                if !self.ajouts_differes.is_empty() {
                    let ajouts = std::mem::take(&mut self.ajouts_differes);
                    self.ajouter_fichiers(ajouts);
                }
            }
            Err(message) => self.erreur = Some(message),
        }
    }

    fn choisir_ajouts(&mut self, ctx: &egui::Context, dossiers: bool) {
        if self.dialogue_ajout.is_none() {
            self.dialogue_ajout = Some(if dossiers {
                Dialogue::dossiers(ctx, "Ajouter des dossiers (sortie d'un outil…)")
            } else {
                Dialogue::tous_fichiers(ctx, "Ajouter des fichiers")
            });
        }
    }

    fn executer(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Ouvrir(chemin, sortie) => self.ouvrir(ctx, chemin, sortie),
            Action::ChoisirDossier => self.choisir_dossier(ctx),
            Action::ChoisirPiles => self.import.choisir_piles(ctx),
            Action::AjouterFichiers => self.choisir_ajouts(ctx, false),
            Action::AjouterDossiers => self.choisir_ajouts(ctx, true),
            Action::VoirAjouts => self.fenetre_ajouts = true,
            Action::RouvrirLibre => {
                if let Some(ajouts) = self.dernier_libre.clone() {
                    self.jeu_libre(ajouts, &[]);
                    self.fenetre_ajouts = true;
                }
            }
            Action::ChangerSortie(sortie) => {
                if let Some(ouvert) = self.ouvert.as_ref().filter(|o| !o.libre) {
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

    /// Ligne du tableau de la session choisie.
    fn ligne_choisie(&self) -> Option<&ouverture::Ligne> {
        self.ouvert.as_ref()?.lignes.get(self.selection?)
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

    /// `1`…`9` changent d'onglet (étapes du profil) ; `?` montre les raccourcis ; `Ctrl/Cmd + O` ouvre un jeu. Dépôt dans la fenêtre : des piles
    /// seules sans jeu ouvert vont dans une nouvelle séance ; un jeu BIDS ou un dossier de `medx ulf` est ouvert ;
    /// le reste est ajouté à la séance choisie, ou fait un jeu libre.
    fn raccourcis(&mut self, ctx: &egui::Context) {
        let depose = ouverture::depot(ctx);
        let rien_d_ouvert = self.ouvert.is_none() && self.ulf.is_none();
        if depose.is_empty() {
        } else if rien_d_ouvert && seulement_des_piles(&depose) {
            self.import.ajouter(depose);
        } else if let [un] = &depose[..]
            && a_ouvrir_au_depot(un, self.selection.is_some() && !rien_d_ouvert)
        {
            self.ouvrir(ctx, un.clone(), Sortie::Etude);
        } else {
            self.ajouter_fichiers(depose);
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
        // Cmd/Ctrl + 1…4 : espaces de travail, dans l'ordre de l'en-tête (avant les chiffres seuls, qui changent d'étape).
        let chiffres = [Key::Num1, Key::Num2, Key::Num3, Key::Num4];
        for (espace, touche) in self.profil.espaces().into_iter().zip(chiffres) {
            if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, touche))) {
                self.aller_espace(espace);
            }
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return; // un champ de saisie a le focus : les chiffres lui reviennent
        }
        if ctx.input(|i| i.key_pressed(Key::Questionmark)) {
            self.fenetre_raccourcis = !self.fenetre_raccourcis;
        }
        if self.onglet == Onglet::Cohorte {
            return; // les chiffres y cochent les motifs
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

    /// Espace de travail de l'onglet affiché.
    fn espace(&self) -> Espace {
        match self.onglet {
            Onglet::Ouverture => Espace::Examiner,
            Onglet::Vue(vue) => vue.espace(),
            Onglet::Comparer => Espace::Comparer,
            Onglet::Cohorte => Espace::Cohorte,
            Onglet::Benchmark => Espace::Simuler,
            Onglet::Tableau | Onglet::Esquisses | Onglet::Fiche => Espace::Examiner,
        }
    }

    /// Passe à un espace : la séance et le curseur restent ; Examiner revient à son dernier onglet.
    fn aller_espace(&mut self, espace: Espace) {
        if espace == self.espace() {
            return;
        }
        match espace {
            Espace::Examiner => self.onglet = self.retour_examiner,
            Espace::Simuler => {
                if let Some((_, e)) = self.profil.etapes_de(Espace::Simuler).next() {
                    self.onglet = Onglet::Vue(e.vue);
                }
            }
            Espace::Comparer => self.onglet = Onglet::Comparer,
            Espace::Cohorte => {
                // Première visite : l'étape d'Examiner qu'on regardait.
                if self.cohorte.vue.is_none()
                    && let Onglet::Vue(v) = self.retour_examiner
                    && v.etape_bids().is_some()
                {
                    self.cohorte.vue = Some(v);
                }
                self.onglet = Onglet::Cohorte;
            }
        }
    }

    /// Les espaces du profil, en tête de fenêtre.
    fn choix_espace(&mut self, ui: &mut Ui) {
        let courant = self.espace();
        let espaces = self.profil.espaces();
        for (n, espace) in (1..).zip(espaces) {
            let raccourci = ui
                .ctx()
                .format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, chiffre(n)));
            let texte = RichText::new(espace.nom()).strong();
            let texte = if espace == courant {
                texte.color(theme::ACCENT)
            } else {
                texte
            };
            let aide = match espace {
                Espace::Examiner => "une séance, étape par étape",
                Espace::Comparer => "2 à 4 résultats d'une même étape côte à côte, en aveugle si on veut",
                Espace::Cohorte => "revue d'une étape sur les séances de l'étude, l'une après l'autre, au clavier",
                Espace::Simuler => "simulation du plissement",
            };
            let reponse = ui
                .add(egui::Button::selectable(espace == courant, texte))
                .on_hover_text(format!("{aide} · {raccourci}"));
            if reponse.clicked() {
                self.aller_espace(espace);
            }
        }
    }

    fn en_tete(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("guioxide").font(FontId::new(16.0, FontFamily::Name(polices::SEMI_GRAS.into()))));
            ui.separator();
            self.choix_espace(ui);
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
                    // Abrégé : un nom de jeu long passerait sous les boutons de droite.
                    let nom = &ouvert.jeu.nom;
                    let court: String = if nom.chars().count() > 32 {
                        nom.chars().take(30).chain(['…']).collect()
                    } else {
                        nom.clone()
                    };
                    ui.label(court).on_hover_text(nom);
                    if let Some(ligne) = self
                        .selection
                        .and_then(|i| ouvert.lignes.get(i))
                        .filter(|_| !ouvert.libre)
                    {
                        ui.label(RichText::new("/").color(theme::TEXTE_SECONDAIRE));
                        let session = &ouvert.jeu.sujets[ligne.sujet].sessions[ligne.session];
                        let contrastes = session.contrastes().into_iter().collect::<Vec<_>>().join(" ");
                        // Contrastes au survol : la place de l'en-tête va aux espaces et aux commandes.
                        ui.strong(ouvert.libelle(ligne))
                            .on_hover_text(format!("contrastes : {contrastes}"));
                        if let Some(age) = ouvert.age_ecrit(ligne) {
                            ui.label(RichText::new(age).color(theme::TERMINE));
                        }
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
                // Affichés seulement s'il y a des essais : l'en-tête d'une séance sans essai ne change pas.
                if let Some(ligne) = self.ligne_choisie().filter(|l| !l.essais.is_empty())
                    && let Some(a) = essais::selecteur(ui, &ligne.essais, self.essai_affiche.as_deref())
                {
                    self.action_essai(ui.ctx(), a);
                }
                // Affiché seulement s'il y a des fichiers ajoutés : l'en-tête d'une séance sans ajout ne change pas.
                let n_ajouts = self.ligne_choisie().map_or(0, |l| l.ajouts.fichiers.len());
                if n_ajouts > 0
                    && ui
                        .button(format!("Ajouts ({n_ajouts})"))
                        .on_hover_text("fichiers ajoutés à la main : rôles, fichier affiché, étiquettes, retrait")
                        .clicked()
                {
                    self.fenetre_ajouts = !self.fenetre_ajouts;
                }
                let pastille = match self.sortie {
                    Sortie::Etude => "Sortie : étude",
                    Sortie::Libre(_) => "Sortie : à part",
                };
                if ui
                    .button(pastille)
                    .on_hover_text("Choisir le dossier de sortie")
                    .clicked()
                {
                    self.onglet = Onglet::Ouverture;
                }
                if ui
                    .button("?")
                    .on_hover_text("Raccourcis du clavier et gestes des vues · touche ?")
                    .clicked()
                {
                    self.fenetre_raccourcis = !self.fenetre_raccourcis;
                }
            });
        });
    }

    /// Barre d'étapes : sessions, puis les étapes du profil avec leurs calculs (état, avancement, menu pour les
    /// lancer) ; à droite, réglages et « Lancer la suite » (ou « Arrêter »).
    fn barre_etapes(&mut self, ui: &mut Ui) {
        let espace = self.espace();
        let etats: Vec<EtatEtape> = self
            .profil
            .etapes
            .iter()
            .map(|e| self.etat_vue(e.vue).unwrap_or(EtatEtape::NonFaite))
            .collect();
        // Pas de calcul dans un jeu libre : il n'a pas de jeu BIDS où écrire.
        let choisie = self
            .ouvert
            .as_ref()
            .filter(|o| !o.libre)
            .zip(self.selection)
            .and_then(|(o, i)| Some((o, o.lignes.get(i)?)));
        let prepare = choisie.map(|(ouvert, ligne)| {
            let sortie = match &self.sortie {
                Sortie::Etude => None,
                Sortie::Libre(p) => Some(p.as_path()),
            };
            let seance = calc::seance(&ouvert.jeu, ligne.sujet, ligne.session, sortie);
            let session = &ouvert.jeu.sujets[ligne.sujet].sessions[ligne.session];
            let chemins = ouvert.chemins_affiches(ligne, &self.sortie, self.essai_affiche.as_deref());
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
                self.calculs.fenetre_essai(ui.ctx(), cx);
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
                                espace,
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
                Onglet::Ouverture
                | Onglet::Comparer
                | Onglet::Cohorte
                | Onglet::Benchmark
                | Onglet::Tableau
                | Onglet::Esquisses
                | Onglet::Fiche => {
                    concat!("guioxide ", env!("CARGO_PKG_VERSION"))
                }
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
                (Some(o), None) if o.libre => {
                    let n = o.lignes.first().map_or(0, |l| l.ajouts.fichiers.len());
                    format!("jeu libre : {n} fichier(s) ajouté(s), rien n'est écrit")
                }
                (Some(o), None) => {
                    let mut texte = self.sortie.derivees(&o.jeu).display().to_string();
                    let essai = self
                        .selection
                        .and_then(|i| o.lignes.get(i))
                        .and_then(|l| l.essai(self.essai_affiche.as_deref()));
                    if let Some(e) = essai {
                        texte = format!("{texte} · essai « {} » devant l'étude", e.etiquette);
                    }
                    texte
                }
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
            && let Some(chemins) = self.jeu_differe.take()
        {
            self.ouvrir_chemins(ctx, chemins);
        }
        let occupe = self.visualisation.occupe() || self.chargement.is_some();
        let Some(capture) = &mut self.capture else { return };
        capture.image_peinte();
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
                let dernier_libre = self.dernier_libre.as_ref().map(|a| a.fichiers.len());
                egui::CentralPanel::default().show(ui, |ui| {
                    self.ecran_ouverture
                        .vide(ui, &self.recents, dernier_libre, survole, actions)
                });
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
            let session = &ouvert.jeu.sujets[ligne.sujet].sessions[ligne.session];
            let chemins = ouvert.chemins_affiches(ligne, &self.sortie, self.essai_affiche.as_deref());
            self.visualisation.suivre(chemins.derivees(), i);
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

    /// Espace Comparer sur la séance choisie : étude, essais réussis et fichiers ajoutés.
    fn ecran_comparer(&mut self, ui: &mut Ui) {
        let Some((ouvert, ligne, i)) = self
            .ouvert
            .as_ref()
            .zip(self.selection)
            .and_then(|(o, i)| Some((o, o.lignes.get(i)?, i)))
        else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    let texte = if self.ulf.is_some() {
                        "Comparer porte sur les séances d'un jeu BIDS"
                    } else {
                        "Choisir une séance sur l'écran d'ouverture"
                    };
                    ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
                });
            });
            return;
        };
        let chemins = ouvert.chemins(ligne, &self.sortie);
        self.visualisation.suivre(chemins.derivees(), i);
        self.visualisation
            .comparer(ui, &chemins, &ligne.essais, &mut self.curseur);
    }

    /// Espace Cohorte : barre de revue, puis l'écran de l'étape pour la séance courante de la file.
    fn ecran_cohorte(&mut self, ui: &mut Ui) {
        let Some(ouvert) = self.ouvert.as_ref().filter(|_| self.ulf.is_none()) else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    let texte = if self.ulf.is_some() {
                        "Cohorte porte sur les séances d'un jeu BIDS"
                    } else {
                        "Ouvrir un jeu BIDS sur l'écran d'ouverture"
                    };
                    ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
                });
            });
            return;
        };
        let nom = |i: usize| ouvert.lignes.get(i).map(|l| ouvert.libelle(l)).unwrap_or_default();
        let mut action = None;
        egui::Panel::top("cohorte_barre").show(ui, |ui| {
            ui.add_space(3.0);
            action = self.cohorte.barre(
                ui,
                &self.profil,
                &ouvert.lignes,
                &nom,
                self.visualisation.operateur(),
                ouvert.libre,
            );
            ui.add_space(3.0);
        });
        if let Some(crate::cohorte::Action::Enregistrer { ligne, evaluation }) = action {
            let resultat = self.enregistrer_cohorte(ligne, evaluation);
            self.cohorte.enregistre(resultat);
            self.visualisation.rafraichir();
        }
        let Some(courante) = self.cohorte.courante() else {
            egui::CentralPanel::default().show(ui, |_| {});
            return;
        };
        if self.selection != Some(courante) {
            self.selection = Some(courante);
            self.essai_affiche = None;
        }
        if let Some(vue) = self.cohorte.vue {
            self.ecran_etape(ui, vue);
        }
    }

    /// Écrit l'avis de Cohorte dans le `desc-qc.json` de la séance et dans `qc.tsv` ; met à jour le tableau.
    fn enregistrer_cohorte(
        &mut self,
        ligne: usize,
        mut evaluation: guioxide_bids::Evaluation,
    ) -> Result<String, String> {
        let etape = self.cohorte.vue.and_then(Vue::etape_bids).ok_or("aucune étape revue")?;
        let cle = guioxide_bids::cle_qc(etape);
        let graine = self.cohorte.graine();
        let ouvert = self.ouvert.as_mut().ok_or("aucun jeu ouvert")?;
        let l = ouvert.lignes.get(ligne).ok_or("séance introuvable")?;
        let chemins = ouvert.chemins(l, &self.sortie);
        let libelle = ouvert.libelle(l);
        evaluation.outil = crate::etapes::outil_de(&chemins, etape);
        let mut qc = guioxide_bids::Qc::lire(&chemins.qc()).map_err(|e| e.to_string())?;
        qc.etapes.insert(cle.to_owned(), evaluation.clone());
        qc.ecrire(&chemins.qc(), &chemins.racine_guioxide())
            .and_then(|()| {
                guioxide_bids::journaliser(
                    &guioxide_bids::fichier_qc_tsv(&chemins.racine_guioxide()),
                    chemins.seance(),
                    cle,
                    &evaluation,
                    graine,
                )
            })
            .map_err(|e| e.to_string())?;
        ouvert.lignes[ligne].qc = qc;
        let motifs = if evaluation.motifs.is_empty() {
            String::new()
        } else {
            format!(" ({})", evaluation.motifs.join(", "))
        };
        Ok(format!("{libelle} : {}{motifs}", evaluation.avis.libelle()))
    }

    /// Écran sur les séances du sujet choisi, triées par âge (sans âge : à la fin, dans l'ordre du jeu).
    fn ecran_sujet(&mut self, ui: &mut Ui, ecran: EcranSujet) {
        let Some((ouvert, ligne, i)) = self
            .ouvert
            .as_ref()
            .zip(self.selection)
            .and_then(|(o, i)| Some((o, o.lignes.get(i)?, i)))
        else {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Choisir une séance sur l'écran d'ouverture : cet onglet montre son sujet")
                            .color(theme::TEXTE_SECONDAIRE),
                    );
                });
            });
            return;
        };
        let sujet = &ouvert.jeu.sujets[ligne.sujet];
        let mut seances: Vec<(Option<f64>, crate::tableau::SeanceTableau)> = ouvert
            .lignes
            .iter()
            .filter(|l| l.sujet == ligne.sujet)
            .map(|l| {
                let session = &sujet.sessions[l.session];
                let seance = crate::tableau::SeanceTableau {
                    libelle: session.id.clone().unwrap_or_else(|| sujet.id.clone()),
                    age: session.age.map(|a| self.profil.format_age(a)),
                    age_valeur: session.age,
                    chemins: ouvert.chemins(l, &self.sortie),
                };
                (session.age, seance)
            })
            .collect();
        // Tri stable : les séances sans âge restent à la fin, dans l'ordre du jeu.
        seances.sort_by(|a, b| match (a.0, b.0) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        let seances: Vec<_> = seances.into_iter().map(|(_, s)| s).collect();
        let derivees = self.sortie.derivees(&ouvert.jeu);
        self.visualisation.suivre(&derivees, i);
        // Rang de la séance ouverte parmi celles du sujet, triées par âge.
        let prefixe = ouvert.chemins(ligne, &self.sortie).prefixe().to_owned();
        let ouverte = seances.iter().position(|s| s.chemins.prefixe() == prefixe).unwrap_or(0);
        match ecran {
            EcranSujet::Tableau => self.visualisation.tableau(
                ui,
                &seances,
                &self.profil.controle,
                self.rendu.as_ref(),
                &mut self.curseur,
            ),
            EcranSujet::Esquisses => {
                self.visualisation
                    .esquisses(ui, &seances, ouverte, self.rendu.as_ref(), &mut self.curseur);
            }
            EcranSujet::Fiche => {
                let choisie = ouverte;
                let gestationnel = self
                    .profil
                    .age
                    .as_ref()
                    .is_some_and(|a| a.colonne == guioxide_bids::COLONNE_AGE);
                self.visualisation.fiche(ui, &seances, choisie, gestationnel);
            }
        }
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
                    None => "Choisir une séance sur l'écran d'ouverture".to_owned(),
                };
                ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
            });
        });
    }
}

impl eframe::App for Application {
    /// `--capture` : la fenêtre est peinte même masquée ou recouverte. Sans cela eframe n'appelle plus `ui` pour une
    /// fenêtre qu'on ne voit pas, la capture n'est jamais demandée et le programme attend sans fin. Si malgré cela
    /// rien n'est peint pendant [`crate::capture::SANS_IMAGE`] (le système ne redessine pas une fenêtre recouverte),
    /// la fenêtre est amenée au premier plan, une seule fois.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let Some(capture) = self.capture.as_mut().filter(|c| c.quitter) else {
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        if capture.sans_image_depuis_trop_longtemps() {
            eprintln!("capture : fenêtre non redessinée, amenée au premier plan");
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.suivre_chargement();
        self.suivre_dialogue(&ctx);
        self.raccourcis(&ctx);
        if self.espace() == Espace::Examiner {
            self.retour_examiner = self.onglet;
        }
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
            Onglet::Comparer => self.ecran_comparer(ui),
            Onglet::Cohorte => self.ecran_cohorte(ui),
            Onglet::Tableau => self.ecran_sujet(ui, EcranSujet::Tableau),
            Onglet::Esquisses => self.ecran_sujet(ui, EcranSujet::Esquisses),
            Onglet::Fiche => self.ecran_sujet(ui, EcranSujet::Fiche),
            Onglet::Benchmark => {
                if let Some(action) = self.benchmark.ui(ui) {
                    self.action_benchmark(&ctx, action);
                }
            }
        }
        // Une validation enregistrée met à jour la ligne de sa séance dans le tableau des sessions (celle choisie, ou
        // une autre séance du sujet validée depuis le tableau).
        if let Some((chemin, qc)) = self.visualisation.validation_modifiee()
            && let Some(ouvert) = self.ouvert.as_mut()
            && let Some(i) =
                (0..ouvert.lignes.len()).find(|&i| ouvert.chemins(&ouvert.lignes[i], &self.sortie).qc() == chemin)
        {
            ouvert.lignes[i].qc = qc;
        }
        for action in actions {
            self.executer(&ctx, action);
        }
        if let Some(resultat) = self.dialogue_ajout.as_ref().and_then(Dialogue::resultat) {
            self.dialogue_ajout = None;
            if let Some(chemins) = resultat {
                self.ajouter_fichiers(chemins);
            }
        }
        self.fenetre_des_ajouts(&ctx);
        crate::raccourcis::fenetre(&ctx, &mut self.fenetre_raccourcis);
        if let Some(Demande::Ouvrir(racine)) = self.import.afficher(&ctx) {
            self.onglet_initial = Some(1);
            self.ouvrir(&ctx, racine, Sortie::Etude);
        }
        if let Some(sortie) = self.seance_spinloop.afficher(&ctx) {
            self.ouvrir_ulf(&sortie);
        }
        self.calculs.actualiser(&ctx);
        if let Some((dossier, statut)) = self.calculs.essai_clos.take() {
            self.relire_essais();
            if statut == Statut::Reussi {
                self.essai_affiche = Some(dossier);
                self.visualisation.rafraichir();
                self.message = Some("essai terminé : affiché devant l'étude".to_owned());
            } else {
                self.message = Some(format!("essai {statut} : son journal est dans la fenêtre Essais"));
            }
        }
        self.fenetre_des_essais(&ctx);
        // Une étape de calcul terminée : états du tableau et vues relus.
        if self.chargement.is_none() && self.calculs.a_relire() {
            if let Some(ouvert) = self.ouvert.as_ref().filter(|o| !o.libre) {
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
        if let Some(libre) = &self.dernier_libre {
            eframe::set_value(storage, CLE_LIBRE, &libre.en_json().to_string());
        }
    }
}

impl Application {
    /// Relit la liste des essais de la séance choisie.
    fn relire_essais(&mut self) {
        let sortie = self.sortie.clone();
        if let Some((ouvert, i)) = self.ouvert.as_mut().zip(self.selection)
            && i < ouvert.lignes.len()
        {
            ouvert.relire_ligne(i, &sortie);
        }
    }

    /// Essai d'un dossier de la séance choisie, et le dossier des essais de cette séance.
    fn essai_choisi(&self, dossier: &std::path::Path) -> Option<(Essai, PathBuf, PathBuf)> {
        let ouvert = self.ouvert.as_ref()?;
        let ligne = ouvert.lignes.get(self.selection?)?;
        let essai = ligne.essais.iter().find(|e| e.dossier == dossier)?.clone();
        let chemins = ouvert.chemins(ligne, &self.sortie);
        let essais = dossier_essais(&chemins.racine_guioxide(), chemins.dossier_session());
        Some((essai, essais, chemins.derivees().to_path_buf()))
    }

    fn action_essai(&mut self, ctx: &egui::Context, action: essais::Action) {
        match action {
            essais::Action::Gerer => self.fenetre_essais.ouverte = true,
            essais::Action::Afficher(dossier) => {
                self.essai_affiche = dossier;
                self.visualisation.rafraichir();
            }
            essais::Action::Etiquette(dossier, texte) => {
                if let Some((mut e, _, _)) = self.essai_choisi(&dossier)
                    && let Err(err) = e.changer_etiquette(&texte)
                {
                    self.message = Some(format!("⚠ étiquette : {err}"));
                }
                self.relire_essais();
            }
            essais::Action::Promouvoir(dossier) => {
                let Some((e, essais, derivees)) = self.essai_choisi(&dossier) else {
                    return;
                };
                match e.promouvoir(&derivees, &essais) {
                    Ok(ancien) => {
                        self.message = Some(match ancien {
                            Some(a) => format!(
                                "essai copié dans l'étude ; l'ancien résultat est l'essai « {} »",
                                a.etiquette
                            ),
                            None => "essai copié dans l'étude".to_owned(),
                        });
                        self.essai_affiche = None;
                        if let Some(ouvert) = self.ouvert.as_ref().filter(|o| !o.libre)
                            && self.chargement.is_none()
                        {
                            self.chargement = Some(Chargement::recalculer(ctx, ouvert, self.sortie.clone()));
                        }
                        self.visualisation.rafraichir();
                    }
                    Err(err) => self.message = Some(format!("⚠ promotion : {err}")),
                }
                self.relire_essais();
            }
            essais::Action::Supprimer(dossier) => {
                let Some((e, _, _)) = self.essai_choisi(&dossier) else {
                    return;
                };
                if self.essai_affiche.as_deref() == Some(dossier.as_path()) {
                    self.essai_affiche = None;
                    self.visualisation.rafraichir();
                }
                if let Err(err) = e.supprimer() {
                    self.message = Some(format!("⚠ suppression : {err}"));
                }
                self.relire_essais();
            }
        }
    }

    /// Fenêtre « Essais » de la séance choisie.
    fn fenetre_des_essais(&mut self, ctx: &egui::Context) {
        let Some(essais) = self.ligne_choisie().map(|l| l.essais.clone()) else {
            self.fenetre_essais.ouverte = false;
            return;
        };
        let occupe = self.calculs.en_cours();
        let actions = self
            .fenetre_essais
            .afficher(ctx, &essais, self.essai_affiche.as_deref(), occupe);
        for a in actions {
            self.action_essai(ctx, a);
        }
    }

    /// Fenêtre « Fichiers ajoutés » de la séance choisie (ou du jeu libre).
    fn fenetre_des_ajouts(&mut self, ctx: &egui::Context) {
        if !self.fenetre_ajouts {
            return;
        }
        let sortie = self.sortie.clone();
        let Some((ouvert, i)) = self
            .ouvert
            .as_mut()
            .zip(self.selection)
            .filter(|(o, i)| *i < o.lignes.len())
        else {
            self.fenetre_ajouts = false;
            self.message = Some("choisir une séance pour lui ajouter des fichiers".to_owned());
            return;
        };
        let ligne = &mut ouvert.lignes[i];
        let piles = ouvert.jeu.sujets[ligne.sujet].sessions[ligne.session].piles.clone();
        let mut piles_et_ajoutees = piles;
        if ouvert.libre {
            piles_et_ajoutees = ligne.ajouts.piles("T2w");
        }
        let reponse = crate::ajouts::fenetre(
            ctx,
            &mut self.fenetre_ajouts,
            &mut ligne.ajouts,
            &piles_et_ajoutees,
            ouvert.libre,
        );
        if reponse.modifiee {
            self.ajouts_modifies(i, &sortie);
        }
        if reponse.ajouter_fichiers {
            self.choisir_ajouts(ctx, false);
        }
        if reponse.ajouter_dossiers {
            self.choisir_ajouts(ctx, true);
        }
    }
}

fn chiffre(n: u8) -> Key {
    match n {
        1 => Key::Num1,
        2 => Key::Num2,
        3 => Key::Num3,
        _ => Key::Num4,
    }
}

/// Vrai si tous les chemins sont des NIfTI que guioxide prend pour des piles : une nouvelle séance.
fn seulement_des_piles(chemins: &[PathBuf]) -> bool {
    !chemins.is_empty()
        && chemins
            .iter()
            .all(|c| import::est_nifti(c) && guioxide_bids::deviner_role(c) == Role::Pile)
}

/// Vrai si `chemin` s'ouvre comme un jeu : dossier de `medx ulf`, séance Spinloop importée, ou dans un jeu BIDS.
fn ouvrable(chemin: &std::path::Path) -> bool {
    guioxide_profil::est_sortie_ulf(chemin)
        || guioxide_profil::est_seance_spinloop(chemin)
        || (chemin.is_dir() && guioxide_bids::trouver_racine(chemin).is_ok())
}

/// Un dossier rangé comme un jeu BIDS (`sub-*`, `derivatives/`, `sourcedata/`) mais sans `dataset_description.json` :
/// ce qu'il faut dire à l'utilisateur, car il s'ouvre comme un jeu libre vide.
fn jeu_sans_description(chemin: &std::path::Path) -> Option<String> {
    if !chemin.is_dir() || ouvrable(chemin) {
        return None;
    }
    let range_en_bids = std::fs::read_dir(chemin).ok()?.flatten().any(|e| {
        let nom = e.file_name();
        let nom = nom.to_string_lossy();
        e.path().is_dir() && (nom.starts_with("sub-") || nom == "derivatives" || nom == "sourcedata")
    });
    range_en_bids.then(|| {
        format!(
            "{} est rangé comme un jeu BIDS mais n'a pas de dataset_description.json : il est ouvert comme un jeu \
             libre vide, sans ses séances. Ajoutez ce fichier à sa racine (ou dans sourcedata/), puis rouvrez le \
             dossier.",
            chemin.display()
        )
    })
}

/// Au dépôt d'un dossier : on l'ouvre s'il est un dossier de `medx ulf` ou la racine d'un jeu BIDS (ou d'un bucket),
/// ou, sans séance choisie, s'il est dans un jeu BIDS (`sub-*`, `ses-*`) ; sinon (sortie d'un outil…) on l'ajoute.
fn a_ouvrir_au_depot(chemin: &std::path::Path, seance_choisie: bool) -> bool {
    if !chemin.is_dir() {
        return false;
    }
    let racine = chemin.join("dataset_description.json").is_file() && !chemin.ends_with("derivatives")
        || chemin.join("sourcedata/dataset_description.json").is_file();
    guioxide_profil::est_sortie_ulf(chemin)
        || guioxide_profil::est_seance_spinloop(chemin)
        || racine
        || (!seance_choisie && ouvrable(chemin))
}

/// « Sessions », puis chaque étape du profil (état, numéro et nom, pastilles de ses calculs).
#[allow(clippy::too_many_arguments)]
fn etapes(
    onglet: &mut Onglet,
    calculs: &mut Calculs,
    ui: &mut Ui,
    profil: &Profil,
    espace: Espace,
    etats: &[EtatEtape],
    contexte: Option<&Contexte>,
) {
    // Espaces resserrés entre les étapes : la barre entière, onglets d'ensemble compris, tient dans 1 400 pixels.
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.selectable_value(onglet, Onglet::Ouverture, "Séances")
        .on_hover_text("jeu ouvert, choix de la séance et de la sortie");
    for (n, etape) in profil.etapes_de(espace) {
        let Some(etat) = etats.get(usize::from(n) - 1) else {
            continue;
        };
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
    if espace == Espace::Examiner {
        // Onglets d'ensemble, à la taille des autres : toujours montrés dans Examiner, grisés avec la raison quand le
        // profil n'a pas d'étape Surfaces. Boutons serrés : les trois tiennent dans une fenêtre de 1 400 pixels.
        let avec_surfaces = profil
            .etapes_de(espace)
            .any(|(_, e)| e.vue.etape_bids() == Some(Etape::Surfaces));
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.spacing_mut().button_padding.x = 4.0;
        ui.separator();
        for (vue, nom, aide) in [
            (
                Onglet::Tableau,
                "Tableau",
                "vues 3D liées des surfaces du sujet, une séance par vue (caméra, coupe, curseur, âge)",
            ),
            (
                Onglet::Esquisses,
                "Esquisses",
                "anneaux de croissance, constellation des séances, atlas éclaté ; export glTF pour Blender",
            ),
            (
                Onglet::Fiche,
                "Fiche",
                "volumes de la séance sur des courbes de croissance, qualité ; export PDF et TSV",
            ),
        ] {
            ui.add_enabled_ui(avec_surfaces, |ui| ui.selectable_value(onglet, vue, nom))
                .inner
                .on_hover_text(aide)
                .on_disabled_hover_text("ce profil n'a pas d'étape Surfaces");
        }
    }
    if espace == Espace::Simuler {
        ui.separator();
        ui.selectable_value(onglet, Onglet::Benchmark, "Benchmark")
            .on_hover_text("jeux du benchmark de gyroxide côte à côte (atlas dHCP, CRL, macaque, furet…)");
    }
}

#[cfg(test)]
mod tests_jeu_sans_description {
    use super::jeu_sans_description;

    #[test]
    fn un_dossier_range_en_bids_sans_description_est_signale() {
        let racine = std::env::temp_dir().join(format!("guioxide-sans-description-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(racine.join("derivatives/surfx-surfaces/sub-01")).unwrap();
        let message = jeu_sans_description(&racine).expect("dossier signalé");
        assert!(message.contains("dataset_description.json"));
        // Avec la description, le dossier s'ouvre comme un jeu : plus rien à signaler.
        std::fs::write(
            racine.join("dataset_description.json"),
            r#"{"Name":"x","BIDSVersion":"1.10.0"}"#,
        )
        .unwrap();
        assert!(jeu_sans_description(&racine).is_none());
        std::fs::remove_dir_all(&racine).unwrap();
    }
}
