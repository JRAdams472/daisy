use pattern_kernel::api::{perform_preview_work, PreviewWorkRequest};
use pattern_kernel::assemble::{assemble_garment, PieceRegion, SeamKind};
use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_schema::PatternDefinition;
use std::collections::BTreeMap;

const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn definition(source: &str) -> PatternDefinition {
    serde_json::from_str(source).expect("canonical definition must parse")
}

fn bodice_measurements() -> BTreeMap<String, f64> {
    [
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
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn skirt_measurements() -> BTreeMap<String, f64> {
    [
        ("waist", 680.0),
        ("hip", 960.0),
        ("hipDepth", 206.0),
        ("skirtLength", 600.0),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn preview(
    source: &str,
    measurements: BTreeMap<String, f64>,
) -> pattern_kernel::wrap::GarmentPreview {
    perform_preview_work(PreviewWorkRequest {
        pattern: definition(source),
        evaluation: EvaluationOptions {
            overrides: measurements,
            ..EvaluationOptions::default()
        },
        preview: Default::default(),
    })
    .expect("canonical preview must build")
    .preview
}

fn assembly(
    source: &str,
    measurements: BTreeMap<String, f64>,
) -> pattern_kernel::assemble::GarmentAssembly {
    let pattern = definition(source);
    let evaluation = evaluate_pattern(
        &pattern,
        &EvaluationOptions {
            overrides: measurements,
            ..EvaluationOptions::default()
        },
    )
    .expect("canonical definition must evaluate");
    assemble_garment(&pattern, &evaluation).expect("canonical assembly must build")
}

#[test]
fn skirt_preview_emits_retessellatable_meshes_and_exact_side_topology() {
    let preview = preview(SKIRT, skirt_measurements());
    assert_eq!(preview.pieces.len(), 4);
    assert!(!preview.form.vertices.is_empty());
    assert!(!preview.form.triangles.is_empty());
    assert!(preview
        .pieces
        .iter()
        .all(|piece| piece.parameterization.retessellatable));
    assert!(preview
        .pieces
        .iter()
        .all(|piece| piece.mesh.triangles.len() > 500));

    let side_seams = preview
        .topology
        .mated_seams
        .iter()
        .filter(|seam| seam.kind == SeamKind::SideSeam)
        .collect::<Vec<_>>();
    assert_eq!(side_seams.len(), 2);
    for seam in side_seams {
        assert_eq!(seam.correspondence.len(), 32);
        assert!(
            seam.mean_distance_mm < 0.001,
            "side seam mean distance was {}",
            seam.mean_distance_mm
        );
        assert!(
            seam.max_distance_mm < 0.001,
            "side seam max distance was {}",
            seam.max_distance_mm
        );
    }
}

#[test]
fn bodice_preview_emits_side_and_shoulder_correspondence() {
    let preview = preview(BODICE, bodice_measurements());
    assert_eq!(preview.pieces.len(), 4);
    assert_eq!(preview.topology.mated_seams.len(), 4);
    for seam in &preview.topology.mated_seams {
        assert_eq!(seam.correspondence.len(), 32);
        assert!(seam.mean_distance_mm.is_finite());
        assert!(seam.max_distance_mm.is_finite());
    }
    assert!(preview
        .topology
        .mated_seams
        .iter()
        .filter(|seam| seam.kind == SeamKind::SideSeam)
        .all(|seam| seam.mean_distance_mm < 0.001));
    let shoulder_seams = preview
        .topology
        .mated_seams
        .iter()
        .filter(|seam| seam.kind == SeamKind::Shoulder)
        .collect::<Vec<_>>();
    assert_eq!(shoulder_seams.len(), 2);
    assert!(shoulder_seams
        .iter()
        .all(|seam| seam.mean_distance_mm < 0.001 && seam.max_distance_mm < 0.001));
    assert_eq!(preview.diagnostics.shoulder_alignment.len(), 2);
    assert!(preview
        .diagnostics
        .shoulder_alignment
        .iter()
        .all(|alignment| alignment.back_max_displacement_mm.is_finite()));
    assert!(preview
        .pieces
        .iter()
        .all(|piece| piece.parameterization.row_widths_mm.len() == 33));
}

#[test]
fn reversed_front_shoulder_dart_legs_form_a_local_closure_model() {
    let assembly = assembly(BODICE, bodice_measurements());
    let front = assembly
        .pieces
        .iter()
        .find(|piece| piece.region == PieceRegion::Front)
        .expect("front piece must assemble");
    assert_eq!(front.dart_intakes.len(), 1);
    let dart = &front.dart_intakes[0];
    assert!((dart.width_mm - 70.0).abs() < 0.001);
    assert!(dart.root_y_mm.abs() < 0.001);
    assert!((dart.tip_y_mm - 255.0).abs() < 0.001);

    // At the shoulder root the intake occupies u 65..135 in centre-outward
    // coordinates. Closing it moves fabric outside the dart in by the full 70mm
    // instead of proportionally smearing that intake across the whole piece.
    assert!((front.sewn_u_at(100.0, 0.0) - 65.0).abs() < 0.001);
    assert!((front.sewn_u_at(135.0, 0.0) - 65.0).abs() < 0.001);
    assert!((front.sewn_u_at(205.0, 0.0) - 135.0).abs() < 0.001);
}

#[test]
fn non_canonical_piece_layout_returns_controlled_error() {
    let mut pattern = definition(SKIRT);
    for piece in &mut pattern.pieces {
        piece.boundary.clear();
    }
    let result = perform_preview_work(PreviewWorkRequest {
        pattern,
        evaluation: EvaluationOptions {
            overrides: skirt_measurements(),
            ..EvaluationOptions::default()
        },
        preview: Default::default(),
    });
    assert!(result.is_err());
}
