#!/usr/bin/env python3
"""Adaptateur de maquette (temporaire) : écrit au format du contrat 1.2 (docs/donnees.md, section 4 ter) les couches
du tableau Neurosciences que les outils producteurs n'écrivent pas encore, à partir de leurs sorties actuelles.

À supprimer quand surfoxide (courbures principales et directions, déformation longitudinale) et gyroxide (états
tétraédriques de la simulation, E151) les écriront eux-mêmes. Tout est écrit dans une dérivée à part,
`derivatives/adaptateur-maquette/`, jamais dans celles des outils ; guioxide la lit en second recours.

    python adaptateur.py courbures   --derivees D --sujet Bibi
    python adaptateur.py deformation --derivees D --sujet Bibi --de ses-09 --vers ses-10 \\
        --image-de T2_ses09.nii.gz --image-vers T2_ses10.nii.gz
    python adaptateur.py simulation  --derivees D --sujet Bibi --seance ses-10 --hemi R \\
        --fit .../fit/R --run ak

Dépendances : numpy, nibabel, libigl (courbures), SimpleITK (déformation). Aucun calcul n'est lancé ailleurs que sur
la machine qui exécute le script.
"""

import argparse
import base64
import json
import struct
from pathlib import Path

import numpy as np

DERIVEE = "adaptateur-maquette"


def dossier_sortie(derivees: Path, sujet: str, seance: str) -> Path:
    racine = derivees / DERIVEE
    racine.mkdir(parents=True, exist_ok=True)
    description = racine / "dataset_description.json"
    if not description.exists():
        description.write_text(
            json.dumps(
                {
                    "Name": "Adaptateur de maquette guioxide (temporaire)",
                    "BIDSVersion": "1.10.0",
                    "DatasetType": "derivative",
                    "GeneratedBy": [{"Name": "guioxide-adaptateur-maquette", "Version": "0.1"}],
                },
                indent=2,
                ensure_ascii=False,
            )
            + "\n"
        )
    d = racine / f"sub-{sujet}" / seance / "anat"
    d.mkdir(parents=True, exist_ok=True)
    return d


# --------------------------------------------------------------------------------------------------------------------
# Courbures principales et directions (surfoxide, proposé)


def ecrire_gifti(chemin: Path, valeurs: np.ndarray, vecteur: bool, structure: str):
    import nibabel as nib

    intent = "NIFTI_INTENT_VECTOR" if vecteur else "NIFTI_INTENT_SHAPE"
    tableau = nib.gifti.GiftiDataArray(
        valeurs.astype(np.float32),
        intent=intent,
        datatype="NIFTI_TYPE_FLOAT32",
        encoding="GIFTI_ENCODING_B64GZ",
    )
    image = nib.gifti.GiftiImage(darrays=[tableau])
    image.meta = nib.gifti.GiftiMetaData({"AnatomicalStructurePrimary": structure})
    nib.save(image, str(chemin))


def courbures(args):
    import igl
    import nibabel as nib

    base = args.derivees / "surfx-surfaces" / f"sub-{args.sujet}"
    blanches = sorted(base.glob("ses-*/anat/*_hemi-*_white.surf.gii"))
    if not blanches:
        raise SystemExit(f"aucune surface blanche sous {base}")
    for blanche in blanches:
        seance = blanche.parent.parent.name
        hemi = blanche.name.split("_hemi-")[1][0]
        g = nib.load(str(blanche))
        v = g.darrays[0].data.astype(np.float64)
        f = g.darrays[1].data.astype(np.int64)
        # libigl : pd1/pv1 = direction et courbure maximales, pd2/pv2 = minimales ; positives sur une partie convexe
        # avec des faces orientées vers l'extérieur (comme surfx) : même convention que `curv` de surfoxide.
        pd1, pd2, pv1, pv2 = igl.principal_curvature(v, f)[:4]
        sortie = dossier_sortie(args.derivees, args.sujet, seance)
        prefixe = f"sub-{args.sujet}_{seance}_hemi-{hemi}"
        structure = "CortexLeft" if hemi == "L" else "CortexRight"
        ecrire_gifti(sortie / f"{prefixe}_k1.shape.gii", pv1, False, structure)
        ecrire_gifti(sortie / f"{prefixe}_k2.shape.gii", pv2, False, structure)
        ecrire_gifti(sortie / f"{prefixe}_desc-k1_curvdir.shape.gii", pd1, True, structure)
        ecrire_gifti(sortie / f"{prefixe}_desc-k2_curvdir.shape.gii", pd2, True, structure)
        print(f"{seance} {hemi} : {len(v)} sommets, k1 médiane {np.median(pv1):.3f}, k2 médiane {np.median(pv2):.3f} /mm")


# --------------------------------------------------------------------------------------------------------------------
# Déformation longitudinale entre deux séances (surfoxide I4 ou medoxide, proposé)


def deformation(args):
    import SimpleITK as sitk

    f = sitk.ReadImage(str(args.image_vers), sitk.sitkFloat32)
    m = sitk.ReadImage(str(args.image_de), sitk.sitkFloat32)

    def reechantillonner(im, pas=args.pas):
        taille = [int(round(s * o / pas)) for s, o in zip(im.GetSize(), im.GetSpacing())]
        return sitk.Resample(im, taille, sitk.Transform(), sitk.sitkLinear, im.GetOrigin(), (pas,) * 3, im.GetDirection(), 0)

    F = sitk.Normalize(reechantillonner(f))
    M = sitk.Normalize(reechantillonner(m))
    # Affine puis démons difféomorphes (repris de la planche de recalage du 17 déc.).
    R = sitk.ImageRegistrationMethod()
    R.SetMetricAsCorrelation()
    R.SetOptimizerAsRegularStepGradientDescent(1.0, 1e-4, 300)
    R.SetInitialTransform(
        sitk.CenteredTransformInitializer(F, M, sitk.AffineTransform(3), sitk.CenteredTransformInitializerFilter.GEOMETRY)
    )
    R.SetInterpolator(sitk.sitkLinear)
    R.SetShrinkFactorsPerLevel([4, 2, 1])
    R.SetSmoothingSigmasPerLevel([2, 1, 0])
    A = R.Execute(F, M)
    Ma = sitk.Resample(M, F, A, sitk.sitkLinear, 0)
    D = sitk.DiffeomorphicDemonsRegistrationFilter()
    D.SetNumberOfIterations(args.iterations)
    D.SetStandardDeviations(1.5)
    champ = D.Execute(F, sitk.HistogramMatching(Ma, F))
    composee = sitk.CompositeTransform([A, sitk.DisplacementFieldTransform(sitk.Cast(champ, sitk.sitkVectorFloat64))])
    total = sitk.TransformToDisplacementField(
        composee, sitk.sitkVectorFloat64, F.GetSize(), F.GetOrigin(), F.GetSpacing(), F.GetDirection()
    )
    # Le champ est « tiré » (x_départ = x + u(x)) : son jacobien vaut V_départ / V_arrivée, < 1 là où le tissu a
    # grandi. Le contrat veut l'expansion (> 0 : croissance), donc l'opposé de son log.
    det = sitk.DisplacementFieldJacobianDeterminant(total)
    logjac = -sitk.Log(sitk.Cast(sitk.Clamp(det, lowerBound=1e-6), sitk.sitkFloat32))
    # ITK : déplacement en LPS (x_départ = x + u(x)) ; le contrat le veut en RAS : x et y changent de signe. La grille
    # (qform/sform) est déjà écrite en RAS par ITK.
    u = sitk.GetArrayFromImage(total).astype(np.float32)  # [z, y, x, 3]
    u[..., 0] *= -1
    u[..., 1] *= -1
    hors = sitk.GetArrayFromImage(F) < args.seuil_cerveau
    lj = sitk.GetArrayFromImage(logjac)
    lj[hors] = np.nan
    sortie = dossier_sortie(args.derivees, args.sujet, args.vers)
    de, vers = args.de.replace("-", ""), args.vers.replace("-", "")
    prefixe = f"sub-{args.sujet}_{args.vers}_from-{de}_to-{vers}"
    ecrire_nifti_vecteurs(sortie / f"{prefixe}_mode-image_desc-disp_xfm.nii.gz", u, F)
    image_lj = sitk.GetImageFromArray(lj)
    image_lj.CopyInformation(F)
    sitk.WriteImage(image_lj, str(sortie / f"{prefixe}_desc-logjac.nii.gz"))
    norme = np.linalg.norm(u, axis=-1)[~hors]
    print(
        f"{args.de} → {args.vers} : |u| médiane {np.median(norme):.2f} mm, log jac médian {np.nanmedian(lj):.3f} "
        f"(p5 {np.nanpercentile(lj, 5):.3f}, p95 {np.nanpercentile(lj, 95):.3f})"
    )


def ecrire_nifti_vecteurs(chemin: Path, u_zyx3: np.ndarray, reference):
    """Champ [x, y, z, 1, 3] avec la grille de `reference` (image SimpleITK), intent vecteur."""
    import nibabel as nib

    affine = affine_ras(reference)
    donnees = np.transpose(u_zyx3, (2, 1, 0, 3))[:, :, :, np.newaxis, :]
    image = nib.Nifti1Image(donnees, affine)
    image.header.set_intent("vector")
    image.header.set_xyzt_units("mm")
    image.set_qform(affine, code=1)
    image.set_sform(affine, code=1)
    nib.save(image, str(chemin))


def affine_ras(im) -> np.ndarray:
    """Affine voxel → RAS d'une image SimpleITK (LPS)."""
    direction = np.array(im.GetDirection()).reshape(3, 3)
    pas = np.array(im.GetSpacing())
    lps = np.eye(4)
    lps[:3, :3] = direction * pas
    lps[:3, 3] = im.GetOrigin()
    return np.diag([-1.0, -1.0, 1.0, 1.0]) @ lps


# --------------------------------------------------------------------------------------------------------------------
# État tétraédrique de la simulation (gyroxide E151, proposé)


def lire_mesh_gyroxide(chemin: Path):
    """Sommets et tétraèdres (indices à partir de 0) du format texte de gyroxide (`mesh.mesh` de l'ajustement) :
    nombre de nœuds puis une ligne `x y z` par nœud, nombre de tétraèdres puis une ligne `étiquette a b c d` (indices
    à partir de 1) ; la suite (triangles de surface) est ignorée."""
    lignes = chemin.read_text().split("\n")
    n = int(lignes[0])
    sommets = np.loadtxt(lignes[1 : 1 + n], dtype=np.float64)
    m = int(lignes[1 + n])
    tetras = np.loadtxt(lignes[2 + n : 2 + n + m], dtype=np.int64)[:, 1:5] - 1
    return sommets, tetras


def vers_mm(x: np.ndarray, cog, d) -> np.ndarray:
    """Repère normalisé de gyroxide (`mesh.json` : x'=-(y-cy)/d, y'=(x-cx)/d, z'=-(z-cz)/d) → mm RAS."""
    cx, cy, cz = cog
    return np.stack([cx + x[:, 1] * d, cy - x[:, 0] * d, cz - x[:, 2] * d], axis=1)


def bloc_base64(tableau: np.ndarray) -> str:
    octets = np.ascontiguousarray(tableau).tobytes()
    return base64.b64encode(struct.pack("<I", len(octets)) + octets).decode()


def ecrire_vtu(chemin: Path, sommets, tetras, champs_noeuds: dict, champs_tetras: dict):
    """`.vtu` binaire en ligne (base64, en-tête UInt32, sans compression) : lisible par guioxide et par VTK."""

    def tableau(nom, t, type_vtk):
        t = np.asarray(t)
        composantes = 1 if t.ndim == 1 else t.shape[1]
        return (
            f'<DataArray type="{type_vtk}" Name="{nom}" NumberOfComponents="{composantes}" format="binary">'
            f"{bloc_base64(t)}</DataArray>\n"
        )

    n, m = len(sommets), len(tetras)
    texte = [
        '<?xml version="1.0"?>\n<VTKFile type="UnstructuredGrid" version="1.0" byte_order="LittleEndian" header_type="UInt32">\n',
        f'<UnstructuredGrid><Piece NumberOfPoints="{n}" NumberOfCells="{m}">\n<PointData>\n',
    ]
    texte += [tableau(k, np.asarray(v, np.float32), "Float32") for k, v in champs_noeuds.items()]
    texte.append("</PointData>\n<CellData>\n")
    texte += [tableau(k, np.asarray(v, np.float32), "Float32") for k, v in champs_tetras.items()]
    texte.append("</CellData>\n<Points>\n")
    texte.append(tableau("Points", np.asarray(sommets, np.float32), "Float32"))
    texte.append("</Points>\n<Cells>\n")
    texte.append(tableau("connectivity", np.asarray(tetras, np.int64).ravel(), "Int64"))
    texte.append(tableau("offsets", np.arange(4, 4 * m + 1, 4, dtype=np.int64), "Int64"))
    texte.append(tableau("types", np.full(m, 10, np.uint8), "UInt8"))
    texte.append("</Cells>\n</Piece></UnstructuredGrid>\n</VTKFile>\n")
    chemin.write_text("".join(texte))


def simulation(args):
    meta = json.loads((args.fit / "mesh.json").read_text())
    cog, d = meta["cog_mm"], meta["maxd_mm"]
    repos, tetras = lire_mesh_gyroxide(args.fit / "mesh.mesh")
    dossier = args.fit / args.run / args.seance / "stress"
    deforme = np.load(dossier / "x_stress.npy")
    contrainte = np.load(dossier / "stress.npy").reshape(len(tetras), -1)
    if contrainte.shape[1] != 9:
        raise SystemExit(f"stress.npy : 9 composantes par tétraèdre attendues, {contrainte.shape[1]} lues")
    x0, x1 = vers_mm(repos, cog, d), vers_mm(deforme, cog, d)

    def volumes(x):
        a, b, c, e = (x[tetras[:, k]] for k in range(4))
        return np.einsum("ij,ij->i", np.cross(b - a, c - a), e - a) / 6.0

    # Rapport des volumes (det F) : insensible au changement de repère, qui est une symétrie.
    jac = volumes(x1) / volumes(x0)
    sortie = dossier_sortie(args.derivees, args.sujet, args.seance) / f"run-{args.run}"
    sortie.mkdir(exist_ok=True)
    pas = args.pas_simulation
    chemin = sortie / f"sub-{args.sujet}_{args.seance}_hemi-{args.hemi}_desc-sim_step-{pas}_tet.vtu"
    ecrire_vtu(
        chemin,
        x1,
        tetras,
        {"displacement": x1 - x0},
        {"stress": contrainte, "jacobian": jac},
    )
    print(f"{chemin.name} : {len(x1)} nœuds, {len(tetras)} tétraèdres, |u| médiane {np.median(np.linalg.norm(x1 - x0, axis=1)):.2f} mm")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    s = p.add_subparsers(dest="commande", required=True)
    for nom in ["courbures", "deformation", "simulation"]:
        q = s.add_parser(nom)
        q.add_argument("--derivees", type=Path, required=True, help="dossier derivatives/ du jeu")
        q.add_argument("--sujet", required=True, help="sujet sans sub- (Bibi)")
    q = s.choices["deformation"]
    q.add_argument("--de", required=True, help="séance de départ (ses-09)")
    q.add_argument("--vers", required=True, help="séance d'arrivée (ses-10) : grille du champ")
    q.add_argument("--image-de", type=Path, required=True)
    q.add_argument("--image-vers", type=Path, required=True)
    q.add_argument("--pas", type=float, default=1.0, help="pas de la grille (mm)")
    q.add_argument("--iterations", type=int, default=80)
    q.add_argument("--seuil-cerveau", type=float, default=0.2, help="intensité normalisée sous laquelle log jac = NaN")
    q = s.choices["simulation"]
    q.add_argument("--seance", required=True)
    q.add_argument("--hemi", required=True, choices=["L", "R"])
    q.add_argument("--fit", type=Path, required=True, help="dossier d'ajustement gyroxide (mesh.mesh, mesh.json)")
    q.add_argument("--run", required=True, help="sous-dossier du run (ak)")
    q.add_argument("--pas-simulation", type=int, default=0, help="numéro du pas écrit dans le nom")
    args = p.parse_args()
    {"courbures": courbures, "deformation": deformation, "simulation": simulation}[args.commande](args)


if __name__ == "__main__":
    main()
