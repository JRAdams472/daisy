use crate::error::{KernelError, KernelResult};
use crate::expr::{parse_expression, Axis, BinaryOp, ComparisonOp, Expr, UnaryOp};
use crate::geometry::{
    catmull_rom_to_cubics, cubic_length, dist, drafting_increment_mm, round_to_step, Vec2,
};
use pattern_schema::{EdgeRef, PatternDefinition};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use ts_rs::TS;

const MAX_EVALUATION_DEPTH: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum UnitSystem {
    Metric,
    Imperial,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct EvaluationOptions {
    pub units: UnitSystem,
    pub overrides: BTreeMap<String, f64>,
    pub point_deltas: BTreeMap<String, Vec2>,
}

impl Default for EvaluationOptions {
    fn default() -> Self {
        Self {
            units: UnitSystem::Metric,
            overrides: BTreeMap::new(),
            point_deltas: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Evaluation {
    pub parameters: BTreeMap<String, f64>,
    pub points: BTreeMap<String, Vec2>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
enum EvalKey {
    Parameter(String),
    PointCoord(String, Axis),
}

impl EvalKey {
    fn label(&self) -> String {
        match self {
            Self::Parameter(name) => format!("parameter \"{name}\""),
            Self::PointCoord(point, Axis::X) => format!("point(\"{point}\").x"),
            Self::PointCoord(point, Axis::Y) => format!("point(\"{point}\").y"),
        }
    }
}

pub fn evaluate_pattern(
    definition: &PatternDefinition,
    options: &EvaluationOptions,
) -> KernelResult<Evaluation> {
    if definition.ops.is_empty() {
        return evaluate_expanded_pattern(definition, options);
    }
    let expanded = crate::ops::expand_pattern_ops(definition, options)?;
    evaluate_expanded_pattern(&expanded, options)
}

pub(crate) fn evaluate_expanded_pattern(
    definition: &PatternDefinition,
    options: &EvaluationOptions,
) -> KernelResult<Evaluation> {
    validate_definition(definition)?;
    let mut evaluator = Evaluator::new(definition, options);

    for name in definition.parameters.keys() {
        evaluator.parameter(name)?;
    }
    for name in definition.points.keys() {
        evaluator.point(name)?;
    }

    let mut parameters = evaluator
        .parameter_cache
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    parameters
        .entry("unitStep".to_string())
        .or_insert(evaluator.unit_step);
    let points = evaluator
        .point_cache
        .into_iter()
        .map(|(name, axes)| {
            let x = axes.get(&Axis::X).copied().unwrap_or(0.0);
            let y = axes.get(&Axis::Y).copied().unwrap_or(0.0);
            (name, Vec2::new(x, y))
        })
        .collect();
    Ok(Evaluation { parameters, points })
}

pub fn validate_definition(definition: &PatternDefinition) -> KernelResult<()> {
    if definition.schema_version != 1 {
        return Err(KernelError::validation(format!(
            "Unsupported schemaVersion {}; expected 1",
            definition.schema_version
        )));
    }

    let mut layer_ids = HashSet::new();
    for layer in &definition.layers {
        if !layer_ids.insert(layer.id.as_str()) {
            return Err(KernelError::validation(format!(
                "Duplicate layer id \"{}\"",
                layer.id
            )));
        }
    }
    let require_layer = |id: &str| -> KernelResult<()> {
        if layer_ids.contains(id) {
            Ok(())
        } else {
            Err(KernelError::UnknownLayer { id: id.to_string() })
        }
    };

    for (name, parameter) in &definition.parameters {
        if name.trim().is_empty() {
            return Err(KernelError::validation("Parameter names cannot be empty"));
        }
        if let Some(expr) = &parameter.expr {
            parse_expression(expr)?;
        }
        for (field, value) in [
            ("defaultMm", parameter.default_mm),
            ("minMm", parameter.min_mm),
            ("maxMm", parameter.max_mm),
        ] {
            if matches!(value, Some(value) if !value.is_finite()) {
                return Err(KernelError::validation(format!(
                    "Parameter \"{name}\" has a non-finite {field}"
                )));
            }
        }
        if let (Some(min), Some(max)) = (parameter.min_mm, parameter.max_mm) {
            if min > max {
                return Err(KernelError::validation(format!(
                    "Parameter \"{name}\" has minMm greater than maxMm"
                )));
            }
        }
    }

    for (name, point) in &definition.points {
        require_layer(&point.layer)?;
        parse_expression(&point.x)?;
        parse_expression(&point.y)?;
        if name.trim().is_empty() {
            return Err(KernelError::validation("Point names cannot be empty"));
        }
    }

    let mut entity_names = HashSet::new();
    for name in definition.points.keys() {
        entity_names.insert(name.as_str());
    }
    for (name, segment) in &definition.segments {
        require_layer(&segment.layer)?;
        if name.trim().is_empty() {
            return Err(KernelError::validation("Segment names cannot be empty"));
        }
        if !entity_names.insert(name.as_str()) {
            return Err(KernelError::validation(format!(
                "Duplicate segment/curve entity name \"{name}\""
            )));
        }
        require_point(definition, &segment.from)?;
        require_point(definition, &segment.to)?;
    }
    for (name, curve) in &definition.curves {
        require_layer(&curve.layer)?;
        if name.trim().is_empty() {
            return Err(KernelError::validation("Curve names cannot be empty"));
        }
        if !entity_names.insert(name.as_str()) {
            return Err(KernelError::validation(format!(
                "Duplicate segment/curve entity name \"{name}\""
            )));
        }
        if curve.through.len() < 2 {
            return Err(KernelError::validation(format!(
                "Curve \"{name}\" requires at least two through-points"
            )));
        }
        validate_tension(curve.tension)?;
        for point in &curve.through {
            require_point(definition, point)?;
        }
    }

    let mut piece_ids = HashSet::new();
    for piece in &definition.pieces {
        if !piece_ids.insert(piece.id.as_str()) {
            return Err(KernelError::validation(format!(
                "Duplicate piece id \"{}\"",
                piece.id
            )));
        }
        if piece.boundary.is_empty() {
            return Err(KernelError::validation(format!(
                "Piece \"{}\" has an empty boundary",
                piece.id
            )));
        }
        for boundary_edge in &piece.boundary {
            edge_endpoint_names(definition, &boundary_edge.edge)?;
            if !boundary_edge.allowance_mm.is_finite() {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" seam allowances must be finite",
                    piece.id
                )));
            }
            // Schema doc §8.1: negative allowances are meaningless in
            // production and rejected; zero is valid (edge without
            // allowance), tiny positive values pass through.
            if boundary_edge.allowance_mm < 0.0 {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" seam allowances must not be negative",
                    piece.id
                )));
            }
        }
        for index in 0..piece.boundary.len() {
            let current = edge_endpoint_names(definition, &piece.boundary[index].edge)?;
            let next = edge_endpoint_names(
                definition,
                &piece.boundary[(index + 1) % piece.boundary.len()].edge,
            )?;
            if current.1 != next.0 {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" boundary is not closed by named points: \"{}\" does not connect to \"{}\"",
                    piece.id, current.1, next.0
                )));
            }
        }
        if let Some(grainline) = &piece.grainline {
            require_point(definition, &grainline.from)?;
            require_point(definition, &grainline.to)?;
        }
        for notch in &piece.notches {
            require_point(definition, &notch.point)?;
            // Schema doc section 9.1: notch geometry is positive finite;
            // widthMm and angleDeg are alternative specifications of one
            // degree of freedom and cannot both be present.
            for (field, value) in [
                ("depthMm", notch.depth_mm),
                ("widthMm", notch.width_mm),
                ("angleDeg", notch.angle_deg),
            ] {
                if let Some(value) = value {
                    if !value.is_finite() || value <= 0.0 {
                        return Err(KernelError::validation(format!(
                            "Notch \"{}\" in piece \"{}\" has a non-positive or non-finite {field}",
                            notch.point, piece.id
                        )));
                    }
                }
            }
            if let Some(angle) = notch.angle_deg {
                if angle >= 170.0 {
                    return Err(KernelError::validation(format!(
                        "Notch \"{}\" in piece \"{}\" has angleDeg >= 170, which is not a V",
                        notch.point, piece.id
                    )));
                }
            }
            if notch.width_mm.is_some() && notch.angle_deg.is_some() {
                return Err(KernelError::validation(format!(
                    "Notch \"{}\" in piece \"{}\" carries both widthMm and angleDeg, which are alternative specifications of the same degree of freedom",
                    notch.point, piece.id
                )));
            }
        }
        // Schema doc section 9.3: foldEdge must index the boundary, and the
        // fold edge carries no allowance by construction.
        if let Some(fold_edge) = piece.fold_edge {
            if fold_edge >= piece.boundary.len() {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" foldEdge index {fold_edge} is outside the {}-edge boundary",
                    piece.id,
                    piece.boundary.len()
                )));
            }
            if piece.boundary[fold_edge].allowance_mm != 0.0 {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" fold edge carries a non-zero allowanceMm; fold edges have no allowance by construction",
                    piece.id
                )));
            }
        }
        // Schema doc section 9.2: internal paths must reference known
        // entities and must not duplicate the piece's own boundary edges.
        for path in &piece.internal_paths {
            edge_endpoint_names(definition, &path.edge)?;
            let boundary_entity = |edge: &EdgeRef| -> Option<String> {
                match edge {
                    EdgeRef::Segment { segment, .. } => Some(segment.clone()),
                    EdgeRef::Curve { curve, .. } => Some(curve.clone()),
                    EdgeRef::InlinePoints { .. } => None,
                }
            };
            if let Some(entity) = boundary_entity(&path.edge) {
                let on_boundary = piece.boundary.iter().any(|boundary_edge| {
                    boundary_entity(&boundary_edge.edge).as_deref() == Some(entity.as_str())
                });
                if on_boundary {
                    return Err(KernelError::validation(format!(
                        "Internal path in piece \"{}\" references \"{entity}\", which is already part of the piece boundary",
                        piece.id
                    )));
                }
            }
        }
        // Schema doc section 9.4: label templates are bounded, carry only
        // supported placeholders, and print at a positive finite size.
        if let Some(label) = &piece.label {
            if label.template.len() > 200 {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" label template exceeds the 200-character bound",
                    piece.id
                )));
            }
            if let Some(size_mm) = label.size_mm {
                if !size_mm.is_finite() || size_mm <= 0.0 {
                    return Err(KernelError::validation(format!(
                        "Piece \"{}\" label sizeMm must be positive finite",
                        piece.id
                    )));
                }
            }
            const PLACEHOLDERS: [&str; 5] =
                ["name", "quantity", "patternName", "sizeIndex", "date"];
            let mut rest = label.template.as_str();
            while let Some(open) = rest.find('{') {
                let after = &rest[open + 1..];
                let Some(close) = after.find('}') else {
                    return Err(KernelError::validation(format!(
                        "Piece \"{}\" label template has an unterminated placeholder",
                        piece.id
                    )));
                };
                let placeholder = &after[..close];
                if !PLACEHOLDERS.contains(&placeholder) {
                    return Err(KernelError::validation(format!(
                        "Piece \"{}\" label template uses unsupported placeholder \"{{{placeholder}}}\"; supported: {}",
                        piece.id,
                        PLACEHOLDERS.map(|p| format!("{{{p}}}")).join(", ")
                    )));
                }
                rest = &after[close + 1..];
            }
        }
        for segment in piece.dart_intakes.iter().chain(piece.dart_folds.iter()) {
            if !definition.segments.contains_key(segment) {
                return Err(KernelError::UnknownEntity {
                    name: segment.clone(),
                });
            }
        }
        for drill_hole in &piece.drill_holes {
            require_point(definition, &drill_hole.center)?;
            if !matches!(
                drill_hole.radius_mm.partial_cmp(&0.0),
                Some(std::cmp::Ordering::Greater)
            ) {
                return Err(KernelError::validation(format!(
                    "Drill hole in piece \"{}\" must have a positive radius",
                    piece.id
                )));
            }
        }
    }

    crate::ops::validate_op_invocations(definition)?;
    validate_static_expression_graph(definition)?;
    Ok(())
}

fn validate_static_expression_graph(definition: &PatternDefinition) -> KernelResult<()> {
    let mut edges = std::collections::BTreeMap::<EvalKey, Vec<EvalKey>>::new();
    for (name, parameter) in &definition.parameters {
        let node = EvalKey::Parameter(name.clone());
        let dependencies = if let Some(expression) = &parameter.expr {
            static_expression_dependencies(definition, &parse_expression(expression)?)?
        } else {
            Vec::new()
        };
        edges.insert(node, dependencies);
    }
    for (name, point) in &definition.points {
        edges.insert(
            EvalKey::PointCoord(name.clone(), Axis::X),
            static_expression_dependencies(definition, &parse_expression(&point.x)?)?,
        );
        edges.insert(
            EvalKey::PointCoord(name.clone(), Axis::Y),
            static_expression_dependencies(definition, &parse_expression(&point.y)?)?,
        );
    }

    let mut states = HashMap::<EvalKey, u8>::new();
    let mut stack = Vec::new();
    for node in edges.keys() {
        visit_static_node(node, &edges, &mut states, &mut stack)?;
    }
    Ok(())
}

fn visit_static_node(
    node: &EvalKey,
    edges: &std::collections::BTreeMap<EvalKey, Vec<EvalKey>>,
    states: &mut HashMap<EvalKey, u8>,
    stack: &mut Vec<EvalKey>,
) -> KernelResult<()> {
    match states.get(node).copied().unwrap_or(0) {
        2 => return Ok(()),
        1 => {
            let index = stack
                .iter()
                .position(|candidate| candidate == node)
                .unwrap_or(0);
            let mut chain = stack[index..]
                .iter()
                .map(EvalKey::label)
                .collect::<Vec<_>>();
            chain.push(node.label());
            return Err(KernelError::Cycle { chain });
        }
        _ => {}
    }
    if stack.len() >= MAX_EVALUATION_DEPTH {
        return Err(KernelError::validation(
            "Static dependency graph exceeds the maximum evaluation depth",
        ));
    }
    states.insert(node.clone(), 1);
    stack.push(node.clone());
    let result = (|| {
        if let Some(dependencies) = edges.get(node) {
            for dependency in dependencies {
                visit_static_node(dependency, edges, states, stack)?;
            }
        }
        Ok(())
    })();
    stack.pop();
    if result.is_ok() {
        states.insert(node.clone(), 2);
    } else {
        states.remove(node);
    }
    result
}

fn static_expression_dependencies(
    definition: &PatternDefinition,
    ast: &Expr,
) -> KernelResult<Vec<EvalKey>> {
    let mut dependencies = Vec::new();
    collect_static_expression_dependencies(definition, ast, &mut dependencies)?;
    dependencies.sort();
    dependencies.dedup();
    Ok(dependencies)
}

fn collect_static_expression_dependencies(
    definition: &PatternDefinition,
    ast: &Expr,
    dependencies: &mut Vec<EvalKey>,
) -> KernelResult<()> {
    match ast {
        Expr::Number(_) | Expr::StringLiteral(_) => {}
        Expr::Parameter(name) => {
            if name == "unitStep" && !definition.parameters.contains_key(name) {
                return Ok(());
            }
            if !definition.parameters.contains_key(name) {
                return Err(KernelError::UnknownParameter { name: name.clone() });
            }
            dependencies.push(EvalKey::Parameter(name.clone()));
        }
        Expr::PointCoord { point, axis } => {
            require_point(definition, point)?;
            dependencies.push(EvalKey::PointCoord(point.clone(), *axis));
        }
        Expr::Unary { operand, .. } => {
            collect_static_expression_dependencies(definition, operand, dependencies)?;
        }
        Expr::Binary { left, right, .. } | Expr::Comparison { left, right, .. } => {
            collect_static_expression_dependencies(definition, left, dependencies)?;
            collect_static_expression_dependencies(definition, right, dependencies)?;
        }
        Expr::Call { name, args } => {
            if name == "len" {
                let entity = string_argument(&args[0], "len", 1)?;
                let from = string_argument(&args[1], "len", 2)?;
                let to = string_argument(&args[2], "len", 3)?;
                collect_static_len_dependencies(definition, entity, from, to, dependencies)?;
            } else {
                for arg in args {
                    collect_static_expression_dependencies(definition, arg, dependencies)?;
                }
            }
        }
    }
    Ok(())
}

fn collect_static_len_dependencies(
    definition: &PatternDefinition,
    entity: &str,
    from: &str,
    to: &str,
    dependencies: &mut Vec<EvalKey>,
) -> KernelResult<()> {
    if from == to {
        return Err(KernelError::validation(format!(
            "len(\"{entity}\") endpoints must be distinct"
        )));
    }
    if let Some(segment) = definition.segments.get(entity) {
        let forward = segment.from == from && segment.to == to;
        let reverse = segment.from == to && segment.to == from;
        if !forward && !reverse {
            return Err(KernelError::validation(format!(
                "Points \"{from}\" and \"{to}\" are not endpoints of segment \"{entity}\""
            )));
        }
        for point in [&segment.from, &segment.to] {
            dependencies.push(EvalKey::PointCoord(point.clone(), Axis::X));
            dependencies.push(EvalKey::PointCoord(point.clone(), Axis::Y));
        }
        return Ok(());
    }
    if let Some(curve) = definition.curves.get(entity) {
        let from_index = curve.through.iter().position(|point| point == from);
        let to_index = curve.through.iter().position(|point| point == to);
        if from_index.is_none() || to_index.is_none() {
            return Err(KernelError::validation(format!(
                "Points \"{from}\" and \"{to}\" must lie on curve \"{entity}\""
            )));
        }
        if from_index == to_index {
            return Err(KernelError::validation(format!(
                "len(\"{entity}\") endpoints must occupy distinct curve positions"
            )));
        }
        for point in &curve.through {
            dependencies.push(EvalKey::PointCoord(point.clone(), Axis::X));
            dependencies.push(EvalKey::PointCoord(point.clone(), Axis::Y));
        }
        return Ok(());
    }
    Err(KernelError::UnknownEntity {
        name: entity.to_string(),
    })
}

fn require_point(definition: &PatternDefinition, name: &str) -> KernelResult<()> {
    if definition.points.contains_key(name) {
        Ok(())
    } else {
        Err(KernelError::UnknownPoint {
            name: name.to_string(),
        })
    }
}

fn validate_tension(tension: f64) -> KernelResult<()> {
    if tension > 0.0 && tension <= 1.0 {
        Ok(())
    } else {
        Err(KernelError::validation("Curve tension must be in (0, 1]"))
    }
}

pub fn edge_endpoint_names(
    definition: &PatternDefinition,
    edge: &EdgeRef,
) -> KernelResult<(String, String)> {
    match edge {
        EdgeRef::Segment { segment, reverse } => {
            let segment =
                definition
                    .segments
                    .get(segment)
                    .ok_or_else(|| KernelError::UnknownEntity {
                        name: segment.clone(),
                    })?;
            if matches!(reverse, Some(true)) {
                Ok((segment.to.clone(), segment.from.clone()))
            } else {
                Ok((segment.from.clone(), segment.to.clone()))
            }
        }
        EdgeRef::Curve { curve, reverse } => {
            let curve = definition
                .curves
                .get(curve)
                .ok_or_else(|| KernelError::UnknownEntity {
                    name: curve.clone(),
                })?;
            if curve.through.len() < 2 {
                return Err(KernelError::validation(
                    "Curve boundary reference requires at least two through-points",
                ));
            }
            if matches!(reverse, Some(true)) {
                Ok((
                    curve.through[curve.through.len() - 1].clone(),
                    curve.through[0].clone(),
                ))
            } else {
                Ok((
                    curve.through[0].clone(),
                    curve.through[curve.through.len() - 1].clone(),
                ))
            }
        }
        EdgeRef::InlinePoints {
            points,
            tension,
            reverse,
        } => {
            if reverse.is_some() {
                // Schema doc section 9.5: reverse is meaningless on inline
                // spans - the author controls the point order directly.
                return Err(KernelError::validation(
                    "reverse is meaningless on inline point spans; order the points directly",
                ));
            }
            if points.len() < 2 {
                return Err(KernelError::validation(
                    "Inline piece boundary spans require at least two points",
                ));
            }
            if let Some(tension) = tension {
                validate_tension(*tension)?;
            }
            for point in points {
                require_point(definition, point)?;
            }
            Ok((points[0].clone(), points[points.len() - 1].clone()))
        }
    }
}

struct Evaluator<'a> {
    definition: &'a PatternDefinition,
    options: &'a EvaluationOptions,
    unit_step: f64,
    parameter_cache: HashMap<String, f64>,
    point_cache: HashMap<String, HashMap<Axis, f64>>,
    length_cache: HashMap<(String, String, String), f64>,
    stack: Vec<EvalKey>,
}

impl<'a> Evaluator<'a> {
    fn new(definition: &'a PatternDefinition, options: &'a EvaluationOptions) -> Self {
        let system_step = drafting_increment_mm(options.units == UnitSystem::Imperial);
        let unit_step = if definition.parameters.contains_key("unitStep") {
            system_step
        } else {
            options
                .overrides
                .get("unitStep")
                .copied()
                .unwrap_or(system_step)
        };
        Self {
            definition,
            options,
            unit_step,
            parameter_cache: HashMap::new(),
            point_cache: HashMap::new(),
            length_cache: HashMap::new(),
            stack: Vec::new(),
        }
    }

    fn parameter(&mut self, name: &str) -> KernelResult<f64> {
        if name == "unitStep" && !self.definition.parameters.contains_key(name) {
            return Ok(self.unit_step);
        }
        if let Some(value) = self.parameter_cache.get(name) {
            return Ok(*value);
        }
        let parameter = self
            .definition
            .parameters
            .get(name)
            .cloned()
            .ok_or_else(|| KernelError::UnknownParameter {
                name: name.to_string(),
            })?;
        let key = EvalKey::Parameter(name.to_string());
        self.begin(key.clone())?;
        let result = (|| {
            let value = if let Some(expr) = &parameter.expr {
                let ast = parse_expression(expr)?;
                self.eval_expr(&ast)?
            } else if let Some(value) = self.options.overrides.get(name) {
                *value
            } else if let Some(value) = parameter.default_mm {
                value
            } else {
                return Err(KernelError::evaluation(format!(
                    "Missing measurement or parameter value: \"{name}\""
                )));
            };
            if !value.is_finite() {
                return Err(KernelError::evaluation(format!(
                    "Parameter \"{name}\" produced a non-finite value"
                )));
            }
            if let Some(min) = parameter.min_mm {
                if value < min {
                    return Err(KernelError::validation(format!(
                        "Parameter \"{name}\" is below minMm ({value} < {min})"
                    )));
                }
            }
            if let Some(max) = parameter.max_mm {
                if value > max {
                    return Err(KernelError::validation(format!(
                        "Parameter \"{name}\" is above maxMm ({value} > {max})"
                    )));
                }
            }
            Ok(value)
        })();
        self.end(&key);
        let value = result?;
        self.parameter_cache.insert(name.to_string(), value);
        Ok(value)
    }

    fn point(&mut self, name: &str) -> KernelResult<Vec2> {
        let x = self.point_coord(name, Axis::X)?;
        let y = self.point_coord(name, Axis::Y)?;
        Ok(Vec2::new(x, y))
    }

    fn point_coord(&mut self, name: &str, axis: Axis) -> KernelResult<f64> {
        if let Some(value) = self.point_cache.get(name).and_then(|axes| axes.get(&axis)) {
            return Ok(*value);
        }
        let point =
            self.definition
                .points
                .get(name)
                .cloned()
                .ok_or_else(|| KernelError::UnknownPoint {
                    name: name.to_string(),
                })?;
        let expression = match axis {
            Axis::X => point.x,
            Axis::Y => point.y,
        };
        let key = EvalKey::PointCoord(name.to_string(), axis);
        self.begin(key.clone())?;
        let result = (|| {
            let ast = parse_expression(&expression)?;
            let value = self.eval_expr(&ast)?;
            if !value.is_finite() {
                return Err(KernelError::evaluation(format!(
                    "Point \"{name}\" produced a non-finite coordinate"
                )));
            }
            let delta = self
                .options
                .point_deltas
                .get(name)
                .copied()
                .unwrap_or_default();
            let value = match axis {
                Axis::X => value + delta.x,
                Axis::Y => value + delta.y,
            };
            if !value.is_finite() {
                return Err(KernelError::evaluation(format!(
                    "Point \"{name}\" alteration produced a non-finite coordinate"
                )));
            }
            Ok(value)
        })();
        self.end(&key);
        let value = result?;
        self.point_cache
            .entry(name.to_string())
            .or_default()
            .insert(axis, value);
        Ok(value)
    }

    fn begin(&mut self, key: EvalKey) -> KernelResult<()> {
        if self.stack.len() >= MAX_EVALUATION_DEPTH {
            return Err(KernelError::evaluation(
                "Dependency graph exceeds the maximum evaluation depth",
            ));
        }
        if let Some(index) = self.stack.iter().position(|candidate| *candidate == key) {
            let mut chain = self.stack[index..]
                .iter()
                .map(EvalKey::label)
                .collect::<Vec<_>>();
            chain.push(key.label());
            return Err(KernelError::Cycle { chain });
        }
        self.stack.push(key);
        Ok(())
    }

    fn end(&mut self, key: &EvalKey) {
        if self.stack.last() == Some(key) {
            self.stack.pop();
        }
    }

    fn eval_expr(&mut self, ast: &Expr) -> KernelResult<f64> {
        let value = self.eval_expr_inner(ast)?;
        if !value.is_finite() {
            return Err(KernelError::evaluation(
                "Expression produced a non-finite value",
            ));
        }
        Ok(value)
    }

    fn eval_expr_inner(&mut self, ast: &Expr) -> KernelResult<f64> {
        match ast {
            Expr::Number(value) => Ok(*value),
            Expr::StringLiteral(_) => Err(KernelError::evaluation(
                "Quoted names are only valid in point() and len() references",
            )),
            Expr::Parameter(name) => self.parameter(name),
            Expr::PointCoord { point, axis } => self.point_coord(point, *axis),
            Expr::Unary { op, operand } => {
                let value = self.eval_expr(operand)?;
                Ok(match op {
                    UnaryOp::Plus => value,
                    UnaryOp::Minus => -value,
                })
            }
            Expr::Binary { op, left, right } => {
                let a = self.eval_expr(left)?;
                let b = self.eval_expr(right)?;
                match op {
                    BinaryOp::Add => Ok(a + b),
                    BinaryOp::Subtract => Ok(a - b),
                    BinaryOp::Multiply => Ok(a * b),
                    BinaryOp::Divide => {
                        if b == 0.0 {
                            Err(KernelError::evaluation("Division by zero in expression"))
                        } else {
                            Ok(a / b)
                        }
                    }
                }
            }
            Expr::Comparison { op, left, right } => {
                let a = self.eval_expr(left)?;
                let b = self.eval_expr(right)?;
                let result = match op {
                    ComparisonOp::Equal => a == b,
                    ComparisonOp::NotEqual => a != b,
                    ComparisonOp::Less => a < b,
                    ComparisonOp::LessOrEqual => a <= b,
                    ComparisonOp::Greater => a > b,
                    ComparisonOp::GreaterOrEqual => a >= b,
                };
                Ok(if result { 1.0 } else { 0.0 })
            }
            Expr::Call { name, args } => self.eval_call(name, args),
        }
    }

    fn eval_call(&mut self, name: &str, args: &[Expr]) -> KernelResult<f64> {
        match name {
            "sqrt" => {
                let value = self.eval_expr(&args[0])?;
                if value < 0.0 {
                    Err(KernelError::evaluation("sqrt of a negative value"))
                } else {
                    Ok(value.sqrt())
                }
            }
            "abs" => Ok(self.eval_expr(&args[0])?.abs()),
            "round" => {
                let value = self.eval_expr(&args[0])?;
                let step = self.eval_expr(&args[1])?;
                round_to_step(value, step)
            }
            "min" => {
                let a = self.eval_expr(&args[0])?;
                let b = self.eval_expr(&args[1])?;
                Ok(a.min(b))
            }
            "max" => {
                let a = self.eval_expr(&args[0])?;
                let b = self.eval_expr(&args[1])?;
                Ok(a.max(b))
            }
            "select" => {
                let condition = self.eval_expr(&args[0])?;
                if condition != 0.0 {
                    self.eval_expr(&args[1])
                } else {
                    self.eval_expr(&args[2])
                }
            }
            "len" => {
                let entity = string_argument(&args[0], "len", 1)?;
                let from = string_argument(&args[1], "len", 2)?;
                let to = string_argument(&args[2], "len", 3)?;
                self.length(entity, from, to)
            }
            _ => Err(KernelError::evaluation(format!(
                "Unknown function \"{name}\""
            ))),
        }
    }

    fn length(&mut self, entity: &str, from: &str, to: &str) -> KernelResult<f64> {
        if from == to {
            return Err(KernelError::validation(format!(
                "len(\"{entity}\") endpoints must be distinct"
            )));
        }
        let key = (entity.to_string(), from.to_string(), to.to_string());
        if let Some(value) = self.length_cache.get(&key) {
            return Ok(*value);
        }
        let value = if let Some(segment) = self.definition.segments.get(entity) {
            let forward = segment.from == from && segment.to == to;
            let reverse = segment.from == to && segment.to == from;
            if !forward && !reverse {
                return Err(KernelError::validation(format!(
                    "Points \"{from}\" and \"{to}\" are not endpoints of segment \"{entity}\""
                )));
            }
            let a = self.point(&segment.from)?;
            let b = self.point(&segment.to)?;
            dist(a, b)
        } else if let Some(curve) = self.definition.curves.get(entity) {
            validate_tension(curve.tension)?;
            let from_index = curve.through.iter().position(|point| point == from);
            let to_index = curve.through.iter().position(|point| point == to);
            let (Some(from_index), Some(to_index)) = (from_index, to_index) else {
                return Err(KernelError::validation(format!(
                    "Points \"{from}\" and \"{to}\" must lie on curve \"{entity}\""
                )));
            };
            if from_index == to_index {
                return Err(KernelError::validation(format!(
                    "len(\"{entity}\") endpoints must occupy distinct curve positions"
                )));
            }
            let positions = curve
                .through
                .iter()
                .map(|point| self.point(point))
                .collect::<KernelResult<Vec<_>>>()?;
            let cubics = catmull_rom_to_cubics(&positions, curve.tension)?;
            let (start, end) = if from_index < to_index {
                (from_index, to_index)
            } else {
                (to_index, from_index)
            };
            let mut total = 0.0;
            for cubic in cubics.iter().take(end).skip(start) {
                total += cubic_length(*cubic, 32)?;
            }
            total
        } else {
            return Err(KernelError::UnknownEntity {
                name: entity.to_string(),
            });
        };
        if !value.is_finite() {
            return Err(KernelError::evaluation(format!(
                "len(\"{entity}\") produced a non-finite value"
            )));
        }
        self.length_cache.insert(key, value);
        Ok(value)
    }
}

fn string_argument<'a>(expr: &'a Expr, function: &str, index: usize) -> KernelResult<&'a str> {
    match expr {
        Expr::StringLiteral(value) => Ok(value),
        _ => Err(KernelError::parse(
            format!("{function}() argument {index} must be a quoted name"),
            0,
        )),
    }
}

pub fn referenced_expression_names(
    definition: &PatternDefinition,
) -> KernelResult<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for point in definition.points.values() {
        for expression in [&point.x, &point.y] {
            let ast = parse_expression(expression)?;
            names.extend(crate::expr::expression_dependencies(&ast).parameters);
        }
    }
    for parameter in definition.parameters.values() {
        if let Some(expression) = &parameter.expr {
            let ast = parse_expression(expression)?;
            names.extend(crate::expr::expression_dependencies(&ast).parameters);
        }
    }
    Ok(names)
}
