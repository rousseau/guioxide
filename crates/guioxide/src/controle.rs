//! Contrôle qualité des maillages d'une séance, pour le tableau (E163) : indicateurs comparés aux seuils du profil,
//! éléments hors seuil (les pires d'abord, cliquables), histogrammes, et constat proposé dans la note de l'avis.
//!
//! Les calculs sont ceux de [`guioxide_data::qualite`] ; rien n'est écrit, sauf l'avis de l'opérateur (`desc-qc.json`
//! et `qc.tsv`, par le panneau de validation commun).

use egui::{Color32, RichText, Ui, Vec2};
use guioxide_data::qualite::{angles_minimaux, caracteristique_euler, centre, distances_plus_proches};
use guioxide_data::{Maillage, MaillageVolumique};
use guioxide_profil::SeuilsControle;
use guioxide_view::theme;

/// Nombre d'éléments hors seuil listés par indicateur.
const LISTES: usize = 12;

/// Ce que contrôle un indicateur : les surfaces (étape Surfaces) ou le maillage volumique (étape Simulation).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Famille {
    Surfaces,
    Volume,
}

/// Un élément hors seuil : libellé (« triangle 43618 : 0,45° ») et position dans le monde.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub libelle: String,
    pub position: [f32; 3],
}

/// Distribution d'un indicateur, pour l'histogramme : valeurs, domaine affiché, seuil.
#[derive(Clone, Debug, PartialEq)]
pub struct Distribution {
    pub valeurs: Vec<f32>,
    pub domaine: (f32, f32),
    pub seuil: f32,
}

/// Un indicateur d'un maillage, jugé par rapport à son seuil.
#[derive(Clone, Debug, PartialEq)]
pub struct Mesure {
    /// Maillage contrôlé (« piale G », « tétraèdres D »).
    pub objet: String,
    /// Indicateur et valeur, en clair (« 2,66 % d'angles < 15° »).
    pub texte: String,
    /// Seuil, en clair (« ≤ 0,5 % »).
    pub seuil: String,
    pub ok: bool,
    pub famille: Famille,
    /// Éléments hors seuil, les pires d'abord (au plus [`LISTES`]) ; `total` : leur nombre.
    pub elements: Vec<Element>,
    pub total: usize,
    pub distribution: Option<Distribution>,
}

/// Nombre décimal à la française.
pub fn decimal(x: f64, chiffres: usize) -> String {
    format!("{x:.chiffres$}").replace('.', ",")
}

/// Entier à la française, les milliers séparés par une espace insécable (193 085).
pub fn entier(n: usize) -> String {
    let chiffres = n.to_string();
    let mut texte = String::new();
    for (i, c) in chiffres.chars().enumerate() {
        if i > 0 && (chiffres.len() - i).is_multiple_of(3) {
            texte.push('\u{A0}');
        }
        texte.push(c);
    }
    texte
}

fn pourcent(n: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        100.0 * n as f64 / total as f64
    }
}

/// Indices des valeurs sous `seuil` (ou ≤ si `inclus`), de la plus petite à la plus grande.
fn sous_le_seuil(valeurs: &[f32], seuil: f32, inclus: bool) -> Vec<usize> {
    let mut k: Vec<usize> = (0..valeurs.len())
        .filter(|&i| {
            if inclus {
                valeurs[i] <= seuil
            } else {
                valeurs[i] < seuil
            }
        })
        .collect();
    k.sort_by(|&a, &b| valeurs[a].total_cmp(&valeurs[b]));
    k
}

/// Indicateurs d'une surface : topologie, triangles aplatis ; avec la blanche du même hémisphère (pour une piale),
/// contacts piale–blanche.
pub fn mesurer_surface(objet: &str, m: &Maillage, blanche: Option<&Maillage>, s: &SeuilsControle) -> Vec<Mesure> {
    let mut mesures = Vec::new();
    let chi = caracteristique_euler(m);
    mesures.push(Mesure {
        objet: objet.to_owned(),
        texte: format!(
            "χ = {chi} ({} sommets, {} triangles)",
            entier(m.sommets.len()),
            entier(m.faces.len())
        ),
        seuil: format!("= {}", s.euler),
        ok: chi == s.euler,
        famille: Famille::Surfaces,
        elements: Vec::new(),
        total: 0,
        distribution: None,
    });
    let angles = angles_minimaux(m);
    let faibles = sous_le_seuil(&angles, s.angle_min_deg, false);
    let part = pourcent(faibles.len(), angles.len());
    mesures.push(Mesure {
        objet: objet.to_owned(),
        texte: format!(
            "{} % d'angles < {}°",
            decimal(part, 2),
            decimal(f64::from(s.angle_min_deg), 0)
        ),
        seuil: format!("≤ {} %", decimal(f64::from(s.angles_faibles_max_pct), 1)),
        ok: part <= f64::from(s.angles_faibles_max_pct),
        famille: Famille::Surfaces,
        elements: faibles
            .iter()
            .take(LISTES)
            .map(|&f| Element {
                libelle: format!("triangle {f} : {}°", decimal(f64::from(angles[f]), 2)),
                position: centre(&m.sommets, m.faces[f]),
            })
            .collect(),
        total: faibles.len(),
        distribution: Some(Distribution {
            valeurs: angles,
            domaine: (0.0, 60.0),
            seuil: s.angle_min_deg,
        }),
    });
    if let Some(b) = blanche {
        let d = distances_plus_proches(&m.sommets, &b.sommets);
        let contacts = sous_le_seuil(&d, s.distance_min_mm, false);
        let part = pourcent(contacts.len(), d.len());
        mesures.push(Mesure {
            objet: objet.to_owned(),
            texte: format!(
                "{} % de sommets à moins de {} mm de la blanche",
                decimal(part, 2),
                decimal(f64::from(s.distance_min_mm), 1)
            ),
            seuil: format!("≤ {} %", decimal(f64::from(s.contacts_max_pct), 1)),
            ok: part <= f64::from(s.contacts_max_pct),
            famille: Famille::Surfaces,
            elements: contacts
                .iter()
                .take(LISTES)
                .map(|&v| Element {
                    libelle: format!("sommet {v} : {} mm", decimal(f64::from(d[v]), 2)),
                    position: m.sommets[v],
                })
                .collect(),
            total: contacts.len(),
            distribution: Some(Distribution {
                valeurs: d,
                domaine: (0.0, 2.0),
                seuil: s.distance_min_mm,
            }),
        });
    }
    mesures
}

/// Indicateurs d'un maillage tétraédrique, à partir de ses jacobiens normalisés (calculés une fois par l'appelant).
pub fn mesurer_tetras(objet: &str, m: &MaillageVolumique, jacobiens: &[f32], s: &SeuilsControle) -> Vec<Mesure> {
    let element = |t: usize| Element {
        libelle: format!("tétraèdre {t} : {}", decimal(f64::from(jacobiens[t]), 3)),
        position: centre(&m.sommets, m.tetras[t]),
    };
    let retournes = sous_le_seuil(jacobiens, 0.0, true);
    let faibles = sous_le_seuil(jacobiens, s.jacobien_min, false);
    let part = pourcent(faibles.len(), jacobiens.len());
    vec![
        Mesure {
            objet: objet.to_owned(),
            texte: format!(
                "{} retourné(s) sur {} tétraèdres",
                entier(retournes.len()),
                entier(jacobiens.len())
            ),
            seuil: format!("≤ {}", s.tetras_retournes_max),
            ok: retournes.len() <= s.tetras_retournes_max,
            famille: Famille::Volume,
            elements: retournes.iter().take(LISTES).map(|&t| element(t)).collect(),
            total: retournes.len(),
            distribution: None,
        },
        Mesure {
            objet: objet.to_owned(),
            texte: format!(
                "{} % de jacobiens normalisés < {}",
                decimal(part, 2),
                decimal(f64::from(s.jacobien_min), 2)
            ),
            seuil: format!("≤ {} %", decimal(f64::from(s.jacobiens_faibles_max_pct), 1)),
            ok: part <= f64::from(s.jacobiens_faibles_max_pct),
            famille: Famille::Volume,
            elements: faibles.iter().take(LISTES).map(|&t| element(t)).collect(),
            total: faibles.len(),
            distribution: Some(Distribution {
                valeurs: jacobiens.to_vec(),
                domaine: (-0.1, 1.0),
                seuil: s.jacobien_min,
            }),
        },
    ]
}

/// Constat proposé dans la note de l'avis : les indicateurs hors seuil d'une famille (vide si tout passe).
pub fn constat(mesures: &[Mesure], famille: Famille) -> String {
    let hors: Vec<String> = mesures
        .iter()
        .filter(|m| m.famille == famille && !m.ok)
        .map(|m| format!("{} : {} (seuil {})", m.objet, m.texte, m.seuil))
        .collect();
    if hors.is_empty() {
        String::new()
    } else {
        format!("Contrôle automatique hors seuil. {}.", hors.join(" ; "))
    }
}

/// Histogramme d'une distribution, avec le seuil en trait vertical.
pub fn histogramme(ui: &mut Ui, d: &Distribution) {
    const CLASSES: usize = 40;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(260.0), 46.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, theme::FOND);
    let (bas, haut) = d.domaine;
    let largeur = (haut - bas) / CLASSES as f32;
    let mut comptes = [0usize; CLASSES];
    for &v in &d.valeurs {
        if v.is_finite() {
            let k = (((v - bas) / largeur).floor().max(0.0) as usize).min(CLASSES - 1);
            comptes[k] += 1;
        }
    }
    let max = comptes.iter().copied().max().unwrap_or(1).max(1) as f32;
    for (k, &n) in comptes.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let x0 = rect.left() + rect.width() * k as f32 / CLASSES as f32;
        let x1 = rect.left() + rect.width() * (k + 1) as f32 / CLASSES as f32;
        // Racine : les petites classes (les éléments hors seuil) restent visibles à côté du mode.
        let h = (rect.height() - 4.0) * (n as f32 / max).sqrt();
        let sous = bas + largeur * (k as f32 + 0.5) < d.seuil;
        let couleur = if sous { theme::ERREUR } else { theme::TEXTE_SECONDAIRE };
        painter.rect_filled(
            egui::Rect::from_min_max(egui::pos2(x0, rect.bottom() - h), egui::pos2(x1 - 0.5, rect.bottom())),
            0.0,
            couleur,
        );
    }
    let xs = rect.left() + rect.width() * ((d.seuil - bas) / (haut - bas)).clamp(0.0, 1.0);
    painter.line_segment(
        [egui::pos2(xs, rect.top()), egui::pos2(xs, rect.bottom())],
        egui::Stroke::new(1.0, theme::ACCENT),
    );
    painter.text(
        rect.left_top() + Vec2::new(3.0, 1.0),
        egui::Align2::LEFT_TOP,
        guioxide_view::vue3d::format_valeur(bas),
        egui::FontId::proportional(9.0),
        theme::TEXTE_SECONDAIRE,
    );
    painter.text(
        rect.right_top() + Vec2::new(-3.0, 1.0),
        egui::Align2::RIGHT_TOP,
        guioxide_view::vue3d::format_valeur(haut),
        egui::FontId::proportional(9.0),
        theme::TEXTE_SECONDAIRE,
    );
}

/// Liste des indicateurs ; renvoie la position de l'élément cliqué, s'il y en a un.
pub fn liste(ui: &mut Ui, mesures: &[Mesure]) -> Option<[f32; 3]> {
    let mut clique = None;
    for (i, m) in mesures.iter().enumerate() {
        let (signe, couleur): (&str, Color32) = if m.ok {
            ("✓", theme::TERMINE)
        } else {
            ("⚠", theme::ERREUR)
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(signe).color(couleur));
            ui.label(RichText::new(&m.objet).strong());
            ui.label(&m.texte);
            ui.label(
                RichText::new(format!("(seuil {})", m.seuil))
                    .small()
                    .color(theme::TEXTE_SECONDAIRE),
            );
        });
        if let Some(d) = &m.distribution {
            histogramme(ui, d);
        }
        if !m.elements.is_empty() {
            let titre = if m.total > m.elements.len() {
                format!(
                    "{} élément(s) hors seuil, les {} pires",
                    entier(m.total),
                    m.elements.len()
                )
            } else {
                format!("{} élément(s) hors seuil", entier(m.total))
            };
            egui::CollapsingHeader::new(RichText::new(titre).small())
                .id_salt(("controle_elements", i, &m.objet, &m.texte))
                .default_open(!m.ok)
                .show(ui, |ui| {
                    for e in &m.elements {
                        if ui
                            .add(egui::Label::new(RichText::new(&e.libelle).small()).sense(egui::Sense::click()))
                            .on_hover_text("montrer dans les vues : curseur et caméra sur l'élément")
                            .clicked()
                        {
                            clique = Some(e.position);
                        }
                    }
                });
        }
        ui.add_space(4.0);
    }
    clique
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetraedre() -> Maillage {
        Maillage {
            sommets: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            faces: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
            ..Maillage::default()
        }
    }

    #[test]
    fn surface_jugee_par_les_seuils_du_profil() {
        let s = SeuilsControle::default();
        let m = mesurer_surface("piale G", &tetraedre(), None, &s);
        assert_eq!(m.len(), 2, "sans blanche : pas de contacts");
        assert!(m[0].ok, "χ = 2");
        assert!(m[1].ok, "angles ≥ 45°");
        let exigeant = SeuilsControle {
            angle_min_deg: 50.0,
            euler: 0,
            ..s.clone()
        };
        let m = mesurer_surface("piale G", &tetraedre(), Some(&tetraedre()), &exigeant);
        assert!(!m[0].ok && !m[1].ok);
        assert_eq!(m[1].total, 3, "trois triangles à 45°");
        assert_eq!(m[1].texte, "75,00 % d'angles < 50°");
        assert_eq!(m[1].elements[0].position, [1.0 / 3.0, 1.0 / 3.0, 0.0]);
        assert_eq!(m[2].total, 4, "surfaces confondues : tous les sommets en contact");
        let texte = constat(&m, Famille::Surfaces);
        assert!(
            texte.starts_with("Contrôle automatique hors seuil. piale G : χ = 2"),
            "{texte}"
        );
        assert!(constat(&m, Famille::Volume).is_empty());
    }

    #[test]
    fn entiers_a_la_francaise() {
        assert_eq!(entier(7), "7");
        assert_eq!(entier(193_085), "193\u{A0}085");
        assert_eq!(entier(1_000_000), "1\u{A0}000\u{A0}000");
    }

    #[test]
    fn tetraedres_retournes_listes() {
        let m = MaillageVolumique {
            sommets: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            tetras: vec![[0, 1, 2, 3]; 3],
            champs_noeuds: Vec::new(),
            champs_tetras: Vec::new(),
        };
        let j = [0.7, -0.01, 0.1];
        let s = SeuilsControle::default();
        let mesures = mesurer_tetras("tétraèdres D", &m, &j, &s);
        assert!(!mesures[0].ok);
        assert_eq!(mesures[0].total, 1);
        assert_eq!(mesures[0].elements[0].libelle, "tétraèdre 1 : -0,010");
        assert_eq!(mesures[1].total, 2, "le retourné et l'aplati, le pire d'abord");
        assert_eq!(mesures[1].elements[0].libelle, "tétraèdre 1 : -0,010");
        assert!(constat(&mesures, Famille::Volume).contains("1 retourné(s) sur 3 tétraèdres (seuil ≤ 0)"));
    }
}
