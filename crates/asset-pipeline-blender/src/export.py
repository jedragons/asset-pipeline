import sys

import bpy


def export(source, name, output):
    opened = bpy.ops.wm.open_mainfile(filepath=source, load_ui=False, use_scripts=False)
    if "FINISHED" not in opened:
        raise RuntimeError(f"Could not open {source!r}")

    obj = bpy.context.scene.objects.get(name)
    if obj is None:
        raise ValueError(f"No object named {name!r} in the active scene")
    if obj.type != "MESH":
        raise ValueError(f"Expected a mesh, got {obj.type} for {name!r}")

    for paths in bpy.data.file_path_map(include_libraries=True).values():
        if paths:
            raise ValueError(f"Pack external data before exporting: {min(paths)}")

    # Snapshot the evaluated mesh so parents, children and rigs stay out of the GLB.
    depsgraph = bpy.context.evaluated_depsgraph_get()
    evaluated = obj.evaluated_get(depsgraph)
    mesh = bpy.data.meshes.new_from_object(evaluated, depsgraph=depsgraph)
    if not mesh.polygons:
        raise ValueError(f"Mesh {name!r} has no faces")

    transform = evaluated.matrix_world.copy()
    transform.translation = (0, 0, 0)
    model = bpy.data.objects.new(name, mesh)
    model.rename(name, mode="ALWAYS")
    if transform.to_3x3().normalized().is_orthogonal_axis_vectors:
        model.matrix_world = transform
    else:
        # A rotated child of a non-uniformly scaled parent can inherit shear.
        # A single glTF node cannot represent it with rotation and scale alone.
        if mesh.has_custom_normals:
            raise ValueError(f"Apply shear to {name!r} before exporting custom normals")
        mesh.transform(transform)
        if transform.determinant() < 0:
            mesh.flip_normals()

    scene = bpy.data.scenes.new("Export")
    scene.collection.objects.link(model)
    bpy.context.window.scene = scene

    result = bpy.ops.export_scene.gltf(
        filepath=output,
        export_format="GLB",
        use_active_scene=True,
        export_yup=True,
        export_animations=False,
        export_skins=False,
        export_morph=False,
    )
    if "FINISHED" not in result:
        raise RuntimeError(f"GLB export failed for {name!r}")


try:
    export(*sys.argv[sys.argv.index("--") + 1:])
except Exception as error:
    sys.exit(str(error))
