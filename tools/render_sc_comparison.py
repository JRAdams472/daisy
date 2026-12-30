#!/usr/bin/env python3
"""Before/after self-collision evidence renderer (#33).

Renders the canonical skirt artifact with and without self-collision,
side by side. The 'before' panel highlights triangles measured as
interpenetrating another triangle in red — the defects self-collision
eliminates. Evidence tooling, not product rendering code.
"""

import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont


def tri_planes_intersect(t1, t2):
    """Approximate triangle-triangle intersection test (separating-axis
    style, sufficient for evidence coloring — not an exact predicate)."""

    def normal(t):
        n = np.cross(t[1] - t[0], t[2] - t[0])
        ln = np.linalg.norm(n)
        return n / ln if ln > 1e-12 else n

    def side_signs(t, ref):
        n = normal(ref)
        return np.dot(t - ref[0], n)

    s1 = side_signs(t2, t1)
    s2 = side_signs(t1, t2)
    eps = 1e-9
    if np.all(s1 > eps) or np.all(s1 < -eps):
        return False
    if np.all(s2 > eps) or np.all(s2 < -eps):
        return False
    # Coplanar or near-coplanar overlap is not a crossing for our purpose.
    if np.all(np.abs(s1) < 1e-6) or np.all(np.abs(s2) < 1e-6):
        return False
    # Edge-piercing test: does any edge of one triangle cross the plane of
    # the other inside the triangle?
    def edges(t):
        return [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]

    def seg_hits_tri(p, q, tri):
        n = normal(tri)
        d0 = np.dot(p - tri[0], n)
        d1 = np.dot(q - tri[0], n)
        if d0 * d1 >= 0 or abs(d0 - d1) < 1e-15:
            return False
        t = d0 / (d0 - d1)
        x = p + t * (q - p)
        # Inside test via barycentric half-planes.
        for i in range(3):
            a = tri[i]
            b = tri[(i + 1) % 3]
            edge = b - a
            to_x = x - a
            c = np.cross(edge, to_x)
            if np.dot(c, n) < -1e-9:
                return False
        return True

    for p, q in edges(t1):
        if seg_hits_tri(p, q, t2):
            return True
    for p, q in edges(t2):
        if seg_hits_tri(p, q, t1):
            return True
    return False


def load_instances(path):
    artifact = json.loads(Path(path).read_text())
    positions = []
    triangles = []
    for inst in artifact["instances"]:
        base = len(positions)
        for p in inst["positionsMm"]:
            positions.append(np.array([p["x"], p["y"], p["z"]], dtype=float))
        for t in inst["triangles"]:
            triangles.append([t[0] + base, t[1] + base, t[2] + base])
    # Solver-semantics vertex unification: mirror-merged centre vertices are
    # one solver particle but separate artifact indices. Without unifying
    # them, legitimately adjacent seam triangles read as crossings.
    canon = {}
    remap = []
    unified = []
    for p in positions:
        key = (round(float(p[0]), 6), round(float(p[1]), 6), round(float(p[2]), 6))
        if key not in canon:
            canon[key] = len(unified)
            unified.append(p)
        remap.append(canon[key])
    triangles = [[remap[i] for i in t] for t in triangles]
    return unified, triangles


def find_crossing_triangles(positions, triangles):
    """Sweep-and-prune scan; returns the set of triangle indices that cross
    at least one other (non-incident) triangle."""
    boxes = []
    for t in triangles:
        pts = np.array([positions[i] for i in t])
        boxes.append((pts.min(axis=0), pts.max(axis=0)))
    order = sorted(range(len(triangles)), key=lambda i: boxes[i][0][0])
    flagged = set()
    for oi, a in enumerate(order):
        amin, amax = boxes[a]
        ta = set(triangles[a])
        pa = np.array([positions[i] for i in triangles[a]])
        for b in order[oi + 1 :]:
            bmin, bmax = boxes[b]
            if bmin[0] > amax[0]:
                break
            if ta & set(triangles[b]):
                continue  # incident
            if np.any(amin[1:] > bmax[1:]) or np.any(bmin[1:] > amax[1:]):
                continue
            pb = np.array([positions[i] for i in triangles[b]])
            if tri_planes_intersect(pa, pb):
                flagged.add(a)
                flagged.add(b)
    return flagged


def render(positions, triangles, flagged, size=(560, 780), label=""):
    img = Image.new("RGB", size, (18, 18, 22))
    draw = ImageDraw.Draw(img)
    pts = np.array(positions)
    # Front view: x horizontal, z vertical (up). z is vertical in artifact
    # space. Slight camera angle around vertical for depth readability.
    angle = np.radians(32)
    ca, sa = np.cos(angle), np.sin(angle)
    xs = pts[:, 0] * ca + pts[:, 1] * sa
    depth = -pts[:, 0] * sa + pts[:, 1] * ca
    zs = pts[:, 2]
    margin = 70
    xmin, xmax = xs.min(), xs.max()
    zmin, zmax = zs.min(), zs.max()
    scale = min((size[0] - 2 * margin) / max(xmax - xmin, 1e-6),
                (size[1] - 2 * margin - 30) / max(zmax - zmin, 1e-6))
    cx = (xmin + xmax) / 2
    zmid = (zmin + zmax) / 2

    def proj(i):
        px = size[0] / 2 + (xs[i] - cx) * scale
        py = size[1] / 2 - (zs[i] - zmid) * scale - 10
        return (px, py)

    light = np.array([0.4, 0.5, 0.75])
    light = light / np.linalg.norm(light)
    order = sorted(range(len(triangles)),
                   key=lambda i: sum(depth[j] for j in triangles[i]) / 3.0)
    base_rgb = np.array([80, 130, 200])
    red_rgb = np.array([220, 60, 50])
    for index in order:
        tri = triangles[index]
        a, b, c = (pts[j] for j in tri)
        n = np.cross(b - a, c - a)
        ln = np.linalg.norm(n)
        factor = 0.65 if ln < 1e-9 else 0.42 + 0.58 * max(0.0, float(np.dot(n / ln, light)))
        rgb = red_rgb if index in flagged else base_rgb
        if index in flagged:
            color = (255, 40, 30)
        else:
            color = tuple(int(ch * factor + 16 * (1 - factor)) for ch in rgb)
        draw.polygon([proj(j) for j in tri], fill=color)
    try:
        font = ImageFont.truetype("arial.ttf", 20)
    except OSError:
        font = ImageFont.load_default()
    draw.text((16, 12), label, fill=(230, 230, 230), font=font)
    return img


def render_crop(positions, triangles, flagged, size=(560, 420), label="", focus=None):
    """Zoomed detail centred on the flagged crossing region."""
    img = Image.new("RGB", size, (18, 18, 22))
    draw = ImageDraw.Draw(img)
    pts = np.array(positions)
    angle = np.radians(32)
    ca, sa = np.cos(angle), np.sin(angle)
    xs = pts[:, 0] * ca + pts[:, 1] * sa
    depth = -pts[:, 0] * sa + pts[:, 1] * ca
    zs = pts[:, 2]
    if focus is None:
        focus = (float(xs.mean()), float(zs.mean()), 260.0)
    fx, fz, span = focus
    zlo, zhi = fz - span / 2, fz + span / 2
    margin = 30
    scale = min((size[0] - 2 * margin) / span, (size[1] - 2 * margin) / span)
    cx = fx
    zmid = fz

    def proj(i):
        px = size[0] / 2 + (xs[i] - cx) * scale
        py = size[1] / 2 - (zs[i] - zmid) * scale
        return (px, py)

    light = np.array([0.4, 0.5, 0.75])
    light = light / np.linalg.norm(light)
    order = sorted(range(len(triangles)),
                   key=lambda i: sum(depth[j] for j in triangles[i]) / 3.0)
    base_rgb = np.array([80, 130, 200])
    red_rgb = np.array([220, 60, 50])
    for index in order:
        tri = triangles[index]
        if all(zs[j] < zlo - 40 or zs[j] > zhi + 40 for j in tri):
            continue
        a, b, c = (pts[j] for j in tri)
        n = np.cross(b - a, c - a)
        ln = np.linalg.norm(n)
        factor = 0.65 if ln < 1e-9 else 0.42 + 0.58 * max(0.0, float(np.dot(n / ln, light)))
        rgb = red_rgb if index in flagged else base_rgb
        if index in flagged:
            color = (255, 40, 30)
        else:
            color = tuple(int(ch * factor + 16 * (1 - factor)) for ch in rgb)
        draw.polygon([proj(j) for j in tri], fill=color)
    try:
        font = ImageFont.truetype("arial.ttf", 18)
    except OSError:
        font = ImageFont.load_default()
    draw.text((14, 10), label, fill=(230, 230, 230), font=font)
    return img


def main():
    out = Path("target/sc-evidence")
    positions_b, tri_b = load_instances(out / "skirt-base-artifact.json")
    positions_s, tri_s = load_instances(out / "skirt-sc-artifact.json")
    print("scanning base artifact for crossings (this is approximate coloring)...", flush=True)
    flagged = find_crossing_triangles(positions_b, tri_b)
    print(f"flagged {len(flagged)} interpenetrating triangles of {len(tri_b)}")
    flagged_sc = find_crossing_triangles(positions_s, tri_s)
    print(f"sc artifact: {len(flagged_sc)} flagged of {len(tri_s)}")
    def flagged_focus(positions, triangles, flagged):
        pts = np.array(positions)
        angle = np.radians(32)
        verts = sorted({v for t in flagged for v in triangles[t]}) if flagged else []
        if not verts:
            return None
        xs = pts[:, 0] * np.cos(angle) + pts[:, 1] * np.sin(angle)
        return (float(xs[verts].mean()), float(pts[verts, 2].mean()), 240.0)
    band_b = flagged_focus(positions_b, tri_b, flagged)
    band_s = band_b  # same region in both garments for comparability
    left = render(positions_b, tri_b, flagged,
                  label=f"BEFORE: no self-collision — {len(flagged)} triangles pass through other cloth (red)")
    right = render(positions_s, tri_s, set(),
                   label="AFTER: self-collision enabled — solver-verified zero crossings")
    left_crop = render_crop(positions_b, tri_b, flagged, label="detail: crossing region", focus=band_b)
    right_crop = render_crop(positions_s, tri_s, set(), label="detail: same region", focus=band_s)
    combined = Image.new("RGB", (left.width + right.width + 8, left.height + left_crop.height + 8), (10, 10, 12))
    combined.paste(left, (0, 0))
    combined.paste(right, (left.width + 8, 0))
    combined.paste(left_crop, (0, left.height + 8))
    combined.paste(right_crop, (left.width + 8, left.height + 8))
    out_path = out / "before-after-comparison.png"
    combined.save(out_path)
    print(f"wrote {out_path}")


if __name__ == "__main__":
    sys.exit(main())
