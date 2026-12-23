//! Palettes de couleurs des champs par sommet : séquentielle (épaisseur), divergente (courbure, profondeur), et
//! d'alerte pour les indicateurs de qualité (rouge pour les valeurs basses, les mauvaises).

/// Points d'appui de la palette séquentielle (viridis, 5 couleurs) : du violet foncé au jaune.
const SEQUENTIELLE: [[f32; 3]; 5] = [
    [68.0, 1.0, 84.0],
    [59.0, 82.0, 139.0],
    [33.0, 145.0, 140.0],
    [94.0, 201.0, 98.0],
    [253.0, 231.0, 37.0],
];

/// Palette divergente : bleu, gris clair au centre, rouge.
const DIVERGENTE: [[f32; 3]; 3] = [[49.0, 99.0, 206.0], [220.0, 220.0, 220.0], [206.0, 61.0, 49.0]];

/// Palette d'alerte : rouge (valeurs basses, à vérifier), orangé, jaune pâle, vert (valeurs hautes, saines).
const ALERTE: [[f32; 3]; 4] = [
    [206.0, 61.0, 49.0],
    [232.0, 150.0, 60.0],
    [230.0, 214.0, 120.0],
    [78.0, 196.0, 151.0],
];

/// Une palette de couleurs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Palette {
    Sequentielle,
    /// Symétrique autour du centre (½).
    Divergente,
    /// Indicateurs de qualité : rouge en bas, vert en haut.
    Alerte,
}

impl Palette {
    /// Séquentielle ou divergente.
    pub fn de(divergent: bool) -> Palette {
        if divergent {
            Palette::Divergente
        } else {
            Palette::Sequentielle
        }
    }

    /// `t` ∈ [0, 1] → couleur.
    pub fn couleur(self, t: f32) -> [u8; 3] {
        match self {
            Palette::Sequentielle => sequentielle(t),
            Palette::Divergente => divergente(t),
            Palette::Alerte => interpoler(&ALERTE, t),
        }
    }
}

fn interpoler(points: &[[f32; 3]], t: f32) -> [u8; 3] {
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.5 };
    let x = t * (points.len() - 1) as f32;
    let i = (x.floor() as usize).min(points.len() - 2);
    let f = x - i as f32;
    std::array::from_fn(|c| (points[i][c] * (1.0 - f) + points[i + 1][c] * f).round() as u8)
}

/// `t` ∈ [0, 1] → couleur séquentielle.
pub fn sequentielle(t: f32) -> [u8; 3] {
    interpoler(&SEQUENTIELLE, t)
}

/// `t` ∈ [0, 1] → couleur divergente (½ au centre).
pub fn divergente(t: f32) -> [u8; 3] {
    interpoler(&DIVERGENTE, t)
}

/// Bornes robustes d'un champ : centiles 2 % et 98 % des valeurs finies.
pub fn bornes(valeurs: &[f32]) -> (f32, f32) {
    let mut v: Vec<f32> = valeurs.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return (0.0, 1.0);
    }
    v.sort_by(f32::total_cmp);
    let q = |p: f32| v[((v.len() - 1) as f32 * p).round() as usize];
    let (a, b) = (q(0.02), q(0.98));
    if b > a { (a, b) } else { (a, a + 1.0) }
}

/// Couleurs d'un champ : séquentielle entre `bornes`, ou divergente symétrique autour de 0.
pub fn colorer(valeurs: &[f32], divergent: bool) -> (Vec<[u8; 3]>, (f32, f32)) {
    let (bas, haut) = echelle(bornes(valeurs), divergent);
    (colorer_entre(valeurs, (bas, haut), divergent), (bas, haut))
}

/// Échelle d'affichage à partir de bornes robustes : telles quelles, ou symétriques autour de 0 si divergente.
pub fn echelle((a, b): (f32, f32), divergent: bool) -> (f32, f32) {
    if divergent {
        let m = a.abs().max(b.abs());
        (-m, m)
    } else {
        (a, b)
    }
}

/// Couleurs d'un champ entre des bornes données (échelle commune à plusieurs vues).
pub fn colorer_entre(valeurs: &[f32], bornes: (f32, f32), divergent: bool) -> Vec<[u8; 3]> {
    colorer_palette(valeurs, bornes, Palette::de(divergent))
}

/// Couleurs d'un champ entre des bornes données, dans une palette donnée.
pub fn colorer_palette(valeurs: &[f32], (bas, haut): (f32, f32), palette: Palette) -> Vec<[u8; 3]> {
    let etendue = if haut > bas { haut - bas } else { 1.0 };
    valeurs.iter().map(|&v| palette.couleur((v - bas) / etendue)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extremites_et_milieu() {
        assert_eq!(sequentielle(0.0), [68, 1, 84]);
        assert_eq!(sequentielle(1.0), [253, 231, 37]);
        assert_eq!(divergente(0.5), [220, 220, 220]);
        assert_eq!(sequentielle(-3.0), sequentielle(0.0));
        assert_eq!(divergente(f32::NAN), divergente(0.5));
    }

    #[test]
    fn coloration_divergente_symetrique() {
        let (c, (bas, haut)) = colorer(&[-1.0, 0.0, 2.0], true);
        assert_eq!((bas, haut), (-2.0, 2.0));
        assert_eq!(c[1], divergente(0.5));
    }

    #[test]
    fn echelle_commune_entre_bornes_donnees() {
        // Même valeur, même couleur, quelle que soit l'étendue propre du champ.
        let a = colorer_entre(&[0.0, 1.0], (0.0, 2.0), false);
        let b = colorer_entre(&[1.0, 2.0], (0.0, 2.0), false);
        assert_eq!(a[1], b[0]);
        assert_eq!(b[1], sequentielle(1.0));
        assert_eq!(echelle((-1.0, 3.0), true), (-3.0, 3.0));
        assert_eq!(
            colorer_entre(&[5.0], (1.0, 1.0), true),
            [divergente(1.0)],
            "étendue nulle sans division par 0"
        );
    }
}
