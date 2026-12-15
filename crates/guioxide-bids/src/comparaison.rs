//! Comparer : les résultats d'une même étape pour une séance (étude, essais, fichiers ajoutés), le tirage des
//! étiquettes aveugles et les notes de l'opérateur (`derivatives/guioxide/comparaisons.tsv`).

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::ajouts::Role;
use crate::essais::{Essai, Statut};
use crate::{CheminsSession, ErreurBids};

/// Ce qu'on compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quoi {
    /// Volumes reconstruits.
    Volume,
    /// Segmentations, chacune sur son volume.
    Segmentation,
}

impl Quoi {
    pub fn code(self) -> &'static str {
        match self {
            Quoi::Volume => "volume",
            Quoi::Segmentation => "segmentation",
        }
    }

    pub fn libelle(self) -> &'static str {
        match self {
            Quoi::Volume => "Volumes reconstruits",
            Quoi::Segmentation => "Segmentations",
        }
    }
}

/// Un résultat candidat à la comparaison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidat {
    /// Nom lisible, unique dans la séance : « étude », « essai <étiquette> », « ajouté <étiquette> ».
    pub libelle: String,
    /// Volume affiché (le résultat, ou le fond d'une segmentation).
    pub volume: PathBuf,
    /// Segmentation superposée (comparaison de segmentations).
    pub segmentation: Option<PathBuf>,
    /// Table des étiquettes de la segmentation.
    pub etiquettes: Option<PathBuf>,
}

/// Résultats de la séance pour `quoi`, dans l'ordre : étude, essais réussis (du plus ancien au plus récent), fichiers
/// ajoutés. `base` : les chemins de la séance sans essai (ses fichiers ajoutés sont lus un par un).
pub fn candidats(base: &CheminsSession, essais: &[Essai], quoi: Quoi) -> Vec<Candidat> {
    let etude = base.contrat();
    let mut v = Vec::new();
    let mut pousser = |libelle: String, c: &CheminsSession| {
        let candidat = match quoi {
            Quoi::Volume => Candidat {
                libelle,
                volume: c.svr(),
                segmentation: None,
                etiquettes: None,
            },
            Quoi::Segmentation => Candidat {
                libelle,
                volume: c.svr(),
                segmentation: Some(c.segmentation()),
                etiquettes: Some(c.etiquettes()),
            },
        };
        let present = match &candidat.segmentation {
            Some(s) => s.exists() && candidat.volume.exists(),
            None => candidat.volume.exists(),
        };
        if present && !v.contains(&candidat) {
            // Libellés uniques : ils servent de clé (cases cochées, notes).
            let mut candidat = candidat;
            let base = candidat.libelle.clone();
            let mut n = 1;
            while v.iter().any(|x: &Candidat| x.libelle == candidat.libelle) {
                n += 1;
                candidat.libelle = format!("{base} ({n})");
            }
            v.push(candidat);
        }
    };
    pousser("étude".to_owned(), &etude);
    for e in essais.iter().filter(|e| e.statut == Statut::Reussi) {
        let c = etude.clone().avec_essai(Some(e.derivees()));
        // Seulement si l'essai a son propre résultat (sinon il redirait l'étude).
        // Un lien est une entrée de l'essai, pas un résultat : seul un fichier ordinaire compte.
        let resultat = match quoi {
            Quoi::Volume => c.svr(),
            Quoi::Segmentation => c.segmentation(),
        };
        let propre =
            resultat.starts_with(&e.dossier) && resultat.symlink_metadata().is_ok_and(|m| m.file_type().is_file());
        if propre {
            pousser(format!("essai {}", e.libelle()), &c);
        }
    }
    let role = match quoi {
        Quoi::Volume => Role::Volume,
        Quoi::Segmentation => Role::Segmentation,
    };
    for a in base.ajouts().fichiers.iter().filter(|a| a.role == role) {
        let mut seul = crate::Ajouts::default();
        seul.fichiers.push(a.clone());
        let c = etude.clone().avec_ajouts(seul);
        pousser(format!("ajouté {}", a.etiquette), &c);
    }
    v
}

/// Générateur pseudo-aléatoire reproductible (SplitMix64) : la graine notée suffit à refaire le tirage.
fn splitmix(etat: &mut u64) -> u64 {
    *etat = etat.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *etat;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Permutation de `0..n` tirée de `graine` (Fisher-Yates) : la case `i` montre le résultat `ordre[i]`.
pub fn ordre_aveugle(n: usize, graine: u64) -> Vec<usize> {
    let mut ordre: Vec<usize> = (0..n).collect();
    let mut etat = graine;
    for i in (1..n).rev() {
        let j = (splitmix(&mut etat) % (i as u64 + 1)) as usize;
        ordre.swap(i, j);
    }
    ordre
}

/// Lettre de la case `i` : A, B, C, D.
pub fn lettre(i: usize) -> char {
    (b'A' + (i % 26) as u8) as char
}

/// Une note donnée en comparaison.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// `sub-X / ses-Y`.
    pub seance: String,
    pub quoi: Quoi,
    /// Lettre de la case (aveugle) ou vide.
    pub lettre: String,
    /// Libellé du résultat (révélé à l'enregistrement).
    pub resultat: String,
    pub chemin: PathBuf,
    /// 1 (mauvais) à 4 (très bon).
    pub note: u8,
    pub aveugle: bool,
    /// Graine du tirage, pour le refaire.
    pub graine: u64,
    pub operateur: String,
    pub date: String,
}

const ENTETE: &str = "date\tseance\tquoi\tlettre\tresultat\tnote\taveugle\tgraine\toperateur\tchemin";

/// Fichier des notes de comparaison du jeu : `derivatives/guioxide/comparaisons.tsv`.
pub fn fichier_comparaisons(racine_guioxide: &Path) -> PathBuf {
    racine_guioxide.join("comparaisons.tsv")
}

fn propre(t: &str) -> String {
    t.replace(['\t', '\n', '\r'], " ")
}

/// Ajoute des notes au fichier (en-tête écrit à la création).
pub fn ajouter_notes(chemin: &Path, notes: &[Note]) -> Result<(), ErreurBids> {
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d).map_err(|e| ErreurBids::lecture(d, e))?;
        crate::qc::assurer_description(d)?;
    }
    let nouveau = !chemin.exists();
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(chemin)
        .map_err(|e| ErreurBids::lecture(chemin, e))?;
    let mut texte = String::new();
    if nouveau {
        texte.push_str(ENTETE);
        texte.push('\n');
    }
    for n in notes {
        texte.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            n.date,
            propre(&n.seance),
            n.quoi.code(),
            n.lettre,
            propre(&n.resultat),
            n.note,
            if n.aveugle { "oui" } else { "non" },
            n.graine,
            propre(&n.operateur),
            propre(&n.chemin.display().to_string()),
        ));
    }
    f.write_all(texte.as_bytes())
        .map_err(|e| ErreurBids::lecture(chemin, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ajout, Ajouts, Entree, Session, Sujet};

    fn ecrire(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, "x").unwrap();
    }

    #[test]
    fn tirage_reproductible_et_complet() {
        let a = ordre_aveugle(4, 42);
        assert_eq!(a, ordre_aveugle(4, 42));
        let mut tri = a.clone();
        tri.sort();
        assert_eq!(tri, [0, 1, 2, 3]);
        // Des graines différentes donnent des ordres différents (au moins une sur quelques-unes).
        assert!((0..8).any(|g| ordre_aveugle(4, g) != a));
        assert_eq!(lettre(0), 'A');
        assert_eq!(lettre(3), 'D');
    }

    #[test]
    fn candidats_etude_essais_ajouts() {
        let t = tempfile::tempdir().unwrap();
        let sujet = Sujet {
            id: "sub-01".into(),
            sessions: vec![Session {
                id: None,
                age: None,
                piles: vec![],
            }],
        };
        let base = CheminsSession::new(&t.path().join("derivatives"), &sujet, &sujet.sessions[0]);
        ecrire(&base.svr());
        // Un essai de SVR (son volume), un essai de segmentation seulement (pas un candidat « volume »).
        let essais = t.path().join("essais");
        let mut e1 = Essai::preparer(&essais, "SVR", "s2v", &[]).unwrap();
        let rel = base.svr().strip_prefix(base.derivees()).unwrap().to_path_buf();
        ecrire(&e1.derivees().join(&rel));
        e1.clore(Statut::Reussi).unwrap();
        let mut e2 = Essai::preparer(
            &essais,
            "BOUNTI",
            "b",
            &[Entree {
                source: base.svr(),
                relatif: rel.clone(),
                copier: false,
            }],
        )
        .unwrap();
        let rel_seg = base.segmentation().strip_prefix(base.derivees()).unwrap().to_path_buf();
        ecrire(&e2.derivees().join(&rel_seg));
        e2.clore(Statut::Reussi).unwrap();
        // Un volume ajouté.
        let ajoute = t.path().join("a/vol.nii.gz");
        ecrire(&ajoute);
        let mut ajouts = Ajouts::default();
        ajouts.fichiers.push(Ajout {
            chemin: ajoute.clone(),
            role: Role::Volume,
            etiquette: "main".into(),
            pile: None,
            date: String::new(),
        });
        let base = base.avec_ajouts(ajouts);
        let liste = crate::lister_essais(&essais);
        let v = candidats(&base, &liste, Quoi::Volume);
        let noms: Vec<&str> = v.iter().map(|c| c.libelle.as_str()).collect();
        assert_eq!(noms.len(), 3);
        assert_eq!((noms[0], noms[2]), ("étude", "ajouté main"));
        assert!(
            noms[1].starts_with("essai ") && noms[1].ends_with(" · s2v"),
            "{}",
            noms[1]
        );
        assert_eq!(v[2].volume, ajoute);
        // Segmentations : seulement l'essai b (l'étude n'en a pas), sur le volume de l'étude.
        let s = candidats(&base, &liste, Quoi::Segmentation);
        assert_eq!(s.len(), 1);
        assert!(s[0].libelle.ends_with(" · b"), "{}", s[0].libelle);
        assert_eq!(std::fs::read_to_string(&s[0].volume).unwrap(), "x");
    }

    #[test]
    fn notes_en_tsv() {
        let t = tempfile::tempdir().unwrap();
        let f = fichier_comparaisons(&t.path().join("guioxide"));
        let n = Note {
            seance: "sub-01 / ses-01".into(),
            quoi: Quoi::Volume,
            lettre: "B".into(),
            resultat: "essai s2v".into(),
            chemin: PathBuf::from("/x/vol.nii.gz"),
            note: 3,
            aveugle: true,
            graine: 7,
            operateur: "op\tx".into(),
            date: "2026-12-06T10:00:00Z".into(),
        };
        ajouter_notes(&f, std::slice::from_ref(&n)).unwrap();
        ajouter_notes(&f, &[n]).unwrap();
        let texte = std::fs::read_to_string(&f).unwrap();
        let lignes: Vec<&str> = texte.lines().collect();
        assert_eq!(lignes.len(), 3);
        assert_eq!(lignes[0], ENTETE);
        assert_eq!(lignes[1].split('\t').count(), 10);
        assert!(lignes[1].contains("\tB\tessai s2v\t3\toui\t7\top x\t"));
        assert!(t.path().join("guioxide/dataset_description.json").exists());
    }
}
