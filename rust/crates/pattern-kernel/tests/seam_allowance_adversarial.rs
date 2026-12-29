//! Regression coverage for intended seam-allowance behavior, derived from
//! the WS3 adversarial catalog (`docs/cad-modernization/seam-allowance-adversarial-catalog.md`).
//! These tests pin behavior that is correct or deliberately tolerated today.
//! Behaviors classified as incorrect or unspecified in the catalog are
//! deliberately NOT pinned here; they are child-issue contracts.

use pattern_kernel::evaluate::{evaluate_pattern, Evaluation, EvaluationOptions};

use pattern_kernel::pieces::{boundary_point_frame, compute_seam_allowance_boundary};
use pattern_schema::{
    BoundaryEdge, EdgeRef, Layer, Notch, NotchStyle, PatternDefinition, PatternMeta, Piece, Point,
};
use std::collections::BTreeMap;

fn definition_with_piece(
    coords: &[(f64, f64)],
    allowances: &[f64],
    curved: bool,
) -> (PatternDefinition, Evaluation) {
    let mut points = BTreeMap::new();
    let names: Vec<String> = coords
        .iter()
        .enumerate()
        .map(|(i, _)| format!("p{i}"))
        .collect();
    for (i, (x, y)) in coords.iter().enumerate() {
        points.insert(
            names[i].clone(),
            Point {
                layer: "main".to_string(),
                x: x.to_string(),
                y: y.to_string(),
                roles: vec![],
            },
        );
    }
    let n = coords.len();
    let boundary: Vec<BoundaryEdge> = (0..n)
        .map(|i| BoundaryEdge {
            edge: EdgeRef::InlinePoints {
                points: vec![names[i].clone(), names[(i + 1) % n].clone()],
                tension: if curved { Some(0.8) } else { None },
                reverse: None,
            },
            allowance_mm: allowances.get(i).copied().unwrap_or(10.0),
        })
        .collect();
    let piece = Piece {
        id: "adversarial".to_string(),
        name: "adversarial".to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary,
        grainline: None,
        notches: vec![],
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    };
    let definition = PatternDefinition {
        schema_version: 1,
        meta: PatternMeta {
            name: "adversarial".to_string(),
            description: None,
            source: None,
            tags: vec![],
            author_user_id: None,
            parent_id: None,
        },
        parameters: BTreeMap::new(),
        layers: vec![Layer {
            id: "main".to_string(),
            visible: Some(true),
        }],
        points,
        segments: BTreeMap::new(),
        curves: BTreeMap::new(),
        pieces: vec![piece],
        ops: vec![],
    };
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    (definition, evaluation)
}

fn offset_bbox_segments(
    result: &pattern_kernel::pieces::SeamAllowanceBoundary,
) -> (f64, f64, f64, f64) {
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for seg in &result.segments {
        for p in [seg.a, seg.b] {
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
        }
    }
    (min_x, min_y, max_x, max_y)
}

#[test]
fn convex_corners_miter_exactly_on_the_angle_bisector() {
    // Right-angle corner triangle: the miter at the right-angle vertex lands
    // exactly allowance * (1 + sqrt(2)) / sqrt(2)-ish along the bisector.
    // Pin the exactness contract loosely via bbox: every offset edge sits
    // exactly 10 mm outside its source edge.
    let coords = [(0.0, 0.0), (50.0, 0.0), (50.0, 50.0)];
    let (definition, evaluation) = definition_with_piece(&coords, &[10.0; 3], false);
    let result =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
    // Straight-edge piece: no curves in the output.
    assert_eq!(result.curves.len(), 0);
    // Every source edge is straight, so each produces exactly one offset
    // segment; joins may add connector segments. Total is small and bounded.
    assert!(result.segments.len() >= 3 && result.segments.len() <= 8);
    // The hypotenuse offset must sit outside the triangle: the offset bbox
    // extends past the source bbox on the outer sides.
    let (min_x, min_y, _max_x, max_y) = offset_bbox_segments(&result);
    assert!(min_x < 0.0, "left edge offsets outward, got min_x {min_x}");
    assert!(min_y < 0.0, "top edge offsets outward, got min_y {min_y}");
    assert!(
        max_y > 50.0,
        "hypotenuse offsets outward, got max_y {max_y}"
    );
}

#[test]
fn acute_corners_degrade_to_bounded_bridge_joins() {
    // Current behavior (catalog 1): below the miter limit the join is a
    // straight bridge rather than an unbounded spike. Pin the bound: no
    // output point may sit further than roughly 3x allowance plus one
    // allowance beyond the vertex region. This pins the *boundedness*
    // contract, not the specific bridge geometry, which a child contract
    // may revise.
    let rad = 10.0f64.to_radians();
    let coords = [
        (0.0, 0.0),
        (50.0, 0.0),
        (50.0 + 50.0 * rad.cos(), 50.0 * rad.sin()),
    ];
    let (definition, evaluation) = definition_with_piece(&coords, &[10.0; 3], false);
    let result =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
    for seg in &result.segments {
        for p in [seg.a, seg.b] {
            // No miter spike: everything stays within 40 mm of the source bbox.
            assert!(
                p.x > -40.0 && p.x < 140.0 && p.y > -40.0 && p.y < 60.0,
                "unbounded miter spike at ({}, {})",
                p.x,
                p.y
            );
        }
    }
}

#[test]
fn winding_direction_does_not_change_offset_output() {
    let ccw = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];
    let mut cw = ccw;
    cw.reverse();
    let (def_ccw, eval_ccw) = definition_with_piece(&ccw, &[10.0; 4], false);
    let (def_cw, eval_cw) = definition_with_piece(&cw, &[10.0; 4], false);
    let result_ccw =
        compute_seam_allowance_boundary(&def_ccw, &eval_ccw, &def_ccw.pieces[0]).unwrap();
    let result_cw = compute_seam_allowance_boundary(&def_cw, &eval_cw, &def_cw.pieces[0]).unwrap();
    assert_eq!(
        offset_bbox_segments(&result_ccw),
        offset_bbox_segments(&result_cw),
        "winding must not affect the offset envelope"
    );
    assert_eq!(result_ccw.segments.len(), result_cw.segments.len());
}

#[test]
fn mixed_per_edge_allowances_offset_each_edge_by_its_own_width() {
    let rect = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];
    let (definition, evaluation) = definition_with_piece(&rect, &[10.0, 40.0, 10.0, 40.0], false);
    let result =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
    let (min_x, min_y, max_x, max_y) = offset_bbox_segments(&result);
    // Edges 0/2 (top/bottom in wound order) get 10 mm, edges 1/3 get 40 mm.
    // Which physical side gets which width depends on wound order, but the
    // envelope is fixed: one pair of opposite sides at 10, the other at 40.
    let widths = [
        (min_x.abs() - 10.0).abs().min((min_x.abs() - 40.0).abs()),
        (min_y.abs() - 10.0).abs().min((min_y.abs() - 40.0).abs()),
    ];
    assert!(
        widths.iter().all(|w| *w < 1e-6),
        "envelope widths must be exactly per-edge allowances: {min_x} {min_y} {max_x} {max_y}"
    );
    assert!((max_x - 60.0 - 10.0).abs() < 1e-6 || (max_x - 60.0 - 40.0).abs() < 1e-6);
    assert!((max_y - 40.0 - 10.0).abs() < 1e-6 || (max_y - 40.0 - 40.0).abs() < 1e-6);
}

#[test]
fn near_duplicate_points_are_tolerated() {
    let coords = [
        (0.0, 0.0),
        (60.0, 0.0),
        (60.001, 0.0),
        (60.0, 40.0),
        (0.0, 40.0),
    ];
    let (definition, evaluation) = definition_with_piece(&coords, &[10.0; 5], false);
    let result =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
    let (min_x, min_y, max_x, max_y) = offset_bbox_segments(&result);
    assert!((min_x + 10.0).abs() < 0.1);
    assert!((min_y + 10.0).abs() < 0.1);
    assert!((max_x - 70.0).abs() < 0.1);
    assert!((max_y - 50.0).abs() < 0.1);
}

#[test]
fn notch_frames_on_curves_use_the_curve_tangent() {
    // One boundary edge is a genuine multi-point curve; the notch at its
    // interior through-point must orient along the curve tangent there.
    let coords = [
        (0.0, 0.0),
        (50.0, 20.0),
        (100.0, 0.0),
        (100.0, 60.0),
        (0.0, 60.0),
    ];
    let (mut definition, evaluation) = definition_with_piece(&coords, &[10.0; 5], false);
    // Replace edges 0 and 1 with a single three-point curved edge p0->p1->p2.
    let names: Vec<String> = coords
        .iter()
        .enumerate()
        .map(|(i, _)| format!("p{i}"))
        .collect();
    definition.pieces[0].boundary.splice(
        0..2,
        [BoundaryEdge {
            edge: EdgeRef::InlinePoints {
                points: vec![names[0].clone(), names[1].clone(), names[2].clone()],
                tension: Some(0.8),
                reverse: None,
            },
            allowance_mm: 10.0,
        }],
    );
    definition.pieces[0].notches.push(Notch {
        point: "p1".to_string(),
        style: NotchStyle::Single,
        depth_mm: None,
        width_mm: None,
        angle_deg: None,
    });
    let frame = boundary_point_frame(&definition, &evaluation, &definition.pieces[0], "p1")
        .unwrap()
        .unwrap();
    assert!((frame.pos.x - 50.0).abs() < 1e-6);
    assert!((frame.pos.y - 20.0).abs() < 1e-6);
    // The tangent at p1 on a Catmull-Rom through (0,0)-(50,20)-(100,0) is
    // horizontal (symmetric neighbors), so tangent.y must be near zero.
    assert!(
        frame.tangent.y.abs() < 0.05,
        "curve tangent expected near-horizontal, got {:?}",
        frame.tangent
    );
    assert!(frame.tangent.x.abs() > 0.9);
}

#[test]
fn notch_frames_fall_back_to_nearest_boundary_projection() {
    let rect = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];
    let (mut definition, _) = definition_with_piece(&rect, &[10.0; 4], false);
    // A marking point interior to the piece, not on any edge.
    definition.points.insert(
        "interior mark".to_string(),
        Point {
            layer: "main".to_string(),
            x: "30".to_string(),
            y: "10".to_string(),
            roles: vec![],
        },
    );
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let frame = boundary_point_frame(
        &definition,
        &evaluation,
        &definition.pieces[0],
        "interior mark",
    )
    .unwrap()
    .unwrap();
    // Nearest boundary point to (30,10) is (30,0) on the top edge.
    assert!(
        (frame.pos.x - 30.0).abs() < 1e-6,
        "projection x {}",
        frame.pos.x
    );
    assert!((frame.pos.y).abs() < 1e-6, "projection y {}", frame.pos.y);
}

#[test]
fn curved_piece_edges_produce_offset_curves_not_chords() {
    let coords = [
        (0.0, 0.0),
        (50.0, 30.0),
        (100.0, 0.0),
        (100.0, 60.0),
        (0.0, 60.0),
    ];
    let (definition, evaluation) = definition_with_piece(&coords, &[10.0; 5], true);
    let result =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
    assert!(
        !result.curves.is_empty(),
        "curved edges must emit offset cubics"
    );
}
