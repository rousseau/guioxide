//! Indicateurs de qualité des maillages, calculés à la volée par guioxide (contrôle qualité, E163) : angle minimal
//! des triangles, caractéristique d'Euler, distance d'une surface à l'autre, jacobien normalisé des tétraèdres.
//!
//! Ce sont des contrôles légers et locaux : rien n'est écrit, sauf l'avis de l'opérateur (`qc.tsv`). Les couches
//! scientifiques (courbure, contrainte…) restent calculées par les outils qui les produisent.

use std::collections::HashSet;

use crate::Maillage;

/// Angle minimal de chaque triangle, en degrés (0 pour un triangle dégénéré).
pub fn angles_minimaux(m: &Maillage) -> Vec<f32> {
    m.faces
        .iter()
        .map(|f| {
            let [a, b, c] = f.map(|i| m.sommets.get(i as usize).copied().unwrap_or_default());
            [angle(a, b, c), angle(b, c, a), angle(c, a, b)]
                .into_iter()
                .fold(f32::INFINITY, f32::min)
        })
        .collect()
}

/// Angle en `a` du triangle `a b c`, en degrés.
fn angle(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let u = difference(b, a);
    let v = difference(c, a);
    let (nu, nv) = (norme(u), norme(v));
    if nu == 0.0 || nv == 0.0 {
        return 0.0;
    }
    // atan2 : précis aux petits angles, contrairement à acos.
    norme(vectoriel(u, v)).atan2(scalaire(u, v)).to_degrees()
}

/// Valeur par sommet tirée d'une valeur par face : le minimum sur les faces voisines (sommet isolé : `f32::NAN`).
pub fn minimum_par_sommet(m: &Maillage, par_face: &[f32]) -> Vec<f32> {
    let mut v = vec![f32::NAN; m.sommets.len()];
    for (f, &x) in m.faces.iter().zip(par_face) {
        for &i in f {
            if let Some(s) = v.get_mut(i as usize) {
                *s = if s.is_nan() { x } else { s.min(x) };
            }
        }
    }
    v
}

/// Caractéristique d'Euler `V − E + F` (2 pour une sphère, par hémisphère).
pub fn caracteristique_euler(m: &Maillage) -> i64 {
    let mut aretes = HashSet::with_capacity(m.faces.len() * 3 / 2 + 1);
    for &[a, b, c] in &m.faces {
        for (x, y) in [(a, b), (b, c), (c, a)] {
            aretes.insert((x.min(y), x.max(y)));
        }
    }
    m.sommets.len() as i64 - aretes.len() as i64 + m.faces.len() as i64
}

/// Pour chaque point de `de`, distance au sommet le plus proche de `vers` (distance piale → blanche : épaisseur
/// approchée, contacts entre surfaces). `vers` vide : `f32::INFINITY`.
pub fn distances_plus_proches(de: &[[f32; 3]], vers: &[[f32; 3]]) -> Vec<f32> {
    let Some(grille) = Grille::new(vers) else {
        return vec![f32::INFINITY; de.len()];
    };
    de.iter().map(|&p| grille.plus_proche(p).1).collect()
}

/// Grille régulière de points pour la recherche du plus proche voisin.
struct Grille<'a> {
    points: &'a [[f32; 3]],
    min: [f32; 3],
    pas: f32,
    dims: [usize; 3],
    /// Indices des points rangés par case ; `debuts[k]..debuts[k + 1]` : les points de la case `k`.
    debuts: Vec<u32>,
    rangs: Vec<u32>,
}

impl<'a> Grille<'a> {
    fn new(points: &'a [[f32; 3]]) -> Option<Grille<'a>> {
        let premier = *points.first()?;
        let (mut min, mut max) = (premier, premier);
        for p in points {
            for c in 0..3 {
                min[c] = min[c].min(p[c]);
                max[c] = max[c].max(p[c]);
            }
        }
        let etendue: [f32; 3] = std::array::from_fn(|c| (max[c] - min[c]).max(1e-6));
        // Environ deux points par case.
        let volume = etendue.iter().product::<f32>();
        let pas = (volume / (points.len() as f32 / 2.0).max(1.0)).cbrt().max(1e-6);
        let dims = etendue.map(|e| ((e / pas) as usize + 1).min(1024));
        let mut grille = Grille {
            points,
            min,
            pas,
            dims,
            debuts: vec![0; dims[0] * dims[1] * dims[2] + 1],
            rangs: vec![0; points.len()],
        };
        let cases: Vec<usize> = points.iter().map(|&p| grille.indice(grille.case(p))).collect();
        for &k in &cases {
            grille.debuts[k + 1] += 1;
        }
        for k in 1..grille.debuts.len() {
            grille.debuts[k] += grille.debuts[k - 1];
        }
        let mut place = grille.debuts.clone();
        for (i, &k) in cases.iter().enumerate() {
            grille.rangs[place[k] as usize] = i as u32;
            place[k] += 1;
        }
        Some(grille)
    }

    fn case(&self, p: [f32; 3]) -> [usize; 3] {
        std::array::from_fn(|c| (((p[c] - self.min[c]) / self.pas).max(0.0) as usize).min(self.dims[c] - 1))
    }

    fn indice(&self, [i, j, k]: [usize; 3]) -> usize {
        (k * self.dims[1] + j) * self.dims[0] + i
    }

    /// Indice et distance du point le plus proche de `p` : coquilles de cases de plus en plus larges, jusqu'à ce que
    /// la coquille suivante soit plus loin que le meilleur point trouvé.
    fn plus_proche(&self, p: [f32; 3]) -> (u32, f32) {
        let centre = self.case(p);
        let mut meilleur = (0u32, f32::INFINITY);
        let rayon_max = *self.dims.iter().max().unwrap_or(&1);
        for r in 0..=rayon_max {
            // Distance minimale de `p` à une case de la coquille `r` : au moins (r − 1) pas.
            if r > 0 && (r as f32 - 1.0) * self.pas > meilleur.1 {
                break;
            }
            let bas: [i64; 3] = std::array::from_fn(|c| centre[c] as i64 - r as i64);
            let haut: [i64; 3] = std::array::from_fn(|c| centre[c] as i64 + r as i64);
            for k in bas[2].max(0)..=haut[2].min(self.dims[2] as i64 - 1) {
                for j in bas[1].max(0)..=haut[1].min(self.dims[1] as i64 - 1) {
                    for i in bas[0].max(0)..=haut[0].min(self.dims[0] as i64 - 1) {
                        let sur_coquille = [i, j, k]
                            .iter()
                            .zip(bas.iter().zip(&haut))
                            .any(|(&x, (&b, &h))| x == b || x == h);
                        if !sur_coquille {
                            continue;
                        }
                        let n = self.indice([i as usize, j as usize, k as usize]);
                        for &q in &self.rangs[self.debuts[n] as usize..self.debuts[n + 1] as usize] {
                            let d = norme(difference(self.points[q as usize], p));
                            if d < meilleur.1 {
                                meilleur = (q, d);
                            }
                        }
                    }
                }
            }
        }
        meilleur
    }
}

/// Orientation majoritaire des tétraèdres : `1.0` si la plupart ont un volume signé positif, `-1.0` sinon (les
/// maillages de gyroxide sont orientés à l'envers ; on juge chaque élément par rapport à la majorité).
pub fn orientation_majoritaire(sommets: &[[f32; 3]], tetras: &[[u32; 4]]) -> f32 {
    let positifs = tetras.iter().filter(|&&t| produit_mixte(sommets, t) > 0.0).count();
    if 2 * positifs >= tetras.len() { 1.0 } else { -1.0 }
}

/// Jacobien normalisé (« scaled Jacobian » de Verdict) de chaque tétraèdre, rapporté à l'orientation majoritaire :
/// 1 pour un tétraèdre régulier, proche de 0 pour un élément aplati, ≤ 0 pour un élément retourné.
pub fn jacobiens_normalises(sommets: &[[f32; 3]], tetras: &[[u32; 4]]) -> Vec<f32> {
    let signe = orientation_majoritaire(sommets, tetras);
    tetras
        .iter()
        .map(|&t| {
            let [p0, p1, p2, p3] = t.map(|i| sommets.get(i as usize).copied().unwrap_or_default());
            let l0 = difference(p1, p0);
            let l1 = difference(p2, p1);
            let l2 = difference(p0, p2);
            let l3 = difference(p3, p0);
            let l4 = difference(p3, p1);
            let l5 = difference(p3, p2);
            let jacobien = scalaire(l3, vectoriel(l2, l0));
            let n = [l0, l1, l2, l3, l4, l5].map(norme);
            let lambda = [
                n[0] * n[2] * n[3],
                n[0] * n[1] * n[4],
                n[1] * n[2] * n[5],
                n[3] * n[4] * n[5],
                jacobien.abs(),
            ]
            .into_iter()
            .fold(0.0f32, f32::max);
            if lambda <= f32::MIN_POSITIVE {
                return 0.0;
            }
            (signe * jacobien * std::f32::consts::SQRT_2 / lambda).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Six fois le volume signé du tétraèdre.
fn produit_mixte(sommets: &[[f32; 3]], t: [u32; 4]) -> f32 {
    let [a, b, c, d] = t.map(|i| sommets.get(i as usize).copied().unwrap_or_default());
    scalaire(difference(b, a), vectoriel(difference(c, a), difference(d, a)))
}

/// Centre d'un élément (moyenne de ses sommets).
pub fn centre<const N: usize>(sommets: &[[f32; 3]], element: [u32; N]) -> [f32; 3] {
    let mut s = [0.0f32; 3];
    for i in element {
        let p = sommets.get(i as usize).copied().unwrap_or_default();
        for c in 0..3 {
            s[c] += p[c];
        }
    }
    s.map(|x| x / N.max(1) as f32)
}

fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scalaire(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn vectoriel(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norme(a: [f32; 3]) -> f32 {
    scalaire(a, a).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tétraèdre fermé (surface) : 4 sommets, 4 faces orientées vers l'extérieur.
    fn tetraedre() -> Maillage {
        Maillage {
            sommets: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            faces: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            ..Maillage::default()
        }
    }

    #[test]
    fn angles_et_euler() {
        let m = tetraedre();
        let a = angles_minimaux(&m);
        // Trois triangles rectangles isocèles (45°) et un équilatéral (60°).
        for x in &a[..3] {
            assert!((x - 45.0).abs() < 1e-4, "{x}");
        }
        assert!((a[3] - 60.0).abs() < 1e-4);
        assert_eq!(caracteristique_euler(&m), 2, "sphère");
        let par_sommet = minimum_par_sommet(&m, &a);
        assert!((par_sommet[1] - 45.0).abs() < 1e-4);
        // Un trou (face retirée) : disque, χ = 1.
        let mut ouvert = m.clone();
        ouvert.faces.pop();
        assert_eq!(caracteristique_euler(&ouvert), 1);
        // Triangle dégénéré : angle nul.
        let plat = Maillage {
            sommets: vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            faces: vec![[0, 1, 2]],
            ..Maillage::default()
        };
        assert_eq!(angles_minimaux(&plat), [0.0]);
    }

    #[test]
    fn plus_proche_voisin_comme_la_force_brute() {
        // Nuage pseudo-aléatoire reproductible, et requêtes dedans et dehors.
        let mut graine = 12345u64;
        let mut hasard = || {
            graine = graine
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((graine >> 33) as f32 / (1u64 << 31) as f32) * 40.0 - 20.0
        };
        let vers: Vec<[f32; 3]> = (0..3000).map(|_| [hasard(), hasard(), hasard() * 0.3]).collect();
        let de: Vec<[f32; 3]> = (0..500).map(|_| [hasard() * 1.5, hasard(), hasard()]).collect();
        let d = distances_plus_proches(&de, &vers);
        for (p, &x) in de.iter().zip(&d) {
            let attendu = vers
                .iter()
                .map(|&q| norme(difference(q, *p)))
                .fold(f32::INFINITY, f32::min);
            assert!((x - attendu).abs() < 1e-5, "{x} ≠ {attendu}");
        }
        assert_eq!(distances_plus_proches(&de[..2], &[]), [f32::INFINITY; 2]);
        assert_eq!(distances_plus_proches(&[[1.0, 2.0, 3.0]], &[[1.0, 2.0, 3.0]]), [0.0]);
    }

    #[test]
    fn jacobien_normalise() {
        // Tétraèdre régulier : 1 ; coin de cube : √2/2 ; le même retourné, dans un maillage majoritairement positif.
        let h = (2.0f32 / 3.0).sqrt();
        let sommets = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.5, 3f32.sqrt() / 2.0, 0.0],
            [0.5, 3f32.sqrt() / 6.0, h],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let tetras = vec![[0, 1, 2, 3], [0, 1, 4, 5], [0, 1, 4, 5], [0, 4, 1, 5]];
        let j = jacobiens_normalises(&sommets, &tetras);
        assert!((j[0] - 1.0).abs() < 1e-5, "{}", j[0]);
        assert!((j[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5, "{}", j[1]);
        assert!(
            (j[3] + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5,
            "retourné : {}",
            j[3]
        );
        // Maillage orienté à l'envers (comme gyroxide) : le même jugement, au signe de la majorité près.
        let envers: Vec<[u32; 4]> = tetras.iter().map(|&[a, b, c, d]| [a, c, b, d]).collect();
        assert_eq!(orientation_majoritaire(&sommets, &envers), -1.0);
        let j2 = jacobiens_normalises(&sommets, &envers);
        for (x, y) in j.iter().zip(&j2) {
            assert!((x - y).abs() < 1e-5);
        }
        assert_eq!(centre(&sommets, [0, 1, 4, 5]), [0.25, 0.25, 0.25]);
    }
}
