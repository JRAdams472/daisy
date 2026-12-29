use pattern_kernel::sizechart::size_chart;

// The chart is internally consistent: every registry body key plus
// sizeIndex present in every entry, no style keys, all values inside
// registry plausible ranges, versions matched, plausible bodies.
#[test]
fn embedded_chart_passes_integrity_invariants() {
    let errors = size_chart().integrity_errors();
    assert!(errors.is_empty(), "chart integrity violations: {errors:?}");
}

#[test]
fn size12_is_exactly_the_registry_reference_body() {
    let registry = pattern_kernel::registry::measurement_registry();
    let size12 = size_chart().entry("12").expect("size 12 must exist");
    for entry in registry.entries.iter().filter(|e| e.body_data) {
        let chart_value = size12
            .measurements
            .get(&entry.key)
            .unwrap_or_else(|| panic!("size 12 missing {}", entry.key));
        assert_eq!(
            *chart_value, entry.synthetic_default_mm,
            "size 12 {} must equal the registry reference body exactly (continuity)",
            entry.key
        );
    }
    assert_eq!(size12.measurements.get("sizeIndex"), Some(&12.0));
}

#[test]
fn size_index_matches_size_name_and_indexes_the_chart() {
    for size in &size_chart().sizes {
        let index = size
            .measurements
            .get("sizeIndex")
            .expect("every size carries sizeIndex");
        assert_eq!(
            *index,
            size.name.parse::<f64>().expect("size names are numeric"),
            "sizeIndex must index the chart: size {} carries {}",
            size.name,
            index
        );
    }
}

#[test]
fn unknown_size_names_fail_closed_naming_available_sizes() {
    let error = size_chart().entry("13").unwrap_err().to_string();
    assert!(error.contains("unknown size"), "{error}");
    assert!(error.contains("\"13\""), "{error}");
    assert!(error.contains("12"), "available sizes listed: {error}");
}

#[test]
fn chart_is_monotonic_in_primary_measurements() {
    // Proportional consistency: girth measurements increase with sizeIndex.
    let chart = size_chart();
    for key in ["waist", "hip", "bust", "neckSize"] {
        let mut previous = 0.0;
        for size in &chart.sizes {
            let value = size.measurements[key];
            assert!(
                value > previous,
                "{key} must strictly increase across the chart (size {} stalls)",
                size.name
            );
            previous = value;
        }
    }
}

#[test]
fn integrity_detection_catches_missing_keys() {
    let mut chart = size_chart().clone();
    chart.sizes[0].measurements.remove("waist");
    let errors = chart.integrity_errors();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("missing registry key \"waist\"")),
        "{errors:?}"
    );
}

#[test]
fn integrity_detection_catches_style_keys() {
    let mut chart = size_chart().clone();
    chart.sizes[0].measurements.insert("dart".to_string(), 70.0);
    let errors = chart.integrity_errors();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("style is not size")),
        "{errors:?}"
    );
}

#[test]
fn integrity_detection_catches_version_mixing() {
    let mut chart = size_chart().clone();
    chart.registry_version = 99;
    let errors = chart.integrity_errors();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("mixed chart/registry versions")),
        "{errors:?}"
    );
}

#[test]
fn integrity_detection_catches_implausible_bodies() {
    let mut chart = size_chart().clone();
    // Invert hip/waist so hip no longer exceeds waist.
    let waist = chart.sizes[0].measurements["waist"];
    chart.sizes[0]
        .measurements
        .insert("hip".to_string(), waist - 10.0);
    let errors = chart.integrity_errors();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("hip must exceed waist")),
        "{errors:?}"
    );
}

#[test]
fn integrity_detection_catches_out_of_range_values() {
    let mut chart = size_chart().clone();
    chart.sizes[0]
        .measurements
        .insert("waist".to_string(), 10.0);
    let errors = chart.integrity_errors();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("outside registry plausible range")),
        "{errors:?}"
    );
}
