//! Courbes de croissance de référence (`docs/donnees.md`, « Courbes de croissance ») : moyenne et écart-type du volume
//! d'une structure en polynômes du second degré de l'âge, et place d'une mesure sur la courbe (z, centile).
//!
//! Une courbe ne vaut que pour la segmentation qui l'a produite : elle nomme ses étiquettes par leur abréviation, et
//! [`Courbes::convient`] exige que la table de la segmentation ait exactement ces étiquettes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{ErreurDonnees, TableEtiquettes, Tableau};

/// z du 95ᵉ centile d'une loi normale (celui des courbes publiées).
pub const Z95: f64 = 1.645;

/// Courbe d'une structure (cm³, âge en semaines d'aménorrhée).
#[derive(Clone, Debug, PartialEq)]
pub struct Courbe {
    pub structure: String,
    /// Abréviations (`dseg.tsv`) des étiquettes additionnées.
    pub abreviations: Vec<String>,
    /// `a, b, c` de la moyenne `a·âge² + b·âge + c`.
    pub moyenne: [f64; 3],
    /// `a, b, c` de l'écart-type.
    pub ecart_type: [f64; 3],
    /// Âges couverts par les témoins.
    pub ages: (f64, f64),
}

/// Place d'une mesure sur sa courbe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub z: f64,
    /// Centile, de 0 à 100.
    pub centile: f64,
}

impl Position {
    /// Hors de l'intervalle du 5ᵉ au 95ᵉ centile.
    pub fn hors_bande(&self) -> bool {
        self.z.abs() > Z95
    }
}

fn polynome([a, b, c]: [f64; 3], x: f64) -> f64 {
    (a * x + b) * x + c
}

impl Courbe {
    /// Volume attendu à `z` écarts-types de la moyenne ; `None` hors des âges couverts.
    pub fn volume(&self, age: f64, z: f64) -> Option<f64> {
        (self.ages.0..=self.ages.1)
            .contains(&age)
            .then(|| polynome(self.moyenne, age) + z * polynome(self.ecart_type, age))
    }

    /// Place d'un volume (cm³) à cet âge ; `None` hors des âges couverts.
    pub fn situer(&self, age: f64, volume: f64) -> Option<Position> {
        let z = (volume - self.volume(age, 0.0)?) / polynome(self.ecart_type, age);
        z.is_finite().then(|| Position {
            z,
            centile: 100.0 * repartition_normale(z),
        })
    }
}

/// Courbes d'une même segmentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Courbes {
    pub courbes: Vec<Courbe>,
    /// Référence à citer à côté des centiles.
    pub source: String,
}

impl Courbes {
    /// Lit le TSV des courbes ; refuse un nombre illisible, une étiquette comptée deux fois, ou un écart-type nul ou
    /// négatif dans les âges couverts (le centile n'aurait pas de sens).
    pub fn lire(chemin: &Path) -> Result<Courbes, ErreurDonnees> {
        Courbes::depuis(&Tableau::lire(chemin)?).map_err(|m| ErreurDonnees::format(chemin, m))
    }

    fn depuis(t: &Tableau) -> Result<Courbes, String> {
        let mut vues = BTreeSet::new();
        let mut courbes = Vec::new();
        for i in 0..t.lignes.len() {
            let texte = |c: &str| t.valeur(i, c).ok_or(format!("ligne {} : « {c} » manque", i + 1));
            let nombre = |c: &str| {
                let v = texte(c)?;
                v.parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .ok_or(format!("ligne {} : « {c} » illisible ({v})", i + 1))
            };
            let courbe = Courbe {
                structure: texte("structure")?.to_owned(),
                abreviations: texte("abreviations")?.split(',').map(|a| a.trim().to_owned()).collect(),
                moyenne: [nombre("a")?, nombre("b")?, nombre("c")?],
                ecart_type: [nombre("sd_a")?, nombre("sd_b")?, nombre("sd_c")?],
                ages: (nombre("age_min")?, nombre("age_max")?),
            };
            for a in &courbe.abreviations {
                if !vues.insert(a.clone()) {
                    return Err(format!("étiquette « {a} » dans deux structures"));
                }
            }
            let (min, max) = courbe.ages;
            if min >= max {
                return Err(format!("{} : âges {min} à {max}", courbe.structure));
            }
            if (0..=100).any(|k| polynome(courbe.ecart_type, min + (max - min) * f64::from(k) / 100.0) <= 0.0) {
                return Err(format!("{} : écart-type nul ou négatif", courbe.structure));
            }
            courbes.push(courbe);
        }
        if courbes.is_empty() {
            return Err("aucune courbe".to_owned());
        }
        Ok(Courbes {
            courbes,
            source: t.valeur(0, "source").unwrap_or("source non précisée").to_owned(),
        })
    }

    /// Vrai si la segmentation décrite par `table` a exactement les étiquettes des courbes (hors fond).
    pub fn convient(&self, table: &TableEtiquettes) -> bool {
        let attendues: BTreeSet<&str> = self
            .courbes
            .iter()
            .flat_map(|c| c.abreviations.iter().map(String::as_str))
            .collect();
        let etiquettes = || table.etiquettes.iter().filter(|(i, _)| **i > 0);
        let presentes: BTreeSet<&str> = etiquettes().filter_map(|(_, e)| e.abreviation.as_deref()).collect();
        presentes == attendues && etiquettes().count() == attendues.len()
    }
}

impl Courbe {
    /// Volume (cm³) de la structure : somme de ses étiquettes ; une étiquette absente de l'image compte pour 0.
    pub fn mesurer(&self, table: &TableEtiquettes, volumes: &BTreeMap<u32, f64>) -> f64 {
        table
            .etiquettes
            .iter()
            .filter(|(_, e)| e.abreviation.as_ref().is_some_and(|a| self.abreviations.contains(a)))
            .map(|(i, _)| volumes.get(i).copied().unwrap_or(0.0))
            .sum()
    }
}

/// Fonction de répartition de la loi normale centrée réduite (approximation de `erfc` par Tchebychev, Numerical
/// Recipes, `erfcc` : erreur relative < 1,2 × 10⁻⁷).
fn repartition_normale(z: f64) -> f64 {
    let x = z.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.5 * x);
    const C: [f64; 10] = [
        -1.26551223,
        1.00002368,
        0.37409196,
        0.09678418,
        -0.18628806,
        0.27886807,
        -1.13520398,
        1.48851587,
        -0.82215223,
        0.17087277,
    ];
    let erfc = t * (-x * x + C.iter().rev().fold(0.0, |s, c| s * t + c)).exp();
    if z < 0.0 { erfc / 2.0 } else { 1.0 - erfc / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Etiquette;

    // Courbes inventées : aucune valeur publiée dans le dépôt.
    const TSV: &str = "structure\tabreviations\ta\tb\tc\tsd_a\tsd_b\tsd_c\tage_min\tage_max\tsource\n\
        Cortex\tG_L,G_R\t0\t2\t-10\t0\t0\t4\t20\t40\ttest\n\
        Tronc\tT\t0.01\t0\t0\t0\t0.1\t0\t20\t40\ttest\n";

    fn table(abreviations: &[&str]) -> TableEtiquettes {
        let e = |a: &str| Etiquette {
            nom: a.to_owned(),
            abreviation: Some(a.to_owned()),
            couleur: [0; 3],
        };
        TableEtiquettes {
            etiquettes: (0..).zip(["fond"].iter().chain(abreviations).map(|a| e(a))).collect(),
        }
    }

    #[test]
    fn z_et_centile() {
        let c = Courbes::depuis(&Tableau::depuis_texte(TSV)).unwrap();
        let cortex = &c.courbes[0];
        assert_eq!(cortex.volume(30.0, 0.0), Some(50.0));
        assert_eq!(cortex.volume(30.0, -1.0), Some(46.0));
        let p = cortex.situer(30.0, 50.0).unwrap();
        assert!(p.z == 0.0 && (p.centile - 50.0).abs() < 1e-4, "{p:?}");
        let p = cortex.situer(30.0, 50.0 + 4.0 * 1.959964).unwrap();
        assert!((p.centile - 97.5).abs() < 1e-3 && p.hors_bande(), "{p:?}");
        let p = cortex.situer(30.0, 50.0 - 4.0 * 1.644854).unwrap();
        assert!((p.centile - 5.0).abs() < 1e-3 && !p.hors_bande(), "{p:?}");
        assert_eq!(cortex.situer(19.9, 50.0), None, "hors des âges couverts");
        assert_eq!(cortex.situer(40.1, 50.0), None);
    }

    #[test]
    fn seulement_la_segmentation_des_courbes() {
        let c = Courbes::depuis(&Tableau::depuis_texte(TSV)).unwrap();
        assert!(c.convient(&table(&["G_L", "G_R", "T"])));
        assert!(!c.convient(&table(&["G_L", "G_R"])), "étiquette manquante");
        assert!(!c.convient(&table(&["G_L", "G_R", "T", "autre"])), "protocole plus fin");
        assert!(!c.convient(&TableEtiquettes::default()));
    }

    #[test]
    fn mesure_par_abreviation() {
        let c = Courbes::depuis(&Tableau::depuis_texte(TSV)).unwrap();
        // Numéros dans un autre ordre que celui des courbes : seule l'abréviation compte.
        let t = table(&["T", "G_R", "G_L"]);
        let v = BTreeMap::from([(1, 3.0), (2, 20.0), (3, 22.0)]);
        assert_eq!(c.courbes[0].mesurer(&t, &v), 42.0);
        assert_eq!(c.courbes[1].mesurer(&t, &v), 3.0);
        assert_eq!(c.courbes[1].mesurer(&t, &BTreeMap::new()), 0.0);
    }

    #[test]
    fn courbes_refusees() {
        let erreur = |de: &str, a: &str| Courbes::depuis(&Tableau::depuis_texte(&TSV.replace(de, a))).unwrap_err();
        assert!(erreur("Tronc\tT", "Tronc\tG_L").contains("deux structures"));
        assert!(erreur("0.1\t0\t20", "0.1\t-2.5\t20").contains("écart-type"));
        assert!(erreur("-10", "x").contains("illisible"));
        assert!(erreur("sd_a", "autre").contains("manque"));
        assert!(Courbes::depuis(&Tableau::default()).is_err());
    }
}
