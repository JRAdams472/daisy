use crate::error::{KernelError, KernelResult};
use crate::evaluate::Evaluation;
use crate::geometry::{dist, dot, len, scale, sub, Vec2, EPSILON};
use crate::pieces::{piece_boundary_polygon, resolve_edge_path};
use pattern_schema::{EdgeRef, PatternDefinition, Piece};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PieceRegion {
    Back,
    Front,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeamKind {
    SideSeam,
    Shoulder,
}

impl SeamKind {
    pub fn role(self) -> &'static str {
        match self {
            Self::SideSeam => "side-seam",
            Self::Shoulder => "shoulder",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeamSpan {
    pub kind: SeamKind,
    pub edge_indices: Vec<usize>,
    pub flat_polyline: Vec<Vec2>,
    pub uv_polyline: Vec<Vec2>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DartIntake {
    pub tip_point: String,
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
        EdgeRef::Segment { segment } => {
            let segment =
                definition
                    .segments
                    .get(segment)
                    .ok_or_else(|| KernelError::UnknownEntity {
                        name: segment.clone(),
                    })?;
            Ok(vec![segment.from.clone(), segment.to.clone()])
        }
        EdgeRef::Curve { curve } => {
            let curve = definition
                .curves
                .get(curve)
                .ok_or_else(|| KernelError::UnknownEntity {
                    name: curve.clone(),
                })?;
            Ok(curve.through.clone())
        }
        EdgeRef::InlinePoints { points, .. } => Ok(points.clone()),
    }
}

fn edge_has_role(definition: &PatternDefinition, edge: &EdgeRef, role: &str) -> KernelResult<bool> {
    let entity_has_role = match edge {
        EdgeRef::Segment { segment } => definition
            .segments
            .get(segment)
            .is_some_and(|segment| segment.roles.iter().any(|candidate| candidate == role)),
        EdgeRef::Curve { curve } => definition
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
    if values.len() % 2 == 0 {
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
    /// vertical endpoints, which is the projection assumption the spike tests.
    pub fn raw_width_at_y(&self, y_mm: f64) -> f64 {
        if let Some(span) = self
            .seam_spans
            .iter()
            .find(|span| span.kind == SeamKind::SideSeam)
        {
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
    /// interval collapses towards its inner root; fabric outside it shifts in
    /// by the intake width. This is the projection approximation of closing a
    /// dart, and it matters most for darts that intersect a seam boundary
    /// such as the bodice shoulder dart.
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
                return (inner - removed_before).clamp(0.0, sewn_width);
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
) -> Vec<DartIntake> {
    // Intake legs are authored as independent segment references. Their stored
    // direction is not reliable metadata: canonical waist darts point root -> tip,
    // while one leg of the bodice shoulder dart is oriented tip -> root so the
    // piece boundary can be written as a continuous chain. Connectivity is the
    // stable information, so pair the two legs that share an endpoint and treat
    // that endpoint as the tip.
    let mut by_endpoint = BTreeMap::<String, Vec<String>>::new();
    for segment_name in &piece.dart_intakes {
        if let Some(segment) = definition.segments.get(segment_name) {
            if segment.from == segment.to {
                continue;
            }
            by_endpoint
                .entry(segment.from.clone())
                .or_default()
                .push(segment.to.clone());
            by_endpoint
                .entry(segment.to.clone())
                .or_default()
                .push(segment.from.clone());
        }
    }

    let mut darts = Vec::new();
    for (tip, roots) in by_endpoint {
        if roots.len() != 2 {
            continue;
        }
        let root_a = roots[0].clone();
        let root_b = roots[1].clone();
        let (Some(root_a_pos), Some(root_b_pos), Some(tip_pos)) = (
            evaluation.points.get(&root_a),
            evaluation.points.get(&root_b),
            evaluation.points.get(&tip),
        ) else {
            continue;
        };
        let root_a_u = u_of(*root_a_pos);
        let root_b_u = u_of(*root_b_pos);
        let (inner_root_u_mm, outer_root_u_mm) = if root_a_u <= root_b_u {
            (root_a_u, root_b_u)
        } else {
            (root_b_u, root_a_u)
        };
        darts.push(DartIntake {
            tip_point: tip,
            width_mm: outer_root_u_mm - inner_root_u_mm,
            root_y_mm: (root_a_pos.y + root_b_pos.y) / 2.0,
            tip_y_mm: tip_pos.y,
            inner_root_u_mm,
            outer_root_u_mm,
            tip_u_mm: u_of(*tip_pos),
        });
    }
    darts
}

fn extract_seam_spans(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    kind: SeamKind,
    u_of: &dyn Fn(Vec2) -> f64,
) -> KernelResult<Option<SeamSpan>> {
    let mut edge_indices = Vec::new();
    let mut polyline = Vec::new();
    for (index, boundary_edge) in piece.boundary.iter().enumerate() {
        if edge_has_role(definition, &boundary_edge.edge, kind.role())? {
            let path = resolve_edge_path(definition, evaluation, &boundary_edge.edge, 16)?;
            append_path(&mut polyline, path.polyline);
            edge_indices.push(index);
        }
    }
    if polyline.len() < 2 {
        return Ok(None);
    }
    let reverse = match kind {
        SeamKind::SideSeam => polyline[0].y > polyline[polyline.len() - 1].y,
        SeamKind::Shoulder => u_of(polyline[0]) > u_of(polyline[polyline.len() - 1]),
    };
    if reverse {
        polyline.reverse();
    }
    let uv_polyline = polyline
        .iter()
        .map(|point| Vec2::new(u_of(*point), point.y))
        .collect();
    Ok(Some(SeamSpan {
        kind,
        edge_indices,
        flat_polyline: polyline,
        uv_polyline,
    }))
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
        let polygon = piece_boundary_polygon(definition, evaluation, piece)?;
        let uv_polygon = polygon
            .iter()
            .map(|position| Vec2::new(u_of(*position), position.y))
            .collect::<Vec<_>>();
        let mut y_values = uv_polygon.iter().map(|point| point.y).collect::<Vec<_>>();
        y_values.sort_by(f64::total_cmp);
        let min_y_mm = y_values.first().copied().unwrap_or(0.0);
        let max_y_mm = y_values.last().copied().unwrap_or(min_y_mm);
        let dart_intakes = extract_darts(definition, evaluation, piece, &u_of);
        let mut seam_spans = Vec::new();
        for kind in [SeamKind::SideSeam, SeamKind::Shoulder] {
            if let Some(span) = extract_seam_spans(definition, evaluation, piece, kind, &u_of)? {
                seam_spans.push(span);
            }
        }
        pieces.push(PieceAssembly {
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
        });
    }

    let back_index = pieces
        .iter()
        .position(|piece| piece.region == PieceRegion::Back)
        .ok_or_else(|| KernelError::validation("No back piece with centre-back role found"))?;
    let front_index = pieces
        .iter()
        .position(|piece| piece.region == PieceRegion::Front)
        .ok_or_else(|| KernelError::validation("No front piece with centre-front role found"))?;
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
