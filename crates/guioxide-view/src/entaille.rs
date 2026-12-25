//! Images du volume sur les trois faces de l'entaille de la vue 3D : le volume est échantillonné dans les trois plans
//! qui passent par le centre de l'entaille, avec la fenêtre de contraste des vues en coupe.

use guioxide_geom::Volume;

use crate::vue3d::{FacesEntaille, ImageFace, axes_de_face};

/// Côté maximal d'une image de face (pixels).
const COTE_MAX: u32 = 384;

/// Les trois images du volume dans les plans de l'entaille centrée en `centre`, sur la boîte `min`–`max` (monde, mm).
/// `fenetre` : (niveau, largeur) ; `None` : la fenêtre automatique du volume. Hors du volume, l'image est noire.
pub fn faces_entaille(
    volume: &Volume,
    fenetre: Option<(f32, f32)>,
    centre: [f32; 3],
    min: [f32; 3],
    max: [f32; 3],
) -> FacesEntaille {
    let (niveau, largeur) = fenetre.unwrap_or_else(|| volume.fenetre_auto());
    let largeur = largeur.max(1e-6);
    let bas = niveau - largeur / 2.0;
    let pas = volume
        .taille_voxel()
        .iter()
        .fold(f64::INFINITY, |a, &b| a.min(b))
        .max(1e-3) as f32;
    let images = std::array::from_fn(|axe| {
        let (u, v) = axes_de_face(axe);
        let cote = |c: usize| (((max[c] - min[c]) / pas).ceil() as u32).clamp(1, COTE_MAX);
        let (w, h) = (cote(u), cote(v));
        let mut rvba = Vec::with_capacity((w * h * 4) as usize);
        let mut p = [0.0f64; 3];
        p[axe] = f64::from(centre[axe]);
        for j in 0..h {
            p[v] = f64::from(min[v] + (j as f32 + 0.5) / h as f32 * (max[v] - min[v]));
            for i in 0..w {
                p[u] = f64::from(min[u] + (i as f32 + 0.5) / w as f32 * (max[u] - min[u]));
                let g = volume
                    .trilineaire(p)
                    .map_or(0, |x| (((x - bas) / largeur).clamp(0.0, 1.0) * 255.0).round() as u8);
                rvba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        ImageFace { taille: [w, h], rvba }
    });
    FacesEntaille { min, max, images }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_dans_les_trois_plans() {
        // Volume 8³ de pas 1 mm dont la valeur est la coordonnée x : rampe sur les faces coronale et axiale, valeur
        // constante sur la face sagittale.
        let n = 8;
        let mut donnees = vec![0.0f32; n * n * n];
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    donnees[i + n * (j + n * k)] = i as f32;
                }
            }
        }
        let volume = Volume::new([n, n, n], guioxide_geom::Affine::IDENTITE, donnees).unwrap();
        let f = faces_entaille(&volume, Some((3.5, 7.0)), [3.0, 3.0, 3.0], [0.0; 3], [7.0; 3]);
        let [sagittale, coronale, axiale] = &f.images;
        assert_eq!(sagittale.taille, [7, 7]);
        // Sagittale en x = 3 : partout 3/7 de l'échelle.
        assert!(sagittale.rvba.chunks(4).all(|p| p[0] == 109 && p[3] == 255));
        // Coronale et axiale : la largeur suit x, donc la rampe monte de gauche à droite.
        for image in [coronale, axiale] {
            let ligne: Vec<u8> = image.rvba.chunks(4).take(7).map(|p| p[0]).collect();
            assert!(ligne.windows(2).all(|w| w[0] < w[1]), "{ligne:?}");
        }
        // Hors du volume : noir.
        let dehors = faces_entaille(&volume, None, [50.0; 3], [40.0; 3], [60.0; 3]);
        assert!(dehors.images[0].rvba.chunks(4).all(|p| p[0] == 0));
    }
}
