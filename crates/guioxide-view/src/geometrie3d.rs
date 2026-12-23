//! Géométrie à afficher dans la vue 3D, calculée sur le processeur : plan de coupe, bord d'un maillage tétraédrique
//! coupé, glyphes (bâtonnets orientés). Le résultat est un [`Maillage`] ordinaire, rendu par [`crate::vue3d`].

use std::collections::HashMap;

use guioxide_data::Maillage;

/// Plan de coupe : garde les points `p` tels que `normale · p ≤ decalage` (le demi-espace « derrière » la normale).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanCoupe {
    pub normale: [f32; 3],
    pub decalage: f32,
}

impl PlanCoupe {
    /// Plan passant par `point`, de normale `normale` (normalisée ici).
    pub fn par_point(normale: [f32; 3], point: [f32; 3]) -> PlanCoupe {
        let normale = normaliser(normale);
        PlanCoupe {
            normale,
            decalage: scalaire(normale, point),
        }
    }

    pub fn garde(&self, p: [f32; 3]) -> bool {
        scalaire(self.normale, p) <= self.decalage
    }
}

/// Maillage volumique en tétraèdres (indices des sommets à partir de 0).
#[derive(Clone, Debug, Default)]
pub struct Tetraedres {
    pub sommets: Vec<[f32; 3]>,
    pub tetras: Vec<[u32; 4]>,
}

/// Bord d'un ensemble de tétraèdres : triangles à sommets non partagés (rendu à facettes), et pour chaque triangle le
/// tétraèdre dont il est la face, pour colorer par une valeur par tétraèdre (qualité, contrainte).
#[derive(Clone, Debug, Default)]
pub struct BordTetras {
    pub maillage: Maillage,
    pub tetra: Vec<u32>,
}

impl BordTetras {
    /// Couleurs par sommet à partir d'une couleur par tétraèdre.
    pub fn couleurs(&self, par_tetra: &[[u8; 3]]) -> Vec<[u8; 3]> {
        self.tetra
            .iter()
            .flat_map(|&t| [par_tetra.get(t as usize).copied().unwrap_or([200, 200, 200]); 3])
            .collect()
    }
}

impl Tetraedres {
    fn coins(&self, t: [u32; 4]) -> [[f32; 3]; 4] {
        t.map(|i| self.sommets[i as usize])
    }

    /// Volume signé de chaque tétraèdre (négatif : tétraèdre retourné).
    pub fn volumes_signes(&self) -> Vec<f32> {
        self.tetras
            .iter()
            .map(|&t| {
                let [a, b, c, d] = self.coins(t);
                scalaire(difference(b, a), vectoriel(difference(c, a), difference(d, a))) / 6.0
            })
            .collect()
    }

    /// Bord des tétraèdres gardés : les faces qui n'appartiennent qu'à un seul d'entre eux, orientées vers l'extérieur
    /// (à l'opposé du quatrième sommet).
    pub fn bord(&self, garder: impl Fn(usize) -> bool) -> BordTetras {
        const FACES: [[usize; 4]; 4] = [[1, 2, 3, 0], [0, 3, 2, 1], [0, 1, 3, 2], [0, 2, 1, 3]];
        let mut vues: HashMap<[u32; 3], (u32, [u32; 3], u32, u32)> = HashMap::new();
        for (k, &t) in self.tetras.iter().enumerate() {
            if !garder(k) {
                continue;
            }
            for f in FACES {
                let tri = [t[f[0]], t[f[1]], t[f[2]]];
                let mut cle = tri;
                cle.sort_unstable();
                vues.entry(cle)
                    .and_modify(|e| e.0 += 1)
                    .or_insert((1, tri, t[f[3]], k as u32));
            }
        }
        let mut faces: Vec<_> = vues.into_values().filter(|e| e.0 == 1).collect();
        // Ordre stable (la table de hachage n'en a pas) : par tétraèdre puis par face.
        faces.sort_unstable_by_key(|e| (e.3, e.1));
        let mut bord = BordTetras::default();
        for (_, tri, oppose, k) in faces {
            let [a, b, c] = tri.map(|i| self.sommets[i as usize]);
            let n = vectoriel(difference(b, a), difference(c, a));
            let vers_oppose = difference(self.sommets[oppose as usize], a);
            let (b, c) = if scalaire(n, vers_oppose) > 0.0 { (c, b) } else { (b, c) };
            let base = bord.maillage.sommets.len() as u32;
            bord.maillage.sommets.extend([a, b, c]);
            bord.maillage.faces.push([base, base + 1, base + 2]);
            bord.tetra.push(k);
        }
        bord
    }

    /// Bord des tétraèdres dont le centre est gardé par le plan : coupe « en escalier », sans couper les éléments, pour
    /// voir les tétraèdres eux-mêmes (qualité, retournements) dans l'épaisseur du maillage.
    pub fn coupe(&self, plan: &PlanCoupe) -> BordTetras {
        self.bord(|k| {
            let c = self.coins(self.tetras[k]);
            plan.garde(std::array::from_fn(|j| c.iter().map(|p| p[j]).sum::<f32>() / 4.0))
        })
    }
}

/// Glyphes : un bâtonnet (prisme triangulaire) centré sur chaque origine, le long de sa direction (non orientée :
/// directions principales de courbure, orientation des plis). `longueur` et `largeur` en unités du monde. Les
/// directions nulles ne donnent pas de glyphe. Renvoie le maillage et, pour chaque sommet, l'indice de son glyphe.
pub fn glyphes(origines: &[[f32; 3]], directions: &[[f32; 3]], longueur: f32, largeur: f32) -> (Maillage, Vec<u32>) {
    let mut m = Maillage::default();
    let mut indice = Vec::new();
    for (k, (o, d)) in origines.iter().zip(directions).enumerate() {
        if norme(*d) == 0.0 || !d.iter().all(|v| v.is_finite()) {
            continue;
        }
        let d = normaliser(*d);
        // Base orthonormée autour de d : un axe pris le moins aligné possible avec d.
        let axe = if d[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let e1 = normaliser(vectoriel(d, axe));
        let e2 = vectoriel(d, e1);
        let r = largeur / 2.0;
        let base = m.sommets.len() as u32;
        for s in [-0.5f32, 0.5] {
            for j in 0..3 {
                let a = j as f32 * std::f32::consts::TAU / 3.0;
                let (c, si) = (a.cos() * r, a.sin() * r);
                m.sommets.push(std::array::from_fn(|i| {
                    o[i] + s * longueur * d[i] + c * e1[i] + si * e2[i]
                }));
            }
        }
        for j in 0..3u32 {
            let (a, b) = (j, (j + 1) % 3);
            m.faces.push([base + a, base + b, base + 3 + b]);
            m.faces.push([base + a, base + 3 + b, base + 3 + a]);
        }
        // Bouchons.
        m.faces.push([base, base + 2, base + 1]);
        m.faces.push([base + 3, base + 4, base + 5]);
        indice.extend([k as u32; 6]);
    }
    (m, indice)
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

fn normaliser(a: [f32; 3]) -> [f32; 3] {
    let n = norme(a);
    if n > 0.0 { a.map(|x| x / n) } else { a }
}

/// Surface d'une étiquette d'une segmentation (voxels égaux à `etiquette`), en coordonnées du monde : « surface nets »
/// (un sommet par cellule de 2 × 2 × 2 voxels traversée par le bord, au milieu des arêtes coupées, des quadrilatères
/// entre cellules voisines), lissée par Taubin. Surface fermée, orientée vers l'extérieur ; maillage vide si
/// l'étiquette est absente. Affichage seulement : ce n'est pas un maillage de calcul.
pub fn surface_etiquette(volume: &guioxide_geom::Volume, etiquette: u32, lissage: usize) -> Maillage {
    let [nx, ny, nz] = volume.dims();
    let v = volume.voxels();
    let dedans = |i: isize, j: isize, k: isize| {
        i >= 0
            && j >= 0
            && k >= 0
            && (i as usize) < nx
            && (j as usize) < ny
            && (k as usize) < nz
            && v[i as usize + nx * (j as usize + ny * k as usize)].round() as i64 == i64::from(etiquette)
    };
    // Cellule q (de −1 à n − 1 sur chaque axe) : coins q + {0, 1}³.
    let (cx, cy) = (nx + 1, ny + 1);
    let cellule = |i: isize, j: isize, k: isize| (i + 1) as usize + cx * ((j + 1) as usize + cy * (k + 1) as usize);
    let mut indice: HashMap<usize, u32> = HashMap::new();
    let mut m = Maillage::default();
    const COINS: [[isize; 3]; 8] = [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [0, 1, 1],
        [1, 1, 1],
    ];
    const ARETES: [(usize, usize); 12] = [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut sommet = |m: &mut Maillage, i: isize, j: isize, k: isize| -> u32 {
        *indice.entry(cellule(i, j, k)).or_insert_with(|| {
            let etat: [bool; 8] = COINS.map(|c| dedans(i + c[0], j + c[1], k + c[2]));
            let (mut s, mut n) = ([0.0f32; 3], 0.0f32);
            for (a, b) in ARETES {
                if etat[a] != etat[b] {
                    for c in 0..3 {
                        s[c] += (COINS[a][c] + COINS[b][c]) as f32 / 2.0;
                    }
                    n += 1.0;
                }
            }
            let n = n.max(1.0);
            m.sommets
                .push([i as f32 + s[0] / n, j as f32 + s[1] / n, k as f32 + s[2] / n]);
            (m.sommets.len() - 1) as u32
        })
    };
    // Une face par paire de voxels voisins (p, p + e_a) dont un seul est dedans, entre les 4 cellules qui partagent
    // leur face commune ; (a, b, c) en ordre direct, sens donné par le côté qui est dedans.
    for k in -1..nz as isize {
        for j in -1..ny as isize {
            for i in -1..nx as isize {
                let p = [i, j, k];
                let ici = dedans(i, j, k);
                for a in 0..3 {
                    let mut q = p;
                    q[a] += 1;
                    let la = dedans(q[0], q[1], q[2]);
                    if ici == la {
                        continue;
                    }
                    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
                    let coin = |db: isize, dc: isize| {
                        let mut r = p;
                        r[b] += db - 1;
                        r[c] += dc - 1;
                        r
                    };
                    let cs = [coin(0, 0), coin(1, 0), coin(1, 1), coin(0, 1)];
                    if cs
                        .iter()
                        .any(|r| r.iter().zip([nx, ny, nz]).any(|(&x, n)| x < -1 || x >= n as isize))
                    {
                        continue;
                    }
                    let s = cs.map(|r| sommet(&mut m, r[0], r[1], r[2]));
                    let quad = if ici { s } else { [s[3], s[2], s[1], s[0]] };
                    m.faces.push([quad[0], quad[1], quad[2]]);
                    m.faces.push([quad[0], quad[2], quad[3]]);
                }
            }
        }
    }
    lisser_taubin(&mut m, lissage);
    // Voxel → monde ; une affine qui retourne l'espace retourne aussi les faces.
    for p in &mut m.sommets {
        *p = volume.vers_monde(p.map(f64::from)).map(|x| x as f32);
    }
    let a = volume.affine();
    let col = |c: usize| a.colonne(c);
    let (u, w, z) = (col(0), col(1), col(2));
    let det =
        u[0] * (w[1] * z[2] - w[2] * z[1]) - u[1] * (w[0] * z[2] - w[2] * z[0]) + u[2] * (w[0] * z[1] - w[1] * z[0]);
    if det < 0.0 {
        for f in &mut m.faces {
            f.swap(1, 2);
        }
    }
    m
}

/// Lissage de Taubin (λ = 0,5, μ = −0,53) : adoucit les marches sans rétrécir la surface.
fn lisser_taubin(m: &mut Maillage, iterations: usize) {
    let n = m.sommets.len();
    let mut voisins: Vec<Vec<u32>> = vec![Vec::new(); n];
    for f in &m.faces {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            voisins[a as usize].push(b);
            voisins[b as usize].push(a);
        }
    }
    for v in &mut voisins {
        v.sort_unstable();
        v.dedup();
    }
    for _ in 0..iterations {
        for facteur in [0.5f32, -0.53] {
            let anciens = m.sommets.clone();
            for (i, p) in m.sommets.iter_mut().enumerate() {
                let vs = &voisins[i];
                if vs.is_empty() {
                    continue;
                }
                let mut moyenne = [0.0f32; 3];
                for &j in vs {
                    for c in 0..3 {
                        moyenne[c] += anciens[j as usize][c];
                    }
                }
                for c in 0..3 {
                    p[c] += facteur * (moyenne[c] / vs.len() as f32 - anciens[i][c]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cube unité coupé en 6 tétraèdres (Kuhn), tous de volume positif.
    fn cube() -> Tetraedres {
        let sommets = (0..8)
            .map(|i| [(i & 1) as f32, ((i >> 1) & 1) as f32, ((i >> 2) & 1) as f32])
            .collect();
        let tetras = vec![
            [0, 1, 3, 7],
            [0, 3, 2, 7],
            [0, 2, 6, 7],
            [0, 6, 4, 7],
            [0, 4, 5, 7],
            [0, 5, 1, 7],
        ];
        Tetraedres { sommets, tetras }
    }

    fn centre(m: &Maillage, f: [u32; 3]) -> [f32; 3] {
        std::array::from_fn(|j| f.iter().map(|&i| m.sommets[i as usize][j]).sum::<f32>() / 3.0)
    }

    fn normale(m: &Maillage, f: [u32; 3]) -> [f32; 3] {
        let [a, b, c] = f.map(|i| m.sommets[i as usize]);
        vectoriel(difference(b, a), difference(c, a))
    }

    #[test]
    fn volumes_et_retournement() {
        let mut t = cube();
        let v = t.volumes_signes();
        assert!(v.iter().all(|&x| x.abs() > 0.0));
        let total: f32 = v.iter().map(|x| x.abs()).sum();
        assert!((total - 1.0).abs() < 1e-6);
        // Échanger deux sommets retourne le tétraèdre.
        let signe = v[0].signum();
        t.tetras[0].swap(0, 1);
        assert_eq!(t.volumes_signes()[0].signum(), -signe);
    }

    #[test]
    fn bord_du_cube_entier_douze_triangles_sortants() {
        let t = cube();
        let bord = t.bord(|_| true);
        assert_eq!(bord.maillage.faces.len(), 12, "2 triangles par face du cube");
        assert_eq!(bord.maillage.sommets.len(), 36, "sommets non partagés");
        for &f in &bord.maillage.faces {
            let c = centre(&bord.maillage, f);
            let vers_dehors = difference(c, [0.5; 3]);
            assert!(
                scalaire(normale(&bord.maillage, f), vers_dehors) > 0.0,
                "face {f:?} vers l'intérieur"
            );
        }
        assert_eq!(bord.couleurs(&[[1, 2, 3]; 6]).len(), 36);
    }

    #[test]
    fn coupe_garde_les_tetraedres_derriere_le_plan() {
        let t = cube();
        // Plan x = 0,5, normale +x : on garde les tétraèdres dont le centre a x ≤ 0,5.
        let plan = PlanCoupe::par_point([2.0, 0.0, 0.0], [0.5, 0.5, 0.5]);
        assert!(plan.garde([0.2, 9.0, -3.0]) && !plan.garde([0.8, 0.0, 0.0]));
        let bord = t.coupe(&plan);
        assert!(!bord.maillage.faces.is_empty());
        let mut gardes = bord.tetra.clone();
        gardes.dedup();
        assert_eq!(gardes, [1, 2, 3, 4], "centres en x = 0,75 écartés, x ≤ 0,5 gardés");
        // Bord fermé : chaque arête apparaît dans exactement deux triangles (par positions).
        let cle = |p: [f32; 3]| p.map(|v| (v * 2.0).round() as i32);
        let mut aretes: HashMap<([i32; 3], [i32; 3]), u32> = HashMap::new();
        for &f in &bord.maillage.faces {
            let p = f.map(|i| cle(bord.maillage.sommets[i as usize]));
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                *aretes.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
            }
        }
        assert!(aretes.values().all(|&n| n == 2), "bord non fermé : {aretes:?}");
    }

    #[test]
    fn glyphes_prismes_le_long_de_la_direction() {
        let (m, indice) = glyphes(
            &[[0.0; 3], [5.0, 0.0, 0.0], [9.0; 3]],
            &[[0.0, 0.0, 3.0], [0.0; 3], [1.0, 1.0, 0.0]],
            2.0,
            0.2,
        );
        assert_eq!(m.sommets.len(), 12, "la direction nulle est ignorée");
        assert_eq!(m.faces.len(), 16);
        assert_eq!(indice, [0, 0, 0, 0, 0, 0, 2, 2, 2, 2, 2, 2]);
        // Premier glyphe : de z = −1 à z = +1, à 0,1 de l'axe.
        for p in &m.sommets[..6] {
            assert!((p[2].abs() - 1.0).abs() < 1e-6);
            assert!((norme([p[0], p[1], 0.0]) - 0.1).abs() < 1e-6);
        }
    }

    #[test]
    fn surface_d_une_etiquette_fermee_et_orientee() {
        // Boule de rayon 5 voxels (étiquette 2) dans un volume 16³ de voxels de 0,5 mm.
        let n = 16usize;
        let mut v = vec![0.0f32; n * n * n];
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let d = [i, j, k].map(|x| x as f32 - 7.5);
                    if d.iter().map(|x| x * x).sum::<f32>() < 25.0 {
                        v[i + n * (j + n * k)] = 2.0;
                    }
                }
            }
        }
        let mut a = guioxide_geom::Affine::IDENTITE;
        for c in 0..3 {
            a.0[c][c] = 0.5;
        }
        let vol = guioxide_geom::Volume::new([n; 3], a, v).unwrap();
        let m = surface_etiquette(&vol, 2, 5);
        assert!(surface_etiquette(&vol, 7, 5).faces.is_empty());
        // Fermée : chaque arête dans exactement deux faces, de sens opposés.
        let mut aretes = HashMap::new();
        for f in &m.faces {
            for (x, y) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                *aretes.entry((x, y)).or_insert(0) += 1;
            }
        }
        assert!(
            aretes
                .iter()
                .all(|(&(x, y), &c)| c == 1 && aretes.get(&(y, x)) == Some(&1))
        );
        // Orientée vers l'extérieur : volume signé positif, proche de celui de la boule (r = 2,5 mm).
        let volume: f32 = m
            .faces
            .iter()
            .map(|f| {
                let [p, q, r] = f.map(|i| m.sommets[i as usize]);
                (p[0] * (q[1] * r[2] - q[2] * r[1]) - p[1] * (q[0] * r[2] - q[2] * r[0])
                    + p[2] * (q[0] * r[1] - q[1] * r[0]))
                    / 6.0
            })
            .sum();
        let boule = 4.0 / 3.0 * std::f32::consts::PI * 2.5f32.powi(3);
        assert!((volume / boule - 1.0).abs() < 0.2, "{volume} vs {boule}");
    }
}
