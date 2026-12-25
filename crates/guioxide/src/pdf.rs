//! Écriture d'une page PDF vectorielle, pour l'export de la fiche par séance : texte (Helvetica, police standard que
//! tout lecteur fournit), traits, aplats et images RVB. Rien d'autre : une page, sans police intégrée.
//!
//! Coordonnées en points (1/72 pouce), origine en haut à gauche, y vers le bas, comme à l'écran.

use std::fmt::Write as _;
use std::io::Write as _;

/// Couleur RVB.
pub type Rvb = [u8; 3];

/// Largeurs d'Helvetica (millièmes de la taille), de l'espace au tilde (métriques AFM d'Adobe).
const LARGEURS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556,
    556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584,
];

/// Octet WinAnsi d'un caractère ; `?` s'il n'y est pas.
fn winansi(c: char) -> u8 {
    match c {
        ' '..='~' | '\u{a0}'..='ÿ' => c as u32 as u8,
        '…' => 0x85,
        '’' => 0x92,
        '•' => 0x95,
        '–' | '−' => 0x96,
        'œ' => 0x9C,
        'Œ' => 0x8C,
        _ => b'?',
    }
}

/// Largeur d'un texte en Helvetica maigre.
pub fn largeur(texte: &str, taille: f32) -> f32 {
    let millemes = |c: char| -> u32 {
        let base = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'É' | 'È' | 'Ê' => 'E',
            'À' | 'Â' => 'A',
            c => c,
        };
        match base {
            ' '..='~' => u32::from(LARGEURS[base as usize - 32]),
            '³' | '²' | '·' => 333,
            'œ' => 944,
            _ => 556,
        }
    };
    texte.chars().map(millemes).sum::<u32>() as f32 * taille / 1000.0
}

/// Une page en cours d'écriture.
pub struct Page {
    taille: [f32; 2],
    contenu: String,
    images: Vec<([usize; 2], Vec<u8>)>,
}

impl Page {
    pub fn new(largeur: f32, hauteur: f32) -> Page {
        Page {
            taille: [largeur, hauteur],
            contenu: String::new(),
            images: Vec::new(),
        }
    }

    fn y(&self, y: f32) -> f32 {
        self.taille[1] - y
    }

    fn couleur(&mut self, c: Rvb, operateur: &str) {
        let [r, v, b] = c.map(|x| f32::from(x) / 255.0);
        let _ = writeln!(self.contenu, "{r:.3} {v:.3} {b:.3} {operateur}");
    }

    fn chemin(&mut self, points: &[[f32; 2]]) {
        for (i, [x, y]) in points.iter().enumerate() {
            let _ = writeln!(
                self.contenu,
                "{x:.2} {:.2} {}",
                self.y(*y),
                if i == 0 { "m" } else { "l" }
            );
        }
    }

    /// Texte dont la ligne de base commence en `(x, y)`.
    pub fn texte(&mut self, x: f32, y: f32, taille: f32, gras: bool, c: Rvb, texte: &str) {
        self.couleur(c, "rg");
        let police = if gras { "F2" } else { "F1" };
        let y = self.y(y);
        let _ = write!(self.contenu, "BT /{police} {taille:.2} Tf {x:.2} {y:.2} Td <");
        for car in texte.chars() {
            let _ = write!(self.contenu, "{:02X}", winansi(car));
        }
        self.contenu.push_str("> Tj ET\n");
    }

    /// Texte maigre qui finit en `x`.
    pub fn texte_a_droite(&mut self, x: f32, y: f32, taille: f32, c: Rvb, texte: &str) {
        self.texte(x - largeur(texte, taille), y, taille, false, c, texte);
    }

    pub fn ligne(&mut self, points: &[[f32; 2]], epaisseur: f32, c: Rvb, tirets: bool) {
        self.couleur(c, "RG");
        let _ = writeln!(
            self.contenu,
            "{epaisseur:.2} w [{}] 0 d",
            if tirets { "2 2" } else { "" }
        );
        self.chemin(points);
        self.contenu.push_str("S\n");
    }

    pub fn polygone(&mut self, points: &[[f32; 2]], c: Rvb) {
        self.couleur(c, "rg");
        self.chemin(points);
        self.contenu.push_str("h f\n");
    }

    /// Disque (polygone de 32 côtés), au contour de couleur `bord`.
    pub fn disque(&mut self, [x, y]: [f32; 2], rayon: f32, fond: Rvb, bord: Rvb) {
        let mut points: Vec<[f32; 2]> = (0..32)
            .map(|i| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 32.0).sin_cos();
                [x + rayon * c, y + rayon * s]
            })
            .collect();
        self.polygone(&points, fond);
        points.push(points[0]);
        self.ligne(&points, 0.8, bord, false);
    }

    /// Image RVB (`l × h` pixels, lignes de haut en bas) dans le rectangle donné.
    pub fn image(&mut self, [x, y]: [f32; 2], [l, h]: [f32; 2], pixels: [usize; 2], rvb: Vec<u8>) {
        debug_assert_eq!(rvb.len(), 3 * pixels[0] * pixels[1]);
        let bas = self.y(y + h);
        let n = self.images.len();
        let _ = writeln!(self.contenu, "q {l:.2} 0 0 {h:.2} {x:.2} {bas:.2} cm /I{n} Do Q");
        self.images.push((pixels, rvb));
    }

    /// Le fichier PDF.
    pub fn finir(self) -> std::io::Result<Vec<u8>> {
        let compresser = |octets: &[u8]| -> std::io::Result<Vec<u8>> {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(octets)?;
            z.finish()
        };
        let flux = |entete: &str, octets: &[u8]| -> std::io::Result<Vec<u8>> {
            let z = compresser(octets)?;
            let mut o = format!("<< {entete} /Filter /FlateDecode /Length {} >>\nstream\n", z.len()).into_bytes();
            o.extend(z);
            o.extend(b"\nendstream");
            Ok(o)
        };
        let police = |nom: &str| {
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{nom} /Encoding /WinAnsiEncoding >>").into_bytes()
        };
        // Objets 1 à 6, puis une image par objet.
        let images: String = (0..self.images.len())
            .map(|i| format!("/I{i} {} 0 R ", 7 + i))
            .collect();
        let [l, h] = self.taille;
        let mut objets = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {l:.2} {h:.2}] /Contents 4 0 R /Resources << /Font << \
                 /F1 5 0 R /F2 6 0 R >> /XObject << {images}>> >> >>"
            )
            .into_bytes(),
            flux("", self.contenu.as_bytes())?,
            police("Helvetica"),
            police("Helvetica-Bold"),
        ];
        for ([l, h], rvb) in &self.images {
            let entete = format!(
                "/Type /XObject /Subtype /Image /Width {l} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8"
            );
            objets.push(flux(&entete, rvb)?);
        }
        let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut positions = Vec::with_capacity(objets.len());
        for (i, o) in objets.iter().enumerate() {
            positions.push(pdf.len());
            writeln!(pdf, "{} 0 obj", i + 1)?;
            pdf.extend(o);
            pdf.extend(b"\nendobj\n");
        }
        let table = pdf.len();
        write!(pdf, "xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1)?;
        for p in positions {
            writeln!(pdf, "{p:010} 00000 n ")?;
        }
        write!(
            pdf,
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
            objets.len() + 1
        )?;
        Ok(pdf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_des_objets_exacte() {
        let mut p = Page::new(200.0, 100.0);
        p.texte(10.0, 20.0, 9.0, false, [0; 3], "Âge : 30,3 SA");
        p.image([0.0, 0.0], [10.0, 10.0], [2, 1], vec![0, 1, 2, 3, 4, 5]);
        let pdf = p.finir().unwrap();
        let cherche = |motif: &[u8]| pdf.windows(motif.len()).position(|f| f == motif).unwrap();
        let fin = String::from_utf8_lossy(&pdf[cherche(b"startxref")..]).into_owned();
        let table: usize = fin.lines().nth(1).unwrap().parse().unwrap();
        assert!(pdf[table..].starts_with(b"xref\n0 8\n"));
        let texte = String::from_utf8_lossy(&pdf[table..]).into_owned();
        for (i, ligne) in texte.lines().skip(3).take(7).enumerate() {
            let position: usize = ligne[..10].parse().unwrap();
            assert!(
                pdf[position..].starts_with(format!("{} 0 obj", i + 1).as_bytes()),
                "objet {}",
                i + 1
            );
        }
    }

    #[test]
    fn caracteres_et_largeurs() {
        assert_eq!(winansi('é'), 0xE9);
        assert_eq!(winansi('−'), 0x96);
        assert_eq!(winansi('→'), b'?');
        assert!((largeur("100", 10.0) - 16.68).abs() < 1e-4);
        assert_eq!(largeur("é", 10.0), largeur("e", 10.0));
    }
}
