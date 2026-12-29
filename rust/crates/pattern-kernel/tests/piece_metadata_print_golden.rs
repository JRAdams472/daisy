//! Golden print evidence for schema-vNext piece metadata (#44). The demo
//! pattern in data/patterns/samples/vnext-demo.json exercises all five
//! features in one printable piece; the packed print output is compared
//! byte-for-byte against data/golden/vnext-print.json. Regenerate with:
//!
//!   DAISY_REGENERATE_GOLDEN=1 cargo test -p pattern-kernel --test piece_metadata_print_golden
//!
//! The golden intentionally uses an explicit print date so the {date}
//! substitution is deterministic.

use pattern_kernel::evaluate::EvaluationOptions;
use pattern_kernel::print::{collect_printable, pack_for_print, PageFormat};
use pattern_kernel::render::render_pattern;
use pattern_schema::PatternDefinition;

const GOLDEN_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../data/golden/vnext-print.json"
);
const DEMO_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../data/patterns/samples/vnext-demo.json"
);

fn demo_definition() -> PatternDefinition {
    let source = std::fs::read_to_string(DEMO_PATH).expect("demo pattern readable");
    serde_json::from_str(&source).expect("demo pattern parses")
}

fn print_output_json() -> serde_json::Value {
    let definition = demo_definition();
    pattern_kernel::evaluate::validate_definition(&definition).expect("demo pattern validates");
    let render =
        render_pattern(&definition, &EvaluationOptions::default()).expect("demo pattern renders");
    let printable = collect_printable(&definition, &render, true, Some("2026-06-10"));
    let packed = pack_for_print(&printable, PageFormat::A4).expect("demo pattern packs");
    serde_json::to_value(&packed).expect("printable serializes")
}

#[test]
fn vnext_print_output_matches_golden() {
    let actual = print_output_json();
    if std::env::var("DAISY_REGENERATE_GOLDEN").is_ok() {
        std::fs::write(GOLDEN_PATH, serde_json::to_string_pretty(&actual).unwrap())
            .expect("golden writable");
        println!("golden regenerated at {GOLDEN_PATH}");
    }
    let golden_source = std::fs::read_to_string(GOLDEN_PATH)
        .expect("golden missing — regenerate with DAISY_REGENERATE_GOLDEN=1");
    let golden: serde_json::Value = serde_json::from_str(&golden_source).unwrap();
    assert_eq!(
        actual, golden,
        "vNext print output drifted from the golden; inspect the diff and \
         regenerate deliberately if the change is intended"
    );
}

#[test]
fn vnext_golden_contains_every_feature() {
    // Guard against a golden that accidentally omits a feature's evidence.
    let golden_source = std::fs::read_to_string(GOLDEN_PATH).unwrap_or_else(|_| {
        let actual = print_output_json();
        serde_json::to_string_pretty(&actual).unwrap()
    });
    let parsed: serde_json::Value = serde_json::from_str(&golden_source).unwrap();
    let primitives = parsed["primitives"].as_array().expect("primitives array");
    let kinds: Vec<&str> = primitives
        .iter()
        .filter_map(|p| p["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"vnotch"), "feature 1: notch geometry");
    let texts: Vec<&str> = primitives
        .iter()
        .filter_map(|p| p["text"].as_str())
        .collect();
    assert!(
        texts.iter().any(|t| t == &"fold"),
        "feature 3: fold marking text"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Demo back") && t.contains("size 12") && t.contains("2026-06-10")),
        "feature 4: label template substitution with date, got {texts:?}"
    );
    let styles: Vec<&str> = primitives
        .iter()
        .filter_map(|p| p["style"].as_str())
        .collect();
    assert!(
        styles.contains(&"dashDot") || styles.contains(&"dashdot"),
        "feature 2: topstitching dash-dot style present, got {styles:?}"
    );
    // feature 5 reverse traversal: proven geometrically by the golden itself
    // matching (the reversed outer seam closes the boundary), and directly in
    // piece_metadata_vnext.rs.
}
