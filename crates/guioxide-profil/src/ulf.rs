//! Sortie de `medx ulf` : un dossier par exécution, hors BIDS (medoxide, `docs/ULF.md`, « S1.1 »).
//!
//! Noms de fichiers repris de `medoxide_core::contrat` (`ULF_VOLUMES`, `ULF_TABLE`, `ULF_RECALAGE`, `ULF_ETAPE1`,
//! `ULF_PROVENANCE`), pas encore sur la révision de medoxide épinglée par guioxide : à lire de là quand elle avancera.

use std::io::Read;
use std::path::{Path, PathBuf};

use guioxide_bids::EtatEtape;
use guioxide_data::Tableau;
use serde_json::Value;

use crate::Vue;

/// Volumes super-résolus : (α affiché, nom de fichier). u + α (z − u), à 1 mm.
pub const VOLUMES_SR: [(&str, &str); 2] = [("1", "sr_a1.nii.gz"), ("0,5", "sr_a0.5.nii.gz")];
/// Écarts aux données par plan et par α, σ, poids, gains, durées.
const TABLE: &str = "sr.tsv";
/// Recalage des plans (HDF5).
const RECALAGE: &str = "recalage.h5";
/// Dossier des sorties de l'étape 1, une par plan (`etape1/<plan>.h5`).
const ETAPE1: &str = "etape1";
/// Provenance de l'exécution.
const PROVENANCE: &str = "provenance.json";

/// Un petit fichier lu une fois.
#[derive(Clone, Debug, Default)]
pub enum Lu<T> {
    #[default]
    Absent,
    Lu(T),
    Erreur(String),
}

impl<T> Lu<T> {
    pub fn lu(&self) -> Option<&T> {
        match self {
            Lu::Lu(v) => Some(v),
            _ => None,
        }
    }

    pub fn erreur(&self) -> Option<&str> {
        match self {
            Lu::Erreur(e) => Some(e),
            _ => None,
        }
    }
}

/// Vrai si `chemin` est un dossier de sortie de `medx ulf` : `provenance.json`, et un volume super-résolu ou le
/// dossier de l'étape 1.
pub fn est_sortie_ulf(chemin: &Path) -> bool {
    chemin.join(PROVENANCE).is_file()
        && (VOLUMES_SR.iter().any(|(_, n)| chemin.join(n).is_file()) || chemin.join(ETAPE1).is_dir())
}

/// Fichier qui signe un dossier de séance Spinloop importée (`spinloop-data`).
pub const MANIFESTE_SPINLOOP: &str = "manifest.json";

/// Les acquisitions d'une séance Spinloop importée : les sous-dossiers `acq-NN_<slug>` qui ont un `raw.h5`, triés.
/// Vide si `chemin` n'a pas de `manifest.json`.
pub fn acquisitions_spinloop(chemin: &Path) -> Vec<String> {
    if !chemin.join(MANIFESTE_SPINLOOP).is_file() {
        return Vec::new();
    }
    let mut noms: Vec<String> = std::fs::read_dir(chemin)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("raw.h5").is_file())
        .filter_map(|e| e.file_name().to_str().map(str::to_owned))
        .filter(|n| n.starts_with("acq-"))
        .collect();
    noms.sort();
    noms
}

/// Vrai si `chemin` est un dossier de séance Spinloop importée (`manifest.json` et au moins un `acq-*/raw.h5`), que
/// `medx ulf` lit tel quel (il n'en garde que les acquisitions au contrat multiplane-1).
pub fn est_seance_spinloop(chemin: &Path) -> bool {
    !acquisitions_spinloop(chemin).is_empty()
}

/// Ce que `provenance.json` dit de l'exécution (les champs absents restent vides).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Provenance {
    /// Outil (`medx ulf`), version et commit de medoxide.
    pub outil: String,
    pub version: String,
    pub commit: Option<String>,
    pub ligne_de_commande: Vec<String>,
    /// Dispositif de calcul (`cuda`, `metal`, `cpu`).
    pub dispositif: String,
    /// Plans de la séance (`yz`, `xy`, `zx`).
    pub plans: Vec<String>,
    /// Acquisitions ISMRMRD lues, avec leur SHA-256.
    pub entrees: Vec<(PathBuf, String)>,
    /// Durées par étape, en secondes, par ordre alphabétique des clés (`registration`, `stage1 xy`, `total`…).
    pub durees: Vec<(String, f64)>,
    /// Le document entier, pour ce que l'interface ne détaille pas.
    pub brut: Value,
}

impl Provenance {
    pub fn depuis_json(v: Value) -> Provenance {
        let texte = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let liste = |v: &Value| -> Vec<String> {
            v.as_array()
                .map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default()
        };
        let entrees = v["inputs"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|e| (PathBuf::from(texte(&e["path"])), texte(&e["sha256"])))
                    .collect()
            })
            .unwrap_or_default();
        let mut durees = Vec::new();
        if let Some(d) = v["durations_s"].as_object() {
            for (cle, valeur) in d {
                match valeur {
                    Value::Object(par_plan) => {
                        for (plan, s) in par_plan {
                            if let Some(s) = s.as_f64() {
                                durees.push((format!("{cle} {plan}"), s));
                            }
                        }
                    }
                    autre => {
                        if let Some(s) = autre.as_f64() {
                            durees.push((cle.clone(), s));
                        }
                    }
                }
            }
        }
        Provenance {
            outil: texte(&v["tool"]),
            version: texte(&v["medoxide"]["version"]),
            commit: v["medoxide"]["commit"].as_str().map(str::to_owned),
            ligne_de_commande: liste(&v["command_line"]),
            dispositif: texte(&v["device"]),
            plans: liste(&v["planes"]),
            entrees,
            durees,
            brut: v,
        }
    }
}

/// Une ligne de `sr.tsv`.
#[derive(Clone, Debug, PartialEq)]
pub struct Grandeur {
    pub nom: String,
    /// Plan (`xy`…) ; vide pour une grandeur globale.
    pub plan: String,
    /// α ; vide si la grandeur n'en dépend pas.
    pub alpha: String,
    pub valeur: f64,
}

/// Le dossier de sortie d'une exécution de `medx ulf`, lu à l'ouverture (fichiers légers seulement ; les volumes se
/// lisent à l'affichage).
#[derive(Clone, Debug)]
pub struct SortieUlf {
    pub dossier: PathBuf,
    /// Nom du dossier, affiché comme nom de la séance.
    pub nom: String,
    pub provenance: Lu<Provenance>,
    pub table: Lu<Vec<Grandeur>>,
}

impl SortieUlf {
    /// Lit le dossier `dossier` (voir [`est_sortie_ulf`]).
    pub fn lire(dossier: &Path) -> SortieUlf {
        let dossier = dossier.canonicalize().unwrap_or_else(|_| dossier.to_path_buf());
        let provenance = match std::fs::read_to_string(dossier.join(PROVENANCE)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Lu::Absent,
            Err(e) => Lu::Erreur(format!("{PROVENANCE} : {e}")),
            Ok(t) => match serde_json::from_str(&t) {
                Ok(v) => Lu::Lu(Provenance::depuis_json(v)),
                Err(e) => Lu::Erreur(format!("{PROVENANCE} : {e}")),
            },
        };
        let chemin_table = dossier.join(TABLE);
        let table = if chemin_table.is_file() {
            match Tableau::lire(&chemin_table) {
                Ok(t) => lire_grandeurs(&t).map_or_else(|e| Lu::Erreur(format!("{TABLE} : {e}")), Lu::Lu),
                Err(e) => Lu::Erreur(e.to_string()),
            }
        } else {
            Lu::Absent
        };
        let nom = dossier.file_name().unwrap_or_default().to_string_lossy().into_owned();
        SortieUlf {
            dossier,
            nom,
            provenance,
            table,
        }
    }

    /// Chemin du volume super-résolu d'indice `i` dans [`VOLUMES_SR`].
    pub fn volume(&self, i: usize) -> PathBuf {
        self.dossier.join(VOLUMES_SR[i].1)
    }

    pub fn recalage(&self) -> PathBuf {
        self.dossier.join(RECALAGE)
    }

    /// Plans de la séance : ceux de la provenance, sinon ceux trouvés dans `etape1/`.
    pub fn plans(&self) -> Vec<String> {
        if let Some(p) = self.provenance.lu().filter(|p| !p.plans.is_empty()) {
            return p.plans.clone();
        }
        let mut plans: Vec<String> = std::fs::read_dir(self.dossier.join(ETAPE1))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let nom = e.file_name().to_string_lossy().into_owned();
                nom.strip_suffix(".h5").map(str::to_owned)
            })
            .collect();
        plans.sort();
        plans
    }

    /// Sortie de l'étape 1 du plan `plan`.
    pub fn etape1(&self, plan: &str) -> PathBuf {
        self.dossier.join(ETAPE1).join(format!("{plan}.h5"))
    }

    /// État de l'étape montrée par `vue` : étape 1 de chaque plan et recalage pour l'acquisition, les deux volumes pour
    /// la super-résolution. Aucun fichier → non faite, tous → terminée, une partie → en cours, illisible → erreur.
    pub fn etat(&self, vue: Vue) -> EtatEtape {
        let fichiers: Vec<PathBuf> = match vue {
            Vue::AcquisitionUlf => {
                if let Some(e) = self.provenance.erreur() {
                    return EtatEtape::Erreur(e.to_owned());
                }
                let mut f: Vec<PathBuf> = self.plans().iter().map(|p| self.etape1(p)).collect();
                f.push(self.recalage());
                f
            }
            Vue::SuperResolution => (0..VOLUMES_SR.len()).map(|i| self.volume(i)).collect(),
            _ => return EtatEtape::NonFaite,
        };
        selon_fichiers(&fichiers)
    }

    /// Écarts aux données de chaque plan pour chaque α (`ecart_aux_donnees`), dans l'ordre de la table.
    pub fn ecarts(&self) -> Vec<&Grandeur> {
        self.grandeurs(|g| g.nom == "ecart_aux_donnees")
    }

    /// σ, poids et gain de chaque plan.
    pub fn par_plan(&self) -> Vec<&Grandeur> {
        self.grandeurs(|g| g.nom != "ecart_aux_donnees" && !g.plan.is_empty())
    }

    /// Grandeurs globales (ρ, σ_HR, σ_y, durées).
    pub fn globales(&self) -> Vec<&Grandeur> {
        self.grandeurs(|g| g.plan.is_empty())
    }

    fn grandeurs(&self, garder: impl Fn(&Grandeur) -> bool) -> Vec<&Grandeur> {
        self.table
            .lu()
            .map(|t| t.iter().filter(|g| garder(g)).collect())
            .unwrap_or_default()
    }
}

/// Lignes `grandeur  plan  alpha  valeur` de `sr.tsv`.
fn lire_grandeurs(t: &Tableau) -> Result<Vec<Grandeur>, String> {
    for c in ["grandeur", "plan", "alpha", "valeur"] {
        if t.colonne(c).is_none() {
            return Err(format!("colonne « {c} » absente"));
        }
    }
    (0..t.lignes.len())
        .map(|i| {
            let texte = |c: &str| t.valeur(i, c).unwrap_or_default().to_owned();
            let valeur = texte("valeur");
            Ok(Grandeur {
                nom: texte("grandeur"),
                plan: texte("plan"),
                alpha: texte("alpha"),
                valeur: valeur
                    .parse()
                    .map_err(|_| format!("ligne {} : valeur « {valeur} » illisible", i + 2))?,
            })
        })
        .collect()
}

fn selon_fichiers(fichiers: &[PathBuf]) -> EtatEtape {
    let mut presents = 0;
    for f in fichiers.iter().filter(|f| f.exists()) {
        if let Err(e) = verifier(f) {
            return EtatEtape::Erreur(format!("{} : {e}", f.display()));
        }
        presents += 1;
    }
    match presents {
        0 => EtatEtape::NonFaite,
        n if n == fichiers.len() => EtatEtape::Terminee,
        _ => EtatEtape::EnCours,
    }
}

/// Contrôle léger : non vide, signature gzip (`.gz`) ou HDF5 (`.h5`).
fn verifier(chemin: &Path) -> Result<(), &'static str> {
    let mut debut = [0u8; 8];
    let lus = std::fs::File::open(chemin)
        .and_then(|mut f| f.read(&mut debut))
        .map_err(|_| "illisible")?;
    let debut = &debut[..lus];
    let nom = chemin.to_string_lossy();
    if debut.is_empty() {
        Err("fichier vide")
    } else if nom.ends_with(".gz") && !debut.starts_with(&[0x1f, 0x8b]) {
        Err("pas un fichier gzip")
    } else if nom.ends_with(".h5") && !debut.starts_with(b"\x89HDF\r\n\x1a\n") {
        Err("pas un fichier HDF5")
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HDF5: &[u8] = b"\x89HDF\r\n\x1a\n";
    const GZIP: &[u8] = &[0x1f, 0x8b, 8, 0];

    const PROVENANCE_ESSAI: &str = r#"{
        "tool": "medx ulf",
        "medoxide": {"version": "0.1.0", "commit": "7c8c34032fc2"},
        "command_line": ["medx", "ulf", "seance", "-o", "sortie"],
        "device": "cuda",
        "planes": ["yz", "xy", "zx"],
        "inputs": [{"path": "seance/yz_pos.h5", "sha256": "ab"}],
        "durations_s": {"stage1": {"xy": 179.0, "yz": 169.0}, "registration": 3781.0, "total": 7111.0}
    }"#;

    fn sortie(volumes: usize, plans: &[&str], recalage: bool) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(PROVENANCE), PROVENANCE_ESSAI).unwrap();
        for (_, n) in &VOLUMES_SR[..volumes] {
            std::fs::write(d.path().join(n), GZIP).unwrap();
        }
        std::fs::create_dir(d.path().join(ETAPE1)).unwrap();
        for p in plans {
            std::fs::write(d.path().join(ETAPE1).join(format!("{p}.h5")), HDF5).unwrap();
        }
        if recalage {
            std::fs::write(d.path().join(RECALAGE), HDF5).unwrap();
        }
        std::fs::write(
            d.path().join(TABLE),
            "grandeur\tplan\talpha\tvaleur\necart_aux_donnees\txy\t1\t0.12\necart_aux_donnees\txy\t0.5\t0.10\n\
             sigma\txy\t\t0.03\ngain\txy\t\t1.1\nrho\t\t\t0.8\nsecondes_totales\t\t\t7111\n",
        )
        .unwrap();
        d
    }

    #[test]
    fn reconnait_une_sortie_de_medx_ulf() {
        let d = sortie(2, &["yz"], true);
        assert!(est_sortie_ulf(d.path()));
        let vide = tempfile::tempdir().unwrap();
        assert!(!est_sortie_ulf(vide.path()));
        std::fs::write(vide.path().join(PROVENANCE), "{}").unwrap();
        assert!(!est_sortie_ulf(vide.path()), "provenance seule : pas une sortie ULF");
    }

    #[test]
    fn reconnait_une_seance_spinloop() {
        let d = tempfile::tempdir().unwrap();
        for n in ["acq-02_mp1-yz-reg", "acq-01_n-noise-t1w", "autre"] {
            std::fs::create_dir(d.path().join(n)).unwrap();
            std::fs::write(d.path().join(n).join("raw.h5"), "").unwrap();
        }
        std::fs::create_dir(d.path().join("acq-03_vide")).unwrap();
        assert!(!est_seance_spinloop(d.path()), "sans manifest.json : pas une séance");
        std::fs::write(d.path().join(MANIFESTE_SPINLOOP), "{}").unwrap();
        assert!(est_seance_spinloop(d.path()));
        assert_eq!(
            acquisitions_spinloop(d.path()),
            ["acq-01_n-noise-t1w", "acq-02_mp1-yz-reg"]
        );
    }

    #[test]
    fn lit_la_provenance() {
        let d = sortie(2, &[], false);
        let s = SortieUlf::lire(d.path());
        let p = s.provenance.lu().unwrap();
        assert_eq!(p.outil, "medx ulf");
        assert_eq!(p.commit.as_deref(), Some("7c8c34032fc2"));
        assert_eq!(p.dispositif, "cuda");
        assert_eq!(s.plans(), ["yz", "xy", "zx"]);
        assert_eq!(p.entrees, [(PathBuf::from("seance/yz_pos.h5"), "ab".to_owned())]);
        assert_eq!(
            p.durees,
            [
                ("registration".to_owned(), 3781.0),
                ("stage1 xy".to_owned(), 179.0),
                ("stage1 yz".to_owned(), 169.0),
                ("total".to_owned(), 7111.0)
            ]
        );
    }

    #[test]
    fn lit_la_table() {
        let d = sortie(2, &[], false);
        let s = SortieUlf::lire(d.path());
        let ecarts: Vec<(&str, &str, f64)> = s
            .ecarts()
            .iter()
            .map(|g| (g.plan.as_str(), g.alpha.as_str(), g.valeur))
            .collect();
        assert_eq!(ecarts, [("xy", "1", 0.12), ("xy", "0.5", 0.10)]);
        assert_eq!(s.par_plan().len(), 2);
        assert_eq!(
            s.globales().iter().map(|g| g.nom.as_str()).collect::<Vec<_>>(),
            ["rho", "secondes_totales"]
        );
    }

    #[test]
    fn table_illisible_signalee() {
        let d = sortie(2, &[], false);
        std::fs::write(d.path().join(TABLE), "grandeur\tplan\talpha\tvaleur\nrho\t\t\tabc\n").unwrap();
        assert!(SortieUlf::lire(d.path()).table.erreur().unwrap().contains("abc"));
    }

    #[test]
    fn etats_des_deux_etapes() {
        let d_complet = sortie(2, &["yz", "xy", "zx"], true);
        let complet = SortieUlf::lire(d_complet.path());
        assert_eq!(complet.etat(Vue::AcquisitionUlf), EtatEtape::Terminee);
        assert_eq!(complet.etat(Vue::SuperResolution), EtatEtape::Terminee);

        let d = sortie(1, &["yz"], false);
        let partiel = SortieUlf::lire(d.path());
        assert_eq!(partiel.etat(Vue::AcquisitionUlf), EtatEtape::EnCours);
        assert_eq!(partiel.etat(Vue::SuperResolution), EtatEtape::EnCours);

        std::fs::write(d.path().join(VOLUMES_SR[0].1), b"pas gzip").unwrap();
        assert!(matches!(partiel.etat(Vue::SuperResolution), EtatEtape::Erreur(_)));

        let d_rien = sortie(0, &[], false);
        let rien = SortieUlf::lire(d_rien.path());
        assert_eq!(rien.etat(Vue::SuperResolution), EtatEtape::NonFaite);
        assert_eq!(rien.etat(Vue::AcquisitionUlf), EtatEtape::NonFaite);
    }

    #[test]
    fn provenance_illisible_met_l_acquisition_en_erreur() {
        let d = sortie(2, &["yz"], true);
        std::fs::write(d.path().join(PROVENANCE), "{").unwrap();
        let s = SortieUlf::lire(d.path());
        assert!(matches!(s.etat(Vue::AcquisitionUlf), EtatEtape::Erreur(_)));
        // Plans repris de etape1/ quand la provenance manque.
        assert_eq!(s.plans(), ["yz"]);
    }
}
