//! Lecture de fichiers (volumes, surfaces, champs) sur des fils d'arrière-plan, avec un cache évincé par taille (le
//! moins récemment demandé d'abord).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::SystemTime;

use crate::{
    ChampVectoriel, Maillage, MaillageVolumique, Puits, VolumeLu, lire_champ, lire_champ_vectoriel, lire_puits,
    lire_surface, lire_vecteurs, lire_volume, lire_vtu,
};

/// État d'un fichier demandé.
#[derive(Debug)]
pub enum Etat<T> {
    EnCours,
    Pret(Arc<T>),
    Erreur(String),
}

/// Une entrée du cache, avec la date de modification du fichier quand sa lecture a été lancée : un fichier réécrit
/// au même chemin (calcul relancé, essai promu) est relu.
enum Entree<T> {
    EnCours(Option<SystemTime>),
    Pret {
        valeur: Arc<T>,
        demande: u64,
        modifie: Option<SystemTime>,
    },
    Erreur(String, Option<SystemTime>),
}

fn date_modification(chemin: &Path) -> Option<SystemTime> {
    std::fs::metadata(chemin).and_then(|m| m.modified()).ok()
}

type Message<T> = (PathBuf, Result<T, String>);
type Reveil = Arc<dyn Fn() + Send + Sync>;

pub struct Chargeur<T> {
    limite: usize,
    lire: fn(&Path) -> Result<T, String>,
    taille: fn(&T) -> usize,
    entrees: HashMap<PathBuf, Entree<T>>,
    horloge: u64,
    emetteur: mpsc::Sender<Message<T>>,
    recepteur: mpsc::Receiver<Message<T>>,
    /// Appelé à la fin de chaque lecture : l'interface se redessine.
    reveil: Reveil,
}

impl Chargeur<VolumeLu> {
    /// Volumes NIfTI ; `limite` : taille du cache, en octets de voxels.
    pub fn volumes(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        Chargeur::new(
            |c| lire_volume(c).map_err(|e| e.to_string()),
            |v| v.volume.octets(),
            limite,
            reveil,
        )
    }
}

impl Chargeur<Maillage> {
    /// Surfaces GIfTI ; `limite` en octets de sommets et de faces.
    pub fn surfaces(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        let taille = |m: &Maillage| (m.sommets.len() + m.faces.len()) * 12;
        Chargeur::new(|c| lire_surface(c).map_err(|e| e.to_string()), taille, limite, reveil)
    }
}

impl Chargeur<Vec<f32>> {
    /// Champs par sommet GIfTI (`.shape.gii`) ; `limite` en octets.
    pub fn champs(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        Chargeur::new(
            |c| lire_champ(c).map_err(|e| e.to_string()),
            |v| v.len() * 4,
            limite,
            reveil,
        )
    }
}

impl Chargeur<Puits> {
    /// Puits sulcaux (`_pits.shape.gii`) ; `limite` en octets.
    pub fn puits(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        Chargeur::new(
            |c| lire_puits(c).map_err(|e| e.to_string()),
            |p| (p.sommets.len() + p.bassins.len()) * 4,
            limite,
            reveil,
        )
    }
}

impl Chargeur<Vec<[f32; 3]>> {
    /// Champs de vecteurs par sommet GIfTI (`N × 3`) ; `limite` en octets.
    pub fn vecteurs(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        Chargeur::new(
            |c| lire_vecteurs(c).map_err(|e| e.to_string()),
            |v| v.len() * 12,
            limite,
            reveil,
        )
    }
}

impl Chargeur<ChampVectoriel> {
    /// Champs de vecteurs NIfTI (déplacements) ; `limite` en octets.
    pub fn champs_vectoriels(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        Chargeur::new(
            |c| lire_champ_vectoriel(c).map_err(|e| e.to_string()),
            |v| v.valeurs.len() * 4,
            limite,
            reveil,
        )
    }
}

impl Chargeur<MaillageVolumique> {
    /// Maillages tétraédriques `.vtu` ; `limite` en octets.
    pub fn volumiques(limite: usize, reveil: impl Fn() + Send + Sync + 'static) -> Self {
        let taille = |m: &MaillageVolumique| {
            m.sommets.len() * 12
                + m.tetras.len() * 16
                + m.champs_noeuds
                    .iter()
                    .chain(&m.champs_tetras)
                    .map(|c| c.valeurs.len() * 4)
                    .sum::<usize>()
        };
        Chargeur::new(|c| lire_vtu(c).map_err(|e| e.to_string()), taille, limite, reveil)
    }
}

impl<T: Send + Sync + 'static> Chargeur<T> {
    /// `lire` lit un fichier sur un fil d'arrière-plan ; `taille` en donne l'encombrement (octets) pour le cache.
    pub fn new(
        lire: fn(&Path) -> Result<T, String>,
        taille: fn(&T) -> usize,
        limite: usize,
        reveil: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (emetteur, recepteur) = mpsc::channel();
        let reveil: Reveil = Arc::new(reveil);
        Chargeur {
            limite,
            lire,
            taille,
            entrees: HashMap::new(),
            horloge: 0,
            emetteur,
            recepteur,
            reveil,
        }
    }

    /// État de `chemin` ; lance la lecture s'il n'a jamais été demandé (ou s'il a été évincé).
    pub fn demander(&mut self, chemin: &Path) -> Etat<T> {
        self.recevoir();
        self.horloge += 1;
        let horloge = self.horloge;
        let modifie = date_modification(chemin);
        let perime = match self.entrees.get(chemin) {
            Some(Entree::Pret { modifie: m, .. } | Entree::Erreur(_, m)) => *m != modifie,
            _ => false,
        };
        if perime {
            self.entrees.remove(chemin);
        }
        match self.entrees.get_mut(chemin) {
            Some(Entree::EnCours(_)) => Etat::EnCours,
            Some(Entree::Pret { valeur, demande, .. }) => {
                *demande = horloge;
                Etat::Pret(valeur.clone())
            }
            Some(Entree::Erreur(e, _)) => Etat::Erreur(e.clone()),
            None => {
                self.entrees.insert(chemin.to_path_buf(), Entree::EnCours(modifie));
                let (emetteur, reveil, lire) = (self.emetteur.clone(), self.reveil.clone(), self.lire);
                let chemin = chemin.to_path_buf();
                std::thread::spawn(move || {
                    let lu = lire(&chemin);
                    let _ = emetteur.send((chemin, lu));
                    reveil();
                });
                Etat::EnCours
            }
        }
    }

    /// Oublie une erreur ou une valeur, pour relire le fichier à la prochaine demande.
    pub fn oublier(&mut self, chemin: &Path) {
        if !matches!(self.entrees.get(chemin), Some(Entree::EnCours(_))) {
            self.entrees.remove(chemin);
        }
    }

    /// Octets en cache.
    pub fn occupation(&self) -> usize {
        let taille = self.taille;
        self.entrees
            .values()
            .map(|e| {
                if let Entree::Pret { valeur, .. } = e {
                    taille(valeur)
                } else {
                    0
                }
            })
            .sum()
    }

    fn recevoir(&mut self) {
        while let Ok((chemin, lu)) = self.recepteur.try_recv() {
            let modifie = match self.entrees.get(&chemin) {
                Some(Entree::EnCours(m)) => *m,
                _ => None,
            };
            let entree = match lu {
                Ok(v) => Entree::Pret {
                    valeur: Arc::new(v),
                    demande: self.horloge,
                    modifie,
                },
                Err(e) => Entree::Erreur(e, modifie),
            };
            self.entrees.insert(chemin.clone(), entree);
            self.evincer(&chemin);
        }
    }

    /// Évince les valeurs les moins récemment demandées tant que la limite est dépassée, sauf `garde`.
    fn evincer(&mut self, garde: &Path) {
        while self.occupation() > self.limite {
            let ancien = self
                .entrees
                .iter()
                .filter_map(|(c, e)| match e {
                    Entree::Pret { demande, .. } if c != garde => Some((*demande, c.clone())),
                    _ => None,
                })
                .min();
            match ancien {
                Some((_, c)) => self.entrees.remove(&c),
                None => break,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attendre(c: &mut Chargeur<String>, chemin: &Path) -> String {
        for _ in 0..200 {
            if let Etat::Pret(v) = c.demander(chemin) {
                return (*v).clone();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("lecture trop longue");
    }

    #[test]
    fn fichier_reecrit_relu() {
        let t = tempfile::tempdir().unwrap();
        let chemin = t.path().join("f.txt");
        std::fs::write(&chemin, "avant").unwrap();
        let mut c: Chargeur<String> = Chargeur::new(
            |p| std::fs::read_to_string(p).map_err(|e| e.to_string()),
            String::len,
            1 << 20,
            || {},
        );
        assert_eq!(attendre(&mut c, &chemin), "avant");
        // Même chemin, autre contenu, autre date : relu.
        std::fs::write(&chemin, "après").unwrap();
        let f = std::fs::File::options().write(true).open(&chemin).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
            .unwrap();
        assert_eq!(attendre(&mut c, &chemin), "après");
    }
}
