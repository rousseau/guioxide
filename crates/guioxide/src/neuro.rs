//! Couches du tableau Neurosciences (E164), calculées pour l'affichage à partir des fichiers du contrat 1.2 : axe des
//! plis tiré des courbures principales, champs volumiques (expansion, déplacement) lus aux sommets d'une surface,
//! glyphes sur une surface, valeurs par tétraèdre d'un état de simulation.
//!
//! Rien de scientifique n'est calculé ici : courbures, directions, déformations et contraintes viennent des outils
//! producteurs (ou de l'adaptateur de maquette). guioxide choisit, échantillonne et dessine.

use guioxide_data::{ChampVectoriel, Maillage, MaillageVolumique};
use guioxide_geom::Volume;
use guioxide_view::geometrie3d::glyphes;
use guioxide_view::vue3d::normales;

/// Nombre de glyphes visés par surface (un sommet sur `n / GLYPHES`).
pub const GLYPHES: usize = 3000;

/// Axe des plis en chaque sommet : la direction principale de plus petite courbure en valeur absolue (le long d'une
/// crête gyrale ou d'un fond de sillon, la surface est presque droite ; en travers, elle est très courbée).
pub fn axe_des_plis(k1: &[f32], k2: &[f32], d1: &[[f32; 3]], d2: &[[f32; 3]]) -> Vec<[f32; 3]> {
    k1.iter()
        .zip(k2)
        .zip(d1.iter().zip(d2))
        .map(|((a, b), (u, v))| if a.abs() <= b.abs() { *u } else { *v })
        .collect()
}

/// Valeur d'un volume (mm, RAS) en chaque sommet, interpolée ; `NaN` hors de la grille.
pub fn aux_sommets(volume: &Volume, sommets: &[[f32; 3]]) -> Vec<f32> {
    sommets
        .iter()
        .map(|p| volume.trilineaire(p.map(f64::from)).unwrap_or(f32::NAN))
        .collect()
}

/// Vecteur d'un champ (déplacement, mm) en chaque sommet ; `None` hors de la grille.
pub fn vecteurs_aux_sommets(champ: &ChampVectoriel, sommets: &[[f32; 3]]) -> Vec<Option<[f32; 3]>> {
    sommets
        .iter()
        .map(|p| {
            champ
                .en(p.map(f64::from))
                .filter(|v| v.len() >= 3)
                .map(|v| [v[0], v[1], v[2]])
        })
        .collect()
}

/// Norme de chaque vecteur ; `NaN` là où il manque.
pub fn normes(v: &[Option<[f32; 3]>]) -> Vec<f32> {
    v.iter()
        .map(|x| x.map_or(f32::NAN, |[a, b, c]| (a * a + b * b + c * c).sqrt()))
        .collect()
}

/// Glyphes sur une surface : un bâtonnet le long de la direction donnée, sur un sommet sur `n / GLYPHES`, décollé de
/// la surface le long de sa normale (pour ne pas s'y enfoncer). Les directions nulles ou absentes n'en donnent pas.
pub fn glyphes_sur(m: &Maillage, directions: &[[f32; 3]], longueur: f32, largeur: f32) -> Maillage {
    let pas = m.sommets.len().div_ceil(GLYPHES).max(1);
    let n = normales(m);
    let (origines, dirs): (Vec<[f32; 3]>, Vec<[f32; 3]>) = (0..m.sommets.len().min(directions.len()))
        .step_by(pas)
        .map(|i| {
            let p = m.sommets[i];
            let o = std::array::from_fn(|c| p[c] + 0.4 * n[i][c]);
            (o, directions[i])
        })
        .unzip();
    glyphes(&origines, &dirs, longueur, largeur).0
}

/// Une valeur par tétraèdre tirée d'un champ du `.vtu` : le champ par tétraèdre s'il existe (norme, ou von Mises
/// pour un tenseur), sinon le champ par nœud moyenné sur les quatre sommets ; `None` si le champ est absent.
pub fn valeurs_tetras(m: &MaillageVolumique, nom: &str) -> Option<Vec<f32>> {
    if let Some(c) = m.champ_tetras(nom) {
        return Some(c.scalaire());
    }
    let noeuds = m.champ_noeuds(nom)?.scalaire();
    Some(
        m.tetras
            .iter()
            .map(|t| {
                t.iter()
                    .map(|&i| noeuds.get(i as usize).copied().unwrap_or(f32::NAN))
                    .sum::<f32>()
                    / 4.0
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use guioxide_data::ChampVtu;

    #[test]
    fn axe_des_plis_le_long_de_la_plus_petite_courbure() {
        // Crête (k1 = 0,5, k2 ≈ 0) : axe = d2 ; fond de sillon (k1 ≈ 0, k2 = −0,6) : axe = d1.
        let d1 = [[1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let d2 = [[0.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let axe = axe_des_plis(&[0.5, 0.02], &[0.01, -0.6], &d1, &d2);
        assert_eq!(axe, [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]);
    }

    #[test]
    fn valeurs_par_tetraedre() {
        let m = MaillageVolumique {
            sommets: vec![[0.0; 3]; 5],
            tetras: vec![[0, 1, 2, 3], [1, 2, 3, 4]],
            champs_noeuds: vec![ChampVtu {
                nom: "displacement".into(),
                composantes: 3,
                valeurs: vec![
                    0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 4.0, 0.0, 0.0, 0.0, 4.0, 3.0, 4.0, 0.0,
                ],
            }],
            champs_tetras: vec![ChampVtu {
                nom: "jacobian".into(),
                composantes: 1,
                valeurs: vec![1.2, 0.9],
            }],
        };
        assert_eq!(valeurs_tetras(&m, "jacobian").unwrap(), [1.2, 0.9]);
        assert_eq!(
            valeurs_tetras(&m, "displacement").unwrap(),
            [3.0, 17.0 / 4.0],
            "normes moyennées"
        );
        assert_eq!(valeurs_tetras(&m, "stress"), None);
    }

    #[test]
    fn glyphes_un_sommet_sur_n() {
        // Grille plane de 100 × 100 sommets : environ GLYPHES glyphes, à 6 sommets par prisme.
        let mut m = Maillage::default();
        for j in 0..100 {
            for i in 0..100 {
                m.sommets.push([i as f32, j as f32, 0.0]);
            }
        }
        for j in 0..99u32 {
            for i in 0..99u32 {
                let a = j * 100 + i;
                m.faces.push([a, a + 1, a + 100]);
                m.faces.push([a + 1, a + 101, a + 100]);
            }
        }
        let g = glyphes_sur(&m, &vec![[1.0, 0.0, 0.0]; 10_000], 1.0, 0.2);
        let n = g.sommets.len() / 6;
        assert!((2500..=GLYPHES).contains(&n), "{n} glyphes");
        // Décollés de 0,4 le long de la normale (±z selon l'orientation des faces).
        assert!(
            g.sommets.iter().all(|p| (p[2].abs() - 0.4).abs() < 0.2),
            "{:?}",
            &g.sommets[..3]
        );
    }
}
