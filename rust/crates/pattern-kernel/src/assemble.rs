use crate::error::{KernelError, KernelResult};
use crate::evaluate::Evaluation;
use crate::geometry::{dist, dot, len, scale, sub, Vec2, EPSILON};
use crate::pieces::{piece_boundary_polygon, resolve_edge_path};
use pattern_schema::{EdgeRef, PatternDefinition, Piece};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PieceRegion {
    Back,
    Front,
    /// Attached component piece (sleeve first) that participates in assembly
    /// through authored attachment joins rather than canonical centre roles.
    Component,
}

/// Canonical walk direction for a seam span. Orientation is a property of
/// the seam role rather than of any specific piece geometry: mating edges are
/// corresponded by normalized arc length, so both sides of a join must walk
/// in the same canonical direction before fractions are comparable.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SeamOrientation {
    /// Canonical direction is increasing flat-pattern y.
    IncreasingY,
    /// Canonical direction is increasing crosswise u (centre towards side).
    IncreasingU,
}

/// How spans carrying a role pair into stitch joins. The pairing rule is a
/// property of the role: canonical garment seams join spans across distinct
/// pieces, while component-internal seams (the sleeve underarm tube) join
/// two spans of the same piece.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PairingRule {
    /// Exactly one span on each of exactly two distinct pieces.
    CrossPiece,
    /// Exactly two spans on the same piece, joined to each other.
    IntraPiece,
    /// One continuous component span stitched to host spans across two
    /// pieces, segmented at authored notch landmarks (the armscye ring).
    Ring,
}

/// Ordered seam extraction table. The order is load-bearing for deterministic
/// output: spans are inserted into piece boundaries in table order during
/// cloth meshing, so canonical entries must keep their historical positions
/// (side-seam before shoulder) for bit-identical output.
pub struct SeamRoleSpec {
    pub role: &'static str,
    pub orientation: SeamOrientation,
    pub pairing: PairingRule,
}

pub const SEAM_ROLES: &[SeamRoleSpec] = &[
    SeamRoleSpec {
        role: "side-seam",
        orientation: SeamOrientation::IncreasingY,
        pairing: PairingRule::CrossPiece,
    },
    SeamRoleSpec {
        role: "shoulder",
        orientation: SeamOrientation::IncreasingU,
        pairing: PairingRule::CrossPiece,
    },
    SeamRoleSpec {
        role: "underarm",
        orientation: SeamOrientation::IncreasingY,
        pairing: PairingRule::IntraPiece,
    },
    SeamRoleSpec {
        role: "armscye",
        orientation: SeamOrientation::IncreasingY,
        pairing: PairingRule::Ring,
    },
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeamSpan {
    pub role: String,
    pub orientation: SeamOrientation,
    pub edge_indices: Vec<usize>,
    pub flat_polyline: Vec<Vec2>,
    pub uv_polyline: Vec<Vec2>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DartIntake {
    pub tip_point: String,
    pub root_a_point: String,
    pub root_b_point: String,
    pub root_a_segment: String,
    pub root_b_segment: String,
    pub fold_segment: String,
    pub fold_midpoint: String,
    pub fold_midpoint_u_mm: f64,
    pub fold_midpoint_error_mm: f64,
    pub width_mm: f64,
    pub root_y_mm: f64,
    pub tip_y_mm: f64,
    pub inner_root_u_mm: f64,
    pub outer_root_u_mm: f64,
    pub tip_u_mm: f64,
}

impl DartIntake {
    /// Crosswise intake interval at a flat-pattern vertical position. The two
    /// legs converge at the tip, so the width is largest at the root and
    /// approaches zero at the tip regardless of whether the drafted legs point
    /// upwards or downwards.
    fn span_at_y(&self, y_mm: f64) -> Option<(f64, f64, f64)> {
        let span = self.tip_y_mm - self.root_y_mm;
        if span.abs() <= EPSILON {
            return None;
        }
        let raw_position = (y_mm - self.root_y_mm) / span;
        let position = if raw_position < 0.0 {
            // Curved waistlines can run a few millimetres beyond the nominal
            // root. Treat that small boundary zone as fully open, but do not
            // let the dart subtract width through the rest of the garment.
            if (y_mm - self.root_y_mm).abs() <= 15.0 {
                0.0
            } else {
                return None;
            }
        } else if raw_position > 1.0 {
            return None;
        } else {
            raw_position
        };
        let inner = self.inner_root_u_mm + (self.tip_u_mm - self.inner_root_u_mm) * position;
        let outer = self.outer_root_u_mm + (self.tip_u_mm - self.outer_root_u_mm) * position;
        let width = (outer - inner).max(0.0);
        (width > EPSILON).then_some((inner, outer, width))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PieceAssembly {
    pub piece_id: String,
    pub piece_name: String,
    pub region: PieceRegion,
    pub centre_point: Vec2,
    pub horizontal_axis: Vec2,
    pub polygon: Vec<Vec2>,
    pub uv_polygon: Vec<Vec2>,
    pub waist_y_mm: f64,
    pub min_y_mm: f64,
    pub max_y_mm: f64,
    pub seam_spans: Vec<SeamSpan>,
    pub dart_intakes: Vec<DartIntake>,
    pub has_armscye: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GarmentAssembly {
    pub pieces: Vec<PieceAssembly>,
    pub back_index: usize,
    pub front_index: usize,
    pub waist_y_mm: f64,
}

fn edge_point_names(definition: &PatternDefinition, edge: &EdgeRef) -> KernelResult<Vec<String>> {
    match edge {
        EdgeRef::Segment { segment, reverse } => {
            let segment =
                definition
                    .segments
                    .get(segment)
                    .ok_or_else(|| KernelError::UnknownEntity {
                        name: segment.clone(),
                    })?;
            let mut points = vec![segment.from.clone(), segment.to.clone()];
            if matches!(reverse, Some(true)) {
                points.reverse();
            }
            Ok(points)
        }
        EdgeRef::Curve { curve, reverse } => {
            let curve = definition
                .curves
                .get(curve)
                .ok_or_else(|| KernelError::UnknownEntity {
                    name: curve.clone(),
                })?;
            let mut through = curve.through.clone();
            if matches!(reverse, Some(true)) {
                through.reverse();
            }
            Ok(through)
        }
        EdgeRef::InlinePoints { points, .. } => Ok(points.clone()),
    }
}

pub(crate) fn edge_has_role(
    definition: &PatternDefinition,
    edge: &EdgeRef,
    role: &str,
) -> KernelResult<bool> {
    let entity_has_role = match edge {
        EdgeRef::Segment { segment, .. } => definition
            .segments
            .get(segment)
            .is_some_and(|segment| segment.roles.iter().any(|candidate| candidate == role)),
        EdgeRef::Curve { curve, .. } => definition
            .curves
            .get(curve)
            .is_some_and(|curve| curve.roles.iter().any(|candidate| candidate == role)),
        EdgeRef::InlinePoints { .. } => false,
    };
    if entity_has_role {
        return Ok(true);
    }
    // Adjacent garment edges often share a corner point that carries the seam
    // role (for example hem meets side seam). A boundary span represents the
    // seam itself only when at least two of its defining points carry the role.
    let role_point_count = edge_point_names(definition, edge)?
        .iter()
        .filter(|point_name| {
            definition
                .points
                .get(*point_name)
                .is_some_and(|point| point.roles.iter().any(|candidate| candidate == role))
        })
        .count();
    Ok(role_point_count >= 2)
}

fn boundary_point_names(
    definition: &PatternDefinition,
    piece: &Piece,
) -> KernelResult<Vec<String>> {
    let mut names = Vec::new();
    for boundary_edge in &piece.boundary {
        names.extend(edge_point_names(definition, &boundary_edge.edge)?);
    }
    names.sort();
    names.dedup();
    Ok(names)
}

fn mean_role_position(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    point_names: &[String],
    role: &str,
) -> Option<Vec2> {
    let mut sum = Vec2::default();
    let mut count = 0.0;
    for name in point_names {
        let has_role = definition
            .points
            .get(name)
            .is_some_and(|point| point.roles.iter().any(|candidate| candidate == role));
        if has_role {
            if let Some(position) = evaluation.points.get(name) {
                sum = crate::geometry::add(sum, *position);
                count += 1.0;
            }
        }
    }
    (count > 0.0).then(|| scale(sum, 1.0 / count))
}

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        Some((values[middle - 1] + values[middle]) / 2.0)
    } else {
        Some(values[middle])
    }
}

fn garment_waist_y(definition: &PatternDefinition, evaluation: &Evaluation) -> f64 {
    let mut values = definition
        .points
        .iter()
        .filter(|(_, point)| point.roles.iter().any(|role| role == "waistline"))
        .filter_map(|(name, _)| evaluation.points.get(name).map(|position| position.y))
        .collect::<Vec<_>>();
    median(&mut values).unwrap_or(0.0)
}

fn append_path(polyline: &mut Vec<Vec2>, path: Vec<Vec2>) {
    for point in path {
        if polyline
            .last()
            .is_none_or(|last| dist(*last, point) > EPSILON)
        {
            polyline.push(point);
        }
    }
}

fn polyline_length(polyline: &[Vec2]) -> f64 {
    polyline.windows(2).map(|pair| dist(pair[0], pair[1])).sum()
}

pub fn sample_polyline(polyline: &[Vec2], samples: usize) -> KernelResult<Vec<Vec2>> {
    if samples < 2 {
        return Err(KernelError::validation(
            "Polyline sampling requires at least two samples",
        ));
    }
    if polyline.len() < 2 {
        return Err(KernelError::validation(
            "Cannot sample a polyline with fewer than two points",
        ));
    }
    let total = polyline_length(polyline);
    if total <= EPSILON {
        return Err(KernelError::validation("Cannot sample a zero-length seam"));
    }
    let mut result = Vec::with_capacity(samples);
    let mut segment_index = 0usize;
    let mut segment_start_distance = 0.0;
    for sample in 0..samples {
        let target = total * sample as f64 / (samples - 1) as f64;
        while segment_index + 1 < polyline.len() - 1 {
            let segment_length = dist(polyline[segment_index], polyline[segment_index + 1]);
            if segment_start_distance + segment_length >= target {
                break;
            }
            segment_start_distance += segment_length;
            segment_index += 1;
        }
        let a = polyline[segment_index];
        let b = polyline[segment_index + 1];
        let segment_length = dist(a, b);
        let t = if segment_length <= EPSILON {
            0.0
        } else {
            ((target - segment_start_distance) / segment_length).clamp(0.0, 1.0)
        };
        result.push(crate::geometry::lerp(a, b, t));
    }
    Ok(result)
}

impl PieceAssembly {
    /// Width of one half-piece from its centre line to the inferred side seam.
    /// Neck and armscye cutouts deliberately do not narrow this model: the
    /// width profile follows the side seam itself and is clamped beyond its
    /// vertical endpoints, which is the fast geometric projection assumption.
    pub fn raw_width_at_y(&self, y_mm: f64) -> f64 {
        if let Some(span) = self.seam_spans.iter().find(|span| span.role == "side-seam") {
            let mut samples = span
                .flat_polyline
                .iter()
                .map(|point| {
                    (
                        point.y,
                        dot(sub(*point, self.centre_point), self.horizontal_axis).max(0.0),
                    )
                })
                .collect::<Vec<_>>();
            samples.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let Some(first) = samples.first() {
                if y_mm <= first.0 {
                    return first.1.max(1.0);
                }
            }
            if let Some(last) = samples.last() {
                if y_mm >= last.0 {
                    return last.1.max(1.0);
                }
            }
            let mut width = None;
            for pair in samples.windows(2) {
                let (y0, u0) = pair[0];
                let (y1, u1) = pair[1];
                if y_mm >= y0 && y_mm <= y1 {
                    let t = if (y1 - y0).abs() <= EPSILON {
                        0.0
                    } else {
                        (y_mm - y0) / (y1 - y0)
                    };
                    width = Some(width.unwrap_or(0.0f64).max(u0 + (u1 - u0) * t));
                }
            }
            if let Some(width) = width {
                return width.max(1.0);
            }
        }
        for offset in [0.0, 0.5, 1.0, 2.0, 5.0, 10.0] {
            let candidates = if offset == 0.0 {
                vec![y_mm]
            } else {
                vec![y_mm + offset, y_mm - offset]
            };
            for candidate in candidates {
                if let Some(width) = self.scanline_width(candidate) {
                    return width;
                }
            }
        }
        self.uv_polygon
            .iter()
            .map(|point| point.x)
            .fold(0.0, f64::max)
            .max(1.0)
    }

    fn scanline_width(&self, y_mm: f64) -> Option<f64> {
        let mut intersections = Vec::new();
        for index in 0..self.uv_polygon.len() {
            let a = self.uv_polygon[index];
            let b = self.uv_polygon[(index + 1) % self.uv_polygon.len()];
            if (a.y - b.y).abs() <= EPSILON {
                continue;
            }
            let crosses = (a.y <= y_mm && b.y > y_mm) || (b.y <= y_mm && a.y > y_mm);
            if crosses {
                let t = (y_mm - a.y) / (b.y - a.y);
                intersections.push(a.x + (b.x - a.x) * t);
            }
        }
        if intersections.len() < 2 {
            return None;
        }
        intersections.sort_by(f64::total_cmp);
        intersections.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        let maximum = intersections
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        maximum.is_finite().then(|| maximum.max(1.0))
    }

    pub fn dart_intake_at_y(&self, y_mm: f64) -> f64 {
        self.dart_intakes
            .iter()
            .filter_map(|dart| dart.span_at_y(y_mm))
            .map(|(_, _, width)| width)
            .sum()
    }

    pub fn sewn_width_at_y(&self, y_mm: f64) -> f64 {
        let raw = self.raw_width_at_y(y_mm);
        (raw - self.dart_intake_at_y(y_mm)).max(raw * 0.35).max(1.0)
    }

    /// Maps a flat crosswise coordinate into the sewn coordinate model. Dart
    /// intake is removed at the dart's actual crosswise location rather than
    /// smeared proportionally across the piece. Fabric inside the intake
    /// interval compresses to a numerical width of at most 0.001 mm near its
    /// inner root; fabric outside it shifts in by the intake width. The small
    /// compression keeps the rectangular preview mesh non-degenerate while
    /// remaining visually equivalent to a closed dart at millimetre scale.
    pub fn sewn_u_at(&self, u_mm: f64, y_mm: f64) -> f64 {
        let u_mm = u_mm.max(0.0);
        let mut spans = self
            .dart_intakes
            .iter()
            .filter_map(|dart| dart.span_at_y(y_mm))
            .collect::<Vec<_>>();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));

        let sewn_width = self.sewn_width_at_y(y_mm);
        let mut removed_before = 0.0;
        for (inner, outer, width) in spans {
            if u_mm > inner && u_mm < outer {
                let closed_u = inner - removed_before;
                let position = (u_mm - inner) / width;
                let numerical_width = width.min(0.001);
                return (closed_u + position * numerical_width).clamp(0.0, sewn_width);
            }
            if u_mm >= outer {
                removed_before += width;
            }
        }
        (u_mm - removed_before).clamp(0.0, sewn_width)
    }
}

fn extract_darts(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    u_of: &dyn Fn(Vec2) -> f64,
) -> KernelResult<Vec<DartIntake>> {
    // Intake legs are authored as independent segment references. Their stored
    // direction is not reliable metadata: canonical waist darts point root -> tip,
    // while one leg of the bodice shoulder dart is oriented tip -> root so the
    // piece boundary can be written as a continuous chain. Connectivity is the
    // stable information, so pair the two legs that share an endpoint and treat
    // that endpoint as the tip.
    let mut by_endpoint = BTreeMap::<String, Vec<String>>::new();
    for segment_name in &piece.dart_intakes {
        let segment =
            definition
                .segments
                .get(segment_name)
                .ok_or_else(|| KernelError::UnknownEntity {
                    name: segment_name.clone(),
                })?;
        if segment.from == segment.to {
            return Err(KernelError::validation(format!(
                "Dart intake segment \"{segment_name}\" has identical endpoints"
            )));
        }
        let (Some(from_pos), Some(to_pos)) = (
            evaluation.points.get(&segment.from),
            evaluation.points.get(&segment.to),
        ) else {
            return Err(KernelError::validation(format!(
                "Dart intake segment \"{segment_name}\" references an unevaluated point"
            )));
        };
        if dist(*from_pos, *to_pos) <= EPSILON {
            return Err(KernelError::validation(format!(
                "Dart intake segment \"{segment_name}\" is zero length"
            )));
        }
        for (endpoint, other) in [(&segment.from, &segment.to), (&segment.to, &segment.from)] {
            let connected = by_endpoint.entry(endpoint.clone()).or_default();
            if !connected.contains(other) {
                connected.push(other.clone());
            }
        }
    }

    if !piece.dart_intakes.len().is_multiple_of(2) {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" has an odd number of dart intake legs",
            piece.id
        )));
    }
    for (endpoint, connected) in &by_endpoint {
        if connected.len() > 2 {
            return Err(KernelError::validation(format!(
                "Dart intake endpoint \"{endpoint}\" is shared ambiguously by more than two legs"
            )));
        }
    }

    let tips = by_endpoint
        .iter()
        .filter(|(_, connected)| connected.len() == 2)
        .collect::<Vec<_>>();
    if !piece.dart_intakes.is_empty() && tips.len() * 2 != piece.dart_intakes.len() {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" has unpaired or conflicting dart intake legs",
            piece.id
        )));
    }

    let mut darts = Vec::new();
    for (tip, roots) in tips {
        let root_a = roots[0].clone();
        let root_b = roots[1].clone();
        let (Some(root_a_pos), Some(root_b_pos), Some(tip_pos)) = (
            evaluation.points.get(&root_a),
            evaluation.points.get(&root_b),
            evaluation.points.get(tip),
        ) else {
            return Err(KernelError::validation(format!(
                "Dart intake tip \"{tip}\" references an unevaluated point"
            )));
        };
        if !root_a_pos.x.is_finite()
            || !root_a_pos.y.is_finite()
            || !root_b_pos.x.is_finite()
            || !root_b_pos.y.is_finite()
            || !tip_pos.x.is_finite()
            || !tip_pos.y.is_finite()
        {
            return Err(KernelError::validation(format!(
                "Dart intake tip \"{tip}\" has non-finite geometry"
            )));
        }
        let root_a_u = u_of(*root_a_pos);
        let root_b_u = u_of(*root_b_pos);
        let (inner_root_u_mm, outer_root_u_mm) = if root_a_u <= root_b_u {
            (root_a_u, root_b_u)
        } else {
            (root_b_u, root_a_u)
        };
        let width_mm = outer_root_u_mm - inner_root_u_mm;
        if !width_mm.is_finite() || width_mm <= EPSILON {
            return Err(KernelError::validation(format!(
                "Dart intake tip \"{tip}\" has no positive crosswise width"
            )));
        }
        let root_y_mm = (root_a_pos.y + root_b_pos.y) / 2.0;
        if (tip_pos.y - root_y_mm).abs() <= EPSILON {
            return Err(KernelError::validation(format!(
                "Dart intake tip \"{tip}\" has no vertical extent"
            )));
        }
        let segment_for_root = |root: &str| -> KernelResult<String> {
            let matching = piece
                .dart_intakes
                .iter()
                .filter(|segment_name| {
                    definition
                        .segments
                        .get(*segment_name)
                        .is_some_and(|segment| {
                            (segment.from == *tip && segment.to == root)
                                || (segment.to == *tip && segment.from == root)
                        })
                })
                .collect::<Vec<_>>();
            if matching.len() != 1 {
                return Err(KernelError::validation(format!(
                    "Dart intake tip \"{tip}\" and root \"{root}\" require exactly one connecting leg"
                )));
            }
            Ok((*matching[0]).clone())
        };
        let root_a_segment = segment_for_root(&root_a)?;
        let root_b_segment = segment_for_root(&root_b)?;
        darts.push(DartIntake {
            tip_point: tip.clone(),
            root_a_point: root_a.clone(),
            root_b_point: root_b.clone(),
            root_a_segment,
            root_b_segment,
            fold_segment: String::new(),
            fold_midpoint: String::new(),
            fold_midpoint_u_mm: 0.0,
            fold_midpoint_error_mm: 0.0,
            width_mm,
            root_y_mm,
            tip_y_mm: tip_pos.y,
            inner_root_u_mm,
            outer_root_u_mm,
            tip_u_mm: u_of(*tip_pos),
        });
    }

    struct ParsedFold {
        segment_name: String,
        from: String,
        to: String,
        from_pos: Vec2,
        to_pos: Vec2,
    }

    let mut folds = Vec::new();
    for segment_name in &piece.dart_folds {
        let segment =
            definition
                .segments
                .get(segment_name)
                .ok_or_else(|| KernelError::UnknownEntity {
                    name: segment_name.clone(),
                })?;
        if segment.from == segment.to {
            return Err(KernelError::validation(format!(
                "Dart fold segment \"{segment_name}\" has identical endpoints"
            )));
        }
        let (Some(from_pos), Some(to_pos)) = (
            evaluation.points.get(&segment.from),
            evaluation.points.get(&segment.to),
        ) else {
            return Err(KernelError::validation(format!(
                "Dart fold segment \"{segment_name}\" references an unevaluated point"
            )));
        };
        if dist(*from_pos, *to_pos) <= EPSILON {
            return Err(KernelError::validation(format!(
                "Dart fold segment \"{segment_name}\" is zero length"
            )));
        }
        if !from_pos.x.is_finite()
            || !from_pos.y.is_finite()
            || !to_pos.x.is_finite()
            || !to_pos.y.is_finite()
        {
            return Err(KernelError::validation(format!(
                "Dart fold segment \"{segment_name}\" has non-finite geometry"
            )));
        }
        folds.push(ParsedFold {
            segment_name: segment_name.clone(),
            from: segment.from.clone(),
            to: segment.to.clone(),
            from_pos: *from_pos,
            to_pos: *to_pos,
        });
    }

    if folds.len() != darts.len() {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" has {} dart intake closures but {} dart folds",
            piece.id,
            darts.len(),
            folds.len()
        )));
    }

    let mut used_folds = vec![false; folds.len()];
    for dart in &mut darts {
        let matching = folds
            .iter()
            .enumerate()
            .filter(|(_, fold)| (fold.from == dart.tip_point) != (fold.to == dart.tip_point))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if matching.len() != 1 {
            return Err(KernelError::validation(format!(
                "Dart intake tip \"{}\" requires exactly one connected dart fold",
                dart.tip_point
            )));
        }
        let fold_index = matching[0];
        used_folds[fold_index] = true;
        let fold = &folds[fold_index];
        let (fold_midpoint, fold_pos) = if fold.from == dart.tip_point {
            (&fold.to, fold.to_pos)
        } else {
            (&fold.from, fold.from_pos)
        };
        let fold_midpoint_u_mm = u_of(fold_pos);
        let midpoint_u = (dart.inner_root_u_mm + dart.outer_root_u_mm) / 2.0;
        let fold_midpoint_error_mm = (fold_midpoint_u_mm - midpoint_u).abs();
        let midpoint_tolerance_mm = (dart.width_mm * 0.1).max(2.0);
        if fold_midpoint_error_mm > midpoint_tolerance_mm {
            return Err(KernelError::validation(format!(
                "Dart fold segment \"{}\" does not terminate near the intake midpoint",
                fold.segment_name
            )));
        }
        dart.fold_segment = fold.segment_name.clone();
        dart.fold_midpoint = fold_midpoint.clone();
        dart.fold_midpoint_u_mm = fold_midpoint_u_mm;
        dart.fold_midpoint_error_mm = fold_midpoint_error_mm;
    }
    if used_folds.iter().any(|used| !used) {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" has unpaired dart folds",
            piece.id
        )));
    }

    for (index, dart) in darts.iter().enumerate() {
        for other in darts.iter().skip(index + 1) {
            let dart_min_y = dart.root_y_mm.min(dart.tip_y_mm);
            let dart_max_y = dart.root_y_mm.max(dart.tip_y_mm);
            let other_min_y = other.root_y_mm.min(other.tip_y_mm);
            let other_max_y = other.root_y_mm.max(other.tip_y_mm);
            let vertical_overlap = dart_max_y.min(other_max_y) - dart_min_y.max(other_min_y);
            let horizontal_overlap = dart.outer_root_u_mm.min(other.outer_root_u_mm)
                - dart.inner_root_u_mm.max(other.inner_root_u_mm);
            if vertical_overlap > EPSILON && horizontal_overlap > EPSILON {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" has overlapping dart intake regions",
                    piece.id
                )));
            }
        }
    }
    Ok(darts)
}

/// Group role-carrying boundary edge indices into circularly contiguous
/// runs. The piece boundary is a loop, so a run may wrap across the end of
/// the boundary array; each run is rotated to start at the edge that no
/// other run edge precedes, which is the geometrically correct
/// concatenation order. Runs are returned ordered by their lowest boundary
/// index for deterministic output. A piece may carry several disjoint spans
/// of one role (the sleeve underarm edges are the motivating case).
fn contiguous_edge_runs(edge_count: usize, mut indices: Vec<usize>) -> Vec<Vec<usize>> {
    if indices.is_empty() {
        return Vec::new();
    }
    indices.sort_unstable();
    indices.dedup();
    if indices.len() == edge_count {
        return vec![indices];
    }
    let index_set = indices
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    // A run starts at an index whose circular predecessor is not in the set.
    let mut runs = Vec::new();
    for &index in &indices {
        let predecessor = (index + edge_count - 1) % edge_count;
        if !index_set.contains(&predecessor) {
            let mut run = vec![index];
            let mut cursor = (index + 1) % edge_count;
            while index_set.contains(&cursor) {
                run.push(cursor);
                cursor = (cursor + 1) % edge_count;
            }
            runs.push(run);
        }
    }
    runs
}

fn extract_seam_spans(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    spec: &SeamRoleSpec,
    u_of: &dyn Fn(Vec2) -> f64,
) -> KernelResult<Vec<SeamSpan>> {
    let mut role_edges = Vec::new();
    for (index, boundary_edge) in piece.boundary.iter().enumerate() {
        if edge_has_role(definition, &boundary_edge.edge, spec.role)? {
            role_edges.push(index);
        }
    }
    let mut spans = Vec::new();
    for run in contiguous_edge_runs(piece.boundary.len(), role_edges) {
        let mut polyline = Vec::new();
        for index in &run {
            let path = resolve_edge_path(definition, evaluation, &piece.boundary[*index].edge, 16)?;
            append_path(&mut polyline, path.polyline);
        }
        if polyline.len() < 2 {
            continue;
        }
        let reverse = match spec.orientation {
            SeamOrientation::IncreasingY => polyline[0].y > polyline[polyline.len() - 1].y,
            SeamOrientation::IncreasingU => u_of(polyline[0]) > u_of(polyline[polyline.len() - 1]),
        };
        if reverse {
            polyline.reverse();
        }
        let uv_polyline = polyline
            .iter()
            .map(|point| Vec2::new(u_of(*point), point.y))
            .collect();
        spans.push(SeamSpan {
            role: spec.role.to_string(),
            orientation: spec.orientation,
            edge_indices: run,
            flat_polyline: polyline,
            uv_polyline,
        });
    }
    Ok(spans)
}

/// Piece frame for attached components: the grainline is the structural
/// centre axis, so the frame centre is its midpoint and the crosswise axis
/// is perpendicular to it. Deterministic for unrotated op-drafted pieces.
fn component_frame(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> KernelResult<(Vec2, Vec2)> {
    let grainline = piece.grainline.as_ref().ok_or_else(|| {
        KernelError::validation(format!(
            "Component piece \"{}\" has no grainline for assembly framing",
            piece.id
        ))
    })?;
    let from = evaluation
        .points
        .get(&grainline.from)
        .copied()
        .ok_or_else(|| {
            KernelError::validation(format!(
                "Component piece \"{}\" grainline from-point is not evaluated",
                piece.id
            ))
        })?;
    let to = evaluation
        .points
        .get(&grainline.to)
        .copied()
        .ok_or_else(|| {
            KernelError::validation(format!(
                "Component piece \"{}\" grainline to-point is not evaluated",
                piece.id
            ))
        })?;
    let center = crate::geometry::scale(crate::geometry::add(from, to), 0.5);
    let direction = sub(to, from);
    // Crosswise axis perpendicular to the grainline, deterministic sign.
    let axis = Vec2::new(-direction.y, direction.x);
    let axis = if crate::geometry::len(axis) > EPSILON {
        crate::geometry::scale(axis, 1.0 / crate::geometry::len(axis))
    } else {
        Vec2::new(1.0, 0.0)
    };
    let _ = definition;
    Ok((center, axis))
}

#[allow(clippy::too_many_arguments)]
fn build_piece_assembly(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    region: PieceRegion,
    center: Vec2,
    axis: Vec2,
    u_of: &dyn Fn(Vec2) -> f64,
    waist_y_mm: f64,
) -> KernelResult<PieceAssembly> {
    let polygon = piece_boundary_polygon(definition, evaluation, piece)?;
    let uv_polygon = polygon
        .iter()
        .map(|position| Vec2::new(u_of(*position), position.y))
        .collect::<Vec<_>>();
    let mut y_values = uv_polygon.iter().map(|point| point.y).collect::<Vec<_>>();
    y_values.sort_by(f64::total_cmp);
    let min_y_mm = y_values.first().copied().unwrap_or(0.0);
    let max_y_mm = y_values.last().copied().unwrap_or(min_y_mm);
    let dart_intakes = extract_darts(definition, evaluation, piece, u_of)?;
    let mut has_armscye = false;
    for boundary_edge in &piece.boundary {
        if edge_has_role(definition, &boundary_edge.edge, "armscye")? {
            has_armscye = true;
            break;
        }
    }
    let mut seam_spans = Vec::new();
    for spec in SEAM_ROLES {
        seam_spans.extend(extract_seam_spans(
            definition, evaluation, piece, spec, u_of,
        )?);
    }
    Ok(PieceAssembly {
        piece_id: piece.id.clone(),
        piece_name: piece.name.clone(),
        region,
        centre_point: center,
        horizontal_axis: axis,
        polygon,
        uv_polygon,
        waist_y_mm,
        min_y_mm,
        max_y_mm,
        seam_spans,
        dart_intakes,
        has_armscye,
    })
}

pub fn assemble_garment(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
) -> KernelResult<GarmentAssembly> {
    let waist_y_mm = garment_waist_y(definition, evaluation);
    let mut pieces = Vec::new();
    for piece in &definition.pieces {
        let point_names = boundary_point_names(definition, piece)?;
        let center_role = if point_names.iter().any(|name| {
            definition.points[name]
                .roles
                .iter()
                .any(|role| role == "centre-back")
        }) {
            "centre-back"
        } else if point_names.iter().any(|name| {
            definition.points[name]
                .roles
                .iter()
                .any(|role| role == "centre-front")
        }) {
            "centre-front"
        } else {
            // Attached component pieces participate through their authored
            // attachment structure rather than canonical centre roles. The
            // sleeve is the v1 component: it is detected by its sleeve role
            // and framed by its grainline, which is the structural centre
            // axis a centre role provides for canonical pieces.
            let is_component = point_names.iter().any(|name| {
                definition.points[name]
                    .roles
                    .iter()
                    .any(|role| role == "sleeve")
            });
            if !is_component {
                continue;
            }
            let (center, axis) = component_frame(definition, evaluation, piece)?;
            let u_of = |position: Vec2| dot(sub(position, center), axis);
            pieces.push(build_piece_assembly(
                definition,
                evaluation,
                piece,
                PieceRegion::Component,
                center,
                axis,
                &u_of,
                waist_y_mm,
            )?);
            continue;
        };
        let region = if center_role == "centre-back" {
            PieceRegion::Back
        } else {
            PieceRegion::Front
        };
        let center = mean_role_position(definition, evaluation, &point_names, center_role)
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Piece \"{}\" has no evaluated {center_role} boundary point",
                    piece.id
                ))
            })?;
        let side = mean_role_position(definition, evaluation, &point_names, "side-seam")
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Piece \"{}\" has no evaluated side-seam boundary point",
                    piece.id
                ))
            })?;
        // Canonical blocks are drafted unrotated with centre lines vertical. The
        // prototype therefore uses the horizontal sign from centre to side rather
        // than the centroid-to-centroid vector, whose vertical component depends
        // on how many construction points happen to carry each role.
        let axis = if side.x >= center.x {
            Vec2::new(1.0, 0.0)
        } else {
            Vec2::new(-1.0, 0.0)
        };
        let u_of = |position: Vec2| dot(sub(position, center), axis);
        pieces.push(build_piece_assembly(
            definition, evaluation, piece, region, center, axis, &u_of, waist_y_mm,
        )?);
    }

    let back_count = pieces
        .iter()
        .filter(|piece| piece.region == PieceRegion::Back)
        .count();
    let front_count = pieces
        .iter()
        .filter(|piece| piece.region == PieceRegion::Front)
        .count();
    if back_count > 1 || front_count > 1 {
        return Err(KernelError::validation(
            "Preview assembly is ambiguous: multiple pieces carry centre-back or centre-front roles",
        ));
    }
    let back_index = pieces
        .iter()
        .position(|piece| piece.region == PieceRegion::Back)
        .ok_or_else(|| KernelError::validation("No back piece with centre-back role found"))?;
    let front_index = pieces
        .iter()
        .position(|piece| piece.region == PieceRegion::Front)
        .ok_or_else(|| KernelError::validation("No front piece with centre-front role found"))?;
    let requires_shoulder = pieces.iter().any(|piece| {
        piece.has_armscye || piece.seam_spans.iter().any(|span| span.role == "shoulder")
    });
    if requires_shoulder {
        for index in [back_index, front_index] {
            let piece = &pieces[index];
            if !piece.seam_spans.iter().any(|span| span.role == "shoulder") {
                return Err(KernelError::validation(format!(
                    "Torso piece \"{}\" is missing a usable shoulder seam role",
                    piece.piece_id
                )));
            }
        }
    }
    Ok(GarmentAssembly {
        pieces,
        back_index,
        front_index,
        waist_y_mm,
    })
}

pub fn point_in_uv_polygon(point: Vec2, polygon: &[Vec2]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        let ab = sub(b, a);
        let ap = sub(point, a);
        let length_squared = dot(ab, ab);
        if length_squared > EPSILON {
            let t = (dot(ap, ab) / length_squared).clamp(0.0, 1.0);
            let closest = crate::geometry::add(a, scale(ab, t));
            if dist(point, closest) < 0.01 {
                return true;
            }
        }
    }
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[j];
        let intersects = (a.y > point.y) != (b.y > point.y)
            && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x;
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside || len(sub(point, polygon[0])) < EPSILON
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_polyline_by_arc_length() {
        let polyline = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 100.0),
        ];
        let samples = sample_polyline(&polyline, 5).unwrap();
        assert_eq!(samples.len(), 5);
        assert!(dist(samples[0], Vec2::new(0.0, 0.0)) < 1e-9);
        assert!(dist(samples[2], Vec2::new(100.0, 0.0)) < 1e-9);
        assert!(dist(samples[4], Vec2::new(100.0, 100.0)) < 1e-9);
    }

    #[test]
    fn point_in_polygon_includes_boundary() {
        let polygon = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(100.0, 0.0),
            Vec2::new(100.0, 100.0),
            Vec2::new(0.0, 100.0),
        ];
        assert!(point_in_uv_polygon(Vec2::new(50.0, 50.0), &polygon));
        assert!(point_in_uv_polygon(Vec2::new(0.0, 50.0), &polygon));
        assert!(!point_in_uv_polygon(Vec2::new(101.0, 50.0), &polygon));
    }
}
