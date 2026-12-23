"""Belle image d'une scène exportée par guioxide (onglet Esquisses, « exporter la scène (.glb) »).

    blender --background --python rendu_glb.py -- scene.glb image.png [--tour N] [--taille 1920x1080]
            [--echantillons 64] [--moteur eevee|cycles] [--vue laterale|mediale|dorsale]

Grammaire des visualisations SIAM : fond sombre, couleurs de guioxide (couleur par sommet), matériaux en verre pour
les objets exportés translucides (alphaMode BLEND), éclairage à trois points, caméra cadrée sur la scène. Avec
`--tour N`, N images en orbite autour de la scène (image_0001.png…), à assembler en vidéo (ffmpeg).

Le glTF de guioxide est en mètres, y vers le haut ; Blender l'importe en z vers le haut (RAS d'origine).
Testé avec Blender 4.0.
"""

import argparse
import math
import sys
from pathlib import Path

import bpy
from mathutils import Vector


def options():
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    p = argparse.ArgumentParser(prog="rendu_glb.py")
    p.add_argument("scene", type=Path)
    p.add_argument("image", type=Path)
    p.add_argument("--tour", type=int, default=0, help="nombre d'images d'une orbite (0 : une seule image)")
    p.add_argument("--taille", default="1920x1080")
    p.add_argument("--echantillons", type=int, default=64)
    p.add_argument("--moteur", choices=["cycles", "eevee"], default="eevee", help="eevee : rapide, verre net ; cycles : lancer de rayons")
    p.add_argument("--vue", choices=["laterale", "mediale", "dorsale"], default="laterale")
    return p.parse_args(argv)


def vider():
    bpy.ops.wm.read_factory_settings(use_empty=True)


def materiaux():
    """Couleur par sommet dans chaque matériau ; le verre devient transmissif et légèrement rugueux."""
    for m in bpy.data.materials:
        if not m.use_nodes:
            continue
        arbre = m.node_tree
        bsdf = next((n for n in arbre.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if bsdf is None:
            continue
        attribut = arbre.nodes.new("ShaderNodeVertexColor")
        attribut.layer_name = next(iter(sorted(_couleurs())), "")
        arbre.links.new(attribut.outputs["Color"], bsdf.inputs["Base Color"])
        alpha = bsdf.inputs["Alpha"].default_value
        verre = m.name.startswith("verre") or alpha < 1.0
        if verre:
            bsdf.inputs["Transmission Weight"].default_value = 0.9
            bsdf.inputs["Roughness"].default_value = 0.08
            bsdf.inputs["IOR"].default_value = 1.2
            bsdf.inputs["Alpha"].default_value = max(alpha, 0.25)
            m.blend_method = "BLEND"
        else:
            bsdf.inputs["Roughness"].default_value = 0.55
            bsdf.inputs["Coat Weight"].default_value = 0.15


def _couleurs():
    noms = set()
    for o in bpy.data.objects:
        if o.type == "MESH":
            noms.update(a.name for a in o.data.color_attributes)
    return noms


def boite():
    coins = [o.matrix_world @ Vector(c) for o in bpy.data.objects if o.type == "MESH" for c in o.bound_box]
    bas = Vector((min(c[i] for c in coins) for i in range(3)))
    haut = Vector((max(c[i] for c in coins) for i in range(3)))
    return (bas + haut) / 2, (haut - bas).length


def monde():
    w = bpy.data.worlds.new("fond")
    w.use_nodes = True
    fond = w.node_tree.nodes["Background"]
    fond.inputs["Color"].default_value = (0.003, 0.003, 0.004, 1.0)
    fond.inputs["Strength"].default_value = 1.0
    bpy.context.scene.world = w


def lumieres(centre, rayon):
    for nom, direction, energie in [
        ("principale", Vector((-1.0, -0.6, 0.8)), 6.0),
        ("remplissage", Vector((1.0, -0.8, 0.2)), 2.0),
        ("contre", Vector((0.2, 1.0, 0.6)), 4.0),
    ]:
        d = bpy.data.lights.new(nom, "AREA")
        d.energy = energie * (rayon * 2.0) ** 2 * 5
        d.size = rayon
        o = bpy.data.objects.new(nom, d)
        o.location = centre + direction.normalized() * rayon * 2.5
        o.rotation_euler = (centre - o.location).to_track_quat("-Z", "Y").to_euler()
        bpy.context.scene.collection.objects.link(o)


def camera(centre, rayon, vue, taille):
    c = bpy.data.cameras.new("camera")
    c.lens = 70
    o = bpy.data.objects.new("camera", c)
    bpy.context.scene.collection.objects.link(o)
    bpy.context.scene.camera = o
    largeur, hauteur = taille
    # Distance pour que la sphère englobante tienne dans le plus petit champ.
    champ = 2 * math.atan(36 / 2 / c.lens) * min(1.0, hauteur / largeur)
    distance = rayon / 2 / math.tan(champ / 2) * 0.8
    azimut = {"laterale": math.pi, "mediale": 0.0, "dorsale": -math.pi / 2}[vue]
    elevation = math.radians(80 if vue == "dorsale" else 8)
    return o, distance, azimut, elevation


def placer(o, centre, distance, azimut, elevation):
    d = Vector((math.cos(elevation) * math.cos(azimut), math.cos(elevation) * math.sin(azimut), math.sin(elevation)))
    o.location = centre + d * distance
    o.rotation_euler = (centre - o.location).to_track_quat("-Z", "Y").to_euler()


def main():
    a = options()
    vider()
    bpy.ops.import_scene.gltf(filepath=str(a.scene))
    materiaux()
    centre, rayon = boite()
    monde()
    lumieres(centre, rayon)
    largeur, hauteur = (int(x) for x in a.taille.lower().split("x"))
    cam, distance, azimut, elevation = camera(centre, rayon, a.vue, (largeur, hauteur))
    s = bpy.context.scene
    s.render.resolution_x, s.render.resolution_y = largeur, hauteur
    s.render.image_settings.file_format = "PNG"
    s.view_settings.view_transform = "AgX" if "AgX" in [v.identifier for v in
        s.view_settings.bl_rna.properties["view_transform"].enum_items] else "Filmic"
    if a.moteur == "cycles":
        s.render.engine = "CYCLES"
        s.cycles.samples = a.echantillons
        # Débruitage seulement si Blender est construit avec OpenImageDenoise.
        s.cycles.use_denoising = bool(getattr(bpy.app.build_options, "openimagedenoise", False))
    else:
        s.render.engine = "BLENDER_EEVEE"
        s.eevee.taa_render_samples = a.echantillons
    a.image.parent.mkdir(parents=True, exist_ok=True)
    if a.tour <= 0:
        placer(cam, centre, distance, azimut, elevation)
        s.render.filepath = str(a.image)
        bpy.ops.render.render(write_still=True)
        return
    racine = a.image.with_suffix("")
    for k in range(a.tour):
        placer(cam, centre, distance, azimut + 2 * math.pi * k / a.tour, elevation)
        s.render.filepath = f"{racine}_{k + 1:04d}.png"
        bpy.ops.render.render(write_still=True)


main()
