//! Indicateurs de contrôle qualité d'une surface (et de sa voisine) ou d'un maillage tétraédrique, en texte :
//!
//!     cargo run --release -p guioxide-data --example controle_qualite -- <piale.surf.gii> [blanche.surf.gii]
//!     cargo run --release -p guioxide-data --example controle_qualite -- <maillage.vtu>
//!
//! Les mêmes calculs que le tableau de contrôle qualité de guioxide, pour comparer à une référence (pyvista, VTK).

use guioxide_data::qualite::{
    angles_minimaux, caracteristique_euler, distances_plus_proches, jacobiens_normalises, orientation_majoritaire,
};
use guioxide_data::{lire_surface, lire_vtu};

fn centile(v: &mut [f32], p: f64) -> f32 {
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(premier) = args.first() else {
        return Err("usage : controle_qualite <surface.surf.gii> [autre.surf.gii] | <maillage.vtu>".into());
    };
    if premier.ends_with(".vtu") {
        let m = lire_vtu(premier.as_ref())?;
        let j = jacobiens_normalises(&m.sommets, &m.tetras);
        let retournes: Vec<usize> = (0..j.len()).filter(|&k| j[k] <= 0.0).collect();
        let faibles = j.iter().filter(|&&x| x < 0.2).count();
        let mut tri = j.clone();
        println!(
            "{} tétraèdres, orientation majoritaire {:+}, retournés {} {:?}, jacobien normalisé p1 {:.4} médiane {:.4} min {:.4}, < 0,2 : {} ({:.2} %)",
            j.len(),
            orientation_majoritaire(&m.sommets, &m.tetras),
            retournes.len(),
            &retournes[..retournes.len().min(10)],
            centile(&mut tri, 0.01),
            centile(&mut tri, 0.5),
            tri[0],
            faibles,
            100.0 * faibles as f64 / j.len() as f64
        );
        return Ok(());
    }
    let m = lire_surface(premier.as_ref())?;
    let a = angles_minimaux(&m);
    let faibles = a.iter().filter(|&&x| x < 15.0).count();
    println!(
        "{} sommets, {} triangles, χ = {}, angles < 15° : {} ({:.2} %), angle minimal {:.3}°",
        m.sommets.len(),
        m.faces.len(),
        caracteristique_euler(&m),
        faibles,
        100.0 * faibles as f64 / a.len() as f64,
        a.iter().copied().fold(f32::INFINITY, f32::min)
    );
    if let Some(autre) = args.get(1) {
        let b = lire_surface(autre.as_ref())?;
        let t = std::time::Instant::now();
        let mut d = distances_plus_proches(&m.sommets, &b.sommets);
        let duree = t.elapsed();
        let contacts = d.iter().filter(|&&x| x < 0.2).count();
        println!(
            "distance au plus proche sommet de l'autre surface : p1 {:.3} médiane {:.3} p99 {:.3} max {:.3} mm, < 0,2 mm : {} ({:.2} %) [{:.0} ms]",
            centile(&mut d, 0.01),
            centile(&mut d, 0.5),
            centile(&mut d, 0.99),
            d[d.len() - 1],
            contacts,
            100.0 * contacts as f64 / d.len() as f64,
            duree.as_secs_f64() * 1000.0
        );
    }
    Ok(())
}
