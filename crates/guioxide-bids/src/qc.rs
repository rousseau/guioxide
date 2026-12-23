//! Validation par l'opérateur : `derivatives/guioxide/sub-X/ses-Y/sub-X_ses-Y_desc-qc.json` (`docs/donnees.md`).
//!
//! Seule écriture de guioxide : ses propres annotations, jamais dans les dérivées des outils.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::{ErreurBids, Etape};

/// Avis de l'opérateur sur une étape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Avis {
    Valide,
    ARevoir,
    Rejete,
}

impl Avis {
    pub const TOUS: [Avis; 3] = [Avis::Valide, Avis::ARevoir, Avis::Rejete];

    /// Valeur dans le fichier.
    pub fn code(self) -> &'static str {
        match self {
            Avis::Valide => "valide",
            Avis::ARevoir => "a_revoir",
            Avis::Rejete => "rejete",
        }
    }

    pub fn libelle(self) -> &'static str {
        match self {
            Avis::Valide => "validé",
            Avis::ARevoir => "à revoir",
            Avis::Rejete => "rejeté",
        }
    }

    fn depuis_code(code: &str) -> Option<Avis> {
        Avis::TOUS.into_iter().find(|a| a.code() == code)
    }
}

/// Évaluation d'une étape.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluation {
    pub avis: Avis,
    pub note: String,
    pub operateur: String,
    /// Date ISO 8601 (UTC).
    pub date: String,
    /// Outil et version de la dérivée évaluée (`GeneratedBy`), si connus.
    pub outil: Option<String>,
    /// Motifs cochés (liste du profil), surtout pour « à revoir » et « rejeté ».
    pub motifs: Vec<String>,
}

/// Évaluations d'une session, par étape ; une étape absente n'est pas encore évaluée.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Qc {
    pub etapes: BTreeMap<String, Evaluation>,
}

/// Clé d'une étape dans le fichier.
pub fn cle(etape: Etape) -> &'static str {
    match etape {
        Etape::Examen => "examen",
        Etape::Reconstruction => "reconstruction",
        Etape::Surfaces => "surfaces",
        Etape::Simulation => "simulation",
    }
}

impl Qc {
    pub fn evaluation(&self, etape: Etape) -> Option<&Evaluation> {
        self.etapes.get(cle(etape))
    }

    /// Lit le fichier ; absent → aucune évaluation.
    pub fn lire(chemin: &Path) -> Result<Qc, ErreurBids> {
        if !chemin.exists() {
            return Ok(Qc::default());
        }
        let format = |m: String| ErreurBids::Format {
            chemin: chemin.to_path_buf(),
            message: m,
        };
        let texte = std::fs::read_to_string(chemin).map_err(|e| ErreurBids::lecture(chemin, e))?;
        let v: Value = serde_json::from_str(&texte).map_err(|e| format(e.to_string()))?;
        let objet = v.as_object().ok_or_else(|| format("objet JSON attendu".into()))?;
        let mut etapes = BTreeMap::new();
        for (etape, e) in objet {
            let texte_de = |c: &str| e[c].as_str().unwrap_or_default().to_owned();
            let avis = Avis::depuis_code(&texte_de("etat"))
                .ok_or_else(|| format(format!("{etape} : état « {} » inconnu", texte_de("etat"))))?;
            let outil = e["outil"].as_str().map(str::to_owned);
            let motifs = e["motifs"]
                .as_array()
                .map(|m| m.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default();
            etapes.insert(
                etape.clone(),
                Evaluation {
                    avis,
                    note: texte_de("note"),
                    operateur: texte_de("operateur"),
                    date: texte_de("date"),
                    outil,
                    motifs,
                },
            );
        }
        Ok(Qc { etapes })
    }

    /// Écrit le fichier de façon atomique (fichier temporaire puis renommage), et le `dataset_description.json` de
    /// `derivatives/guioxide/` s'il manque. `racine_guioxide` : le dossier `derivatives/guioxide`.
    /// Un fichier présent mais illisible n'est jamais remplacé (il peut contenir d'autres avis) : erreur.
    pub fn ecrire(&self, chemin: &Path, racine_guioxide: &Path) -> Result<(), ErreurBids> {
        Qc::lire(chemin).map_err(|e| non_remplace(chemin, &e))?;
        assurer_description(racine_guioxide)?;
        let mut objet = serde_json::Map::new();
        for (etape, e) in &self.etapes {
            let mut v = json!({"etat": e.avis.code(), "note": e.note, "operateur": e.operateur, "date": e.date});
            if let Some(o) = &e.outil {
                v["outil"] = json!(o);
            }
            if !e.motifs.is_empty() {
                v["motifs"] = json!(e.motifs);
            }
            objet.insert(etape.clone(), v);
        }
        ecrire_atomique(chemin, format!("{:#}\n", Value::Object(objet)))
    }
}

/// Journal de toutes les évaluations de l'étude : `derivatives/guioxide/qc.tsv`.
pub fn fichier_qc_tsv(racine_guioxide: &Path) -> std::path::PathBuf {
    racine_guioxide.join("qc.tsv")
}

const ENTETE_QC: &str = "date\tseance\tetape\tetat\tmotifs\tnote\toperateur\toutil\tgraine";

/// Ajoute une évaluation au journal `qc.tsv` (en-tête écrit à la création). `graine` : celle de l'ordre de revue
/// tiré au hasard dans l'espace Cohorte, s'il y en a un.
pub fn journaliser(
    chemin: &Path,
    seance: &str,
    etape: &str,
    e: &Evaluation,
    graine: Option<u64>,
) -> Result<(), ErreurBids> {
    use std::io::Write;
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d).map_err(|err| ErreurBids::lecture(d, err))?;
        assurer_description(d)?;
    }
    let propre = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let mut texte = String::new();
    if !chemin.exists() {
        texte.push_str(ENTETE_QC);
        texte.push('\n');
    }
    texte.push_str(&format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        e.date,
        propre(seance),
        propre(etape),
        e.avis.code(),
        propre(&e.motifs.join(",")),
        propre(&e.note),
        propre(&e.operateur),
        propre(e.outil.as_deref().unwrap_or("")),
        graine.map(|g| g.to_string()).unwrap_or_default(),
    ));
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(chemin)
        .and_then(|mut f| f.write_all(texte.as_bytes()))
        .map_err(|err| ErreurBids::lecture(chemin, err))
}

/// Refus de remplacer un fichier illisible.
pub(crate) fn non_remplace(chemin: &Path, erreur: &ErreurBids) -> ErreurBids {
    let message = match erreur {
        ErreurBids::Format { message, .. } => message.clone(),
        ErreurBids::Lecture { source, .. } => source.to_string(),
        e => e.to_string(),
    };
    ErreurBids::Format {
        chemin: chemin.to_path_buf(),
        message: format!("fichier illisible, rien n'est enregistré pour ne pas l'écraser ({message})"),
    }
}

/// Écrit `texte` dans `c` de façon atomique (fichier temporaire puis renommage), dossiers créés.
pub(crate) fn ecrire_atomique(c: &Path, texte: String) -> Result<(), ErreurBids> {
    let dossier = c.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dossier).map_err(|e| ErreurBids::lecture(dossier, e))?;
    let temporaire = c.with_extension("json.tmp");
    std::fs::write(&temporaire, texte).map_err(|e| ErreurBids::lecture(&temporaire, e))?;
    std::fs::rename(&temporaire, c).map_err(|e| ErreurBids::lecture(c, e))
}

/// Écrit le `dataset_description.json` de `derivatives/guioxide/` s'il manque.
pub(crate) fn assurer_description(racine_guioxide: &Path) -> Result<(), ErreurBids> {
    let description = racine_guioxide.join("dataset_description.json");
    if description.exists() {
        return Ok(());
    }
    let d = json!({
        "Name": "guioxide : validation par l'opérateur et fichiers ajoutés",
        "BIDSVersion": "1.9.0",
        "DatasetType": "derivative",
        "GeneratedBy": [{"Name": "guioxide", "Version": env!("CARGO_PKG_VERSION")}],
    });
    ecrire_atomique(&description, format!("{:#}\n", d))
}

/// Date et heure UTC actuelles, ISO 8601 à la seconde.
pub fn maintenant_iso() -> String {
    let s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    iso_depuis_secondes(s)
}

/// Secondes depuis l'époque → `AAAA-MM-JJTHH:MM:SSZ` (jours civils, algorithme de H. Hinnant).
pub fn iso_depuis_secondes(s: i64) -> String {
    let (jours, reste) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = jours + 719_468;
    let ere = z.div_euclid(146_097);
    let jde = z - ere * 146_097;
    let ade = (jde - jde / 1460 + jde / 36_524 - jde / 146_096) / 365;
    let jda = jde - (365 * ade + ade / 4 - ade / 100);
    let mp = (5 * jda + 2) / 153;
    let jour = jda - (153 * mp + 2) / 5 + 1;
    let mois = if mp < 10 { mp + 3 } else { mp - 9 };
    let an = ade + ere * 400 + i64::from(mois <= 2);
    format!(
        "{an:04}-{mois:02}-{jour:02}T{:02}:{:02}:{:02}Z",
        reste / 3600,
        reste / 60 % 60,
        reste % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_iso() {
        assert_eq!(iso_depuis_secondes(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_depuis_secondes(951_868_800), "2000-03-01T00:00:00Z");
        assert_eq!(iso_depuis_secondes(1_792_405_815), "2026-10-19T10:30:15Z");
        assert_eq!(iso_depuis_secondes(951_868_799), "2000-02-29T23:59:59Z");
    }

    #[test]
    fn aller_retour_et_description_du_derive() {
        let dir = tempfile::tempdir().unwrap();
        let racine = dir.path().join("derivatives/guioxide");
        let chemin = racine.join("sub-01/ses-01/sub-01_ses-01_desc-qc.json");
        assert_eq!(Qc::lire(&chemin).unwrap(), Qc::default(), "absent : rien d'évalué");

        let mut qc = Qc::default();
        qc.etapes.insert(
            cle(Etape::Examen).into(),
            Evaluation {
                avis: Avis::ARevoir,
                note: "pile coronale 2 bouge".into(),
                operateur: "FR".into(),
                date: "2026-10-20T10:12:00Z".into(),
                outil: Some("medx 0.1.0".into()),
                motifs: vec!["mouvement".into(), "champ coupé".into()],
            },
        );
        qc.ecrire(&chemin, &racine).unwrap();
        assert_eq!(Qc::lire(&chemin).unwrap(), qc);
        assert!(
            !chemin.with_extension("json.tmp").exists(),
            "pas de fichier temporaire laissé"
        );
        let d: Value =
            serde_json::from_str(&std::fs::read_to_string(racine.join("dataset_description.json")).unwrap()).unwrap();
        assert_eq!(
            (d["DatasetType"].as_str(), d["GeneratedBy"][0]["Name"].as_str()),
            (Some("derivative"), Some("guioxide"))
        );
        assert_eq!(qc.evaluation(Etape::Examen).map(|e| e.avis), Some(Avis::ARevoir));
        assert_eq!(qc.evaluation(Etape::Surfaces), None);

        // Journal : en-tête une fois, une ligne par évaluation.
        let tsv = fichier_qc_tsv(&racine);
        let e = qc.evaluation(Etape::Examen).unwrap();
        journaliser(&tsv, "sub-01_ses-01", "examen", e, Some(42)).unwrap();
        journaliser(&tsv, "sub-01_ses-01", "examen", e, None).unwrap();
        let lignes: Vec<String> = std::fs::read_to_string(&tsv)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(lignes.len(), 3);
        assert_eq!(lignes[0], ENTETE_QC);
        assert_eq!(
            lignes[1],
            "2026-10-20T10:12:00Z\tsub-01_ses-01\texamen\ta_revoir\tmouvement,champ coupé\tpile coronale 2 bouge\tFR\tmedx 0.1.0\t42"
        );
        assert!(lignes[2].ends_with("\tmedx 0.1.0\t"));

        // Ancien fichier sans motifs : lu avec une liste vide.
        std::fs::write(
            &chemin,
            r#"{"examen": {"etat": "valide", "note": "", "operateur": "FR", "date": "x"}}"#,
        )
        .unwrap();
        assert!(
            Qc::lire(&chemin)
                .unwrap()
                .evaluation(Etape::Examen)
                .unwrap()
                .motifs
                .is_empty()
        );

        std::fs::write(&chemin, r#"{"examen": {"etat": "peut-etre"}}"#).unwrap();
        assert!(Qc::lire(&chemin).unwrap_err().to_string().contains("peut-etre"));

        // Fichier illisible (état inconnu, JSON coupé) : enregistrer échoue et le laisse tel quel.
        for abime in [r#"{"examen": {"etat": "peut-etre"}}"#, r#"{"examen": {"etat": "val"#] {
            std::fs::write(&chemin, abime).unwrap();
            let e = qc.ecrire(&chemin, &racine).unwrap_err().to_string();
            assert!(e.contains("rien n'est enregistré"), "{e}");
            assert_eq!(std::fs::read_to_string(&chemin).unwrap(), abime);
        }
    }
}
