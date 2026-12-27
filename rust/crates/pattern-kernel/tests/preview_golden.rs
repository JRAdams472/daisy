use pattern_kernel::api::{perform_preview_work, PreviewWorkRequest};
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_kernel::wrap::GarmentPreview;
use pattern_schema::PatternDefinition;
use serde_json::Value;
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
        _ => unreachable!("unknown preview fixture case"),
    };
    values
        .iter()
        .map(|(name, value)| (name.to_string(), *value))
        .collect()
}

fn preview(garment: &str, profile: &str) -> GarmentPreview {
    let source = match garment {
        "bodice" => BODICE,
        "skirt" => SKIRT,
        _ => unreachable!("unknown preview garment"),
    };
    perform_preview_work(PreviewWorkRequest {
        pattern: definition(source),
        evaluation: EvaluationOptions {
            overrides: measurements(garment, profile),
            ..EvaluationOptions::default()
        },
        preview: Default::default(),
    })
    .expect("canonical preview must build")
    .preview
}

fn expect_number(value: &Value, context: &str) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("{context} must be a number"))
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, context: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{context}: expected {expected}, got {actual}, tolerance {tolerance}"
    );
}

fn assert_mesh_close(
    actual: &pattern_kernel::form::Mesh,
    expected: &Value,
    tolerance: f64,
    context: &str,
) {
    let vertices = expected["vertices"].as_array().expect("fixture vertices");
    let triangles = expected["triangles"].as_array().expect("fixture triangles");
    assert_eq!(
        actual.vertices.len(),
        vertices.len(),
        "{context} vertex count"
    );
    assert_eq!(
        actual.triangles.len(),
        triangles.len(),
        "{context} triangle count"
    );
    for (index, (actual_vertex, expected_vertex)) in
        actual.vertices.iter().zip(vertices.iter()).enumerate()
    {
        let expected = expected_vertex.as_array().expect("fixture vertex");
        assert_close(
            actual_vertex.x,
            expect_number(&expected[0], "vertex x"),
            tolerance,
            &format!("{context} vertex {index} x"),
        );
        assert_close(
            actual_vertex.y,
            expect_number(&expected[1], "vertex y"),
            tolerance,
            &format!("{context} vertex {index} y"),
        );
        assert_close(
            actual_vertex.z,
            expect_number(&expected[2], "vertex z"),
            tolerance,
            &format!("{context} vertex {index} z"),
        );
    }
    for (index, (actual_triangle, expected_triangle)) in
        actual.triangles.iter().zip(triangles.iter()).enumerate()
    {
        let expected = expected_triangle.as_array().expect("fixture triangle");
        assert_eq!(
            *actual_triangle,
            [
                expected[0].as_u64().expect("triangle index") as usize,
                expected[1].as_u64().expect("triangle index") as usize,
                expected[2].as_u64().expect("triangle index") as usize,
            ],
            "{context} triangle {index}"
        );
    }
}

fn check_fixture(garment: &str, profile: &str, fixture_json: &str) {
    let fixture: Value = serde_json::from_str(fixture_json).expect("preview fixture parses");
    assert_eq!(fixture["fixtureVersion"], 1);
    assert_eq!(fixture["garment"], garment);
    assert_eq!(fixture["profile"], profile);
    assert_eq!(fixture["syntheticMeasurementsOnly"], true);
    assert!(fixture["regeneration"]
        .as_str()
        .expect("regeneration instructions")
        .contains("generate_preview_fixtures.py"));
    let tolerance = expect_number(&fixture["toleranceMm"], "fixture tolerance");
    assert!(tolerance > 0.0);
    let actual = preview(garment, profile);

    assert_eq!(
        actual.diagnostics.contract.mode,
        pattern_kernel::wrap::PreviewMode::FastGeometric
    );
    assert!(actual.diagnostics.contract.approximate_fit_visualization);
    assert!(!actual.diagnostics.contract.cloth_simulation);

    assert_mesh_close(&actual.form, &fixture["form"], tolerance, "form");
    let expected_pieces = fixture["pieces"].as_array().expect("fixture pieces");
    assert_eq!(actual.pieces.len(), expected_pieces.len(), "piece count");
    for (piece, expected_piece) in actual.pieces.iter().zip(expected_pieces.iter()) {
        assert_eq!(piece.piece_id, expected_piece["pieceId"]);
        assert_eq!(piece.instance_id, expected_piece["instanceId"]);
        assert_eq!(
            piece.parameterization.rows,
            expected_piece["parameterization"]["rows"]
        );
        assert_eq!(
            piece.parameterization.columns,
            expected_piece["parameterization"]["columns"]
        );
        assert_eq!(
            piece.parameterization.retessellatable,
            expected_piece["parameterization"]["retessellatable"]
        );
        assert_mesh_close(
            &piece.mesh,
            &expected_piece["mesh"],
            tolerance,
            &piece.instance_id,
        );
    }

    let expected_seams = fixture["seams"].as_array().expect("fixture seams");
    assert_eq!(actual.topology.mated_seams.len(), expected_seams.len());
    for (seam, expected) in actual
        .topology
        .mated_seams
        .iter()
        .zip(expected_seams.iter())
    {
        assert_eq!(seam.correspondence.len(), expected["correspondenceCount"]);
        assert_close(
            seam.mean_distance_mm,
            expect_number(&expected["meanDistanceMm"], "seam mean"),
            tolerance,
            "seam mean distance",
        );
        assert_close(
            seam.max_distance_mm,
            expect_number(&expected["maxDistanceMm"], "seam max"),
            tolerance,
            "seam max distance",
        );
        assert!(seam.mean_distance_mm < 1e-6);
        assert!(seam.max_distance_mm < 1e-6);
    }

    let expected_constraints = fixture["seamConstraints"]
        .as_array()
        .expect("fixture seam constraints");
    assert_eq!(
        actual.diagnostics.seam_constraints.len(),
        expected_constraints.len()
    );
    for (constraint, expected) in actual
        .diagnostics
        .seam_constraints
        .iter()
        .zip(expected_constraints.iter())
    {
        assert_eq!(constraint.sample_count, expected["sampleCount"]);
        for (actual_value, key) in [
            (
                constraint.pre_constraint_mean_distance_mm,
                "preConstraintMeanDistanceMm",
            ),
            (
                constraint.pre_constraint_max_distance_mm,
                "preConstraintMaxDistanceMm",
            ),
            (
                constraint.post_constraint_mean_distance_mm,
                "postConstraintMeanDistanceMm",
            ),
            (
                constraint.post_constraint_max_distance_mm,
                "postConstraintMaxDistanceMm",
            ),
            (constraint.back_mean_correction_mm, "backMeanCorrectionMm"),
            (constraint.back_max_correction_mm, "backMaxCorrectionMm"),
            (constraint.front_mean_correction_mm, "frontMeanCorrectionMm"),
            (constraint.front_max_correction_mm, "frontMaxCorrectionMm"),
        ] {
            assert_close(
                actual_value,
                expect_number(&expected[key], key),
                tolerance.max(0.001),
                key,
            );
        }
    }
}

#[test]
fn bodice_size12_matches_golden_mesh_fixture() {
    check_fixture(
        "bodice",
        "size12",
        include_str!("preview_fixtures/bodice-size12.json"),
    );
}

#[test]
fn bodice_large24_matches_golden_mesh_fixture() {
    check_fixture(
        "bodice",
        "large24",
        include_str!("preview_fixtures/bodice-large24.json"),
    );
}

#[test]
fn skirt_size12_matches_golden_mesh_fixture() {
    check_fixture(
        "skirt",
        "size12",
        include_str!("preview_fixtures/skirt-size12.json"),
    );
}

#[test]
fn skirt_large24_matches_golden_mesh_fixture() {
    check_fixture(
        "skirt",
        "large24",
        include_str!("preview_fixtures/skirt-large24.json"),
    );
}
