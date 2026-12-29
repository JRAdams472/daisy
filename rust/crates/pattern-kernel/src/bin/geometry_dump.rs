// Dumps full-precision evaluated geometry for a canonical pattern under given
// measurement overrides — the bitwise oracle for the #45 re-expression proof.
use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions, UnitSystem};
use pattern_schema::PatternDefinition;
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pattern_path = &args[1];
    let fixture_path = &args[2];
    let definition: PatternDefinition =
        serde_json::from_str(&fs::read_to_string(pattern_path).unwrap()).unwrap();
    let fixture: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(fixture_path).unwrap()).unwrap();
    let measurements: std::collections::BTreeMap<String, f64> =
        serde_json::from_value(fixture["measurements"].clone()).unwrap();
    let units = if fixture["units"].as_str() == Some("imperial") {
        UnitSystem::Imperial
    } else {
        UnitSystem::Metric
    };
    let evaluation = evaluate_pattern(
        &definition,
        &EvaluationOptions {
            units,
            overrides: measurements,
            ..EvaluationOptions::default()
        },
    )
    .unwrap();
    // Full precision: 17 significant digits round-trips f64 exactly.
    let mut names: Vec<_> = evaluation.points.keys().collect();
    names.sort();
    for name in names {
        let point = &evaluation.points[name];
        println!("{name}\t{:.17e}\t{:.17e}", point.x, point.y);
    }
}
