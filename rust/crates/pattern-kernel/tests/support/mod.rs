// Shared test support: not every consumer uses every helper.
#![allow(dead_code)]

use pattern_kernel::evaluate::UnitSystem;
use pattern_kernel::geometry::{Cubic, Vec2};
use pattern_schema::PatternDefinition;
use serde_json::Value;
use std::collections::BTreeMap;

pub struct Oracle {
    pub name: String,
    pub units: UnitSystem,
    pub measurements: BTreeMap<String, f64>,
    pub tolerance_mm: f64,
    pub definition: PatternDefinition,
    pub expected_points: BTreeMap<String, Vec2>,
    pub raw: Value,
}

pub fn parse_oracle(source: &str) -> Oracle {
    let value: Value = serde_json::from_str(source).expect("fixture JSON must parse");
    let definition: PatternDefinition = serde_json::from_value(value["definition"].clone())
        .expect("fixture definition must conform to pattern-schema v0");
    let measurements = value["measurements"]
        .as_object()
        .expect("measurements object")
        .iter()
        .map(|(name, value)| (name.clone(), value.as_f64().expect("measurement number")))
        .collect();
    let expected_points = value["expectedPoints"]
        .as_object()
        .expect("expectedPoints object")
        .iter()
        .map(|(name, position)| {
            (
                name.clone(),
                Vec2::new(
                    position["x"].as_f64().expect("expected x"),
                    position["y"].as_f64().expect("expected y"),
                ),
            )
        })
        .collect();
    Oracle {
        name: value["name"].as_str().expect("fixture name").to_string(),
        units: match value["units"].as_str().expect("fixture units") {
            "metric" => UnitSystem::Metric,
            "imperial" => UnitSystem::Imperial,
            other => panic!("unknown fixture unit system {other}"),
        },
        measurements,
        tolerance_mm: value["toleranceMm"].as_f64().expect("toleranceMm"),
        definition,
        expected_points,
        raw: value,
    }
}

pub fn vec2_json(value: &Value) -> Vec2 {
    Vec2::new(
        value["x"].as_f64().expect("oracle x"),
        value["y"].as_f64().expect("oracle y"),
    )
}

pub fn assert_vec2_close(context: &str, actual: Vec2, expected: Vec2, tolerance: f64) {
    let dx = (actual.x - expected.x).abs();
    let dy = (actual.y - expected.y).abs();
    assert!(
        dx <= tolerance && dy <= tolerance,
        "{context}: expected ({}, {}), got ({}, {}); delta ({dx}, {dy})",
        expected.x,
        expected.y,
        actual.x,
        actual.y
    );
}

pub fn compare_vec2_array(context: &str, actual: &[Vec2], expected: &[Value], tolerance: f64) {
    assert_eq!(
        actual.len(),
        expected.len(),
        "{context}: point count mismatch"
    );
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert_vec2_close(
            &format!("{context}[{index}]"),
            *actual,
            vec2_json(expected),
            tolerance,
        );
    }
}

pub fn compare_cubics(context: &str, actual: &[Cubic], expected: &[Value], tolerance: f64) {
    assert_eq!(
        actual.len(),
        expected.len(),
        "{context}: cubic count mismatch"
    );
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        for field in ["p0", "c1", "c2", "p3"] {
            assert_vec2_close(
                &format!("{context}[{index}].{field}"),
                match field {
                    "p0" => actual.p0,
                    "c1" => actual.c1,
                    "c2" => actual.c2,
                    _ => actual.p3,
                },
                vec2_json(&expected[field]),
                tolerance,
            );
        }
    }
}
