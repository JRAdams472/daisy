//! Measurement-file import with privacy stripping (#46).
//!
//! Independent implementation from the format facts documented in
//! `docs/cad-modernization/measurement-import-format-facts.md`. The pipeline
//! is: bounded parse -> structural stripping -> registry alias resolution ->
//! explicit unit conversion -> registry validation. Personal metadata never
//! enters the result model: the only data read out of the file is the unit
//! element and the `name`/`value` attributes of measurement entries.

use crate::error::KernelError;
use crate::registry::{measurement_registry, RegistryIssue, RegistryIssueSeverity};
use serde::Serialize;
use std::collections::BTreeMap;
use ts_rs::TS;

/// Measurement files are small; anything larger is not a measurement file.
const MAX_INPUT_BYTES: usize = 256 * 1024;
/// Far above any legitimate entry count; bounds amplification work.
const MAX_ENTRIES: usize = 512;
/// Element nesting beyond this depth is not a measurement file.
const MAX_DEPTH: usize = 32;
const CM_TO_MM: f64 = 10.0;
const INCH_TO_MM: f64 = 25.4;

#[derive(Debug, Clone, Serialize, TS, PartialEq, Eq)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum UnsupportedKind {
    /// Registry-unresolvable measurement identifier.
    UnknownKey,
    /// `@`-prefixed user-defined custom measurement.
    CustomMeasurement,
    /// Value is a formula expression, not a numeric literal.
    FormulaValue,
    /// Entry resolves to a registry key already imported earlier in the file.
    DuplicateKey,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UnsupportedEntry {
    /// The measurement identifier as written in the file. Identifiers are
    /// measurement vocabulary, never personal data.
    pub name: String,
    pub kind: UnsupportedKind,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementImportResult {
    /// Canonical millimetre values keyed by registry key.
    pub values_mm: BTreeMap<String, f64>,
    /// Registry validation warnings (plausible-range and similar).
    pub warnings: Vec<RegistryIssue>,
    /// Deterministic report of every unmappable entry, in document order.
    pub unsupported: Vec<UnsupportedEntry>,
    /// Count of measurement entries examined, for honest UI reporting.
    pub entries_examined: u32,
}

/// Lexically scan the raw input for element nesting depth before the XML
/// parser ever runs. roxmltree recurses per nesting level, so unchecked deep
/// input is a stack-overflow denial of service; the depth bound must be
/// enforced here, ahead of parsing. Handles comments, CDATA sections,
/// processing instructions, and quoted attribute values so their contents
/// never count as markup. The scan is intentionally conservative: anything
/// it cannot tokenize cleanly still ends up rejected by the real parser.
fn prescan_depth(xml: &str) -> Result<(), KernelError> {
    let bytes = xml.as_bytes();
    let mut depth = 0usize;
    let mut position = 0usize;
    while position < bytes.len() {
        if bytes[position] != b'<' {
            position += 1;
            continue;
        }
        if bytes[position..].starts_with(b"<!--") {
            position = skip_until(bytes, position + 4, b"-->")?;
            continue;
        }
        if bytes[position..].starts_with(b"<![CDATA[") {
            position = skip_until(bytes, position + 9, b"]]>")?;
            continue;
        }
        if bytes[position..].starts_with(b"<?") {
            position = skip_until(bytes, position + 2, b"?>")?;
            continue;
        }
        let closing = bytes.get(position + 1) == Some(&b'/');
        // Find the end of this tag, skipping over quoted attribute values
        // so `>` or `/` inside quotes never miscounts structure.
        let mut cursor = position + 1;
        let mut self_closing = false;
        let mut tag_end = None;
        while cursor < bytes.len() {
            match bytes[cursor] {
                b'"' | b'\'' => {
                    let quote = bytes[cursor];
                    cursor += 1;
                    while cursor < bytes.len() && bytes[cursor] != quote {
                        cursor += 1;
                    }
                }
                b'>' => {
                    self_closing = cursor > position && bytes[cursor - 1] == b'/';
                    tag_end = Some(cursor);
                    break;
                }
                _ => {}
            }
            cursor += 1;
        }
        let Some(end) = tag_end else {
            break; // unterminated tag: the real parser rejects it as malformed
        };
        if closing {
            depth = depth.saturating_sub(1);
        } else if !self_closing {
            depth += 1;
            if depth > MAX_DEPTH {
                return Err(fail(format!(
                    "measurement XML nests deeper than the {MAX_DEPTH}-level import bound"
                )));
            }
        }
        position = end + 1;
    }
    Ok(())
}

fn skip_until(bytes: &[u8], from: usize, terminator: &[u8]) -> Result<usize, KernelError> {
    let mut index = from;
    while index + terminator.len() <= bytes.len() {
        if bytes[index..].starts_with(terminator) {
            return Ok(index + terminator.len());
        }
        index += 1;
    }
    // Unterminated comment/CDATA/PI: the XML parser will reject it as
    // malformed; scanning simply stops.
    Ok(bytes.len())
}

fn fail(message: impl Into<String>) -> KernelError {
    KernelError::validation(message)
}

/// Parse and convert an externally produced measurement file. Fails closed:
/// malformed XML, wrong root, missing/unknown unit, multisize files, and
/// non-positive imported values are all controlled errors.
pub fn import_measurements(xml: &str) -> Result<MeasurementImportResult, KernelError> {
    if xml.len() > MAX_INPUT_BYTES {
        return Err(fail(format!(
            "measurement file exceeds the {}-byte import bound",
            MAX_INPUT_BYTES
        )));
    }
    prescan_depth(xml)?;
    let document = roxmltree::Document::parse(xml)
        .map_err(|error| fail(format!("malformed measurement XML: {error}")))?;
    let root = document.root_element();
    match root.tag_name().name() {
        "vit" => {}
        "vst" => {
            return Err(fail(
                "multisize measurement files (vst) are not importable: they encode a grading table, not one body",
            ));
        }
        other => {
            return Err(fail(format!(
                "unrecognized measurement file root \"{other}\"; expected an individual measurement file"
            )));
        }
    }

    // Unit conversion is explicit and file-global; missing or unknown units
    // fail closed rather than guessing.
    let unit_text = root
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "unit")
        .and_then(|node| node.text())
        .map(str::trim)
        .ok_or_else(|| fail("measurement file declares no unit; refusing to guess"))?;
    let unit_factor = match unit_text {
        "mm" => 1.0,
        "cm" => CM_TO_MM,
        "inch" => INCH_TO_MM,
        other => {
            return Err(fail(format!(
                "unknown measurement unit \"{other}\"; supported units are mm, cm, inch"
            )));
        }
    };

    let body = root
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "body-measurements")
        .ok_or_else(|| fail("measurement file carries no body-measurements section"))?;

    // Structural stripping: nothing outside `body-measurements` is read, and
    // inside it only `name`/`value` attributes of `m` elements. The personal
    // subtree, notes, full_name/description attributes, and unknown elements
    // never enter the model. Depth is enforced iteratively.
    let registry = measurement_registry();
    let mut values_mm = BTreeMap::new();
    let mut unsupported = Vec::new();
    let mut entries_examined = 0u32;

    for node in body.children().filter(|node| node.is_element()) {
        enforce_depth(node, 1)?;
        if node.tag_name().name() != "m" {
            continue;
        }
        entries_examined += 1;
        if entries_examined as usize > MAX_ENTRIES {
            return Err(fail(format!(
                "measurement file exceeds the {MAX_ENTRIES}-entry import bound"
            )));
        }
        let name = node.attribute("name").unwrap_or("").trim().to_string();
        let raw_value = node.attribute("value").unwrap_or("").trim();
        if name.is_empty() {
            unsupported.push(UnsupportedEntry {
                name: "(unnamed entry)".to_string(),
                kind: UnsupportedKind::UnknownKey,
                reason: "entry carries no measurement identifier".to_string(),
            });
            continue;
        }
        if name.starts_with('@') {
            unsupported.push(UnsupportedEntry {
                name,
                kind: UnsupportedKind::CustomMeasurement,
                reason: "user-defined custom measurements are outside the registry vocabulary"
                    .to_string(),
            });
            continue;
        }
        let Ok(value) = raw_value.parse::<f64>() else {
            unsupported.push(UnsupportedEntry {
                name,
                kind: UnsupportedKind::FormulaValue,
                reason: "value is a formula expression, not a numeric literal; formulas are not evaluated at import".to_string(),
            });
            continue;
        };
        let Some(resolved) = registry.resolve_key(&name) else {
            unsupported.push(UnsupportedEntry {
                name,
                kind: UnsupportedKind::UnknownKey,
                reason: "measurement identifier is not in the registry alias table".to_string(),
            });
            continue;
        };
        let registry_key = resolved.to_string();
        if values_mm.contains_key(registry_key.as_str()) {
            unsupported.push(UnsupportedEntry {
                name,
                kind: UnsupportedKind::DuplicateKey,
                reason: format!(
                    "resolves to registry key \"{registry_key}\" already imported earlier in the file; first value kept"
                ),
            });
            continue;
        }
        // Dimensionless registry entries (size indices and similar) are not
        // lengths: unit conversion must not scale them.
        let is_dimensionless = registry
            .entry(&registry_key)
            .is_some_and(|entry| entry.dimension == "dimensionless");
        values_mm.insert(
            registry_key,
            if is_dimensionless {
                value
            } else {
                value * unit_factor
            },
        );
    }

    // Registry validation: positivity violations are errors that reject the
    // import; plausible-range violations are warnings on the result.
    let issues = registry.validate_values(&values_mm);
    let errors: Vec<&RegistryIssue> = issues
        .iter()
        .filter(|issue| issue.severity == RegistryIssueSeverity::Error)
        .collect();
    if !errors.is_empty() {
        let detail = errors
            .iter()
            .map(|issue| issue.message.clone())
            .collect::<Vec<_>>()
            .join("; ");
        return Err(fail(format!(
            "imported measurement values rejected: {detail}"
        )));
    }
    let warnings = issues
        .into_iter()
        .filter(|issue| issue.severity == RegistryIssueSeverity::Warning)
        .collect();

    Ok(MeasurementImportResult {
        values_mm,
        warnings,
        unsupported,
        entries_examined,
    })
}

fn enforce_depth(node: roxmltree::Node<'_, '_>, depth: usize) -> Result<(), KernelError> {
    if depth > MAX_DEPTH {
        return Err(fail(format!(
            "measurement XML nests deeper than the {MAX_DEPTH}-level import bound"
        )));
    }
    for child in node.children().filter(|child| child.is_element()) {
        enforce_depth(child, depth + 1)?;
    }
    Ok(())
}
