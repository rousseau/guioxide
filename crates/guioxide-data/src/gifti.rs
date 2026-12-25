//! Surfaces et champs par sommet, lus par `surfoxide-io` et mesurés par `surfoxide-core` ; guioxide n'en garde
//! qu'une forme d'affichage (sommets en `f32`).

use std::path::Path;

use surfoxide_core::{TopologyReport, topology_report};
pub use surfoxide_io::surfqc::SurfQc;

use crate::ErreurDonnees;

/// Un maillage triangulaire de surface, prêt à afficher.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maillage {
    pub sommets: Vec<[f32; 3]>,
    pub faces: Vec<[u32; 3]>,
    /// `AnatomicalStructurePrimary` (`CortexLeft`, `CortexRight`…).
    pub structure: Option<String>,
    /// Topologie (sommets, arêtes, faces, caractéristique d'Euler, défauts), calculée par surfoxide.
    pub topologie: Option<TopologyReport>,
    /// Aire (mm²), calculée par surfoxide.
    pub aire_mm2: Option<f64>,
}

impl Maillage {
    /// Boîte englobante (min, max).
    pub fn boite(&self) -> ([f32; 3], [f32; 3]) {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for s in &self.sommets {
            for c in 0..3 {
                min[c] = min[c].min(s[c]);
                max[c] = max[c].max(s[c]);
            }
        }
        (min, max)
    }
}

/// Lit une surface GIfTI (`surfoxide_io::gifti::read_surface`) avec sa topologie et son aire.
pub fn lire_surface(chemin: &Path) -> Result<Maillage, ErreurDonnees> {
    let (maillage, meta) = surfoxide_io::gifti::read_surface(chemin).map_err(|e| ErreurDonnees::format(chemin, e))?;
    Ok(Maillage {
        sommets: maillage.vertices().iter().map(|v| v.map(|c| c as f32)).collect(),
        faces: maillage.faces().to_vec(),
        structure: meta.primary,
        topologie: Some(topology_report(&maillage)),
        aire_mm2: Some(maillage.area()),
    })
}

/// Contrôle des maillages d'une session (`*_desc-surfqc.tsv`), lu par `surfoxide_io::surfqc::read_surfqc`.
pub fn lire_controle_surfaces(chemin: &Path) -> Result<Vec<SurfQc>, ErreurDonnees> {
    surfoxide_io::surfqc::read_surfqc(chemin).map_err(|e| ErreurDonnees::format(chemin, e))
}

/// Lit le premier champ par sommet d'un fichier `.shape.gii` (`surfoxide_io::gifti::read_fields`).
pub fn lire_champ(chemin: &Path) -> Result<Vec<f32>, ErreurDonnees> {
    let champs = surfoxide_io::gifti::read_fields(chemin).map_err(|e| ErreurDonnees::format(chemin, e))?;
    let champ = champs
        .into_iter()
        .next()
        .ok_or_else(|| ErreurDonnees::format(chemin, "aucun champ"))?;
    Ok(champ.values.into_iter().map(|v| v as f32).collect())
}

/// Puits sulcaux d'une surface (`surfx pits`, `_pits.shape.gii`) : sommets des puits et bassin de chaque sommet
/// (`-1` : sommet exclu, paroi médiale).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Puits {
    pub sommets: Vec<u32>,
    pub bassins: Vec<i32>,
}

/// Lit les champs `pits` (1 au puits) et `basins` (numéro du bassin, `-1` hors du cortex) de `surfx pits`.
pub fn lire_puits(chemin: &Path) -> Result<Puits, ErreurDonnees> {
    let champs = surfoxide_io::gifti::read_fields(chemin).map_err(|e| ErreurDonnees::format(chemin, e))?;
    let trouver = |nom: &str| {
        champs
            .iter()
            .find(|c| c.name == nom)
            .map(|c| &c.values)
            .ok_or_else(|| ErreurDonnees::format(chemin, format!("champ « {nom} » absent")))
    };
    let (marques, bassins) = (trouver("pits")?, trouver("basins")?);
    if marques.len() != bassins.len() {
        return Err(ErreurDonnees::format(
            chemin,
            "champs pits et basins de longueurs différentes",
        ));
    }
    Ok(Puits {
        sommets: (0..marques.len())
            .filter(|&i| marques[i] > 0.5)
            .map(|i| i as u32)
            .collect(),
        bassins: bassins.iter().map(|&b| b.round() as i32).collect(),
    })
}

/// Lit un champ de vecteurs par sommet GIfTI (`N × 3`, intent `NIFTI_INTENT_VECTOR` : directions principales de
/// courbure, contrat 1.2) : premier tableau à deux dimensions de 3 colonnes ; flottants 32 bits, encodage ASCII, base64
/// ou base64 compressé (gzip/zlib), ordre des lignes ou des colonnes.
pub fn lire_vecteurs(chemin: &Path) -> Result<Vec<[f32; 3]>, ErreurDonnees> {
    let texte = std::fs::read_to_string(chemin).map_err(|e| ErreurDonnees::format(chemin, e))?;
    analyser_vecteurs(&texte).map_err(|e| ErreurDonnees::format(chemin, e))
}

fn attribut<'a>(balise: &'a str, nom: &str) -> Option<&'a str> {
    let motif = format!("{nom}=\"");
    let debut = balise.find(&motif)? + motif.len();
    Some(&balise[debut..debut + balise[debut..].find('"')?])
}

fn analyser_vecteurs(texte: &str) -> Result<Vec<[f32; 3]>, String> {
    use std::io::Read;
    let mut reste = texte;
    while let Some(i) = reste.find("<DataArray") {
        let apres = &reste[i..];
        let fin_balise = apres.find('>').ok_or("balise DataArray non fermée")?;
        let balise = &apres[..fin_balise];
        let fin = apres.find("</DataArray>").ok_or("DataArray non fermé")?;
        let corps = &apres[fin_balise + 1..fin];
        reste = &apres[fin..];
        if attribut(balise, "Dimensionality") != Some("2") || attribut(balise, "Dim1") != Some("3") {
            continue;
        }
        let n: usize = attribut(balise, "Dim0")
            .and_then(|d| d.parse().ok())
            .ok_or("Dim0 illisible")?;
        if attribut(balise, "DataType") != Some("NIFTI_TYPE_FLOAT32") {
            return Err(format!(
                "vecteurs en flottants 32 bits attendus, {:?}",
                attribut(balise, "DataType")
            ));
        }
        let donnees = match (corps.find("<Data>"), corps.find("</Data>")) {
            (Some(a), Some(b)) => &corps[a + 6..b],
            _ => return Err("élément Data absent".into()),
        };
        let valeurs: Vec<f32> = match attribut(balise, "Encoding").unwrap_or("ASCII") {
            "ASCII" => donnees
                .split_ascii_whitespace()
                .map(|x| x.parse::<f32>().map_err(|e| format!("nombre illisible : {e}")))
                .collect::<Result<_, _>>()?,
            encodage @ ("Base64Binary" | "GZipBase64Binary") => {
                let mut octets = crate::volumique::decoder_base64(donnees)?;
                if encodage == "GZipBase64Binary" {
                    let mut brut = Vec::with_capacity(n * 12);
                    // nibabel écrit du zlib ; d'autres outils du gzip : on essaie l'un puis l'autre.
                    if flate2::read::ZlibDecoder::new(&octets[..])
                        .read_to_end(&mut brut)
                        .is_err()
                    {
                        brut.clear();
                        flate2::read::GzDecoder::new(&octets[..])
                            .read_to_end(&mut brut)
                            .map_err(|e| format!("décompression : {e}"))?;
                    }
                    octets = brut;
                }
                let grand_boutiste = attribut(balise, "Endian") == Some("BigEndian");
                octets
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&o| {
                        if grand_boutiste {
                            f32::from_be_bytes(o)
                        } else {
                            f32::from_le_bytes(o)
                        }
                    })
                    .collect()
            }
            autre => return Err(format!("encodage GIfTI non pris en charge : {autre}")),
        };
        if valeurs.len() != 3 * n {
            return Err(format!("{} valeurs pour {n} × 3", valeurs.len()));
        }
        let colonnes = attribut(balise, "ArrayIndexingOrder") == Some("ColumnMajorOrder");
        return Ok((0..n)
            .map(|i| {
                if colonnes {
                    [valeurs[i], valeurs[n + i], valeurs[2 * n + i]]
                } else {
                    [valeurs[3 * i], valeurs[3 * i + 1], valeurs[3 * i + 2]]
                }
            })
            .collect());
    }
    Err("aucun tableau N × 3".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puits_et_bassins_de_surfx() {
        use surfoxide_core::VertexField;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x_hemi-L_pits.shape.gii");
        surfoxide_io::gifti::write_fields(
            &p,
            &[
                VertexField::new("pits", vec![0.0, 1.0, 0.0, 0.0, 1.0]),
                VertexField::new("basins", vec![0.0, 0.0, -1.0, 1.0, 1.0]),
            ],
            &Default::default(),
        )
        .unwrap();
        let r = lire_puits(&p).unwrap();
        assert_eq!(r.sommets, vec![1, 4]);
        assert_eq!(r.bassins, vec![0, 0, -1, 1, 1]);
        let seul = dir.path().join("x_hemi-L_sulc.shape.gii");
        surfoxide_io::gifti::write_fields(&seul, &[VertexField::new("sulc", vec![0.0; 5])], &Default::default())
            .unwrap();
        assert!(lire_puits(&seul).is_err());
    }

    #[test]
    fn vecteurs_par_sommet() {
        use base64::Engine;
        use std::io::Write;
        let valeurs: [f32; 6] = [1.0, 0.0, 0.0, 0.0, 0.5, -0.5];
        let octets: Vec<u8> = valeurs.iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&octets).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(z.finish().unwrap());
        let gifti = |encodage: &str, ordre: &str, donnees: &str| {
            format!(
                "<GIFTI><DataArray Intent=\"NIFTI_INTENT_VECTOR\" DataType=\"NIFTI_TYPE_FLOAT32\" \
                 ArrayIndexingOrder=\"{ordre}\" Dimensionality=\"2\" Encoding=\"{encodage}\" Endian=\"LittleEndian\" \
                 Dim0=\"2\" Dim1=\"3\"><MetaData /><Data>{donnees}</Data></DataArray></GIFTI>"
            )
        };
        let attendu = vec![[1.0, 0.0, 0.0], [0.0, 0.5, -0.5]];
        assert_eq!(
            analyser_vecteurs(&gifti("GZipBase64Binary", "RowMajorOrder", &b64)).unwrap(),
            attendu
        );
        assert_eq!(
            analyser_vecteurs(&gifti("ASCII", "RowMajorOrder", "1 0 0\n0 0.5 -0.5")).unwrap(),
            attendu
        );
        assert_eq!(
            analyser_vecteurs(&gifti("ASCII", "ColumnMajorOrder", "1 0 0 0.5 0 -0.5")).unwrap(),
            attendu
        );
        assert!(analyser_vecteurs("<GIFTI></GIFTI>").unwrap_err().contains("N × 3"));
    }
    use surfoxide_core::{TriMesh, VertexField};
    use surfoxide_io::gifti::{SurfaceMeta, write_fields, write_surface};

    /// Aller-retour par surfoxide-io : la conversion d'affichage garde sommets, faces, structure, et ajoute les mesures.
    #[test]
    fn surface_et_champ_lus_par_surfoxide() {
        let dir = tempfile::tempdir().unwrap();
        let sommets = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let faces = vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let tetra = TriMesh::new(sommets, faces.clone()).unwrap();
        let meta = SurfaceMeta::hemisphere(true, "Pial");
        let s = dir.path().join("t.surf.gii");
        write_surface(&s, &tetra, &meta).unwrap();
        let m = lire_surface(&s).unwrap();
        assert_eq!(m.sommets[1], [1.0, 0.0, 0.0]);
        assert_eq!(m.faces, faces);
        assert_eq!(m.structure.as_deref(), Some("CortexLeft"));
        assert_eq!(m.topologie.as_ref().map(|t| t.euler_characteristic), Some(2));
        assert!((m.aire_mm2.unwrap() - (1.5 + 3f64.sqrt() / 2.0)).abs() < 1e-9);

        let c = dir.path().join("t.shape.gii");
        write_fields(&c, &[VertexField::new("thickness", vec![1.0, 2.0, 3.5, 4.0])], &meta).unwrap();
        assert_eq!(lire_champ(&c).unwrap(), [1.0, 2.0, 3.5, 4.0]);
        assert!(
            lire_surface(&dir.path().join("absent.surf.gii"))
                .unwrap_err()
                .to_string()
                .contains("absent.surf.gii")
        );
    }
}
