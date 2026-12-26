use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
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

fn expect_invalid(definition: &PatternDefinition, fragment: &str) {
    let error = evaluate_pattern(definition, &EvaluationOptions::default())
        .err()
        .unwrap_or_else(|| panic!("expected validation failure containing {fragment:?}"));
    assert!(
        error.to_string().contains(fragment),
        "error {error} does not contain {fragment:?}"
    );
}

fn with_ops(ops: Vec<OpInvocation>) -> PatternDefinition {
    let mut definition = asset("skirt.json");
    definition.ops = ops;
    definition
}

#[test]
fn unknown_op_kind_is_rejected() {
    expect_invalid(
        &with_ops(vec![op("gathering", json!({}))]),
        "Unknown op kind",
    );
}

#[test]
fn empty_op_kind_is_rejected() {
    expect_invalid(&with_ops(vec![op("", json!({}))]), "cannot be empty");
}

#[test]
fn unsupported_param_key_is_rejected() {
    expect_invalid(
        &with_ops(vec![op("slit", json!({"piece": "Back", "surprise": 1}))]),
        "unsupported param",
    );
}

#[test]
fn non_numeric_measurement_param_is_rejected() {
    expect_invalid(
        &with_ops(vec![op(
            "slit",
            json!({"piece": "Back", "slitDepthMm": "deep"}),
        )]),
        "must be a number",
    );
}

#[test]
fn magnitude_over_platform_limit_is_rejected() {
    expect_invalid(
        &with_ops(vec![op(
            "slit",
            json!({"piece": "Back", "slitDepthMm": 100_001}),
        )]),
        "platform limit",
    );
    expect_invalid(
        &with_ops(vec![op(
            "slit",
            json!({"piece": "Back", "slitDepthMm": -100_001}),
        )]),
        "platform limit",
    );
}

#[test]
fn oversized_and_empty_arrays_are_rejected() {
    let many = vec!["hem"; 33];
    expect_invalid(
        &with_ops(vec![op(
            "shiftPoints",
            json!({"pieces": ["Back"], "pointRoles": many, "dxMm": 1, "dyMm": 0}),
        )]),
        "between 1 and 32",
    );
    expect_invalid(
        &with_ops(vec![op(
            "shiftPoints",
            json!({"pieces": [], "pointRoles": ["hem"], "dxMm": 1, "dyMm": 0}),
        )]),
        "between 1 and 32",
    );
}

#[test]
fn oversized_strings_are_rejected() {
    let long = "x".repeat(201);
    expect_invalid(
        &with_ops(vec![op("slit", json!({"piece": long}))]),
        "exceeds 200 characters",
    );
}

#[test]
fn invalid_neckline_style_is_rejected() {
    let mut definition = asset("bodice.json");
    definition.ops = vec![op("neckline", json!({"style": "scoop"}))];
    expect_invalid(&definition, "\"curve\" or \"v\"");
}

#[test]
fn shift_points_requires_point_roles() {
    expect_invalid(
        &with_ops(vec![op(
            "shiftPoints",
            json!({"pieces": ["Back"], "dxMm": 1, "dyMm": 0}),
        )]),
        "pointRoles",
    );
}

#[test]
fn ruffle_requires_piece_even_with_null_params() {
    expect_invalid(
        &with_ops(vec![op("ruffle", serde_json::Value::Null)]),
        "requires a \"piece\" parameter",
    );
    expect_invalid(
        &with_ops(vec![op("ruffle", json!({"fullness": 2}))]),
        "requires a \"piece\" parameter",
    );
}

#[test]
fn non_object_params_are_rejected() {
    expect_invalid(
        &with_ops(vec![op("slit", json!(42))]),
        "params must be an object",
    );
}

#[test]
fn more_than_32_ops_are_rejected() {
    let ops = (0..33)
        .map(|_| op("slit", json!({"piece": "Back"})))
        .collect::<Vec<_>>();
    expect_invalid(&with_ops(ops), "limited to 32 ops");
}

#[test]
fn exactly_32_noop_shift_ops_are_accepted() {
    // Zero-magnitude shifts are valid no-ops; this exercises the upper boundary
    // of the op count limit without hitting expansion entity budgets.
    let ops = (0..32)
        .map(|_| {
            op(
                "shiftPoints",
                json!({"pieces": ["Back"], "pointRoles": ["hem"], "dxMm": 0, "dyMm": 0}),
            )
        })
        .collect::<Vec<_>>();
    let definition = with_ops(ops);
    evaluate_pattern(&definition, &EvaluationOptions::default())
        .expect("32 valid ops must evaluate");
}

#[test]
fn ops_on_unknown_piece_are_deterministic_noops_not_errors() {
    let definition = with_ops(vec![op("slit", json!({"piece": "Does Not Exist"}))]);
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default())
        .expect("missing piece targets must not error");
    assert!(!evaluation.points.keys().any(|name| name.starts_with("S0")));
}
