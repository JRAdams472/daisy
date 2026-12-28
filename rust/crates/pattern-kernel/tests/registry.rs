//! Measurement registry contract tests (#42).
//!
//! Covers registry structural integrity, alias resolution, validation
//! severity rules, canonical-pattern key coverage, and reconciled defaults.

use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::registry::measurement_registry;
use pattern_kernel::registry::RegistryIssueSeverity;
use pattern_schema::PatternDefinition;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");
const BODICE: &str = include_str!("../../../../data/patterns/bodice.json");
const TROUSER: &str = include_str!("../../../../data/patterns/trouser.json");

#[test]
fn registry_document_has_no_integrity_errors() {
    let registry = measurement_registry();
    assert_eq!(registry.registry_version, 1);
    assert!(
        registry.integrity_errors().is_empty(),
        "registry integrity errors: {:?}",
        registry.integrity_errors()
    );
}

#[test]
fn registry_covers_every_canonical_body_key_exactly() {
    let registry = measurement_registry();
    let mut canonical_body_keys = std::collections::BTreeSet::new();
    for source in [SKIRT, BODICE, TROUSER] {
        let definition: PatternDefinition = serde_json::from_str(source).unwrap();
        for (key, parameter) in &definition.parameters {
            if parameter.kind == pattern_schema::ParameterKind::Body {
                canonical_body_keys.insert(key.clone());
            }
        }
    }
    for key in &canonical_body_keys {
        assert!(
            registry.entry(key).is_some(),
            "canonical body key {key} has no registry entry"
        );
    }
    // No registry body-data entry is unused by canonical garments: the
    // registry is exactly the canonical key set, not a superset.
    for entry in registry.entries.iter().filter(|entry| entry.body_data) {
        assert!(
            canonical_body_keys.contains(&entry.key),
            "registry body key {} is not used by any canonical pattern",
            entry.key
        );
    }
}

#[test]
fn registry_reconciles_hip_to_one_reference_value() {
    let registry = measurement_registry();
    let hip = registry.entry("hip").unwrap();
    assert_eq!(hip.synthetic_default_mm, 940.0);
    // Canonical patterns no longer diverge: every garment declaring hip
    // uses the registry reference value.
    for source in [SKIRT, BODICE, TROUSER] {
        let definition: PatternDefinition = serde_json::from_str(source).unwrap();
        if let Some(parameter) = definition.parameters.get("hip") {
            assert_eq!(
                parameter.default_mm,
                Some(940.0),
                "hip default diverges from the registry reference"
            );
        }
    }
}

#[test]
fn construction_classification_cleanup_is_enforced() {
    // standHeight is a construction choice, not a body measurement: it must
    // not be declared kind: body in canonical patterns, and garment
    // preference keys are flagged bodyData: false in the registry.
    let bodice: PatternDefinition = serde_json::from_str(BODICE).unwrap();
    if let Some(parameter) = bodice.parameters.get("standHeight") {
        assert_ne!(
            parameter.kind,
            pattern_schema::ParameterKind::Body,
            "standHeight must not be body-classified"
        );
    }
    let registry = measurement_registry();
    for key in ["skirtLength", "dart", "trouserBottom", "sizeIndex"] {
        let entry = registry.entry(key).unwrap();
        assert!(!entry.body_data, "{key} must be flagged as non-body data");
    }
    for key in ["waist", "hip", "bust", "sleeveLength"] {
        assert!(registry.entry(key).unwrap().body_data);
    }
}

#[test]
fn size_index_is_dimensionless_and_never_body_data() {
    let entry = measurement_registry().entry("sizeIndex").unwrap();
    assert_eq!(entry.dimension, "dimensionless");
    assert!(!entry.body_data);
}

#[test]
fn aliases_resolve_to_canonical_keys() {
    let registry = measurement_registry();
    assert_eq!(registry.resolve_key("hip"), Some("hip"));
    assert_eq!(registry.resolve_key("hipCircumference"), Some("hip"));
    assert_eq!(registry.resolve_key("seat"), Some("hip"));
    assert_eq!(registry.resolve_key("outseam"), Some("waistToFloor"));
    assert_eq!(registry.resolve_key("unknownKey"), None);
}

#[test]
fn validation_nonpositive_and_nonfinite_are_errors() {
    let registry = measurement_registry();
    let mut values = BTreeMap::new();
    values.insert("waist".to_string(), 0.0);
    values.insert("hip".to_string(), -5.0);
    values.insert("bust".to_string(), f64::NAN);
    let issues = registry.validate_values(&values);
    assert_eq!(issues.len(), 3);
    assert!(issues
        .iter()
        .all(|issue| issue.severity == RegistryIssueSeverity::Error));
}

#[test]
fn validation_unknown_keys_warn_never_error() {
    let registry = measurement_registry();
    let mut values = BTreeMap::new();
    values.insert("notARealMeasurement".to_string(), 500.0);
    let issues = registry.validate_values(&values);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].severity, RegistryIssueSeverity::Warning);
    assert!(issues[0]
        .message
        .contains("not a registered measurement key"));
}

#[test]
fn validation_range_violations_warn_but_never_hard_fail() {
    let registry = measurement_registry();
    let mut values = BTreeMap::new();
    values.insert("waist".to_string(), 100.0); // implausibly small but positive
    values.insert("hip".to_string(), 5000.0); // implausibly large
    values.insert("bust".to_string(), 880.0); // fine
    let issues = registry.validate_values(&values);
    assert_eq!(issues.len(), 2);
    assert!(issues
        .iter()
        .all(|issue| issue.severity == RegistryIssueSeverity::Warning));
    assert!(issues
        .iter()
        .all(|issue| issue.message.contains("plausible range")));
}

#[test]
fn validation_clean_profile_produces_no_issues() {
    let registry = measurement_registry();
    let values: BTreeMap<String, f64> = registry
        .entries
        .iter()
        .filter(|entry| entry.body_data)
        .map(|entry| (entry.key.clone(), entry.synthetic_default_mm))
        .collect();
    assert!(registry.validate_values(&values).is_empty());
}

#[test]
fn registry_synthetic_defaults_evaluate_canonical_garments() {
    // The reconciled reference body must produce valid garment geometry:
    // evaluate each canonical pattern with registry-derived body values.
    let registry = measurement_registry();
    for source in [SKIRT, BODICE, TROUSER] {
        let definition: PatternDefinition = serde_json::from_str(source).unwrap();
        let mut overrides = BTreeMap::new();
        for (key, parameter) in &definition.parameters {
            if parameter.kind == pattern_schema::ParameterKind::Body {
                if let Some(entry) = registry.entry(key) {
                    overrides.insert(key.clone(), entry.synthetic_default_mm);
                }
            }
        }
        let options = EvaluationOptions {
            overrides,
            ..Default::default()
        };
        evaluate_pattern(&definition, &options).unwrap_or_else(|error| {
            panic!("canonical evaluation with registry body failed: {error}")
        });
    }
}

#[test]
fn embedded_registry_round_trips_through_json_boundary() {
    let registry = measurement_registry();
    let json = serde_json::to_string(registry).unwrap();
    let parsed: pattern_kernel::registry::MeasurementRegistry =
        serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.entries.len(), registry.entries.len());
    assert!(json.len() < 64 * 1024, "registry json should stay small");
}

// Negative integrity cases: the drift guard is meaningless unless its
// failure branches are proven to fire. Each test corrupts one invariant in
// an in-memory registry copy and asserts the guard reports it.

fn corrupted_registry(
    corrupt: impl FnOnce(&mut pattern_kernel::registry::MeasurementRegistry),
) -> Vec<String> {
    let mut registry = measurement_registry().clone();
    corrupt(&mut registry);
    registry.integrity_errors()
}

#[test]
fn integrity_guard_fires_on_duplicate_keys() {
    let errors = corrupted_registry(|registry| {
        let duplicate = registry.entries[0].clone();
        registry.entries.push(duplicate);
    });
    assert!(
        errors.iter().any(|error| error.contains("duplicate key")),
        "expected duplicate-key error, got: {errors:?}"
    );
}

#[test]
fn integrity_guard_fires_on_empty_fields() {
    let errors = corrupted_registry(|registry| {
        registry.entries[0].instruction = String::new();
    });
    assert!(
        errors
            .iter()
            .any(|error| error.contains("empty key/name/instruction")),
        "expected empty-field error, got: {errors:?}"
    );
}

#[test]
fn integrity_guard_fires_on_implausible_range() {
    let errors = corrupted_registry(|registry| {
        registry.entries[0].plausible_range_mm = [900.0, 100.0];
    });
    assert!(
        errors
            .iter()
            .any(|error| error.contains("implausible range")),
        "expected implausible-range error, got: {errors:?}"
    );
}

#[test]
fn integrity_guard_fires_on_default_outside_range() {
    let errors = corrupted_registry(|registry| {
        registry.entries[0].synthetic_default_mm = 1.0;
    });
    assert!(
        errors
            .iter()
            .any(|error| error.contains("outside its own plausible range")),
        "expected default-outside-range error, got: {errors:?}"
    );
}

#[test]
fn integrity_guard_fires_on_dimensionless_body_data() {
    let errors = corrupted_registry(|registry| {
        let entry = registry
            .entries
            .iter_mut()
            .find(|entry| entry.key == "sizeIndex")
            .unwrap();
        entry.body_data = true;
    });
    assert!(
        errors
            .iter()
            .any(|error| error.contains("dimensionless and body data")),
        "expected dimensionless-body error, got: {errors:?}"
    );
}

#[test]
fn integrity_guard_fires_on_alias_colliding_with_key() {
    let errors = corrupted_registry(|registry| {
        let entry = registry
            .entries
            .iter_mut()
            .find(|entry| entry.key == "hip")
            .unwrap();
        entry
            .aliases
            .insert("v1".to_string(), vec!["waist".to_string()]);
    });
    assert!(
        errors
            .iter()
            .any(|error| error.contains("collides with a registered key")),
        "expected alias-key collision error, got: {errors:?}"
    );
}

#[test]
fn integrity_guard_fires_on_alias_claimed_by_two_entries() {
    let errors = corrupted_registry(|registry| {
        let entry = registry
            .entries
            .iter_mut()
            .find(|entry| entry.key == "waist")
            .unwrap();
        entry
            .aliases
            .insert("v1".to_string(), vec!["seat".to_string()]);
    });
    assert!(
        errors.iter().any(|error| error.contains("claimed by both")),
        "expected alias-ownership error, got: {errors:?}"
    );
}
