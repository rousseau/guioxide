//! Chemins des fichiers du contrat (`docs/donnees.md`) pour une session, dans un dossier `derivatives/`, et fichiers
//! ajoutés à la main ([`Ajouts`]) : un fichier ajouté pour un rôle passe avant le fichier du contrat.

use std::path::{Path, PathBuf};

use crate::ajouts::{Ajouts, Role, voisin};
use crate::jeu::{Pile, Session, Sujet};

/// Dérivée de l'adaptateur de maquette (`scripts/adaptateur-maquette/`) : couches du contrat 1.2 que les outils
/// n'écrivent pas encore (courbures principales, déformations, états de simulation), lues en dernier recours.
pub const ADAPTATEUR: &str = "adaptateur-maquette";

/// Dérivées d'une session : `<derivees>/<pipeline>/sub-X[/ses-Y]/anat/<prefixe>_…`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheminsSession {
    derivees: PathBuf,
    dossier: PathBuf,
    prefixe: String,
    ajouts: Ajouts,
    /// Jeu libre : pas de dérivées, pas d'écriture (validation indisponible).
    libre: bool,
    /// `derivatives/` d'un essai affiché : ses fichiers passent avant ceux de l'étude (après les fichiers ajoutés).
    essai: Option<PathBuf>,
}

impl CheminsSession {
    pub fn new(derivees: &Path, sujet: &Sujet, session: &Session) -> CheminsSession {
        CheminsSession {
            derivees: derivees.to_path_buf(),
            dossier: session.dossier(sujet),
            prefixe: session.prefixe(sujet),
            ajouts: Ajouts::default(),
            libre: false,
            essai: None,
        }
    }

    /// Les mêmes chemins, avec les sorties d'un essai (`derivatives/` de l'essai) devant celles de l'étude.
    pub fn avec_essai(mut self, derivees_essai: Option<PathBuf>) -> CheminsSession {
        self.essai = derivees_essai;
        self
    }

    /// `derivatives/` de l'essai affiché, s'il y en a un.
    pub fn essai(&self) -> Option<&Path> {
        self.essai.as_deref()
    }

    /// Dossier de la session relatif à `derivatives/<pipeline>/` : `sub-X[/ses-Y]`.
    pub fn dossier_session(&self) -> &Path {
        &self.dossier
    }

    /// Préfixe BIDS de la séance, `sub-X_ses-Y` (ou `sub-X`).
    pub fn seance(&self) -> &str {
        &self.prefixe
    }

    /// Fichier `nom` de `pipeline` : celui de l'essai affiché s'il existe, sinon celui de l'étude.
    fn fichier(&self, pipeline: &str, nom: &str) -> PathBuf {
        if let Some(e) = &self.essai {
            let c = e.join(pipeline).join(&self.dossier).join("anat").join(nom);
            if c.exists() {
                return c;
            }
        }
        self.anat(pipeline).join(nom)
    }

    /// Fichier `nom` d'un des `pipelines` (le premier qui l'a), puis de l'adaptateur de maquette
    /// ([`ADAPTATEUR`], couches que les outils n'écrivent pas encore) ; s'il n'existe nulle part, celui du premier.
    fn fichier_parmi(&self, pipelines: &[&str], nom: &str) -> PathBuf {
        pipelines
            .iter()
            .chain(std::iter::once(&ADAPTATEUR))
            .map(|p| self.fichier(p, nom))
            .find(|c| c.exists())
            .unwrap_or_else(|| self.fichier(pipelines[0], nom))
    }

    /// Fichier `nom` de `pipeline` qui va avec `principal` (paramètres, mouvement… d'un volume) : de l'essai si
    /// `principal` en vient, même s'il y manque, plutôt que celui de l'étude, qui décrirait un autre calcul.
    fn fichier_lie(&self, pipeline: &str, nom: &str, principal: &Path) -> PathBuf {
        match &self.essai {
            Some(e) if principal.starts_with(e) => e.join(pipeline).join(&self.dossier).join("anat").join(nom),
            _ => self.fichier(pipeline, nom),
        }
    }

    /// Les mêmes chemins, avec des fichiers ajoutés à la main.
    pub fn avec_ajouts(mut self, ajouts: Ajouts) -> CheminsSession {
        self.ajouts = ajouts;
        self
    }

    /// Chemins d'un jeu libre : seuls les fichiers ajoutés existent ; rien ne s'écrit.
    pub fn libre(sujet: &Sujet, session: &Session, ajouts: Ajouts) -> CheminsSession {
        // Un dossier qui n'existe pas : les chemins du contrat n'y trouvent rien.
        let derivees = std::env::temp_dir().join("guioxide-jeu-libre-sans-derivees");
        let mut c = CheminsSession::new(&derivees, sujet, session).avec_ajouts(ajouts);
        c.libre = true;
        c
    }

    pub fn ajouts(&self) -> &Ajouts {
        &self.ajouts
    }

    /// Vrai pour un jeu libre (aucune écriture : ni validation, ni liste des ajouts).
    pub fn est_libre(&self) -> bool {
        self.libre
    }

    /// Fichier ajouté choisi pour `role`, s'il y en a un.
    fn ajoute(&self, role: Role) -> Option<PathBuf> {
        self.ajouts.choisi(&role).map(|a| a.chemin.clone())
    }

    /// `defaut`, ou « ajouté » si `chemin` est un fichier ajouté à la main (colonne d'origine des couches).
    pub fn origine<'a>(&self, chemin: &Path, defaut: &'a str) -> &'a str {
        if self.ajouts.contient(chemin) {
            "ajouté"
        } else if self.essai.as_ref().is_some_and(|e| chemin.starts_with(e)) {
            "essai"
        } else {
            defaut
        }
    }

    /// Liste des fichiers ajoutés à la séance : `derivatives/guioxide/sub-X/ses-Y/sub-X_ses-Y_desc-ajouts.json`.
    pub fn fichier_ajouts(&self) -> PathBuf {
        self.racine_guioxide()
            .join(&self.dossier)
            .join(format!("{}_desc-ajouts.json", self.prefixe))
    }

    /// Runs gyroxide ajoutés à la main, puis ceux de l'essai affiché : (étiquette, dossier).
    pub fn runs_ajoutes(&self) -> Vec<(String, PathBuf)> {
        let mut runs = self.ajouts.runs();
        if let Some(e) = &self.essai
            && let Ok(entrees) = std::fs::read_dir(e.join("gyroxide").join(&self.dossier).join("anat"))
        {
            let mut d: Vec<PathBuf> = entrees
                .filter_map(Result::ok)
                .map(|x| x.path())
                .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("run-")))
                .collect();
            d.sort();
            runs.extend(d.into_iter().map(|p| {
                let nom = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                (format!("essai · {nom}"), p)
            }));
        }
        runs
    }

    /// Dossier `derivatives/` de la sortie choisie.
    pub fn derivees(&self) -> &Path {
        &self.derivees
    }

    /// Préfixe des noms de fichiers : `sub-X_ses-Y` ou `sub-X`.
    pub fn prefixe(&self) -> &str {
        &self.prefixe
    }

    /// Dossier `anat/` de la session dans les dérivées de `pipeline`.
    pub fn anat(&self, pipeline: &str) -> PathBuf {
        self.derivees.join(pipeline).join(&self.dossier).join("anat")
    }

    /// Masque cérébral d'une pile (`medx-fetalbet`), sur la grille de la pile.
    ///
    /// Nom BIDS écrit par medoxide : les entités de la pile sans son suffixe de contraste, puis `desc-brain_mask`
    /// (`sub-01_ses-01_acq-ax_run-1_T2w` → `sub-01_ses-01_acq-ax_run-1_desc-brain_mask.nii.gz`).
    pub fn masque(&self, pile: &Pile) -> PathBuf {
        if let Some(a) = self.ajouts.masque_de(&pile.nom) {
            return a.chemin.clone();
        }
        let entites = pile
            .nom
            .strip_suffix(&format!("_{}", pile.contraste))
            .unwrap_or(&pile.nom);
        self.fichier("medx-fetalbet", &format!("{entites}_desc-brain_mask.nii.gz"))
    }

    /// Volume reconstruit (`medx-svr`).
    pub fn svr(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Volume) {
            return c;
        }
        self.fichier("medx-svr", &format!("{}_desc-svr_T2w.nii.gz", self.prefixe))
    }

    /// Paramètres de la reconstruction (`.json` voisin du volume).
    pub fn parametres_svr(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Volume) {
            return voisin(&c, "json");
        }
        self.fichier_lie("medx-svr", &format!("{}_desc-svr_T2w.json", self.prefixe), &self.svr())
    }

    /// Mouvement par coupe estimé par le SVR.
    pub fn mouvement(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Mouvement) {
            return c;
        }
        self.fichier_lie(
            "medx-svr",
            &format!("{}_desc-svr_motion.tsv", self.prefixe),
            &self.svr(),
        )
    }

    /// Qualité par coupe après recalage (SVR).
    pub fn qualite(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Qualite) {
            return c;
        }
        self.fichier_lie(
            "medx-svr",
            &format!("{}_desc-svr_slicequality.tsv", self.prefixe),
            &self.svr(),
        )
    }

    /// Qualité des acquisitions avant reconstruction, si medoxide la calcule.
    pub fn qualite_acquisition(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::QualiteAcquisition) {
            return c;
        }
        self.fichier("medx-svr", &format!("{}_desc-acq_slicequality.tsv", self.prefixe))
    }

    /// Segmentation (`medx-bounti`), sur la grille du volume reconstruit.
    pub fn segmentation(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Segmentation) {
            return c;
        }
        self.fichier("medx-bounti", &format!("{}_desc-bounti_dseg.nii.gz", self.prefixe))
    }

    /// Table des étiquettes de la segmentation (format BIDS `dseg.tsv`).
    /// Une table ajoutée passe avant ; sinon, pour une segmentation ajoutée, la table voisine.
    pub fn etiquettes(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Etiquettes) {
            return c;
        }
        if let Some(c) = self.ajoute(Role::Segmentation) {
            return voisin(&c, "tsv");
        }
        self.fichier_lie(
            "medx-bounti",
            &format!("{}_desc-bounti_dseg.tsv", self.prefixe),
            &self.segmentation(),
        )
    }

    /// Surface `white` ou `pial` ; `hemi` : `Some("L")`, `Some("R")`, ou `None` pour les deux hémisphères.
    pub fn surface(&self, nom: &str, hemi: Option<&str>) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Surface {
            nom: nom.to_owned(),
            hemi: hemi.map(str::to_owned),
        }) {
            return c;
        }
        let hemi = hemi.map(|h| format!("_hemi-{h}")).unwrap_or_default();
        self.fichier("surfx-surfaces", &format!("{}{hemi}_{nom}.surf.gii", self.prefixe))
    }

    /// Champ par sommet (`curv`, `sulc`, `thickness`…) d'un hémisphère.
    pub fn champ(&self, nom: &str, hemi: Option<&str>) -> PathBuf {
        if let Some(c) = self.ajoute(Role::Champ {
            nom: nom.to_owned(),
            hemi: hemi.map(str::to_owned),
        }) {
            return c;
        }
        let hemi = hemi.map(|h| format!("_hemi-{h}")).unwrap_or_default();
        self.fichier_parmi(&["surfx-surfaces"], &format!("{}{hemi}_{nom}.shape.gii", self.prefixe))
    }

    /// Directions principales de courbure par sommet (`nom` : `k1` ou `k2`), `N × 3` (contrat 1.2, section 4 ter).
    pub fn directions(&self, nom: &str, hemi: &str) -> PathBuf {
        self.fichier_parmi(
            &["surfx-surfaces"],
            &format!("{}_hemi-{hemi}_desc-{nom}_curvdir.shape.gii", self.prefixe),
        )
    }

    /// Déformation longitudinale depuis la séance `de` (`ses-09`) jusqu'à celle-ci : déplacement RAS sur la grille de
    /// celle-ci (contrat 1.2, section 4 ter).
    pub fn deformation(&self, de: &str) -> PathBuf {
        let nom = format!(
            "{}_from-{}_to-{}_mode-image_desc-disp_xfm.nii.gz",
            self.prefixe,
            entite(de),
            entite(&self.session_seule())
        );
        self.fichier_parmi(&["surfx-surfaces", "medx-svr"], &nom)
    }

    /// Log du jacobien de la même déformation (expansion locale).
    pub fn logjac(&self, de: &str) -> PathBuf {
        let nom = format!(
            "{}_from-{}_to-{}_desc-logjac.nii.gz",
            self.prefixe,
            entite(de),
            entite(&self.session_seule())
        );
        self.fichier_parmi(&["surfx-surfaces", "medx-svr"], &nom)
    }

    /// Dernier état tétraédrique d'une simulation de la séance (`run-*/…_desc-sim_step-<n>_tet.vtu`, contrat 1.2) :
    /// le pas le plus grand du dernier run (ordre des noms), dans gyroxide puis dans l'adaptateur de maquette.
    pub fn tetras_simulation(&self, hemi: &str) -> Option<PathBuf> {
        let motif = format!("{}_hemi-{hemi}_desc-sim_step-", self.prefixe);
        for pipeline in ["gyroxide", ADAPTATEUR] {
            let mut runs: Vec<PathBuf> = std::fs::read_dir(self.anat(pipeline))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("run-")))
                .collect();
            runs.sort();
            for run in runs.iter().rev() {
                let meilleur = std::fs::read_dir(run)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|e| {
                        let nom = e.file_name().to_string_lossy().into_owned();
                        let pas = nom
                            .strip_prefix(&motif)?
                            .strip_suffix("_tet.vtu")?
                            .parse::<u64>()
                            .ok()?;
                        Some((pas, e.path()))
                    })
                    .max_by_key(|(pas, _)| *pas);
                if let Some((_, chemin)) = meilleur {
                    return Some(chemin);
                }
            }
        }
        None
    }

    /// `ses-Y` de la séance (ou le sujet, sans niveau session).
    fn session_seule(&self) -> String {
        self.prefixe
            .split('_')
            .find(|e| e.starts_with("ses-"))
            .unwrap_or(&self.prefixe)
            .to_owned()
    }

    /// Contrôle des maillages (une ligne par surface).
    pub fn controle_surfaces(&self) -> PathBuf {
        if let Some(c) = self.ajoute(Role::ControleSurfaces) {
            return c;
        }
        self.fichier("surfx-surfaces", &format!("{}_desc-surfqc.tsv", self.prefixe))
    }

    /// Dossier `derivatives/guioxide` : les annotations de guioxide.
    pub fn racine_guioxide(&self) -> PathBuf {
        self.derivees.join("guioxide")
    }

    /// Validation par l'opérateur de la session.
    pub fn qc(&self) -> PathBuf {
        self.racine_guioxide()
            .join(&self.dossier)
            .join(format!("{}_desc-qc.json", self.prefixe))
    }

    /// Maillage tétraédrique d'un hémisphère (`gyroxide mesh`).
    pub fn maillage(&self, hemi: &str) -> PathBuf {
        self.fichier("gyroxide", &format!("{}_hemi-{hemi}_desc-tetgen_tet.vtu", self.prefixe))
    }

    /// Les chemins du contrat seuls, sans fichiers ajoutés ni essai : là où chaque fichier doit être dans des
    /// dérivées (celles de l'étude, ou celles d'un essai pour y placer ses entrées).
    pub fn contrat(&self) -> CheminsSession {
        CheminsSession {
            ajouts: Ajouts::default(),
            essai: None,
            ..self.clone()
        }
    }

    /// Dossier des runs gyroxide (`run-*`).
    pub fn simulations(&self) -> PathBuf {
        self.anat("gyroxide")
    }
}

/// Valeur d'entité BIDS d'une séance, sans tiret (`ses-09` → `ses09`) : `from-ses09_to-ses10`.
fn entite(seance: &str) -> String {
    seance.replace('-', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn couches_du_contrat_1_2_et_adaptateur_de_maquette() {
        let t = tempfile::tempdir().unwrap();
        let sujet = Sujet {
            id: "sub-01".into(),
            sessions: vec![Session {
                id: Some("ses-10".into()),
                age: None,
                piles: vec![],
            }],
        };
        let d = t.path().join("derivatives");
        let c = CheminsSession::new(&d, &sujet, &sujet.sessions[0]);
        let ecrire = |p: &Path| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        let anat = |p: &str| d.join(p).join("sub-01/ses-10/anat");
        // Absents partout : le chemin de l'outil producteur.
        assert_eq!(
            c.deformation("ses-09"),
            anat("surfx-surfaces").join("sub-01_ses-10_from-ses09_to-ses10_mode-image_desc-disp_xfm.nii.gz")
        );
        assert_eq!(
            c.champ("k1", Some("L")),
            anat("surfx-surfaces").join("sub-01_ses-10_hemi-L_k1.shape.gii")
        );
        // Seulement chez l'adaptateur : le sien ; chez l'outil aussi : celui de l'outil.
        let maquette = anat(ADAPTATEUR).join("sub-01_ses-10_hemi-L_desc-k2_curvdir.shape.gii");
        ecrire(&maquette);
        assert_eq!(c.directions("k2", "L"), maquette);
        let outil = anat("surfx-surfaces").join("sub-01_ses-10_hemi-L_desc-k2_curvdir.shape.gii");
        ecrire(&outil);
        assert_eq!(c.directions("k2", "L"), outil);
        let lj = anat("medx-svr").join("sub-01_ses-10_from-ses09_to-ses10_desc-logjac.nii.gz");
        ecrire(&lj);
        assert_eq!(c.logjac("ses-09"), lj);
        // État de simulation : le plus grand pas du dernier run.
        assert_eq!(c.tetras_simulation("R"), None);
        for (run, pas) in [("run-a", 900), ("run-b", 20), ("run-b", 155)] {
            ecrire(
                &anat(ADAPTATEUR)
                    .join(run)
                    .join(format!("sub-01_ses-10_hemi-R_desc-sim_step-{pas}_tet.vtu")),
            );
        }
        assert_eq!(
            c.tetras_simulation("R"),
            Some(anat(ADAPTATEUR).join("run-b/sub-01_ses-10_hemi-R_desc-sim_step-155_tet.vtu"))
        );
        assert_eq!(c.tetras_simulation("L"), None);
    }

    #[test]
    fn essai_devant_l_etude_ajout_devant_l_essai() {
        let t = tempfile::tempdir().unwrap();
        let sujet = Sujet {
            id: "sub-01".into(),
            sessions: vec![Session {
                id: Some("ses-01".into()),
                age: None,
                piles: vec![],
            }],
        };
        let etude = t.path().join("derivatives");
        let essai = t.path().join("essai/derivatives");
        let c = CheminsSession::new(&etude, &sujet, &sujet.sessions[0]);
        let ecrire = |p: &Path| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        let svr_etude = c.svr();
        let seg_etude = c.segmentation();
        ecrire(&svr_etude);
        ecrire(&seg_etude);
        let svr_essai = essai.join("medx-svr/sub-01/ses-01/anat/sub-01_ses-01_desc-svr_T2w.nii.gz");
        ecrire(&svr_essai);
        let ce = c.clone().avec_essai(Some(essai.clone()));
        assert_eq!(ce.svr(), svr_essai);
        assert_eq!(ce.origine(&ce.svr(), "medx svr"), "essai");
        // Les paramètres vont avec le volume de l'essai, même absents, plutôt que ceux de l'étude.
        ecrire(&c.parametres_svr());
        assert!(ce.parametres_svr().starts_with(&essai));
        assert!(ce.mouvement().starts_with(&essai));
        // Absent de l'essai : celui de l'étude.
        assert_eq!(ce.segmentation(), seg_etude);
        assert_eq!(ce.origine(&ce.segmentation(), "medx bounti"), "medx bounti");
        // Le contrat ignore l'essai.
        assert_eq!(ce.contrat().svr(), svr_etude);
        assert_eq!(
            ce.contrat().svr().strip_prefix(ce.derivees()).unwrap(),
            Path::new("medx-svr/sub-01/ses-01/anat/sub-01_ses-01_desc-svr_T2w.nii.gz")
        );
        // Un volume ajouté passe devant l'essai.
        let ajoute = t.path().join("a/vol.nii.gz");
        ecrire(&ajoute);
        let mut ajouts = Ajouts::default();
        ajouts.fichiers.push(crate::Ajout {
            chemin: ajoute.clone(),
            role: Role::Volume,
            etiquette: "a".into(),
            pile: None,
            date: String::new(),
        });
        let ca = ce.avec_ajouts(ajouts);
        assert_eq!(ca.svr(), ajoute);
        // Runs de l'essai listés après les ajoutés.
        std::fs::create_dir_all(essai.join("gyroxide/sub-01/ses-01/anat/run-guioxide")).unwrap();
        let runs = ca.runs_ajoutes();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].0, "essai · run-guioxide");
    }
}
