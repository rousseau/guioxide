//! Essais d'un calcul : une exécution à part, avec d'autres réglages ou d'autres entrées, qui n'écrit jamais dans les
//! dérivées de l'étude (`docs/donnees.md`, « Essais »).
//!
//! ```text
//! derivatives/guioxide/sub-X/ses-Y/essais/<AAAA-MM-JJ_HHMMSS>-<calcul>/
//!   derivatives/<pipeline>/sub-X/ses-Y/anat/…   sorties de l'outil (lancé avec --output-dir <essai>) ;
//!                                               entrées : liens vers les fichiers affichés, ou copies
//!   commande.txt  journal.txt  version.txt  etiquette.txt  statut.txt
//! ```

use std::path::{Path, PathBuf};

use crate::ErreurBids;
use crate::qc::maintenant_iso;

/// Où en est un essai.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Statut {
    EnCours,
    Reussi,
    Echec,
    Annule,
}

impl Statut {
    fn code(self) -> &'static str {
        match self {
            Statut::EnCours => "en_cours",
            Statut::Reussi => "reussi",
            Statut::Echec => "echec",
            Statut::Annule => "annule",
        }
    }

    fn depuis_code(s: &str) -> Statut {
        match s.trim() {
            "reussi" => Statut::Reussi,
            "echec" => Statut::Echec,
            "annule" => Statut::Annule,
            _ => Statut::EnCours,
        }
    }
}

impl std::fmt::Display for Statut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Statut::EnCours => "en cours",
            Statut::Reussi => "réussi",
            Statut::Echec => "échec",
            Statut::Annule => "annulé",
        })
    }
}

/// Une entrée de l'essai : le fichier affiché (`source`) et sa place dans l'essai, relative à `derivatives/`.
/// `copier` : une copie plutôt qu'un lien, quand l'outil écrit dans le même dossier (un lien y serait écrit au travers).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entree {
    pub source: PathBuf,
    pub relatif: PathBuf,
    pub copier: bool,
}

/// Un essai sur le disque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Essai {
    pub dossier: PathBuf,
    /// Nom court du calcul (fin du nom du dossier).
    pub calcul: String,
    /// `AAAA-MM-JJ HH:MM:SS` (UTC), lu dans le nom du dossier.
    pub date: String,
    pub etiquette: String,
    pub statut: Statut,
    pub commande: String,
    pub version: String,
}

/// Dossier des essais d'une session : `derivatives/guioxide/sub-X/ses-Y/essais/`.
pub fn dossier_essais(racine_guioxide: &Path, dossier_session: &Path) -> PathBuf {
    racine_guioxide.join(dossier_session).join("essais")
}

/// Essais d'une session, du plus ancien au plus récent.
pub fn lister(essais: &Path) -> Vec<Essai> {
    let Ok(entrees) = std::fs::read_dir(essais) else {
        return Vec::new();
    };
    let mut v: Vec<Essai> = entrees
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter_map(|p| Essai::lire(&p))
        .collect();
    v.sort_by(|a, b| a.dossier.cmp(&b.dossier));
    v
}

fn lire_texte(dossier: &Path, nom: &str) -> String {
    std::fs::read_to_string(dossier.join(nom))
        .map(|t| t.trim().to_owned())
        .unwrap_or_default()
}

fn ecrire_texte(dossier: &Path, nom: &str, texte: &str) -> Result<(), ErreurBids> {
    let c = dossier.join(nom);
    std::fs::write(&c, format!("{}\n", texte.trim())).map_err(|e| ErreurBids::lecture(&c, e))
}

/// Nom de dossier d'un essai : `AAAA-MM-JJ_HHMMSS-<calcul>` depuis une date ISO.
fn nom_dossier(iso: &str, calcul: &str) -> String {
    let jour = iso.get(..10).unwrap_or("0000-00-00");
    let heure: String = iso.get(11..19).unwrap_or("00:00:00").replace(':', "");
    let calcul: String = calcul
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("{jour}_{heure}-{calcul}")
}

impl Essai {
    /// Lit un dossier d'essai ; `None` s'il n'en a pas la forme (pas de `statut.txt`).
    pub fn lire(dossier: &Path) -> Option<Essai> {
        if !dossier.join("statut.txt").is_file() {
            return None;
        }
        let nom = dossier.file_name()?.to_string_lossy().into_owned();
        let (date, calcul) = match (nom.get(..17), nom.get(18..)) {
            (Some(d), Some(c)) if nom.as_bytes().get(10) == Some(&b'_') => {
                let h = &d[11..];
                let date = format!("{} {}:{}:{}", &d[..10], &h[..2], &h[2..4], &h[4..6]);
                (date, c.to_owned())
            }
            _ => (String::new(), nom.clone()),
        };
        let mut etiquette = lire_texte(dossier, "etiquette.txt");
        if etiquette.is_empty() {
            etiquette.clone_from(&calcul);
        }
        Some(Essai {
            dossier: dossier.to_path_buf(),
            calcul,
            date,
            etiquette,
            statut: Statut::depuis_code(&lire_texte(dossier, "statut.txt")),
            commande: lire_texte(dossier, "commande.txt"),
            version: lire_texte(dossier, "version.txt"),
        })
    }

    /// Crée un essai de `calcul` dans `essais` : dossier daté, entrées liées (ou copiées), étiquette ; statut « en cours ».
    pub fn preparer(essais: &Path, calcul: &str, etiquette: &str, entrees: &[Entree]) -> Result<Essai, ErreurBids> {
        let base = nom_dossier(&maintenant_iso(), calcul);
        let mut dossier = essais.join(&base);
        let mut n = 2;
        while dossier.exists() {
            dossier = essais.join(format!("{base}-{n}"));
            n += 1;
        }
        std::fs::create_dir_all(&dossier).map_err(|e| ErreurBids::lecture(&dossier, e))?;
        let derivees = dossier.join("derivatives");
        for e in entrees {
            let cible = derivees.join(&e.relatif);
            if let Some(parent) = cible.parent() {
                std::fs::create_dir_all(parent).map_err(|err| ErreurBids::lecture(parent, err))?;
            }
            let source = e.source.canonicalize().unwrap_or_else(|_| e.source.clone());
            lier_ou_copier(&source, &cible, e.copier)?;
        }
        ecrire_texte(&dossier, "etiquette.txt", etiquette)?;
        ecrire_texte(&dossier, "statut.txt", Statut::EnCours.code())?;
        Essai::lire(&dossier).ok_or(ErreurBids::Format {
            chemin: dossier,
            message: "essai illisible juste après sa création".into(),
        })
    }

    /// `derivatives/` de l'essai : là où l'outil écrit (`--output-dir` = le dossier de l'essai).
    pub fn derivees(&self) -> PathBuf {
        self.dossier.join("derivatives")
    }

    /// Journal de l'exécution.
    pub fn journal(&self) -> PathBuf {
        self.dossier.join("journal.txt")
    }

    /// Libellé du sélecteur : date, calcul, étiquette.
    pub fn libelle(&self) -> String {
        let heure = self.date.get(5..16).unwrap_or(&self.date);
        if self.etiquette == self.calcul {
            format!("{heure} · {}", self.calcul)
        } else {
            format!("{heure} · {}", self.etiquette)
        }
    }

    pub fn ecrire_commande(&mut self, commande: &str, version: &str) -> Result<(), ErreurBids> {
        ecrire_texte(&self.dossier, "commande.txt", commande)?;
        ecrire_texte(&self.dossier, "version.txt", version)?;
        self.commande = commande.to_owned();
        self.version = version.to_owned();
        Ok(())
    }

    pub fn changer_etiquette(&mut self, etiquette: &str) -> Result<(), ErreurBids> {
        ecrire_texte(&self.dossier, "etiquette.txt", etiquette)?;
        self.etiquette = etiquette.trim().to_owned();
        Ok(())
    }

    /// Fin de l'exécution. Échec ou annulation : les sorties (peut-être partielles) sont retirées, le journal reste.
    pub fn clore(&mut self, statut: Statut) -> Result<(), ErreurBids> {
        if matches!(statut, Statut::Echec | Statut::Annule) {
            let d = self.derivees();
            if d.exists() {
                // remove_dir_all ne suit pas les liens : les fichiers liés de l'étude ne sont pas touchés.
                std::fs::remove_dir_all(&d).map_err(|e| ErreurBids::lecture(&d, e))?;
            }
        }
        ecrire_texte(&self.dossier, "statut.txt", statut.code())?;
        self.statut = statut;
        Ok(())
    }

    /// Sorties de l'essai : ses fichiers ordinaires sous `derivatives/` (les liens sont ses entrées), relatifs à
    /// `derivatives/`.
    pub fn sorties(&self) -> Vec<PathBuf> {
        let racine = self.derivees();
        let mut v = Vec::new();
        parcourir_fichiers(&racine, &racine, &mut v);
        v.sort();
        v
    }

    /// Copie les sorties dans `derivees_etude`. Un fichier de l'étude qui serait remplacé est d'abord déplacé dans un
    /// nouvel essai « ancien résultat » (jamais effacé), rendu s'il y en a un.
    pub fn promouvoir(&self, derivees_etude: &Path, essais: &Path) -> Result<Option<Essai>, ErreurBids> {
        let sorties = self.sorties();
        let remplaces: Vec<&PathBuf> = sorties.iter().filter(|r| derivees_etude.join(r).exists()).collect();
        let ancien = if remplaces.is_empty() {
            None
        } else {
            let mut a = Essai::preparer(
                essais,
                &format!("{}-ancien", self.calcul),
                &format!("{} : résultat de l'étude remplacé", self.calcul),
                &[],
            )?;
            for r in &remplaces {
                let de = derivees_etude.join(r);
                let vers = a.derivees().join(r);
                if let Some(p) = vers.parent() {
                    std::fs::create_dir_all(p).map_err(|e| ErreurBids::lecture(p, e))?;
                }
                deplacer(&de, &vers)?;
            }
            a.ecrire_commande("(résultat de l'étude avant promotion d'un essai)", "")?;
            a.clore(Statut::Reussi)?;
            Some(a)
        };
        for r in &sorties {
            let de = self.derivees().join(r);
            let vers = derivees_etude.join(r);
            if let Some(p) = vers.parent() {
                std::fs::create_dir_all(p).map_err(|e| ErreurBids::lecture(p, e))?;
            }
            std::fs::copy(&de, &vers).map_err(|e| ErreurBids::lecture(&vers, e))?;
        }
        Ok(ancien)
    }

    /// Supprime l'essai (dossier entier ; les liens vers l'étude sont retirés, pas leurs cibles).
    pub fn supprimer(self) -> Result<(), ErreurBids> {
        std::fs::remove_dir_all(&self.dossier).map_err(|e| ErreurBids::lecture(&self.dossier, e))
    }
}

fn parcourir_fichiers(racine: &Path, dossier: &Path, v: &mut Vec<PathBuf>) {
    let Ok(entrees) = std::fs::read_dir(dossier) else {
        return;
    };
    for e in entrees.filter_map(Result::ok) {
        let Ok(type_) = e.file_type() else { continue };
        let p = e.path();
        if type_.is_dir() {
            parcourir_fichiers(racine, &p, v);
        } else if type_.is_file()
            && let Ok(r) = p.strip_prefix(racine)
        {
            v.push(r.to_path_buf());
        }
    }
}

fn lier_ou_copier(source: &Path, cible: &Path, copier: bool) -> Result<(), ErreurBids> {
    let source_dossier = source.is_dir();
    if copier || !cfg!(unix) {
        if source_dossier {
            return copier_dossier(source, cible);
        }
        return std::fs::copy(source, cible)
            .map(|_| ())
            .map_err(|e| ErreurBids::lecture(cible, e));
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(source, cible).map_err(|e| ErreurBids::lecture(cible, e))
    }
    #[cfg(not(unix))]
    unreachable!()
}

fn copier_dossier(source: &Path, cible: &Path) -> Result<(), ErreurBids> {
    std::fs::create_dir_all(cible).map_err(|e| ErreurBids::lecture(cible, e))?;
    let entrees = std::fs::read_dir(source).map_err(|e| ErreurBids::lecture(source, e))?;
    for e in entrees.filter_map(Result::ok) {
        let (de, vers) = (e.path(), cible.join(e.file_name()));
        if de.is_dir() {
            copier_dossier(&de, &vers)?;
        } else {
            std::fs::copy(&de, &vers).map_err(|err| ErreurBids::lecture(&vers, err))?;
        }
    }
    Ok(())
}

/// Déplace un fichier ; copie puis efface s'il change de disque.
fn deplacer(de: &Path, vers: &Path) -> Result<(), ErreurBids> {
    if std::fs::rename(de, vers).is_ok() {
        return Ok(());
    }
    std::fs::copy(de, vers).map_err(|e| ErreurBids::lecture(vers, e))?;
    std::fs::remove_file(de).map_err(|e| ErreurBids::lecture(de, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ecrire(c: &Path, texte: &str) {
        std::fs::create_dir_all(c.parent().unwrap()).unwrap();
        std::fs::write(c, texte).unwrap();
    }

    #[test]
    fn noms_de_dossier() {
        assert_eq!(nom_dossier("2026-12-05T14:02:11Z", "SVR"), "2026-12-05_140211-svr");
        assert_eq!(
            nom_dossier("2026-12-05T14:02:11Z", "seg ment"),
            "2026-12-05_140211-seg-ment"
        );
    }

    #[test]
    fn preparer_lister_clore() {
        let t = tempfile::tempdir().unwrap();
        let etude = t.path().join("derivatives");
        let vol = etude.join("medx-svr/sub-01/anat/sub-01_desc-svr_T2w.nii.gz");
        ecrire(&vol, "volume");
        let essais = t.path().join("essais");
        let rel = PathBuf::from("medx-svr/sub-01/anat/sub-01_desc-svr_T2w.nii.gz");
        let mut e = Essai::preparer(
            &essais,
            "BOUNTI",
            "essai a",
            &[Entree {
                source: vol.clone(),
                relatif: rel.clone(),
                copier: false,
            }],
        )
        .unwrap();
        assert_eq!(e.statut, Statut::EnCours);
        assert_eq!(e.calcul, "bounti");
        assert_eq!(e.etiquette, "essai a");
        let lie = e.derivees().join(&rel);
        assert_eq!(std::fs::read_to_string(&lie).unwrap(), "volume");
        #[cfg(unix)]
        assert!(lie.symlink_metadata().unwrap().file_type().is_symlink());
        // Une sortie de l'outil.
        let seg = PathBuf::from("medx-bounti/sub-01/anat/sub-01_desc-bounti_dseg.nii.gz");
        ecrire(&e.derivees().join(&seg), "seg");
        #[cfg(unix)]
        assert_eq!(e.sorties(), vec![seg.clone()]);
        e.ecrire_commande("medx bounti …", "medx 0.1").unwrap();
        e.clore(Statut::Reussi).unwrap();
        let l = lister(&essais);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].statut, Statut::Reussi);
        assert_eq!(l[0].commande, "medx bounti …");
        assert_eq!(l[0].version, "medx 0.1");
        assert_eq!(l[0].date.len(), 19);

        // Un second essai, échoué : sorties retirées, journal et statut gardés, l'étude intacte.
        let mut f = Essai::preparer(
            &essais,
            "BOUNTI",
            "essai b",
            &[Entree {
                source: vol.clone(),
                relatif: rel.clone(),
                copier: false,
            }],
        )
        .unwrap();
        ecrire(&f.journal(), "erreur");
        ecrire(&f.derivees().join(&seg), "partiel");
        f.clore(Statut::Echec).unwrap();
        assert!(!f.derivees().exists());
        assert!(f.journal().exists());
        assert_eq!(std::fs::read_to_string(&vol).unwrap(), "volume");
        assert_eq!(lister(&essais).len(), 2);
        f.supprimer().unwrap();
        assert_eq!(lister(&essais).len(), 1);
        assert_eq!(std::fs::read_to_string(&vol).unwrap(), "volume");
    }

    #[test]
    fn copie_quand_l_outil_ecrit_au_meme_endroit() {
        let t = tempfile::tempdir().unwrap();
        let maillage = t
            .path()
            .join("etude/gyroxide/sub-01/anat/sub-01_hemi-L_desc-tetgen_tet.vtu");
        ecrire(&maillage, "tet");
        let e = Essai::preparer(
            &t.path().join("essais"),
            "simulation",
            "",
            &[Entree {
                source: maillage.clone(),
                relatif: "gyroxide/sub-01/anat/sub-01_hemi-L_desc-tetgen_tet.vtu".into(),
                copier: true,
            }],
        )
        .unwrap();
        let c = e
            .derivees()
            .join("gyroxide/sub-01/anat/sub-01_hemi-L_desc-tetgen_tet.vtu");
        assert!(!c.symlink_metadata().unwrap().file_type().is_symlink());
        std::fs::write(&c, "écrasé").unwrap();
        assert_eq!(std::fs::read_to_string(&maillage).unwrap(), "tet");
        assert_eq!(e.etiquette, "simulation");
    }

    #[test]
    fn promouvoir_garde_l_ancien_resultat() {
        let t = tempfile::tempdir().unwrap();
        let etude = t.path().join("derivatives");
        let rel = PathBuf::from("medx-svr/sub-01/anat/sub-01_desc-svr_T2w.nii.gz");
        ecrire(&etude.join(&rel), "s2s");
        let essais = t.path().join("essais");
        let mut e = Essai::preparer(&essais, "SVR", "s2v", &[]).unwrap();
        ecrire(&e.derivees().join(&rel), "s2v");
        e.clore(Statut::Reussi).unwrap();
        let ancien = e.promouvoir(&etude, &essais).unwrap().expect("ancien résultat gardé");
        assert_eq!(std::fs::read_to_string(etude.join(&rel)).unwrap(), "s2v");
        assert_eq!(std::fs::read_to_string(ancien.derivees().join(&rel)).unwrap(), "s2s");
        assert_eq!(ancien.calcul, "svr-ancien");
        assert_eq!(lister(&essais).len(), 2);
        // Sans fichier à remplacer : pas d'essai « ancien ».
        let rel2 = PathBuf::from("medx-bounti/sub-01/anat/sub-01_desc-bounti_dseg.nii.gz");
        let mut g = Essai::preparer(&essais, "BOUNTI", "", &[]).unwrap();
        ecrire(&g.derivees().join(&rel2), "seg");
        g.clore(Statut::Reussi).unwrap();
        assert!(g.promouvoir(&etude, &essais).unwrap().is_none());
        assert!(etude.join(&rel2).exists());
    }
}
