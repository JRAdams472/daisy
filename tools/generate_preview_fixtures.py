#!/usr/bin/env python3
"""Regenerate N7 geometric-preview golden fixtures from preview_evidence output.

Usage:
  cargo run --release -p pattern-kernel --bin preview_evidence -- target/preview-evidence
  python tools/generate_preview_fixtures.py target/preview-evidence rust/crates/pattern-kernel/tests/preview_fixtures
"""

import hashlib
import json
import sys
from pathlib import Path

CASES = [
    ("bodice", "size12"),
    ("bodice", "large24"),
    ("skirt", "size12"),
    ("skirt", "large24"),
]
TOLERANCE_MM = 0.0005


def quantize(value: float) -> float:
    return round(float(value), 4)


def vertex_array(vertex):
    return [quantize(vertex["x"]), quantize(vertex["y"]), quantize(vertex["z"])]


def mesh_fixture(mesh):
    vertices = [vertex_array(vertex) for vertex in mesh["vertices"]]
    triangles = [[int(index) for index in triangle] for triangle in mesh["triangles"]]
    canonical = json.dumps({"vertices": vertices, "triangles": triangles}, separators=(",", ":"), sort_keys=True)
    selected_indices = sorted({0, len(vertices) // 2, len(vertices) - 1}) if vertices else []
    return {
        "vertexCount": len(vertices),
        "triangleCount": len(triangles),
        "sha256": hashlib.sha256(canonical.encode("utf-8")).hexdigest(),
        "vertices": vertices,
        "triangles": triangles,
        "selectedVertices": [
            {"index": index, "positionMm": vertices[index]} for index in selected_indices
        ],
    }


def main() -> None:
    artifact_dir = Path(sys.argv[1] if len(sys.argv) > 1 else "target/preview-evidence")
    output_dir = Path(
        sys.argv[2]
        if len(sys.argv) > 2
        else "rust/crates/pattern-kernel/tests/preview_fixtures"
    )
    output_dir.mkdir(parents=True, exist_ok=True)

    for garment, profile in CASES:
        stem = f"{garment}-{profile}"
        source_path = artifact_dir / f"{stem}.json"
        preview = json.loads(source_path.read_text(encoding="utf-8"))
        fixture = {
            "fixtureVersion": 1,
            "garment": garment,
            "profile": profile,
            "sourcePattern": f"data/patterns/{garment}.json",
            "syntheticMeasurementsOnly": True,
            "toleranceMm": TOLERANCE_MM,
            "regeneration": "cargo run --release -p pattern-kernel --bin preview_evidence -- target/preview-evidence && python tools/generate_preview_fixtures.py",
            "contract": preview["diagnostics"]["contract"],
            "form": mesh_fixture(preview["form"]),
            "pieces": [
                {
                    "pieceId": piece["pieceId"],
                    "instanceId": piece["instanceId"],
                    "side": piece["side"],
                    "region": piece["region"],
                    "parameterization": {
                        "rows": piece["parameterization"]["rows"],
                        "columns": piece["parameterization"]["columns"],
                        "retessellatable": piece["parameterization"]["retessellatable"],
                        "minYmm": quantize(piece["parameterization"]["minYMm"]),
                        "maxYmm": quantize(piece["parameterization"]["maxYMm"]),
                    },
                    "mesh": mesh_fixture(piece["mesh"]),
                }
                for piece in preview["pieces"]
            ],
            "seams": [
                {
                    "kind": seam["kind"],
                    "side": seam["side"],
                    "correspondenceCount": len(seam["correspondence"]),
                    "meanDistanceMm": seam["meanDistanceMm"],
                    "maxDistanceMm": seam["maxDistanceMm"],
                }
                for seam in preview["topology"]["matedSeams"]
            ],
            "seamConstraints": preview["diagnostics"]["seamConstraints"],
        }
        output = output_dir / f"{stem}.json"
        output.write_text(json.dumps(fixture, separators=(",", ":"), sort_keys=True) + "\n", encoding="utf-8")
        print(output)


if __name__ == "__main__":
    main()
