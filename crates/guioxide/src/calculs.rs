//! Calculs d'une séance, montrés dans la barre d'étapes : chaque calcul se lance seul, jusqu'à lui (ce qui manque
//! avant), ou toute la suite ; réglages de la reconstruction (résolution, mouvement, piles utilisées…) ; avancement et
//! temps restant estimés d'après les exécutions précédentes sur cette machine ; journal en tiroir ; arrêt.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use egui::{Color32, RichText, Ui};
use guioxide_bids::{CheminsSession, Entree, Essai, Session, Statut, dossier_essais};
use guioxide_view::theme;
use serde::{Deserialize, Serialize};

use crate::chaine::{self, Chaine, Etape, EtatEtape, Outil};

/// Les étapes de la chaîne, dans l'ordre où elles dépendent les unes des autres.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Calcul {
    Masques,
    Controle,
    Reconstruction,
    Segmentation,
    Surfaces,
    Maillage,
    Simulation,
}

impl Calcul {
    pub const TOUS: [Calcul; 7] = [
        Calcul::Masques,
        Calcul::Controle,
        Calcul::Reconstruction,
        Calcul::Segmentation,
        Calcul::Surfaces,
        Calcul::Maillage,
        Calcul::Simulation,
    ];

    pub fn libelle(self) -> &'static str {
        match self {
            Calcul::Masques => "Masques du cerveau",
            Calcul::Controle => "Contrôle des piles",
            Calcul::Reconstruction => "Reconstruction (SVR)",
            Calcul::Segmentation => "Segmentation",
            Calcul::Surfaces => "Surfaces corticales",
            Calcul::Maillage => "Maillage",
            Calcul::Simulation => "Simulation du plissement",
        }
    }

    /// Nom court, dans la barre d'étapes.
    pub fn court(self) -> &'static str {
        match self {
            Calcul::Masques => "masques",
            Calcul::Controle => "contrôle",
            Calcul::Reconstruction => "SVR",
            Calcul::Segmentation => "segmentation",
            Calcul::Surfaces => "surfaces",
            Calcul::Maillage => "maillage",
            Calcul::Simulation => "simulation",
        }
    }

    fn commande(self) -> &'static str {
        match self {
            Calcul::Masques => "medx fetalbet",
            Calcul::Controle => "medx svr qc",
            Calcul::Reconstruction => "medx svr recon",
            Calcul::Segmentation => "medx bounti",
            Calcul::Surfaces => "surfx run",
            Calcul::Maillage => "gyroxide mesh",
            Calcul::Simulation => "gyroxide run",
        }
    }

    /// Dossier de `derivatives/` où le calcul écrit.
    fn pipeline(self) -> &'static str {
        match self {
            Calcul::Masques => "medx-fetalbet",
            Calcul::Controle | Calcul::Reconstruction => "medx-svr",
            Calcul::Segmentation => "medx-bounti",
            Calcul::Surfaces => "surfx-surfaces",
            Calcul::Maillage | Calcul::Simulation => "gyroxide",
        }
    }

    fn outil(self) -> Outil {
        match self {
            Calcul::Masques | Calcul::Controle | Calcul::Reconstruction | Calcul::Segmentation => Outil::Medx,
            Calcul::Surfaces => Outil::Surfx,
            Calcul::Maillage | Calcul::Simulation => Outil::Gyroxide,
        }
    }

    /// Ce qu'il faut avoir calculé avant.
    fn prealable(self) -> Option<Calcul> {
        match self {
            Calcul::Masques => None,
            Calcul::Controle | Calcul::Reconstruction => Some(Calcul::Masques),
            Calcul::Segmentation => Some(Calcul::Reconstruction),
            Calcul::Surfaces => Some(Calcul::Segmentation),
            Calcul::Maillage => Some(Calcul::Surfaces),
            Calcul::Simulation => Some(Calcul::Maillage),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mouvement {
    S2s,
    S2v,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hemisphere {
    Gauche,
    Droit,
}

/// Réglages des étapes, mémorisés d'une séance à l'autre.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglages {
    /// Côté des voxels du volume reconstruit (mm).
    pub resolution: f64,
    pub mouvement: Mouvement,
    /// Poids de la régularisation.
    pub alpha: f64,
    /// Reconstruction sur le GPU (Metal sur Mac) plutôt que le CPU.
    pub gpu: bool,
    pub hemisphere: Hemisphere,
    pub pas: u32,
    pub selection: BTreeSet<Calcul>,
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages {
            resolution: 0.8,
            mouvement: Mouvement::S2s,
            alpha: 0.05,
            gpu: false,
            hemisphere: Hemisphere::Gauche,
            pas: 2000,
            selection: [Calcul::Masques, Calcul::Controle].into_iter().collect(),
        }
    }
}

/// Durée mémorisée d'une étape : secondes par unité de travail (pile, coupe, pas…).
pub type Durees = BTreeMap<String, f64>;

/// Mesures du 24 novembre 2026 sur un MacBook Pro (Apple Silicon), utilisées tant qu'aucune exécution n'a eu lieu
/// sur cette machine : fetalbet 13 à 24 s par pile ; svr qc 10 ms par coupe ; SVR s2s 8 s par coupe à 0,8 mm ; bounti 40 s ; surfx 80 s ;
/// gyroxide mesh 4 s ; gyroxide run 17 ms par pas.
fn duree_de_reference(cle: &str) -> Option<f64> {
    Some(match cle {
        "masques" => 13.0,
        "controle" => 0.01,
        "svr-s2s" => 8.2,
        "segmentation" => 40.0,
        "surfaces" => 80.0,
        "maillage" => 4.0,
        "simulation" => 0.017,
        _ => return None,
    })
}

/// Une séance telle que les outils la désignent.
#[derive(Clone, Debug, PartialEq)]
pub struct Seance {
    /// Racine BIDS (`--bids`).
    pub racine: PathBuf,
    /// Sans le préfixe `sub-`.
    pub participant: String,
    /// Sans le préfixe `ses-`.
    pub session: Option<String>,
    /// Racine d'étude d'une sortie libre (`--output-dir`), sinon celle de l'étude.
    pub sortie: Option<PathBuf>,
    pub libelle: String,
}

impl Seance {
    fn arguments(&self, sous_commandes: &[&str]) -> Vec<String> {
        let mut a: Vec<String> = sous_commandes.iter().map(|s| s.to_string()).collect();
        a.push("--bids".into());
        a.push(self.racine.display().to_string());
        a.push("--participant".into());
        a.push(self.participant.clone());
        if let Some(s) = &self.session {
            a.push("--session".into());
            a.push(s.clone());
        }
        if let Some(d) = &self.sortie {
            a.push("--output-dir".into());
            a.push(d.display().to_string());
        }
        a
    }
}

/// Ce dont les commandes ont besoin : la séance choisie, telle que les outils et le contrat la désignent.
pub struct Contexte<'a> {
    pub seance: &'a Seance,
    pub session: &'a Session,
    pub chemins: &'a CheminsSession,
}

/// Calculs montrés sous chaque étape de la barre d'étapes.
pub fn calculs_de(etape: guioxide_bids::Etape) -> &'static [Calcul] {
    use guioxide_bids::Etape as E;
    match etape {
        E::Examen => &[Calcul::Masques, Calcul::Controle],
        E::Reconstruction => &[Calcul::Reconstruction, Calcul::Segmentation],
        E::Surfaces => &[Calcul::Surfaces],
        E::Simulation => &[Calcul::Maillage, Calcul::Simulation],
    }
}

/// Chaîne lancée : processus, séance, calcul de chaque étape.
pub struct ChaineLancee {
    pub chaine: Chaine,
    pub seance: Seance,
    calculs: Vec<Calcul>,
    /// Essai : la chaîne écrit dans son dossier ; clos (statut) quand elle finit.
    essai: Option<Essai>,
}

/// Fenêtre « Lancer comme essai » ouverte : calcul, réglages propres à l'essai, étiquette.
struct DemandeEssai {
    calcul: Calcul,
    reglages: Reglages,
    etiquette: String,
    /// Étiquette proposée pour les réglages courants : suivie tant que l'utilisateur ne l'a pas changée.
    proposee: String,
}

/// Piles T2w d'une séance : nombre total, chemins de celles gardées pour la reconstruction, leurs coupes.
struct Piles {
    total: usize,
    utilisees: Vec<PathBuf>,
    coupes: usize,
}

/// État d'un calcul dans la barre d'étapes.
enum EtatCalcul {
    Fait,
    AFaire,
    Attente,
    EnCours { fraction: f32, texte: String },
    Echec(String),
}

/// Calculs de la séance : réglages, chaîne en cours, journal.
#[derive(Default)]
pub struct Calculs {
    pub reglages: Reglages,
    pub durees: Durees,
    /// Piles retirées de la reconstruction, par séance (nom de la pile).
    exclues: BTreeMap<String, BTreeSet<String>>,
    pub chaine: Option<ChaineLancee>,
    /// Étapes dont la durée a déjà été mémorisée, pour la chaîne en cours.
    enregistrees: BTreeSet<usize>,
    erreur: Option<String>,
    /// Nombre de coupes de chaque pile, lu une fois dans l'en-tête.
    coupes: BTreeMap<PathBuf, usize>,
    /// Tiroir du journal ouvert au bas de la fenêtre.
    pub journal: bool,
    /// Étape dont le tiroir montre le journal ; `None` : l'étape en cours (ou la dernière).
    journal_etape: Option<usize>,
    demande_essai: Option<DemandeEssai>,
    /// Essai qui vient de finir et son statut (pris par l'application : liste relue, essai réussi affiché).
    pub essai_clos: Option<(PathBuf, Statut)>,
}

fn cle_seance(seance: &Seance) -> String {
    format!(
        "{}|{}|{:?}",
        seance.racine.display(),
        seance.participant,
        seance.session
    )
}

impl Calculs {
    pub fn en_cours(&self) -> bool {
        self.chaine.as_ref().is_some_and(|c| !c.chaine.finie())
    }

    /// Vrai si une étape s'est terminée depuis le dernier appel : les dérivées sont à relire.
    pub fn a_relire(&self) -> bool {
        self.chaine.as_ref().is_some_and(|c| c.chaine.a_relire())
    }

    /// À chaque image : mémorise la durée des étapes terminées, redessine tant qu'un calcul tourne.
    pub fn actualiser(&mut self, ctx: &egui::Context) {
        self.memoriser_durees();
        self.clore_essai();
        if self.en_cours() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    /// Essai dont la chaîne vient de finir : statut écrit ; échec ou annulation : ses sorties sont retirées.
    fn clore_essai(&mut self) {
        let Some(l) = self.chaine.as_mut().filter(|l| l.chaine.finie()) else {
            return;
        };
        let Some(essai) = l.essai.as_mut().filter(|e| e.statut == Statut::EnCours) else {
            return;
        };
        let statut = match l.chaine.etats().first() {
            Some(EtatEtape::Terminee(_)) => Statut::Reussi,
            Some(EtatEtape::Annulee) => Statut::Annule,
            _ => Statut::Echec,
        };
        if let Err(e) = essai.clore(statut) {
            self.erreur = Some(format!("essai : {e}"));
        }
        self.essai_clos = Some((essai.dossier.clone(), statut));
    }

    fn memoriser_durees(&mut self) {
        let Some(c) = &self.chaine else { return };
        for (i, etat) in c.chaine.etats().iter().enumerate() {
            if let EtatEtape::Terminee(d) = etat
                && self.enregistrees.insert(i)
            {
                let e = &c.chaine.etapes[i];
                self.durees.insert(e.cle.clone(), d.as_secs_f64() / e.unites.max(1e-9));
            }
        }
    }

    fn piles(&mut self, cx: &Contexte) -> Piles {
        let exclues = self.exclues.get(&cle_seance(cx.seance));
        let t2w: Vec<&guioxide_bids::Pile> = cx.session.piles.iter().filter(|p| p.contraste == "T2w").collect();
        let utilisees: Vec<PathBuf> = t2w
            .iter()
            .filter(|p| exclues.is_none_or(|e| !e.contains(&p.nom)))
            .map(|p| p.chemin.clone())
            .collect();
        let cache = &mut self.coupes;
        let coupes = utilisees
            .iter()
            .map(|p| {
                *cache
                    .entry(p.clone())
                    .or_insert_with(|| guioxide_data::lire_geometrie(p).map_or(0, |(d, _)| d[2]))
            })
            .sum();
        Piles {
            total: t2w.len(),
            utilisees,
            coupes,
        }
    }

    /// Durée estimée d'un calcul pour la séance.
    fn estimation(&self, c: Calcul, piles: &Piles) -> Option<Duration> {
        let (cle, unites) = travail(c, &self.reglages, piles.total, piles.coupes);
        self_estimation(&self.durees, &cle, unites)
    }

    /// État d'un calcul : celui de la chaîne lancée sur cette séance s'il en fait partie (et n'y a pas réussi), sinon
    /// la présence de ses sorties.
    fn etat(&self, c: Calcul, cx: &Contexte) -> EtatCalcul {
        if let Some(l) = self.chaine.as_ref().filter(|l| l.seance == *cx.seance)
            && let Some(i) = l.calculs.iter().rposition(|x| *x == c)
        {
            match &l.chaine.etats()[i] {
                EtatEtape::Attente => return EtatCalcul::Attente,
                EtatEtape::EnCours => {
                    let (fraction, texte, _) = avancement(&l.chaine, i, true);
                    return EtatCalcul::EnCours { fraction, texte };
                }
                EtatEtape::Echec(e) => return EtatCalcul::Echec(e.clone()),
                EtatEtape::Terminee(_) | EtatEtape::Annulee => {}
            }
        }
        if deja_fait(c, cx.chemins, cx.session, self.reglages.hemisphere) {
            EtatCalcul::Fait
        } else {
            EtatCalcul::AFaire
        }
    }

    /// Calculs qui manquent, dans l'ordre, jusqu'à `fin` comprise (tous si `None`) ; `fin` y est toujours.
    fn manquants(&self, cx: &Contexte, fin: Option<Calcul>) -> Vec<Calcul> {
        Calcul::TOUS
            .into_iter()
            .filter(|c| fin.is_none_or(|f| *c <= f))
            .filter(|c| Some(*c) == fin || !deja_fait(*c, cx.chemins, cx.session, self.reglages.hemisphere))
            .collect()
    }

    fn lancer_pour(&mut self, ctx: &egui::Context, cx: &Contexte, calculs: &[Calcul]) {
        let piles = self.piles(cx);
        let resultat = self.lancer(
            ctx,
            cx.seance,
            cx.chemins,
            calculs,
            &piles.utilisees,
            piles.total,
            piles.coupes,
        );
        self.erreur = resultat.err();
    }

    /// Pastille d'un calcul dans la barre d'étapes : état, avancement ; un clic ouvre le menu (lancer, lancer jusqu'ici,
    /// journal).
    pub fn pastille(&mut self, ui: &mut Ui, c: Calcul, cx: &Contexte) {
        let etat = self.etat(c, cx);
        let (signe, couleur) = match &etat {
            EtatCalcul::Fait => ("✓", theme::TERMINE),
            EtatCalcul::AFaire => ("○", theme::TEXTE_SECONDAIRE),
            EtatCalcul::Attente => ("·", theme::TEXTE_SECONDAIRE),
            EtatCalcul::EnCours { .. } => ("▶", theme::ACCENT),
            EtatCalcul::Echec(_) => ("✗", theme::ERREUR),
        };
        let mut texte = format!("{signe} {}", c.court());
        if let EtatCalcul::EnCours { texte: t, .. } = &etat {
            texte = format!("{texte} · {t}");
        }
        let bouton = egui::Button::new(RichText::new(texte).size(12.5).color(couleur))
            .small()
            .fill(Color32::TRANSPARENT)
            .stroke(egui::Stroke::new(1.0, theme::BORDURE))
            .corner_radius(10);
        let reponse = ui.add(bouton);
        if let EtatCalcul::EnCours { fraction, .. } = &etat {
            let r = reponse.rect.shrink2(egui::vec2(8.0, 0.0));
            let y = r.bottom() - 2.0;
            let peintre = ui.painter();
            peintre.line_segment(
                [egui::pos2(r.left(), y), egui::pos2(r.right(), y)],
                egui::Stroke::new(2.0, theme::BORDURE),
            );
            peintre.line_segment(
                [egui::pos2(r.left(), y), egui::pos2(r.left() + r.width() * fraction, y)],
                egui::Stroke::new(2.0, theme::ACCENT),
            );
        }
        let piles = self.piles(cx);
        let occupe = self.en_cours();
        let mut lancer: Option<Vec<Calcul>> = None;
        let mut ouvrir_essai = false;
        egui::Popup::menu(&reponse)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(320.0)
            .show(|ui| {
                ui.label(RichText::new(c.libelle()).strong());
                ui.label(
                    RichText::new(c.commande())
                        .monospace()
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                let etat_texte = match &etat {
                    EtatCalcul::Fait => "sorties présentes".to_owned(),
                    EtatCalcul::AFaire => "pas encore calculé".to_owned(),
                    EtatCalcul::Attente => "en attente dans la chaîne".to_owned(),
                    EtatCalcul::EnCours { texte, .. } => format!("en cours : {texte}"),
                    EtatCalcul::Echec(e) => format!("échec : {e}"),
                };
                ui.label(RichText::new(etat_texte).color(couleur));
                if let Some(d) = self.estimation(c, &piles) {
                    ui.label(
                        RichText::new(format!("durée estimée ≈ {}", duree_lisible(d))).color(theme::TEXTE_SECONDAIRE),
                    );
                }
                ui.separator();
                let verbe = if matches!(etat, EtatCalcul::Fait) {
                    "Relancer"
                } else {
                    "Lancer"
                };
                let manque = c
                    .prealable()
                    .filter(|p| !deja_fait(*p, cx.chemins, cx.session, self.reglages.hemisphere));
                if let Some(p) = manque {
                    ui.label(
                        RichText::new(format!("Il manque d'abord « {} ».", p.libelle().to_lowercase()))
                            .color(theme::ACCENT),
                    );
                }
                let seul = ui.add_enabled(
                    !occupe && manque.is_none(),
                    egui::Button::new(format!("{verbe} {}", c.court())),
                );
                if seul.clicked() {
                    lancer = Some(vec![c]);
                }
                let jusqu_ici = self.manquants(cx, Some(c));
                if jusqu_ici.len() > 1 {
                    let duree: Option<Duration> = jusqu_ici.iter().map(|x| self.estimation(*x, &piles)).sum();
                    let texte = format!(
                        "Lancer jusqu'ici ({} étapes{})",
                        jusqu_ici.len(),
                        duree.map_or(String::new(), |d| format!(", ≈ {}", duree_lisible(d)))
                    );
                    let noms: Vec<&str> = jusqu_ici.iter().map(|x| x.court()).collect();
                    if ui
                        .add_enabled(!occupe, egui::Button::new(texte))
                        .on_hover_text(noms.join(" → "))
                        .clicked()
                    {
                        lancer = Some(jusqu_ici);
                    }
                }
                if !cx.chemins.est_libre()
                    && ui
                        .add_enabled(!occupe && manque.is_none(), egui::Button::new("Lancer comme essai…"))
                        .on_hover_text(
                            "dans un dossier à part, avec d'autres réglages ou les entrées affichées ; l'étude n'est pas modifiée",
                        )
                        .clicked()
                {
                    ouvrir_essai = true;
                }
                if occupe {
                    ui.label(
                        RichText::new("un calcul est en cours")
                            .small()
                            .color(theme::TEXTE_SECONDAIRE),
                    );
                }
                if let Some(l) = self.chaine.as_ref().filter(|l| l.seance == *cx.seance)
                    && let Some(i) = l.calculs.iter().rposition(|x| *x == c)
                    && !matches!(l.chaine.etats()[i], EtatEtape::Attente | EtatEtape::Annulee)
                    && ui.button("Voir le journal").clicked()
                {
                    self.journal = true;
                    self.journal_etape = Some(i);
                }
            });
        if let Some(calculs) = lancer {
            egui::Popup::close_all(ui.ctx());
            self.lancer_pour(ui.ctx(), cx, &calculs);
        }
        if ouvrir_essai {
            egui::Popup::close_all(ui.ctx());
            let reglages = self.reglages.clone();
            let proposee = etiquette_par_defaut(c, &reglages);
            self.demande_essai = Some(DemandeEssai {
                calcul: c,
                etiquette: proposee.clone(),
                proposee,
                reglages,
            });
        }
    }

    /// Fenêtre « Lancer comme essai » : réglages de l'essai, entrées (celles affichées), étiquette.
    pub fn fenetre_essai(&mut self, ctx: &egui::Context, cx: &Contexte) {
        let Some((c, hemi)) = self.demande_essai.as_ref().map(|d| (d.calcul, d.reglages.hemisphere)) else {
            return;
        };
        let mut ouverte = true;
        let mut lancer = false;
        let mut annuler = false;
        let piles = self.piles(cx);
        let entrees = entrees_essai(c, cx.chemins, cx.session, &piles.utilisees, hemi);
        let occupe = self.en_cours();
        egui::Window::new(format!("Lancer comme essai · {}", c.libelle()))
            .open(&mut ouverte)
            .collapsible(false)
            .resizable(true)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .default_width(560.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(format!("{} --output-dir <essai>", c.commande()))
                        .monospace()
                        .small()
                        .color(theme::TEXTE_SECONDAIRE),
                );
                ui.label(
                    RichText::new(
                        "L'essai s'écrit dans derivatives/guioxide/…/essais/ : les dérivées de l'étude ne sont pas modifiées.",
                    )
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
                );
                theme::titre_section(ui, "Entrées");
                if entrees.is_empty() {
                    ui.label(RichText::new("les piles de la séance").color(theme::TEXTE_SECONDAIRE));
                } else {
                    egui::Grid::new("entrees_essai").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                        for e in &entrees {
                            let nom = e.source.file_name().unwrap_or_default().to_string_lossy();
                            ui.label(RichText::new(nom).monospace())
                                .on_hover_text(e.source.display().to_string());
                            let origine = cx.chemins.origine(&e.source, "étude");
                            let texte = if e.copier { format!("{origine} · copié") } else { origine.to_owned() };
                            ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
                            ui.end_row();
                        }
                    });
                }
                ui.label(
                    RichText::new(
                        "Ce sont les fichiers affichés : choisir un autre essai ou un fichier ajouté pour en changer.",
                    )
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
                );
                // Les réglages de l'essai, avec l'interface de ceux de l'étude.
                if let Some(d) = self.demande_essai.as_mut() {
                    std::mem::swap(&mut self.reglages, &mut d.reglages);
                }
                ui.push_id("reglages_essai", |ui| self.reglages_ui(ui, cx));
                let d = self.demande_essai.as_mut().expect("demande ouverte");
                std::mem::swap(&mut self.reglages, &mut d.reglages);
                let proposee = etiquette_par_defaut(c, &d.reglages);
                if d.etiquette == d.proposee {
                    d.etiquette.clone_from(&proposee);
                }
                d.proposee = proposee;
                theme::titre_section(ui, "Étiquette");
                ui.add(egui::TextEdit::singleline(&mut d.etiquette).desired_width(f32::INFINITY));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let bouton = egui::Button::new(RichText::new("Lancer l'essai").strong()).fill(theme::ACCENT_DOUX);
                    if ui.add_enabled(!occupe, bouton).clicked() {
                        lancer = true;
                    }
                    if ui.button("Annuler").clicked() {
                        annuler = true;
                    }
                    if occupe {
                        ui.label(RichText::new("un calcul est en cours").color(theme::TEXTE_SECONDAIRE));
                    }
                });
            });
        if lancer && let Some(d) = self.demande_essai.take() {
            let r = self.lancer_essai(ctx, cx, d.calcul, &d.etiquette, d.reglages, &chaine::trouver);
            self.erreur = r.err();
        } else if annuler || !ouverte {
            self.demande_essai = None;
        }
    }

    /// Lance `c` comme essai : dossier daté, entrées affichées liées (ou copiées), outil avec `--output-dir <essai>`,
    /// commande, version et journal dans l'essai. `trouver` trouve le programme de chaque outil.
    fn lancer_essai(
        &mut self,
        ctx: &egui::Context,
        cx: &Contexte,
        c: Calcul,
        etiquette: &str,
        reglages: Reglages,
        trouver: &dyn Fn(Outil) -> Option<PathBuf>,
    ) -> Result<(), String> {
        if self.en_cours() {
            return Err("un calcul est en cours".into());
        }
        if let Some(p) = c
            .prealable()
            .filter(|p| !deja_fait(*p, cx.chemins, cx.session, reglages.hemisphere))
        {
            return Err(format!("il manque d'abord « {} »", p.libelle().to_lowercase()));
        }
        let piles = self.piles(cx);
        let entrees = entrees_essai(c, cx.chemins, cx.session, &piles.utilisees, reglages.hemisphere);
        let essais = dossier_essais(&cx.chemins.racine_guioxide(), cx.chemins.dossier_session());
        let mut essai = Essai::preparer(&essais, c.court(), etiquette, &entrees).map_err(|e| e.to_string())?;
        let mut seance = cx.seance.clone();
        seance.sortie = Some(essai.dossier.clone());
        seance.libelle = format!("{} · essai « {} »", seance.libelle, essai.etiquette);
        let reglages_etude = std::mem::replace(&mut self.reglages, reglages);
        let etapes = self.etapes(&seance, &[c], &piles.utilisees, piles.total, piles.coupes, trouver);
        self.reglages = reglages_etude;
        let mut etapes = match etapes {
            Ok(e) => e,
            Err(e) => {
                let _ = essai.clore(Statut::Echec);
                return Err(e);
            }
        };
        etapes[0].journal = Some(essai.journal());
        let version = version_de(&etapes[0].programme);
        essai
            .ecrire_commande(&etapes[0].ligne_de_commande(), &version)
            .map_err(|e| e.to_string())?;
        let chaine = match Chaine::lancer(ctx, etapes, essai.dossier.clone()) {
            Ok(ch) => ch,
            Err(e) => {
                let _ = essai.clore(Statut::Echec);
                return Err(e);
            }
        };
        self.chaine = Some(ChaineLancee {
            chaine,
            seance,
            calculs: vec![c],
            essai: Some(essai),
        });
        self.enregistrees.clear();
        self.journal_etape = None;
        Ok(())
    }

    /// Boutons de droite de la barre d'étapes : réglages, lancer la suite ou arrêter.
    pub fn commandes(&mut self, ui: &mut Ui, cx: &Contexte) {
        if let Some(l) = self.chaine.as_ref().filter(|l| !l.chaine.finie()) {
            let arreter = egui::Button::new(RichText::new("Arrêter").strong()).fill(theme::ERREUR.gamma_multiply(0.25));
            if ui
                .add(arreter)
                .on_hover_text(format!("arrêter les calculs de {}", l.seance.libelle))
                .clicked()
            {
                l.chaine.annuler();
            }
        } else {
            let suite = self.manquants(cx, None);
            let piles = self.piles(cx);
            let duree: Option<Duration> = suite.iter().map(|c| self.estimation(*c, &piles)).sum();
            let texte = match (suite.len(), duree) {
                (0, _) => "Tout est calculé".to_owned(),
                (n, Some(d)) => format!("Lancer la suite · {n} · ≈ {}", duree_lisible(d)),
                (n, None) => format!("Lancer la suite · {n}"),
            };
            let bouton = egui::Button::new(RichText::new(texte).strong()).fill(theme::ACCENT_DOUX);
            let noms: Vec<&str> = suite.iter().map(|c| c.court()).collect();
            if ui
                .add_enabled(!suite.is_empty(), bouton)
                .on_hover_text(format!("calculs qui manquent, dans l'ordre : {}", noms.join(" → ")))
                .clicked()
            {
                self.lancer_pour(ui.ctx(), cx, &suite);
            }
        }
        let reglages = ui.button("Réglages");
        egui::Popup::menu(&reglages)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(440.0)
            .show(|ui| self.reglages_ui(ui, cx));
    }

    /// Réglages des calculs : reconstruction, piles utilisées, simulation.
    fn reglages_ui(&mut self, ui: &mut Ui, cx: &Contexte) {
        let piles: Vec<&guioxide_bids::Pile> = cx.session.piles.iter().filter(|p| p.contraste == "T2w").collect();
        let comptes = self.piles(cx);
        let exclues = self.exclues.entry(cle_seance(cx.seance)).or_default();
        let r = &mut self.reglages;
        theme::titre_section(ui, "Reconstruction");
        egui::Grid::new("reglages_svr")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label("Résolution");
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut r.resolution)
                            .range(0.3..=2.0)
                            .speed(0.01)
                            .max_decimals(2)
                            .suffix(" mm"),
                    );
                    for v in [0.5, 0.8, 1.0] {
                        if ui
                            .selectable_label((r.resolution - v).abs() < 1e-9, format!("{v}").replace('.', ","))
                            .clicked()
                        {
                            r.resolution = v;
                        }
                    }
                });
                ui.end_row();
                ui.label("Mouvement");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut r.mouvement, Mouvement::S2s, "coupe-coupe");
                    ui.radio_value(&mut r.mouvement, Mouvement::S2v, "coupe-volume (plus long)");
                });
                ui.end_row();
                ui.label("Régularisation");
                ui.add(
                    egui::DragValue::new(&mut r.alpha)
                        .range(0.0..=1.0)
                        .speed(0.005)
                        .max_decimals(3),
                );
                ui.end_row();
                ui.label("Calcul");
                ui.horizontal(|ui| {
                    ui.radio_value(&mut r.gpu, false, "CPU");
                    ui.radio_value(&mut r.gpu, true, "GPU (Metal)")
                        .on_hover_text("medx : le chemin GPU de la SVR est aujourd'hui souvent plus lent que le CPU");
                });
                ui.end_row();
            });
        theme::titre_section(
            ui,
            &format!(
                "Piles utilisées · {} sur {} · {} coupes",
                comptes.utilisees.len(),
                comptes.total,
                comptes.coupes
            ),
        );
        for p in &piles {
            let mut garder = !exclues.contains(&p.nom);
            let nom = crate::etapes::nom_court(&p.nom, cx.chemins.prefixe()).to_owned();
            if ui.checkbox(&mut garder, RichText::new(nom).monospace()).changed() {
                if garder {
                    exclues.remove(&p.nom);
                } else {
                    exclues.insert(p.nom.clone());
                }
            }
        }
        if comptes.utilisees.len() < 2 {
            ui.label(RichText::new("deux piles au moins").color(theme::ERREUR));
        }
        theme::titre_section(ui, "Simulation");
        ui.horizontal(|ui| {
            ui.label("Hémisphère");
            ui.radio_value(&mut r.hemisphere, Hemisphere::Gauche, "gauche");
            ui.radio_value(&mut r.hemisphere, Hemisphere::Droit, "droit");
            ui.separator();
            ui.add(egui::DragValue::new(&mut r.pas).range(10..=100_000).suffix(" pas"));
        });
    }

    /// Barre de pied : calcul en cours et temps restant, ou bilan de la dernière chaîne ; bouton du journal.
    pub fn pied(&mut self, ui: &mut Ui) {
        if let Some(e) = &self.erreur {
            ui.separator();
            ui.label(RichText::new(format!("⚠ {e}")).color(theme::ERREUR));
        }
        let Some(l) = &self.chaine else { return };
        ui.separator();
        let etats = l.chaine.etats();
        if let Some(i) = l.chaine.courante().filter(|_| !l.chaine.finie()) {
            let (fraction, texte, indefini) = avancement(&l.chaine, i, false);
            ui.label(RichText::new(format!("▶ {}", l.chaine.etapes[i].nom)).color(theme::ACCENT));
            ui.add(
                egui::ProgressBar::new(fraction)
                    .desired_width(140.0)
                    .desired_height(6.0)
                    .fill(theme::ACCENT)
                    .animate(indefini),
            );
            ui.label(RichText::new(texte).color(theme::TEXTE_SECONDAIRE));
        } else if let Some((i, EtatEtape::Echec(e))) =
            etats.iter().enumerate().find(|(_, e)| matches!(e, EtatEtape::Echec(_)))
        {
            ui.label(RichText::new(format!("✗ {} : {e}", l.chaine.etapes[i].nom)).color(theme::ERREUR));
        } else if etats.iter().any(|e| matches!(e, EtatEtape::Annulee)) {
            ui.label(RichText::new("calculs arrêtés").color(theme::TEXTE_SECONDAIRE));
        } else {
            ui.label(
                RichText::new(format!(
                    "✓ calculs finis en {} · {}",
                    duree_lisible(l.chaine.debut.elapsed()),
                    l.seance.libelle
                ))
                .color(theme::TERMINE),
            );
        }
        let texte = if self.journal { "Journal ▾" } else { "Journal ▴" };
        if ui.small_button(texte).on_hover_text("sortie des outils").clicked() {
            self.journal = !self.journal;
        }
    }

    /// Tiroir du journal : étapes de la chaîne (un clic montre son journal), fin du journal choisi.
    pub fn tiroir(&mut self, ui: &mut Ui) {
        let Some(l) = &self.chaine else {
            ui.label(RichText::new("aucun calcul lancé").color(theme::TEXTE_SECONDAIRE));
            return;
        };
        let etats = l.chaine.etats();
        let courante = l.chaine.courante().unwrap_or(etats.len().saturating_sub(1));
        let montree = self.journal_etape.filter(|i| *i < etats.len()).unwrap_or(courante);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&l.seance.libelle).strong());
            for (i, (etape, etat)) in l.chaine.etapes.iter().zip(&etats).enumerate() {
                let (signe, couleur) = match etat {
                    EtatEtape::Attente => ("·", theme::TEXTE_SECONDAIRE),
                    EtatEtape::EnCours => ("▶", theme::ACCENT),
                    EtatEtape::Terminee(_) => ("✓", theme::TERMINE),
                    EtatEtape::Echec(_) => ("✗", theme::ERREUR),
                    EtatEtape::Annulee => ("–", theme::TEXTE_SECONDAIRE),
                };
                let duree = match etat {
                    EtatEtape::Terminee(d) => format!(" {}", duree_lisible(*d)),
                    _ => String::new(),
                };
                let texte = RichText::new(format!("{signe} {}{duree}", etape.nom)).color(couleur);
                if ui
                    .selectable_label(i == montree, texte)
                    .on_hover_text(etape.ligne_de_commande())
                    .clicked()
                {
                    self.journal_etape = Some(i);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Fermer").clicked() {
                    self.journal = false;
                }
                if ui.small_button("Dossier des journaux").clicked() {
                    let _ = std::process::Command::new("open").arg(&l.chaine.journaux).spawn();
                }
            });
        });
        ui.separator();
        let fin = chaine::fin_du_journal(&l.chaine.journal(montree), 400);
        let fin = if matches!(etats[montree], EtatEtape::EnCours) && fin.lines().count() <= 2 {
            format!("{fin}\n(l'outil n'écrit rien pendant le calcul : avancement estimé d'après les durées passées)")
        } else {
            fin
        };
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(RichText::new(fin).monospace().size(11.5));
            });
    }

    /// Étapes de `calculs` pour la séance, avec les réglages courants.
    fn etapes(
        &self,
        seance: &Seance,
        calculs: &[Calcul],
        piles: &[PathBuf],
        total_piles: usize,
        coupes: usize,
        trouver: &dyn Fn(Outil) -> Option<PathBuf>,
    ) -> Result<Vec<Etape>, String> {
        let piles_toutes = piles.len() == total_piles;
        let r = &self.reglages;
        if calculs
            .iter()
            .any(|c| matches!(c, Calcul::Controle | Calcul::Reconstruction))
            && piles.len() < 2
        {
            return Err("deux piles au moins pour le contrôle et la reconstruction".into());
        }
        let mut etapes = Vec::new();
        for &c in calculs {
            let programme = trouver(c.outil()).ok_or(format!(
                "{} introuvable (PATH, ~/.cargo/bin, ~/Exp/oxide/…/target/release)",
                c.outil().binaire()
            ))?;
            let restreindre = |mut a: Vec<String>| {
                if !piles_toutes {
                    a.push("--input".into());
                    a.extend(piles.iter().map(|p| p.display().to_string()));
                }
                a
            };
            let hemi = match r.hemisphere {
                Hemisphere::Gauche => "L",
                Hemisphere::Droit => "R",
            };
            let arguments = match c {
                Calcul::Masques => seance.arguments(&["fetalbet"]),
                Calcul::Controle => restreindre(seance.arguments(&["svr", "qc"])),
                Calcul::Reconstruction => {
                    let mut a = restreindre(seance.arguments(&["svr", "recon"]));
                    let mouvement = match r.mouvement {
                        Mouvement::S2s => "s2s",
                        Mouvement::S2v => "s2v",
                    };
                    a.extend([
                        "--motion".into(),
                        mouvement.into(),
                        "--resolution-mm".into(),
                        format!("{}", r.resolution),
                        "--alpha".into(),
                        format!("{}", r.alpha),
                        "--device".into(),
                        if r.gpu { "wgpu" } else { "cpu" }.into(),
                    ]);
                    a
                }
                Calcul::Segmentation => seance.arguments(&["bounti"]),
                Calcul::Surfaces => seance.arguments(&["run"]),
                Calcul::Maillage => {
                    let mut a = seance.arguments(&["mesh"]);
                    a.extend(["--hemi".into(), hemi.into()]);
                    let tetgen = chaine::trouver_tetgen()
                        .ok_or("TetGen introuvable (gyroxide mesh) : GYROXIDE_TETGEN ou ~/.local/bin")?;
                    a.extend(["--tetgen".into(), tetgen.display().to_string()]);
                    a
                }
                Calcul::Simulation => {
                    let mut a = seance.arguments(&["run"]);
                    a.extend(
                        [
                            "--label",
                            &label_simulation(hemi),
                            "--hemi",
                            hemi,
                            "--steps",
                            &r.pas.to_string(),
                            "--uniform-growth",
                            "--no-midplane",
                        ]
                        .map(str::to_owned),
                    );
                    a
                }
            };
            let mut etape = Etape::new(c.commande(), &programme, arguments);
            let (cle, unites) = travail(c, r, total_piles, coupes);
            etape.prevue = self_estimation(&self.durees, &cle, unites);
            (etape.cle, etape.unites) = (cle, unites);
            if c == Calcul::Simulation {
                etape.pas = Some(r.pas as u64);
            }
            etapes.push(etape);
        }
        Ok(etapes)
    }

    #[allow(clippy::too_many_arguments)]
    fn lancer(
        &mut self,
        ctx: &egui::Context,
        seance: &Seance,
        chemins: &CheminsSession,
        calculs: &[Calcul],
        piles: &[PathBuf],
        total_piles: usize,
        coupes: usize,
    ) -> Result<(), String> {
        let etapes = self.etapes(seance, calculs, piles, total_piles, coupes, &chaine::trouver)?;
        let journaux = chemins.racine_guioxide().join("journaux");
        let chaine = Chaine::lancer(ctx, etapes, journaux)?;
        self.chaine = Some(ChaineLancee {
            chaine,
            seance: seance.clone(),
            calculs: calculs.to_vec(),
            essai: None,
        });
        self.enregistrees.clear();
        self.journal_etape = None;
        Ok(())
    }
}

/// Avancement de l'étape `i` en cours : fraction, texte (court pour la barre d'étapes), et vrai si l'avancement est
/// inconnu. Pas lus dans le journal si l'outil les écrit, sinon temps écoulé rapporté à la durée prévue.
fn avancement(chaine: &Chaine, i: usize, court: bool) -> (f32, String, bool) {
    let etape = &chaine.etapes[i];
    let ecoule = chaine.duree_etape_courante();
    let pas = etape
        .pas
        .and_then(|total| Some((chaine::pas_atteint(&chaine.journal(i))?, total)));
    match (pas, etape.prevue) {
        (Some((n, total)), _) => {
            let f = n as f32 / total.max(1) as f32;
            let reste = (n > 0).then(|| duree_lisible(ecoule.mul_f32((1.0 - f) / f.max(1e-6))));
            let texte = match (court, reste) {
                (true, Some(r)) => format!("{} % · {r}", (f * 100.0) as u32),
                (true, None) => format!("{} %", (f * 100.0) as u32),
                (false, Some(r)) => format!("pas {n} / {total} · reste ≈ {r}"),
                (false, None) => format!("pas {n} / {total}"),
            };
            (f, texte, false)
        }
        (None, Some(prevue)) => {
            let f = (ecoule.as_secs_f32() / prevue.as_secs_f32().max(1.0)).min(0.99);
            let reste = prevue.saturating_sub(ecoule);
            let texte = match (court, ecoule > prevue) {
                (true, false) => format!("{} % · {}", (f * 100.0) as u32, duree_lisible(reste)),
                (true, true) => format!("{} (prévu {})", duree_lisible(ecoule), duree_lisible(prevue)),
                (false, false) => format!("{} · reste ≈ {}", duree_lisible(ecoule), duree_lisible(reste)),
                (false, true) => format!(
                    "{} · plus long que prévu ({})",
                    duree_lisible(ecoule),
                    duree_lisible(prevue)
                ),
            };
            (f, texte, false)
        }
        (None, None) => (0.0, duree_lisible(ecoule), true),
    }
}

/// Clé des durées et quantité de travail d'une étape : `piles` compte toutes les piles T2w de la séance (fetalbet
/// les traite toutes), `coupes` celles des piles utilisées par le SVR.
fn travail(c: Calcul, r: &Reglages, piles: usize, coupes: usize) -> (String, f64) {
    match c {
        Calcul::Masques => ("masques".into(), piles as f64),
        Calcul::Controle => ("controle".into(), coupes as f64),
        Calcul::Reconstruction => {
            let mode = match r.mouvement {
                Mouvement::S2s => "s2s",
                Mouvement::S2v => "s2v",
            };
            let materiel = if r.gpu { "-gpu" } else { "" };
            // Le coût croît avec le nombre de voxels du volume : (0,8 / résolution)³ à nombre de coupes égal.
            let voxels = (0.8 / r.resolution.max(0.1)).powi(3);
            (format!("svr-{mode}{materiel}"), coupes as f64 * voxels)
        }
        Calcul::Segmentation => ("segmentation".into(), 1.0),
        Calcul::Surfaces => ("surfaces".into(), 1.0),
        Calcul::Maillage => ("maillage".into(), 1.0),
        Calcul::Simulation => ("simulation".into(), r.pas as f64),
    }
}

/// Durée prévue : mesure de cette machine, sinon mesure de référence.
fn self_estimation(durees: &Durees, cle: &str, unites: f64) -> Option<Duration> {
    let par_unite = durees.get(cle).copied().or_else(|| duree_de_reference(cle))?;
    Some(Duration::from_secs_f64(par_unite * unites))
}

/// `45 s`, `3 min`, `1 h 05`.
pub fn duree_lisible(d: Duration) -> String {
    let s = d.as_secs();
    if s < 90 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min", (s + 30) / 60)
    } else {
        format!("{} h {:02}", s / 3600, (s % 3600) / 60)
    }
}

/// Vrai si les sorties de l'étape existent déjà.
fn deja_fait(c: Calcul, chemins: &CheminsSession, session: &Session, hemi: Hemisphere) -> bool {
    let h = match hemi {
        Hemisphere::Gauche => "L",
        Hemisphere::Droit => "R",
    };
    match c {
        Calcul::Masques => {
            let t2w: Vec<_> = session.piles.iter().filter(|p| p.contraste == "T2w").collect();
            !t2w.is_empty() && t2w.iter().all(|p| chemins.masque(p).exists())
        }
        Calcul::Controle => chemins.qualite_acquisition().exists(),
        Calcul::Reconstruction => chemins.svr().exists(),
        Calcul::Segmentation => chemins.segmentation().exists(),
        Calcul::Surfaces => chemins.surface("pial", Some(h)).exists(),
        Calcul::Maillage => chemins.maillage(h).exists(),
        Calcul::Simulation => simulation_faite(&chemins.simulations(), h),
    }
}

/// Label du run de simulation lancé d'ici : un par hémisphère (`guioxideL`, `guioxideR`). Le dossier
/// `run-<label>` de gyroxide ne porte pas l'hémisphère : avec un label commun, le second hémisphère écrasait
/// `status.json` et `sequence.tsv` du premier.
fn label_simulation(hemi: &str) -> String {
    format!("guioxide{hemi}")
}

/// Vrai si la simulation de cet hémisphère est finie : `status.json` du run à l'état `done` (un fichier présent
/// ne suffit pas : il reste `running` ou `failed` après un arrêt ou un échec). L'ancien dossier commun
/// `run-guioxide` compte encore s'il est fini et contient des surfaces de cet hémisphère.
fn simulation_faite(simulations: &Path, hemi: &str) -> bool {
    let fini = |run: &Path| {
        guioxide_data::lire_etat_run(&run.join("status.json")).is_ok_and(|s| s.state == guioxide_data::State::Done)
    };
    let ancien = simulations.join("run-guioxide");
    let marque = format!("_hemi-{hemi}_");
    fini(&simulations.join(format!("run-{}", label_simulation(hemi))))
        || (fini(&ancien)
            && std::fs::read_dir(&ancien)
                .is_ok_and(|d| d.flatten().any(|e| e.file_name().to_string_lossy().contains(&marque))))
}

fn code_hemi(h: Hemisphere) -> &'static str {
    match h {
        Hemisphere::Gauche => "L",
        Hemisphere::Droit => "R",
    }
}

/// Étiquette proposée pour un essai : le calcul et ce qui le distingue.
fn etiquette_par_defaut(c: Calcul, r: &Reglages) -> String {
    match c {
        Calcul::Reconstruction => {
            let m = match r.mouvement {
                Mouvement::S2s => "s2s",
                Mouvement::S2v => "s2v",
            };
            format!("SVR {m} {} mm α {}", r.resolution, r.alpha).replace('.', ",")
        }
        Calcul::Maillage | Calcul::Surfaces => format!("{} {}", c.court(), code_hemi(r.hemisphere)),
        Calcul::Simulation => format!("{} {} {} pas", c.court(), code_hemi(r.hemisphere), r.pas),
        _ => c.court().to_owned(),
    }
}

/// Entrées d'un essai de `c` : les fichiers affichés (étude, essai choisi ou fichiers ajoutés) des calculs dont il
/// dépend, placés sous leur nom du contrat dans les dérivées de l'essai. Une entrée du dossier où l'outil écrit est
/// copiée (un lien serait écrit au travers, dans l'étude).
pub fn entrees_essai(
    c: Calcul,
    chemins: &CheminsSession,
    session: &Session,
    piles: &[PathBuf],
    hemi: Hemisphere,
) -> Vec<Entree> {
    let contrat = chemins.contrat();
    let propre = contrat.derivees().join(c.pipeline());
    let mut v = Vec::new();
    let mut ajouter = |source: PathBuf, place: PathBuf| {
        if !source.exists() {
            return;
        }
        let Ok(relatif) = place.strip_prefix(contrat.derivees()) else {
            return;
        };
        v.push(Entree {
            source,
            relatif: relatif.to_path_buf(),
            copier: place.starts_with(&propre),
        });
    };
    let h = code_hemi(hemi);
    let volume = |ajouter: &mut dyn FnMut(PathBuf, PathBuf)| {
        ajouter(chemins.svr(), contrat.svr());
        ajouter(chemins.parametres_svr(), contrat.parametres_svr());
    };
    match c {
        Calcul::Masques => {}
        Calcul::Controle | Calcul::Reconstruction => {
            for p in session.piles.iter().filter(|p| piles.contains(&p.chemin)) {
                ajouter(chemins.masque(p), contrat.masque(p));
            }
        }
        Calcul::Segmentation => volume(&mut ajouter),
        Calcul::Surfaces => {
            volume(&mut ajouter);
            ajouter(chemins.segmentation(), contrat.segmentation());
            ajouter(chemins.etiquettes(), contrat.etiquettes());
        }
        Calcul::Maillage | Calcul::Simulation => {
            for nom in ["white", "pial"] {
                ajouter(chemins.surface(nom, Some(h)), contrat.surface(nom, Some(h)));
            }
            if c == Calcul::Simulation {
                ajouter(chemins.maillage(h), contrat.maillage(h));
            }
        }
    }
    v
}

/// Première ligne de `<programme> --version`, ou « inconnue ».
fn version_de(programme: &Path) -> String {
    std::process::Command::new(programme)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().next().map(str::to_owned))
        .filter(|l| !l.trim().is_empty())
        .unwrap_or_else(|| "inconnue".to_owned())
}

/// Séance de la session choisie, telle que les outils la désignent.
pub fn seance(jeu: &guioxide_bids::JeuBids, sujet: usize, session: usize, sortie: Option<&Path>) -> Seance {
    let s = &jeu.sujets[sujet];
    let ses = &s.sessions[session];
    let participant = s.id.strip_prefix("sub-").unwrap_or(&s.id).to_owned();
    let id_session = ses.id.as_ref().map(|i| i.strip_prefix("ses-").unwrap_or(i).to_owned());
    let libelle = match &ses.id {
        Some(i) => format!("{} / {i}", s.id),
        None => s.id.clone(),
    };
    Seance {
        racine: jeu.racine.clone(),
        participant,
        session: id_session,
        sortie: sortie.map(Path::to_path_buf),
        libelle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une simulation n'est faite que si son `status.json` dit `done`, et chaque hémisphère a son run.
    #[test]
    fn simulation_faite_par_hemisphere_et_par_etat() {
        let t = std::env::temp_dir().join(format!("guioxide-simulation-faite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let ecrire = |run: &str, nom: &str, texte: &str| {
            std::fs::create_dir_all(t.join(run)).unwrap();
            std::fs::write(t.join(run).join(nom), texte).unwrap();
        };
        assert_eq!(
            (label_simulation("L"), label_simulation("R")),
            ("guioxideL".into(), "guioxideR".into())
        );
        assert!(!simulation_faite(&t, "L"));
        for etat in ["running", "failed"] {
            ecrire(
                "run-guioxideL",
                "status.json",
                &format!(r#"{{"state": "{etat}", "step": 10}}"#),
            );
            assert!(!simulation_faite(&t, "L"), "{etat}");
        }
        ecrire("run-guioxideL", "status.json", "{ tronque");
        assert!(!simulation_faite(&t, "L"));
        ecrire("run-guioxideL", "status.json", r#"{"state": "done"}"#);
        assert!(simulation_faite(&t, "L"));
        assert!(!simulation_faite(&t, "R"));
        // ancien dossier commun : compté pour l'hémisphère dont il contient les surfaces, s'il est fini
        ecrire("run-guioxide", "status.json", r#"{"state": "done"}"#);
        assert!(!simulation_faite(&t, "R"));
        ecrire(
            "run-guioxide",
            "sub-01_ses-01_hemi-R_desc-sim_step-0000000_pial.surf.gii",
            "",
        );
        assert!(simulation_faite(&t, "R"));
        ecrire("run-guioxide", "status.json", r#"{"state": "running"}"#);
        assert!(!simulation_faite(&t, "R"));
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn durees_lisibles() {
        assert_eq!(duree_lisible(Duration::from_secs(42)), "42 s");
        assert_eq!(duree_lisible(Duration::from_secs(781)), "13 min");
        assert_eq!(duree_lisible(Duration::from_secs(3900)), "1 h 05");
    }

    #[test]
    fn estimation_par_unite_et_resolution() {
        let r = Reglages::default();
        let (cle, unites) = travail(Calcul::Reconstruction, &r, 5, 95);
        assert_eq!(cle, "svr-s2s");
        assert!((unites - 95.0).abs() < 1e-9);
        let fine = Reglages {
            resolution: 0.4,
            ..Reglages::default()
        };
        assert!((travail(Calcul::Reconstruction, &fine, 5, 95).1 - 95.0 * 8.0).abs() < 1e-6);
        let mut durees = Durees::new();
        assert_eq!(
            self_estimation(&durees, "svr-s2s", 100.0),
            Some(Duration::from_secs_f64(820.0))
        );
        durees.insert("svr-s2s".into(), 2.0);
        assert_eq!(
            self_estimation(&durees, "svr-s2s", 100.0),
            Some(Duration::from_secs(200))
        );
        assert_eq!(self_estimation(&durees, "svr-s2v", 100.0), None);
    }

    #[test]
    fn arguments_de_la_seance() {
        let s = Seance {
            racine: PathBuf::from("/e"),
            participant: "str002".into(),
            session: Some("01".into()),
            sortie: Some(PathBuf::from("/t")),
            libelle: String::new(),
        };
        assert_eq!(
            s.arguments(&["svr", "qc"]),
            [
                "svr",
                "qc",
                "--bids",
                "/e",
                "--participant",
                "str002",
                "--session",
                "01",
                "--output-dir",
                "/t"
            ]
        );
    }

    #[test]
    fn prealables_dans_l_ordre() {
        for c in Calcul::TOUS {
            if let Some(p) = c.prealable() {
                assert!(p < c);
            }
        }
    }

    /// Une séance d'un sujet, sans piles, et un volume reconstruit dans l'étude.
    #[cfg(unix)]
    fn seance_d_essai(t: &Path) -> (Seance, guioxide_bids::Sujet, CheminsSession) {
        let sujet = guioxide_bids::Sujet {
            id: "sub-01".into(),
            sessions: vec![Session {
                id: Some("ses-01".into()),
                age: None,
                piles: vec![],
            }],
        };
        let racine = t.join("bids");
        let chemins = CheminsSession::new(&racine.join("derivatives"), &sujet, &sujet.sessions[0]);
        std::fs::create_dir_all(chemins.svr().parent().unwrap()).unwrap();
        std::fs::write(chemins.svr(), "volume de l'étude").unwrap();
        let seance = Seance {
            racine,
            participant: "01".into(),
            session: Some("01".into()),
            sortie: None,
            libelle: "sub-01 / ses-01".into(),
        };
        (seance, sujet, chemins)
    }

    /// Faux medx : `--version`, puis écrit une segmentation partielle sous `--output-dir` et finit par `fin`.
    #[cfg(unix)]
    fn faux_medx(t: &Path, fin: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = --version ]; then echo 'medx 9.9-faux'; exit 0; fi\n\
             out=''; while [ $# -gt 0 ]; do [ \"$1\" = --output-dir ] && out=\"$2\"; shift; done\n\
             d=\"$out/derivatives/medx-bounti/sub-01/ses-01/anat\"; mkdir -p \"$d\"\n\
             echo seg > \"$d/sub-01_ses-01_desc-bounti_dseg.nii.gz\"\n\
             echo 'segmentation écrite'\n\
             {fin}\n"
        );
        let c = t.join("medx");
        std::fs::write(&c, script).unwrap();
        std::fs::set_permissions(&c, std::fs::Permissions::from_mode(0o755)).unwrap();
        c
    }

    /// Lance un essai de segmentation avec le faux outil, attend la fin, clôt l'essai ; rend l'essai relu.
    #[cfg(unix)]
    fn essai_de_segmentation(t: &Path, fin: &str, annuler: bool) -> (Calculs, Essai, CheminsSession) {
        let (seance, sujet, chemins) = seance_d_essai(t);
        let outil = faux_medx(t, fin);
        let cx = Contexte {
            seance: &seance,
            session: &sujet.sessions[0],
            chemins: &chemins,
        };
        let ctx = egui::Context::default();
        let mut calculs = Calculs::default();
        let trouver = move |_: Outil| Some(outil.clone());
        calculs
            .lancer_essai(
                &ctx,
                &cx,
                Calcul::Segmentation,
                "essai bounti",
                Reglages::default(),
                &trouver,
            )
            .unwrap();
        // L'étude n'est pas la sortie de l'essai.
        assert_ne!(calculs.chaine.as_ref().unwrap().seance.sortie, None);
        if annuler {
            std::thread::sleep(Duration::from_millis(600));
            calculs.chaine.as_ref().unwrap().chaine.annuler();
        }
        while !calculs.chaine.as_ref().unwrap().chaine.finie() {
            std::thread::sleep(Duration::from_millis(50));
        }
        calculs.actualiser(&ctx);
        let (dossier, _) = calculs.essai_clos.clone().expect("essai clos");
        let essai = Essai::lire(&dossier).unwrap();
        (calculs, essai, chemins)
    }

    #[test]
    #[cfg(unix)]
    fn essai_reussi_a_part_de_l_etude() {
        let t = tempfile::tempdir().unwrap();
        let (calculs, essai, chemins) = essai_de_segmentation(t.path(), "exit 0", false);
        assert_eq!(essai.statut, Statut::Reussi);
        assert_eq!(calculs.essai_clos.as_ref().unwrap().1, Statut::Reussi);
        assert_eq!(essai.etiquette, "essai bounti");
        assert_eq!(essai.version, "medx 9.9-faux");
        assert!(essai.commande.contains("bounti") && essai.commande.contains("--output-dir"));
        assert!(
            std::fs::read_to_string(essai.journal())
                .unwrap()
                .contains("segmentation écrite")
        );
        // Dans l'essai : la segmentation, et le volume de l'étude lié comme entrée.
        let ce = chemins.clone().avec_essai(Some(essai.derivees()));
        assert!(ce.segmentation().starts_with(&essai.dossier));
        assert_eq!(std::fs::read_to_string(ce.svr()).unwrap(), "volume de l'étude");
        // L'étude : inchangée, sans segmentation.
        assert!(!chemins.segmentation().exists());
        assert_eq!(std::fs::read_to_string(chemins.svr()).unwrap(), "volume de l'étude");
        // L'essai est rangé avec la séance.
        let essais =
            guioxide_bids::lister_essais(&dossier_essais(&chemins.racine_guioxide(), chemins.dossier_session()));
        assert_eq!(essais.len(), 1);
    }

    #[test]
    #[cfg(unix)]
    fn essai_en_echec_journal_garde_rien_d_ajoute() {
        let t = tempfile::tempdir().unwrap();
        let (_, essai, chemins) = essai_de_segmentation(t.path(), "echo boum >&2; exit 3", false);
        assert_eq!(essai.statut, Statut::Echec);
        assert!(!essai.derivees().exists(), "sorties partielles retirées");
        assert!(std::fs::read_to_string(essai.journal()).unwrap().contains("boum"));
        assert!(!chemins.segmentation().exists());
        assert!(chemins.svr().exists(), "le volume lié de l'étude n'est pas touché");
    }

    #[test]
    #[cfg(unix)]
    fn essai_annule_journal_garde_rien_d_ajoute() {
        let t = tempfile::tempdir().unwrap();
        let (_, essai, chemins) = essai_de_segmentation(t.path(), "sleep 30", true);
        assert_eq!(essai.statut, Statut::Annule);
        assert!(!essai.derivees().exists());
        assert!(essai.journal().exists());
        assert!(chemins.svr().exists());
    }

    #[test]
    fn entrees_des_essais() {
        let t = tempfile::tempdir().unwrap();
        let sujet = guioxide_bids::Sujet {
            id: "sub-01".into(),
            sessions: vec![Session {
                id: None,
                age: None,
                piles: vec![],
            }],
        };
        let chemins = CheminsSession::new(&t.path().join("derivatives"), &sujet, &sujet.sessions[0]);
        for f in [
            chemins.surface("white", Some("L")),
            chemins.surface("pial", Some("L")),
            chemins.maillage("L"),
        ] {
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, "x").unwrap();
        }
        let e = entrees_essai(
            Calcul::Simulation,
            &chemins,
            &sujet.sessions[0],
            &[],
            Hemisphere::Gauche,
        );
        assert_eq!(e.len(), 3);
        // Le maillage est dans le dossier où gyroxide écrit : copié ; les surfaces : liées.
        let maillage = e
            .iter()
            .find(|x| x.relatif.to_string_lossy().ends_with("tet.vtu"))
            .unwrap();
        assert!(maillage.copier);
        assert_eq!(e.iter().filter(|x| !x.copier).count(), 2);
        assert!(e.iter().all(|x| x.relatif.is_relative()));
        assert_eq!(
            etiquette_par_defaut(Calcul::Reconstruction, &Reglages::default()),
            "SVR s2s 0,8 mm α 0,05"
        );
    }

    /// Deux essais réels de reconstruction, s2s puis s2v, sur `GUIOXIDE_ETUDE` (masques déjà calculés dans l'étude) :
    /// les deux volumes lisibles, les dérivées de l'étude inchangées.
    #[test]
    #[ignore = "medx et piles réelles (fantôme de P0), plusieurs minutes"]
    fn essais_reels_s2s_puis_s2v() {
        let racine = PathBuf::from(std::env::var("GUIOXIDE_ETUDE").expect("GUIOXIDE_ETUDE"));
        let jeu = guioxide_bids::indexer(&racine).unwrap();
        let seance = seance(&jeu, 0, 0, None);
        let (sujet, session) = (&jeu.sujets[0], &jeu.sujets[0].sessions[0]);
        let chemins = CheminsSession::new(&jeu.derivees_etude(), sujet, session);
        let avant = std::fs::metadata(chemins.svr()).ok().and_then(|m| m.modified().ok());
        let ctx = egui::Context::default();
        let mut calculs = Calculs::default();
        for mouvement in [Mouvement::S2s, Mouvement::S2v] {
            let cx = Contexte {
                seance: &seance,
                session,
                chemins: &chemins,
            };
            let reglages = Reglages {
                mouvement,
                ..Reglages::default()
            };
            let etiquette = etiquette_par_defaut(Calcul::Reconstruction, &reglages);
            calculs
                .lancer_essai(
                    &ctx,
                    &cx,
                    Calcul::Reconstruction,
                    &etiquette,
                    reglages,
                    &chaine::trouver,
                )
                .unwrap();
            while !calculs.chaine.as_ref().unwrap().chaine.finie() {
                std::thread::sleep(Duration::from_secs(2));
            }
            calculs.actualiser(&ctx);
            let (dossier, statut) = calculs.essai_clos.take().unwrap();
            let essai = Essai::lire(&dossier).unwrap();
            eprintln!(
                "{etiquette} : {statut}\n{}",
                chaine::fin_du_journal(&essai.journal(), 6)
            );
            assert_eq!(statut, Statut::Reussi);
            let ce = chemins.clone().avec_essai(Some(essai.derivees()));
            assert!(ce.svr().starts_with(&essai.dossier));
            guioxide_data::lire_geometrie(&ce.svr()).expect("volume de l'essai lisible");
        }
        let apres = std::fs::metadata(chemins.svr()).ok().and_then(|m| m.modified().ok());
        assert_eq!(avant, apres, "volume de l'étude inchangé");
    }

    /// Étapes réelles par le même chemin que le bouton : `GUIOXIDE_ETUDE` (jeu BIDS d'une séance, modifié) ;
    /// masques puis contrôle des piles, la dernière pile écartée.
    #[test]
    #[ignore = "outils de la suite et piles réelles"]
    fn etapes_reelles() {
        let racine = PathBuf::from(std::env::var("GUIOXIDE_ETUDE").expect("GUIOXIDE_ETUDE"));
        let jeu = guioxide_bids::indexer(&racine).unwrap();
        let seance = seance(&jeu, 0, 0, None);
        let (sujet, session) = (&jeu.sujets[0], &jeu.sujets[0].sessions[0]);
        let chemins = CheminsSession::new(&jeu.derivees_etude(), sujet, session);
        let piles: Vec<PathBuf> = session.piles.iter().map(|p| p.chemin.clone()).collect();
        let utilisees = &piles[..piles.len() - 1];
        let ctx = egui::Context::default();
        let mut calculs = Calculs::default();
        calculs
            .lancer(
                &ctx,
                &seance,
                &chemins,
                &[Calcul::Masques, Calcul::Controle],
                utilisees,
                piles.len(),
                76,
            )
            .unwrap();
        let chaine = &calculs.chaine.as_ref().unwrap().chaine;
        assert!(chaine.etapes[1].arguments.contains(&"--input".to_owned()));
        while !chaine.finie() {
            std::thread::sleep(Duration::from_secs(2));
        }
        let etats = chaine.etats();
        for (i, e) in etats.iter().enumerate() {
            eprintln!(
                "{} : {e:?}\n{}",
                chaine.etapes[i].nom,
                chaine::fin_du_journal(&chaine.journal(i), 6)
            );
        }
        assert!(etats.iter().all(|e| matches!(e, EtatEtape::Terminee(_))));
        assert!(deja_fait(Calcul::Masques, &chemins, session, Hemisphere::Gauche));
        assert!(deja_fait(Calcul::Controle, &chemins, session, Hemisphere::Gauche));
        calculs.memoriser_durees();
        eprintln!("durées mémorisées : {:?}", calculs.durees);
        assert!(calculs.durees.contains_key("masques") && calculs.durees.contains_key("controle"));
    }
}
