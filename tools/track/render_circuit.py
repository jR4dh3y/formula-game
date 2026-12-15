"""Render an inspection view from the generated Blender project on the RTX GPU."""

import json
import sys
from pathlib import Path

import bpy
from mathutils import Vector


def render(inputs, library, output, name):
    bpy.ops.wm.open_mainfile(
        filepath=str(library / (name + ".blend")), load_ui=False, use_scripts=False
    )
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    prefs.compute_device_type = "OPTIX"
    prefs.refresh_devices()
    for device in prefs.devices:
        device.use = device.type == "OPTIX"
    if not any(device.use for device in prefs.devices):
        raise RuntimeError("No OptiX device available")
    scene.cycles.device = "GPU"
    scene.cycles.samples = 12
    scene.cycles.max_bounces = 3
    scene.cycles.use_denoising = True
    scene.render.resolution_x = 1120
    scene.render.resolution_y = 630
    scene.render.resolution_percentage = 100
    scene.world = bpy.data.worlds.new("Daylight")
    sky = scene.world.node_tree.nodes.get("Background")
    sky.inputs["Color"].default_value = (0.48, 0.68, 1.0, 1.0)
    sky.inputs["Strength"].default_value = 1.05
    bpy.ops.object.light_add(type="SUN", rotation=(0.45, -0.55, 0.55))
    light = bpy.context.object.data
    light.energy = 3.0
    light.angle = 0.035
    data = json.loads((inputs / name / "track.json").read_text())
    points = data["centerline"]
    at = 1820

    def point(distance):
        x, y, z = points[round(distance / data["length"] * len(points)) % len(points)]
        return Vector((x, -z, y))

    eye = point(at) + Vector((0, 0, 2.1))
    target = point(at + 54) + Vector((0,0,1.4))
    bpy.ops.object.camera_add(
        location=eye, rotation=(target - eye).to_track_quat("-Z", "Y").to_euler()
    )
    scene.camera = bpy.context.object
    scene.camera.data.lens = 25
    scene.camera.data.clip_end = 3500
    scene.render.filepath = str(output / (name + "-cycles.png"))
    bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    inputs, library, output, *names = sys.argv[sys.argv.index("--") + 1 :]
    for name in names:
        render(
            Path(inputs).resolve(),
            Path(library).resolve(),
            Path(output).resolve(),
            name,
        )
