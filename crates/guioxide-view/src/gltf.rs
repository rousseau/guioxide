//! Export d'une scène 3D en glTF binaire (`.glb`, glTF 2.0) : un nœud par objet visible, positions, normales,
//! couleurs par sommet et un matériau (opaque, ou en verre avec son opacité). De quoi refaire l'image dans Blender
//! (`scripts/blender/rendu_glb.py`) ou l'ouvrir dans n'importe quelle visionneuse glTF.
//!
//! Repère : guioxide travaille en mm, RAS (z vers le haut) ; glTF en mètres, y vers le haut. Un point (x, y, z) RAS
//! devient (x, z, −y) / 1000 : la vue de face reste la vue de face.

use serde_json::{Value, json};

use crate::vue3d::{Objet3d, normales};

const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;
const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;

/// RAS en mm → glTF (y vers le haut) en mètres.
fn vers_gltf(p: [f32; 3]) -> [f32; 3] {
    [p[0] / 1000.0, p[2] / 1000.0, -p[1] / 1000.0]
}

/// Composante sRGB (0–255) → linéaire (0–1).
fn lineaire(c: u8) -> f32 {
    let x = f32::from(c) / 255.0;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Tampon binaire et vues : chaque bloc est aligné sur 4 octets.
#[derive(Default)]
struct Tampon {
    octets: Vec<u8>,
    vues: Vec<Value>,
    accesseurs: Vec<Value>,
}

impl Tampon {
    fn bloc(&mut self, donnees: &[u8], cible: u32) -> usize {
        while !self.octets.len().is_multiple_of(4) {
            self.octets.push(0);
        }
        let debut = self.octets.len();
        self.octets.extend_from_slice(donnees);
        self.vues.push(json!({
            "buffer": 0, "byteOffset": debut, "byteLength": donnees.len(), "target": cible
        }));
        self.vues.len() - 1
    }

    fn accesseur(&mut self, vue: usize, composant: u32, nombre: usize, genre: &str, extra: Value) -> usize {
        let mut a = json!({ "bufferView": vue, "componentType": composant, "count": nombre, "type": genre });
        if let (Value::Object(a), Value::Object(e)) = (&mut a, extra) {
            a.extend(e);
        }
        self.accesseurs.push(a);
        self.accesseurs.len() - 1
    }

    fn flottants(&mut self, v: &[[f32; 3]], bornes: bool) -> usize {
        let donnees: Vec<u8> = v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
        let vue = self.bloc(&donnees, ARRAY_BUFFER);
        let extra = if bornes {
            let min: [f32; 3] = std::array::from_fn(|c| v.iter().map(|p| p[c]).fold(f32::INFINITY, f32::min));
            let max: [f32; 3] = std::array::from_fn(|c| v.iter().map(|p| p[c]).fold(f32::NEG_INFINITY, f32::max));
            json!({ "min": min, "max": max })
        } else {
            json!({})
        };
        self.accesseur(vue, FLOAT, v.len(), "VEC3", extra)
    }
}

/// Scène en glTF binaire. `noms` nomme les objets (sinon `objet-<n>`) ; les objets invisibles ou vides sont omis.
pub fn glb(objets: &[Objet3d], noms: &[String]) -> Vec<u8> {
    let mut t = Tampon::default();
    let (mut maillages, mut noeuds, mut materiaux) = (Vec::new(), Vec::new(), Vec::new());
    for (k, o) in objets.iter().enumerate() {
        let m = &o.maillage;
        if !o.visible || m.faces.is_empty() {
            continue;
        }
        let positions: Vec<[f32; 3]> = m.sommets.iter().map(|&p| vers_gltf(p)).collect();
        let normales: Vec<[f32; 3]> = normales(m)
            .into_iter()
            .map(|n| {
                let g = vers_gltf(n);
                g.map(|x| x * 1000.0)
            })
            .collect();
        // Une couleur par sommet, ou une seule répétée ; glTF les veut linéaires (guioxide les tient en sRGB).
        let couleurs: Vec<u8> = (0..m.sommets.len())
            .flat_map(|i| {
                let c = o
                    .couleurs
                    .get(i)
                    .or(o.couleurs.first())
                    .copied()
                    .unwrap_or([200, 200, 200]);
                [lineaire(c[0]), lineaire(c[1]), lineaire(c[2]), 1.0]
            })
            .flat_map(f32::to_le_bytes)
            .collect();
        let indices: Vec<u8> = m.faces.iter().flatten().flat_map(|i| i.to_le_bytes()).collect();
        let a_pos = t.flottants(&positions, true);
        let a_nor = t.flottants(&normales, false);
        let v_col = t.bloc(&couleurs, ARRAY_BUFFER);
        let a_col = t.accesseur(v_col, FLOAT, m.sommets.len(), "VEC4", json!({}));
        let v_ind = t.bloc(&indices, ELEMENT_ARRAY_BUFFER);
        let a_ind = t.accesseur(v_ind, UNSIGNED_INT, m.faces.len() * 3, "SCALAR", json!({}));
        let verre = o.opacite < 1.0;
        materiaux.push(json!({
            "name": if verre { "verre" } else { "opaque" },
            "pbrMetallicRoughness": {
                "baseColorFactor": [1.0, 1.0, 1.0, o.opacite],
                "metallicFactor": 0.0,
                "roughnessFactor": if verre { 0.15 } else { 0.6 }
            },
            "alphaMode": if verre { "BLEND" } else { "OPAQUE" },
            "doubleSided": verre
        }));
        let nom = noms.get(k).cloned().unwrap_or_else(|| format!("objet-{k}"));
        maillages.push(json!({
            "name": nom,
            "primitives": [{
                "attributes": { "POSITION": a_pos, "NORMAL": a_nor, "COLOR_0": a_col },
                "indices": a_ind,
                "material": materiaux.len() - 1
            }]
        }));
        noeuds.push(json!({ "name": nom, "mesh": maillages.len() - 1 }));
    }
    while !t.octets.len().is_multiple_of(4) {
        t.octets.push(0);
    }
    let document = json!({
        "asset": { "version": "2.0", "generator": concat!("guioxide ", env!("CARGO_PKG_VERSION")) },
        "scene": 0,
        "scenes": [{ "nodes": (0..noeuds.len()).collect::<Vec<_>>() }],
        "nodes": noeuds,
        "meshes": maillages,
        "materials": materiaux,
        "accessors": t.accesseurs,
        "bufferViews": t.vues,
        "buffers": [{ "byteLength": t.octets.len() }]
    });
    let mut texte = serde_json::to_vec(&document).expect("JSON");
    while !texte.len().is_multiple_of(4) {
        texte.push(b' ');
    }
    let total = 12 + 8 + texte.len() + 8 + t.octets.len();
    let mut sortie = Vec::with_capacity(total);
    sortie.extend_from_slice(b"glTF");
    sortie.extend_from_slice(&2u32.to_le_bytes());
    sortie.extend_from_slice(&(total as u32).to_le_bytes());
    sortie.extend_from_slice(&(texte.len() as u32).to_le_bytes());
    sortie.extend_from_slice(b"JSON");
    sortie.extend_from_slice(&texte);
    sortie.extend_from_slice(&(t.octets.len() as u32).to_le_bytes());
    sortie.extend_from_slice(b"BIN\0");
    sortie.extend_from_slice(&t.octets);
    sortie
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use guioxide_data::Maillage;

    use super::*;

    fn lire_u32(o: &[u8], i: usize) -> usize {
        u32::from_le_bytes(o[i..i + 4].try_into().unwrap()) as usize
    }

    #[test]
    fn glb_valide_avec_verre_et_opaque() {
        let tetra = Arc::new(Maillage {
            sommets: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0]],
            faces: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            ..Maillage::default()
        });
        let objets = [
            Objet3d::new(tetra.clone(), Arc::new(vec![[255, 0, 0]])),
            Objet3d::new(tetra, Arc::new(vec![[0, 0, 255]; 4])).en_verre(0.3),
        ];
        let o = glb(&objets, &["piale".into()]);
        assert_eq!(&o[0..4], b"glTF");
        assert_eq!(lire_u32(&o, 8), o.len());
        let n = lire_u32(&o, 12);
        assert_eq!(&o[16..20], b"JSON");
        let doc: Value = serde_json::from_slice(&o[20..20 + n]).unwrap();
        assert_eq!(doc["meshes"].as_array().unwrap().len(), 2);
        assert_eq!(doc["meshes"][0]["name"], "piale");
        assert_eq!(doc["materials"][1]["alphaMode"], "BLEND");
        // z RAS (10 mm) → y glTF (0,01 m) ; y RAS → −z glTF.
        let max = &doc["accessors"][0]["max"];
        assert!((max[1].as_f64().unwrap() - 0.01).abs() < 1e-6);
        assert!(doc["accessors"][0]["min"][2].as_f64().unwrap() < -0.009);
        let bin = lire_u32(&o, 20 + n);
        assert_eq!(&o[24 + n..28 + n], b"BIN\0");
        assert_eq!(bin, doc["buffers"][0]["byteLength"].as_u64().unwrap() as usize);
        assert!(bin.is_multiple_of(4) && n.is_multiple_of(4));
        assert_eq!(doc["accessors"][2]["componentType"], 5126);
        assert!((lineaire(128) - 0.2158).abs() < 1e-3 && lineaire(255) == 1.0);
    }
}
