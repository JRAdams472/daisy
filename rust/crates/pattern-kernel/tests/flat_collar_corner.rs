//! Regression coverage for the flatCollar corner defect (issue #49).
//!
//! Two defect classes are pinned here:
//!
//! 1. Endpoint degeneration: neckline curvature near CB compresses the outer
//!    offset curve's advance so severely that the first outer step reverses
//!    backwards-up across the CB closing edge (the canonical "hook"). The
//!    exterior-sample probe below detects any outer sample lying beyond the
//!    closing edge.
//! 2. Per-sample sign selection: the pre-fix implementation chose the offset
//!    side per sample with a centroid-side dot test, which flipped sign
//!    mid-edge in larger profiles and constructed the CF end of the collar on
//!    the wrong side. The aggregate winding decision must produce a uniform
//!    side; the ops goldens pin the exact corrected CF geometry in both size
//!    profiles, and the exterior probe must hold in both.

use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::ops::expand_pattern_ops;
use pattern_kernel::pieces::validate_piece_boundary_simple;
use pattern_schema::OpInvocation;
use serde_json::json;

fn collar_evaluation(
    overrides: &[(&str, f64)],
) -> (
    pattern_schema::PatternDefinition,
    pattern_kernel::evaluate::Evaluation,
) {
    let path = format!(
        "{}/../../../data/patterns/bodice.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut definition: pattern_schema::PatternDefinition =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    definition.ops.push(OpInvocation {
        kind: "flatCollar".to_string(),
        params: json!({}),
    });
    let mut options = EvaluationOptions::default();
    for (key, value) in overrides {
        options.overrides.insert(key.to_string(), *value);
    }
    let expanded = expand_pattern_ops(&definition, &options).unwrap();
    let evaluation = evaluate_pattern(&expanded, &options).unwrap();
    (expanded, evaluation)
}

/// Count outer-edge samples lying strictly beyond the CB closing edge, using
/// the furthest outer sample to establish the interior side.
fn exterior_samples(evaluation: &pattern_kernel::evaluate::Evaluation) -> usize {
    let get = |label: &str| evaluation.points.get(label).copied().unwrap();
    let inner_cb = get("FC Inner CB");
    let outer_cb = get("FC Outer CB");
    let dir_x = inner_cb.x - outer_cb.x;
    let dir_y = inner_cb.y - outer_cb.y;
    let outer_pts: Vec<(f64, f64)> = evaluation
        .points
        .iter()
        .filter(|(label, _)| label.starts_with("FC Outer"))
        .map(|(_, p)| (p.x, p.y))
        .collect();
    let mut ref_cross = 0.0;
    let mut ref_dist = 0.0;
    for (x, y) in &outer_pts {
        let rx = x - outer_cb.x;
        let ry = y - outer_cb.y;
        let d = rx.hypot(ry);
        if d > ref_dist {
            ref_dist = d;
            ref_cross = dir_x * ry - dir_y * rx;
        }
    }
    let interior_sign = ref_cross.signum();
    outer_pts
        .iter()
        .filter(|(x, y)| {
            let rx = x - outer_cb.x;
            let ry = y - outer_cb.y;
            (dir_x * ry - dir_y * rx) * interior_sign < -1e-9
        })
        .count()
}

fn assert_clean_corner(profile: &str, overrides: &[(&str, f64)]) {
    let (expanded, evaluation) = collar_evaluation(overrides);
    let piece = expanded
        .pieces
        .iter()
        .find(|piece| piece.name == "Flat Collar")
        .expect("flatCollar op must emit the Flat Collar piece");
    assert!(
        validate_piece_boundary_simple(&expanded, &evaluation, piece).is_ok(),
        "{profile}: collar piece boundary must be simple"
    );
    let exterior = exterior_samples(&evaluation);
    assert_eq!(
        exterior, 0,
        "{profile}: {exterior} outer-edge samples cross the CB closing edge"
    );
}

#[test]
fn collar_corner_is_clean_in_size12_profile() {
    assert_clean_corner("size12", &[]);
}

#[test]
fn collar_corner_is_clean_in_large_profile() {
    assert_clean_corner(
        "large",
        &[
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
            ("sleeveLength", 600.0),
            ("standHeight", 35.0),
        ],
    );
}

#[test]
fn collar_outer_cf_depends_on_measurement_scale() {
    // The per-sample sign defect only manifested in the larger profile; the
    // corrected CF construction must genuinely respond to the measurement
    // inputs rather than coincidentally matching across profiles.
    // (neckSize/shoulder drive the neckline; bust/waist do not.)
    let (_, small) = collar_evaluation(&[]);
    let (_, large) = collar_evaluation(&[("neckSize", 430.0), ("shoulder", 132.5)]);
    let small_cf = small.points.get("FC Outer CF").unwrap();
    let large_cf = large.points.get("FC Outer CF").unwrap();
    let dx = (small_cf.x - large_cf.x).abs();
    let dy = (small_cf.y - large_cf.y).abs();
    assert!(
        dx > 1.0 || dy > 1.0,
        "CF construction must differ across profiles: ({small_cf:?}) vs ({large_cf:?})"
    );
}
