//! Regression suite for measurement-file import (#46). Every fixture in
//! this file is written from scratch against the documented format facts —
//! nothing is copied from any external corpus.

use pattern_kernel::measurement_import::{import_measurements, UnsupportedKind};

fn vit(unit: &str, entries: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<vit>
  <version>0.3.3</version>
  <read-only>false</read-only>
  <notes>private freeform notes that must never survive import</notes>
  <unit>{unit}</unit>
  <pm_system>998</pm_system>
  <personal>
    <family-name>Testfamily</family-name>
    <given-name>Testperson</given-name>
    <birth-date>1970-01-01</birth-date>
    <gender>unspecified</gender>
    <email>person@example.invalid</email>
  </personal>
  <body-measurements>
{entries}
  </body-measurements>
</vit>"#
    )
}

#[test]
fn imports_numeric_entries_with_cm_to_mm_conversion() {
    let xml = vit(
        "cm",
        r#"    <m name="waist_circ" value="68"/>
    <m name="hip_circ" value="94.5"/>"#,
    );
    let result = import_measurements(&xml).expect("valid file imports");
    assert_eq!(result.values_mm.get("waist"), Some(&680.0));
    assert_eq!(result.values_mm.get("hip"), Some(&945.0));
    assert!(result.warnings.is_empty());
    assert!(result.unsupported.is_empty());
    assert_eq!(result.entries_examined, 2);
}

#[test]
fn imports_mm_and_inch_units_with_exact_conversion() {
    let mm = vit("mm", r#"    <m name="bust_circ" value="920"/>"#);
    let result = import_measurements(&mm).expect("mm file imports");
    assert_eq!(result.values_mm.get("bust"), Some(&920.0));

    let inch = vit("inch", r#"    <m name="neck_circ" value="14.5"/>"#);
    let result = import_measurements(&inch).expect("inch file imports");
    let neck = result.values_mm.get("neckSize").copied().unwrap();
    assert!(
        (neck - 14.5 * 25.4).abs() < 1e-9,
        "inch converts at exactly 25.4"
    );
}

#[test]
fn maps_every_aliased_external_identifier() {
    let xml = vit(
        "cm",
        r#"    <m name="shoulder_length" value="12"/>
    <m name="neck_back_to_waist_b" value="41"/>
    <m name="neck_back_to_highbust_b" value="21"/>
    <m name="leg_waist_side_to_floor" value="102"/>"#,
    );
    let result = import_measurements(&xml).expect("aliased identifiers import");
    assert_eq!(result.values_mm.get("shoulder"), Some(&120.0));
    assert_eq!(result.values_mm.get("backWaistLength"), Some(&410.0));
    assert_eq!(result.values_mm.get("armscyeDepth"), Some(&210.0));
    assert_eq!(result.values_mm.get("waistToFloor"), Some(&1020.0));
}

#[test]
fn personal_metadata_never_enters_the_result_model() {
    let xml = vit(
        "cm",
        r#"    <m name="waist_circ" value="68" full_name="Testperson waist private label" description="private measuring notes"/>"#,
    );
    let result = import_measurements(&xml).expect("file imports");
    let serialized = serde_json::to_string(&result).unwrap();
    for forbidden in [
        "Testfamily",
        "Testperson",
        "1970-01-01",
        "person@example.invalid",
        "private freeform notes",
        "private label",
        "private measuring notes",
        "unspecified",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "personal metadata fragment {forbidden:?} must never survive import"
        );
    }
}

#[test]
fn unknown_keys_are_reported_never_dropped() {
    let xml = vit(
        "cm",
        r#"    <m name="highhip_circ" value="88"/>
    <m name="waist_circ" value="68"/>"#,
    );
    let result = import_measurements(&xml).expect("import succeeds with report");
    assert_eq!(result.unsupported.len(), 1);
    assert_eq!(result.unsupported[0].name, "highhip_circ");
    assert_eq!(result.unsupported[0].kind, UnsupportedKind::UnknownKey);
    assert_eq!(result.values_mm.len(), 1, "mappable entries still import");
}

#[test]
fn custom_measurements_are_reported() {
    let xml = vit("cm", r#"    <m name="@my_custom_thing" value="42"/>"#);
    let result = import_measurements(&xml).expect("import succeeds");
    assert_eq!(
        result.unsupported[0].kind,
        UnsupportedKind::CustomMeasurement
    );
}

#[test]
fn formula_values_are_reported_not_evaluated() {
    let xml = vit(
        "cm",
        r#"    <m name="hip_circ" value="94"/>
    <m name="waist_circ" value="(hip_circ - 26)"/>"#,
    );
    let result = import_measurements(&xml).expect("import succeeds");
    assert_eq!(result.unsupported.len(), 1);
    assert_eq!(result.unsupported[0].kind, UnsupportedKind::FormulaValue);
    assert!(
        !result.values_mm.contains_key("waist"),
        "formula values are never evaluated at import"
    );
}

#[test]
fn duplicate_resolved_keys_keep_first_and_report() {
    let xml = vit(
        "cm",
        r#"    <m name="waist_circ" value="68"/>
    <m name="waistCircumference" value="99"/>"#,
    );
    let result = import_measurements(&xml).expect("import succeeds");
    assert_eq!(
        result.values_mm.get("waist"),
        Some(&680.0),
        "first value kept"
    );
    assert_eq!(result.unsupported[0].kind, UnsupportedKind::DuplicateKey);
}

#[test]
fn malformed_xml_is_a_controlled_error() {
    let error = import_measurements("<vit><unclosed>").expect_err("must reject");
    assert!(error.to_string().contains("malformed"), "{error}");
}

#[test]
fn multisize_files_are_recognized_and_rejected() {
    let xml = r#"<?xml version="1.0"?><vst><unit>cm</unit><body-measurements/></vst>"#;
    let error = import_measurements(xml).expect_err("must reject");
    assert!(error.to_string().contains("multisize"), "{error}");
}

#[test]
fn unknown_root_is_a_controlled_error() {
    let error =
        import_measurements("<document><unit>cm</unit></document>").expect_err("must reject");
    assert!(error.to_string().contains("unrecognized"), "{error}");
}

#[test]
fn missing_unit_fails_closed() {
    let xml = r#"<?xml version="1.0"?><vit><body-measurements><m name="waist_circ" value="68"/></body-measurements></vit>"#;
    let error = import_measurements(xml).expect_err("must reject");
    assert!(error.to_string().contains("no unit"), "{error}");
}

#[test]
fn unknown_unit_fails_closed() {
    let xml = vit("furlong", r#"    <m name="waist_circ" value="68"/>"#);
    let error = import_measurements(&xml).expect_err("must reject");
    assert!(
        error.to_string().contains("unknown measurement unit"),
        "{error}"
    );
}

#[test]
fn oversized_input_is_rejected() {
    let padding = "x".repeat(300 * 1024);
    let xml = format!(
        "<vit><unit>cm</unit><body-measurements><!-- {padding} --></body-measurements></vit>"
    );
    let error = import_measurements(&xml).expect_err("must reject");
    assert!(error.to_string().contains("import bound"), "{error}");
}

#[test]
fn excessive_entry_count_is_rejected() {
    let entries = (0..600)
        .map(|i| format!(r#"<m name="unknown_key_{i}" value="10"/>"#))
        .collect::<Vec<_>>()
        .join("\n");
    let xml = vit("cm", &entries);
    let error = import_measurements(&xml).expect_err("must reject");
    assert!(error.to_string().contains("entry import bound"), "{error}");
}

#[test]
fn deep_nesting_is_rejected() {
    let mut xml = String::from(r#"<vit><unit>cm</unit><body-measurements>"#);
    for _ in 0..40 {
        xml.push_str("<wrap>");
    }
    xml.push_str(r#"<m name="waist_circ" value="68"/>"#);
    for _ in 0..40 {
        xml.push_str("</wrap>");
    }
    xml.push_str("</body-measurements></vit>");
    let error = import_measurements(&xml).expect_err("must reject");
    assert!(error.to_string().contains("deeper"), "{error}");
}

#[test]
fn negative_zero_and_nonpositive_values_reject_the_import() {
    for bad in ["-5", "0"] {
        let xml = vit(
            "cm",
            &format!(r#"    <m name="waist_circ" value="{bad}"/>"#),
        );
        let error = import_measurements(&xml).expect_err("must reject");
        assert!(error.to_string().contains("rejected"), "{bad}: {error}");
    }
}

#[test]
fn implausible_values_import_with_warnings() {
    // 20 cm waist = 200 mm, below the 450 mm plausible minimum.
    let xml = vit("cm", r#"    <m name="waist_circ" value="20"/>"#);
    let result = import_measurements(&xml).expect("implausible is a warning, not an error");
    assert_eq!(result.warnings.len(), 1);
    assert!(result.warnings[0].message.contains("plausible range"));
}

#[test]
fn empty_file_and_non_xml_are_controlled_errors() {
    assert!(import_measurements("").is_err());
    assert!(import_measurements("not xml at all").is_err());
}

#[test]
fn entries_outside_body_measurements_are_not_imported() {
    let xml = r#"<?xml version="1.0"?>
<vit>
  <unit>cm</unit>
  <m name="waist_circ" value="999"/>
  <body-measurements>
    <m name="hip_circ" value="94"/>
  </body-measurements>
</vit>"#;
    let result = import_measurements(xml).expect("import succeeds");
    assert!(
        !result.values_mm.contains_key("waist"),
        "entries outside body-measurements are never read"
    );
    assert_eq!(result.values_mm.get("hip"), Some(&940.0));
}

#[test]
fn dimensionless_entries_import_without_unit_scaling() {
    // `size` resolves to the dimensionless sizeIndex key: a value of 12 in a
    // cm file is a size index, not a length: unit conversion must not scale it.
    let xml = vit("cm", r#"    <m name="size" value="12"/>"#);
    let result = import_measurements(&xml).expect("dimensionless import succeeds");
    assert_eq!(result.values_mm.get("sizeIndex"), Some(&12.0));
    assert!(
        result.warnings.is_empty(),
        "12 is inside the 1-40 plausible range"
    );
    // A length unit never distorts it either way.
    let xml = vit("inch", r#"    <m name="size" value="12"/>"#);
    let result = import_measurements(&xml).expect("inch dimensionless import succeeds");
    assert_eq!(result.values_mm.get("sizeIndex"), Some(&12.0));
}

#[test]
fn unsupported_report_order_is_document_order() {
    let xml = vit(
        "cm",
        r#"    <m name="zz_unknown" value="1"/>
    <m name="@custom" value="2"/>
    <m name="aa_unknown" value="3"/>"#,
    );
    let result = import_measurements(&xml).expect("import succeeds");
    let names: Vec<&str> = result.unsupported.iter().map(|u| u.name.as_str()).collect();
    assert_eq!(names, ["zz_unknown", "@custom", "aa_unknown"]);
}
