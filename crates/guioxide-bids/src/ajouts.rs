//! Fichiers ajoutés à la main à une séance (ou à un jeu libre) : rôle deviné puis modifiable, étiquette d'essai, pile
//! associée pour un masque. Aucun fichier n'est copié ni modifié ; la liste est gardée dans
//! `derivatives/guioxide/sub-X/ses-Y/sub-X_ses-Y_desc-ajouts.json` pour une séance BIDS (`docs/donnees.md`).

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::ErreurBids;
use crate::jeu::Pile;
use crate::qc::{assurer_description, ecrire_atomique, maintenant_iso};

/// Profondeur maximale de parcours d'un dossier ajouté : `<sortie>/<pipeline>/sub-X/ses-Y/anat/` (dossier de sortie
/// d'un outil lancé à la main, `--output-dir`) tient en quatre niveaux.
pub const PROFONDEUR: usize = 4;

/// Ce qu'un fichier ajouté représente : un fichier du contrat, qu'une vue sait afficher.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// Pile acquise (onglet 1).
    Pile,
    /// Masque du cerveau d'une pile (la pile est dans [`Ajout::pile`]).
    Masque,
    /// Volume reconstruit (son `.json` voisin donne les paramètres).
    Volume,
    /// Mouvement par coupe (`desc-svr_motion.tsv`).
    Mouvement,
    /// Qualité par coupe après recalage (`desc-svr_slicequality.tsv`).
    Qualite,
    /// Qualité par coupe des acquisitions (`desc-acq_slicequality.tsv`).
    QualiteAcquisition,
    /// Segmentation (sa table `.tsv` voisine donne les étiquettes).
    Segmentation,
    /// Table des étiquettes d'une segmentation.
    Etiquettes,
    /// Surface corticale : `white`, `pial`, `midthickness`… ; hémisphère `L`, `R` ou aucun.
    Surface { nom: String, hemi: Option<String> },
    /// Carte par sommet : `curv`, `sulc`, `thickness`…
    Champ { nom: String, hemi: Option<String> },
    /// Contrôle des maillages (`desc-surfqc.tsv`).
    ControleSurfaces,
    /// Run gyroxide (dossier avec `status.json`).
    Run,
    /// Rôle à choisir : le nom ne dit rien de connu.
    AChoisir,
}

impl Role {
    /// Rôles proposés dans la liste de choix (les surfaces et cartes s'y affinent par leur nom et leur hémisphère).
    pub fn proposes() -> Vec<Role> {
        let mut roles = vec![
            Role::Pile,
            Role::Masque,
            Role::Volume,
            Role::Mouvement,
            Role::Qualite,
            Role::QualiteAcquisition,
            Role::Segmentation,
            Role::Etiquettes,
        ];
        for hemi in [Some("L"), Some("R"), None] {
            for nom in ["white", "pial"] {
                roles.push(Role::Surface {
                    nom: nom.into(),
                    hemi: hemi.map(str::to_owned),
                });
            }
        }
        roles.extend([Role::ControleSurfaces, Role::Run, Role::AChoisir]);
        roles
    }

    /// Code dans le fichier des ajouts (`surface:pial:L`, `champ:curv:-`…).
    pub fn code(&self) -> String {
        let hemi = |h: &Option<String>| h.clone().unwrap_or_else(|| "-".into());
        match self {
            Role::Pile => "pile".into(),
            Role::Masque => "masque".into(),
            Role::Volume => "volume".into(),
            Role::Mouvement => "mouvement".into(),
            Role::Qualite => "qualite".into(),
            Role::QualiteAcquisition => "qualite_acquisition".into(),
            Role::Segmentation => "segmentation".into(),
            Role::Etiquettes => "etiquettes".into(),
            Role::Surface { nom, hemi: h } => format!("surface:{nom}:{}", hemi(h)),
            Role::Champ { nom, hemi: h } => format!("champ:{nom}:{}", hemi(h)),
            Role::ControleSurfaces => "controle_surfaces".into(),
            Role::Run => "run".into(),
            Role::AChoisir => "a_choisir".into(),
        }
    }

    pub fn depuis_code(code: &str) -> Option<Role> {
        let simple = [
            Role::Pile,
            Role::Masque,
            Role::Volume,
            Role::Mouvement,
            Role::Qualite,
            Role::QualiteAcquisition,
            Role::Segmentation,
            Role::Etiquettes,
            Role::ControleSurfaces,
            Role::Run,
            Role::AChoisir,
        ];
        if let Some(r) = simple.into_iter().find(|r| r.code() == code) {
            return Some(r);
        }
        let mut parties = code.split(':');
        let (genre, nom, hemi) = (parties.next()?, parties.next()?, parties.next()?);
        if nom.is_empty() || parties.next().is_some() {
            return None;
        }
        let hemi = (hemi != "-").then(|| hemi.to_owned());
        let nom = nom.to_owned();
        match genre {
            "surface" => Some(Role::Surface { nom, hemi }),
            "champ" => Some(Role::Champ { nom, hemi }),
            _ => None,
        }
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hemi = |h: &Option<String>| match h.as_deref() {
            Some("L") => " gauche".to_owned(),
            Some("R") => " droite".to_owned(),
            Some(autre) => format!(" {autre}"),
            None => String::new(),
        };
        match self {
            Role::Pile => write!(f, "pile"),
            Role::Masque => write!(f, "masque d'une pile"),
            Role::Volume => write!(f, "volume reconstruit"),
            Role::Mouvement => write!(f, "mouvement par coupe"),
            Role::Qualite => write!(f, "qualité par coupe (après recalage)"),
            Role::QualiteAcquisition => write!(f, "qualité par coupe (acquisitions)"),
            Role::Segmentation => write!(f, "segmentation"),
            Role::Etiquettes => write!(f, "table des étiquettes"),
            Role::Surface { nom, hemi: h } => write!(f, "surface {nom}{}", hemi(h)),
            Role::Champ { nom, hemi: h } => write!(f, "carte {nom}{}", hemi(h)),
            Role::ControleSurfaces => write!(f, "contrôle des surfaces"),
            Role::Run => write!(f, "run gyroxide"),
            Role::AChoisir => write!(f, "rôle à choisir"),
        }
    }
}

/// Un fichier (ou un dossier de run) ajouté à la main.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ajout {
    /// Chemin absolu.
    pub chemin: PathBuf,
    pub role: Role,
    /// Étiquette d'essai (par défaut, le nom du dossier qui le contient), pour distinguer plusieurs fichiers d'un même
    /// rôle.
    pub etiquette: String,
    /// Nom de la pile (nom de fichier sans extension) d'un masque.
    pub pile: Option<String>,
    /// Date d'ajout, ISO 8601.
    pub date: String,
}

impl Ajout {
    /// Clé du choix d'essai : le rôle, et la pile pour un masque (chaque pile a son masque choisi).
    fn cle(&self) -> String {
        match (&self.role, &self.pile) {
            (Role::Masque, Some(p)) => format!("masque:{p}"),
            (r, _) => r.code(),
        }
    }

    /// Vrai si le fichier (ou dossier) est encore là.
    pub fn present(&self) -> bool {
        self.chemin.exists()
    }
}

/// Les fichiers ajoutés à une séance, et l'essai choisi pour chaque rôle qui en a plusieurs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ajouts {
    pub fichiers: Vec<Ajout>,
    /// Indice (dans `fichiers`) du fichier choisi, par clé de choix ; par défaut le dernier ajouté.
    choix: BTreeMap<String, usize>,
}

impl Ajouts {
    pub fn is_empty(&self) -> bool {
        self.fichiers.is_empty()
    }

    /// Lit le fichier des ajouts ; absent → aucun ajout.
    pub fn lire(chemin: &Path) -> Result<Ajouts, ErreurBids> {
        if !chemin.exists() {
            return Ok(Ajouts::default());
        }
        let format = |m: String| ErreurBids::Format {
            chemin: chemin.to_path_buf(),
            message: m,
        };
        let texte = std::fs::read_to_string(chemin).map_err(|e| ErreurBids::lecture(chemin, e))?;
        let v: Value = serde_json::from_str(&texte).map_err(|e| format(e.to_string()))?;
        Ajouts::depuis_json(&v).map_err(format)
    }

    /// Lit la liste au format du fichier (`{"fichiers": [{"chemin", "role", "etiquette", "pile", "date"}]}`).
    pub fn depuis_json(v: &Value) -> Result<Ajouts, String> {
        let liste = v["fichiers"].as_array().ok_or("liste « fichiers » attendue")?;
        let mut ajouts = Ajouts::default();
        for (i, f) in liste.iter().enumerate() {
            let texte = |c: &str| f[c].as_str().map(str::to_owned);
            let chemin = texte("chemin").ok_or(format!("fichier {} : chemin manquant", i + 1))?;
            let code = texte("role").unwrap_or_default();
            let role = Role::depuis_code(&code).ok_or(format!("fichier {} : rôle « {code} » inconnu", i + 1))?;
            ajouts.fichiers.push(Ajout {
                chemin: PathBuf::from(chemin),
                role,
                etiquette: texte("etiquette").unwrap_or_default(),
                pile: texte("pile"),
                date: texte("date").unwrap_or_default(),
            });
        }
        if let Some(choix) = v["choix"].as_object() {
            for (cle, i) in choix {
                if let Some(i) = i.as_u64().map(|i| i as usize).filter(|i| *i < ajouts.fichiers.len()) {
                    ajouts.choix.insert(cle.clone(), i);
                }
            }
        }
        Ok(ajouts)
    }

    pub fn en_json(&self) -> Value {
        let fichiers: Vec<Value> = self
            .fichiers
            .iter()
            .map(|a| {
                let mut v = json!({
                    "chemin": a.chemin.display().to_string(),
                    "role": a.role.code(),
                    "etiquette": a.etiquette,
                    "date": a.date,
                });
                if let Some(p) = &a.pile {
                    v["pile"] = json!(p);
                }
                v
            })
            .collect();
        json!({"fichiers": fichiers, "choix": self.choix})
    }

    /// Écrit le fichier de façon atomique (ou le retire s'il n'y a plus d'ajout) ; `racine_guioxide` :
    /// `derivatives/guioxide`. Un fichier présent mais illisible n'est ni remplacé ni retiré : erreur.
    pub fn ecrire(&self, chemin: &Path, racine_guioxide: &Path) -> Result<(), ErreurBids> {
        Ajouts::lire(chemin).map_err(|e| crate::qc::non_remplace(chemin, &e))?;
        if self.is_empty() {
            return match std::fs::remove_file(chemin) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(ErreurBids::lecture(chemin, e)),
                _ => Ok(()),
            };
        }
        assurer_description(racine_guioxide)?;
        ecrire_atomique(chemin, format!("{:#}\n", self.en_json()))
    }

    /// Ajoute des fichiers et des dossiers (parcourus sur [`PROFONDEUR`] niveaux) : rôle deviné, masque rattaché à
    /// sa pile (parmi `piles` et les piles ajoutées), étiquette = dossier parent. Un chemin déjà présent est ignoré.
    /// Rend le nombre de fichiers ajoutés.
    pub fn ajouter(&mut self, chemins: &[PathBuf], piles: &[Pile]) -> usize {
        let mut trouves = Vec::new();
        for c in chemins {
            let c = c.canonicalize().unwrap_or_else(|_| c.clone());
            parcourir(&c, PROFONDEUR, &mut trouves);
        }
        let date = maintenant_iso();
        let mut n = 0;
        for (chemin, role) in trouves {
            if self.fichiers.iter().any(|a| a.chemin == chemin) {
                continue;
            }
            let etiquette = match role {
                Role::Run => chemin.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                _ => etiquette_par_defaut(&chemin),
            };
            self.fichiers.push(Ajout {
                chemin,
                role,
                etiquette,
                pile: None,
                date: date.clone(),
            });
            n += 1;
        }
        self.rattacher_masques(piles);
        n
    }

    /// Rattache à une pile chaque masque qui n'en a pas : par le nom, sinon par la même grille.
    fn rattacher_masques(&mut self, piles: &[Pile]) {
        let mut toutes: Vec<Pile> = piles.to_vec();
        toutes.extend(self.piles(""));
        for i in 0..self.fichiers.len() {
            if self.fichiers[i].role != Role::Masque || self.fichiers[i].pile.is_some() {
                continue;
            }
            self.fichiers[i].pile = pile_du_masque(&self.fichiers[i].chemin, &toutes);
        }
    }

    /// Change le rôle du fichier `i` (un masque perd sa pile ; on la rattache à nouveau).
    pub fn changer_role(&mut self, i: usize, role: Role, piles: &[Pile]) {
        if let Some(a) = self.fichiers.get_mut(i) {
            a.role = role;
            a.pile = None;
        }
        self.choix.retain(|_, j| *j != i);
        self.rattacher_masques(piles);
    }

    pub fn retirer(&mut self, i: usize) {
        if i >= self.fichiers.len() {
            return;
        }
        self.fichiers.remove(i);
        self.choix.retain(|_, j| *j != i);
        for j in self.choix.values_mut() {
            if *j > i {
                *j -= 1;
            }
        }
    }

    /// Fichiers qui partagent la clé de choix du fichier `i` (même rôle, même pile pour un masque).
    pub fn rivaux(&self, i: usize) -> Vec<usize> {
        let Some(cle) = self.fichiers.get(i).map(Ajout::cle) else {
            return Vec::new();
        };
        (0..self.fichiers.len())
            .filter(|j| self.fichiers[*j].cle() == cle)
            .collect()
    }

    /// Choisit le fichier `i` pour son rôle.
    pub fn choisir(&mut self, i: usize) {
        if let Some(cle) = self.fichiers.get(i).map(Ajout::cle) {
            self.choix.insert(cle, i);
        }
    }

    /// Vrai si le fichier `i` est celui qui s'affiche pour son rôle.
    pub fn est_choisi(&self, i: usize) -> bool {
        self.fichiers
            .get(i)
            .is_some_and(|a| self.choisi_par_cle(&a.cle()) == Some(a))
    }

    fn choisi_par_cle(&self, cle: &str) -> Option<&Ajout> {
        if let Some(a) = self
            .choix
            .get(cle)
            .and_then(|i| self.fichiers.get(*i))
            .filter(|a| a.cle() == cle)
        {
            return Some(a);
        }
        self.fichiers.iter().rev().find(|a| a.cle() == cle)
    }

    /// Fichier affiché pour `role` : le choisi, sinon le dernier ajouté.
    pub fn choisi(&self, role: &Role) -> Option<&Ajout> {
        self.choisi_par_cle(&role.code())
    }

    /// Masque affiché pour la pile `pile` (nom de fichier sans extension).
    pub fn masque_de(&self, pile: &str) -> Option<&Ajout> {
        self.choisi_par_cle(&format!("masque:{pile}"))
    }

    /// Runs gyroxide ajoutés : (étiquette, dossier).
    pub fn runs(&self) -> Vec<(String, PathBuf)> {
        self.fichiers
            .iter()
            .filter(|a| a.role == Role::Run)
            .map(|a| (a.etiquette.clone(), a.chemin.clone()))
            .collect()
    }

    /// Piles ajoutées ; `contraste_defaut` pour un nom sans suffixe de contraste reconnu.
    pub fn piles(&self, contraste_defaut: &str) -> Vec<Pile> {
        self.fichiers
            .iter()
            .filter(|a| a.role == Role::Pile)
            .map(|a| {
                let nom = sans_extension(&a.chemin);
                let contraste = contraste_du_nom(&nom).unwrap_or(contraste_defaut).to_owned();
                Pile {
                    chemin: a.chemin.clone(),
                    nom,
                    contraste,
                }
            })
            .collect()
    }

    /// Vrai si `chemin` est un fichier ajouté (ou le `.json` / `.tsv` voisin d'un volume ou d'une segmentation ajoutés).
    pub fn contient(&self, chemin: &Path) -> bool {
        self.fichiers.iter().any(|a| {
            a.chemin == chemin
                || (matches!(a.role, Role::Volume | Role::Segmentation)
                    && [voisin(&a.chemin, "json"), voisin(&a.chemin, "tsv")].contains(&chemin.to_path_buf()))
        })
    }
}

/// Ajoute à `trouves` le fichier `chemin`, ou les fichiers d'un dossier (un run gyroxide est gardé comme dossier).
fn parcourir(chemin: &Path, profondeur: usize, trouves: &mut Vec<(PathBuf, Role)>) {
    if chemin.is_dir() {
        if est_run(chemin) {
            trouves.push((chemin.to_path_buf(), Role::Run));
            return;
        }
        let mut entrees: Vec<PathBuf> = std::fs::read_dir(chemin)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
            .collect();
        entrees.sort();
        for e in entrees {
            if e.is_dir() {
                if profondeur > 0 {
                    parcourir(&e, profondeur - 1, trouves);
                }
            } else if let Some(role) = deviner_dans_un_dossier(&e) {
                trouves.push((e, role));
            }
        }
    } else if chemin.is_file() {
        trouves.push((chemin.to_path_buf(), deviner(chemin)));
    }
}

/// Dans un dossier parcouru, on ne garde que les fichiers d'un rôle connu (pas les `.json` voisins, journaux…).
fn deviner_dans_un_dossier(chemin: &Path) -> Option<Role> {
    match deviner(chemin) {
        Role::AChoisir => None,
        r => Some(r),
    }
}

fn est_run(dossier: &Path) -> bool {
    dossier.join("status.json").is_file() || dossier.join("sequence.tsv").is_file()
}

/// Nom de fichier sans `.nii.gz`, `.nii`, `.surf.gii`, `.shape.gii`, `.tsv`, `.json`.
fn sans_extension(chemin: &Path) -> String {
    let nom = chemin.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for ext in [
        ".nii.gz",
        ".nii",
        ".surf.gii",
        ".shape.gii",
        ".func.gii",
        ".gii",
        ".tsv",
        ".json",
    ] {
        if let Some(n) = nom.strip_suffix(ext) {
            return n.to_owned();
        }
    }
    nom
}

/// Fichier voisin de même nom et d'extension `ext` (`volume.nii.gz` → `volume.json`).
pub fn voisin(chemin: &Path, ext: &str) -> PathBuf {
    chemin.with_file_name(format!("{}.{ext}", sans_extension(chemin)))
}

/// Valeur de l'entité `cle-` (`hemi-L` → `L`).
fn entite<'a>(nom: &'a str, cle: &str) -> Option<&'a str> {
    nom.split('_')
        .find_map(|p| p.strip_prefix(cle).and_then(|v| v.strip_prefix('-')))
}

/// Suffixe de contraste BIDS en fin de nom (`…_T2w`).
fn contraste_du_nom(nom: &str) -> Option<&str> {
    let dernier = nom.rsplit('_').next()?;
    ["T2w", "T1w", "PDw", "FLAIR", "T2starw"]
        .into_iter()
        .find(|c| *c == dernier)
}

fn est_nifti(nom: &str) -> bool {
    nom.ends_with(".nii") || nom.ends_with(".nii.gz")
}

/// Rôle d'un chemin : d'après le nom (suffixes et `desc-` du contrat), sinon par la géométrie pour un NIfTI
/// (pile : voxels nettement plus épais dans un axe, ou peu de coupes ; volume : à peu près isotrope).
pub fn deviner(chemin: &Path) -> Role {
    if chemin.is_dir() {
        return if est_run(chemin) { Role::Run } else { Role::AChoisir };
    }
    let nom_complet = chemin.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let base = sans_extension(chemin);
    let hemi = entite(&base, "hemi").map(str::to_owned);
    let dernier = base.rsplit('_').next().unwrap_or_default().to_owned();
    if nom_complet.ends_with(".surf.gii") {
        return Role::Surface { nom: dernier, hemi };
    }
    if nom_complet.ends_with(".shape.gii") || nom_complet.ends_with(".func.gii") {
        return Role::Champ { nom: dernier, hemi };
    }
    if nom_complet.ends_with(".tsv") {
        let desc = entite(&base, "desc").unwrap_or_default();
        return match dernier.as_str() {
            "motion" => Role::Mouvement,
            "slicequality" if desc == "acq" => Role::QualiteAcquisition,
            "slicequality" => Role::Qualite,
            "dseg" => Role::Etiquettes,
            "surfqc" => Role::ControleSurfaces,
            _ if desc == "surfqc" => Role::ControleSurfaces,
            _ => Role::AChoisir,
        };
    }
    if !est_nifti(&nom_complet) {
        return Role::AChoisir;
    }
    let desc = entite(&base, "desc").unwrap_or_default();
    match dernier.as_str() {
        "mask" => return Role::Masque,
        "dseg" | "seg" | "labels" => return Role::Segmentation,
        _ => {}
    }
    if desc.starts_with("svr") || desc.contains("recon") {
        return Role::Volume;
    }
    if contraste_du_nom(&base).is_some() && desc.is_empty() {
        return Role::Pile;
    }
    match guioxide_data::lire_geometrie(chemin) {
        Ok((dims, affine)) => {
            let t = guioxide_geom::Affine::tailles(&affine);
            let (min, max) = t
                .iter()
                .fold((f64::INFINITY, 0.0f64), |(a, b), x| (a.min(*x), b.max(*x)));
            let peu_de_coupes = dims.iter().min().copied().unwrap_or(0) < 40;
            if max > 1.8 * min || peu_de_coupes {
                Role::Pile
            } else {
                Role::Volume
            }
        }
        Err(_) => Role::AChoisir,
    }
}

/// Étiquette d'essai par défaut : le dossier qui contient le fichier, en sautant `anat`, `ses-*` et `sub-*`.
fn etiquette_par_defaut(chemin: &Path) -> String {
    chemin
        .ancestors()
        .skip(1)
        .filter_map(|d| d.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .find(|n| n != "anat" && !n.starts_with("ses-") && !n.starts_with("sub-"))
        .unwrap_or_default()
}

/// Pile d'un masque : par le nom (`…_acq-ax_run-1_desc-brain_mask` ↔ `…_acq-ax_run-1_T2w`), sinon la seule pile de
/// même grille.
fn pile_du_masque(masque: &Path, piles: &[Pile]) -> Option<String> {
    let base = sans_extension(masque);
    let entites_masque: Vec<&str> = base
        .split('_')
        .filter(|p| !p.starts_with("desc-") && *p != "mask")
        .collect();
    let par_nom = piles.iter().find(|p| {
        let entites_pile: Vec<&str> = p
            .nom
            .strip_suffix(&format!("_{}", p.contraste))
            .unwrap_or(&p.nom)
            .split('_')
            .collect();
        entites_pile == entites_masque
    });
    if let Some(p) = par_nom {
        return Some(p.nom.clone());
    }
    let grille = guioxide_data::lire_geometrie(masque).ok()?;
    let memes: Vec<&Pile> = piles
        .iter()
        .filter(|p| guioxide_data::lire_geometrie(&p.chemin).is_ok_and(|g| meme_grille(&g, &grille)))
        .collect();
    match memes[..] {
        [p] => Some(p.nom.clone()),
        _ => None,
    }
}

fn meme_grille(a: &([usize; 3], guioxide_geom::Affine), b: &([usize; 3], guioxide_geom::Affine)) -> bool {
    a.0 == b.0
        && a.1
            .0
            .iter()
            .flatten()
            .zip(b.1.0.iter().flatten())
            .all(|(x, y)| (x - y).abs() < 1e-3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(nom: &str) -> Role {
        deviner(Path::new(nom))
    }

    #[test]
    fn roles_des_noms_du_contrat() {
        assert_eq!(r("sub-01_ses-01_acq-ax_run-1_T2w.nii.gz"), Role::Pile);
        assert_eq!(r("sub-01_ses-01_acq-ax_run-1_desc-brain_mask.nii.gz"), Role::Masque);
        assert_eq!(r("sub-01_ses-01_desc-svr_T2w.nii.gz"), Role::Volume);
        assert_eq!(r("sub-01_ses-01_desc-svr_motion.tsv"), Role::Mouvement);
        assert_eq!(r("sub-01_ses-01_desc-svr_slicequality.tsv"), Role::Qualite);
        assert_eq!(r("sub-01_ses-01_desc-acq_slicequality.tsv"), Role::QualiteAcquisition);
        assert_eq!(r("sub-01_ses-01_desc-bounti_dseg.nii.gz"), Role::Segmentation);
        assert_eq!(r("sub-01_ses-01_desc-bounti_dseg.tsv"), Role::Etiquettes);
        assert_eq!(
            r("sub-01_ses-01_hemi-L_pial.surf.gii"),
            Role::Surface {
                nom: "pial".into(),
                hemi: Some("L".into())
            }
        );
        assert_eq!(
            r("sub-01_ses-01_white.surf.gii"),
            Role::Surface {
                nom: "white".into(),
                hemi: None
            }
        );
        assert_eq!(
            r("sub-01_ses-01_hemi-R_curv.shape.gii"),
            Role::Champ {
                nom: "curv".into(),
                hemi: Some("R".into())
            }
        );
        assert_eq!(r("sub-01_ses-01_desc-surfqc.tsv"), Role::ControleSurfaces);
    }

    #[test]
    fn noms_quelconques() {
        assert_eq!(r("notes.txt"), Role::AChoisir);
        assert_eq!(r("resultats.tsv"), Role::AChoisir);
        assert_eq!(r("masque_mask.nii"), Role::Masque);
        // NIfTI au nom quelconque et illisible : à choisir.
        assert_eq!(r("/inexistant/volume_test.nii.gz"), Role::AChoisir);
    }

    #[test]
    fn codes_aller_retour() {
        for role in Role::proposes().into_iter().chain([Role::Champ {
            nom: "sulc".into(),
            hemi: None,
        }]) {
            assert_eq!(Role::depuis_code(&role.code()), Some(role.clone()), "{role}");
        }
        assert_eq!(Role::depuis_code("tractographie"), None);
        assert_eq!(Role::depuis_code("surface::L"), None);
    }

    fn fichier(dossier: &Path, nom: &str) -> PathBuf {
        let c = dossier.join(nom);
        std::fs::create_dir_all(c.parent().unwrap()).unwrap();
        std::fs::write(&c, b"x").unwrap();
        c
    }

    #[test]
    fn dossier_parcouru_masques_rattaches_essais() {
        let d = tempfile::tempdir().unwrap();
        let racine = d.path().canonicalize().unwrap();
        let pile = Pile {
            chemin: racine.join("sub-01_ses-01_acq-ax_run-1_T2w.nii.gz"),
            nom: "sub-01_ses-01_acq-ax_run-1_T2w".into(),
            contraste: "T2w".into(),
        };
        let essai_a = racine.join("essai-a");
        fichier(
            &essai_a,
            "medx-fetalbet/sub-01/ses-01/anat/sub-01_ses-01_acq-ax_run-1_desc-brain_mask.nii.gz",
        );
        fichier(
            &essai_a,
            "medx-svr/sub-01/ses-01/anat/sub-01_ses-01_desc-svr_T2w.nii.gz",
        );
        fichier(&essai_a, "medx-svr/sub-01/ses-01/anat/sub-01_ses-01_desc-svr_T2w.json");
        fichier(&essai_a, "journal.txt");
        // Trop profond : medx-svr/sub-01/ses-01/anat/extra/ est au quatrième niveau.
        fichier(
            &essai_a,
            "medx-svr/sub-01/ses-01/anat/extra/sub-01_ses-01_desc-svr_motion.tsv",
        );
        let run = racine.join("run-001");
        fichier(&run, "status.json");
        let volume_b = fichier(&racine.join("essai-b"), "sub-01_ses-01_desc-svr_T2w.nii.gz");

        let mut ajouts = Ajouts::default();
        let n = ajouts.ajouter(
            &[essai_a.clone(), run.clone(), volume_b.clone()],
            std::slice::from_ref(&pile),
        );
        assert_eq!(n, 4, "{:#?}", ajouts.fichiers);
        let roles: Vec<&Role> = ajouts.fichiers.iter().map(|a| &a.role).collect();
        assert_eq!(roles, [&Role::Masque, &Role::Volume, &Role::Run, &Role::Volume]);
        assert_eq!(ajouts.fichiers[0].pile.as_deref(), Some(pile.nom.as_str()));
        assert_eq!(
            ajouts.masque_de(&pile.nom).map(|a| a.etiquette.as_str()),
            Some("medx-fetalbet")
        );
        assert_eq!(ajouts.fichiers[3].etiquette, "essai-b");
        assert_eq!(ajouts.runs(), [("run-001".to_owned(), run)]);

        // Deux volumes : le dernier ajouté s'affiche, puis le choisi.
        assert_eq!(ajouts.choisi(&Role::Volume).unwrap().chemin, volume_b);
        assert_eq!(ajouts.rivaux(1), [1, 3]);
        ajouts.choisir(1);
        assert!(ajouts.est_choisi(1) && !ajouts.est_choisi(3));
        assert!(
            ajouts.contient(
                &ajouts.fichiers[1]
                    .chemin
                    .with_file_name("sub-01_ses-01_desc-svr_T2w.json")
            )
        );

        // Ajouter deux fois le même fichier ne change rien.
        assert_eq!(ajouts.ajouter(std::slice::from_ref(&volume_b), &[]), 0);

        // Retrait : le choix suit les indices.
        ajouts.retirer(0);
        assert!(ajouts.est_choisi(0));
        assert_eq!(ajouts.choisi(&Role::Volume).unwrap().etiquette, "medx-svr");

        // Changement de rôle.
        ajouts.changer_role(2, Role::Segmentation, &[]);
        assert_eq!(ajouts.choisi(&Role::Segmentation).unwrap().chemin, volume_b);
    }

    #[test]
    fn fichier_des_ajouts_aller_retour() {
        let d = tempfile::tempdir().unwrap();
        let racine = d.path().join("derivatives/guioxide");
        let chemin = racine.join("sub-01/ses-01/sub-01_ses-01_desc-ajouts.json");
        assert_eq!(Ajouts::lire(&chemin).unwrap(), Ajouts::default());
        let mut ajouts = Ajouts::default();
        let vol = fichier(d.path(), "a/v_desc-svr_T2w.nii.gz");
        let seg = fichier(d.path(), "b/s_desc-bounti_dseg.nii.gz");
        ajouts.ajouter(&[vol, seg], &[]);
        ajouts.fichiers[0].etiquette = "essai s2v".into();
        ajouts.choisir(0);
        ajouts.ecrire(&chemin, &racine).unwrap();
        assert_eq!(Ajouts::lire(&chemin).unwrap(), ajouts);
        assert!(racine.join("dataset_description.json").is_file());
        // Plus d'ajout : le fichier est retiré.
        Ajouts::default().ecrire(&chemin, &racine).unwrap();
        assert!(!chemin.exists());
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        std::fs::write(&chemin, r#"{"fichiers": [{"chemin": "/x", "role": "hologramme"}]}"#).unwrap();
        assert!(Ajouts::lire(&chemin).unwrap_err().to_string().contains("hologramme"));
        let abime = std::fs::read_to_string(&chemin).unwrap();
        for a in [&ajouts, &Ajouts::default()] {
            let e = a.ecrire(&chemin, &racine).unwrap_err().to_string();
            assert!(e.contains("rien n'est enregistré"), "{e}");
            assert_eq!(std::fs::read_to_string(&chemin).unwrap(), abime);
        }
    }
}
