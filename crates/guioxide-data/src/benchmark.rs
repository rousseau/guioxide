//! Benchmark de gyroxide (`docs/donnees.md`, section 4 bis) : un dossier `<travail>/<jeu>/` par jeu, avec `rapport.tsv`
//! (une ligne par âge et par bras), `provenance.json` et le jeu BIDS de l'atlas sous `bids/`.
//!
//! Le dossier ouvert est soit celui d'un jeu (il contient `rapport.tsv`), soit le dossier de travail qui en contient
//! plusieurs. Les colonnes de mesures sont lues telles qu'elles viennent : leur titre et leur sens (plus bas, viser 1,
//! plus haut) sont pris dans `rapport.json` s'il existe, sinon dans la table connue de `tools/scorecard_table.py`.

use std::path::{Path, PathBuf};

use crate::{ErreurDonnees, Tableau};

/// Colonnes d'identification de `rapport.tsv` ; toutes les autres sont des mesures.
const IDENTIFIANTS: [&str; 5] = ["jeu", "unite", "age", "t", "label"];

/// Ce qui est meilleur pour une mesure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sens {
    /// Plus petit vaut mieux (écart, éléments retournés).
    Bas,
    /// Viser 1 (rapport à l'atlas).
    Un,
    /// Plus grand vaut mieux (corrélation).
    Haut,
    /// Inconnu : affiché sans jugement.
    Neutre,
}

impl Sens {
    fn depuis(texte: &str) -> Sens {
        match texte {
            "bas" => Sens::Bas,
            "un" => Sens::Un,
            "haut" => Sens::Haut,
            _ => Sens::Neutre,
        }
    }

    /// Écart à l'idéal, positif ou nul, pour classer deux valeurs (`None` : pas de jugement).
    pub fn ecart(self, v: f64) -> Option<f64> {
        match self {
            Sens::Bas => Some(v.abs()),
            Sens::Un => Some((v - 1.0).abs()),
            Sens::Haut => Some(1.0 - v),
            Sens::Neutre => None,
        }
    }
}

/// Une colonne de mesure de `rapport.tsv`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesure {
    /// Nom de la colonne (`gi.ratio`).
    pub colonne: String,
    pub titre: String,
    pub sens: Sens,
}

/// Mesures connues (`tools/scorecard_table.py` et `tools/bench.py` de gyroxide, 15 décembre 2026).
const CONNUES: [(&str, &str, &str); 9] = [
    ("dev_rigid_mm.s50.rms", "écart rigide S⁵⁰, RMS (mm)", "bas"),
    ("dev_rigid_mm.vertex.rms", "écart rigide aux sommets, RMS (mm)", "bas"),
    ("curvature_corr", "corrélation de courbure", "haut"),
    ("fold_depth_mm.ratio", "profondeur des plis / atlas", "un"),
    ("area_mm2.ratio", "aire du cortex / atlas", "un"),
    ("gi.ratio", "IG / atlas", "un"),
    ("folding_index.ratio", "indice de plissement / atlas", "un"),
    ("thickness_mm.ratio", "épaisseur / atlas", "un"),
    ("diagnostics.n_inverted", "éléments retournés", "bas"),
];

impl Mesure {
    fn de(colonne: &str, descriptions: Option<&serde_json::Value>) -> Mesure {
        let decrite = descriptions.and_then(|d| d.get(colonne));
        let connue = CONNUES.iter().find(|(c, _, _)| *c == colonne);
        let titre = decrite
            .and_then(|d| d.get("Description"))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
            .or_else(|| connue.map(|(_, t, _)| (*t).to_owned()))
            .unwrap_or_else(|| colonne.to_owned());
        let sens = decrite
            .and_then(|d| d.get("Sens"))
            .and_then(|v| v.as_str())
            .map(Sens::depuis)
            .or_else(|| connue.map(|(_, _, s)| Sens::depuis(s)))
            .unwrap_or(Sens::Neutre);
        Mesure {
            colonne: colonne.to_owned(),
            titre,
            sens,
        }
    }
}

/// Une ligne de `rapport.tsv` : un âge, un bras.
#[derive(Clone, Debug, PartialEq)]
pub struct LigneBenchmark {
    /// Âge tel qu'écrit (label de la session BIDS `ses-<âge>`).
    pub age: String,
    /// Temps normalisé du manifeste (0 au début, 1 à la fin).
    pub t: Option<f64>,
    /// Bras (`measured`, `estimated`, `persistence`…).
    pub bras: String,
    /// Une valeur par mesure du jeu, dans l'ordre de [`JeuBenchmark::mesures`].
    pub valeurs: Vec<Option<f64>>,
}

impl LigneBenchmark {
    /// Âge numérique, pour trier.
    pub fn age_num(&self) -> Option<f64> {
        self.age.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().ok()
    }
}

/// Un jeu du benchmark.
#[derive(Clone, Debug)]
pub struct JeuBenchmark {
    pub nom: String,
    /// Unité des âges (`SG`, `JG`, `JPN`).
    pub unite: String,
    pub dossier: PathBuf,
    pub mesures: Vec<Mesure>,
    pub lignes: Vec<LigneBenchmark>,
    /// Commits des outils lus dans `provenance.json` (outil, commit).
    pub commits: Vec<(String, String)>,
    /// Racine BIDS de l'atlas (`bids/`), si elle existe.
    pub bids: Option<PathBuf>,
}

impl JeuBenchmark {
    /// Bras présents, dans l'ordre d'apparition.
    pub fn bras(&self) -> Vec<&str> {
        let mut bras: Vec<&str> = Vec::new();
        for l in &self.lignes {
            if !bras.contains(&l.bras.as_str()) {
                bras.push(&l.bras);
            }
        }
        bras
    }

    pub fn indice_mesure(&self, colonne: &str) -> Option<usize> {
        self.mesures.iter().position(|m| m.colonne == colonne)
    }

    /// Session BIDS de l'atlas pour une ligne : `sub-<jeu>/ses-<âge>`, si elle existe (`ses-26` vaut aussi pour un âge
    /// écrit `26.0`).
    pub fn session(&self, ligne: &LigneBenchmark) -> Option<PathBuf> {
        let sujet = self.bids.as_ref()?.join(format!("sub-{}", self.nom));
        let exacte = sujet.join(format!("ses-{}", ligne.age));
        if exacte.is_dir() {
            return Some(exacte);
        }
        let age = ligne.age_num()?;
        std::fs::read_dir(&sujet)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .find(|p| {
                let nom = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                nom.strip_prefix("ses-")
                    .and_then(|a| a.parse::<f64>().ok())
                    .is_some_and(|a| (a - age).abs() < 1e-9)
            })
    }

    /// Libellé de la session dans l'écran d'ouverture (`sub-crl / ses-26`), pour `--session`.
    pub fn libelle_session(&self, ligne: &LigneBenchmark) -> Option<String> {
        let ses = self.session(ligne)?;
        Some(format!("sub-{} / {}", self.nom, ses.file_name()?.to_string_lossy()))
    }
}

/// Lit un jeu : `<dossier>/rapport.tsv`, et à côté `rapport.json` et `provenance.json` s'ils existent.
pub fn lire_jeu_benchmark(dossier: &Path) -> Result<JeuBenchmark, ErreurDonnees> {
    let chemin = dossier.join("rapport.tsv");
    let tableau = Tableau::lire(&chemin)?;
    for c in ["age", "label"] {
        if tableau.colonne(c).is_none() {
            return Err(ErreurDonnees::format(&chemin, format!("colonne « {c} » absente")));
        }
    }
    let descriptions = lire_json(&dossier.join("rapport.json"));
    let mesures: Vec<Mesure> = tableau
        .colonnes
        .iter()
        .filter(|c| !IDENTIFIANTS.contains(&c.as_str()))
        .map(|c| Mesure::de(c, descriptions.as_ref()))
        .collect();
    let nombre = |i: usize, c: &str| tableau.valeur(i, c).and_then(|v| v.parse::<f64>().ok());
    let lignes = (0..tableau.lignes.len())
        .map(|i| LigneBenchmark {
            age: tableau.valeur(i, "age").unwrap_or("").to_owned(),
            t: nombre(i, "t"),
            bras: tableau.valeur(i, "label").unwrap_or("").to_owned(),
            valeurs: mesures.iter().map(|m| nombre(i, &m.colonne)).collect(),
        })
        .collect();
    let premier = |c: &str| (0..tableau.lignes.len()).find_map(|i| tableau.valeur(i, c));
    let nom_dossier = dossier
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nom = premier("jeu").map(str::to_owned).unwrap_or(nom_dossier);
    let unite = premier("unite").unwrap_or("").to_owned();
    let commits = lire_json(&dossier.join("provenance.json"))
        .map(|p| commits(&p))
        .unwrap_or_default();
    let bids = Some(dossier.join("bids")).filter(|b| b.join("dataset_description.json").is_file() || b.is_dir());
    Ok(JeuBenchmark {
        nom,
        unite,
        dossier: dossier.to_path_buf(),
        mesures,
        lignes,
        commits,
        bids,
    })
}

/// Lit un benchmark : le dossier d'un jeu, ou un dossier de travail dont chaque sous-dossier avec `rapport.tsv` est un
/// jeu (triés par nom). Un jeu illisible est rendu avec son erreur, sans empêcher les autres.
pub fn lire_benchmark(dossier: &Path) -> Result<Vec<Result<JeuBenchmark, ErreurDonnees>>, ErreurDonnees> {
    if dossier.join("rapport.tsv").is_file() {
        return Ok(vec![lire_jeu_benchmark(dossier)]);
    }
    let mut jeux: Vec<PathBuf> = std::fs::read_dir(dossier)
        .map_err(|e| ErreurDonnees::lecture(dossier, e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("rapport.tsv").is_file())
        .collect();
    jeux.sort();
    if jeux.is_empty() {
        return Err(ErreurDonnees::format(
            dossier,
            "aucun rapport.tsv ici ni dans un sous-dossier (sortie de `gyroxide bench --etapes …,report`)",
        ));
    }
    Ok(jeux.iter().map(|d| lire_jeu_benchmark(d)).collect())
}

/// Vrai si le dossier est un benchmark (jeu ou dossier de travail).
pub fn est_benchmark(dossier: &Path) -> bool {
    dossier.is_dir()
        && (dossier.join("rapport.tsv").is_file()
            || std::fs::read_dir(dossier)
                .map(|it| {
                    it.filter_map(Result::ok)
                        .any(|e| e.path().join("rapport.tsv").is_file())
                })
                .unwrap_or(false))
}

fn lire_json(chemin: &Path) -> Option<serde_json::Value> {
    serde_json::from_str(&std::fs::read_to_string(chemin).ok()?).ok()
}

/// Commits des outils dans `provenance.json` : paires `{"outil": "commit"}` de l'objet `commits` (un commit inconnu
/// vaut `null` et est ignoré).
fn commits(provenance: &serde_json::Value) -> Vec<(String, String)> {
    let mut sortie = Vec::new();
    if let Some(objet) = provenance.get("commits").and_then(|c| c.as_object()) {
        for (outil, c) in objet {
            if let Some(c) = c.as_str() {
                sortie.push((outil.clone(), c.to_owned()));
            }
        }
    }
    sortie
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAPPORT: &str = "jeu\tunite\tage\tt\tlabel\tdev_rigid_mm.s50.rms\tgi.ratio\tnouvelle\n\
        crl\tSG\t26\t0.3333\tmeasured\t0.81\t0.97\t\n\
        crl\tSG\t26\t0.3333\tpersistence\t1.4\t0.88\tn/a\n\
        crl\tSG\t21\t0.0000\tmeasured\t\t1.0\t3\n";

    fn jeu(racine: &Path, nom: &str, rapport: &str) -> PathBuf {
        let d = racine.join(nom);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("rapport.tsv"), rapport).unwrap();
        d
    }

    #[test]
    fn lit_un_rapport_et_ses_mesures() {
        let tmp = tempfile::tempdir().unwrap();
        let d = jeu(tmp.path(), "crl", RAPPORT);
        std::fs::create_dir_all(d.join("bids/sub-crl/ses-26")).unwrap();
        let j = lire_jeu_benchmark(&d).unwrap();
        assert_eq!((j.nom.as_str(), j.unite.as_str()), ("crl", "SG"));
        assert_eq!(j.mesures.len(), 3);
        assert_eq!(j.mesures[0].sens, Sens::Bas);
        assert_eq!(j.mesures[1].sens, Sens::Un);
        assert_eq!(
            (j.mesures[2].titre.as_str(), j.mesures[2].sens),
            ("nouvelle", Sens::Neutre)
        );
        assert_eq!(j.lignes.len(), 3);
        assert_eq!(j.lignes[0].valeurs, vec![Some(0.81), Some(0.97), None]);
        assert_eq!(j.lignes[2].valeurs[0], None, "valeur vide = absente");
        assert_eq!(j.bras(), vec!["measured", "persistence"]);
        assert!(j.session(&j.lignes[0]).is_some());
        assert_eq!(j.libelle_session(&j.lignes[0]).as_deref(), Some("sub-crl / ses-26"));
        assert!(j.session(&j.lignes[2]).is_none(), "ses-21 absente");
        assert_eq!(j.lignes[0].age_num(), Some(26.0));
    }

    #[test]
    fn age_decimal_et_provenance() {
        let tmp = tempfile::tempdir().unwrap();
        let d = jeu(tmp.path(), "crl", &RAPPORT.replace("\t26\t", "\t26.0\t"));
        std::fs::create_dir_all(d.join("bids/sub-crl/ses-26")).unwrap();
        std::fs::write(
            d.join("provenance.json"),
            r#"{"jeu": "crl", "commits": {"gyroxide": "4ea4a1a", "surfoxide": null}}"#,
        )
        .unwrap();
        let j = lire_jeu_benchmark(&d).unwrap();
        assert_eq!(j.lignes[0].age, "26.0");
        assert!(j.session(&j.lignes[0]).is_some_and(|s| s.ends_with("ses-26")));
        assert_eq!(j.commits, vec![("gyroxide".to_owned(), "4ea4a1a".to_owned())]);
    }

    #[test]
    fn rapport_json_prime_sur_la_table_connue() {
        let tmp = tempfile::tempdir().unwrap();
        let d = jeu(tmp.path(), "crl", RAPPORT);
        std::fs::write(
            d.join("rapport.json"),
            r#"{"gi.ratio": {"Description": "IG relatif", "Sens": "haut"}}"#,
        )
        .unwrap();
        let j = lire_jeu_benchmark(&d).unwrap();
        assert_eq!(j.mesures[1].titre, "IG relatif");
        assert_eq!(j.mesures[1].sens, Sens::Haut);
    }

    #[test]
    fn dossier_de_travail_a_plusieurs_jeux() {
        let tmp = tempfile::tempdir().unwrap();
        jeu(tmp.path(), "macaque", &RAPPORT.replace("crl\t", "macaqueonprc\t"));
        jeu(tmp.path(), "crl", RAPPORT);
        jeu(tmp.path(), "casse", "rien\n");
        std::fs::create_dir_all(tmp.path().join("vide")).unwrap();
        assert!(est_benchmark(tmp.path()));
        let jeux = lire_benchmark(tmp.path()).unwrap();
        assert_eq!(jeux.len(), 3);
        assert!(jeux[0].is_err(), "casse : colonnes absentes");
        assert_eq!(jeux[1].as_ref().unwrap().nom, "crl");
        assert_eq!(jeux[2].as_ref().unwrap().nom, "macaqueonprc");
        assert!(!est_benchmark(&tmp.path().join("vide")));
        assert!(lire_benchmark(&tmp.path().join("vide")).is_err());
    }

    #[test]
    fn ecart_a_l_ideal() {
        assert_eq!(Sens::Un.ecart(0.9).map(|e| (e * 10.0).round()), Some(1.0));
        assert_eq!(Sens::Bas.ecart(2.0), Some(2.0));
        assert_eq!(Sens::Haut.ecart(0.75), Some(0.25));
        assert_eq!(Sens::Neutre.ecart(1.0), None);
    }
}
