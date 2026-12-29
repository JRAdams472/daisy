//! Standard size chart: registry-owned data defining complete measurement
//! sets per named size, per the grading decision in
//! `docs/cad-modernization/measurement-registry-and-grading.md` (option D
//! phased, A as permanent floor). This is what a named size *means* — one
//! authoritative measurement set shared across all garments.
//!
//! Like the registry, the chart is data, not schema: the JSON document is
//! embedded in the kernel crate and exposed through the wasm boundary.
//! `sizeIndex` remains the banding selector and indexes the chart; style
//! keys (trouserBottom, skirtLength, dart) are intentionally absent because
//! style is not size. Mixed chart/registry versions are a controlled
//! failure per the versioning policy.

use crate::error::KernelError;
use crate::registry::measurement_registry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use ts_rs::TS;

const CHART_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../data/size-chart-v1.json"
));

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SizeChartEntry {
    pub name: String,
    pub measurements: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SizeChart {
    pub chart_version: u32,
    pub registry_version: u32,
    pub description: String,
    pub sizes: Vec<SizeChartEntry>,
}

static CHART: OnceLock<SizeChart> = OnceLock::new();

/// The embedded standard size chart, parsed once and immutable for the
/// process lifetime.
pub fn size_chart() -> &'static SizeChart {
    try_size_chart().expect("embedded size chart must parse")
}

pub fn try_size_chart() -> Result<&'static SizeChart, KernelError> {
    if let Some(chart) = CHART.get() {
        return Ok(chart);
    }
    let parsed: SizeChart = serde_json::from_str(CHART_JSON).map_err(|error| {
        KernelError::evaluation(format!("embedded size chart is malformed: {error}"))
    })?;
    Ok(CHART.get_or_init(|| parsed))
}

impl SizeChart {
    /// Look up a named size. Unknown size names fail closed with a
    /// controlled diagnostic listing what is available.
    pub fn entry(&self, name: &str) -> Result<&SizeChartEntry, KernelError> {
        self.sizes
            .iter()
            .find(|size| size.name == name)
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "unknown size \"{name}\"; the standard chart defines: {}",
                    self.sizes
                        .iter()
                        .map(|size| size.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
    }

    pub fn size_names(&self) -> Vec<&str> {
        self.sizes.iter().map(|size| size.name.as_str()).collect()
    }

    /// Integrity invariants the chart must hold, checked in tests and
    /// available to embedders. Returns human-readable violations; an empty
    /// list means the chart is sound.
    pub fn integrity_errors(&self) -> Vec<String> {
        let registry = measurement_registry();
        let mut errors = Vec::new();
        if self.registry_version != registry.registry_version {
            errors.push(format!(
                "chart registryVersion {} does not match embedded registry version {} (mixed chart/registry versions are a controlled failure per the versioning policy)",
                self.registry_version, registry.registry_version
            ));
        }
        let required: Vec<&str> = registry
            .entries
            .iter()
            .filter(|entry| entry.body_data || entry.key == "sizeIndex")
            .map(|entry| entry.key.as_str())
            .collect();
        let forbidden: Vec<&str> = registry
            .entries
            .iter()
            .filter(|entry| !entry.body_data && entry.key != "sizeIndex")
            .map(|entry| entry.key.as_str())
            .collect();
        let mut names = std::collections::BTreeSet::new();
        for size in &self.sizes {
            if !names.insert(size.name.clone()) {
                errors.push(format!("duplicate size name \"{}\"", size.name));
            }
            for key in &required {
                if !size.measurements.contains_key(*key) {
                    errors.push(format!(
                        "size \"{}\" is missing registry key \"{key}\"",
                        size.name
                    ));
                }
            }
            for key in &forbidden {
                if size.measurements.contains_key(*key) {
                    errors.push(format!(
                        "size \"{}\" carries style key \"{key}\" — style is not size",
                        size.name
                    ));
                }
            }
            for (key, value) in &size.measurements {
                if !value.is_finite() || *value <= 0.0 {
                    errors.push(format!(
                        "size \"{}\" key \"{key}\" has non-positive or non-finite value",
                        size.name
                    ));
                    continue;
                }
                if let Some(entry) = registry.entry(key) {
                    let [low, high] = entry.plausible_range_mm;
                    if *value < low || *value > high {
                        errors.push(format!(
                            "size \"{}\" key \"{key}\" value {value} outside registry plausible range [{low}, {high}]",
                            size.name
                        ));
                    }
                    if key == "sizeIndex" && value.fract() != 0.0 {
                        errors.push(format!(
                            "size \"{}\" sizeIndex must be a whole number",
                            size.name
                        ));
                    }
                } else {
                    errors.push(format!(
                        "size \"{}\" carries unregistered key \"{key}\"",
                        size.name
                    ));
                }
            }
            // Cross-measurement consistency: the chart must describe plausible bodies.
            let m = &size.measurements;
            if let (Some(hip), Some(waist)) = (m.get("hip"), m.get("waist")) {
                if hip <= waist {
                    errors.push(format!(
                        "size \"{}\" hip must exceed waist for a plausible body",
                        size.name
                    ));
                }
            }
        }
        errors
    }
}

pub fn size_chart_json() -> String {
    serde_json::to_string(size_chart()).unwrap_or_else(|error| {
        format!("{{\"error\":\"size chart serialization failed: {error}\"}}")
    })
}
