//! Onglet Fiche d'Examiner : une page par séance. Volumes des structures de la segmentation, placés sur des courbes de
//! croissance publiées avec les autres séances du sujet, coupes de la segmentation, qualité des étapes ; export en PDF
//! et en TSV.
//!
//! Règles de la fiche : tout ce qui est montré vient de la séance ; ce qui manque s'écrit « non mesuré », jamais une
//! valeur par défaut ; un centile n'est donné que si la segmentation est celle des courbes et l'âge dans leur
//! intervalle. Les courbes ne sont pas dans le dépôt (`scripts/courbes/bounti.py`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Ui, Vec2};
use guioxide_bids::{CheminsSession, Etape, Qc};
use guioxide_data::{Courbe, Courbes, Position, TableEtiquettes, Z95, lire_controle_surfaces, lire_qualite};
use guioxide_geom::{Orientation, Plan, Volume};
use guioxide_view::coupe::{Couche, Rendu, composer};
use guioxide_view::theme;

use crate::etapes::{Base, Statut};
use crate::pdf::{self, Page, Rvb};
use crate::reconstruction::volumes_etiquettes;
use crate::tableau::SeanceTableau;

/// Structures montrées en graphique : les premières du fichier de courbes.
const GRAPHIQUES: usize = 6;
/// Côté des coupes (pixels).
const COTE: usize = 320;
const NON_MESURE: &str = "non mesuré";
const RECHERCHE: &str = "Recherche seulement, pas d'usage clinique.";

/// Fichier des courbes : `GUIOXIDE_COURBES`, sinon `courbes-bounti.tsv` dans le dossier de données de guioxide.
fn fichier_courbes() -> Option<PathBuf> {
    std::env::var_os("GUIOXIDE_COURBES")
        .map(PathBuf::from)
        .or_else(|| eframe::storage_dir("guioxide").map(|d| d.join("courbes-bounti.tsv")))
}

fn modifie(chemin: &Path) -> Option<SystemTime> {
    std::fs::metadata(chemin).and_then(|m| m.modified()).ok()
}

/// Étape, constat ; `None` : non mesuré.
type Constats = Vec<(&'static str, Option<String>)>;

/// Une valeur lue dans des fichiers, relue quand l'un d'eux change.
struct Suivi<T> {
    etat: Vec<(PathBuf, Option<SystemTime>)>,
    valeur: T,
}

impl<T> Suivi<T> {
    fn obtenir<'a>(place: &'a mut Option<Suivi<T>>, fichiers: &[PathBuf], lire: impl FnOnce() -> T) -> &'a T {
        let etat: Vec<_> = fichiers.iter().map(|f| (f.clone(), modifie(f))).collect();
        if place.as_ref().is_some_and(|s| s.etat != etat) {
            *place = None;
        }
        &place.get_or_insert_with(|| Suivi { etat, valeur: lire() }).valeur
    }
}

/// Segmentation mesurée d'une séance.
struct Mesures {
    /// Volume lu (son adresse) dont viennent ces mesures.
    source: usize,
    table: TableEtiquettes,
    volumes: BTreeMap<u32, f64>,
}

/// Une ligne de la fiche : une structure des courbes, ou une étiquette quand les courbes ne conviennent pas.
#[derive(Clone, Debug, PartialEq)]
struct Ligne {
    structure: String,
    abreviations: String,
    /// cm³ ; `None` : non mesuré.
    volume: Option<f64>,
    position: Option<Position>,
    courbe: Option<Courbe>,
    /// Autres séances du sujet : âge, volume.
    autres: Vec<(f64, f64)>,
}

/// Ce que montre la fiche, à l'écran comme dans les exports.
struct Contenu {
    prefixe: String,
    /// Âge déclaré, mis en forme.
    age_texte: String,
    /// Âge gestationnel (SA), si c'est lui que donne le profil.
    age: Option<f64>,
    lignes: Vec<Ligne>,
    /// Pourquoi il n'y a pas de volume ou de centile.
    manque: Option<String>,
    /// Référence des courbes, si elles servent.
    source: Option<String>,
    /// Intervalle d'âge des courbes.
    ages: Option<(f64, f64)>,
    qualite: Constats,
}

/// Place d'une séance pour le calcul des lignes.
struct Seance<'a> {
    age: Option<f64>,
    mesures: Option<&'a Mesures>,
}

/// Lignes de la fiche et raison d'un manque. `courbes` : `Err` = message à montrer.
fn lignes(
    seance: &Seance<'_>,
    autres: &[Seance<'_>],
    courbes: Result<&Courbes, &str>,
) -> (Vec<Ligne>, Option<String>, bool) {
    let par_etiquette = |m: &Mesures| -> Vec<Ligne> {
        m.table
            .etiquettes
            .iter()
            .filter(|(i, _)| **i > 0)
            .map(|(i, e)| Ligne {
                structure: e.nom.clone(),
                abreviations: e.abreviation.clone().unwrap_or_default(),
                volume: Some(m.volumes.get(i).copied().unwrap_or(0.0)),
                position: None,
                courbe: None,
                autres: Vec::new(),
            })
            .collect()
    };
    let courbes = match (courbes, seance.mesures) {
        (Ok(c), _) => c,
        (Err(e), Some(m)) => return (par_etiquette(m), Some(e.to_owned()), false),
        (Err(e), None) => return (Vec::new(), Some(format!("Pas de segmentation lue. {e}")), false),
    };
    if let Some(m) = seance.mesures
        && !courbes.convient(&m.table)
    {
        let raison = "Pas de centile : les étiquettes de cette segmentation ne sont pas celles des courbes.";
        return (par_etiquette(m), Some(raison.to_owned()), false);
    }
    let lignes: Vec<Ligne> = courbes
        .courbes
        .iter()
        .map(|c| {
            let volume = seance.mesures.map(|m| c.mesurer(&m.table, &m.volumes));
            Ligne {
                structure: c.structure.clone(),
                abreviations: c.abreviations.join(","),
                volume,
                position: seance.age.zip(volume).and_then(|(a, v)| c.situer(a, v)),
                courbe: Some(c.clone()),
                autres: autres
                    .iter()
                    .filter_map(|s| {
                        let m = s.mesures.filter(|m| courbes.convient(&m.table))?;
                        Some((s.age?, c.mesurer(&m.table, &m.volumes)))
                    })
                    .collect(),
            }
        })
        .collect();
    let manque = if seance.mesures.is_none() {
        Some("Volumes non mesurés : pas de segmentation lue pour cette séance.".to_owned())
    } else if seance.age.is_none() {
        Some("Pas de centile : pas d'âge gestationnel pour cette séance.".to_owned())
    } else if lignes.iter().any(|l| l.position.is_none()) {
        Some("Pas de centile : l'âge est hors de l'intervalle des courbes.".to_owned())
    } else {
        None
    };
    (lignes, manque, true)
}

/// Constats de qualité : fichiers des outils et avis de l'opérateur, rien n'est calculé.
fn qualite(chemins: &CheminsSession) -> Constats {
    let present = |c: PathBuf| c.exists().then_some(c);
    let reconstruction = present(chemins.qualite()).map(|c| match lire_qualite(&c) {
        Ok(q) => format!(
            "{} coupe(s) exclue(s) sur {}",
            q.iter().filter(|l| l.excluded).count(),
            q.len()
        ),
        Err(e) => e.to_string(),
    });
    let surfaces = present(chemins.controle_surfaces()).map(|c| match lire_controle_surfaces(&c) {
        Ok(q) => {
            let compte = |n: Option<usize>| n.map_or("n/a".to_owned(), |n| n.to_string());
            let euler = q.iter().filter(|s| s.euler == Some(2)).count();
            let croisements = q.iter().map(|s| s.self_intersections).sum::<Option<usize>>();
            format!(
                "{} surface(s), Euler = 2 pour {euler}, auto-intersections : {}",
                q.len(),
                compte(croisements)
            )
        }
        Err(e) => e.to_string(),
    });
    let avis = match Qc::lire(&chemins.qc()) {
        Ok(qc) => {
            let avis: Vec<String> = Etape::TOUTES
                .into_iter()
                .filter_map(|e| Some(format!("{} : {}", e.nom(), qc.evaluation(e)?.avis.libelle())))
                .collect();
            Some(if avis.is_empty() {
                "aucun".to_owned()
            } else {
                avis.join(" ; ")
            })
        }
        Err(e) => Some(e.to_string()),
    };
    vec![
        ("Reconstruction", reconstruction),
        ("Surfaces", surfaces),
        ("Avis de l'opérateur", avis),
    ]
}

fn nombre(x: f64, decimales: usize) -> String {
    let texte = format!("{x:.decimales$}").replace('.', ",");
    match texte.strip_prefix('-') {
        // « −0,0 » s'écrit « 0,0 ».
        Some(valeur) if valeur.contains(|c: char| ('1'..='9').contains(&c)) => format!("−{valeur}"),
        Some(valeur) => valeur.to_owned(),
        None => texte,
    }
}

/// Volume en cm³ : une décimale, deux sous 1 cm³.
fn cm3(v: f64) -> String {
    nombre(v, if v < 1.0 { 2 } else { 1 })
}

fn centile(p: Position) -> String {
    match p.centile {
        c if c < 1.0 => "< 1er".to_owned(),
        c if c > 99.0 => "> 99e".to_owned(),
        c if c.round() == 1.0 => "1er".to_owned(),
        c => format!("{c:.0}e"),
    }
}

/// Ce qu'il faut lire avec la fiche : structures hors bande, raison d'un manque, source des courbes.
fn remarques(c: &Contenu) -> Vec<String> {
    let mut r: Vec<String> = c.manque.iter().cloned().collect();
    for (haut, texte) in [(true, "Au-dessus du 95e centile"), (false, "Au-dessous du 5e centile")] {
        let noms: Vec<&str> = c
            .lignes
            .iter()
            .filter(|l| l.position.is_some_and(|p| p.hors_bande() && (p.z > 0.0) == haut))
            .map(|l| l.structure.as_str())
            .collect();
        if !noms.is_empty() {
            r.push(format!(
                "{texte} : {}. Vérifier d'abord la segmentation.",
                noms.join(", ")
            ));
        }
    }
    if let (Some(s), Some((a, b))) = (&c.source, c.ages) {
        r.push(format!("Point plein : cette séance. Points creux : les autres séances du sujet. Bande : 5e à 95e centile, de {a} à {b} SA."));
        r.push(format!("Courbes : {s}. Elles ne valent que pour cette segmentation."));
    }
    r
}

/// Tableau exporté : une ligne par structure, `n/a` pour ce qui n'est pas mesuré.
fn tsv(c: &Contenu) -> String {
    let na = |x: Option<f64>, d: usize| x.map_or("n/a".to_owned(), |v| format!("{v:.d$}"));
    let mut t = "structure\tabbreviations\tga_weeks\tvolume_cm3\tz\tcentile\treference\n".to_owned();
    for l in &c.lignes {
        let _ = writeln!(
            t,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            l.structure,
            if l.abreviations.is_empty() {
                "n/a"
            } else {
                &l.abreviations
            },
            na(c.age, 2),
            na(l.volume, 4),
            na(l.position.map(|p| p.z), 3),
            na(l.position.map(|p| p.centile), 2),
            c.source.as_deref().filter(|_| l.position.is_some()).unwrap_or("n/a"),
        );
    }
    t
}

/// Rôle d'une couleur : la même figure se dessine sur l'écran sombre et sur la page blanche.
#[derive(Clone, Copy)]
enum Teinte {
    Grille,
    Bande,
    Courbe,
    Texte,
    Dedans,
    Dehors,
}

fn teinte(p: Option<Position>) -> Teinte {
    match p {
        Some(p) if p.hors_bande() => Teinte::Dehors,
        Some(_) => Teinte::Dedans,
        None => Teinte::Texte,
    }
}

/// Surface de dessin : l'écran ou la page.
trait Toile {
    fn ligne(&mut self, points: &[[f32; 2]], teinte: Teinte, tirets: bool);
    /// Aplat entre deux courbes de mêmes abscisses.
    fn bande(&mut self, bas: &[[f32; 2]], haut: &[[f32; 2]]);
    fn point(&mut self, p: [f32; 2], teinte: Teinte, plein: bool);
    /// Texte petit, centré en hauteur sur `p` ; `ancre` : 0 à gauche de `p`, ½ centré, 1 à sa droite.
    fn texte(&mut self, p: [f32; 2], ancre: f32, texte: &str);
}

struct Ecran<'a>(&'a egui::Painter);

fn couleur_ecran(t: Teinte) -> Color32 {
    match t {
        Teinte::Grille => theme::BORDURE,
        Teinte::Bande => theme::TEXTE_SECONDAIRE.gamma_multiply(0.22),
        Teinte::Courbe => theme::TEXTE_SECONDAIRE,
        Teinte::Texte => theme::TEXTE,
        Teinte::Dedans => theme::TERMINE,
        Teinte::Dehors => theme::ERREUR,
    }
}

impl Toile for Ecran<'_> {
    fn ligne(&mut self, points: &[[f32; 2]], teinte: Teinte, tirets: bool) {
        let points: Vec<Pos2> = points.iter().map(|p| Pos2::from(*p)).collect();
        let trait_ = Stroke::new(1.2, couleur_ecran(teinte));
        if tirets {
            self.0.extend(egui::Shape::dashed_line(&points, trait_, 3.0, 3.0));
        } else {
            self.0.add(egui::Shape::line(points, trait_));
        }
    }

    fn bande(&mut self, bas: &[[f32; 2]], haut: &[[f32; 2]]) {
        let mut m = egui::Mesh::default();
        for (b, h) in bas.iter().zip(haut) {
            m.colored_vertex(Pos2::from(*b), couleur_ecran(Teinte::Bande));
            m.colored_vertex(Pos2::from(*h), couleur_ecran(Teinte::Bande));
        }
        for i in 0..bas.len().min(haut.len()).saturating_sub(1) as u32 {
            m.add_triangle(2 * i, 2 * i + 1, 2 * i + 2);
            m.add_triangle(2 * i + 1, 2 * i + 3, 2 * i + 2);
        }
        self.0.add(m);
    }

    fn point(&mut self, p: [f32; 2], teinte: Teinte, plein: bool) {
        let c = couleur_ecran(teinte);
        if plein {
            self.0.circle_filled(p.into(), 5.0, c);
        } else {
            self.0.circle(p.into(), 3.5, theme::PANNEAU, Stroke::new(1.4, c));
        }
    }

    fn texte(&mut self, p: [f32; 2], ancre: f32, texte: &str) {
        let ancre = match ancre {
            a if a < 0.25 => Align2::RIGHT_CENTER,
            a if a > 0.75 => Align2::LEFT_CENTER,
            _ => Align2::CENTER_CENTER,
        };
        self.0.text(
            p.into(),
            ancre,
            texte,
            FontId::proportional(10.5),
            theme::TEXTE_SECONDAIRE,
        );
    }
}

struct Papier<'a>(&'a mut Page);

const NOIR: Rvb = [0x22, 0x1E, 0x17];
const GRIS: Rvb = [0x6B, 0x64, 0x58];
/// Taille des petits textes de la page (points).
const PETIT: f32 = 6.5;

fn couleur_papier(t: Teinte) -> Rvb {
    match t {
        Teinte::Grille => [0xDD, 0xD9, 0xD0],
        Teinte::Bande => [0xE6, 0xE2, 0xD9],
        Teinte::Courbe => GRIS,
        Teinte::Texte => NOIR,
        Teinte::Dedans => [0x1F, 0x8A, 0x63],
        Teinte::Dehors => [0xC2, 0x41, 0x2A],
    }
}

impl Toile for Papier<'_> {
    fn ligne(&mut self, points: &[[f32; 2]], teinte: Teinte, tirets: bool) {
        self.0.ligne(points, 0.6, couleur_papier(teinte), tirets);
    }

    fn bande(&mut self, bas: &[[f32; 2]], haut: &[[f32; 2]]) {
        let contour: Vec<[f32; 2]> = bas.iter().chain(haut.iter().rev()).copied().collect();
        self.0.polygone(&contour, couleur_papier(Teinte::Bande));
    }

    fn point(&mut self, p: [f32; 2], teinte: Teinte, plein: bool) {
        let c = couleur_papier(teinte);
        let (rayon, fond) = if plein { (2.8, c) } else { (2.0, [255; 3]) };
        self.0.disque(p, rayon, fond, c);
    }

    fn texte(&mut self, [x, y]: [f32; 2], ancre: f32, texte: &str) {
        let l = pdf::largeur(texte, PETIT);
        self.0
            .texte(x + (ancre - 1.0) * l, y + PETIT * 0.35, PETIT, false, GRIS, texte);
    }
}

/// Plus petit pas « rond » (1, 2, 5 × 10ⁿ) qui donne au plus cinq graduations jusqu'à `max`.
fn pas_rond(max: f64) -> f64 {
    let dizaine = 10f64.powf((max / 5.0).log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|k| k * dizaine)
        .find(|p| max / p <= 5.0)
        .unwrap_or(10.0 * dizaine)
}

/// Courbe de croissance d'une structure, avec la séance et les autres séances du sujet, dans le rectangle donné
/// (`[x, y, largeur, hauteur]`). `marges` : gauche, droite, bas.
fn graphique(toile: &mut dyn Toile, [x0, y0, l, h]: [f32; 4], marges: [f32; 3], ligne: &Ligne, age: Option<f64>) {
    let Some(courbe) = &ligne.courbe else { return };
    let (min, max) = courbe.ages;
    let ages: Vec<f64> = (0..=60).map(|i| min + (max - min) * f64::from(i) / 60.0).collect();
    let valeurs = |z: f64| -> Vec<f64> { ages.iter().filter_map(|&a| courbe.volume(a, z)).collect() };
    let seance = age.zip(ligne.volume);
    // Une séance hors des âges couverts n'a pas de place sur le graphique.
    let montres = |p: &&(f64, f64)| (min..=max).contains(&p.0);
    let haut = valeurs(Z95)
        .into_iter()
        .chain(ligne.autres.iter().chain(&seance).filter(montres).map(|p| p.1))
        .fold(0.0, f64::max)
        * 1.06;
    let [gauche, droite, bas] = marges;
    let place = |a: f64, v: f64| {
        [
            x0 + gauche + ((a - min) / (max - min)) as f32 * (l - gauche - droite),
            y0 + h - bas - (v / haut) as f32 * (h - bas - 4.0),
        ]
    };
    let pas = pas_rond(haut);
    let decimales = if pas < 1.0 { (-pas.log10().floor()) as usize } else { 0 };
    for k in 0..=(haut / pas).floor() as usize {
        let v = k as f64 * pas;
        let (a, b) = (place(min, v), place(max, v));
        toile.ligne(&[a, b], Teinte::Grille, false);
        toile.texte([a[0] - 4.0, a[1]], 0.0, &nombre(v, decimales));
    }
    let y_ages = y0 + h - bas / 2.0;
    for a in (0..).map(|k| 22.0 + 4.0 * f64::from(k)).take_while(|&a| a < max - 1.5) {
        if a >= min {
            toile.texte([place(a, 0.0)[0], y_ages], 0.5, &nombre(a, 0));
        }
    }
    toile.texte([place(max, 0.0)[0], y_ages], 0.5, &format!("{} SA", nombre(max, 0)));
    let trace = |z: f64| -> Vec<[f32; 2]> {
        ages.iter()
            .zip(valeurs(z))
            .map(|(&a, v)| place(a, v.max(0.0)))
            .collect()
    };
    let (inferieur, superieur) = (trace(-Z95), trace(Z95));
    toile.bande(&inferieur, &superieur);
    let mediane = trace(0.0);
    // Noms des trois courbes à leur bout, écartés s'ils se touchent.
    if let (Some(s), Some(m), Some(i)) = (superieur.last(), mediane.last(), inferieur.last()) {
        let ecart = bas / 2.0;
        for (y, nom) in [
            (s[1].min(m[1] - ecart), "95e"),
            (m[1], "50e"),
            (i[1].max(m[1] + ecart), "5e"),
        ] {
            toile.texte([m[0] + 4.0, y], 1.0, nom);
        }
    }
    toile.ligne(&mediane, Teinte::Courbe, false);
    let mut trajet: Vec<(f64, f64)> = ligne.autres.iter().chain(&seance).filter(montres).copied().collect();
    trajet.sort_by(|a, b| a.0.total_cmp(&b.0));
    let points: Vec<[f32; 2]> = trajet.iter().map(|&(a, v)| place(a, v)).collect();
    if points.len() > 1 {
        toile.ligne(&points, Teinte::Texte, true);
    }
    for &(a, v) in ligne.autres.iter().filter(montres) {
        toile.point(place(a, v), Teinte::Texte, false);
    }
    if let Some((a, v)) = seance.as_ref().filter(montres) {
        toile.point(place(*a, *v), teinte(ligne.position), true);
    }
}

/// Trois coupes (axiale, coronale, sagittale) de la segmentation, sur l'image reconstruite si elle est lue, par le
/// centre de la boîte des étiquettes.
fn coupes(image: Option<&Arc<Volume>>, segmentation: &Arc<Volume>, table: &TableEtiquettes) -> Vec<egui::ColorImage> {
    let [nx, ny, _] = segmentation.dims();
    let (mut bas, mut haut) = ([usize::MAX; 3], [0usize; 3]);
    for (n, v) in segmentation.voxels().iter().enumerate() {
        if *v >= 0.5 {
            let ijk = [n % nx, n / nx % ny, n / (nx * ny)];
            for c in 0..3 {
                bas[c] = bas[c].min(ijk[c]);
                haut[c] = haut[c].max(ijk[c]);
            }
        }
    }
    if bas[0] == usize::MAX {
        return Vec::new();
    }
    let centre = segmentation.vers_monde(std::array::from_fn(|c| (bas[c] + haut[c]) as f64 / 2.0));
    let taille = segmentation.taille_voxel();
    let etendue = (0..3)
        .map(|c| (haut[c] - bas[c] + 1) as f64 * taille[c])
        .fold(0.0, f64::max);
    let mut couches: Vec<Couche> = image.map(|i| Couche::image(i.clone())).into_iter().collect();
    couches.push(Couche {
        volume: segmentation.clone(),
        rendu: Rendu::Etiquettes {
            table: table.clone(),
            opacite: if image.is_some() { 0.45 } else { 0.9 },
            contour: false,
        },
        visible: true,
    });
    [Orientation::Axiale, Orientation::Coronale, Orientation::Sagittale]
        .into_iter()
        .map(|o| {
            let pas = etendue * 1.06 / COTE as f64;
            composer(&Plan::aligne(o, centre), (0.0, 0.0), [COTE, COTE], pas, &couches)
        })
        .collect()
}

/// Coupes déjà composées : volumes d'origine (adresses), images et textures.
struct Coupes {
    cle: (usize, usize),
    images: Vec<egui::ColorImage>,
    textures: Vec<TextureHandle>,
}

#[derive(Default)]
pub struct Fiche {
    courbes: Option<Suivi<Result<Courbes, String>>>,
    qualite: Option<Suivi<Constats>>,
    mesures: BTreeMap<PathBuf, Mesures>,
    coupes: Option<Coupes>,
    /// Dernier export : chemin écrit, ou erreur.
    export: Option<Result<PathBuf, String>>,
}

impl Fiche {
    /// Lit et mesure la segmentation d'une séance ; `None` si elle est absente, en cours de lecture ou illisible (l'erreur
    /// est alors ajoutée à `erreurs`).
    fn mesurer(&mut self, base: &mut Base, chemins: &CheminsSession, erreurs: &mut Vec<String>) -> Option<Arc<Volume>> {
        let chemin = chemins.segmentation();
        let volume = match base.statut(&chemin) {
            Statut::Pret(v) => v.volume.clone(),
            Statut::Erreur(e) => {
                erreurs.push(e);
                self.mesures.remove(&chemin);
                return None;
            }
            _ => {
                self.mesures.remove(&chemin);
                return None;
            }
        };
        let source = Arc::as_ptr(&volume) as usize;
        if self.mesures.get(&chemin).is_none_or(|m| m.source != source) {
            match TableEtiquettes::lire(&chemins.etiquettes()) {
                Ok(table) => {
                    let volumes = volumes_etiquettes(&volume);
                    self.mesures.insert(chemin, Mesures { source, table, volumes });
                }
                Err(e) => {
                    erreurs.push(e.to_string());
                    return None;
                }
            }
        }
        Some(volume)
    }

    /// `choisie` : indice de la séance dans `seances` ; `gestationnel` : l'âge du profil est un âge gestationnel.
    pub fn ui(&mut self, ui: &mut Ui, base: &mut Base, seances: &[SeanceTableau], choisie: usize, gestationnel: bool) {
        let Some(seance) = seances.get(choisie) else { return };
        let mut erreurs = Vec::new();
        let mut segmentation = None;
        for (i, s) in seances.iter().enumerate() {
            let v = self.mesurer(base, &s.chemins, &mut erreurs);
            if i == choisie {
                segmentation = v;
            }
        }
        let en_cours = matches!(base.statut(&seance.chemins.segmentation()), Statut::EnCours);
        let image = base.statut(&seance.chemins.svr()).pret().map(|v| v.volume.clone());
        self.composer_coupes(ui, &seance.chemins, image.as_ref(), segmentation.as_ref());
        let contenu = self.contenu(seances, choisie, gestationnel);

        egui::Panel::left("fiche_seance")
            .resizable(true)
            .default_size(250.0)
            .max_size(420.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.panneau(ui, seance, &contenu, &erreurs));
            });
        egui::CentralPanel::default().show(ui, |ui| {
            if en_cours {
                ui.centered_and_justified(|ui| ui.label(RichText::new("lecture…").color(theme::TEXTE_SECONDAIRE)));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                centre(ui, &contenu);
            });
        });
    }

    fn contenu(&mut self, seances: &[SeanceTableau], choisie: usize, gestationnel: bool) -> Contenu {
        let s = &seances[choisie];
        let absentes: Result<Courbes, String> = Err(String::new());
        let chemin_courbes = fichier_courbes();
        let courbes = match &chemin_courbes {
            Some(c) => Suivi::obtenir(&mut self.courbes, std::slice::from_ref(c), || {
                if c.exists() {
                    Courbes::lire(c).map_err(|e| format!("Pas de centile : {e}"))
                } else {
                    Err(format!(
                        "Pas de centile : courbes absentes ({}). Les télécharger, depuis le dépôt guioxide : python3 scripts/courbes/bounti.py",
                        c.display()
                    ))
                }
            }),
            None => &absentes,
        };
        let mesures = &self.mesures;
        let place = |s: &SeanceTableau| Seance {
            age: s.age_valeur.filter(|_| gestationnel),
            mesures: mesures.get(&s.chemins.segmentation()),
        };
        let autres: Vec<Seance<'_>> = seances
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != choisie)
            .map(|(_, s)| place(s))
            .collect();
        let courante = place(s);
        let (lignes, manque, avec_courbes) = lignes(&courante, &autres, courbes.as_ref().map_err(String::as_str));
        let fichiers = [s.chemins.qualite(), s.chemins.controle_surfaces(), s.chemins.qc()];
        let utiles = courbes.as_ref().ok().filter(|_| avec_courbes);
        Contenu {
            prefixe: s.chemins.prefixe().to_owned(),
            age_texte: s.age.clone().unwrap_or_else(|| "non renseigné".to_owned()),
            age: courante.age,
            lignes,
            manque,
            source: utiles.map(|c| c.source.clone()),
            ages: utiles.and_then(|c| c.courbes.first()).map(|c| c.ages),
            qualite: Suivi::obtenir(&mut self.qualite, &fichiers, || qualite(&s.chemins)).clone(),
        }
    }

    fn composer_coupes(
        &mut self,
        ui: &Ui,
        chemins: &CheminsSession,
        image: Option<&Arc<Volume>>,
        segmentation: Option<&Arc<Volume>>,
    ) {
        let Some((seg, m)) = segmentation.zip(self.mesures.get(&chemins.segmentation())) else {
            self.coupes = None;
            return;
        };
        let cle = (Arc::as_ptr(seg) as usize, image.map_or(0, |i| Arc::as_ptr(i) as usize));
        if self.coupes.as_ref().is_some_and(|c| c.cle == cle) {
            return;
        }
        let images = coupes(image, seg, &m.table);
        let textures = images
            .iter()
            .map(|i| {
                ui.ctx()
                    .load_texture("fiche_coupe", i.clone(), egui::TextureOptions::LINEAR)
            })
            .collect();
        self.coupes = Some(Coupes { cle, images, textures });
    }

    fn panneau(&mut self, ui: &mut Ui, seance: &SeanceTableau, c: &Contenu, erreurs: &[String]) {
        ui.strong(&c.prefixe);
        ui.label(
            RichText::new(format!("âge déclaré : {}", c.age_texte))
                .small()
                .color(theme::TEXTE_SECONDAIRE),
        );
        ui.add_space(4.0);
        let libre = seance.chemins.est_libre();
        ui.horizontal(|ui| {
            for (nom, est_pdf) in [("exporter en PDF", true), ("en TSV", false)] {
                let bouton = ui
                    .add_enabled(!libre && !c.lignes.is_empty(), egui::Button::new(nom))
                    .on_hover_text("dans derivatives/guioxide/, à côté de la séance")
                    .on_disabled_hover_text("rien à exporter, ou jeu libre (rien n'y est écrit)");
                if bouton.clicked() {
                    let images = self.coupes.as_ref().map_or(&[][..], |c| &c.images);
                    self.export = Some(exporter(&seance.chemins, c, images, est_pdf));
                }
            }
        });
        match &self.export {
            Some(Ok(p)) => {
                let nom = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(RichText::new(format!("écrit : {nom}")).small().color(theme::TERMINE))
                    .on_hover_text(p.display().to_string());
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).small().color(theme::ERREUR));
            }
            None => {}
        }
        theme::titre_section(ui, "Qualité");
        for (nom, constat) in &c.qualite {
            ui.label(RichText::new(*nom).strong());
            let texte = RichText::new(constat.as_deref().unwrap_or(NON_MESURE)).small();
            ui.label(if constat.is_some() {
                texte
            } else {
                texte.italics().color(theme::TEXTE_SECONDAIRE)
            });
        }
        theme::titre_section(ui, "Segmentation");
        match &self.coupes {
            Some(coupes) => {
                let cote = ui.available_width().min(200.0);
                for t in &coupes.textures {
                    ui.image((t.id(), Vec2::splat(cote)));
                }
            }
            None => {
                ui.label(RichText::new(NON_MESURE).italics().color(theme::TEXTE_SECONDAIRE));
            }
        }
        for e in erreurs {
            ui.label(RichText::new(e).small().color(theme::ERREUR));
        }
    }
}

/// Graphiques, tableau et remarques.
fn centre(ui: &mut Ui, c: &Contenu) {
    let avec_courbe: Vec<&Ligne> = c
        .lignes
        .iter()
        .filter(|l| l.courbe.is_some())
        .take(GRAPHIQUES)
        .collect();
    if !avec_courbe.is_empty() {
        theme::titre_section(ui, "Volumes selon l'âge (cm³)");
        let espace = 10.0;
        let l = ((ui.available_width() - 2.0 * espace) / 3.0).max(200.0);
        for rangee in avec_courbe.chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = espace;
                for ligne in rangee {
                    carte(ui, ligne, c.age, [l, 190.0]);
                }
            });
            ui.add_space(4.0);
        }
    }
    ui.columns(2, |colonnes| {
        table(&mut colonnes[0], &c.lignes);
        let ui = &mut colonnes[1];
        theme::titre_section(ui, "À lire avec la fiche");
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            for r in remarques(c) {
                ui.label(r);
            }
            ui.label(RichText::new(RECHERCHE).color(theme::TEXTE_SECONDAIRE));
        });
    });
}

/// Résumé d'une ligne : volume et centile.
fn resume(l: &Ligne) -> String {
    match (l.volume, l.position) {
        (Some(v), Some(p)) => format!("{} cm³ · {} centile", cm3(v), centile(p)),
        (Some(v), None) => format!("{} cm³", cm3(v)),
        (None, _) => NON_MESURE.to_owned(),
    }
}

fn carte(ui: &mut Ui, ligne: &Ligne, age: Option<f64>, taille: [f32; 2]) {
    let (rect, _) = ui.allocate_exact_size(taille.into(), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        10.0,
        theme::SURFACE.linear_multiply(0.6),
        Stroke::new(1.0, theme::BORDURE),
        egui::StrokeKind::Inside,
    );
    let haut = rect.top() + 16.0;
    p.text(
        Pos2::new(rect.left() + 12.0, haut),
        Align2::LEFT_CENTER,
        &ligne.structure,
        FontId::proportional(13.0),
        theme::TEXTE,
    );
    p.text(
        Pos2::new(rect.right() - 12.0, haut),
        Align2::RIGHT_CENTER,
        resume(ligne),
        FontId::proportional(12.0),
        couleur_ecran(teinte(ligne.position)),
    );
    let zone = Rect::from_min_max(rect.min + Vec2::new(8.0, 30.0), rect.max - Vec2::new(8.0, 4.0));
    graphique(
        &mut Ecran(p),
        [zone.left(), zone.top(), zone.width(), zone.height()],
        [32.0, 28.0, 20.0],
        ligne,
        age,
    );
}

fn table(ui: &mut Ui, lignes: &[Ligne]) {
    theme::titre_section(ui, "Toutes les structures");
    egui::Grid::new("fiche_table")
        .num_columns(5)
        .striped(true)
        .spacing([14.0, 5.0])
        .show(ui, |ui| {
            for t in ["Structure", "cm³", "5e à 95e centile", "Centile", "z"] {
                ui.label(RichText::new(t).small().color(theme::TEXTE_SECONDAIRE));
            }
            ui.end_row();
            for l in lignes {
                let couleur = couleur_ecran(teinte(l.position));
                ui.label(&l.structure);
                match l.volume {
                    Some(v) => ui.monospace(cm3(v)),
                    None => ui.label(RichText::new(NON_MESURE).italics().color(theme::TEXTE_SECONDAIRE)),
                };
                let (rect, _) = ui.allocate_exact_size(Vec2::new(130.0, 12.0), Sense::hover());
                if let Some(p) = l.position {
                    let x = |centile: f64| rect.left() + (centile / 100.0) as f32 * rect.width();
                    let y = rect.center().y;
                    let barre = |a, b, d: f32| Rect::from_min_max(Pos2::new(a, y - d), Pos2::new(b, y + d));
                    let peintre = ui.painter();
                    peintre.rect_filled(barre(rect.left(), rect.right(), 3.0), 3.0, theme::BORDURE);
                    let bande = couleur_ecran(Teinte::Bande);
                    peintre.rect_filled(barre(x(5.0), x(95.0), 3.0), 0.0, bande);
                    let m = x(p.centile);
                    peintre.rect_filled(barre(m - 2.0, m + 2.0, 6.0), 2.0, couleur);
                }
                ui.label(RichText::new(l.position.map_or("–".to_owned(), centile)).color(couleur));
                ui.monospace(l.position.map_or("–".to_owned(), |p| nombre(p.z, 1)));
                ui.end_row();
            }
        });
}

/// Coupe un texte en lignes d'au plus `max` points de large.
fn replier(texte: &str, taille: f32, max: f32) -> Vec<String> {
    let mut lignes = vec![String::new()];
    for mot in texte.split_whitespace() {
        let derniere = lignes.last_mut().expect("au moins une ligne");
        let essai = if derniere.is_empty() {
            mot.to_owned()
        } else {
            format!("{derniere} {mot}")
        };
        if derniere.is_empty() || pdf::largeur(&essai, taille) <= max {
            *derniere = essai;
        } else {
            lignes.push(mot.to_owned());
        }
    }
    lignes
}

/// La fiche sur une page A4 en paysage.
fn page(c: &Contenu, images: &[egui::ColorImage]) -> std::io::Result<Vec<u8>> {
    const L: f32 = 842.0;
    const M: f32 = 30.0;
    let mut p = Page::new(L, 595.0);
    p.texte(M, 40.0, 15.0, true, NOIR, &c.prefixe);
    p.texte(M, 54.0, 9.0, false, GRIS, &format!("Âge déclaré : {}", c.age_texte));
    let droite = format!("guioxide {} · fiche par séance", env!("CARGO_PKG_VERSION"));
    p.texte_a_droite(L - M, 40.0, 8.0, GRIS, &droite);
    p.texte_a_droite(L - M, 54.0, 8.0, GRIS, RECHERCHE);

    // Colonne de gauche : coupes, qualité.
    let largeur = 140.0;
    let mut y = 70.0;
    for i in images {
        let rvb = i.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
        p.image([M, y], [largeur; 2], i.size, rvb);
        y += largeur + 4.0;
    }
    if images.is_empty() {
        p.texte(M, y + 8.0, 8.0, false, GRIS, &format!("Segmentation : {NON_MESURE}"));
        y += 12.0;
    }
    y += 10.0;
    for (nom, constat) in &c.qualite {
        let texte = format!("{nom} : {}", constat.as_deref().unwrap_or(NON_MESURE));
        for l in replier(&texte, PETIT, largeur) {
            p.texte(M, y, PETIT, false, NOIR, &l);
            y += 8.0;
        }
    }

    // Graphiques, trois par rangée.
    let gauche = M + largeur + 16.0;
    let (pas, hauteur) = ((L - M - gauche) / 3.0, 128.0);
    let avec_courbe: Vec<&Ligne> = c
        .lignes
        .iter()
        .filter(|l| l.courbe.is_some())
        .take(GRAPHIQUES)
        .collect();
    for (i, l) in avec_courbe.iter().enumerate() {
        let (x, y) = (gauche + (i % 3) as f32 * pas, 70.0 + (i / 3) as f32 * (hauteur + 10.0));
        p.texte(x, y + 8.0, 8.0, true, NOIR, &l.structure);
        let couleur = couleur_papier(teinte(l.position));
        p.texte_a_droite(x + pas - 14.0, y + 18.0, 7.5, couleur, &resume(l));
        graphique(
            &mut Papier(&mut p),
            [x, y + 24.0, pas - 6.0, hauteur - 24.0],
            [22.0, 18.0, 14.0],
            l,
            c.age,
        );
    }

    // Tableau et remarques.
    let mut y = 70.0 + avec_courbe.len().div_ceil(3) as f32 * (hauteur + 10.0) + 14.0;
    let debut = y;
    let colonnes = [gauche, gauche + 185.0, gauche + 235.0, gauche + 270.0];
    p.texte(colonnes[0], y, 7.5, false, GRIS, "Structure");
    for (x, t) in colonnes[1..].iter().zip(["cm³", "centile", "z"]) {
        p.texte_a_droite(*x, y, 7.5, GRIS, t);
    }
    // Une segmentation à nombreuses étiquettes sans courbe : lignes resserrées pour tenir dans la page.
    let interligne = ((585.0 - y - 8.0) / c.lignes.len().max(1) as f32).min(14.0);
    let corps = (interligne * 0.62).min(8.0);
    for l in &c.lignes {
        y += interligne;
        let couleur = couleur_papier(teinte(l.position));
        p.ligne(
            &[[gauche, y - interligne * 0.72], [colonnes[3], y - interligne * 0.72]],
            0.4,
            couleur_papier(Teinte::Grille),
            false,
        );
        p.texte(colonnes[0], y, corps, false, NOIR, &l.structure);
        let volume = l.volume.map_or(NON_MESURE.to_owned(), cm3);
        p.texte_a_droite(colonnes[1], y, corps, NOIR, &volume);
        let (place, z) = l
            .position
            .map_or(("–".to_owned(), "–".to_owned()), |q| (centile(q), nombre(q.z, 1)));
        p.texte_a_droite(colonnes[2], y, corps, couleur, &place);
        p.texte_a_droite(colonnes[3], y, corps, NOIR, &z);
    }
    let (x, mut y) = (colonnes[3] + 24.0, debut);
    for r in remarques(c) {
        for l in replier(&r, 8.0, L - M - x) {
            p.texte(x, y, 8.0, false, NOIR, &l);
            y += 10.5;
        }
        y += 5.0;
    }
    p.finir()
}

/// Écrit `derivatives/guioxide/sub-X/ses-Y/anat/<préfixe>_desc-fiche_{report.pdf,volumes.tsv}`.
fn exporter(
    chemins: &CheminsSession,
    c: &Contenu,
    images: &[egui::ColorImage],
    en_pdf: bool,
) -> Result<PathBuf, String> {
    let dossier = chemins.anat("guioxide");
    std::fs::create_dir_all(&dossier).map_err(|e| format!("{} : {e}", dossier.display()))?;
    let suffixe = if en_pdf { "report.pdf" } else { "volumes.tsv" };
    let chemin = dossier.join(format!("{}_desc-fiche_{suffixe}", chemins.prefixe()));
    let octets = if en_pdf {
        page(c, images).map_err(|e| e.to_string())?
    } else {
        tsv(c).into_bytes()
    };
    std::fs::write(&chemin, octets).map_err(|e| format!("{} : {e}", chemin.display()))?;
    Ok(chemin)
}

#[cfg(test)]
mod tests {
    use super::*;
    use guioxide_data::Etiquette;

    /// Courbes inventées : aucune valeur publiée dans le dépôt.
    fn courbes() -> Courbes {
        let courbe = |nom: &str, a: &str, c: f64| Courbe {
            structure: nom.to_owned(),
            abreviations: vec![a.to_owned()],
            moyenne: [0.0, 2.0, c],
            ecart_type: [0.0, 0.0, 4.0],
            ages: (21.0, 38.0),
        };
        Courbes {
            courbes: vec![courbe("Cortex", "G", -10.0), courbe("Tronc", "T", -40.0)],
            source: "essai".to_owned(),
        }
    }

    fn mesures(abreviations: [&str; 2], volumes: [f64; 2]) -> Mesures {
        let etiquettes = (1..)
            .zip(abreviations)
            .map(|(i, a)| {
                let e = Etiquette {
                    nom: format!("nom {a}"),
                    abreviation: Some(a.to_owned()),
                    couleur: [9; 3],
                };
                (i, e)
            })
            .collect();
        Mesures {
            source: 0,
            table: TableEtiquettes { etiquettes },
            volumes: (1..).zip(volumes).collect(),
        }
    }

    fn contenu(lignes: Vec<Ligne>, manque: Option<String>) -> Contenu {
        Contenu {
            prefixe: "sub-01_ses-02".to_owned(),
            age_texte: "30,0 SA".to_owned(),
            age: Some(30.0),
            lignes,
            manque,
            source: Some("essai".to_owned()),
            ages: Some((21.0, 38.0)),
            qualite: vec![("Surfaces", None)],
        }
    }

    #[test]
    fn centiles_et_autres_seances() {
        let (m, avant) = (mesures(["G", "T"], [58.0, 20.0]), mesures(["G", "T"], [40.0, 12.0]));
        let autre_protocole = mesures(["G", "X"], [99.0, 99.0]);
        let seance = |age, m| Seance { age, mesures: Some(m) };
        let autres = [
            seance(Some(25.0), &avant),
            seance(None, &avant),
            seance(Some(27.0), &autre_protocole),
        ];
        let (l, manque, avec) = lignes(&seance(Some(30.0), &m), &autres, Ok(&courbes()));
        assert!(avec && manque.is_none());
        assert_eq!(l[0].volume, Some(58.0));
        assert_eq!(l[0].position.unwrap().z, 2.0);
        assert_eq!(
            l[0].autres,
            [(25.0, 40.0)],
            "séance sans âge ou autre protocole : absente"
        );
        let c = contenu(l, manque);
        let r = remarques(&c).join("\n");
        assert!(r.contains("Au-dessus du 95e centile : Cortex."), "{r}");
        let t = tsv(&c);
        assert_eq!(
            t.lines().nth(1).unwrap(),
            "Cortex\tG\t30.00\t58.0000\t2.000\t97.72\tessai"
        );
    }

    #[test]
    fn rien_d_invente_quand_il_manque_quelque_chose() {
        let m = mesures(["G", "T"], [58.0, 20.0]);
        let place = |age, mesures| Seance { age, mesures };
        let c = courbes();
        // Pas de segmentation : aucune valeur.
        let (l, manque, _) = lignes(&place(Some(30.0), None), &[], Ok(&c));
        assert!(l.iter().all(|l| l.volume.is_none() && l.position.is_none()));
        assert!(manque.as_deref().unwrap().contains("non mesurés"));
        assert!(tsv(&contenu(l, manque)).contains("Cortex\tG\t30.00\tn/a\tn/a\tn/a\tn/a"));
        // Sans âge, ou hors des âges couverts : volumes sans centile.
        for age in [None, Some(20.0), Some(39.0)] {
            let (l, manque, _) = lignes(&place(age, Some(&m)), &[], Ok(&c));
            assert!(l.iter().all(|l| l.volume.is_some() && l.position.is_none()) && manque.is_some());
        }
        // Autre protocole, ou courbes absentes : volumes par étiquette, sans centile.
        let autre = mesures(["G", "X"], [58.0, 20.0]);
        let (l, manque, avec) = lignes(&place(Some(30.0), Some(&autre)), &[], Ok(&c));
        assert!(!avec && l[1].structure == "nom X" && l[1].position.is_none() && manque.is_some());
        let (l, manque, avec) = lignes(&place(Some(30.0), Some(&m)), &[], Err("absentes"));
        assert!(!avec && l.len() == 2 && l[0].courbe.is_none() && manque.as_deref() == Some("absentes"));
    }

    #[test]
    fn graduations_rondes() {
        for (max, pas) in [(312.0, 100.0), (23.0, 5.0), (4.3, 1.0), (0.33, 0.1), (10.0, 2.0)] {
            assert!((pas_rond(max) - pas).abs() < 1e-9 * pas, "{max} : {}", pas_rond(max));
        }
    }

    #[test]
    fn ecriture_des_centiles() {
        let c = |centile_| {
            centile(Position {
                z: 0.0,
                centile: centile_,
            })
        };
        assert_eq!([c(0.2), c(1.2), c(50.4), c(99.7)], ["< 1er", "1er", "50e", "> 99e"]);
        assert_eq!(
            (cm3(0.123), cm3(42.06), nombre(-0.62, 1)),
            ("0,12".into(), "42,1".into(), "−0,6".into())
        );
        assert_eq!(nombre(-0.04, 1), "0,0");
    }

    #[test]
    fn page_pdf_avec_et_sans_mesure() {
        let m = mesures(["G", "T"], [58.0, 20.0]);
        for mesures in [Some(&m), None] {
            let (l, manque, _) = lignes(
                &Seance {
                    age: Some(30.0),
                    mesures,
                },
                &[],
                Ok(&courbes()),
            );
            let image = egui::ColorImage::filled([4, 4], Color32::RED);
            assert!(page(&contenu(l, manque), &[image]).unwrap().starts_with(b"%PDF-1.4"));
        }
    }
}
