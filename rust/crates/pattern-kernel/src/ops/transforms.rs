use super::{number_expr, offset_expr, point_expr, shifted_expr, OpBuilder};
use crate::error::KernelResult;
use crate::evaluate::{Evaluation, EvaluationOptions, UnitSystem};
use crate::geometry::{
    add, cubic_length, dist, dot, drafting_increment_mm, len, lerp, normalize, perp, scale,
    signed_area, sub, Vec2, EPSILON,
};
use crate::pieces::resolve_edge_path;
use pattern_schema::{
    BoundaryEdge, DrillHole, EdgeRef, Grainline, Notch, NotchStyle, OpInvocation,
    PatternDefinition, Piece,
};
use std::collections::{BTreeMap, BTreeSet};

const CURVE_TENSION: f64 = 0.8;
const DRILL_RADIUS_MM: f64 = 5.0;
const DRILL_FROM_TIP_MM: f64 = 12.0;
const BACK_DART_LENGTH_MM: f64 = 140.0;
const SLEEVE_LENGTH_DEFAULT_MM: f64 = 585.0;
const SLEEVE_SEAM_ALLOWANCE_MM: f64 = 15.0;
const SLEEVE_WRIST_ALLOWANCE_MM: f64 = 40.0;
const NECKLINE_DART_CLEARANCE_MM: f64 = 2.0;
const COLLAR_SEAM_ALLOWANCE_MM: f64 = 15.0;
const COLLAR_BAND_OFFSET_MM: f64 = 40.0;
const FLAT_COLLAR_OVERLAP_MM: f64 = 20.0;
const FLAT_COLLAR_CB_WIDTH_MM: f64 = 60.0;
const FLAT_COLLAR_CF_WIDTH_MM: f64 = 45.0;
const FLAT_COLLAR_SAMPLE_STEPS: usize = 8;
const FLAT_COLLAR_BAND_LIFT_MM: f64 = 80.0;
const RUFFLE_FULLNESS_DEFAULT: f64 = 2.0;
const RUFFLE_DEPTH_DEFAULT_MM: f64 = 60.0;
const RUFFLE_BAND_DROP_MM: f64 = 60.0;
const RUFFLE_SEAM_ALLOWANCE_MM: f64 = 15.0;
const SLIT_DEPTH_DEFAULT_MM: f64 = 180.0;
const SLIT_PLEAT_DEFAULT_MM: f64 = 70.0;
const SLIT_DEPTH_MIN_MM: f64 = 20.0;
const SLIT_EDGE_REMAINDER_MM: f64 = 1.0;
const SLIT_SEAM_ALLOWANCE_MM: f64 = 15.0;
const BOX_PLEAT_POSITION_DEFAULT_MM: f64 = 120.0;
const BOX_PLEAT_UNDERLAY_DEFAULT_MM: f64 = 25.0;
const BOX_PLEAT_SAMPLE_STEPS: usize = 24;
const BOX_PLEAT_SEAM_ALLOWANCE_MM: f64 = 15.0;
const BOX_PLEAT_ON_LINE_EPS_MM: f64 = 1e-6;

pub fn apply_op(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
    options: &EvaluationOptions,
) -> KernelResult<PatternDefinition> {
    match op.kind.as_str() {
        "shiftPoints" => apply_shift_points(definition, op, op_index),
        "bodiceWaistDarts" => {
            apply_bodice_waist_darts(definition, op, op_index, evaluation, options)
        }
        "sleeve" => apply_sleeve(definition, op, op_index, evaluation, options),
        "neckline" => apply_neckline(definition, op, op_index, evaluation),
        "standCollar" => apply_stand_collar(definition, op, op_index, evaluation),
        "flatCollar" => apply_flat_collar(definition, op, op_index, evaluation),
        "ruffle" => apply_ruffle(definition, op, op_index, evaluation),
        "slit" => apply_slit(definition, op, op_index, evaluation),
        "boxPleat" => apply_box_pleat(definition, op, op_index, evaluation),
        _ => Ok(definition),
    }
}

fn num_param(op: &OpInvocation, key: &str, default: f64) -> f64 {
    op.params
        .get(key)
        .and_then(|value| value.as_f64())
        .unwrap_or(default)
}

fn string_param<'a>(op: &'a OpInvocation, key: &str) -> Option<&'a str> {
    op.params.get(key).and_then(|value| value.as_str())
}

fn string_array_param(op: &OpInvocation, key: &str) -> Vec<String> {
    op.params
        .get(key)
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn position(evaluation: &Evaluation, name: &str) -> Option<Vec2> {
    evaluation.points.get(name).copied()
}

fn point_has_role(definition: &PatternDefinition, name: &str, role: &str) -> bool {
    definition
        .points
        .get(name)
        .is_some_and(|point| point.roles.iter().any(|candidate| candidate == role))
}

fn point_has_all_roles(definition: &PatternDefinition, name: &str, roles: &[String]) -> bool {
    definition.points.get(name).is_some_and(|point| {
        roles
            .iter()
            .all(|role| point.roles.iter().any(|candidate| candidate == role))
    })
}

fn points_with_all_roles(definition: &PatternDefinition, roles: &[&str]) -> Vec<String> {
    definition
        .points
        .iter()
        .filter(|(_, point)| {
            roles
                .iter()
                .all(|role| point.roles.iter().any(|candidate| candidate == role))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn edge_point_names(definition: &PatternDefinition, edge: &EdgeRef) -> Option<Vec<String>> {
    match edge {
        EdgeRef::Segment { segment, reverse } => definition.segments.get(segment).map(|segment| {
            let mut points = vec![segment.from.clone(), segment.to.clone()];
            if matches!(reverse, Some(true)) {
                points.reverse();
            }
            points
        }),
        EdgeRef::Curve { curve, reverse } => definition.curves.get(curve).map(|curve| {
            let mut through = curve.through.clone();
            if matches!(reverse, Some(true)) {
                through.reverse();
            }
            through
        }),
        EdgeRef::InlinePoints { points, .. } => Some(points.clone()),
    }
}

fn edge_endpoints(definition: &PatternDefinition, edge: &EdgeRef) -> Option<(String, String)> {
    let points = edge_point_names(definition, edge)?;
    Some((points.first()?.clone(), points.last()?.clone()))
}

fn edge_has_role(definition: &PatternDefinition, edge: &EdgeRef, role: &str) -> bool {
    edge_point_names(definition, edge).is_some_and(|points| {
        !points.is_empty()
            && points
                .iter()
                .all(|point| point_has_role(definition, point, role))
    })
}

fn unique_role_edge_index(
    definition: &PatternDefinition,
    piece: &Piece,
    role: &str,
) -> Option<usize> {
    let matches = piece
        .boundary
        .iter()
        .enumerate()
        .filter(|(_, boundary_edge)| edge_has_role(definition, &boundary_edge.edge, role))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

fn shared_centre_role(definition: &PatternDefinition, a: &str, b: &str) -> Option<&'static str> {
    ["centre-back", "centre-front"]
        .into_iter()
        .find(|role| point_has_role(definition, a, role) && point_has_role(definition, b, role))
}

fn role_centre_edge_index(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> Option<usize> {
    let qualifies = |boundary_edge: &BoundaryEdge| -> bool {
        let Some((is_curve, _)) = edge_shape(definition, &boundary_edge.edge) else {
            return false;
        };
        if is_curve {
            return false;
        }
        let Some((a_name, b_name)) = edge_endpoints(definition, &boundary_edge.edge) else {
            return false;
        };
        if shared_centre_role(definition, &a_name, &b_name).is_none() {
            return false;
        }
        let (Some(a), Some(b)) = (position(evaluation, &a_name), position(evaluation, &b_name))
        else {
            return false;
        };
        if (a.x - b.x).abs() > 1e-6 || (a.y - b.y).abs() < EPSILON {
            return false;
        }
        let bottom = if a.y >= b.y { a_name } else { b_name };
        point_has_role(definition, &bottom, "hem")
    };
    if piece.boundary.first().is_some_and(qualifies) {
        return Some(0);
    }
    let candidates = piece
        .boundary
        .iter()
        .enumerate()
        .filter(|(_, boundary_edge)| qualifies(boundary_edge))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    (candidates.len() == 1).then_some(candidates[0])
}

fn edge_shape(definition: &PatternDefinition, edge: &EdgeRef) -> Option<(bool, f64)> {
    match edge {
        EdgeRef::Segment { .. } => Some((false, 1.0)),
        EdgeRef::Curve { curve, .. } => definition
            .curves
            .get(curve)
            .map(|curve| (true, curve.tension)),
        EdgeRef::InlinePoints {
            points, tension, ..
        } => Some((
            points.len() > 2 || tension.is_some(),
            tension.unwrap_or(1.0),
        )),
    }
}

fn inline_edge(points: Vec<String>, tension: Option<f64>) -> EdgeRef {
    EdgeRef::InlinePoints {
        points,
        tension,
        reverse: None,
    }
}

fn edge_like(
    definition: &PatternDefinition,
    original: &EdgeRef,
    points: Vec<String>,
    force_straight: bool,
) -> EdgeRef {
    let (is_curve, tension) = edge_shape(definition, original).unwrap_or((false, 1.0));
    if is_curve && !force_straight {
        inline_edge(points, Some(tension))
    } else {
        inline_edge(points, None)
    }
}

fn edge_length(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    edge: &EdgeRef,
) -> KernelResult<f64> {
    let path = resolve_edge_path(definition, evaluation, edge, 24)?;
    if !path.is_curve {
        return Ok(dist(path.start, path.end));
    }
    let mut total = 0.0;
    for cubic in &path.cubics {
        total += cubic_length(*cubic, 16)?;
    }
    Ok(total)
}

fn piece_index_by_target(definition: &PatternDefinition, target: &str) -> Option<usize> {
    definition
        .pieces
        .iter()
        .position(|piece| piece.name == target)
        .or_else(|| {
            definition
                .pieces
                .iter()
                .position(|piece| piece.id == target)
        })
}

fn boundary_point_names(definition: &PatternDefinition, piece: &Piece) -> BTreeSet<String> {
    piece
        .boundary
        .iter()
        .filter_map(|boundary_edge| edge_point_names(definition, &boundary_edge.edge))
        .flatten()
        .collect()
}

fn marking_point_names(definition: &PatternDefinition, piece: &Piece) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for segment_name in piece.dart_intakes.iter().chain(piece.dart_folds.iter()) {
        if let Some(segment) = definition.segments.get(segment_name) {
            names.insert(segment.from.clone());
            names.insert(segment.to.clone());
        }
    }
    for hole in &piece.drill_holes {
        names.insert(hole.center.clone());
    }
    for notch in &piece.notches {
        names.insert(notch.point.clone());
    }
    if let Some(grainline) = &piece.grainline {
        names.insert(grainline.from.clone());
        names.insert(grainline.to.clone());
    }
    names
}

fn piece_has_center_role(definition: &PatternDefinition, piece: &Piece, role: &str) -> bool {
    boundary_point_names(definition, piece)
        .iter()
        .any(|name| point_has_role(definition, name, role))
}

fn center_piece_index(definition: &PatternDefinition, role: &str) -> Option<usize> {
    let matches = definition
        .pieces
        .iter()
        .enumerate()
        .filter(|(_, piece)| piece_has_center_role(definition, piece, role))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

fn centre_edge_index(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> Option<(usize, String)> {
    let vertical_span = |boundary_edge: &BoundaryEdge| -> Option<(f64, String)> {
        let (is_curve, _) = edge_shape(definition, &boundary_edge.edge)?;
        if is_curve {
            return None;
        }
        let (a_name, b_name) = edge_endpoints(definition, &boundary_edge.edge)?;
        let a = position(evaluation, &a_name)?;
        let b = position(evaluation, &b_name)?;
        if (a.x - b.x).abs() > 1e-6 {
            return None;
        }
        let span = (a.y - b.y).abs();
        if span < EPSILON {
            return None;
        }
        let top = if a.y <= b.y { a_name } else { b_name };
        Some((span, top))
    };
    let mut centre_index = None;
    if piece
        .boundary
        .first()
        .and_then(vertical_span)
        .is_some_and(|(span, _)| span > 0.0)
    {
        centre_index = Some(0);
    } else {
        let mut best = 0.0;
        for (index, boundary_edge) in piece.boundary.iter().enumerate() {
            if let Some((span, _)) = vertical_span(boundary_edge) {
                if span > best {
                    best = span;
                    centre_index = Some(index);
                }
            }
        }
    }
    let index = centre_index?;
    let (_, top) = vertical_span(&piece.boundary[index])?;
    Some((index, top))
}

fn neck_edge_index(
    definition: &PatternDefinition,
    piece: &Piece,
    centre_top: &str,
    centre_index: usize,
) -> Option<usize> {
    let matches = piece
        .boundary
        .iter()
        .enumerate()
        .filter(|(index, boundary_edge)| {
            *index != centre_index
                && edge_endpoints(definition, &boundary_edge.edge)
                    .is_some_and(|(a, b)| a == centre_top || b == centre_top)
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if matches.len() == 1 {
        Some(matches[0])
    } else {
        None
    }
}

fn remap_boundary_points(
    definition: &PatternDefinition,
    edge: &EdgeRef,
    remap: &BTreeMap<String, String>,
    force_straight: bool,
) -> EdgeRef {
    let mut points = edge_point_names(definition, edge)
        .unwrap_or_default()
        .iter()
        .map(|name| remap.get(name).cloned().unwrap_or_else(|| name.clone()))
        .collect::<Vec<_>>();
    if force_straight && points.len() > 2 {
        let first = points.first().cloned();
        let last = points.last().cloned();
        points = vec![first.expect("edge start"), last.expect("edge end")];
    }
    edge_like(definition, edge, points, force_straight)
}

fn add_notch(piece: &mut Piece, point: String) {
    piece.notches.push(Notch {
        point,
        style: NotchStyle::Single,
        depth_mm: None,
        width_mm: None,
        angle_deg: None,
    });
}

// --- shiftPoints ---

fn apply_shift_points(
    definition: PatternDefinition,
    op: &OpInvocation,
    _op_index: usize,
) -> KernelResult<PatternDefinition> {
    let roles = string_array_param(op, "pointRoles");
    let pieces = string_array_param(op, "pieces");
    let dx = num_param(op, "dxMm", 0.0);
    let dy = num_param(op, "dyMm", 0.0);
    if roles.is_empty() || (dx == 0.0 && dy == 0.0) {
        return Ok(definition);
    }

    let mut scoped = BTreeSet::new();
    if pieces.is_empty() {
        scoped.extend(definition.points.keys().cloned());
    } else {
        for target in pieces {
            let Some(index) = piece_index_by_target(&definition, &target) else {
                continue;
            };
            let piece = &definition.pieces[index];
            scoped.extend(boundary_point_names(&definition, piece));
            scoped.extend(marking_point_names(&definition, piece));
        }
    }
    if scoped.is_empty() {
        return Ok(definition);
    }

    let mut next = definition;
    for name in scoped {
        if !point_has_all_roles(&next, &name, &roles) {
            continue;
        }
        if let Some(point) = next.points.get_mut(&name) {
            point.x = shifted_expr(&point.x, dx);
            point.y = shifted_expr(&point.y, dy);
        }
    }
    Ok(next)
}

// --- bodiceWaistDarts ---

fn apply_bodice_waist_darts(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
    options: &EvaluationOptions,
) -> KernelResult<PatternDefinition> {
    let waist_cb = points_with_all_roles(&definition, &["centre-back", "waistline"]);
    let waist_cf = points_with_all_roles(&definition, &["centre-front", "waistline"]);
    let back_guides = points_with_all_roles(&definition, &["back-waist-dart-guide"]);
    let front_guides = points_with_all_roles(&definition, &["front-waist-dart-guide"]);
    let side_waist = points_with_all_roles(&definition, &["side-seam", "waistline"]);
    let cf_bust = points_with_all_roles(&definition, &["centre-front", "bustline"]);
    let bust_points = points_with_all_roles(&definition, &["bust-point"]);
    if waist_cb.len() != 1
        || waist_cf.len() != 1
        || back_guides.len() != 1
        || front_guides.len() != 1
        || side_waist.len() != 1
        || cf_bust.len() != 1
        || bust_points.len() != 1
    {
        return Ok(definition);
    }
    let waist_point = &waist_cb[0];
    let back_guide = &back_guides[0];
    let front_guide = &front_guides[0];
    let side_point = &side_waist[0];
    let cf_bust_point = &cf_bust[0];
    let bust_point = &bust_points[0];

    let waist = evaluation.parameters.get("waist").copied().unwrap_or(0.0);
    let unit_step = drafting_increment_mm(options.units == UnitSystem::Imperial);
    let drafted = position(evaluation, cf_bust_point)
        .map(|p| p.x)
        .unwrap_or(0.0);
    let required = ((waist / 2.0 + 25.0) / unit_step).round() * unit_step;
    let s_measured = drafted - required;
    if waist <= 0.0 || s_measured <= 0.0 {
        return Ok(definition);
    }

    let suppression = format!(
        "({} - round(waist / 2 + 25, unitStep))",
        point_expr(cf_bust_point, "x")
    );
    let mut builder = OpBuilder::new(definition, op, op_index);

    if let Some(point) = builder.definition.points.get_mut(side_point) {
        point.x = format!("({}) + 0.15 * {}", point.x, suppression);
    }

    let waist_y = point_expr(waist_point, "y");
    let back_x = point_expr(back_guide, "x");
    let front_x = point_expr(front_guide, "x");
    let bust_y = point_expr(bust_point, "y");
    let back_tip_y = format!("({waist_y} - {BACK_DART_LENGTH_MM})");
    let front_tip_y = format!("({waist_y} - (({waist_y} - {bust_y}) - 35))");

    let back_root_side = builder.add_point(
        "Back Waist Dart Root Side",
        format!("({back_x} + 0.2 * {suppression})"),
        format!("({waist_y})"),
        &["dart-intake", "waistline"],
    );
    let back_root_cb = builder.add_point(
        "Back Waist Dart Root CB",
        format!("({back_x} - 0.2 * {suppression})"),
        format!("({waist_y})"),
        &["dart-intake", "waistline"],
    );
    let back_tip = builder.add_point(
        "Back Waist Dart Tip",
        format!("({back_x})"),
        back_tip_y.clone(),
        &["dart-tip"],
    );
    let back_drill = builder.add_point(
        "Back Waist Dart Drill",
        format!("({back_x})"),
        format!("({back_tip_y} + {DRILL_FROM_TIP_MM})"),
        &["drill-hole"],
    );
    let back_intake_a = builder.add_segment(
        "back waist dart side intake",
        &back_root_side,
        &back_tip,
        &["dart-intake"],
    );
    let back_intake_b = builder.add_segment(
        "back waist dart centre intake",
        &back_tip,
        &back_root_cb,
        &["dart-intake"],
    );
    let back_fold = builder.add_segment(
        "back waist dart fold",
        &back_tip,
        back_guide,
        &["dart-fold"],
    );

    let front_root_side = builder.add_point(
        "Front Waist Dart Root Side",
        format!("({front_x} - 0.15 * {suppression})"),
        format!("({waist_y})"),
        &["dart-intake", "waistline"],
    );
    let front_root_cf = builder.add_point(
        "Front Waist Dart Root CF",
        format!("({front_x} + 0.15 * {suppression})"),
        format!("({waist_y})"),
        &["dart-intake", "waistline"],
    );
    let front_tip = builder.add_point(
        "Front Waist Dart Tip",
        format!("({front_x})"),
        front_tip_y.clone(),
        &["dart-tip"],
    );
    let front_drill = builder.add_point(
        "Front Waist Dart Drill",
        format!("({front_x})"),
        format!("({front_tip_y} + {DRILL_FROM_TIP_MM})"),
        &["drill-hole"],
    );
    let front_intake_a = builder.add_segment(
        "front waist dart side intake",
        &front_root_side,
        &front_tip,
        &["dart-intake"],
    );
    let front_intake_b = builder.add_segment(
        "front waist dart centre intake",
        &front_tip,
        &front_root_cf,
        &["dart-intake"],
    );
    let front_fold = builder.add_segment(
        "front waist dart fold",
        &front_tip,
        front_guide,
        &["dart-fold"],
    );

    let side_hem = points_with_all_roles(&builder.definition, &["side-seam", "hem"]);
    let side_arm = points_with_all_roles(&builder.definition, &["side-seam", "armscye"]);
    if side_hem.len() != 1 || side_arm.len() != 1 {
        return Ok(builder.definition);
    }
    let side_hem = side_hem[0].clone();
    let side_arm = side_arm[0].clone();

    for role in ["centre-back", "centre-front"] {
        let Some(piece_index) = center_piece_index(&builder.definition, role) else {
            continue;
        };
        let edge_updates = builder.definition.pieces[piece_index]
            .boundary
            .iter()
            .enumerate()
            .filter_map(|(edge_index, boundary_edge)| {
                let (a, b) = edge_endpoints(&builder.definition, &boundary_edge.edge)?;
                let forward = a == side_hem && b == side_arm;
                let reverse = a == side_arm && b == side_hem;
                (forward || reverse).then_some((edge_index, forward))
            })
            .collect::<Vec<_>>();
        let piece = &mut builder.definition.pieces[piece_index];
        for (edge_index, forward) in edge_updates {
            let points = if forward {
                vec![side_hem.clone(), side_point.clone(), side_arm.clone()]
            } else {
                vec![side_arm.clone(), side_point.clone(), side_hem.clone()]
            };
            piece.boundary[edge_index].edge = inline_edge(points, Some(CURVE_TENSION));
        }
        if role == "centre-back" {
            piece
                .dart_intakes
                .extend([back_intake_a.clone(), back_intake_b.clone()]);
            piece.dart_folds.push(back_fold.clone());
            piece.drill_holes.push(DrillHole {
                center: back_drill.clone(),
                radius_mm: DRILL_RADIUS_MM,
            });
        } else {
            piece
                .dart_intakes
                .extend([front_intake_a.clone(), front_intake_b.clone()]);
            piece.dart_folds.push(front_fold.clone());
            piece.drill_holes.push(DrillHole {
                center: front_drill.clone(),
                radius_mm: DRILL_RADIUS_MM,
            });
        }
    }

    Ok(builder.definition)
}

// --- sleeve ---

fn curve_span_length(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    curve_name: &str,
    from: &str,
    to: &str,
) -> Option<f64> {
    let curve = definition.curves.get(curve_name)?;
    let i = curve.through.iter().position(|name| name == from)?;
    let j = curve.through.iter().position(|name| name == to)?;
    if i == j {
        return None;
    }
    let through = curve
        .through
        .iter()
        .map(|name| position(evaluation, name))
        .collect::<Option<Vec<_>>>()?;
    let cubics = crate::geometry::catmull_rom_to_cubics(&through, curve.tension).ok()?;
    let mut total = 0.0;
    for cubic in &cubics[i.min(j)..i.max(j)] {
        total += cubic_length(*cubic, 16).ok()?;
    }
    Some(total)
}

fn armscye_anchors(
    definition: &PatternDefinition,
    curve_name: &str,
) -> Option<(String, String, String)> {
    let curve = definition.curves.get(curve_name)?;
    let mut shoulder = Vec::new();
    let mut notch = Vec::new();
    let mut side = Vec::new();
    for point in &curve.through {
        if point_has_all_roles(
            definition,
            point,
            &["shoulder".to_string(), "armscye".to_string()],
        ) {
            shoulder.push(point.clone());
        }
        if point_has_all_roles(
            definition,
            point,
            &["notch".to_string(), "armscye".to_string()],
        ) {
            notch.push(point.clone());
        }
        if point_has_all_roles(
            definition,
            point,
            &["side-seam".to_string(), "armscye".to_string()],
        ) {
            side.push(point.clone());
        }
    }
    if shoulder.len() == 1 && notch.len() == 1 && side.len() == 1 {
        Some((shoulder[0].clone(), notch[0].clone(), side[0].clone()))
    } else {
        None
    }
}

fn guide_point(a: Vec2, b: Vec2, t: f64, interior: Vec2, distance_mm: f64, inward: bool) -> Vec2 {
    let delta = sub(b, a);
    let length = len(delta).max(1e-9);
    let mut normal = scale(perp(delta), 1.0 / length);
    let base = lerp(a, b, t);
    let toward = dot(normal, sub(interior, base));
    let sign = if inward {
        if toward >= 0.0 {
            1.0
        } else {
            -1.0
        }
    } else if toward >= 0.0 {
        -1.0
    } else {
        1.0
    };
    normal = scale(normal, sign);
    add(base, scale(normal, distance_mm))
}

fn apply_sleeve(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
    options: &EvaluationOptions,
) -> KernelResult<PatternDefinition> {
    let front_curves = definition
        .curves
        .iter()
        .filter(|(_, curve)| curve.roles.iter().any(|role| role == "front-armscye"))
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    let back_curves = definition
        .curves
        .iter()
        .filter(|(_, curve)| curve.roles.iter().any(|role| role == "back-armscye"))
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    if front_curves.len() != 1 || back_curves.len() != 1 {
        return Ok(definition);
    }
    let front_curve = &front_curves[0];
    let back_curve = &back_curves[0];
    let Some((front_shoulder, front_notch, front_side)) = armscye_anchors(&definition, front_curve)
    else {
        return Ok(definition);
    };
    let Some((back_shoulder, back_notch, back_side)) = armscye_anchors(&definition, back_curve)
    else {
        return Ok(definition);
    };
    let Some(front_upper) = curve_span_length(
        &definition,
        evaluation,
        front_curve,
        &front_notch,
        &front_shoulder,
    ) else {
        return Ok(definition);
    };
    let Some(front_lower) = curve_span_length(
        &definition,
        evaluation,
        front_curve,
        &front_notch,
        &front_side,
    ) else {
        return Ok(definition);
    };
    let Some(back_upper) = curve_span_length(
        &definition,
        evaluation,
        back_curve,
        &back_notch,
        &back_shoulder,
    ) else {
        return Ok(definition);
    };
    let Some(back_lower) =
        curve_span_length(&definition, evaluation, back_curve, &back_notch, &back_side)
    else {
        return Ok(definition);
    };
    let armscye = front_upper + front_lower + back_upper + back_lower;
    let size_index = num_param(op, "sizeIndex", 12.0);
    let band = if size_index > 14.0 { 3.0 } else { 5.0 };
    let ease = if size_index > 20.0 {
        15.0
    } else if size_index > 14.0 {
        12.5
    } else {
        10.0
    };
    let h = armscye / 3.0 - band;
    let yb = h / 2.0;
    let r1 = front_upper + ease;
    let r2 = back_upper + ease;
    if armscye <= 0.0 || r1 <= yb || r2 <= yb {
        return Ok(definition);
    }

    let x5 = -(r1 * r1 - yb * yb).sqrt();
    let x9 = (r2 * r2 - yb * yb).sqrt();
    let x11 = x5 - (front_lower - 3.0);
    let x12 = x9 + (back_lower - 3.0);
    let sleeve_len = options
        .overrides
        .get("sleeveLength")
        .copied()
        .or_else(|| evaluation.parameters.get("sleeveLength").copied())
        .unwrap_or(SLEEVE_LENGTH_DEFAULT_MM);
    let interior = Vec2::new(0.0, sleeve_len / 2.0);

    let p5v = Vec2::new(x5, yb);
    let p7v = Vec2::new(0.0, 0.0);
    let p9v = Vec2::new(x9, yb);
    let p11v = Vec2::new(x11, yb);
    let p12v = Vec2::new(x12, yb);
    let p13v = Vec2::new(0.0, sleeve_len);
    let p14v = Vec2::new(x11, sleeve_len);
    let p15v = Vec2::new(x12, sleeve_len);
    let front_hollow_v = guide_point(p11v, p5v, 0.5, interior, 10.0, true);
    let front_raise_v = guide_point(p7v, p5v, 1.0 / 3.0, interior, 20.0, false);
    let back_raise_v = guide_point(p7v, p9v, 0.5, interior, 10.0, false);
    let back_hollow_v = guide_point(p12v, p9v, 0.5, interior, 7.5, true);
    let wrist_dip_v = guide_point(p14v, p13v, 0.5, interior, 10.0, false);
    let wrist_hollow_v = guide_point(p13v, p15v, 0.5, interior, 10.0, true);

    let mut builder = OpBuilder::new(definition, op, op_index);
    builder.ensure_body_parameter("sleeveLength", SLEEVE_LENGTH_DEFAULT_MM, 300.0, 800.0);
    let n = number_expr;
    let live_len = "sleeveLength".to_string();
    let yb_expr = n(yb);
    let p7 = builder.add_point("S7", "0", "0", &["sleeve", "armscye", "notch", "shoulder"]);
    let p5 = builder.add_point(
        "S5",
        n(x5),
        yb_expr.clone(),
        &["sleeve", "armscye", "notch", "front-armscye"],
    );
    let p9 = builder.add_point(
        "S9",
        n(x9),
        yb_expr.clone(),
        &["sleeve", "armscye", "notch", "back-armscye"],
    );
    let p11 = builder.add_point("S11", n(x11), yb_expr.clone(), &["sleeve", "armscye"]);
    let p12 = builder.add_point("S12", n(x12), yb_expr, &["sleeve", "armscye"]);
    let p13 = builder.add_point(
        "S13",
        "0",
        live_len.clone(),
        &["sleeve", "hem", "grainline"],
    );
    let p14 = builder.add_point("S14", n(x11), live_len.clone(), &["sleeve", "hem"]);
    let p15 = builder.add_point("S15", n(x12), live_len, &["sleeve", "hem"]);

    let sleeve_y_offset = |point: Vec2| -> String {
        if (point.y - sleeve_len).abs() < 1e-6 {
            "sleeveLength".to_string()
        } else {
            format!("sleeveLength + {}", n(point.y - sleeve_len))
        }
    };
    let g_front_hollow = builder.add_point(
        "Sleeve Front Hollow",
        n(front_hollow_v.x),
        n(front_hollow_v.y),
        &["sleeve", "armscye", "curve-control"],
    );
    let g_front_raise = builder.add_point(
        "Sleeve Front Raise",
        n(front_raise_v.x),
        n(front_raise_v.y),
        &["sleeve", "armscye", "curve-control"],
    );
    let g_back_raise = builder.add_point(
        "Sleeve Back Raise",
        n(back_raise_v.x),
        n(back_raise_v.y),
        &["sleeve", "armscye", "curve-control"],
    );
    let g_back_hollow = builder.add_point(
        "Sleeve Back Hollow",
        n(back_hollow_v.x),
        n(back_hollow_v.y),
        &["sleeve", "armscye", "curve-control"],
    );
    let g_wrist_dip = builder.add_point(
        "Sleeve Wrist Dip",
        n(wrist_dip_v.x),
        sleeve_y_offset(wrist_dip_v),
        &["sleeve", "hem", "curve-control"],
    );
    let g_wrist_hollow = builder.add_point(
        "Sleeve Wrist Hollow",
        n(wrist_hollow_v.x),
        sleeve_y_offset(wrist_hollow_v),
        &["sleeve", "hem", "curve-control"],
    );

    let cap_forward = vec![
        p11.clone(),
        g_front_hollow.clone(),
        p5.clone(),
        g_front_raise.clone(),
        p7.clone(),
        g_back_raise.clone(),
        p9.clone(),
        g_back_hollow.clone(),
        p12.clone(),
    ];
    let wrist_forward = vec![
        p14.clone(),
        g_wrist_dip.clone(),
        p13.clone(),
        g_wrist_hollow.clone(),
        p15.clone(),
    ];
    builder.add_curve(
        "sleeve cap",
        &cap_forward,
        CURVE_TENSION,
        &["sleeve", "armscye"],
    );
    builder.add_curve(
        "sleeve wrist",
        &wrist_forward,
        CURVE_TENSION,
        &["sleeve", "hem"],
    );
    builder.add_segment("sleeve front underarm", &p11, &p14, &["sleeve", "underarm"]);
    builder.add_segment("sleeve back underarm", &p12, &p15, &["sleeve", "underarm"]);

    let sleeve_piece = Piece {
        id: builder.unique_piece_id("sleeve"),
        name: "Sleeve".to_string(),
        cut_quantity: 2,
        mirror_pair: true,
        boundary: vec![
            BoundaryEdge {
                edge: EdgeRef::Segment {
                    segment: "sleeve front underarm".to_string(),
                    reverse: None,
                },
                allowance_mm: SLEEVE_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: EdgeRef::Curve {
                    curve: "sleeve wrist".to_string(),
                    reverse: None,
                },
                allowance_mm: SLEEVE_WRIST_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: EdgeRef::Segment {
                    segment: "sleeve back underarm".to_string(),
                    reverse: Some(true),
                },
                allowance_mm: SLEEVE_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: EdgeRef::Curve {
                    curve: "sleeve cap".to_string(),
                    reverse: Some(true),
                },
                allowance_mm: SLEEVE_SEAM_ALLOWANCE_MM,
            },
        ],
        grainline: Some(Grainline {
            from: p7.clone(),
            to: p13.clone(),
        }),
        notches: vec![
            Notch {
                point: p5,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
            Notch {
                point: p7,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
            Notch {
                point: p9,
                style: NotchStyle::Double,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
        ],
        dart_intakes: Vec::new(),
        dart_folds: Vec::new(),
        drill_holes: Vec::new(),
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    };
    builder.definition.pieces.push(sleeve_piece);
    Ok(builder.definition)
}

// Placeholders are replaced below as the remaining transformers are implemented.
fn piece_points_with_all_roles(
    definition: &PatternDefinition,
    piece: &Piece,
    roles: &[&str],
) -> Vec<String> {
    let mut names = boundary_point_names(definition, piece);
    names.extend(marking_point_names(definition, piece));
    names
        .into_iter()
        .filter(|name| {
            definition.points.get(name).is_some_and(|point| {
                roles
                    .iter()
                    .all(|role| point.roles.iter().any(|candidate| candidate == role))
            })
        })
        .collect()
}

struct NeckContext {
    piece_index: usize,
    edge_index: usize,
    points: Vec<String>,
    centre_point: String,
    side_point: String,
}

fn neck_context(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    centre_role: &str,
) -> Option<NeckContext> {
    let piece_index = center_piece_index(definition, centre_role)?;
    let piece = &definition.pieces[piece_index];
    let (centre_index, centre_top) = centre_edge_index(definition, evaluation, piece)?;
    let edge_index = neck_edge_index(definition, piece, &centre_top, centre_index)?;
    let points = edge_point_names(definition, &piece.boundary[edge_index].edge)?;
    let (first, last) = (points.first()?, points.last()?);
    let side_point = if first == &centre_top {
        last.clone()
    } else if last == &centre_top {
        first.clone()
    } else {
        return None;
    };
    Some(NeckContext {
        piece_index,
        edge_index,
        points,
        centre_point: centre_top,
        side_point,
    })
}

fn apply_neckline(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
) -> KernelResult<PatternDefinition> {
    let front_drop = num_param(op, "frontDropMm", 0.0);
    let back_drop = num_param(op, "backDropMm", 0.0);
    let mut front_width = num_param(op, "frontWidthMm", 0.0);
    let mut back_width = num_param(op, "backWidthMm", 0.0);
    let style = string_param(op, "style").unwrap_or("curve");
    if front_drop == 0.0 && back_drop == 0.0 && front_width == 0.0 && back_width == 0.0 {
        return Ok(definition);
    }

    let front = neck_context(&definition, evaluation, "centre-front");
    let back = neck_context(&definition, evaluation, "centre-back");
    if front.is_none() && back.is_none() {
        return Ok(definition);
    }

    if front_width > 0.0 {
        if let Some(ctx) = &front {
            let piece = &definition.pieces[ctx.piece_index];
            let roots =
                piece_points_with_all_roles(&definition, piece, &["shoulder", "dart-intake"]);
            if let (Some(side), Some(root)) = (
                position(evaluation, &ctx.side_point),
                roots.iter().find_map(|name| position(evaluation, name)),
            ) {
                let max = (side.x - root.x - NECKLINE_DART_CLEARANCE_MM).max(0.0);
                front_width = front_width.min(max);
            }
        }
    }
    if back_width > 0.0 {
        if let Some(ctx) = &back {
            let piece = &definition.pieces[ctx.piece_index];
            let shoulder_tip =
                piece_points_with_all_roles(&definition, piece, &["shoulder", "armscye"])
                    .into_iter()
                    .find(|name| *name != ctx.side_point);
            if let Some(shoulder_tip) = shoulder_tip {
                if let (Some(side), Some(tip)) = (
                    position(evaluation, &ctx.side_point),
                    position(evaluation, &shoulder_tip),
                ) {
                    let ux = tip.x - side.x;
                    let uy = tip.y - side.y;
                    let length = ux.hypot(uy).max(1e-9);
                    let roots = piece_points_with_all_roles(&definition, piece, &["dart-intake"]);
                    let mut best_t = f64::INFINITY;
                    for root in roots {
                        if let Some(root_pos) = position(evaluation, &root) {
                            let t =
                                ((root_pos.x - side.x) * ux + (root_pos.y - side.y) * uy) / length;
                            if t > 0.0 && t < best_t {
                                best_t = t;
                            }
                        }
                    }
                    if best_t.is_finite() {
                        let max = (best_t - NECKLINE_DART_CLEARANCE_MM).max(0.0);
                        back_width = back_width.min(max);
                    }
                }
            }
        }
    }

    let front_active = front.is_some() && (front_drop != 0.0 || front_width != 0.0);
    let back_active = back.is_some() && (back_drop != 0.0 || back_width != 0.0);
    if !front_active && !back_active {
        return Ok(definition);
    }

    let mut builder = OpBuilder::new(definition, op, op_index);
    let mut remap = BTreeMap::<String, String>::new();
    let mut front_generated = None::<(String, String, Option<String>)>;
    let mut back_generated = None::<(String, String, Option<String>)>;

    if front_active {
        let ctx = front.as_ref().expect("checked active front neck");
        let x_neck = point_expr(&ctx.centre_point, "x");
        let y_neck = shifted_expr(&point_expr(&ctx.centre_point, "y"), front_drop);
        let x_side = shifted_expr(&point_expr(&ctx.side_point, "x"), -front_width);
        let y_side = point_expr(&ctx.side_point, "y");
        let x_control = format!("({x_neck}) - (({x_neck}) - ({x_side})) * 0.3");
        let y_control = format!("({y_side}) + (({y_neck}) - ({y_side})) * 0.7");
        let side = builder.add_point(
            "N Front Neck Side",
            x_side,
            y_side,
            &["neckline", "shoulder"],
        );
        let neck = builder.add_point(
            "N Front Neck",
            x_neck,
            y_neck,
            &["centre-front", "neckline"],
        );
        let control = (style == "curve").then(|| {
            builder.add_point(
                "N Front Neck Control",
                x_control,
                y_control,
                &["curve-control", "neckline"],
            )
        });
        remap.insert(ctx.side_point.clone(), side.clone());
        remap.insert(ctx.centre_point.clone(), neck.clone());
        if ctx.points.len() > 2 {
            for middle in &ctx.points[1..ctx.points.len() - 1] {
                if let Some(control) = &control {
                    remap.insert(middle.clone(), control.clone());
                }
            }
        }
        front_generated = Some((side, neck, control));
    }

    if back_active {
        let ctx = back.as_ref().expect("checked active back neck");
        let x_neck = point_expr(&ctx.centre_point, "x");
        let y_neck = shifted_expr(&point_expr(&ctx.centre_point, "y"), back_drop);
        let mut x_offset = 0.0;
        let mut y_offset = 0.0;
        if back_width != 0.0 {
            let piece = &builder.definition.pieces[ctx.piece_index];
            let shoulder_tip =
                piece_points_with_all_roles(&builder.definition, piece, &["shoulder", "armscye"])
                    .into_iter()
                    .find(|name| *name != ctx.side_point);
            if let Some(shoulder_tip) = shoulder_tip {
                if let (Some(side), Some(tip)) = (
                    position(evaluation, &ctx.side_point),
                    position(evaluation, &shoulder_tip),
                ) {
                    let length = dist(side, tip).max(1e-9);
                    x_offset = back_width * (tip.x - side.x) / length;
                    y_offset = back_width * (tip.y - side.y) / length;
                }
            }
        }
        let x_side = offset_expr(&point_expr(&ctx.side_point, "x"), x_offset);
        let y_side = offset_expr(&point_expr(&ctx.side_point, "y"), y_offset);
        let x_control = format!("0.3 * ({x_side})");
        let y_control = format!("({y_side})");
        let side = builder.add_point(
            "N Back Neck Side",
            x_side,
            y_side,
            &["neckline", "shoulder"],
        );
        let neck = builder.add_point("N Back Neck", x_neck, y_neck, &["centre-back", "neckline"]);
        let control = Some(builder.add_point(
            "N Back Neck Control",
            x_control,
            y_control,
            &["curve-control", "neckline"],
        ));
        remap.insert(ctx.side_point.clone(), side.clone());
        remap.insert(ctx.centre_point.clone(), neck.clone());
        if ctx.points.len() > 2 {
            for middle in &ctx.points[1..ctx.points.len() - 1] {
                if let Some(control) = &control {
                    remap.insert(middle.clone(), control.clone());
                }
            }
        }
        back_generated = Some((side, neck, control));
    }

    let segment_updates = builder
        .definition
        .segments
        .iter()
        .filter(|(_, segment)| remap.contains_key(&segment.from) || remap.contains_key(&segment.to))
        .map(|(name, segment)| {
            (
                name.clone(),
                remap
                    .get(&segment.from)
                    .cloned()
                    .unwrap_or_else(|| segment.from.clone()),
                remap
                    .get(&segment.to)
                    .cloned()
                    .unwrap_or_else(|| segment.to.clone()),
            )
        })
        .collect::<Vec<_>>();
    for (name, from, to) in segment_updates {
        if let Some(segment) = builder.definition.segments.get_mut(&name) {
            segment.from = from;
            segment.to = to;
        }
    }

    let mut stale_curves = Vec::new();
    for ctx in [front.as_ref(), back.as_ref()].into_iter().flatten() {
        for (name, curve) in &builder.definition.curves {
            if curve.through == ctx.points && curve.roles.iter().any(|role| role == "neckline") {
                stale_curves.push(name.clone());
            }
        }
    }
    for name in stale_curves {
        builder.definition.curves.remove(&name);
    }
    if let Some((side, neck, control)) = &front_generated {
        if style == "v" {
            builder.add_segment("front neck reshaped", side, neck, &["neckline"]);
        } else {
            let control = control.clone().expect("curve necklines have controls");
            builder.add_curve(
                "front neck reshaped",
                &[side.clone(), control, neck.clone()],
                CURVE_TENSION,
                &["neckline"],
            );
        }
    }
    if let Some((side, neck, control)) = &back_generated {
        let control = control.clone().expect("back necklines have controls");
        builder.add_curve(
            "back neck reshaped",
            &[side.clone(), control, neck.clone()],
            CURVE_TENSION,
            &["neckline"],
        );
    }

    if front_width != 0.0 {
        if let (Some(ctx), Some((new_side, _, _))) = (front.as_ref(), &front_generated) {
            let piece_index = ctx.piece_index;
            let fold_names = builder.definition.pieces[piece_index].dart_folds.clone();
            let mut fold_point = None::<String>;
            for segment_name in &fold_names {
                if let Some(segment) = builder.definition.segments.get(segment_name) {
                    for endpoint in [&segment.from, &segment.to] {
                        if point_has_role(&builder.definition, endpoint, "dart-fold") {
                            fold_point = Some(endpoint.clone());
                        }
                    }
                }
            }
            let roots = piece_points_with_all_roles(
                &builder.definition,
                &builder.definition.pieces[piece_index],
                &["shoulder", "dart-intake"],
            );
            if let (Some(fold_point), Some(root)) = (fold_point, roots.first().cloned()) {
                if let Some(point) = builder.definition.points.get_mut(&fold_point) {
                    point.x = format!(
                        "(({}) + ({})) / 2",
                        point_expr(new_side, "x"),
                        point_expr(&root, "x")
                    );
                }
            }
        }
    }

    for (ctx, active, generated, is_front) in [
        (front.as_ref(), front_active, front_generated.as_ref(), true),
        (back.as_ref(), back_active, back_generated.as_ref(), false),
    ] {
        if !active || generated.is_none() {
            continue;
        }
        let ctx = ctx.expect("active neck context");
        let piece_index = ctx.piece_index;
        let neck_edge_index = ctx.edge_index;
        let edge_updates = builder.definition.pieces[piece_index]
            .boundary
            .iter()
            .enumerate()
            .map(|(edge_index, boundary_edge)| {
                (
                    edge_index,
                    remap_boundary_points(
                        &builder.definition,
                        &boundary_edge.edge,
                        &remap,
                        is_front && style == "v" && edge_index == neck_edge_index,
                    ),
                )
            })
            .collect::<Vec<_>>();
        let piece = &mut builder.definition.pieces[piece_index];
        for (edge_index, edge) in edge_updates {
            piece.boundary[edge_index].edge = edge;
        }
    }

    Ok(builder.definition)
}
fn apply_stand_collar(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
) -> KernelResult<PatternDefinition> {
    let front = neck_context(&definition, evaluation, "centre-front");
    let back = neck_context(&definition, evaluation, "centre-back");
    let (Some(front), Some(back)) = (front, back) else {
        return Ok(definition);
    };
    let front_edge = definition.pieces[front.piece_index].boundary[front.edge_index]
        .edge
        .clone();
    let back_edge = definition.pieces[back.piece_index].boundary[back.edge_index]
        .edge
        .clone();
    let front_len = edge_length(&definition, evaluation, &front_edge)?;
    let back_len = edge_length(&definition, evaluation, &back_edge)?;
    if front_len <= 0.0 || back_len <= 0.0 {
        return Ok(definition);
    }
    let total_len = front_len + back_len;

    let mut builder = OpBuilder::new(definition, op, op_index);
    builder.ensure_body_parameter("standHeight", 30.0, 15.0, 80.0);
    let y_top = format!("(-(standHeight + {COLLAR_BAND_OFFSET_MM}))");
    let y_outer = format!("({y_top} - standHeight)");
    let y_mid = format!("({y_top} - standHeight / 2)");
    let c0 = builder.add_point("C0", "0", y_top.clone(), &["stand-collar", "neckline"]);
    let c1 = builder.add_point(
        "C1",
        number_expr(total_len),
        y_top.clone(),
        &["stand-collar", "neckline"],
    );
    let c0_top = builder.add_point("C0 Top", "0", y_outer.clone(), &["stand-collar"]);
    let c1_top = builder.add_point("C1 Top", number_expr(total_len), y_outer, &["stand-collar"]);
    let c_join = builder.add_point(
        "C Shoulder Join",
        number_expr(back_len),
        y_top,
        &["stand-collar", "notch"],
    );
    let grain_cb = builder.add_point(
        "C Grain CB",
        "0",
        y_mid.clone(),
        &["stand-collar", "grainline"],
    );
    let grain_cf = builder.add_point(
        "C Grain CF",
        number_expr(total_len),
        y_mid,
        &["stand-collar", "grainline"],
    );

    builder.add_segment("stand collar seam", &c0, &c1, &["stand-collar", "neckline"]);
    builder.add_segment("stand collar cf end", &c1, &c1_top, &["stand-collar"]);
    builder.add_segment("stand collar outer", &c1_top, &c0_top, &["stand-collar"]);
    builder.add_segment("stand collar cb end", &c0_top, &c0, &["stand-collar"]);

    let piece = Piece {
        id: builder.unique_piece_id("stand-collar"),
        name: "Stand Collar".to_string(),
        cut_quantity: 2,
        mirror_pair: true,
        boundary: vec![
            BoundaryEdge {
                edge: inline_edge(vec![c0.clone(), c1.clone()], None),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: inline_edge(vec![c1.clone(), c1_top.clone()], None),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: inline_edge(vec![c1_top.clone(), c0_top.clone()], None),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: inline_edge(vec![c0_top.clone(), c0.clone()], None),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
        ],
        grainline: Some(Grainline {
            from: grain_cb,
            to: grain_cf,
        }),
        notches: vec![
            Notch {
                point: c_join,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
            Notch {
                point: c0,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
        ],
        dart_intakes: Vec::new(),
        dart_folds: Vec::new(),
        drill_holes: Vec::new(),
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    };
    builder.definition.pieces.push(piece);
    Ok(builder.definition)
}
fn unit_or_zero(v: Vec2) -> Vec2 {
    normalize(v).unwrap_or(Vec2::new(0.0, 0.0))
}

fn polyline_length(points: &[Vec2]) -> f64 {
    points.windows(2).map(|pair| dist(pair[0], pair[1])).sum()
}

fn polyline_at(points: &[Vec2], distance_mm: f64) -> Vec2 {
    let mut walked = 0.0;
    for pair in points.windows(2) {
        let segment_len = dist(pair[0], pair[1]);
        if walked + segment_len >= distance_mm {
            let t = if segment_len < 1e-9 {
                0.0
            } else {
                ((distance_mm - walked) / segment_len).clamp(0.0, 1.0)
            };
            return lerp(pair[0], pair[1], t);
        }
        walked += segment_len;
    }
    points.last().copied().unwrap_or_default()
}

fn polyline_arc_positions(points: &[Vec2]) -> Vec<f64> {
    let mut positions = vec![0.0];
    for pair in points.windows(2) {
        positions.push(positions.last().copied().unwrap_or(0.0) + dist(pair[0], pair[1]));
    }
    positions
}

fn polyline_trim_start(points: &[Vec2], trim_mm: f64) -> Vec<Vec2> {
    let total = polyline_length(points);
    let cut = trim_mm.clamp(0.0, (total - 1e-3).max(0.0));
    let arcs = polyline_arc_positions(points);
    let mut rest = points
        .iter()
        .enumerate()
        .filter(|(index, _)| arcs[*index] > cut + 1e-9)
        .map(|(_, point)| *point)
        .collect::<Vec<_>>();
    rest.insert(0, polyline_at(points, cut));
    rest
}

fn polyline_trim_end(points: &[Vec2], trim_mm: f64) -> Vec<Vec2> {
    let total = polyline_length(points);
    let cut = (total - trim_mm.max(0.0)).max(0.0);
    let arcs = polyline_arc_positions(points);
    let mut kept = points
        .iter()
        .enumerate()
        .filter(|(index, _)| arcs[*index] < cut - 1e-9)
        .map(|(_, point)| *point)
        .collect::<Vec<_>>();
    kept.push(polyline_at(points, cut));
    kept
}

fn oriented_edge_polyline(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    edge: &EdgeRef,
    start_name: &str,
    curve_steps: usize,
) -> KernelResult<Vec<Vec2>> {
    let path = resolve_edge_path(definition, evaluation, edge, curve_steps)?;
    if path
        .point_names
        .first()
        .is_some_and(|name| name == start_name)
    {
        Ok(path.polyline)
    } else if path
        .point_names
        .last()
        .is_some_and(|name| name == start_name)
    {
        let mut reversed = path.polyline;
        reversed.reverse();
        Ok(reversed)
    } else {
        Ok(path.polyline)
    }
}

fn apply_flat_collar(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
) -> KernelResult<PatternDefinition> {
    let overlap_param = num_param(op, "overlapMm", FLAT_COLLAR_OVERLAP_MM);
    let cb_width = num_param(op, "cbWidthMm", FLAT_COLLAR_CB_WIDTH_MM);
    let cf_width = num_param(op, "cfWidthMm", FLAT_COLLAR_CF_WIDTH_MM);
    let (Some(front), Some(back)) = (
        neck_context(&definition, evaluation, "centre-front"),
        neck_context(&definition, evaluation, "centre-back"),
    ) else {
        return Ok(definition);
    };
    if cb_width <= 0.0 || cf_width <= 0.0 {
        return Ok(definition);
    }
    let front_edge = definition.pieces[front.piece_index].boundary[front.edge_index]
        .edge
        .clone();
    let back_edge = definition.pieces[back.piece_index].boundary[back.edge_index]
        .edge
        .clone();
    let front_len = edge_length(&definition, evaluation, &front_edge)?;
    let back_len = edge_length(&definition, evaluation, &back_edge)?;
    if front_len <= 0.0 || back_len <= 0.0 {
        return Ok(definition);
    }
    let overlap = overlap_param.clamp(0.0, 2.0 * front_len.min(back_len) - 1e-3);

    let back_poly = oriented_edge_polyline(
        &definition,
        evaluation,
        &back_edge,
        &back.centre_point,
        FLAT_COLLAR_SAMPLE_STEPS,
    )?;
    let front_poly = oriented_edge_polyline(
        &definition,
        evaluation,
        &front_edge,
        &front.side_point,
        FLAT_COLLAR_SAMPLE_STEPS,
    )?;
    if back_poly.len() < 2 || front_poly.len() < 2 {
        return Ok(definition);
    }
    let back_trim = polyline_trim_end(&back_poly, overlap / 2.0);
    let front_trim = polyline_trim_start(&front_poly, overlap / 2.0);
    if back_trim.len() < 2 || front_trim.len() < 2 {
        return Ok(definition);
    }

    let join_point = *back_trim.last().expect("nonempty trimmed back neck");
    let back_tangent = unit_or_zero(sub(join_point, back_trim[back_trim.len() - 2]));
    let front_tangent = unit_or_zero(sub(front_trim[1], front_trim[0]));
    let rotation = back_tangent.y.atan2(back_tangent.x) - front_tangent.y.atan2(front_tangent.x);
    let (sin, cos) = rotation.sin_cos();
    let f0 = front_trim[0];
    let front_joined = front_trim
        .iter()
        .map(|point| {
            let dx = point.x - f0.x;
            let dy = point.y - f0.y;
            Vec2::new(
                join_point.x + dx * cos - dy * sin,
                join_point.y + dx * sin + dy * cos,
            )
        })
        .collect::<Vec<_>>();

    let y_base = -(cb_width.max(cf_width) + FLAT_COLLAR_BAND_LIFT_MM);
    let lift = Vec2::new(-back_trim[0].x, y_base - back_trim[0].y);
    let mut inner = Vec::new();
    for point in back_trim.iter().chain(front_joined.iter().skip(1)) {
        let moved = add(*point, lift);
        if inner
            .last()
            .is_none_or(|last: &Vec2| dist(*last, moved) > 1e-9)
        {
            inner.push(moved);
        }
    }
    if inner.len() < 2 {
        return Ok(definition);
    }
    let arcs = polyline_arc_positions(&inner);
    let inner_len = *arcs.last().unwrap_or(&0.0);
    if inner_len <= 0.0 {
        return Ok(definition);
    }

    let centroid = scale(
        inner
            .iter()
            .fold(Vec2::new(0.0, 0.0), |acc, point| add(acc, *point)),
        1.0 / inner.len() as f64,
    );
    // Offset direction is a single decision for the whole edge, not a
    // per-sample centroid test (#49). Per-sample tests are fragile twice
    // over: the dot product hovers within millimetres of degeneracy across
    // long stretches of a neckline, and the flipping they produce is
    // noise-driven rather than geometric. The aggregate evidence is a
    // magnitude-weighted vote over every sample; degenerate individual
    // samples contribute almost nothing, and the dominant side wins
    // deterministically. A measure-zero exact tie falls back to positive,
    // which is arbitrary but deterministic.
    let per_sample = |index: usize, point: &Vec2| {
        let a = inner[index.saturating_sub(1)];
        let b = inner[(index + 1).min(inner.len() - 1)];
        let tangent = unit_or_zero(sub(b, a));
        let normal = perp(tangent);
        (normal, dot(normal, sub(*point, centroid)))
    };
    let evidence: f64 = inner
        .iter()
        .enumerate()
        .map(|(index, point)| per_sample(index, point).1)
        .sum();
    let offset_sign = if evidence >= 0.0 { 1.0 } else { -1.0 };
    let mut outer = inner
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let (normal, _) = per_sample(index, point);
            let width = cb_width + ((cf_width - cb_width) * arcs[index]) / inner_len;
            add(*point, scale(normal, offset_sign * width))
        })
        .collect::<Vec<_>>();

    // Endpoint degeneration (#49): tight inner curvature near the endpoint
    // compresses the outer curve's advance to noise scale, and the first
    // micro-steps can hook back across the straight CB closing edge. Samples
    // falling outside the closing line are construction noise, not collar
    // shape -- trim the contiguous leading run so the spline meets the
    // corner cleanly. The interior side is determined by the outer midpoint,
    // which is always deep inside the piece.
    {
        let closing_dir = sub(inner[0], outer[0]);
        let cross = |point: Vec2| {
            let rel = sub(point, outer[0]);
            closing_dir.x * rel.y - closing_dir.y * rel.x
        };
        let interior_reference = cross(outer[outer.len() / 2]);
        if interior_reference.abs() > 1e-9 {
            let interior_sign = interior_reference.signum();
            let mut trim = 0usize;
            for point in outer.iter().skip(1) {
                if cross(*point) * interior_sign <= EPSILON {
                    trim += 1;
                } else {
                    break;
                }
            }
            // Never trim the edge away entirely; the hook region is at most
            // a few samples in any non-degenerate neckline.
            let max_trim = outer.len().saturating_sub(3);
            let trim = trim.min(max_trim);
            if trim > 0 {
                outer = outer
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| *index == 0 || *index > trim)
                    .map(|(_, point)| *point)
                    .collect();
            }
        }
    }
    // Numerically identical consecutive samples are compression artifacts;
    // drop them exactly as the inner chain does.
    outer.dedup_by(|a, b| dist(*a, *b) <= 1e-9);

    let inner_cf = *inner.last().expect("nonempty inner edge");
    let outer_cf = *outer.last().expect("nonempty outer edge");
    let end_tangent = unit_or_zero(sub(inner_cf, inner[inner.len() - 2]));
    let cap_mid = add(
        scale(add(inner_cf, outer_cf), 0.5),
        scale(end_tangent, cf_width / 2.0),
    );
    let grain_cb = scale(add(inner[0], outer[0]), 0.5);
    let grain_cf = scale(add(inner_cf, outer_cf), 0.5);
    let join_moved = add(join_point, lift);
    let mut join_index = 0;
    for index in 1..inner.len() {
        if dist(inner[index], join_moved) < dist(inner[join_index], join_moved) {
            join_index = index;
        }
    }

    let mut builder = OpBuilder::new(definition, op, op_index);
    let mut inner_ids = Vec::new();
    for (index, point) in inner.iter().enumerate() {
        let label = if index == 0 {
            "FC Inner CB"
        } else if index == inner.len() - 1 {
            "FC Inner CF"
        } else if index == join_index {
            "FC Inner Shoulder"
        } else {
            "FC Inner"
        };
        let roles: &[&str] = if index == join_index {
            &["flat-collar", "collar-inner", "notch"]
        } else {
            &["flat-collar", "collar-inner"]
        };
        inner_ids.push(builder.add_point(label, number_expr(point.x), number_expr(point.y), roles));
    }
    let mut outer_ids = Vec::new();
    for (index, point) in outer.iter().enumerate() {
        let label = if index == 0 {
            "FC Outer CB"
        } else if index == outer.len() - 1 {
            "FC Outer CF"
        } else {
            "FC Outer"
        };
        outer_ids.push(builder.add_point(
            label,
            number_expr(point.x),
            number_expr(point.y),
            &["flat-collar", "collar-outer"],
        ));
    }
    let cap_mid_id = builder.add_point(
        "FC CF Cap",
        number_expr(cap_mid.x),
        number_expr(cap_mid.y),
        &["flat-collar", "curve-control"],
    );
    let grain_cb_id = builder.add_point(
        "FC Grain CB",
        number_expr(grain_cb.x),
        number_expr(grain_cb.y),
        &["flat-collar", "grainline"],
    );
    let grain_cf_id = builder.add_point(
        "FC Grain CF",
        number_expr(grain_cf.x),
        number_expr(grain_cf.y),
        &["flat-collar", "grainline"],
    );

    let inner_cb_id = inner_ids[0].clone();
    let inner_cf_id = inner_ids[inner_ids.len() - 1].clone();
    let outer_cb_id = outer_ids[0].clone();
    let outer_cf_id = outer_ids[outer_ids.len() - 1].clone();
    builder.add_curve(
        "flat collar inner",
        &inner_ids,
        CURVE_TENSION,
        &["flat-collar", "collar-inner"],
    );
    builder.add_curve(
        "flat collar outer",
        &outer_ids,
        CURVE_TENSION,
        &["flat-collar", "collar-outer"],
    );
    builder.add_curve(
        "flat collar cf cap",
        &[inner_cf_id.clone(), cap_mid_id.clone(), outer_cf_id.clone()],
        CURVE_TENSION,
        &["flat-collar"],
    );
    builder.add_segment(
        "flat collar cb end",
        &outer_cb_id,
        &inner_cb_id,
        &["flat-collar"],
    );

    let mut ring = inner.clone();
    let mut outer_reverse = outer.clone();
    outer_reverse.reverse();
    ring.extend(outer_reverse);
    let clockwise = signed_area(&ring) < 0.0;
    let inner_edge_points = if clockwise {
        inner_ids.clone()
    } else {
        let mut reversed = inner_ids.clone();
        reversed.reverse();
        reversed
    };
    let cap_points = if clockwise {
        vec![inner_cf_id.clone(), cap_mid_id.clone(), outer_cf_id.clone()]
    } else {
        vec![outer_cf_id.clone(), cap_mid_id, inner_cf_id.clone()]
    };
    let outer_edge_points = if clockwise {
        let mut reversed = outer_ids.clone();
        reversed.reverse();
        reversed
    } else {
        outer_ids.clone()
    };
    let cb_points = if clockwise {
        vec![outer_cb_id, inner_cb_id.clone()]
    } else {
        vec![inner_cb_id.clone(), outer_cb_id]
    };

    let piece = Piece {
        id: builder.unique_piece_id("flat-collar"),
        name: "Flat Collar".to_string(),
        cut_quantity: 2,
        mirror_pair: true,
        boundary: vec![
            BoundaryEdge {
                edge: inline_edge(inner_edge_points, Some(CURVE_TENSION)),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: inline_edge(cap_points, Some(CURVE_TENSION)),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: inline_edge(outer_edge_points, Some(CURVE_TENSION)),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
            BoundaryEdge {
                edge: inline_edge(cb_points, None),
                allowance_mm: COLLAR_SEAM_ALLOWANCE_MM,
            },
        ],
        grainline: Some(Grainline {
            from: grain_cb_id,
            to: grain_cf_id,
        }),
        notches: vec![
            Notch {
                point: inner_ids[join_index].clone(),
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
            Notch {
                point: inner_cb_id,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
        ],
        dart_intakes: Vec::new(),
        dart_folds: Vec::new(),
        drill_holes: Vec::new(),
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    };
    builder.definition.pieces.push(piece);
    Ok(builder.definition)
}
fn apply_ruffle(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
) -> KernelResult<PatternDefinition> {
    let target = string_param(op, "piece").unwrap_or("");
    if target.is_empty() {
        return Ok(definition);
    }
    let Some(piece_index) = piece_index_by_target(&definition, target) else {
        return Ok(definition);
    };
    let fullness = num_param(op, "fullness", RUFFLE_FULLNESS_DEFAULT);
    let depth = num_param(op, "depthMm", RUFFLE_DEPTH_DEFAULT_MM);
    if fullness <= 0.0 || depth <= 0.0 || definition.pieces[piece_index].boundary.is_empty() {
        return Ok(definition);
    }

    let Some(hem_index) =
        unique_role_edge_index(&definition, &definition.pieces[piece_index], "hem")
    else {
        return Ok(definition);
    };
    let hem_edge = definition.pieces[piece_index].boundary[hem_index]
        .edge
        .clone();
    let hem_len = edge_length(&definition, evaluation, &hem_edge)?;
    if hem_len <= 0.0 {
        return Ok(definition);
    }
    let length = fullness * hem_len;
    let original_piece_name = definition.pieces[piece_index].name.clone();
    let doc_max_y = evaluation
        .points
        .values()
        .map(|point| point.y)
        .fold(0.0, f64::max);
    let y0 = doc_max_y + RUFFLE_BAND_DROP_MM;
    let y1 = y0 + depth;

    let mut builder = OpBuilder::new(definition, op, op_index);
    let tl = builder.add_point("R Seam L", "0", number_expr(y0), &["ruffle", "hem"]);
    let tr = builder.add_point(
        "R Seam R",
        number_expr(length),
        number_expr(y0),
        &["ruffle", "hem"],
    );
    let br = builder.add_point(
        "R Hem R",
        number_expr(length),
        number_expr(y1),
        &["ruffle", "hem"],
    );
    let bl = builder.add_point("R Hem L", "0", number_expr(y1), &["ruffle", "hem"]);
    let gather_notch = builder.add_point(
        "R Gather Notch",
        number_expr(hem_len),
        number_expr(y0),
        &["ruffle", "notch"],
    );
    let grain_l = builder.add_point(
        "R Grain L",
        "0",
        number_expr(y0 + depth / 2.0),
        &["ruffle", "grainline"],
    );
    let grain_r = builder.add_point(
        "R Grain R",
        number_expr(length),
        number_expr(y0 + depth / 2.0),
        &["ruffle", "grainline"],
    );
    builder.add_segment("ruffle seam", &tl, &tr, &["ruffle"]);
    builder.add_segment("ruffle right end", &tr, &br, &["ruffle"]);
    builder.add_segment("ruffle hem", &br, &bl, &["ruffle", "hem"]);
    builder.add_segment("ruffle left end", &bl, &tl, &["ruffle"]);

    let ring = vec![
        Vec2::new(0.0, y0),
        Vec2::new(length, y0),
        Vec2::new(length, y1),
        Vec2::new(0.0, y1),
    ];
    let natural = signed_area(&ring) < 0.0;
    let boundary_points = if natural {
        vec![
            vec![tl.clone(), tr.clone()],
            vec![tr.clone(), br.clone()],
            vec![br.clone(), bl.clone()],
            vec![bl.clone(), tl.clone()],
        ]
    } else {
        vec![
            vec![tr.clone(), tl.clone()],
            vec![tl.clone(), bl.clone()],
            vec![bl.clone(), br.clone()],
            vec![br.clone(), tr.clone()],
        ]
    };
    let piece = Piece {
        id: builder.unique_piece_id("ruffle"),
        name: format!("Ruffle - {}", original_piece_name),
        cut_quantity: 2,
        mirror_pair: true,
        boundary: boundary_points
            .into_iter()
            .map(|points| BoundaryEdge {
                edge: inline_edge(points, None),
                allowance_mm: RUFFLE_SEAM_ALLOWANCE_MM,
            })
            .collect(),
        grainline: Some(Grainline {
            from: grain_l,
            to: grain_r,
        }),
        notches: vec![
            Notch {
                point: gather_notch,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
            Notch {
                point: tl,
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            },
        ],
        dart_intakes: Vec::new(),
        dart_folds: Vec::new(),
        drill_holes: Vec::new(),
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    };
    builder.definition.pieces.push(piece);
    Ok(builder.definition)
}
fn apply_slit(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
) -> KernelResult<PatternDefinition> {
    let target = string_param(op, "piece").unwrap_or("Back");
    let Some(piece_index) = piece_index_by_target(&definition, target) else {
        return Ok(definition);
    };
    let depth_param = num_param(op, "slitDepthMm", SLIT_DEPTH_DEFAULT_MM);
    let pleat_depth = num_param(op, "pleatDepthMm", SLIT_PLEAT_DEFAULT_MM);
    let piece = &definition.pieces[piece_index];
    if piece.boundary.is_empty() || pleat_depth <= 0.0 {
        return Ok(definition);
    }

    let Some(centre_index) = role_centre_edge_index(&definition, evaluation, piece) else {
        return Ok(definition);
    };
    let centre_edge = piece.boundary[centre_index].edge.clone();
    let centre_allowance = piece.boundary[centre_index].allowance_mm;
    let Some((centre_a, centre_b)) = edge_endpoints(&definition, &centre_edge) else {
        return Ok(definition);
    };
    let (Some(pos_a), Some(pos_b)) = (
        position(evaluation, &centre_a),
        position(evaluation, &centre_b),
    ) else {
        return Ok(definition);
    };
    let (top_id, hem_id, top_pos, hem_pos) = if pos_a.y <= pos_b.y {
        (centre_a.clone(), centre_b.clone(), pos_a, pos_b)
    } else {
        (centre_b.clone(), centre_a.clone(), pos_b, pos_a)
    };
    let centre_len = (top_pos.y - hem_pos.y).abs();
    let max_depth = centre_len - SLIT_EDGE_REMAINDER_MM;
    if max_depth < SLIT_DEPTH_MIN_MM {
        return Ok(definition);
    }
    let slit_depth = depth_param.clamp(SLIT_DEPTH_MIN_MM, max_depth);

    let connected_hem_edges = piece
        .boundary
        .iter()
        .enumerate()
        .filter(|(index, boundary_edge)| {
            *index != centre_index
                && edge_has_role(&definition, &boundary_edge.edge, "hem")
                && edge_endpoints(&definition, &boundary_edge.edge)
                    .is_some_and(|(a, b)| a == hem_id || b == hem_id)
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if connected_hem_edges.len() != 1 {
        return Ok(definition);
    }
    let Some((connected_a, connected_b)) =
        edge_endpoints(&definition, &piece.boundary[connected_hem_edges[0]].edge)
    else {
        return Ok(definition);
    };
    let other_hem = if connected_a == hem_id {
        connected_b
    } else {
        connected_a
    };
    let Some(other_pos) = position(evaluation, &other_hem) else {
        return Ok(definition);
    };
    let interior_dx = other_pos.x - hem_pos.x;
    if interior_dx.abs() < EPSILON {
        return Ok(definition);
    }
    let side = if interior_dx > 0.0 { -1.0 } else { 1.0 };

    let mut builder = OpBuilder::new(definition, op, op_index);
    let hem_x = point_expr(&hem_id, "x");
    let hem_y = point_expr(&hem_id, "y");
    let y_slit_top = shifted_expr(&hem_y, -slit_depth);
    let x_outer = shifted_expr(&hem_x, side * pleat_depth);
    let s0 = builder.add_point("S0", format!("({hem_x})"), y_slit_top.clone(), &["slit"]);
    let s1 = builder.add_point("S1", x_outer.clone(), y_slit_top, &["slit", "notch"]);
    let s2 = builder.add_point("S2", x_outer, format!("({hem_y})"), &["slit"]);

    let stale_segments = builder
        .definition
        .segments
        .iter()
        .filter(|(_, segment)| {
            (segment.from == top_id && segment.to == hem_id)
                || (segment.from == hem_id && segment.to == top_id)
        })
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    builder.add_segment("slit centre stub", &top_id, &s0, &["slit", "centre-back"]);
    builder.add_segment("slit upper detour", &s0, &s1, &["slit"]);
    builder.add_segment("slit outer detour", &s1, &s2, &["slit"]);
    builder.add_segment("slit hem return", &s2, &hem_id, &["slit"]);
    let fold = builder.add_segment("slit pleat fold", &s0, &s2, &["slit", "dart-fold"]);
    for name in stale_segments {
        builder.definition.segments.remove(&name);
    }

    let original_forward = centre_a == top_id;
    let detour = if original_forward {
        vec![
            (vec![top_id.clone(), s0.clone()], centre_allowance),
            (vec![s0.clone(), s1.clone()], SLIT_SEAM_ALLOWANCE_MM),
            (vec![s1.clone(), s2.clone()], SLIT_SEAM_ALLOWANCE_MM),
            (vec![s2.clone(), hem_id.clone()], SLIT_SEAM_ALLOWANCE_MM),
        ]
    } else {
        vec![
            (vec![hem_id.clone(), s2.clone()], SLIT_SEAM_ALLOWANCE_MM),
            (vec![s2.clone(), s1.clone()], SLIT_SEAM_ALLOWANCE_MM),
            (vec![s1.clone(), s0.clone()], SLIT_SEAM_ALLOWANCE_MM),
            (vec![s0.clone(), top_id.clone()], centre_allowance),
        ]
    };
    let piece = &mut builder.definition.pieces[piece_index];
    let mut boundary = Vec::with_capacity(piece.boundary.len() + detour.len() - 1);
    boundary.extend(piece.boundary[..centre_index].iter().cloned());
    boundary.extend(
        detour
            .into_iter()
            .map(|(points, allowance_mm)| BoundaryEdge {
                edge: inline_edge(points, None),
                allowance_mm,
            }),
    );
    boundary.extend(piece.boundary[centre_index + 1..].iter().cloned());
    piece.boundary = boundary;
    piece.dart_folds.push(fold);
    add_notch(piece, s1);
    Ok(builder.definition)
}
#[derive(Clone)]
struct BoxPleatCrossing {
    edge_index: usize,
    pos: Vec2,
    seg_index: usize,
    t: f64,
}

struct BoxPleatSplit {
    crossing: BoxPleatCrossing,
    start_id: String,
    end_id: String,
    start_far: bool,
    insert_index: usize,
    x_expr: String,
    y_expr: String,
    parametric: bool,
}

fn same_point_sequence(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && (a.iter().zip(b).all(|(left, right)| left == right)
            || a.iter()
                .zip(b.iter().rev())
                .all(|(left, right)| left == right))
}

fn apply_box_pleat(
    definition: PatternDefinition,
    op: &OpInvocation,
    op_index: usize,
    evaluation: &Evaluation,
) -> KernelResult<PatternDefinition> {
    let target = string_param(op, "piece").unwrap_or("Back");
    let position_mm = num_param(op, "positionMm", BOX_PLEAT_POSITION_DEFAULT_MM);
    let underlay_mm = num_param(op, "underlayMm", BOX_PLEAT_UNDERLAY_DEFAULT_MM);
    let insert_width = 4.0 * underlay_mm;
    let Some(piece_index) = piece_index_by_target(&definition, target) else {
        return Ok(definition);
    };
    let original_piece = definition.pieces[piece_index].clone();
    if original_piece.boundary.is_empty() || underlay_mm <= 0.0 {
        return Ok(definition);
    }

    let mut crossings = Vec::new();
    let mut on_line = false;
    for (edge_index, boundary_edge) in original_piece.boundary.iter().enumerate() {
        let path = resolve_edge_path(
            &definition,
            evaluation,
            &boundary_edge.edge,
            BOX_PLEAT_SAMPLE_STEPS,
        )?;
        for index in 1..path.polyline.len() {
            let a = path.polyline[index - 1];
            let b = path.polyline[index];
            let da = a.x - position_mm;
            let db = b.x - position_mm;
            if da.abs() <= BOX_PLEAT_ON_LINE_EPS_MM || db.abs() <= BOX_PLEAT_ON_LINE_EPS_MM {
                on_line = true;
            }
            if da * db < 0.0 {
                let t = (position_mm - a.x) / (b.x - a.x);
                crossings.push(BoxPleatCrossing {
                    edge_index,
                    pos: lerp(a, b, t),
                    seg_index: index - 1,
                    t,
                });
            }
        }
    }
    let crossing_edges = crossings
        .iter()
        .map(|crossing| crossing.edge_index)
        .collect::<BTreeSet<_>>();
    if on_line
        || crossings.len() != 2
        || crossing_edges.len() != 2
        || dist(crossings[0].pos, crossings[1].pos) < BOX_PLEAT_ON_LINE_EPS_MM
    {
        return Ok(definition);
    }
    let (top, bottom) = if crossings[0].pos.y <= crossings[1].pos.y {
        (crossings[0].clone(), crossings[1].clone())
    } else {
        (crossings[1].clone(), crossings[0].clone())
    };

    let mut splits = Vec::new();
    for crossing in [top.clone(), bottom.clone()] {
        let boundary_edge = &original_piece.boundary[crossing.edge_index];
        let Some((start_id, end_id)) = edge_endpoints(&definition, &boundary_edge.edge) else {
            return Ok(definition);
        };
        let Some(start_pos) = position(evaluation, &start_id) else {
            return Ok(definition);
        };
        let start_far = start_pos.x > position_mm;
        let (is_curve, _) = edge_shape(&definition, &boundary_edge.edge).unwrap_or((false, 1.0));
        if !is_curve {
            let Some(start_point) = definition.points.get(&start_id) else {
                return Ok(definition);
            };
            let Some(end_point) = definition.points.get(&end_id) else {
                return Ok(definition);
            };
            let t = number_expr(crossing.t);
            splits.push(BoxPleatSplit {
                crossing: crossing.clone(),
                start_id,
                end_id,
                start_far,
                insert_index: 0,
                x_expr: format!(
                    "({}) + {t} * (({}) - ({}))",
                    start_point.x, end_point.x, start_point.x
                ),
                y_expr: format!(
                    "({}) + {t} * (({}) - ({}))",
                    start_point.y, end_point.y, start_point.y
                ),
                parametric: true,
            });
        } else {
            splits.push(BoxPleatSplit {
                crossing: crossing.clone(),
                start_id,
                end_id,
                start_far,
                insert_index: crossing.seg_index / BOX_PLEAT_SAMPLE_STEPS + 1,
                x_expr: number_expr(crossing.pos.x),
                y_expr: number_expr(crossing.pos.y),
                parametric: false,
            });
        }
    }

    let mut referenced = boundary_point_names(&definition, &original_piece);
    referenced.extend(marking_point_names(&definition, &original_piece));
    let far_ids = referenced
        .into_iter()
        .filter(|name| position(evaluation, name).is_some_and(|point| point.x > position_mm))
        .collect::<BTreeSet<_>>();

    let mut builder = OpBuilder::new(definition, op, op_index);
    let mut split_ids = BTreeMap::<usize, (String, String)>::new();
    for split in &splits {
        let side = if split.crossing.edge_index == top.edge_index
            && (split.crossing.pos.y - top.pos.y).abs() < EPSILON
        {
            "Top"
        } else {
            "Hem"
        };
        let original_edge = original_piece.boundary[split.crossing.edge_index]
            .edge
            .clone();
        let original_points =
            edge_point_names(&builder.definition, &original_edge).unwrap_or_default();
        let mut inherited_roles = original_points
            .first()
            .and_then(|name| builder.definition.points.get(name))
            .map(|point| point.roles.clone())
            .unwrap_or_default();
        inherited_roles.retain(|role| {
            original_points.iter().all(|name| {
                builder
                    .definition
                    .points
                    .get(name)
                    .is_some_and(|point| point.roles.iter().any(|candidate| candidate == role))
            })
        });
        if !inherited_roles.iter().any(|role| role == "box-pleat") {
            inherited_roles.push("box-pleat".to_string());
        }
        let role_refs = inherited_roles
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        let left = builder.add_point(
            &format!("BP {side} Split"),
            split.x_expr.clone(),
            split.y_expr.clone(),
            &role_refs,
        );
        let right = builder.add_point(
            &format!("BP {side} Split R"),
            shifted_expr(&split.x_expr, insert_width),
            format!("({})", split.y_expr),
            &role_refs,
        );
        split_ids.insert(split.crossing.edge_index, (left, right));
    }

    for name in &far_ids {
        if let Some(point) = builder.definition.points.get_mut(name) {
            point.x = shifted_expr(&point.x, insert_width);
        }
    }

    let mut stale_segments = BTreeSet::new();
    let mut stale_curves = BTreeSet::new();
    let mut replacement_edges = BTreeMap::new();
    for split in &splits {
        let original_edge = original_piece.boundary[split.crossing.edge_index]
            .edge
            .clone();
        let original_points =
            edge_point_names(&builder.definition, &original_edge).unwrap_or_default();
        let (left, right) = split_ids
            .get(&split.crossing.edge_index)
            .expect("split point ids exist")
            .clone();
        let first_split = if split.start_far {
            right.clone()
        } else {
            left.clone()
        };
        let second_split = if split.start_far {
            left.clone()
        } else {
            right.clone()
        };
        let (is_curve, tension) =
            edge_shape(&builder.definition, &original_edge).unwrap_or((false, 1.0));
        let first;
        let second;
        if !is_curve {
            for (name, segment) in &builder.definition.segments {
                if (segment.from == split.start_id && segment.to == split.end_id)
                    || (segment.from == split.end_id && segment.to == split.start_id)
                {
                    stale_segments.insert(name.clone());
                }
            }
            first = inline_edge(vec![split.start_id.clone(), first_split.clone()], None);
            second = inline_edge(vec![second_split.clone(), split.end_id.clone()], None);
            builder.add_segment(
                "box pleat edge part one",
                &split.start_id,
                &first_split,
                &["box-pleat"],
            );
            builder.add_segment(
                "box pleat edge part two",
                &second_split,
                &split.end_id,
                &["box-pleat"],
            );
        } else {
            for (name, curve) in &builder.definition.curves {
                if same_point_sequence(&curve.through, &original_points) {
                    stale_curves.insert(name.clone());
                }
            }
            let insert_index = split.insert_index.min(original_points.len());
            let mut first_points = original_points[..insert_index].to_vec();
            first_points.push(first_split.clone());
            let mut second_points = vec![second_split.clone()];
            second_points.extend(original_points[insert_index..].iter().cloned());
            first = inline_edge(first_points.clone(), Some(tension));
            second = inline_edge(second_points.clone(), Some(tension));
            builder.add_curve(
                "box pleat edge part one",
                &first_points,
                tension,
                &["box-pleat"],
            );
            builder.add_curve(
                "box pleat edge part two",
                &second_points,
                tension,
                &["box-pleat"],
            );
        }
        builder.add_segment(
            "box pleat bridge",
            &first_split,
            &second_split,
            &["box-pleat"],
        );
        replacement_edges.insert(
            split.crossing.edge_index,
            (
                first,
                inline_edge(vec![first_split, second_split], None),
                second,
            ),
        );
    }
    for name in stale_segments {
        builder.definition.segments.remove(&name);
    }
    for name in stale_curves {
        builder.definition.curves.remove(&name);
    }

    let top_split = splits
        .iter()
        .find(|split| split.crossing.edge_index == top.edge_index)
        .expect("top split exists");
    let bottom_split = splits
        .iter()
        .find(|split| split.crossing.edge_index == bottom.edge_index)
        .expect("bottom split exists");
    let (top_left, top_right) = split_ids
        .get(&top.edge_index)
        .expect("top split ids")
        .clone();
    let (bottom_left, bottom_right) = split_ids
        .get(&bottom.edge_index)
        .expect("bottom split ids")
        .clone();
    let x_base = if bottom_split.parametric {
        &bottom_split.x_expr
    } else if top_split.parametric {
        &top_split.x_expr
    } else {
        &bottom_split.x_expr
    };
    let fold_top_1 = builder.add_point(
        "BP Fold +U Top",
        offset_expr(x_base, underlay_mm),
        format!("({})", top_split.y_expr),
        &["box-pleat", "dart-fold"],
    );
    let fold_bottom_1 = builder.add_point(
        "BP Fold +U Hem",
        offset_expr(x_base, underlay_mm),
        format!("({})", bottom_split.y_expr),
        &["box-pleat", "dart-fold"],
    );
    let fold_top_3 = builder.add_point(
        "BP Fold +3U Top",
        offset_expr(x_base, 3.0 * underlay_mm),
        format!("({})", top_split.y_expr),
        &["box-pleat", "dart-fold"],
    );
    let fold_bottom_3 = builder.add_point(
        "BP Fold +3U Hem",
        offset_expr(x_base, 3.0 * underlay_mm),
        format!("({})", bottom_split.y_expr),
        &["box-pleat", "dart-fold"],
    );
    let folds = vec![
        builder.add_segment(
            "box pleat fold left",
            &top_left,
            &bottom_left,
            &["box-pleat", "dart-fold"],
        ),
        builder.add_segment(
            "box pleat fold inner one",
            &fold_top_1,
            &fold_bottom_1,
            &["box-pleat", "dart-fold"],
        ),
        builder.add_segment(
            "box pleat fold inner three",
            &fold_top_3,
            &fold_bottom_3,
            &["box-pleat", "dart-fold"],
        ),
        builder.add_segment(
            "box pleat fold right",
            &top_right,
            &bottom_right,
            &["box-pleat", "dart-fold"],
        ),
    ];

    let piece = &mut builder.definition.pieces[piece_index];
    let mut boundary = Vec::new();
    for (index, boundary_edge) in original_piece.boundary.iter().enumerate() {
        if let Some((first, bridge, second)) = replacement_edges.get(&index) {
            boundary.push(BoundaryEdge {
                edge: first.clone(),
                allowance_mm: boundary_edge.allowance_mm,
            });
            boundary.push(BoundaryEdge {
                edge: bridge.clone(),
                allowance_mm: BOX_PLEAT_SEAM_ALLOWANCE_MM,
            });
            boundary.push(BoundaryEdge {
                edge: second.clone(),
                allowance_mm: boundary_edge.allowance_mm,
            });
        } else {
            boundary.push(boundary_edge.clone());
        }
    }
    piece.boundary = boundary;
    piece.dart_folds.extend(folds);
    add_notch(piece, bottom_left);
    Ok(builder.definition)
}
