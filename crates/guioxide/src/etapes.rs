//! Base commune des onglets Examen et Reconstruction : lecture des volumes en arrière-plan, données de la session
//! (qualité, mouvement, paramètres, géométrie des piles) lues une fois, panneaux partagés.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{RichText, Ui};
use std::collections::BTreeMap;

use guioxide_bids::{Avis, CheminsSession, Etape, Evaluation, Qc, Session, cle_qc, lister_derivees, maintenant_iso};
use guioxide_data::{
    ChampVectoriel, Chargeur, ErreurDonnees, Etat, Maillage, MaillageVolumique, MouvementCoupe, Puits, QualiteCoupe,
    VolumeLu, lire_geometrie, lire_mouvement, lire_qualite,
};
use guioxide_geom::{Affine, PointMonde};
use guioxide_view::theme;

use crate::examen::Examen;
use crate::reconstruction::Reconstruction;
use crate::simulation::Simulation;
use crate::surfaces::Surfaces;
use crate::ulf::EcranUlf;

/// Taille du cache des volumes (octets de voxels).
const CACHE: usize = 4 << 30;

/// Couleur du contour des masques.
pub const CONTOUR: [u8; 3] = [0xE0, 0x7B, 0x39];

/// État d'un volume de couche.
pub enum Statut<T = VolumeLu> {
    Absent,
    EnCours,
    Pret(Arc<T>),
    Erreur(String),
}

impl<T> Statut<T> {
    pub fn pret(&self) -> Option<&Arc<T>> {
        match self {
            Statut::Pret(v) => Some(v),
            _ => None,
        }
    }
}

/// Un petit fichier du contrat, lu une fois par session.
pub enum Fichier<T> {
    Absent,
    Lu(T),
    Erreur(String),
}

impl<T> Fichier<T> {
    fn lire(chemin: &Path, lire: impl FnOnce(&Path) -> Result<T, ErreurDonnees>) -> Fichier<T> {
        if !chemin.exists() {
            return Fichier::Absent;
        }
        match lire(chemin) {
            Ok(v) => Fichier::Lu(v),
            Err(e) => Fichier::Erreur(e.to_string()),
        }
    }

    pub fn lu(&self) -> Option<&T> {
        match self {
            Fichier::Lu(v) => Some(v),
            _ => None,
        }
    }

    /// Message d'erreur, à afficher à côté de ce qui en dépend.
    pub fn erreur(&self) -> Option<&str> {
        match self {
            Fichier::Erreur(e) => Some(e),
            _ => None,
        }
    }
}

/// Quelle qualité par coupe l'onglet Examen affiche : celle des acquisitions, avant reconstruction (`desc-acq_slicequality.tsv`, `medx svr qc`), ou celle d'après recalage (`desc-svr_slicequality.tsv`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceQualite {
    /// Contrôle des acquisitions : un seul score, la concordance aux poses d'en-tête (`score_before`).
    Avant,
    /// Qualité après recalage par le SVR : scores avant et après, coupes exclues de la reconstruction.
    Apres,
}

/// Fichiers de la session hors volumes : petits, lus une fois quand la session change.
pub struct DonneesSession {
    /// Qualité par coupe après recalage (SVR).
    pub qualite: Fichier<Vec<QualiteCoupe>>,
    /// Contrôle qualité des acquisitions, avant reconstruction.
    pub qualite_acquisition: Fichier<Vec<QualiteCoupe>>,
    pub mouvement: Fichier<Vec<MouvementCoupe>>,
    pub parametres: Fichier<serde_json::Value>,
    /// Géométrie de chaque pile (dimensions, affine), lue dans l'en-tête seul, par nom de pile.
    pub geometries: HashMap<String, Result<([usize; 3], Affine), String>>,
}

impl DonneesSession {
    fn lire(session: &Session, chemins: &CheminsSession) -> DonneesSession {
        let json = |c: &Path| -> Result<serde_json::Value, ErreurDonnees> {
            let texte = std::fs::read_to_string(c).map_err(|e| ErreurDonnees::Lecture {
                chemin: c.into(),
                source: e,
            })?;
            serde_json::from_str(&texte).map_err(|e| ErreurDonnees::Format {
                chemin: c.into(),
                message: e.to_string(),
            })
        };
        DonneesSession {
            qualite: Fichier::lire(&chemins.qualite(), lire_qualite),
            qualite_acquisition: Fichier::lire(&chemins.qualite_acquisition(), lire_qualite),
            mouvement: Fichier::lire(&chemins.mouvement(), lire_mouvement),
            parametres: Fichier::lire(&chemins.parametres_svr(), json),
            geometries: session
                .piles
                .iter()
                .map(|p| (p.nom.clone(), lire_geometrie(&p.chemin).map_err(|e| e.to_string())))
                .collect(),
        }
    }

    /// Le fichier de qualité de `source`.
    pub fn fichier_qualite(&self, source: SourceQualite) -> &Fichier<Vec<QualiteCoupe>> {
        match source {
            SourceQualite::Avant => &self.qualite_acquisition,
            SourceQualite::Apres => &self.qualite,
        }
    }

    /// Source affichée par défaut : la qualité après recalage si elle existe, sinon le contrôle des acquisitions ; `None` s'il n'y a ni l'une ni l'autre.
    pub fn source_par_defaut(&self) -> Option<SourceQualite> {
        if self.qualite.lu().is_some() {
            Some(SourceQualite::Apres)
        } else if self.qualite_acquisition.lu().is_some() {
            Some(SourceQualite::Avant)
        } else {
            None
        }
    }

    /// Lignes de qualité d'une pile, dans la source `source`.
    pub fn qualite_pile(&self, source: SourceQualite, pile: &str) -> Vec<&QualiteCoupe> {
        self.fichier_qualite(source)
            .lu()
            .map(|q| q.iter().filter(|l| l.stack == pile).collect())
            .unwrap_or_default()
    }
}

/// Lecture des volumes et curseur initial, partagés par les écrans.
pub struct Base {
    volumes: Chargeur<VolumeLu>,
    surfaces: Chargeur<Maillage>,
    champs: Chargeur<Vec<f32>>,
    puits: Chargeur<Puits>,
    volumiques: Chargeur<MaillageVolumique>,
    vecteurs: Chargeur<Vec<[f32; 3]>>,
    champs_vectoriels: Chargeur<ChampVectoriel>,
    curseur_place: bool,
    /// Vrai si une lecture était en cours pendant l'image (capture automatique : attendre que tout soit affiché).
    occupe: bool,
    /// Validation de la session, lue au premier affichage.
    validation: Option<Validation>,
    /// Nom de l'opérateur, mémorisé dans les préférences.
    pub operateur: String,
}

/// Validation de la session par l'opérateur (`desc-qc.json`) et brouillons d'avis par étape.
pub struct Validation {
    /// `desc-qc.json` lu : la validation suit la séance montrée (le tableau en montre plusieurs).
    chemin: PathBuf,
    qc: Qc,
    erreur: Option<String>,
    brouillons: BTreeMap<&'static str, (Option<Avis>, String)>,
    /// Vrai après un enregistrement, jusqu'à ce que l'application relise l'état (tableau des sessions).
    modifiee: bool,
}

/// Outil et version (`GeneratedBy`) de la dérivée que valide l'étape, s'ils sont connus.
pub fn outil_de(chemins: &CheminsSession, etape: Etape) -> Option<String> {
    lister_derivees(chemins.derivees())
        .ok()
        .and_then(|d| d.into_iter().find(|d| d.pipeline == pipeline(etape)))
        .and_then(|d| d.generateur)
}

/// Dérivée dont l'étape valide les sorties.
fn pipeline(etape: Etape) -> &'static str {
    match etape {
        Etape::Examen => "medx-fetalbet",
        Etape::Reconstruction => "medx-svr",
        Etape::Surfaces => "surfx-surfaces",
        Etape::Simulation => "gyroxide",
    }
}

fn statut<T: Send + Sync + 'static>(chargeur: &mut Chargeur<T>, chemin: &Path) -> Statut<T> {
    if !chemin.exists() {
        return Statut::Absent;
    }
    match chargeur.demander(chemin) {
        Etat::EnCours => Statut::EnCours,
        Etat::Pret(v) => Statut::Pret(v),
        Etat::Erreur(e) => Statut::Erreur(e),
    }
}

impl Base {
    pub fn statut(&mut self, chemin: &Path) -> Statut {
        let s = statut(&mut self.volumes, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    pub fn surface(&mut self, chemin: &Path) -> Statut<Maillage> {
        let s = statut(&mut self.surfaces, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    pub fn champ(&mut self, chemin: &Path) -> Statut<Vec<f32>> {
        let s = statut(&mut self.champs, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    /// Puits sulcaux et bassins d'une surface (`_pits.shape.gii`).
    pub fn puits(&mut self, chemin: &Path) -> Statut<Puits> {
        let s = statut(&mut self.puits, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    /// Champ de vecteurs par sommet GIfTI (`N × 3` : directions de courbure).
    pub fn vecteurs(&mut self, chemin: &Path) -> Statut<Vec<[f32; 3]>> {
        let s = statut(&mut self.vecteurs, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    /// Champ de vecteurs NIfTI (déplacement d'une déformation longitudinale).
    pub fn champ_vectoriel(&mut self, chemin: &Path) -> Statut<ChampVectoriel> {
        let s = statut(&mut self.champs_vectoriels, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    /// Maillage tétraédrique `.vtu`.
    pub fn volumique(&mut self, chemin: &Path) -> Statut<MaillageVolumique> {
        let s = statut(&mut self.volumiques, chemin);
        self.occupe |= matches!(s, Statut::EnCours);
        s
    }

    /// Panneau de validation d'une étape : avis enregistré, nouvel avis, note, enregistrement dans `desc-qc.json`.
    pub fn valider(&mut self, ui: &mut Ui, etape: Etape, chemins: &CheminsSession) {
        self.valider_avec(ui, etape, chemins, "");
    }

    /// Panneau de validation, avec un constat proposé comme note (contrôle automatique) : il remplit la note d'un
    /// premier avis, et un bouton le reprend dans la note en cours.
    pub fn valider_avec(&mut self, ui: &mut Ui, etape: Etape, chemins: &CheminsSession, proposition: &str) {
        let chemin = chemins.qc();
        if self.validation.as_ref().is_some_and(|v| v.chemin != chemin) {
            self.validation = None;
        }
        let v = self.validation.get_or_insert_with(|| match Qc::lire(&chemin) {
            Ok(qc) => Validation {
                chemin: chemin.clone(),
                qc,
                erreur: None,
                brouillons: BTreeMap::new(),
                modifiee: false,
            },
            Err(e) => Validation {
                chemin: chemin.clone(),
                qc: Qc::default(),
                erreur: Some(e.to_string()),
                brouillons: BTreeMap::new(),
                modifiee: false,
            },
        });
        let cle = cle_qc(etape);
        ui.strong("Validation");
        if chemins.est_libre() {
            ui.label(RichText::new("indisponible en jeu libre : rien n'y est écrit").color(theme::TEXTE_SECONDAIRE));
            return;
        }
        match v.qc.evaluation(etape) {
            Some(e) => {
                let couleur = match e.avis {
                    Avis::Valide => theme::TERMINE,
                    Avis::ARevoir => theme::ACCENT,
                    Avis::Rejete => theme::ERREUR,
                };
                let date = e.date.replace('T', " ").trim_end_matches('Z').to_owned();
                ui.label(RichText::new(format!("{} par {} le {date}", e.avis.libelle(), e.operateur)).color(couleur));
                if let Some(o) = &e.outil {
                    ui.label(RichText::new(o).small().color(theme::TEXTE_SECONDAIRE));
                }
                if !e.note.is_empty() {
                    ui.label(RichText::new(format!("« {} »", e.note)).italics());
                }
            }
            None => {
                ui.label(RichText::new("pas encore évaluée").color(theme::TEXTE_SECONDAIRE));
            }
        }
        let (avis, note) = v.brouillons.entry(cle).or_insert_with(|| match v.qc.evaluation(etape) {
            Some(e) => (Some(e.avis), e.note.clone()),
            None => (None, proposition.to_owned()),
        });
        ui.horizontal(|ui| {
            for a in Avis::TOUS {
                ui.radio_value(avis, Some(a), a.libelle());
            }
        });
        if !proposition.is_empty()
            && note.as_str() != proposition
            && ui
                .small_button("Reprendre le constat automatique")
                .on_hover_text(proposition)
                .clicked()
        {
            *note = proposition.to_owned();
        }
        ui.add(
            egui::TextEdit::multiline(note)
                .hint_text("note de l'opérateur")
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            ui.label("Opérateur");
            ui.add(egui::TextEdit::singleline(&mut self.operateur).desired_width(80.0));
            let manque = match (*avis, self.operateur.trim().is_empty()) {
                (None, _) => Some("choisir un avis"),
                (_, true) => Some("indiquer l'opérateur"),
                (Some(_), false) => None,
            };
            let bouton = ui.add_enabled(manque.is_none(), egui::Button::new("Enregistrer"));
            let bouton = match manque {
                Some(m) => bouton.on_disabled_hover_text(m),
                None => bouton.on_hover_text("écrit l'avis dans qc.tsv"),
            };
            if let (true, Some(avis)) = (bouton.clicked(), *avis) {
                // Les motifs cochés dans l'espace Cohorte restent, sauf pour une étape validée.
                let motifs = match (avis, v.qc.evaluation(etape)) {
                    (Avis::Valide, _) | (_, None) => Vec::new(),
                    (_, Some(e)) => e.motifs.clone(),
                };
                let evaluation = Evaluation {
                    avis,
                    note: note.trim().to_owned(),
                    operateur: self.operateur.trim().to_owned(),
                    date: maintenant_iso(),
                    outil: outil_de(chemins, etape),
                    motifs,
                };
                // Relu avant d'écrire : le fichier a pu changer (ou être réparé) depuis l'affichage.
                let ecrit = Qc::lire(&chemin).and_then(|mut qc| {
                    qc.etapes.insert(cle.to_owned(), evaluation);
                    qc.ecrire(&chemin, &chemins.racine_guioxide())?;
                    guioxide_bids::journaliser(
                        &guioxide_bids::fichier_qc_tsv(&chemins.racine_guioxide()),
                        chemins.seance(),
                        cle,
                        &qc.etapes[cle],
                        None,
                    )?;
                    Ok(qc)
                });
                match ecrit {
                    Ok(qc) => (v.qc, v.erreur, v.modifiee) = (qc, None, true),
                    Err(e) => v.erreur = Some(e.to_string()),
                }
            }
        });
        if let Some(e) = &v.erreur {
            ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
        }
    }

    /// Validation enregistrée depuis le dernier appel (son `desc-qc.json` et son contenu), pour mettre à jour la
    /// ligne de la séance dans le tableau des sessions.
    pub fn validation_modifiee(&mut self) -> Option<(PathBuf, Qc)> {
        let v = self.validation.as_mut()?;
        std::mem::take(&mut v.modifiee).then(|| (v.chemin.clone(), v.qc.clone()))
    }

    /// Place le curseur au centre du premier volume affiché d'une session.
    pub fn placer_curseur(&mut self, volume: &VolumeLu, curseur: &mut PointMonde) {
        if !self.curseur_place {
            *curseur = volume.volume.centre();
            self.curseur_place = true;
        }
    }
}

pub struct Visualisation {
    base: Base,
    /// Session affichée (dossier des dérivées, ligne du tableau) : un changement remet les écrans à zéro.
    session: Option<(PathBuf, usize)>,
    donnees: Option<DonneesSession>,
    examen: Examen,
    reconstruction: Reconstruction,
    surfaces: Surfaces,
    simulation: Simulation,
    ulf: EcranUlf,
    comparer: crate::comparer::Comparer,
    /// Tableau de vues liées : gardé d'une séance à l'autre du sujet.
    tableau: crate::tableau::Tableau,
    esquisses: crate::esquisses::Esquisses,
    fiche: crate::fiche::Fiche,
    /// Le prochain changement de session vient de [`Visualisation::rafraichir`] : garder le curseur.
    garder_curseur: bool,
}

impl Visualisation {
    pub fn new(ctx: &egui::Context) -> Visualisation {
        let reveil = |ctx: &egui::Context| {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        Visualisation {
            base: Base {
                volumes: Chargeur::volumes(CACHE, reveil(ctx)),
                surfaces: Chargeur::surfaces(CACHE / 4, reveil(ctx)),
                champs: Chargeur::champs(CACHE / 16, reveil(ctx)),
                puits: Chargeur::puits(CACHE / 16, reveil(ctx)),
                volumiques: Chargeur::volumiques(CACHE / 4, reveil(ctx)),
                vecteurs: Chargeur::vecteurs(CACHE / 16, reveil(ctx)),
                champs_vectoriels: Chargeur::champs_vectoriels(CACHE / 4, reveil(ctx)),
                curseur_place: false,
                occupe: false,
                validation: None,
                operateur: String::new(),
            },
            session: None,
            donnees: None,
            examen: Examen::default(),
            reconstruction: Reconstruction::default(),
            surfaces: Surfaces::default(),
            simulation: Simulation::default(),
            ulf: EcranUlf::default(),
            comparer: crate::comparer::Comparer::default(),
            tableau: crate::tableau::Tableau::default(),
            esquisses: crate::esquisses::Esquisses::default(),
            fiche: crate::fiche::Fiche::default(),
            garder_curseur: false,
        }
    }

    /// À appeler à chaque image avec la session choisie : remet les écrans à zéro si elle a changé.
    pub fn suivre(&mut self, derivees: &Path, ligne: usize) {
        let cle = Some((derivees.to_path_buf(), ligne));
        if self.session != cle {
            self.session = cle;
            self.base.curseur_place &= std::mem::take(&mut self.garder_curseur);
            self.base.validation = None;
            self.donnees = None;
            self.examen = Examen::default();
            self.reconstruction = Reconstruction::default();
            self.surfaces = Surfaces::default();
            self.simulation = Simulation::default();
            self.ulf = EcranUlf::default();
            self.fiche = crate::fiche::Fiche::default();
        }
    }

    /// Relit les fichiers de la session à la prochaine image (une étape de calcul vient d'en écrire).
    pub fn relire(&mut self) {
        self.session = None;
    }

    /// Relit les fichiers de la session (ajouts changés, autre essai choisi) sans déplacer le curseur.
    pub fn rafraichir(&mut self) {
        if let Some((_, ligne)) = &mut self.session {
            // Ligne impossible : `suivre` remet les écrans à zéro à la prochaine image.
            *ligne = usize::MAX;
            self.garder_curseur = true;
        }
    }

    /// Vrai si une lecture était en cours depuis le dernier appel ; remet l'indicateur à zéro.
    pub fn occupe(&mut self) -> bool {
        std::mem::take(&mut self.base.occupe)
    }

    pub fn operateur(&mut self) -> &mut String {
        &mut self.base.operateur
    }

    pub fn validation_modifiee(&mut self) -> Option<(PathBuf, guioxide_bids::Qc)> {
        self.base.validation_modifiee()
    }

    /// Écrans du profil ULF, sur un dossier de sortie de `medx ulf` (à suivre avec [`Visualisation::suivre`] sur ce
    /// dossier).
    pub fn ulf(
        &mut self,
        ui: &mut Ui,
        sortie: &guioxide_profil::SortieUlf,
        vue: guioxide_profil::Vue,
        curseur: &mut PointMonde,
    ) {
        self.ulf.ui(ui, &mut self.base, sortie, vue, curseur);
    }

    /// Espace Comparer : résultats d'une même étape de la séance côte à côte (`chemins` sans essai affiché).
    pub fn comparer(
        &mut self,
        ui: &mut Ui,
        chemins: &CheminsSession,
        essais: &[guioxide_bids::Essai],
        curseur: &mut PointMonde,
    ) {
        self.comparer
            .ui(ui, &mut self.base, chemins, essais, chemins.seance(), curseur);
    }

    pub fn examen(&mut self, ui: &mut Ui, session: &Session, chemins: &CheminsSession, curseur: &mut PointMonde) {
        let donnees = self
            .donnees
            .get_or_insert_with(|| DonneesSession::lire(session, chemins));
        self.examen.ui(ui, &mut self.base, donnees, session, chemins, curseur);
    }

    pub fn reconstruction(
        &mut self,
        ui: &mut Ui,
        session: &Session,
        chemins: &CheminsSession,
        curseur: &mut PointMonde,
    ) {
        let donnees = self
            .donnees
            .get_or_insert_with(|| DonneesSession::lire(session, chemins));
        self.reconstruction
            .ui(ui, &mut self.base, donnees, session, chemins, curseur);
    }
    /// Tableau de vues 3D liées sur les séances d'un sujet.
    pub fn tableau(
        &mut self,
        ui: &mut Ui,
        seances: &[crate::tableau::SeanceTableau],
        seuils: &guioxide_profil::SeuilsControle,
        rendu: Option<&egui_wgpu::RenderState>,
        curseur: &mut PointMonde,
    ) {
        self.tableau.ui(ui, &mut self.base, seances, seuils, rendu, curseur);
    }

    pub fn esquisses(
        &mut self,
        ui: &mut Ui,
        seances: &[crate::tableau::SeanceTableau],
        ouverte: usize,
        rendu: Option<&egui_wgpu::RenderState>,
        curseur: &mut PointMonde,
    ) {
        self.esquisses.suivre(ouverte);
        self.esquisses.ui(ui, &mut self.base, seances, rendu, curseur);
    }

    /// Fiche de la séance `choisie` de `seances`.
    pub fn fiche(
        &mut self,
        ui: &mut Ui,
        seances: &[crate::tableau::SeanceTableau],
        choisie: usize,
        gestationnel: bool,
    ) {
        self.fiche.ui(ui, &mut self.base, seances, choisie, gestationnel);
    }

    pub fn surfaces(
        &mut self,
        ui: &mut Ui,
        chemins: &CheminsSession,
        rendu: Option<&egui_wgpu::RenderState>,
        curseur: &mut PointMonde,
    ) {
        self.surfaces.ui(ui, &mut self.base, chemins, rendu, curseur);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn simulation(
        &mut self,
        ui: &mut Ui,
        jeu: &guioxide_bids::JeuBids,
        (sujet, session): (usize, usize),
        derivees: &Path,
        chemins: &CheminsSession,
        rendu: Option<&egui_wgpu::RenderState>,
        curseur: &mut PointMonde,
    ) {
        self.simulation.ui(
            ui,
            &mut self.base,
            jeu,
            sujet,
            session,
            derivees,
            chemins,
            rendu,
            curseur,
        );
    }
}

/// Pastille d'état d'un fichier ou d'une couche.
pub fn icone_statut<T>(ui: &mut Ui, statut: &Statut<T>) {
    match statut {
        Statut::Absent => ui.label(RichText::new("○").color(theme::TEXTE_SECONDAIRE)),
        Statut::EnCours => ui.spinner(),
        Statut::Pret(_) => ui.label(RichText::new("✓").color(theme::TERMINE)),
        Statut::Erreur(_) => ui.label(RichText::new("⚠").color(theme::ERREUR)),
    };
}

/// Une couche dans la liste : nom, pipeline, état ; grille et source de l'affine une fois lue.
pub fn ligne_couche(ui: &mut Ui, nom: &str, pipeline: &str, statut: &Statut) {
    ui.horizontal(|ui| {
        icone_statut(ui, statut);
        ui.label(nom);
        ui.label(
            RichText::new(pipeline)
                .monospace()
                .small()
                .color(theme::TEXTE_SECONDAIRE),
        );
    });
    let (texte, couleur) = match statut {
        Statut::Absent => ("absent".to_owned(), theme::TEXTE_SECONDAIRE),
        Statut::EnCours => ("lecture…".to_owned(), theme::TEXTE_SECONDAIRE),
        Statut::Erreur(e) => (e.clone(), theme::ERREUR),
        Statut::Pret(v) => {
            let [nx, ny, nz] = v.volume.dims();
            let t = v.volume.taille_voxel().map(decimal2);
            (
                format!(
                    "{nx} × {ny} × {nz} · {} × {} × {} mm · {}",
                    t[0], t[1], t[2], v.source_affine
                ),
                theme::TEXTE_SECONDAIRE,
            )
        }
    };
    ui.label(RichText::new(texte).small().color(couleur));
}

/// Position du curseur et valeur de chaque couche à cet endroit (indices de voxel arrondis).
pub fn panneau_curseur(ui: &mut Ui, curseur: &PointMonde, couches: &[(&str, Option<&Arc<VolumeLu>>)]) {
    ui.strong("Curseur");
    let [x, y, z] = curseur.0.map(|v| format!("{v:.1}").replace('.', ","));
    ui.label(RichText::new(format!("{x}  {y}  {z} mm (RAS)")).monospace());
    ui.add_space(6.0);
    egui::Grid::new("valeurs_curseur").num_columns(3).show(ui, |ui| {
        for (nom, volume) in couches {
            let Some(v) = volume else { continue };
            let ijk = v.volume.vers_voxel(curseur.0).map(|c| c.round() as i64);
            let valeur = v
                .volume
                .plus_proche(curseur.0)
                .map_or("hors champ".to_owned(), |x| format!("{x:.1}"));
            ui.label(*nom);
            ui.label(
                RichText::new(format!("{} {} {}", ijk[0], ijk[1], ijk[2]))
                    .monospace()
                    .color(theme::TEXTE_SECONDAIRE),
            );
            ui.label(RichText::new(valeur).monospace());
            ui.end_row();
        }
    });
}

pub fn message_central(ui: &mut Ui, couches: &[(&str, &Statut)]) {
    ui.centered_and_justified(|ui| {
        let texte = if couches.iter().any(|(_, s)| matches!(s, Statut::EnCours)) {
            "Lecture des volumes…".to_owned()
        } else {
            let absents: Vec<&str> = couches
                .iter()
                .filter(|(_, s)| matches!(s, Statut::Absent))
                .map(|(n, _)| *n)
                .collect();
            format!(
                "Rien à afficher : {} absent(s) dans la sortie choisie",
                absents.join(", ")
            )
        };
        ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
    });
}

/// Nombre à deux décimales, virgule décimale.
pub fn decimal2(x: f64) -> String {
    format!("{x:.2}").replace('.', ",")
}

/// Nom court d'une pile : sans le préfixe `sub-X_ses-Y_` ni le suffixe de contraste.
pub fn nom_court<'a>(nom: &'a str, prefixe: &str) -> &'a str {
    let sans = nom
        .strip_prefix(prefixe)
        .and_then(|n| n.strip_prefix('_'))
        .unwrap_or(nom);
    sans.rsplit_once('_').map_or(sans, |(debut, _)| debut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_courts_des_piles() {
        assert_eq!(
            nom_court("sub-01_ses-02_acq-trufiax_run-1_T2w", "sub-01_ses-02"),
            "acq-trufiax_run-1"
        );
        assert_eq!(nom_court("sub-01_T2w", "sub-01"), "T2w");
        assert_eq!(nom_court("autre_T2w", "sub-01"), "autre");
    }
}
