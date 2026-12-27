#!/usr/bin/env python3
"""Regenerate N8 cloth-mesh golden fixtures from cloth_evidence output.

Usage:
  cargo run --release -p pattern-kernel --bin cloth_evidence -- target/cloth-evidence
  python tools/generate_cloth_fixtures.py target/cloth-evidence rust/crates/pattern-kernel/tests/cloth_fixtures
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
    return float(f"{float(value):.4f}")


def stable_hash(value) -> str:
    encoded = json.dumps(value, separators=(",", ":"), sort_keys=True).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def vec2_array(position):
    return [quantize(position["x"]), quantize(position["y"])]


def mesh_fixture(piece):
    positions = [vec2_array(position) for position in piece["positionsMm"]]
    triangles = [[int(index) for index in triangle] for triangle in piece["triangles"]]
    axes = [vec2_array(axis) for axis in piece["materialAxes"]]
    rest_edges = [
        [int(edge["aVertex"]), int(edge["bVertex"]), quantize(edge["restLengthMm"]), bool(edge["boundary"])]
        for edge in piece["restEdges"]
    ]
    selected_vertex_indices = sorted({0, len(positions) // 2, len(positions) - 1})
    selected_triangle_indices = sorted({0, len(triangles) // 2, len(triangles) - 1})
    return {
        "positionsSha256": stable_hash(positions),
        "trianglesSha256": stable_hash(triangles),
        "materialAxesSha256": stable_hash(axes),
        "restEdgesSha256": stable_hash(rest_edges),
        "restEdgeCount": len(rest_edges),
        "boundaryRestEdgeCount": sum(1 for edge in rest_edges if edge[3]),
        "uvsSha256": stable_hash([vec2_array(position) for position in piece["uvsMm"]]),
        "vertexCount": len(positions),
        "triangleCount": len(triangles),
        "selectedVertices": [
            {"index": index, "positionMm": positions[index]} for index in selected_vertex_indices
        ],
        "selectedTriangles": [
            {"index": index, "vertices": triangles[index]} for index in selected_triangle_indices
        ],
        "firstMaterialAxis": axes[0] if axes else None,
        "statistics": piece["statistics"],
        "featureCoverage": piece["featureCoverage"],
    }


def stitch_fixture(stitch):
    return {
        "kind": stitch["kind"],
        "dartTipPoint": stitch.get("dartTipPoint"),
        "aPieceId": stitch["aPieceId"],
        "bPieceId": stitch["bPieceId"],
        "aLengthMm": stitch["aLengthMm"],
        "bLengthMm": stitch["bLengthMm"],
        "easeMm": stitch["easeMm"],
        "distribution": stitch["distribution"],
        "instantiateForMirrorPairs": stitch["instantiateForMirrorPairs"],
        "pairs": stitch["pairs"],
    }


def main() -> None:
    artifact_dir = Path(sys.argv[1] if len(sys.argv) > 1 else "target/cloth-evidence")
    output_dir = Path(
        sys.argv[2]
        if len(sys.argv) > 2
        else "rust/crates/pattern-kernel/tests/cloth_fixtures"
    )
    output_dir.mkdir(parents=True, exist_ok=True)

    for garment, profile in CASES:
        stem = f"{garment}-{profile}"
        source_path = artifact_dir / f"{stem}-response.json"
        response = json.loads(source_path.read_text(encoding="utf-8"))
        artifact = response["artifact"]
        fixture = {
            "fixtureVersion": 1,
            "garment": garment,
            "profile": profile,
            "sourcePattern": f"data/patterns/{garment}.json",
            "syntheticMeasurementsOnly": True,
            "toleranceMm": TOLERANCE_MM,
            "regeneration": "cargo run --release -p pattern-kernel --bin cloth_evidence -- target/cloth-evidence && python tools/generate_cloth_fixtures.py",
            "artifactSha256": stable_hash(artifact),
            "responseBytes": len(source_path.read_text(encoding="utf-8")),
            "artifactJsonBytes": response["diagnostics"]["artifactJsonBytes"],
            "canonicalUnits": artifact["canonicalUnits"],
            "materialAxisConvention": artifact["materialAxisConvention"],
            "dartOpeningConvention": artifact["dartOpeningConvention"],
            "instances": artifact["instances"],
            "pieces": [
                {
                    "pieceId": piece["pieceId"],
                    "pieceName": piece["pieceName"],
                    "region": piece["region"],
                    "cutQuantity": piece["cutQuantity"],
                    "mirrorPair": piece["mirrorPair"],
                    "mesh": mesh_fixture(piece),
                }
                for piece in artifact["pieces"]
            ],
            "stitchSets": [stitch_fixture(stitch) for stitch in artifact["stitchSets"]],
            "form": artifact["form"],
            "dependencyValidation": response["diagnostics"]["dependencyValidation"],
            "collisionProbes": response["diagnostics"]["collisionProbes"],
            "dartProjections": response["diagnostics"]["dartProjections"],
        }
        output = output_dir / f"{stem}.json"
        output.write_text(json.dumps(fixture, separators=(",", ":"), sort_keys=True) + "\n", encoding="utf-8")
        print(output)


if __name__ == "__main__":
    main()
