#!/usr/bin/env python3
"""Offline orthographic renderer for N7 geometric-preview artifacts.

This is evidence tooling, not product rendering code. It reads the kernel's JSON
mesh artifact and writes one PNG per garment/profile with front, side, and back
orthographic views.
"""

import json
import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont


def normal_shade(vertices, triangle, base_rgb, light):
    a, b, c = (
        np.array((vertices[i]["x"], vertices[i]["y"], vertices[i]["z"]), dtype=float)
        for i in triangle
    )
    normal = np.cross(b - a, c - a)
    length = np.linalg.norm(normal)
    if length < 1e-9:
        factor = 0.75
    else:
        normal /= length
        factor = 0.42 + 0.58 * max(0.0, float(np.dot(normal, light)))
    return tuple(max(0, min(255, int(channel * factor + 18 * (1.0 - factor)))) for channel in base_rgb)


def project(vertex, view):
    x, y, z = vertex["x"], vertex["y"], vertex["z"]
    if view == "front":
        return x, z, y
    if view == "back":
        return -x, z, -y
    # Right-side view: depth positive toward the wearer's right.
    return y, z, x


def draw_mesh(draw, vertices, triangles, project_vertex, color, light, outline=None, depth_bias=0.0):
    projected = [project_vertex(v) for v in vertices]
    shaded = [normal_shade(vertices, tri, color, light) for tri in triangles]
    order = sorted(range(len(triangles)), key=lambda i: sum(projected[j][2] for j in triangles[i]) / 3.0)
    for index in order:
        tri = triangles[index]
        polygon = [(projected[j][0], projected[j][1]) for j in tri]
        draw.polygon(polygon, fill=shaded[index], outline=outline)


def make_transform(objects, width, height, margin=34):
    coords = []
    for mesh in objects:
        for vertex in mesh["vertices"]:
            coords.append((vertex["x"], vertex["y"], vertex["z"]))
    min_x = min(-max(abs(c[0]) for c in coords), -1.0)
    max_x = max(max(abs(c[0]) for c in coords), 1.0)
    min_y = min(-max(abs(c[1]) for c in coords), -1.0)
    max_y = max(max(abs(c[1]) for c in coords), 1.0)
    min_z = min(c[2] for c in coords)
    max_z = max(c[2] for c in coords)
    horizontal = max(max_x - min_x, max_y - min_y)
    vertical = max_z - min_z
    scale = min((width - 2 * margin) / horizontal, (height - 2 * margin) / vertical)
    center_z = (min_z + max_z) / 2.0
    return scale, center_z


def render_view(base, preview, view, box, scale, center_z):
    x0, y0, width, height = box
    image = Image.new("RGB", (width, height), (248, 248, 246))
    draw = ImageDraw.Draw(image)
    cx = width / 2.0
    cz = height / 2.0

    def projector(vertex):
        horizontal, z, depth = project(vertex, view)
        return (
            cx + horizontal * scale,
            cz - (z - center_z) * scale,
            depth,
        )

    light = np.array((-0.35, -0.45, 0.82), dtype=float)
    light /= np.linalg.norm(light)
    draw_mesh(draw, preview["form"]["vertices"], preview["form"]["triangles"], projector, (184, 178, 169), light)
    piece_colors = {
        "back": (74, 126, 184),
        "front": (205, 105, 82),
    }
    # Draw far garment surfaces first within each piece. Opaque garment coverage is
    # deliberate: the form reads through neck/arm/hem openings instead of making
    # the evidence hard to inspect with partial transparency.
    if view == "back":
        piece_order = sorted(preview["pieces"], key=lambda p: 0 if p["region"] == "front" else 1)
    elif view == "side":
        piece_order = sorted(preview["pieces"], key=lambda p: 0 if p["side"] == "left" else 1)
    else:
        piece_order = sorted(preview["pieces"], key=lambda p: 0 if p["region"] == "back" else 1)
    for piece in piece_order:
        draw_mesh(
            draw,
            piece["mesh"]["vertices"],
            piece["mesh"]["triangles"],
            projector,
            piece_colors[piece["region"]],
            light,
        )
    draw.rectangle((0, 0, width - 1, height - 1), outline=(180, 180, 176))
    try:
        font = ImageFont.truetype("arial.ttf", 18)
    except Exception:
        font = ImageFont.load_default()
    draw.text((12, 10), view, fill=(45, 45, 45), font=font)
    base.paste(image, (x0, y0))


def render_file(json_path: Path, output_dir: Path) -> Path:
    preview = json.loads(json_path.read_text())
    if "form" not in preview or "pieces" not in preview:
        raise ValueError(f"{json_path} is not a garment preview artifact")
    panel_w, panel_h = 430, 760
    image = Image.new("RGB", (panel_w * 3, panel_h + 44), (235, 233, 228))
    objects = [preview["form"], *[piece["mesh"] for piece in preview["pieces"]]]
    scale, center_z = make_transform(objects, panel_w, panel_h - 20)
    for index, view in enumerate(["front", "side", "back"]):
        render_view(image, preview, view, (index * panel_w, 0, panel_w, panel_h), scale, center_z)
    title = json_path.stem
    draw = ImageDraw.Draw(image)
    try:
        font = ImageFont.truetype("arial.ttf", 20)
    except Exception:
        font = ImageFont.load_default()
    draw.text((14, panel_h + 10), f"Daisy fast geometric preview - {title} - synthetic standard measurements, units mm", fill=(45, 45, 45), font=font)
    output_dir.mkdir(parents=True, exist_ok=True)
    output = output_dir / f"{json_path.stem}.png"
    image.save(output)
    return output


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: render_preview.py <artifact-dir> <image-output-dir>")
    artifact_dir = Path(sys.argv[1])
    output_dir = Path(sys.argv[2])
    outputs = []
    for json_path in sorted(artifact_dir.glob("*.json")):
        if not json_path.name.startswith(("bodice-", "skirt-")) or json_path.name.endswith("-response.json"):
            continue
        outputs.append(render_file(json_path, output_dir))
    for output in outputs:
        print(output)


if __name__ == "__main__":
    main()
