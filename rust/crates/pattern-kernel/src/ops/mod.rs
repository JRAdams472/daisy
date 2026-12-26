mod transforms;

use crate::error::{KernelError, KernelResult};
use crate::evaluate::{evaluate_expanded_pattern, validate_definition, EvaluationOptions};
use pattern_schema::{Layer, OpInvocation, PatternDefinition};
use serde_json::Value;
use std::collections::BTreeSet;

pub const MAX_OPS_PER_DEFINITION: usize = 32;
pub const MAX_OP_STRING_CHARS: usize = 200;
pub const MAX_OP_ARRAY_ITEMS: usize = 32;
pub const MAX_OP_ABS_MM: f64 = 100_000.0;
pub const MAX_EXPANDED_POINTS: usize = 4_096;
pub const MAX_EXPANDED_EDGES: usize = 2_048;
pub const MAX_EXPANDED_PIECES: usize = 128;

const SHIFT_KEYS: &[&str] = &["pieces", "pointRoles", "dxMm", "dyMm"];
const WAIST_DART_KEYS: &[&str] = &[];
const SLEEVE_KEYS: &[&str] = &["sizeIndex"];
const NECKLINE_KEYS: &[&str] = &[
    "frontDropMm",
    "backDropMm",
    "frontWidthMm",
    "backWidthMm",
    "style",
];
const STAND_COLLAR_KEYS: &[&str] = &[];
const FLAT_COLLAR_KEYS: &[&str] = &["overlapMm", "cbWidthMm", "cfWidthMm"];
const RUFFLE_KEYS: &[&str] = &["piece", "fullness", "depthMm"];
const SLIT_KEYS: &[&str] = &["piece", "slitDepthMm", "pleatDepthMm"];
const BOX_PLEAT_KEYS: &[&str] = &["piece", "positionMm", "underlayMm", "stitchDownMm"];

pub fn supported_op_kind(kind: &str) -> bool {
    matches!(
        kind,
        "shiftPoints"
            | "bodiceWaistDarts"
            | "sleeve"
            | "neckline"
            | "standCollar"
            | "flatCollar"
            | "ruffle"
            | "slit"
            | "boxPleat"
    )
}

fn allowed_keys(kind: &str) -> Option<&'static [&'static str]> {
    match kind {
        "shiftPoints" => Some(SHIFT_KEYS),
        "bodiceWaistDarts" => Some(WAIST_DART_KEYS),
        "sleeve" => Some(SLEEVE_KEYS),
        "neckline" => Some(NECKLINE_KEYS),
        "standCollar" => Some(STAND_COLLAR_KEYS),
        "flatCollar" => Some(FLAT_COLLAR_KEYS),
        "ruffle" => Some(RUFFLE_KEYS),
        "slit" => Some(SLIT_KEYS),
        "boxPleat" => Some(BOX_PLEAT_KEYS),
        _ => None,
    }
}

fn validate_string(value: &str, context: &str) -> KernelResult<()> {
    if value.trim().is_empty() {
        return Err(KernelError::validation(format!(
            "{context} cannot be empty"
        )));
    }
    if value.chars().count() > MAX_OP_STRING_CHARS {
        return Err(KernelError::validation(format!(
            "{context} exceeds {MAX_OP_STRING_CHARS} characters"
        )));
    }
    Ok(())
}

fn validate_number(value: &Value, context: &str) -> KernelResult<()> {
    let Some(number) = value.as_f64() else {
        return Err(KernelError::validation(format!(
            "{context} must be a number"
        )));
    };
    if !number.is_finite() {
        return Err(KernelError::validation(format!("{context} must be finite")));
    }
    if number.abs() > MAX_OP_ABS_MM {
        return Err(KernelError::validation(format!(
            "{context} exceeds the {MAX_OP_ABS_MM} mm platform limit"
        )));
    }
    Ok(())
}

fn validate_string_array(value: &Value, context: &str) -> KernelResult<()> {
    let Some(items) = value.as_array() else {
        return Err(KernelError::validation(format!(
            "{context} must be an array of strings"
        )));
    };
    if items.is_empty() || items.len() > MAX_OP_ARRAY_ITEMS {
        return Err(KernelError::validation(format!(
            "{context} must contain between 1 and {MAX_OP_ARRAY_ITEMS} strings"
        )));
    }
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(KernelError::validation(format!(
                "{context} must be an array of strings"
            )));
        };
        validate_string(text, context)?;
    }
    Ok(())
}

fn validate_one_op(op: &OpInvocation, index: usize) -> KernelResult<()> {
    let context = format!("op {} kind", index + 1);
    validate_string(&op.kind, &context)?;
    let Some(keys) = allowed_keys(&op.kind) else {
        return Err(KernelError::validation(format!(
            "Unknown op kind \"{}\" at position {}",
            op.kind,
            index + 1
        )));
    };
    if op.params.is_null() {
        if op.kind == "ruffle" {
            return Err(KernelError::validation(
                "ruffle op requires a \"piece\" parameter",
            ));
        }
        return Ok(());
    }
    let Some(params) = op.params.as_object() else {
        return Err(KernelError::validation(format!(
            "op {} params must be an object",
            index + 1
        )));
    };
    for key in params.keys() {
        if !keys.contains(&key.as_str()) {
            return Err(KernelError::validation(format!(
                "op {} ({}) has unsupported param \"{key}\"",
                index + 1,
                op.kind
            )));
        }
    }
    for (key, value) in params {
        let param_context = format!("op {} ({}) param \"{key}\"", index + 1, op.kind);
        match key.as_str() {
            "pieces" | "pointRoles" => validate_string_array(value, &param_context)?,
            "piece" => {
                let Some(text) = value.as_str() else {
                    return Err(KernelError::validation(format!(
                        "{param_context} must be a string"
                    )));
                };
                validate_string(text, &param_context)?;
            }
            "style" => {
                if value.as_str() != Some("curve") && value.as_str() != Some("v") {
                    return Err(KernelError::validation(format!(
                        "{param_context} must be \"curve\" or \"v\""
                    )));
                }
            }
            _ => validate_number(value, &param_context)?,
        }
    }
    if op.kind == "shiftPoints" && !params.contains_key("pointRoles") {
        return Err(KernelError::validation(
            "shiftPoints op requires a \"pointRoles\" parameter",
        ));
    }
    if op.kind == "ruffle" && !params.contains_key("piece") {
        return Err(KernelError::validation(
            "ruffle op requires a \"piece\" parameter",
        ));
    }
    Ok(())
}

pub fn validate_op_invocations(definition: &PatternDefinition) -> KernelResult<()> {
    if definition.ops.len() > MAX_OPS_PER_DEFINITION {
        return Err(KernelError::validation(format!(
            "Pattern definitions are limited to {MAX_OPS_PER_DEFINITION} ops"
        )));
    }
    for (index, op) in definition.ops.iter().enumerate() {
        validate_one_op(op, index)?;
    }
    Ok(())
}

/// Expand platform ops into ephemeral schema entities. The input definition is
/// never mutated; the returned definition has an empty op list and is safe to
/// evaluate without re-entering op expansion.
pub fn expand_pattern_ops(
    definition: &PatternDefinition,
    options: &EvaluationOptions,
) -> KernelResult<PatternDefinition> {
    validate_definition(definition)?;
    let mut working = definition.clone();
    working.ops = Vec::new();
    if definition.ops.is_empty() {
        return Ok(working);
    }

    let mut measurement_options = options.clone();
    measurement_options.point_deltas.clear();
    for (index, op) in definition.ops.iter().enumerate() {
        let evaluation = evaluate_expanded_pattern(&working, &measurement_options)?;
        working = transforms::apply_op(working, op, index, &evaluation, &measurement_options)?;
        validate_definition(&working)?;
        if working.points.len() > MAX_EXPANDED_POINTS
            || working.segments.len() + working.curves.len() > MAX_EXPANDED_EDGES
            || working.pieces.len() > MAX_EXPANDED_PIECES
        {
            return Err(KernelError::validation(
                "Op expansion exceeds the platform entity budget",
            ));
        }
    }
    working.ops = Vec::new();
    Ok(working)
}

pub(crate) fn escape_expression_string(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

pub(crate) fn point_expr(name: &str, axis: &str) -> String {
    format!("point(\"{}\").{axis}", escape_expression_string(name))
}

pub(crate) fn number_expr(value: f64) -> String {
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    let normalized = if rounded == 0.0 { 0.0 } else { rounded };
    let mut text = format!("{normalized:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

pub(crate) fn shifted_expr(expr: &str, delta: f64) -> String {
    if delta.abs() < 1e-9 {
        expr.to_string()
    } else if delta > 0.0 {
        format!("({expr}) + {}", number_expr(delta))
    } else {
        format!("({expr}) - {}", number_expr(-delta))
    }
}

pub(crate) fn offset_expr(expr: &str, delta: f64) -> String {
    if delta.abs() < 1e-6 {
        expr.to_string()
    } else {
        shifted_expr(expr, delta)
    }
}

pub(crate) struct OpBuilder {
    pub definition: PatternDefinition,
    pub layer_id: String,
    op_index: usize,
}

impl OpBuilder {
    pub fn new(mut definition: PatternDefinition, op: &OpInvocation, op_index: usize) -> Self {
        let layer_id = format!("layer-op-{}-{}", op_index + 1, op.kind);
        if !definition.layers.iter().any(|layer| layer.id == layer_id) {
            definition.layers.push(Layer {
                id: layer_id.clone(),
                visible: Some(true),
            });
        }
        Self {
            definition,
            layer_id,
            op_index,
        }
    }

    pub fn unique_entity_name(&self, base: &str) -> String {
        let exists = |name: &str| {
            self.definition.points.contains_key(name)
                || self.definition.segments.contains_key(name)
                || self.definition.curves.contains_key(name)
        };
        if !exists(base) {
            return base.to_string();
        }
        let indexed = format!("{base} (op {})", self.op_index + 1);
        if !exists(&indexed) {
            return indexed;
        }
        for suffix in 2..10_000 {
            let candidate = format!("{indexed}.{suffix}");
            if !exists(&candidate) {
                return candidate;
            }
        }
        unreachable!("entity namespace exhausted")
    }

    pub fn add_point(
        &mut self,
        base: &str,
        x: impl Into<String>,
        y: impl Into<String>,
        roles: &[&str],
    ) -> String {
        let name = self.unique_entity_name(base);
        self.definition.points.insert(
            name.clone(),
            pattern_schema::Point {
                layer: self.layer_id.clone(),
                x: x.into(),
                y: y.into(),
                roles: roles.iter().map(|role| (*role).to_string()).collect(),
            },
        );
        name
    }

    pub fn add_segment(&mut self, base: &str, from: &str, to: &str, roles: &[&str]) -> String {
        let name = self.unique_entity_name(base);
        self.definition.segments.insert(
            name.clone(),
            pattern_schema::Segment {
                layer: self.layer_id.clone(),
                from: from.to_string(),
                to: to.to_string(),
                roles: roles.iter().map(|role| (*role).to_string()).collect(),
            },
        );
        name
    }

    pub fn add_curve(
        &mut self,
        base: &str,
        through: &[String],
        tension: f64,
        roles: &[&str],
    ) -> String {
        let name = self.unique_entity_name(base);
        self.definition.curves.insert(
            name.clone(),
            pattern_schema::Curve {
                layer: self.layer_id.clone(),
                tension,
                through: through.to_vec(),
                roles: roles.iter().map(|role| (*role).to_string()).collect(),
            },
        );
        name
    }

    pub fn ensure_body_parameter(&mut self, name: &str, default_mm: f64, min_mm: f64, max_mm: f64) {
        self.definition
            .parameters
            .entry(name.to_string())
            .or_insert_with(|| pattern_schema::Parameter {
                kind: pattern_schema::ParameterKind::Body,
                default_mm: Some(default_mm),
                min_mm: Some(min_mm),
                max_mm: Some(max_mm),
                expr: None,
            });
    }

    pub fn unique_piece_id(&self, base: &str) -> String {
        let existing = self
            .definition
            .pieces
            .iter()
            .map(|piece| piece.id.as_str())
            .collect::<BTreeSet<_>>();
        if !existing.contains(base) {
            return base.to_string();
        }
        for suffix in 2..10_000 {
            let candidate = format!("{base}-{suffix}");
            if !existing.contains(candidate.as_str()) {
                return candidate;
            }
        }
        unreachable!("piece id namespace exhausted")
    }
}
