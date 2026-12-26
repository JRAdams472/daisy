use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_schema::{OpInvocation, PatternDefinition};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Fixture {
    profile: String,
    cases: Vec<FixtureCase>,
}

#[derive(Deserialize)]
struct FixtureCase {
    name: String,
    base: String,
    measurements: BTreeMap<String, f64>,
    ops: Vec<FixtureOp>,
    points: BTreeMap<String, FixturePoint>,
}

#[derive(Deserialize)]
struct FixtureOp {
    kind: String,
    params: serde_json::Value,
}

#[derive(Deserialize)]
struct FixturePoint {
    x: f64,
    y: f64,
}

fn fixture(name: &str) -> Fixture {
    let path = format!("{}/../../../data/golden/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn asset(name: &str) -> PatternDefinition {
    let path = format!(
        "{}/../../../data/patterns/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn run_fixture(file: &str) {
    let fixture = fixture(file);
    for case in &fixture.cases {
        let mut definition = asset(&format!("{}.json", case.base));
        definition.ops = case
            .ops
            .iter()
            .map(|op| OpInvocation {
                kind: op.kind.clone(),
                params: op.params.clone(),
            })
            .collect();
        let options = EvaluationOptions {
            overrides: case.measurements.clone(),
            ..EvaluationOptions::default()
        };
        let evaluation = evaluate_pattern(&definition, &options).unwrap_or_else(|error| {
            panic!(
                "{}:{}: evaluation failed: {error}",
                fixture.profile, case.name
            )
        });
        let mut missing = Vec::new();
        let mut mismatched = Vec::new();
        for (name, expected) in &case.points {
            let Some(actual) = evaluation.points.get(name) else {
                missing.push(name.clone());
                continue;
            };
            let dx = (actual.x - expected.x).abs();
            let dy = (actual.y - expected.y).abs();
            if dx > 0.05 || dy > 0.05 {
                mismatched.push(format!(
                    "{name}: expected ({:.4}, {:.4}) got ({:.4}, {:.4})",
                    expected.x, expected.y, actual.x, actual.y
                ));
            }
        }
        assert!(
            missing.is_empty(),
            "{}:{}: {} fixture points missing in Daisy output: {:?}",
            fixture.profile,
            case.name,
            missing.len(),
            missing
        );
        assert!(
            mismatched.is_empty(),
            "{}:{}: {} points mismatch:\n{}",
            fixture.profile,
            case.name,
            mismatched.len(),
            mismatched.join("\n")
        );
    }
}

#[test]
fn ops_reproduce_v1_golden_size12() {
    run_fixture("ops-size12.json");
}

#[test]
fn ops_reproduce_v1_golden_large() {
    run_fixture("ops-large.json");
}
