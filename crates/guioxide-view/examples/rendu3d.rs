//! Rendu 3D hors écran de surfaces GIfTI, par le même code que la vue 3D (GPU, sans fenêtre) : contrôle visuel.
//!
//! ```text
//! cargo run --release -p guioxide-view --example rendu3d -- <sortie.ppm> <surface.surf.gii>
//!     [--champ <champ.shape.gii>] [--divergent] [--vue laterale|mediale|dorsale] [--droite]
//!     [--verre <contexte.surf.gii>] [--opacite 0.25] [--coupe nx,ny,nz] [--glyphes <pas>]
//!     [--tets <maillage.mesh|maillage.vtu>] [--champ-tets <nom>]
//! ```
//!
//! Le champ, s'il est donné, colore la surface (palette séquentielle, ou divergente avec `--divergent`).
//! `--verre` ajoute une surface de contexte en verre, hors coupe ; `--coupe` coupe les autres objets par le plan de
//! normale donnée passant par le centre de la boîte ; `--glyphes` dessine les normales d'un sommet sur `pas`.
//! `--tets` remplace la surface (donner `-`) par le bord d'un maillage tétraédrique au format texte de gyroxide
//! (nombre de nœuds, nœuds, nombre de tétraèdres, « drapeau a b c d » indicés à partir de 1), coloré par le volume de
//! chaque tétraèdre rapporté à la médiane (rouge : retourné par rapport à l'orientation majoritaire). Un `.vtu` est lu
//! par `guioxide_data::lire_vtu` ; `--champ-tets` colore alors par un de ses champs (par tétraèdre, ou moyenne des
//! nœuds ; plusieurs composantes : norme, ou von Mises pour un tenseur).

use std::sync::Arc;

use egui_wgpu::wgpu;
use guioxide_data::{Maillage, lire_champ, lire_surface, lire_vtu};
use guioxide_view::geometrie3d::{PlanCoupe, Tetraedres, glyphes};
use guioxide_view::palettes::{colorer, sequentielle};
use guioxide_view::vue3d::{Objet3d, Rendu3d, VuePredefinie, normales};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let option = |nom: &str| {
        args.iter()
            .position(|a| a == nom)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let (Some(sortie), Some(surface)) = (args.first(), args.get(1)) else {
        return Err("usage : rendu3d <sortie.ppm> <surface.surf.gii> [options]".into());
    };
    let mut champ_tets: Option<Vec<f32>> = None;
    let tets = match option("--tets") {
        Some(f) if f.ends_with(".vtu") => {
            let debut = std::time::Instant::now();
            let v = lire_vtu(f.as_ref())?;
            eprintln!(
                "{f} : {} nœuds, {} tétraèdres, champs par nœud {:?}, par tétraèdre {:?}, lu en {:.1?}",
                v.sommets.len(),
                v.tetras.len(),
                v.champs_noeuds
                    .iter()
                    .map(|c| (&c.nom, c.composantes))
                    .collect::<Vec<_>>(),
                v.champs_tetras
                    .iter()
                    .map(|c| (&c.nom, c.composantes))
                    .collect::<Vec<_>>(),
                debut.elapsed()
            );
            for c in v.champs_noeuds.iter().chain(&v.champs_tetras) {
                let x = c.scalaire();
                eprintln!(
                    "  {} : moyenne (norme ou von Mises) {:.6}",
                    c.nom,
                    x.iter().map(|&v| v as f64).sum::<f64>() / x.len() as f64
                );
            }
            if let Some(nom) = option("--champ-tets") {
                champ_tets = Some(match (v.champ_tetras(&nom), v.champ_noeuds(&nom)) {
                    (Some(c), _) => c.scalaire(),
                    (None, Some(c)) => {
                        let x = c.scalaire();
                        v.tetras
                            .iter()
                            .map(|t| t.iter().map(|&i| x[i as usize]).sum::<f32>() / 4.0)
                            .collect()
                    }
                    _ => return Err(format!("champ {nom} absent du .vtu").into()),
                });
            }
            Some(Tetraedres {
                sommets: v.sommets,
                tetras: v.tetras,
            })
        }
        Some(f) => Some(lire_tets(&f)?),
        None => None,
    };
    let boite_de = |m: &Maillage| m.boite();
    let mut objets = Vec::new();
    let mut boite = None;
    if surface != "-" {
        let maillage = Arc::new(lire_surface(surface.as_ref())?);
        let couleurs = match option("--champ") {
            Some(c) => {
                let champ = lire_champ(c.as_ref())?;
                let (couleurs, (bas, haut)) = colorer(&champ, args.iter().any(|a| a == "--divergent"));
                eprintln!("champ entre {bas:.3} et {haut:.3}");
                couleurs
            }
            None => vec![[0xC8, 0xC2, 0xB8]],
        };
        if let Some(pas) = option("--glyphes") {
            let pas: usize = pas.parse()?;
            let n = normales(&maillage);
            let origines: Vec<[f32; 3]> = maillage.sommets.iter().step_by(pas).copied().collect();
            let directions: Vec<[f32; 3]> = n.iter().step_by(pas).copied().collect();
            let (g, _) = glyphes(&origines, &directions, 3.0, 0.25);
            objets.push(Objet3d::new(Arc::new(g), Arc::new(vec![[0xE8, 0x6A, 0x50]])));
        }
        boite = Some(boite_de(&maillage));
        objets.push(Objet3d::new(maillage, Arc::new(couleurs)));
    }
    if let Some(f) = option("--verre") {
        let m = Arc::new(lire_surface(f.as_ref())?);
        let opacite = option("--opacite").map_or(Ok(0.25), |o| o.parse())?;
        boite = boite.or(Some(boite_de(&m)));
        objets.push(Objet3d::new(m, Arc::new(vec![[0x9F, 0xB8, 0xD8]])).en_verre(opacite));
    }
    let plan = |boite: ([f32; 3], [f32; 3])| -> Result<Option<PlanCoupe>, Box<dyn std::error::Error>> {
        let Some(n) = option("--coupe") else { return Ok(None) };
        let n: Vec<f32> = n.split(',').map(str::parse).collect::<Result<_, _>>()?;
        let n: [f32; 3] = n.try_into().map_err(|_| "--coupe attend nx,ny,nz")?;
        let centre = std::array::from_fn(|c| (boite.0[c] + boite.1[c]) / 2.0);
        Ok(Some(PlanCoupe::par_point(n, centre)))
    };
    let mut coupe = None;
    if let Some(t) = &tets {
        let m = Maillage {
            sommets: t.sommets.clone(),
            ..Default::default()
        };
        let p = plan(m.boite())?;
        // Convention d'orientation du fichier : celle de la majorité des tétraèdres (gyroxide les oriente à l'envers).
        let mut volumes = t.volumes_signes();
        if volumes.iter().filter(|&&v| v < 0.0).count() * 2 > volumes.len() {
            volumes.iter_mut().for_each(|v| *v = -*v);
        }
        let mut tries: Vec<f32> = volumes.iter().map(|v| v.abs()).collect();
        tries.sort_by(f32::total_cmp);
        let mediane = tries[tries.len() / 2];
        let couleurs: Vec<[u8; 3]> = match &champ_tets {
            Some(c) => colorer(c, false).0,
            None => volumes
                .iter()
                .map(|&v| {
                    if v <= 0.0 {
                        [0xFF, 0x30, 0x30]
                    } else {
                        sequentielle((v / mediane).ln() / 4.0 + 0.5)
                    }
                })
                .collect(),
        };
        eprintln!(
            "{} tétraèdres, {} retournés",
            volumes.len(),
            volumes.iter().filter(|&&v| v <= 0.0).count()
        );
        let bord = match &p {
            Some(p) => t.coupe(p),
            None => t.bord(|_| true),
        };
        let c = bord.couleurs(&couleurs);
        objets.push(Objet3d {
            coupe: false,
            ..Objet3d::new(Arc::new(bord.maillage), Arc::new(c))
        });
    } else if let Some(b) = boite {
        coupe = plan(b)?;
    }
    let vue = match option("--vue").as_deref() {
        None | Some("laterale") => VuePredefinie::Laterale,
        Some("mediale") => VuePredefinie::Mediale,
        Some("dorsale") => VuePredefinie::Dorsale,
        Some(v) => return Err(format!("vue inconnue : {v}").into()),
    };
    let taille = [900u32, 700];
    let mut camera = Rendu3d::cadrer(&objets, taille[0] as f32 / taille[1] as f32);
    camera.regarder(vue, !args.iter().any(|a| a == "--droite"));

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adaptateur = pollster::block_on(instance.request_adapter(&Default::default()))?;
    let (device, queue) = pollster::block_on(adaptateur.request_device(&Default::default()))?;
    eprintln!(
        "GPU : {} ({:?})",
        adaptateur.get_info().name,
        adaptateur.get_info().backend
    );

    let debut = std::time::Instant::now();
    let mut rendu = Rendu3d::new(&device);
    rendu.plan = coupe;
    let texture = rendu.rendre(&device, &queue, taille, &camera, &objets);

    // Copie de la texture dans un tampon lisible (lignes alignées sur 256 octets).
    let ligne = (taille[0] * 4).div_ceil(256) * 256;
    let tampon = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (ligne * taille[1]) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encodeur = device.create_command_encoder(&Default::default());
    encodeur.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &tampon,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ligne),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    queue.submit([encodeur.finish()]);
    tampon.map_async(wgpu::MapMode::Read, .., |r| r.expect("lecture du tampon"));
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let octets = tampon.get_mapped_range(..)?;
    eprintln!("rendu et relecture en {:.1?}", debut.elapsed());

    let mut ppm = format!("P6\n{} {}\n255\n", taille[0], taille[1]).into_bytes();
    for y in 0..taille[1] as usize {
        for x in 0..taille[0] as usize {
            let i = y * ligne as usize + 4 * x;
            ppm.extend_from_slice(&octets[i..i + 3]);
        }
    }
    std::fs::write(sortie, ppm)?;
    Ok(())
}

/// Maillage tétraédrique au format texte de gyroxide (voir l'en-tête).
fn lire_tets(chemin: &str) -> Result<Tetraedres, Box<dyn std::error::Error>> {
    let texte = std::fs::read_to_string(chemin)?;
    let mut mots = texte.split_ascii_whitespace();
    let mut suivant = || mots.next().ok_or("fichier tronqué");
    let n: usize = suivant()?.parse()?;
    let mut sommets = Vec::with_capacity(n);
    for _ in 0..n {
        sommets.push([suivant()?.parse()?, suivant()?.parse()?, suivant()?.parse()?]);
    }
    let m: usize = suivant()?.parse()?;
    let mut tetras = Vec::with_capacity(m);
    for _ in 0..m {
        let _drapeau = suivant()?;
        let t: [u32; 4] = [
            suivant()?.parse()?,
            suivant()?.parse()?,
            suivant()?.parse()?,
            suivant()?.parse()?,
        ];
        tetras.push(t.map(|i| i - 1));
    }
    Ok(Tetraedres { sommets, tetras })
}
