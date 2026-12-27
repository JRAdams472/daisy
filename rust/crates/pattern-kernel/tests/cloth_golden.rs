use pattern_kernel::api::{perform_cloth_work, ClothWorkRequest, ClothWorkResponse};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_schema::PatternDefinition;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn definition(source: &str) -> PatternDefinition {
    serde_json::from_str(source).expect("canonical definition must parse")
}

fn measurements(garment: &str, profile: &str) -> BTreeMap<String, f64> {
    let values: &[(&str, f64)] = match (garment, profile) {
        ("bodice", "size12") => &[
            ("bust", 880.0),
            ("waist", 680.0),
            ("hip", 920.0),
            ("backWaistLength", 410.0),
            ("hipDepth", 206.0),
            ("armscyeDepth", 210.0),
            ("neckSize", 370.0),
            ("shoulder", 122.5),
            ("backWidth", 344.0),
            ("dart", 70.0),
            ("chest", 324.0),
            ("sizeIndex", 12.0),
        ],
        ("bodice", "large24") => &[
            ("bust", 1240.0),
            ("waist", 1120.0),
            ("hip", 1280.0),
            ("backWaistLength", 435.0),
            ("hipDepth", 220.0),
            ("armscyeDepth", 230.0),
            ("neckSize", 430.0),
            ("shoulder", 132.5),
            ("backWidth", 480.0),
            ("dart", 100.0),
            ("chest", 450.0),
            ("sizeIndex", 24.0),
        ],
        ("skirt", "size12") => &[
            ("waist", 680.0),
            ("hip", 960.0),
            ("hipDepth", 206.0),
            ("skirtLength", 600.0),
        ],
        ("skirt", "large24") => &[
            ("waist", 1120.0),
            ("hip", 1340.0),
            ("hipDepth", 220.0),
            ("skirtLength", 620.0),
        ],
        _ => unreachable!("unknown cloth golden case"),
    };
    values
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect()
}

fn response(garment: &str, profile: &str) -> ClothWorkResponse {
    let source = match garment {
        "bodice" => BODICE,
        "skirt" => SKIRT,
        _ => unreachable!("unknown garment"),
    };
    perform_cloth_work(ClothWorkRequest {
        pattern: definition(source),
        evaluation: EvaluationOptions {
            overrides: measurements(garment, profile),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions::default(),
    })
    .expect("canonical cloth mesh must build")
}

fn quantize(value: f64) -> f64 {
    format!("{value:.4}")
        .parse::<f64>()
        .expect("quantized finite f64")
}

fn sha256_json(value: &Value) -> String {
    let encoded = serde_json::to_string(value).expect("canonical fixture JSON");
    let digest = Sha256::digest(encoded.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn positions_hash(positions: &[pattern_kernel::geometry::Vec2]) -> String {
    let values = positions
        .iter()
        .map(|position| serde_json::json!([quantize(position.x), quantize(position.y)]))
        .collect::<Vec<_>>();
    sha256_json(&Value::Array(values))
}

fn triangles_hash(triangles: &[[usize; 3]]) -> String {
    let values = triangles
        .iter()
        .map(|triangle| serde_json::json!(triangle))
        .collect::<Vec<_>>();
    sha256_json(&Value::Array(values))
}

fn rest_edges_hash(edges: &[pattern_kernel::cloth::ClothRestEdge]) -> String {
    let values = edges
        .iter()
        .map(|edge| {
            serde_json::json!([
                edge.a_vertex,
                edge.b_vertex,
                quantize(edge.rest_length_mm),
                edge.boundary,
            ])
        })
        .collect::<Vec<_>>();
    sha256_json(&Value::Array(values))
}

fn number(value: &Value, context: &str) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("{context} must be numeric"))
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, context: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{context}: expected {expected}, got {actual}, tolerance {tolerance}"
    );
}

fn check_fixture(garment: &str, profile: &str, fixture_json: &str) {
    let fixture: Value = serde_json::from_str(fixture_json).expect("cloth fixture parses");
    assert_eq!(fixture["fixtureVersion"], 1);
    assert_eq!(fixture["garment"], garment);
    assert_eq!(fixture["profile"], profile);
    assert_eq!(fixture["syntheticMeasurementsOnly"], true);
    assert!(fixture["regeneration"]
        .as_str()
        .expect("regeneration instructions")
        .contains("generate_cloth_fixtures.py"));
    let tolerance = number(&fixture["toleranceMm"], "tolerance");
    let actual = response(garment, profile);

    assert_eq!(
        actual.artifact.canonical_units,
        fixture["canonicalUnits"].as_str().unwrap()
    );
    let expected_artifact_bytes = fixture["artifactJsonBytes"].as_u64().unwrap() as usize;
    let artifact_byte_delta = actual
        .diagnostics
        .artifact_json_bytes
        .abs_diff(expected_artifact_bytes);
    assert!(
        artifact_byte_delta <= 512,
        "artifact JSON byte length changed by {artifact_byte_delta} bytes; topology hashes and geometric values are the authoritative golden comparisons"
    );
    assert_eq!(
        actual.artifact.instances.len(),
        fixture["instances"].as_array().unwrap().len()
    );

    let expected_pieces = fixture["pieces"].as_array().expect("fixture pieces");
    assert_eq!(actual.artifact.pieces.len(), expected_pieces.len());
    for (piece, expected_piece) in actual.artifact.pieces.iter().zip(expected_pieces.iter()) {
        assert_eq!(piece.piece_id, expected_piece["pieceId"]);
        let mesh = &expected_piece["mesh"];
        assert_eq!(
            piece.positions_mm.len(),
            mesh["vertexCount"].as_u64().unwrap() as usize,
            "{} vertex count",
            piece.piece_id
        );
        assert_eq!(
            piece.triangles.len(),
            mesh["triangleCount"].as_u64().unwrap() as usize,
            "{} triangle count",
            piece.piece_id
        );
        assert_eq!(
            positions_hash(&piece.positions_mm),
            mesh["positionsSha256"].as_str().unwrap(),
            "{} positions hash",
            piece.piece_id
        );
        assert_eq!(
            positions_hash(&piece.uvs_mm),
            mesh["uvsSha256"].as_str().unwrap(),
            "{} UV hash",
            piece.piece_id
        );
        assert_eq!(
            positions_hash(&piece.material_axes),
            mesh["materialAxesSha256"].as_str().unwrap(),
            "{} material axis hash",
            piece.piece_id
        );
        assert_eq!(
            triangles_hash(&piece.triangles),
            mesh["trianglesSha256"].as_str().unwrap(),
            "{} triangle topology hash",
            piece.piece_id
        );
        assert_eq!(
            piece.rest_edges.len(),
            mesh["restEdgeCount"].as_u64().unwrap() as usize,
            "{} rest edge count",
            piece.piece_id
        );
        assert_eq!(
            piece.rest_edges.iter().filter(|edge| edge.boundary).count(),
            mesh["boundaryRestEdgeCount"].as_u64().unwrap() as usize,
            "{} boundary rest edge count",
            piece.piece_id
        );
        assert_eq!(
            rest_edges_hash(&piece.rest_edges),
            mesh["restEdgesSha256"].as_str().unwrap(),
            "{} rest edge hash",
            piece.piece_id
        );
        for selected in mesh["selectedVertices"].as_array().unwrap() {
            let index = selected["index"].as_u64().unwrap() as usize;
            let expected = selected["positionMm"].as_array().unwrap();
            assert_close(
                piece.positions_mm[index].x,
                number(&expected[0], "selected x"),
                tolerance,
                "selected vertex x",
            );
            assert_close(
                piece.positions_mm[index].y,
                number(&expected[1], "selected y"),
                tolerance,
                "selected vertex y",
            );
        }
        for selected in mesh["selectedTriangles"].as_array().unwrap() {
            let index = selected["index"].as_u64().unwrap() as usize;
            let expected = selected["vertices"].as_array().unwrap();
            assert_eq!(
                piece.triangles[index],
                [
                    expected[0].as_u64().unwrap() as usize,
                    expected[1].as_u64().unwrap() as usize,
                    expected[2].as_u64().unwrap() as usize,
                ]
            );
        }
        let expected_stats = &mesh["statistics"];
        assert_eq!(
            piece.statistics.boundary_vertex_count,
            expected_stats["boundaryVertexCount"].as_u64().unwrap() as usize
        );
        assert_eq!(
            piece.statistics.feature_vertex_count,
            expected_stats["featureVertexCount"].as_u64().unwrap() as usize
        );
        assert_close(
            piece.statistics.min_triangle_area_mm2,
            number(&expected_stats["minTriangleAreaMm2"], "minimum area"),
            tolerance,
            "minimum triangle area",
        );

        let expected_coverage = mesh["featureCoverage"].as_array().unwrap();
        assert_eq!(piece.feature_coverage.len(), expected_coverage.len());
        for (coverage, expected) in piece.feature_coverage.iter().zip(expected_coverage.iter()) {
            assert_eq!(coverage.feature, expected["feature"]);
            assert_eq!(
                coverage.vertex_indices.len(),
                expected["vertexIndices"]
                    .as_array()
                    .map_or(0, |indices| indices.len())
            );
        }
    }

    let expected_stitches = fixture["stitchSets"].as_array().unwrap();
    assert_eq!(actual.artifact.stitch_sets.len(), expected_stitches.len());
    for (set, expected) in actual
        .artifact
        .stitch_sets
        .iter()
        .zip(expected_stitches.iter())
    {
        assert_eq!(set.a_piece_id, expected["aPieceId"]);
        assert_eq!(set.b_piece_id, expected["bPieceId"]);
        assert_eq!(
            set.dart_tip_point.as_deref(),
            expected["dartTipPoint"].as_str()
        );
        assert_close(
            set.a_length_mm,
            number(&expected["aLengthMm"], "stitch a length"),
            tolerance,
            "stitch a length",
        );
        assert_close(
            set.b_length_mm,
            number(&expected["bLengthMm"], "stitch b length"),
            tolerance,
            "stitch b length",
        );
        assert_close(
            set.ease_mm,
            number(&expected["easeMm"], "stitch ease"),
            tolerance,
            "stitch ease",
        );
        let expected_pairs = expected["pairs"].as_array().unwrap();
        assert_eq!(set.pairs.len(), expected_pairs.len(), "stitch pair count");
        for (pair, expected_pair) in set.pairs.iter().zip(expected_pairs.iter()) {
            assert_eq!(
                pair.a_vertex,
                expected_pair["aVertex"].as_u64().unwrap() as usize
            );
            assert_eq!(
                pair.b_vertex,
                expected_pair["bVertex"].as_u64().unwrap() as usize
            );
            assert_close(
                pair.normalized_position,
                number(
                    &expected_pair["normalizedPosition"],
                    "normalized stitch position",
                ),
                1e-9,
                "normalized stitch position",
            );
            assert_close(
                pair.a_arc_mm,
                number(&expected_pair["aArcMm"], "stitch a arc"),
                tolerance,
                "stitch a arc",
            );
            assert_close(
                pair.b_arc_mm,
                number(&expected_pair["bArcMm"], "stitch b arc"),
                tolerance,
                "stitch b arc",
            );
            assert_close(
                pair.rest_length_mm,
                number(&expected_pair["restLengthMm"], "stitch rest length"),
                1e-12,
                "stitch rest length",
            );
        }
    }

    let dependency = &fixture["dependencyValidation"];
    assert_eq!(
        actual.diagnostics.dependency_validation.spade_validated,
        dependency["spadeValidated"]
    );
    assert_eq!(
        actual
            .diagnostics
            .dependency_validation
            .rapier_mesh_validated,
        dependency["rapierMeshValidated"]
    );
    assert_eq!(
        actual
            .diagnostics
            .dependency_validation
            .rapier_material_axes_validated,
        dependency["rapierMaterialAxesValidated"]
    );
    assert_eq!(
        actual
            .diagnostics
            .dependency_validation
            .rapier_stitch_consumption_validated,
        dependency["rapierStitchConsumptionValidated"]
    );

    let expected_probes = fixture["collisionProbes"].as_array().unwrap();
    assert_eq!(
        actual.diagnostics.collision_probes.len(),
        expected_probes.len()
    );
    for (probe, expected) in actual
        .diagnostics
        .collision_probes
        .iter()
        .zip(expected_probes.iter())
    {
        assert_eq!(probe.label, expected["label"]);
        assert_close(
            probe.result.clearance_mm,
            number(&expected["result"]["clearanceMm"], "collision clearance"),
            tolerance,
            "collision clearance",
        );
    }
}

#[test]
fn bodice_size12_cloth_matches_golden_fixture() {
    check_fixture(
        "bodice",
        "size12",
        include_str!("cloth_fixtures/bodice-size12.json"),
    );
}

#[test]
fn bodice_large24_cloth_matches_golden_fixture() {
    check_fixture(
        "bodice",
        "large24",
        include_str!("cloth_fixtures/bodice-large24.json"),
    );
}

#[test]
fn skirt_size12_cloth_matches_golden_fixture() {
    check_fixture(
        "skirt",
        "size12",
        include_str!("cloth_fixtures/skirt-size12.json"),
    );
}

#[test]
fn skirt_large24_cloth_matches_golden_fixture() {
    check_fixture(
        "skirt",
        "large24",
        include_str!("cloth_fixtures/skirt-large24.json"),
    );
}
