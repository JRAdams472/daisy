use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::ops::expand_pattern_ops;
use pattern_kernel::pieces::validate_piece_closure;
use pattern_kernel::render::render_pattern;
use pattern_schema::{OpInvocation, PatternDefinition};
use serde_json::json;

fn asset(name: &str) -> PatternDefinition {
    let path = format!(
        "{}/../../../data/patterns/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn op(kind: &str, params: serde_json::Value) -> OpInvocation {
    OpInvocation {
        kind: kind.to_string(),
        params,
    }
}

fn assert_valid_expansion(definition: &PatternDefinition) -> PatternDefinition {
    let expanded = expand_pattern_ops(definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("op expansion failed: {error}"));
    assert!(expanded.ops.is_empty());
    let evaluation = evaluate_pattern(definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("op evaluation failed: {error}"));
    for piece in &expanded.pieces {
        validate_piece_closure(&expanded, &evaluation, piece, 0.05)
            .unwrap_or_else(|error| panic!("piece {} failed closure: {error}", piece.id));
    }
    render_pattern(definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("op render failed: {error}"));
    expanded
}

fn evaluate_default(definition: &PatternDefinition) -> pattern_kernel::evaluate::Evaluation {
    evaluate_pattern(definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("evaluation failed: {error}"))
}

fn assert_point(evaluation: &pattern_kernel::evaluate::Evaluation, name: &str, x: f64, y: f64) {
    let actual = evaluation
        .points
        .get(name)
        .unwrap_or_else(|| panic!("missing point {name}"));
    assert!(
        (actual.x - x).abs() <= 0.01 && (actual.y - y).abs() <= 0.01,
        "{name}: expected ({x}, {y}), got ({}, {})",
        actual.x,
        actual.y
    );
}

#[test]
fn shift_points_moves_role_targeted_piece_points() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op(
        "shiftPoints",
        json!({"pieces": ["Front"], "pointRoles": ["shoulder"], "dxMm": 3, "dyMm": -2}),
    ));
    let base = evaluate_pattern(&asset("bodice.json"), &EvaluationOptions::default()).unwrap();
    let shifted = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    assert!((shifted.points["20"].x - base.points["20"].x - 3.0).abs() < 1e-6);
    assert!((shifted.points["20"].y - base.points["20"].y + 2.0).abs() < 1e-6);
    assert_valid_expansion(&definition);
}

#[test]
fn waist_darts_expand_into_valid_bodice_pieces() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("bodiceWaistDarts", json!({})));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .points
        .keys()
        .any(|name| name.starts_with("Back Waist Dart Root Side")));
    assert!(expanded
        .points
        .keys()
        .any(|name| name.starts_with("Front Waist Dart Root Side")));
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| !piece.dart_folds.is_empty()));
}

#[test]
fn sleeve_expands_into_valid_piece() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("sleeve", json!({"sizeIndex": 12})));
    let expanded = assert_valid_expansion(&definition);
    let sleeve = expanded
        .pieces
        .iter()
        .find(|piece| piece.name == "Sleeve")
        .unwrap();
    assert_eq!(sleeve.cut_quantity, 2);
    assert!(sleeve.mirror_pair);
    assert_eq!(sleeve.boundary.len(), 4);

    // The cap landmarks carry authored attachment semantics for the assembly
    // kernel: front/back discrimination on the notches and shoulder-junction
    // identity on the cap top. These roles are the correspondence data the
    // armscye ring join segments at.
    let landmark_roles = |discriminator: &str| {
        expanded
            .points
            .values()
            .filter(|point| {
                ["sleeve", "armscye", "notch", discriminator]
                    .iter()
                    .all(|role| point.roles.iter().any(|candidate| candidate == role))
            })
            .count()
    };
    assert_eq!(landmark_roles("front-armscye"), 1);
    assert_eq!(landmark_roles("back-armscye"), 1);
    assert_eq!(landmark_roles("shoulder"), 1);
}

#[test]
fn neckline_curve_expands_into_valid_bodice_pieces() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op(
        "neckline",
        json!({"frontDropMm": 45, "frontWidthMm": 12, "backDropMm": 12, "backWidthMm": 8}),
    ));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .points
        .keys()
        .any(|name| name.starts_with("N Front Neck")));
    assert!(expanded
        .points
        .keys()
        .any(|name| name.starts_with("N Back Neck")));
}

#[test]
fn neckline_v_style_uses_straight_front_neck() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op(
        "neckline",
        json!({"frontDropMm": 45, "frontWidthMm": 10, "style": "v"}),
    ));
    let expanded = assert_valid_expansion(&definition);
    let front = expanded
        .pieces
        .iter()
        .find(|piece| piece.name == "Front")
        .unwrap();
    assert!(front.boundary.iter().any(|edge| matches!(
        &edge.edge,
        pattern_schema::EdgeRef::InlinePoints { points, tension: None , .. }
            if points.len() == 2
                && points.iter().any(|point| point.starts_with("N Front Neck Side"))
                && points.iter().any(|point| point.starts_with("N Front Neck"))
    )));
}

#[test]
fn stand_collar_expands_into_valid_piece() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("standCollar", json!({})));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| piece.name == "Stand Collar"));
}

#[test]
fn flat_collar_expands_into_valid_piece() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("flatCollar", json!({})));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| piece.name == "Flat Collar"));
}

#[test]
fn ruffle_expands_into_valid_piece() {
    let mut definition = asset("skirt.json");
    definition.ops.push(op(
        "ruffle",
        json!({"piece": "Back", "fullness": 2, "depthMm": 60}),
    ));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| piece.name.starts_with("Ruffle")));
}

#[test]
fn slit_expands_into_valid_skirt_back() {
    let mut definition = asset("skirt.json");
    definition.ops.push(op("slit", json!({"piece": "Back"})));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded.points.keys().any(|name| name.starts_with("S0")));
    let back = expanded
        .pieces
        .iter()
        .find(|piece| piece.name == "Back")
        .unwrap();
    assert!(back.boundary.len() > asset("skirt.json").pieces[0].boundary.len());
}

#[test]
fn box_pleat_expands_into_valid_skirt_back() {
    let mut definition = asset("skirt.json");
    definition.ops.push(op(
        "boxPleat",
        json!({"piece": "Back", "positionMm": 120, "underlayMm": 25}),
    ));
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .points
        .keys()
        .any(|name| name.starts_with("BP Top Split")));
    let back = expanded
        .pieces
        .iter()
        .find(|piece| piece.name == "Back")
        .unwrap();
    assert!(back.dart_folds.len() >= 4);
}

#[test]
fn waist_darts_reproduce_v1_size12_positions() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("bodiceWaistDarts", json!({})));
    let evaluation = evaluate_default(&definition);
    for (name, x, y) in [
        ("Back Waist Dart Root Side", 112.5, 425.0),
        ("Back Waist Dart Root CB", 62.5, 425.0),
        ("Back Waist Dart Tip", 87.5, 285.0),
        ("Back Waist Dart Drill", 87.5, 297.0),
        ("Front Waist Dart Root Side", 373.75, 425.0),
        ("Front Waist Dart Root CF", 411.25, 425.0),
        ("Front Waist Dart Tip", 392.5, 290.0),
        ("Front Waist Dart Drill", 392.5, 302.0),
    ] {
        assert_point(&evaluation, name, x, y);
    }
}

#[test]
fn sleeve_reproduces_v1_size12_positions() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("sleeve", json!({})));
    let evaluation = evaluate_default(&definition);
    for (name, x, y) in [
        ("S5", -106.835626, 71.544973),
        ("S7", 0.0, 0.0),
        ("S9", 30.589037, 71.544973),
        ("S11", -204.984160, 71.544973),
        ("S12", 184.321592, 71.544973),
        ("S13", 0.0, 585.0),
        ("Sleeve Front Hollow", -155.909893, 81.544973),
        ("Sleeve Front Raise", -46.740446, 7.230415),
        ("Sleeve Back Raise", 24.489367, 31.841231),
        ("Sleeve Back Hollow", 107.455314, 79.044973),
        ("Sleeve Wrist Dip", -102.492080, 595.0),
        ("Sleeve Wrist Hollow", 92.160796, 575.0),
    ] {
        assert_point(&evaluation, name, x, y);
    }
}

#[test]
fn neckline_reproduces_v1_size12_positions_and_clamps() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op(
        "neckline",
        json!({"frontDropMm": 110, "frontWidthMm": 65, "backDropMm": 30, "backWidthMm": 20}),
    ));
    let evaluation = evaluate_default(&definition);
    for (name, x, y) in [
        ("N Front Neck Side", 360.0, 0.0),
        ("N Front Neck", 490.0, 180.0),
        ("N Front Neck Control", 451.0, 126.0),
        ("N Back Neck Side", 88.521345, 7.547170),
        ("N Back Neck", 0.0, 45.0),
        ("N Back Neck Control", 26.556404, 7.547170),
        ("Front Dart Mid", 357.5, 0.0),
    ] {
        assert_point(&evaluation, name, x, y);
    }

    let mut clamped = asset("bodice.json");
    clamped
        .ops
        .push(op("neckline", json!({"frontWidthMm": 500})));
    let evaluation = evaluate_default(&clamped);
    assert_point(
        &evaluation,
        "N Front Neck Side",
        evaluation.points["27"].x + 2.0,
        0.0,
    );
}

#[test]
fn stand_and_flat_collar_reproduce_v1_size12_positions() {
    let mut stand = asset("bodice.json");
    stand.ops.push(op("standCollar", json!({})));
    let evaluation = evaluate_default(&stand);
    for (name, x, y) in [
        ("C0", 0.0, -70.0),
        ("C1", 170.705452, -70.0),
        ("C0 Top", 0.0, -100.0),
        ("C1 Top", 170.705452, -100.0),
        ("C Shoulder Join", 75.180586, -70.0),
        ("C Grain CB", 0.0, -85.0),
        ("C Grain CF", 170.705452, -85.0),
    ] {
        assert_point(&evaluation, name, x, y);
    }

    let mut flat = asset("bodice.json");
    flat.ops.push(op("flatCollar", json!({})));
    let evaluation = evaluate_default(&flat);
    for (name, x, y) in [
        ("FC Inner CB", 0.0, -140.0),
        ("FC Inner Shoulder", 60.005124, -155.313569),
        ("FC Inner CF", 145.474268, -152.226802),
        ("FC Outer CB", -39.093929, -185.515544),
        ("FC Outer CF", 147.098410, -197.197483),
        ("FC CF Cap", 168.771679, -173.900072),
    ] {
        assert_point(&evaluation, name, x, y);
    }
}

// Golden positions reflect the reconciled registry reference body (#42):
// the skirt hip default unified to 940 (was 960), so hip-derived positions
// shifted by exact fractions of that -20 mm input change while waist-derived
// positions are unchanged. Verified non-regression: overriding hip back to
// 960 reproduces every pre-reconciliation position exactly.
#[test]
fn ruffle_and_slit_reproduce_v1_size12_positions() {
    let mut ruffle = asset("skirt.json");
    ruffle.ops.push(op("ruffle", json!({"piece": "Back"})));
    let evaluation = evaluate_default(&ruffle);
    for (name, x, y) in [
        ("R Seam L", 0.0, 660.0),
        ("R Seam R", 480.0, 660.0),
        ("R Hem R", 480.0, 720.0),
        ("R Hem L", 0.0, 720.0),
        ("R Gather Notch", 240.0, 660.0),
        ("R Grain L", 0.0, 690.0),
        ("R Grain R", 480.0, 690.0),
    ] {
        assert_point(&evaluation, name, x, y);
    }

    let mut slit = asset("skirt.json");
    slit.ops.push(op("slit", json!({"piece": "Back"})));
    let evaluation = evaluate_default(&slit);
    assert_point(&evaluation, "S0", 0.0, 420.0);
    assert_point(&evaluation, "S1", -70.0, 420.0);
    assert_point(&evaluation, "S2", -70.0, 600.0);
}

#[test]
fn box_pleat_reproduces_v1_size12_positions() {
    let mut definition = asset("skirt.json");
    definition
        .ops
        .push(op("boxPleat", json!({"piece": "Back"})));
    let evaluation = evaluate_default(&definition);
    for (name, x, y) in [
        ("BP Top Split", 120.0, -4.024080),
        ("BP Top Split R", 220.0, -4.024080),
        ("BP Hem Split", 120.000020, 600.0),
        ("BP Hem Split R", 220.000020, 600.0),
        ("Back Side Hem", 340.0, 600.0),
        ("Back Side Waist", 310.0, -12.0),
    ] {
        assert_point(&evaluation, name, x, y);
    }
}

#[test]
fn repeated_shift_points_compose_cumulatively() {
    let mut definition = asset("trouser.json");
    definition.ops.extend([
        op(
            "shiftPoints",
            json!({"pieces": ["Front", "Back"], "pointRoles": ["hem"], "dyMm": 10}),
        ),
        op(
            "shiftPoints",
            json!({"pieces": ["Front", "Back"], "pointRoles": ["hem"], "dyMm": 20}),
        ),
    ]);
    let evaluation = evaluate_default(&definition);
    assert!((evaluation.points["12"].y - 1070.0).abs() <= 0.01);
    assert!((evaluation.points["Hem Dip"].y - 1080.0).abs() <= 0.01);
}

#[test]
fn sleeve_output_feeds_ruffle() {
    let mut definition = asset("bodice.json");
    definition.ops.extend([
        op("sleeve", json!({})),
        op(
            "ruffle",
            json!({"piece": "Sleeve", "fullness": 1.5, "depthMm": 40}),
        ),
    ]);
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| piece.name == "Ruffle - Sleeve"));
}

#[test]
fn slit_and_box_pleat_compose_in_both_orders() {
    for first_slit in [true, false] {
        let slit_op = op("slit", json!({"piece": "Back"}));
        let box_op = op("boxPleat", json!({"piece": "Back"}));
        let mut definition = asset("skirt.json");
        if first_slit {
            definition.ops.extend([slit_op, box_op]);
        } else {
            definition.ops.extend([box_op, slit_op]);
        }
        let expanded = assert_valid_expansion(&definition);
        assert!(expanded.points.keys().any(|name| name.starts_with("S0")));
        assert!(expanded
            .points
            .keys()
            .any(|name| name.starts_with("BP Top Split")));
    }
}

#[test]
fn bodice_ops_compose_in_order() {
    let mut definition = asset("bodice.json");
    definition.ops.extend([
        op("bodiceWaistDarts", json!({})),
        op(
            "neckline",
            json!({"frontDropMm": 35, "frontWidthMm": 10, "backDropMm": 10, "backWidthMm": 5}),
        ),
        op("sleeve", json!({"sizeIndex": 12})),
        op("standCollar", json!({})),
    ]);
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded.pieces.iter().any(|piece| piece.name == "Sleeve"));
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| piece.name == "Stand Collar"));
}

#[test]
fn neckline_output_feeds_flat_collar() {
    let mut definition = asset("bodice.json");
    definition.ops.extend([
        op(
            "neckline",
            json!({"frontDropMm": 35, "frontWidthMm": 10, "backDropMm": 10, "backWidthMm": 5}),
        ),
        op("flatCollar", json!({})),
    ]);
    let expanded = assert_valid_expansion(&definition);
    assert!(expanded
        .points
        .keys()
        .any(|name| name.starts_with("FC Inner CB")));
    assert!(expanded
        .pieces
        .iter()
        .any(|piece| piece.name.contains("Collar")));
}

#[test]
fn sleeve_noops_on_degenerate_cap_geometry() {
    let mut definition = asset("bodice.json");
    definition.ops.push(op("sleeve", json!({})));
    let mut options = EvaluationOptions::default();
    // Deep armscye with a narrow back makes the cap diagonals shorter than
    // the bicep depth; v1 guards this as a no-op.
    for (key, value) in [
        ("bust", 1240.0),
        ("waist", 1120.0),
        ("hip", 1280.0),
        ("backWaistLength", 435.0),
        ("hipDepth", 220.0),
        ("armscyeDepth", 265.0),
        ("neckSize", 430.0),
        ("shoulder", 132.5),
        ("backWidth", 430.0),
        ("dart", 100.0),
        ("chest", 410.0),
        ("sizeIndex", 24.0),
    ] {
        options.overrides.insert(key.to_string(), value);
    }
    let evaluation =
        evaluate_pattern(&definition, &options).expect("degenerate cap must not error");
    assert!(!evaluation.points.contains_key("S7"));
    // The default profile is non-degenerate, proving the guard is measurement-driven.
    let baseline = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    assert!(baseline.points.contains_key("S7"));
}

#[test]
fn non_positive_op_dimensions_noop_without_error() {
    for (kind, params) in [
        ("slit", json!({"piece": "Back", "pleatDepthMm": 0})),
        (
            "ruffle",
            json!({"piece": "Back", "fullness": 0, "depthMm": 60}),
        ),
        ("boxPleat", json!({"piece": "Back", "underlayMm": -5})),
    ] {
        let mut definition = asset("skirt.json");
        definition.ops.push(op(kind, params));
        let expanded = assert_valid_expansion(&definition);
        assert!(!expanded.points.keys().any(|name| name.starts_with("S0")));
        assert!(!expanded
            .points
            .keys()
            .any(|name| name.starts_with("R Seam")));
        assert!(!expanded
            .points
            .keys()
            .any(|name| name.starts_with("BP Top Split")));
    }
}
