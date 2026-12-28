//! Measurement registry: the authoritative garment-independent definition
//! of body measurement keys, per
//! `docs/cad-modernization/measurement-registry-and-grading.md`.
//!
//! The registry is data, not schema: the JSON document is embedded in the
//! kernel crate and exposed to clients through the wasm boundary. Patterns
//! reference registry keys; they do not redefine them. Validation severity
//! follows the decision document — plausible-range violations warn (bodies
//! vary), physically impossible values error, unknown keys warn rather than
//! being silently accepted as body data.

use crate::error::KernelError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use ts_rs::TS;

const REGISTRY_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../data/measurement-registry-v1.json"
));

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MeasurementEntry {
    pub key: String,
    pub name: String,
    pub instruction: String,
    pub region: String,
    pub dimension: String,
    pub body_data: bool,
    pub synthetic_default_mm: f64,
    pub plausible_range_mm: [f64; 2],
    #[serde(default)]
    pub aliases: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MeasurementRegistry {
    pub registry_version: u32,
    pub description: String,
    pub entries: Vec<MeasurementEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RegistryIssueSeverity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RegistryIssue {
    pub key: String,
    pub severity: RegistryIssueSeverity,
    pub message: String,
}

static REGISTRY: OnceLock<MeasurementRegistry> = OnceLock::new();

/// The embedded measurement registry. The document is parsed once and is
/// immutable for the process lifetime; malformed embedded data is a build
/// defect, surfaced here as a panic-free kernel error at first use through
/// [`try_measurement_registry`].
pub fn measurement_registry() -> &'static MeasurementRegistry {
    try_measurement_registry().expect("embedded measurement registry must parse")
}

pub fn try_measurement_registry() -> Result<&'static MeasurementRegistry, KernelError> {
    if let Some(registry) = REGISTRY.get() {
        return Ok(registry);
    }
    let parsed: MeasurementRegistry = serde_json::from_str(REGISTRY_JSON).map_err(|error| {
        KernelError::evaluation(format!(
            "embedded measurement registry is malformed: {error}"
        ))
    })?;
    Ok(REGISTRY.get_or_init(|| parsed))
}

impl MeasurementRegistry {
    pub fn entry(&self, key: &str) -> Option<&MeasurementEntry> {
        self.entries.iter().find(|entry| entry.key == key)
    }

    /// Resolve a key or any registered alias to the canonical key.
    /// Alias lists are versioned and append-only; unknown input returns None.
    pub fn resolve_key<'a>(&'a self, key_or_alias: &'a str) -> Option<&'a str> {
        if self.entry(key_or_alias).is_some() {
            return Some(key_or_alias);
        }
        self.entries
            .iter()
            .find(|entry| {
                entry
                    .aliases
                    .values()
                    .any(|aliases| aliases.iter().any(|alias| alias == key_or_alias))
            })
            .map(|entry| entry.key.as_str())
    }

    /// Validate measurement values against the registry. Severity rules per
    /// the decision document:
    /// - non-finite or non-positive values: error (physically impossible);
    /// - unknown keys: warning, never silent acceptance as body data;
    /// - plausible-range violations: warning, never hard-fail;
    /// - dimensionless entries skip range conversion concerns but still
    ///   range-check (they are in their own unitless domain).
    pub fn validate_values(&self, values: &BTreeMap<String, f64>) -> Vec<RegistryIssue> {
        let mut issues = Vec::new();
        for (key, value) in values {
            if !value.is_finite() || *value <= 0.0 {
                issues.push(RegistryIssue {
                    key: key.clone(),
                    severity: RegistryIssueSeverity::Error,
                    message: format!("{key} must be a positive finite number"),
                });
                continue;
            }
            let Some(entry) = self.entry(key) else {
                issues.push(RegistryIssue {
                    key: key.clone(),
                    severity: RegistryIssueSeverity::Warning,
                    message: format!("{key} is not a registered measurement key"),
                });
                continue;
            };
            let [low, high] = entry.plausible_range_mm;
            if *value < low || *value > high {
                issues.push(RegistryIssue {
                    key: key.clone(),
                    severity: RegistryIssueSeverity::Warning,
                    message: format!(
                        "{} is outside the plausible range for {} ({}-{}{})",
                        key,
                        entry.name,
                        low,
                        high,
                        if entry.dimension == "dimensionless" {
                            ""
                        } else {
                            " mm"
                        }
                    ),
                });
            }
        }
        issues
    }

    /// Structural integrity invariants of the registry document itself.
    /// Exercised by tests; exposed so downstream tooling can assert the
    /// same contract.
    pub fn integrity_errors(&self) -> Vec<String> {
        let mut errors = Vec::new();
        let mut keys = std::collections::BTreeSet::new();
        let mut alias_owner: BTreeMap<&str, &str> = BTreeMap::new();
        for entry in &self.entries {
            if !keys.insert(entry.key.as_str()) {
                errors.push(format!("duplicate key {}", entry.key));
            }
            if entry.key.is_empty() || entry.name.is_empty() || entry.instruction.is_empty() {
                errors.push(format!(
                    "entry {} has empty key/name/instruction",
                    entry.key
                ));
            }
            let [low, high] = entry.plausible_range_mm;
            if !(low.is_finite() && high.is_finite() && low > 0.0 && low < high) {
                errors.push(format!(
                    "entry {} has an implausible range {low}-{high}",
                    entry.key
                ));
            }
            if entry.synthetic_default_mm < low || entry.synthetic_default_mm > high {
                errors.push(format!(
                    "entry {} synthetic default {} outside its own plausible range",
                    entry.key, entry.synthetic_default_mm
                ));
            }
            if entry.dimension == "dimensionless" && entry.body_data {
                errors.push(format!(
                    "entry {} cannot be both dimensionless and body data",
                    entry.key
                ));
            }
            for aliases in entry.aliases.values() {
                for alias in aliases {
                    if self.entry(alias).is_some() {
                        errors.push(format!("alias {alias} collides with a registered key"));
                    }
                    if let Some(owner) = alias_owner.insert(alias.as_str(), entry.key.as_str()) {
                        if owner != entry.key {
                            errors.push(format!(
                                "alias {alias} claimed by both {owner} and {}",
                                entry.key
                            ));
                        }
                    }
                }
            }
        }
        errors
    }
}
