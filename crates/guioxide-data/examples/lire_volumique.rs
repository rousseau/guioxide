//! Lit un maillage `.vtu` ou un champ de vecteurs NIfTI comme guioxide (contrat 1.2) et en imprime le résumé : de quoi
//! vérifier côté outil qu'un fichier écrit sera lu.
//!
//! ```text
//! cargo run --release -p guioxide-data --example lire_volumique -- <fichier.vtu | champ.nii.gz>…
//! ```

use std::path::Path;

use guioxide_data::{lire_champ_vectoriel, lire_vtu};

fn moyenne(x: &[f32]) -> f64 {
    x.iter().map(|&v| v as f64).sum::<f64>() / x.len().max(1) as f64
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for chemin in std::env::args().skip(1) {
        let chemin = Path::new(&chemin);
        if chemin.extension().is_some_and(|e| e == "vtu") {
            let m = lire_vtu(chemin)?;
            println!(
                "{} : {} nœuds, {} tétraèdres",
                chemin.display(),
                m.sommets.len(),
                m.tetras.len()
            );
            for (ou, champs) in [("nœud", &m.champs_noeuds), ("tétraèdre", &m.champs_tetras)] {
                for c in champs {
                    let x = c.scalaire();
                    println!(
                        "  par {ou} : {} ({} composante(s)), moyenne {:.6}",
                        c.nom,
                        c.composantes,
                        moyenne(&x)
                    );
                }
            }
        } else {
            let c = lire_champ_vectoriel(chemin)?;
            let n = c.normes();
            println!(
                "{} : grille {:?}, {} composantes, norme moyenne {:.6}, max {:.6}",
                chemin.display(),
                c.dims,
                c.composantes,
                moyenne(&n),
                n.iter().copied().fold(0.0f32, f32::max)
            );
        }
    }
    Ok(())
}
