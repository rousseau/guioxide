//! Maillages volumiques (VTK `.vtu`) et champs de vecteurs NIfTI (déplacements), pour les tableaux de contrôle qualité
//! et de neurosciences (contrat 1.2).
//!
//! `.vtu` : VTK XML `UnstructuredGrid` de tétraèdres linéaires (`VTK_TETRA` = 10), une `Piece`. Les `DataArray` sont lus
//! en `format="ascii"` (ce qu'écrit `gyroxide mesh`) ou `format="binary"` (base64, en-tête `UInt32` ou `UInt64`,
//! compressé ou non par `vtkZLibDataCompressor` : ce qu'écrivent VTK, ParaView et meshio). Le format `appended` n'est
//! pas lu. Champs par nœud (`PointData`) et par tétraèdre (`CellData`), de 1 à 9 composantes.
//!
//! Champ de vecteurs NIfTI : dimensions `[x, y, z, 1, c]` (convention ITK / NIfTI `NIFTI_INTENT_VECTOR`) ou
//! `[x, y, z, c]`, affine de l'en-tête par la même règle que les volumes.

use std::io::Read;
use std::path::Path;

use base64::Engine;
use guioxide_geom::Affine;

use crate::ErreurDonnees;

/// Type de cellule VTK d'un tétraèdre linéaire.
pub const VTK_TETRA: u8 = 10;

/// Un champ d'un `.vtu` : nom, nombre de composantes, valeurs à la suite (composantes d'un même élément contiguës).
#[derive(Clone, Debug, PartialEq)]
pub struct ChampVtu {
    pub nom: String,
    pub composantes: usize,
    pub valeurs: Vec<f32>,
}

impl ChampVtu {
    /// Valeurs de l'élément `i`.
    pub fn element(&self, i: usize) -> &[f32] {
        &self.valeurs[i * self.composantes..(i + 1) * self.composantes]
    }

    /// Une valeur par élément : la composante seule, ou la norme euclidienne des composantes (déplacement, vitesse),
    /// ou, pour 9 composantes (tenseur 3 × 3, contrainte de Cauchy), la contrainte équivalente de von Mises.
    pub fn scalaire(&self) -> Vec<f32> {
        let n = self.valeurs.len() / self.composantes.max(1);
        (0..n)
            .map(|i| {
                let v = self.element(i);
                match v.len() {
                    1 => v[0],
                    9 => von_mises(v),
                    _ => v.iter().map(|x| x * x).sum::<f32>().sqrt(),
                }
            })
            .collect()
    }
}

/// Contrainte équivalente de von Mises d'un tenseur 3 × 3 rangé par lignes (partie symétrique).
pub fn von_mises(s: &[f32]) -> f32 {
    let (xx, yy, zz) = (s[0], s[4], s[8]);
    let xy = (s[1] + s[3]) / 2.0;
    let yz = (s[5] + s[7]) / 2.0;
    let zx = (s[2] + s[6]) / 2.0;
    (0.5 * ((xx - yy).powi(2) + (yy - zz).powi(2) + (zz - xx).powi(2)) + 3.0 * (xy * xy + yz * yz + zx * zx)).sqrt()
}

/// Maillage tétraédrique lu dans un `.vtu`.
#[derive(Clone, Debug, Default)]
pub struct MaillageVolumique {
    pub sommets: Vec<[f32; 3]>,
    /// Indices des sommets, à partir de 0.
    pub tetras: Vec<[u32; 4]>,
    pub champs_noeuds: Vec<ChampVtu>,
    pub champs_tetras: Vec<ChampVtu>,
}

impl MaillageVolumique {
    pub fn champ_noeuds(&self, nom: &str) -> Option<&ChampVtu> {
        self.champs_noeuds.iter().find(|c| c.nom == nom)
    }

    pub fn champ_tetras(&self, nom: &str) -> Option<&ChampVtu> {
        self.champs_tetras.iter().find(|c| c.nom == nom)
    }
}

/// Un `<DataArray …>` : ses attributs, son texte et la section qui l'englobe.
struct Tableau<'a> {
    balise: &'a str,
    texte: &'a str,
    section: &'a str,
}

fn attribut<'a>(balise: &'a str, nom: &str) -> Option<&'a str> {
    // Espace avant le nom : `Name` ne doit pas trouver `NumberOfComponents`… ni l'inverse.
    let cle = format!(" {nom}=\"");
    let i = balise.find(&cle)? + cle.len();
    Some(&balise[i..i + balise[i..].find('"')?])
}

fn tableaux(texte: &str) -> Result<Vec<Tableau<'_>>, String> {
    let mut sortie = Vec::new();
    let mut debut = 0;
    while let Some(i) = texte[debut..].find("<DataArray") {
        let ouverture = debut + i;
        let fin_balise = texte[ouverture..].find('>').ok_or("DataArray non terminé")? + ouverture;
        let balise = &texte[ouverture..=fin_balise];
        let corps = fin_balise + 1;
        let (contenu, suite) = if balise.ends_with("/>") {
            ("", corps)
        } else {
            let fin = texte[corps..].find("</DataArray>").ok_or("DataArray sans fin")? + corps;
            (&texte[corps..fin], fin + "</DataArray>".len())
        };
        let avant = &texte[..ouverture];
        let section = ["PointData", "Points", "Cells", "CellData"]
            .into_iter()
            .filter_map(|s| {
                let o = avant
                    .rfind(&format!("<{s}>"))
                    .or_else(|| avant.rfind(&format!("<{s} ")))?;
                // Section refermée avant ce tableau : ce n'est pas elle.
                let fermee = avant.rfind(&format!("</{s}>")).is_some_and(|f| f > o);
                (!fermee).then_some((o, s))
            })
            .max()
            .map_or("", |(_, s)| s);
        sortie.push(Tableau {
            balise,
            texte: contenu,
            section,
        });
        debut = suite;
    }
    Ok(sortie)
}

/// Taille en octets d'un type VTK.
fn taille_type(t: &str) -> Result<usize, String> {
    Ok(match t {
        "Int8" | "UInt8" => 1,
        "Int16" | "UInt16" => 2,
        "Int32" | "UInt32" | "Float32" => 4,
        "Int64" | "UInt64" | "Float64" => 8,
        _ => return Err(format!("type de DataArray non pris en charge : {t}")),
    })
}

fn convertir(t: &str, o: &[u8]) -> f64 {
    match t {
        "Int8" => o[0] as i8 as f64,
        "UInt8" => o[0] as f64,
        "Int16" => i16::from_le_bytes([o[0], o[1]]) as f64,
        "UInt16" => u16::from_le_bytes([o[0], o[1]]) as f64,
        "Int32" => i32::from_le_bytes(o[..4].try_into().unwrap()) as f64,
        "UInt32" => u32::from_le_bytes(o[..4].try_into().unwrap()) as f64,
        "Float32" => f32::from_le_bytes(o[..4].try_into().unwrap()) as f64,
        "Int64" => i64::from_le_bytes(o[..8].try_into().unwrap()) as f64,
        "UInt64" => u64::from_le_bytes(o[..8].try_into().unwrap()) as f64,
        _ => f64::from_le_bytes(o[..8].try_into().unwrap()),
    }
}

/// Réglages du fichier qui s'appliquent à tous les tableaux binaires.
struct Fichier {
    entete_64: bool,
    zlib: bool,
}

/// Décode du base64 fait de plusieurs morceaux mis bout à bout, chacun avec son remplissage `=` : VTK encode l'en-tête à
/// part, et chaque bloc compressé à part.
pub(crate) fn decoder_base64(texte: &str) -> Result<Vec<u8>, String> {
    let propre: Vec<u8> = texte.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut sortie = Vec::with_capacity(propre.len() / 4 * 3);
    let mut debut = 0;
    while debut < propre.len() {
        // Fin du morceau : après le premier remplissage (et les `=` qui le suivent), sinon fin du texte.
        let fin = match propre[debut..].iter().position(|&c| c == b'=') {
            Some(i) => {
                let mut f = debut + i;
                while f < propre.len() && propre[f] == b'=' {
                    f += 1;
                }
                f
            }
            None => propre.len(),
        };
        base64::engine::general_purpose::STANDARD
            .decode_vec(&propre[debut..fin], &mut sortie)
            .map_err(|e| format!("base64 illisible : {e}"))?;
        debut = fin;
    }
    Ok(sortie)
}

/// Octets bruts d'un tableau binaire. En-tête : la taille des données (non compressé), ou le nombre de blocs, la
/// taille d'un bloc, celle du dernier et la taille compressée de chacun (zlib).
fn octets_binaires(texte: &str, f: &Fichier) -> Result<Vec<u8>, String> {
    let mot = if f.entete_64 { 8 } else { 4 };
    let tout = decoder_base64(texte)?;
    let lire_mot = |i: usize| -> Result<usize, String> {
        let o = tout
            .get(i * mot..(i + 1) * mot)
            .ok_or("en-tête de tableau binaire tronqué")?;
        Ok(if f.entete_64 {
            u64::from_le_bytes(o.try_into().unwrap()) as usize
        } else {
            u32::from_le_bytes(o.try_into().unwrap()) as usize
        })
    };
    if !f.zlib {
        let n = lire_mot(0)?;
        return tout
            .get(mot..mot + n)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "tableau binaire tronqué".to_owned());
    }
    let nb_blocs = lire_mot(0)?;
    let mut position = (3 + nb_blocs) * mot;
    let mut sortie = Vec::with_capacity(nb_blocs * lire_mot(1)?);
    for b in 0..nb_blocs {
        let taille = lire_mot(3 + b)?;
        let bloc = tout.get(position..position + taille).ok_or("bloc zlib tronqué")?;
        flate2::read::ZlibDecoder::new(bloc)
            .read_to_end(&mut sortie)
            .map_err(|e| format!("zlib : {e}"))?;
        position += taille;
    }
    Ok(sortie)
}

/// Texte des données d'un tableau, sans les éléments enfants que VTK y place avant ou après elles
/// (`<InformationKey>` : bornes du champ).
fn donnees(texte: &str) -> String {
    match (texte.find('<'), texte.rfind('>')) {
        (Some(i), Some(j)) if j > i => format!("{} {}", &texte[..i], &texte[j + 1..]),
        _ => texte.to_owned(),
    }
}

fn nombres(t: &Tableau, f: &Fichier) -> Result<Vec<f64>, String> {
    let type_ = attribut(t.balise, "type").unwrap_or("Float32");
    match attribut(t.balise, "format").unwrap_or("ascii") {
        "ascii" => donnees(t.texte)
            .split_ascii_whitespace()
            .map(|v| v.parse::<f64>().map_err(|e| format!("nombre illisible « {v} » : {e}")))
            .collect(),
        "binary" => {
            let taille = taille_type(type_)?;
            let octets = octets_binaires(&donnees(t.texte), f)?;
            Ok(octets.chunks_exact(taille).map(|o| convertir(type_, o)).collect())
        }
        autre => Err(format!(
            "format de DataArray non lu : {autre} (ascii ou binary seulement)"
        )),
    }
}

/// Lit un maillage tétraédrique `.vtu`.
pub fn lire_vtu(chemin: &Path) -> Result<MaillageVolumique, ErreurDonnees> {
    let texte = std::fs::read_to_string(chemin).map_err(|e| ErreurDonnees::lecture(chemin, e))?;
    analyser_vtu(&texte).map_err(|m| ErreurDonnees::format(chemin, m))
}

fn analyser_vtu(texte: &str) -> Result<MaillageVolumique, String> {
    let racine = texte
        .find("<VTKFile")
        .and_then(|i| Some(&texte[i..i + texte[i..].find('>')?]))
        .ok_or("pas de balise VTKFile")?;
    if attribut(racine, "type") != Some("UnstructuredGrid") {
        return Err("VTKFile de type UnstructuredGrid attendu".into());
    }
    if attribut(racine, "byte_order").is_some_and(|o| o != "LittleEndian") {
        return Err("seul l'ordre d'octets LittleEndian est lu".into());
    }
    let f = Fichier {
        entete_64: attribut(racine, "header_type") == Some("UInt64"),
        zlib: attribut(racine, "compressor").is_some_and(|c| c.contains("ZLib")),
    };
    if texte.matches("<Piece").count() != 1 {
        return Err("une seule Piece attendue".into());
    }
    let mut m = MaillageVolumique::default();
    let (mut connectivite, mut decalages, mut types) = (None, None, None);
    let mut nb_composantes = Vec::new();
    for t in tableaux(texte)? {
        let valeurs = nombres(&t, &f)?;
        let composantes: usize = attribut(t.balise, "NumberOfComponents")
            .map_or(Ok(1), str::parse)
            .map_err(|e| format!("NumberOfComponents : {e}"))?;
        let nom = attribut(t.balise, "Name").unwrap_or("").to_owned();
        match (t.section, nom.as_str()) {
            ("Points", _) => {
                if composantes != 3 || valeurs.len() % 3 != 0 {
                    return Err("Points : 3 composantes attendues".into());
                }
                m.sommets = valeurs.as_chunks::<3>().0.iter().map(|p| p.map(|v| v as f32)).collect();
            }
            ("Cells", "connectivity") => connectivite = Some(valeurs),
            ("Cells", "offsets") => decalages = Some(valeurs),
            ("Cells", "types") => types = Some(valeurs),
            ("Cells", _) => {}
            (section @ ("PointData" | "CellData"), _) => {
                if composantes == 0 || valeurs.len() % composantes != 0 {
                    return Err(format!(
                        "{nom} : {} valeurs pour {composantes} composantes",
                        valeurs.len()
                    ));
                }
                let champ = ChampVtu {
                    nom,
                    composantes,
                    valeurs: valeurs.into_iter().map(|v| v as f32).collect(),
                };
                nb_composantes.push(composantes);
                if section == "PointData" {
                    m.champs_noeuds.push(champ);
                } else {
                    m.champs_tetras.push(champ);
                }
            }
            _ => {}
        }
    }
    let (Some(c), Some(o), Some(ty)) = (connectivite, decalages, types) else {
        return Err("Cells : connectivity, offsets et types attendus".into());
    };
    if let Some(autre) = ty.iter().find(|&&t| t as u8 != VTK_TETRA) {
        return Err(format!(
            "seuls les tétraèdres (type {VTK_TETRA}) sont lus ; type {autre} trouvé"
        ));
    }
    if o.len() != ty.len() {
        return Err("offsets et types de longueurs différentes".into());
    }
    let mut avant = 0usize;
    for &fin in &o {
        let fin = fin as usize;
        if fin != avant + 4 || fin > c.len() {
            return Err("offsets incohérents avec des tétraèdres".into());
        }
        let t: [u32; 4] = std::array::from_fn(|k| c[avant + k] as u32);
        if t.iter().any(|&i| i as usize >= m.sommets.len()) {
            return Err(format!("indice de sommet hors du maillage : {t:?}"));
        }
        m.tetras.push(t);
        avant = fin;
    }
    for (champ, attendu) in m
        .champs_noeuds
        .iter()
        .map(|c| (c, m.sommets.len()))
        .chain(m.champs_tetras.iter().map(|c| (c, m.tetras.len())))
    {
        if champ.valeurs.len() != attendu * champ.composantes {
            return Err(format!(
                "champ {} : {} valeurs, {attendu} éléments × {} composantes attendus",
                champ.nom,
                champ.valeurs.len(),
                champ.composantes
            ));
        }
    }
    Ok(m)
}

/// Champ de vecteurs sur une grille (déplacement d'un recalage, en mm).
#[derive(Clone, Debug)]
pub struct ChampVectoriel {
    pub dims: [usize; 3],
    pub affine: Affine,
    pub composantes: usize,
    /// Composantes d'un même voxel contiguës ; voxels avec i le plus rapide, puis j, puis k.
    pub valeurs: Vec<f32>,
}

impl ChampVectoriel {
    /// Vecteur du voxel `(i, j, k)`.
    pub fn vecteur(&self, i: usize, j: usize, k: usize) -> &[f32] {
        let v = i + self.dims[0] * (j + self.dims[1] * k);
        &self.valeurs[v * self.composantes..(v + 1) * self.composantes]
    }

    /// Vecteur au point `p` du monde (mm, RAS), interpolé trilinéairement ; `None` hors de la grille ou si l'affine
    /// n'est pas inversible. Les voxels non finis (NaN hors du cerveau) rendent `None`.
    pub fn en(&self, p: [f64; 3]) -> Option<Vec<f32>> {
        let x = self.affine.inverse()?.appliquer(p);
        let mut base = [0usize; 3];
        let mut f = [0.0f64; 3];
        for c in 0..3 {
            if !(x[c] >= 0.0 && x[c] <= (self.dims[c] - 1) as f64) {
                return None;
            }
            base[c] = (x[c].floor() as usize).min(self.dims[c].saturating_sub(2));
            f[c] = x[c] - base[c] as f64;
        }
        let mut v = vec![0.0f32; self.composantes];
        for coin in 0..8 {
            let d = [coin & 1, (coin >> 1) & 1, (coin >> 2) & 1];
            let poids: f64 = (0..3).map(|c| if d[c] == 1 { f[c] } else { 1.0 - f[c] }).product();
            if poids == 0.0 {
                continue;
            }
            let ijk: [usize; 3] = std::array::from_fn(|c| (base[c] + d[c]).min(self.dims[c] - 1));
            for (s, &w) in v.iter_mut().zip(self.vecteur(ijk[0], ijk[1], ijk[2])) {
                *s += (poids as f32) * w;
            }
        }
        v.iter().all(|x| x.is_finite()).then_some(v)
    }

    /// Norme du vecteur de chaque voxel, dans l'ordre des voxels.
    pub fn normes(&self) -> Vec<f32> {
        self.valeurs
            .chunks_exact(self.composantes)
            .map(|v| v.iter().map(|x| x * x).sum::<f32>().sqrt())
            .collect()
    }
}

/// Lit un champ de vecteurs NIfTI : dimensions `[x, y, z, 1, c]` ou `[x, y, z, c]`, `c` de 2 à 9.
pub fn lire_champ_vectoriel(chemin: &Path) -> Result<ChampVectoriel, ErreurDonnees> {
    use nifti::{IntoNdArray, NiftiObject, ReaderOptions};
    let erreur = |m: String| ErreurDonnees::format(chemin, m);
    let affine = medoxide_core::affine_nifti(chemin).map_err(|e| erreur(e.to_string()))?;
    let objet = ReaderOptions::new()
        .read_file(chemin)
        .map_err(|e| erreur(e.to_string()))?;
    let tableau = objet
        .into_volume()
        .into_ndarray::<f32>()
        .map_err(|e| erreur(e.to_string()))?;
    let forme = tableau.shape().to_vec();
    let composantes = match forme[..] {
        [_, _, _, 1, c] | [_, _, _, c] if (2..=9).contains(&c) => c,
        _ => {
            return Err(erreur(format!(
                "champ de vecteurs [x, y, z, 1, c] attendu, dimensions {forme:?}"
            )));
        }
    };
    let dims = [forme[0], forme[1], forme[2]];
    let n = dims.iter().product::<usize>();
    let mut valeurs = vec![0.0f32; n * composantes];
    // Indices logiques (i, j, k, [0,] c) → voxel v = i + nx (j + ny k), composante c.
    for (indice, &x) in tableau.indexed_iter() {
        let c = indice[forme.len() - 1];
        let v = indice[0] + dims[0] * (indice[1] + dims[1] * indice[2]);
        valeurs[v * composantes + c] = x;
    }
    Ok(ChampVectoriel {
        dims,
        affine: Affine(affine.matrice),
        composantes,
        valeurs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Deux tétraèdres partageant une face, écrits comme `gyroxide mesh` (ASCII, champ par nœud).
    const ASCII: &str = r#"<?xml version="1.0"?>
<VTKFile type="UnstructuredGrid" version="1.0" byte_order="LittleEndian">
  <UnstructuredGrid>
    <Piece NumberOfPoints="5" NumberOfCells="2">
      <PointData>
        <DataArray type="Float64" Name="gray_matter" format="ascii">
0
1
1
1
0
        </DataArray>
      </PointData>
      <Points>
        <DataArray type="Float64" NumberOfComponents="3" format="ascii">
0 0 0
1 0 0
0 1 0
0 0 1
1 1 1
        </DataArray>
      </Points>
      <Cells>
        <DataArray type="Int64" Name="connectivity" format="ascii">
0 1 2 3
1 2 3 4
        </DataArray>
        <DataArray type="Int64" Name="offsets" format="ascii">
4
8
        </DataArray>
        <DataArray type="UInt8" Name="types" format="ascii">
10
10
        </DataArray>
      </Cells>
    </Piece>
  </UnstructuredGrid>
</VTKFile>
"#;

    #[test]
    fn vtu_ascii_comme_gyroxide() {
        let m = analyser_vtu(ASCII).unwrap();
        assert_eq!(m.sommets.len(), 5);
        assert_eq!(m.tetras, [[0, 1, 2, 3], [1, 2, 3, 4]]);
        let g = m.champ_noeuds("gray_matter").unwrap();
        assert_eq!(
            (g.composantes, g.valeurs.as_slice()),
            (1, &[0.0, 1.0, 1.0, 1.0, 0.0][..])
        );
        assert!(m.champs_tetras.is_empty());
    }

    fn b64(o: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(o)
    }

    /// Tableau binaire compressé zlib en un bloc (en-tête UInt64 encodé à part, comme VTK).
    fn zlib(donnees: &[u8]) -> String {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(donnees).unwrap();
        let c = e.finish().unwrap();
        let entete: Vec<u8> = [1u64, donnees.len() as u64, donnees.len() as u64, c.len() as u64]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        format!("{}{}", b64(&entete), b64(&c))
    }

    #[test]
    fn base64_en_morceaux_et_enfants_autour_des_donnees() {
        // Deux morceaux remplis, comme VTK (en-tête, puis chaque bloc compressé).
        let morceaux = format!("{}{}", b64(&[1, 2, 3, 4]), b64(&[5]));
        assert_eq!(decoder_base64(&morceaux).unwrap(), [1, 2, 3, 4, 5]);
        // VTK écrit les bornes du champ (`InformationKey`) après les données ; d'autres écrivains avant.
        let enfant = "<InformationKey name=\"x\"><Value>1</Value></InformationKey>";
        for texte in [format!("{enfant}\n 1 2"), format!("1 2\n{enfant}\n")] {
            assert_eq!(donnees(&texte).split_whitespace().collect::<Vec<_>>(), ["1", "2"]);
        }
    }

    fn vtu_binaire(compresse: bool) -> String {
        let points = [0.0f32, 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1., 1., 1., 1.];
        let connectivite = [0i32, 1, 2, 3, 1, 2, 3, 4];
        let decalages = [4i32, 8];
        // Contrainte (9 composantes) par tétraèdre : uniaxiale σxx = 2 puis hydrostatique.
        let contrainte = [
            2.0f32, 0., 0., 0., 0., 0., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0., 1.,
        ];
        let f32_ = |v: f32| v.to_le_bytes().to_vec();
        let i32_ = |v: i32| v.to_le_bytes().to_vec();
        let encoder = |o: Vec<u8>| {
            if compresse {
                zlib(&o)
            } else {
                let mut tout = (o.len() as u32).to_le_bytes().to_vec();
                tout.extend(o);
                b64(&tout)
            }
        };
        let tout = |v: &[f32]| v.iter().flat_map(|&x| f32_(x)).collect::<Vec<u8>>();
        let ent = |v: &[i32]| v.iter().flat_map(|&x| i32_(x)).collect::<Vec<u8>>();
        let entete = if compresse {
            r#"header_type="UInt64" compressor="vtkZLibDataCompressor""#
        } else {
            ""
        };
        format!(
            r#"<VTKFile type="UnstructuredGrid" version="1.0" byte_order="LittleEndian" {entete}>
<UnstructuredGrid><Piece NumberOfPoints="5" NumberOfCells="2">
<CellData><DataArray type="Float32" Name="stress" NumberOfComponents="9" format="binary">{}</DataArray></CellData>
<Points><DataArray type="Float32" NumberOfComponents="3" format="binary">{}</DataArray></Points>
<Cells>
<DataArray type="Int32" Name="connectivity" format="binary">{}</DataArray>
<DataArray type="Int32" Name="offsets" format="binary">{}</DataArray>
<DataArray type="UInt8" Name="types" format="binary">{}</DataArray>
</Cells></Piece></UnstructuredGrid></VTKFile>"#,
            encoder(tout(&contrainte)),
            encoder(tout(&points)),
            encoder(ent(&connectivite)),
            encoder(ent(&decalages)),
            encoder(vec![10u8, 10]),
        )
    }

    #[test]
    fn vtu_binaire_et_zlib_avec_contrainte_par_tetraedre() {
        for compresse in [false, true] {
            let m = analyser_vtu(&vtu_binaire(compresse)).unwrap_or_else(|e| panic!("zlib={compresse} : {e}"));
            assert_eq!(m.tetras, [[0, 1, 2, 3], [1, 2, 3, 4]]);
            assert_eq!(m.sommets[4], [1.0, 1.0, 1.0]);
            let s = m.champ_tetras("stress").unwrap();
            assert_eq!(s.composantes, 9);
            let vm = s.scalaire();
            assert!((vm[0] - 2.0).abs() < 1e-6, "uniaxiale : von Mises = |σxx|");
            assert!(vm[1].abs() < 1e-6, "hydrostatique : von Mises nul");
        }
    }

    #[test]
    fn vtu_refuse_ce_qu_il_ne_sait_pas_lire() {
        let triangles = ASCII.replace("10\n10", "5\n5");
        assert!(analyser_vtu(&triangles).unwrap_err().contains("tétraèdres"));
        let ajoute = ASCII.replace(
            r#"format="ascii">
0 0 0"#,
            r#"format="appended">
0 0 0"#,
        );
        assert!(analyser_vtu(&ajoute).unwrap_err().contains("appended"));
        let court = ASCII.replace("0\n1\n1\n1\n0\n", "0\n1\n");
        assert!(analyser_vtu(&court).unwrap_err().contains("gray_matter"));
    }

    #[test]
    fn champ_vectoriel_nifti_5d() {
        // Volume 2 × 3 × 1, 3 composantes : u = (i, j, 10 c) pour voir l'ordre.
        let dossier = tempfile::tempdir().unwrap();
        let chemin = dossier.path().join("disp.nii");
        let (nx, ny, nz, nc) = (2usize, 3usize, 1usize, 3usize);
        let mut entete = vec![0u8; 352];
        entete[0..4].copy_from_slice(&348i32.to_le_bytes());
        let dim = [5i16, nx as i16, ny as i16, nz as i16, 1, nc as i16, 1, 1];
        for (k, d) in dim.iter().enumerate() {
            entete[40 + 2 * k..42 + 2 * k].copy_from_slice(&d.to_le_bytes());
        }
        entete[68..70].copy_from_slice(&1007i16.to_le_bytes()); // NIFTI_INTENT_VECTOR
        entete[70..72].copy_from_slice(&16i16.to_le_bytes()); // float32
        entete[72..74].copy_from_slice(&32i16.to_le_bytes());
        for (k, p) in [1.0f32, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0].iter().enumerate() {
            entete[76 + 4 * k..80 + 4 * k].copy_from_slice(&p.to_le_bytes());
        }
        entete[108..112].copy_from_slice(&352.0f32.to_le_bytes());
        entete[344..348].copy_from_slice(b"n+1\0");
        let mut donnees = Vec::new();
        for c in 0..nc {
            for k in 0..nz {
                for j in 0..ny {
                    for i in 0..nx {
                        let _ = k;
                        let v = [i as f32, j as f32, 10.0 * c as f32][c];
                        donnees.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
        }
        let mut fichier = std::fs::File::create(&chemin).unwrap();
        fichier.write_all(&entete).unwrap();
        fichier.write_all(&donnees).unwrap();
        drop(fichier);
        let champ = lire_champ_vectoriel(&chemin).unwrap();
        assert_eq!((champ.dims, champ.composantes), ([2, 3, 1], 3));
        assert_eq!(champ.vecteur(1, 2, 0), [1.0, 2.0, 20.0]);
        assert_eq!(champ.vecteur(0, 1, 0), [0.0, 1.0, 20.0]);
        assert!((champ.normes()[0] - 20.0).abs() < 1e-6);
        // Espacement de 2 mm sur i (pixdim faute de sform/qform), au signe près selon la convention de l'en-tête.
        assert!((champ.affine.0[0][0].abs() - 2.0).abs() < 1e-6, "{:?}", champ.affine);
    }

    #[test]
    fn champ_vectoriel_interpole_dans_le_monde() {
        // u = (x, 2y, -z) en mm, sur une grille de pas 2 mm décalée de (10, 0, 0) : l'interpolation trilinéaire d'un
        // champ affine est exacte.
        let dims = [4usize, 3, 2];
        let affine = Affine([
            [2.0, 0.0, 0.0, 10.0],
            [0.0, 2.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let mut valeurs = Vec::new();
        for k in 0..dims[2] {
            for j in 0..dims[1] {
                for i in 0..dims[0] {
                    let p = affine.appliquer([i as f64, j as f64, k as f64]);
                    valeurs.extend([p[0] as f32, 2.0 * p[1] as f32, -p[2] as f32]);
                }
            }
        }
        let champ = ChampVectoriel {
            dims,
            affine,
            composantes: 3,
            valeurs,
        };
        let u = champ.en([13.0, 1.5, 0.5]).unwrap();
        for (a, b) in u.iter().zip([13.0, 3.0, -0.5]) {
            assert!((a - b).abs() < 1e-5, "{u:?}");
        }
        assert_eq!(
            champ.en([16.0, 4.0, 2.0]).unwrap(),
            vec![16.0, 8.0, -2.0],
            "coin de la grille"
        );
        assert_eq!(champ.en([9.0, 1.0, 1.0]), None, "hors de la grille");
        let mut nan = champ.clone();
        nan.valeurs[0] = f32::NAN;
        assert_eq!(nan.en([10.5, 0.5, 0.5]), None);
    }
}
