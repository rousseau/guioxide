//! `guioxide-profil` : profils de population (fœtal, IRM ultra-bas champ…) et lecture des sorties hors BIDS.
//!
//! Un profil dit à guioxide ce que la population change à l'interface : où sont les données (jeu BIDS ou dossier de
//! sortie de `medx ulf`), quelle colonne porte l'âge et comment l'écrire, quels contrastes on attend, et la barre
//! d'étapes (ordre, nom, outil, vue). Il s'écrit en TOML ; les profils intégrés sont dans `profils/`.
//!
//! Aucune dépendance graphique : l'application lit le profil et choisit ses écrans d'après les [`Vue`].

mod ulf;

use std::path::Path;

use guioxide_bids::Etape;
use serde::Deserialize;

pub use ulf::{Lu, Provenance, SortieUlf, VOLUMES_SR, acquisitions_spinloop, est_seance_spinloop, est_sortie_ulf};

/// Profils intégrés au binaire, dans l'ordre où l'interface les propose.
const INTEGRES: [&str; 2] = [
    include_str!("../profils/foetal.toml"),
    include_str!("../profils/ulf.toml"),
];

/// Nombre maximal d'étapes : une touche de 1 à 9 par étape.
pub const ETAPES_MAX: usize = 9;

/// Erreur de lecture ou de validation d'un profil.
#[derive(Debug, thiserror::Error)]
pub enum ErreurProfil {
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[error("{chemin} : {source}")]
    Lecture {
        chemin: std::path::PathBuf,
        source: std::io::Error,
    },
    #[error("profil « {id} » : {message}")]
    Invalide { id: String, message: String },
    #[error("profil inconnu : « {0} » (profils intégrés : {liste})", liste = ids_integres().join(", "))]
    Inconnu(String),
}

/// D'où viennent les données d'un profil.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Donnees {
    /// Un jeu BIDS et ses dérivées (`derivatives/`).
    Bids,
    /// Le dossier de sortie d'une exécution de `medx ulf` (`provenance.json`, volumes `sr_a*.nii.gz`).
    SortieMedxUlf,
}

/// Écran qui montre une étape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Vue {
    /// Piles acquises, qualité par coupe, masques (jeu BIDS).
    Examen,
    /// Masques, volume reconstruit et mouvement, segmentation (jeu BIDS).
    Reconstruction,
    /// Surfaces corticales (jeu BIDS).
    Surfaces,
    /// Simulation du plissement (jeu BIDS).
    Simulation,
    /// Séance ULF : acquisitions, étape 1 par plan, recalage, provenance (sortie de `medx ulf`).
    AcquisitionUlf,
    /// Volumes super-résolus et écarts aux données (sortie de `medx ulf`).
    SuperResolution,
}

impl Vue {
    /// Données que la vue sait lire.
    pub fn donnees(self) -> Donnees {
        match self {
            Vue::Examen | Vue::Reconstruction | Vue::Surfaces | Vue::Simulation => Donnees::Bids,
            Vue::AcquisitionUlf | Vue::SuperResolution => Donnees::SortieMedxUlf,
        }
    }

    /// Étape de la chaîne BIDS que la vue montre (état lu dans les dérivées, calculs, validation) ; `None` hors BIDS.
    /// Espace de travail où la vue s'affiche : la simulation a le sien, le reste est dans Examiner.
    pub fn espace(self) -> Espace {
        match self {
            Vue::Simulation => Espace::Simuler,
            _ => Espace::Examiner,
        }
    }

    pub fn etape_bids(self) -> Option<Etape> {
        match self {
            Vue::Examen => Some(Etape::Examen),
            Vue::Reconstruction => Some(Etape::Reconstruction),
            Vue::Surfaces => Some(Etape::Surfaces),
            Vue::Simulation => Some(Etape::Simulation),
            Vue::AcquisitionUlf | Vue::SuperResolution => None,
        }
    }
}

/// Âge des sessions : colonne lue dans `sub-*_sessions.tsv` ou `participants.tsv`, et son écriture.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Age {
    /// Colonne BIDS (`ga_weeks`, `pma_weeks`, `age`…).
    pub colonne: String,
    /// Unité affichée après la valeur (`SA`, `sem.`, `ans`).
    pub unite: String,
    /// Ce que mesure l'âge, en clair (bulle d'aide).
    pub libelle: String,
    /// En-tête de la colonne de l'âge dans le tableau des sessions.
    #[serde(default = "abrege")]
    pub abrege: String,
    /// Chiffres après la virgule.
    #[serde(default = "un")]
    pub decimales: usize,
}

fn un() -> usize {
    1
}

fn abrege() -> String {
    "Âge".to_owned()
}

/// Espace de travail : ce qu'on fait des résultats d'une séance (décision du 27 novembre 2026).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Espace {
    /// Une séance, étape par étape : la barre d'étapes du profil (sans la simulation).
    Examiner,
    /// 2 à 4 résultats d'une même étape côte à côte.
    Comparer,
    /// Revue des séances d'une étude, l'une après l'autre.
    Cohorte,
    /// Simulation du plissement (profils qui en ont une).
    Simuler,
}

impl Espace {
    pub const TOUS: [Espace; 4] = [Espace::Examiner, Espace::Comparer, Espace::Cohorte, Espace::Simuler];

    pub fn nom(self) -> &'static str {
        match self {
            Espace::Examiner => "Examiner",
            Espace::Comparer => "Comparer",
            Espace::Cohorte => "Cohorte",
            Espace::Simuler => "Simuler",
        }
    }
}

/// Une étape de la barre d'étapes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EtapeProfil {
    pub vue: Vue,
    /// Nom affiché après le numéro (« 1 Examen »).
    pub nom: String,
    /// Outil qui produit les fichiers de l'étape (barre de pied).
    pub outil: String,
}

/// Un profil de population.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profil {
    /// Identifiant court (`foetal`, `ulf`) : option `--profil`, nom de fichier.
    pub id: String,
    /// Nom affiché.
    pub nom: String,
    pub description: String,
    pub donnees: Donnees,
    /// Contrastes attendus, le premier étant celui de la chaîne (`T2w` pour le fœtal) ; vide hors BIDS.
    #[serde(default)]
    pub contrastes: Vec<String>,
    /// Âge des sessions ; absent : pas d'âge (séance ULF, fantôme).
    #[serde(default)]
    pub age: Option<Age>,
    /// Motifs proposés à la validation (« à revoir », « rejeté ») : touches 1 à 9 dans l'espace Cohorte.
    #[serde(default)]
    pub motifs: Vec<String>,
    /// Seuils du tableau de contrôle qualité (table `[controle]`, facultative : valeurs par défaut sinon).
    #[serde(default)]
    pub controle: SeuilsControle,
    pub etapes: Vec<EtapeProfil>,
}

/// Seuils du tableau de contrôle qualité des maillages. Un indicateur au-delà de son seuil est signalé, ses éléments
/// sont listés, et il est proposé dans la note de l'avis (`qc.tsv`). Les valeurs par défaut sont provisoires (choix
/// des maquettes du 17 décembre 2026).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SeuilsControle {
    /// Angle sous lequel un triangle est dit aplati (degrés).
    pub angle_min_deg: f32,
    /// Part tolérée de triangles aplatis (%).
    pub angles_faibles_max_pct: f32,
    /// Caractéristique d'Euler attendue de chaque surface d'un hémisphère (2 : sphère).
    pub euler: i64,
    /// Distance piale → blanche sous laquelle un sommet est dit en contact (mm).
    pub distance_min_mm: f32,
    /// Part tolérée de sommets de la piale en contact avec la blanche (%).
    pub contacts_max_pct: f32,
    /// Jacobien normalisé sous lequel un tétraèdre est dit aplati.
    pub jacobien_min: f32,
    /// Part tolérée de tétraèdres aplatis (%).
    pub jacobiens_faibles_max_pct: f32,
    /// Nombre toléré de tétraèdres retournés (jacobien ≤ 0).
    pub tetras_retournes_max: usize,
}

impl Default for SeuilsControle {
    fn default() -> Self {
        SeuilsControle {
            angle_min_deg: 15.0,
            angles_faibles_max_pct: 0.5,
            euler: 2,
            distance_min_mm: 0.2,
            contacts_max_pct: 10.0,
            jacobien_min: 0.2,
            jacobiens_faibles_max_pct: 10.0,
            tetras_retournes_max: 0,
        }
    }
}

impl Profil {
    /// Lit et valide un profil écrit en TOML.
    pub fn depuis_toml(texte: &str) -> Result<Profil, ErreurProfil> {
        let profil: Profil = toml::from_str(texte)?;
        profil.valider()?;
        Ok(profil)
    }

    /// Lit et valide un fichier de profil.
    pub fn lire(chemin: &Path) -> Result<Profil, ErreurProfil> {
        let texte = std::fs::read_to_string(chemin).map_err(|source| ErreurProfil::Lecture {
            chemin: chemin.to_path_buf(),
            source,
        })?;
        Profil::depuis_toml(&texte)
    }

    fn valider(&self) -> Result<(), ErreurProfil> {
        let invalide = |message: String| ErreurProfil::Invalide {
            id: self.id.clone(),
            message,
        };
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(invalide(
                "l'identifiant s'écrit en minuscules ASCII, chiffres et tirets".into(),
            ));
        }
        if self.motifs.len() > 9 || self.motifs.iter().any(|m| m.trim().is_empty() || m.contains(',')) {
            return Err(invalide(
                "au plus 9 motifs, non vides et sans virgule (séparateur de qc.tsv)".into(),
            ));
        }
        if self.etapes.is_empty() || self.etapes.len() > ETAPES_MAX {
            return Err(invalide(format!(
                "de 1 à {ETAPES_MAX} étapes, pas {}",
                self.etapes.len()
            )));
        }
        for (i, e) in self.etapes.iter().enumerate() {
            if e.vue.donnees() != self.donnees {
                return Err(invalide(format!(
                    "l'étape « {} » (vue {:?}) ne lit pas les données {:?} du profil",
                    e.nom, e.vue, self.donnees
                )));
            }
            if self.etapes[..i].iter().any(|autre| autre.vue == e.vue) {
                return Err(invalide(format!("la vue {:?} apparaît deux fois", e.vue)));
            }
            if e.nom.trim().is_empty() {
                return Err(invalide(format!("l'étape {} n'a pas de nom", i + 1)));
            }
        }
        if let Some(age) = &self.age
            && (age.colonne.trim().is_empty() || age.decimales > 3)
        {
            return Err(invalide("âge : colonne non vide, au plus 3 décimales".into()));
        }
        let c = &self.controle;
        let parts = [
            c.angles_faibles_max_pct,
            c.contacts_max_pct,
            c.jacobiens_faibles_max_pct,
        ];
        if !(0.0..90.0).contains(&c.angle_min_deg)
            || c.distance_min_mm.is_nan()
            || c.distance_min_mm < 0.0
            || !(-1.0..=1.0).contains(&c.jacobien_min)
            || parts.iter().any(|p| !(0.0..=100.0).contains(p))
        {
            return Err(invalide(
                "contrôle : angle de 0 à 90°, distance ≥ 0, jacobien de −1 à 1, parts de 0 à 100 %".into(),
            ));
        }
        if self.donnees == Donnees::Bids && self.contrastes.is_empty() {
            return Err(invalide("un profil BIDS nomme au moins un contraste".into()));
        }
        Ok(())
    }

    /// Les profils intégrés au binaire.
    pub fn integres() -> Vec<Profil> {
        INTEGRES
            .iter()
            .map(|t| Profil::depuis_toml(t).expect("profil intégré valide (testé)"))
            .collect()
    }

    /// Profil intégré d'identifiant `id`.
    pub fn integre(id: &str) -> Option<Profil> {
        Profil::integres().into_iter().find(|p| p.id == id)
    }

    /// Le profil fœtal, celui des jeux BIDS par défaut.
    pub fn foetal() -> Profil {
        Profil::integre("foetal").expect("profil fœtal intégré")
    }

    /// Le profil des sorties de `medx ulf`.
    pub fn ulf() -> Profil {
        Profil::integre("ulf").expect("profil ULF intégré")
    }

    /// Profil demandé par son identifiant ou par le chemin d'un fichier `.toml`.
    pub fn demander(demande: &str) -> Result<Profil, ErreurProfil> {
        if let Some(p) = Profil::integre(demande) {
            return Ok(p);
        }
        let chemin = Path::new(demande);
        if chemin.extension().is_some_and(|e| e == "toml") {
            return Profil::lire(chemin);
        }
        Err(ErreurProfil::Inconnu(demande.to_owned()))
    }

    /// Profil qui convient au dossier `chemin` : sortie de `medx ulf` → ULF, sinon fœtal (jeu BIDS).
    pub fn deviner(chemin: &Path) -> Profil {
        if est_sortie_ulf(chemin) {
            Profil::ulf()
        } else {
            Profil::foetal()
        }
    }

    /// Étape de numéro `n` (à partir de 1).
    pub fn etape(&self, n: u8) -> Option<&EtapeProfil> {
        self.etapes.get(usize::from(n).checked_sub(1)?)
    }

    /// Numéro (à partir de 1) de l'étape qui montre `vue`.
    pub fn numero(&self, vue: Vue) -> Option<u8> {
        let i = self.etapes.iter().position(|e| e.vue == vue)?;
        u8::try_from(i + 1).ok()
    }

    /// Libellé de l'étape qui montre `vue` : numéro et nom (« 1 Examen »).
    pub fn libelle(&self, vue: Vue) -> Option<String> {
        let n = self.numero(vue)?;
        Some(format!("{n} {}", self.etapes[usize::from(n) - 1].nom))
    }

    /// Première vue de la barre d'étapes.
    /// Espaces de travail du profil : Simuler seulement s'il a une étape de simulation.
    pub fn espaces(&self) -> Vec<Espace> {
        Espace::TOUS
            .into_iter()
            .filter(|e| *e != Espace::Simuler || self.etapes.iter().any(|x| x.vue.espace() == Espace::Simuler))
            .collect()
    }

    /// Étapes montrées dans `espace`, avec leur numéro (celui de la touche et de `--onglet`).
    pub fn etapes_de(&self, espace: Espace) -> impl Iterator<Item = (u8, &EtapeProfil)> {
        (1u8..).zip(&self.etapes).filter(move |(_, e)| e.vue.espace() == espace)
    }

    pub fn premiere_vue(&self) -> Vue {
        self.etapes[0].vue
    }

    /// Colonne BIDS de l'âge, s'il y en a un.
    pub fn colonne_age(&self) -> Option<&str> {
        self.age.as_ref().map(|a| a.colonne.as_str())
    }

    /// Âge écrit avec l'unité du profil et une virgule décimale (« 30,5 SA ») ; sans âge dans le profil : la valeur
    /// seule.
    pub fn format_age(&self, valeur: f64) -> String {
        let (decimales, unite) = match &self.age {
            Some(a) => (a.decimales, format!(" {}", a.unite)),
            None => (1, String::new()),
        };
        format!("{valeur:.decimales$}{unite}").replace('.', ",")
    }
}

/// Identifiants des profils intégrés.
pub fn ids_integres() -> Vec<String> {
    Profil::integres().into_iter().map(|p| p.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn espaces_des_profils() {
        let f = Profil::foetal();
        assert_eq!(f.espaces(), Espace::TOUS.to_vec());
        let examiner: Vec<u8> = f.etapes_de(Espace::Examiner).map(|(n, _)| n).collect();
        assert_eq!(examiner, [1, 2, 3]);
        let simuler: Vec<Vue> = f.etapes_de(Espace::Simuler).map(|(_, e)| e.vue).collect();
        assert_eq!(simuler, [Vue::Simulation]);
        // Sans étape de simulation : pas d'espace Simuler.
        let u = Profil::ulf();
        assert_eq!(u.espaces(), [Espace::Examiner, Espace::Comparer, Espace::Cohorte]);
        assert_eq!(u.etapes_de(Espace::Examiner).count(), u.etapes.len());
    }

    #[test]
    fn motifs_des_profils() {
        assert_eq!(Profil::foetal().motifs.len(), 6);
        assert_eq!(Profil::ulf().motifs[0], "bruit");
        let texte = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/profils/foetal.toml")).unwrap();
        let virgule = texte.replace("\"mouvement\"", "\"mouvement, flou\"");
        assert!(
            Profil::depuis_toml(&virgule)
                .unwrap_err()
                .to_string()
                .contains("virgule")
        );
    }

    #[test]
    fn seuils_du_controle_qualite() {
        assert_eq!(Profil::foetal().controle, SeuilsControle::default());
        assert_eq!(
            Profil::ulf().controle,
            SeuilsControle::default(),
            "table absente : valeurs par défaut"
        );
        let texte = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/profils/foetal.toml")).unwrap();
        let autre = texte.replace("angle_min_deg = 15.0", "angle_min_deg = 20.0");
        assert_eq!(Profil::depuis_toml(&autre).unwrap().controle.angle_min_deg, 20.0);
        let faux = texte.replace("contacts_max_pct = 10.0", "contacts_max_pct = 140.0");
        assert!(Profil::depuis_toml(&faux).unwrap_err().to_string().contains("contrôle"));
        let inconnu = texte.replace("euler = 2", "euler = 2\nchi = 2");
        assert!(Profil::depuis_toml(&inconnu).is_err(), "clé inconnue refusée");
    }

    #[test]
    fn les_profils_integres_sont_valides() {
        let ids = ids_integres();
        assert_eq!(ids, ["foetal", "ulf"]);
    }

    #[test]
    fn le_profil_foetal_garde_les_etapes_d_avant_les_profils() {
        // Les captures de référence des tests visuels montrent ces libellés et ces outils.
        let p = Profil::foetal();
        for etape in Etape::TOUTES {
            let vue = p.etapes[usize::from(etape.numero()) - 1].vue;
            assert_eq!(vue.etape_bids(), Some(etape));
            assert_eq!(p.libelle(vue), Some(etape.to_string()));
            assert_eq!(p.etape(etape.numero()).unwrap().outil, etape.outil());
        }
        assert_eq!(p.colonne_age(), Some(guioxide_bids::COLONNE_AGE));
        assert_eq!(p.contrastes, ["T2w"]);
    }

    #[test]
    fn age_ecrit_avec_l_unite_et_la_virgule() {
        let p = Profil::foetal();
        assert_eq!(p.format_age(30.5), "30,5 SA");
        assert_eq!(p.format_age(35.71), "35,7 SA");
        assert_eq!(Profil::ulf().format_age(2.0), "2,0");
    }

    #[test]
    fn numeros_et_etapes() {
        let p = Profil::ulf();
        assert_eq!(p.numero(Vue::SuperResolution), Some(2));
        assert_eq!(p.numero(Vue::Examen), None);
        assert_eq!(p.etape(0), None);
        assert_eq!(p.etape(3), None);
        assert_eq!(p.etape(1).map(|e| e.vue), Some(Vue::AcquisitionUlf));
        assert_eq!(p.premiere_vue(), Vue::AcquisitionUlf);
    }

    fn profil_bids(etapes: &str) -> String {
        format!(
            "id = \"essai\"\nnom = \"Essai\"\ndescription = \"\"\ndonnees = \"bids\"\ncontrastes = [\"T1w\"]\n{etapes}"
        )
    }

    #[test]
    fn un_profil_adulte_s_ecrit_sans_code() {
        let texte = profil_bids(
            "[age]\ncolonne = \"age\"\nunite = \"ans\"\nlibelle = \"âge\"\ndecimales = 0\n\
             [[etapes]]\nvue = \"examen\"\nnom = \"Examen\"\noutil = \"medoxide\"\n\
             [[etapes]]\nvue = \"surfaces\"\nnom = \"Surfaces\"\noutil = \"surfoxide\"\n",
        );
        let p = Profil::depuis_toml(&texte).unwrap();
        assert_eq!(p.format_age(34.0), "34 ans");
        assert_eq!(p.libelle(Vue::Surfaces).as_deref(), Some("2 Surfaces"));
    }

    #[test]
    fn profils_invalides_refuses() {
        let etape = |vue: &str| format!("[[etapes]]\nvue = \"{vue}\"\nnom = \"X\"\noutil = \"o\"\n");
        // Aucune étape.
        assert!(Profil::depuis_toml(&profil_bids("etapes = []\n")).is_err());
        // Vue répétée.
        assert!(Profil::depuis_toml(&profil_bids(&(etape("examen") + &etape("examen")))).is_err());
        // Vue ULF dans un profil BIDS.
        assert!(Profil::depuis_toml(&profil_bids(&etape("super-resolution"))).is_err());
        // Vue inconnue, champ inconnu.
        assert!(Profil::depuis_toml(&profil_bids(&etape("tractographie"))).is_err());
        assert!(Profil::depuis_toml(&(profil_bids(&etape("examen")) + "couleur = 3\n")).is_err());
        // Dix étapes.
        let dix: String = ["examen", "reconstruction", "surfaces", "simulation"]
            .iter()
            .cycle()
            .take(10)
            .map(|v| etape(v))
            .collect();
        assert!(Profil::depuis_toml(&profil_bids(&dix)).is_err());
    }

    #[test]
    fn demande_par_identifiant_ou_fichier() {
        assert_eq!(Profil::demander("ulf").unwrap().id, "ulf");
        assert!(matches!(Profil::demander("neonatal"), Err(ErreurProfil::Inconnu(_))));
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("mon-profil.toml");
        std::fs::write(
            &chemin,
            include_str!("../profils/foetal.toml").replace("\"foetal\"", "\"copie\""),
        )
        .unwrap();
        assert_eq!(Profil::demander(chemin.to_str().unwrap()).unwrap().id, "copie");
    }
}
