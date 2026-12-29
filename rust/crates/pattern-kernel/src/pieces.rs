use crate::error::{KernelError, KernelResult};
use crate::evaluate::Evaluation;
use crate::geometry::{
    add, catmull_rom_to_cubics, cubic_derivative, dist, dot, eval_cubic, len, normalize,
    offset_cubic, perp, point_in_polygon, polygon_centroid, scale, signed_area, sub, Cubic, Vec2,
    EPSILON,
};
use pattern_schema::{EdgeRef, PatternDefinition, Piece};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SegmentGeometry {
    pub a: Vec2,
    pub b: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SeamAllowanceBoundary {
    pub segments: Vec<SegmentGeometry>,
    pub curves: Vec<Cubic>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EdgePath {
    pub is_curve: bool,
    pub polyline: Vec<Vec2>,
    pub cubics: Vec<Cubic>,
    pub start: Vec2,
    pub end: Vec2,
    pub start_tangent: Vec2,
    pub end_tangent: Vec2,
    pub point_names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BoundaryPointFrame {
    pub pos: Vec2,
    pub tangent: Vec2,
    pub inward: Vec2,
}

fn point_pos<'a>(evaluation: &'a Evaluation, name: &str) -> KernelResult<&'a Vec2> {
    evaluation
        .points
        .get(name)
        .ok_or_else(|| KernelError::UnknownPoint {
            name: name.to_string(),
        })
}

fn edge_geometry(
    definition: &PatternDefinition,
    edge: &EdgeRef,
) -> KernelResult<(bool, Vec<String>, f64)> {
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
            Ok((false, points, 1.0))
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
                    "Curve edges require at least two points",
                ));
            }
            let mut through = curve.through.clone();
            if matches!(reverse, Some(true)) {
                through.reverse();
            }
            Ok((true, through, curve.tension))
        }
        EdgeRef::InlinePoints {
            points, tension, ..
        } => {
            if points.len() < 2 {
                return Err(KernelError::validation(
                    "Inline piece boundary spans require at least two points",
                ));
            }
            for point in points {
                if !definition.points.contains_key(point) {
                    return Err(KernelError::UnknownPoint {
                        name: point.clone(),
                    });
                }
            }
            if points.len() == 2 && tension.is_none() {
                Ok((false, points.clone(), 1.0))
            } else {
                Ok((true, points.clone(), tension.unwrap_or(1.0)))
            }
        }
    }
}

pub fn resolve_edge_path(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    edge: &EdgeRef,
    curve_steps: usize,
) -> KernelResult<EdgePath> {
    if curve_steps == 0 {
        return Err(KernelError::validation(
            "resolve_edge_path requires curve_steps > 0",
        ));
    }
    let (is_curve, point_names, tension) = edge_geometry(definition, edge)?;
    if !is_curve {
        let a = *point_pos(evaluation, &point_names[0])?;
        let b = *point_pos(evaluation, &point_names[1])?;
        let tangent = normalize(sub(b, a))?;
        return Ok(EdgePath {
            is_curve,
            polyline: vec![a, b],
            cubics: Vec::new(),
            start: a,
            end: b,
            start_tangent: tangent,
            end_tangent: tangent,
            point_names,
        });
    }

    let through = point_names
        .iter()
        .map(|name| point_pos(evaluation, name).copied())
        .collect::<KernelResult<Vec<_>>>()?;
    let cubics = catmull_rom_to_cubics(&through, tension)?;
    let mut polyline = vec![cubics[0].p0];
    for cubic in &cubics {
        for i in 1..=curve_steps {
            polyline.push(eval_cubic(*cubic, i as f64 / curve_steps as f64));
        }
    }
    Ok(EdgePath {
        is_curve,
        start: polyline[0],
        end: polyline[polyline.len() - 1],
        start_tangent: normalize(cubic_derivative(cubics[0], 0.0))?,
        end_tangent: normalize(cubic_derivative(cubics[cubics.len() - 1], 1.0))?,
        polyline,
        cubics,
        point_names,
    })
}

pub fn piece_boundary_polygon(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> KernelResult<Vec<Vec2>> {
    let mut polygon = Vec::new();
    for boundary_edge in &piece.boundary {
        let path = resolve_edge_path(definition, evaluation, &boundary_edge.edge, 24)?;
        for point in path.polyline {
            if polygon
                .last()
                .is_none_or(|last: &Vec2| dist(*last, point) > EPSILON)
            {
                polygon.push(point);
            }
        }
    }
    if polygon.len() > 1 && dist(polygon[0], polygon[polygon.len() - 1]) < EPSILON {
        polygon.pop();
    }
    Ok(polygon)
}

pub fn piece_centroid(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> KernelResult<Vec2> {
    polygon_centroid(&piece_boundary_polygon(definition, evaluation, piece)?)
}

pub fn validate_piece_closure(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    tolerance_mm: f64,
) -> KernelResult<()> {
    let n = piece.boundary.len();
    if n == 0 {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" has an empty boundary",
            piece.id
        )));
    }
    for i in 0..n {
        let path = resolve_edge_path(definition, evaluation, &piece.boundary[i].edge, 24)?;
        let next = resolve_edge_path(
            definition,
            evaluation,
            &piece.boundary[(i + 1) % n].edge,
            24,
        )?;
        let gap = dist(path.end, next.start);
        if gap > tolerance_mm {
            return Err(KernelError::validation(format!(
                "Piece \"{}\" boundary is not closed: edge {i} leaves a {gap} mm gap",
                piece.id
            )));
        }
    }
    Ok(())
}

/// Classify the intersection of two closed segments for boundary
/// self-intersection validation (schema doc §8.2). Proper transversal
/// crossings are validation failures; endpoint touches and collinear
/// overlaps are permitted because dart slits legitimately produce
/// self-touching boundaries (canonical trouser-front does exactly this).
/// Strict interior parameters mean near-touches classify as touching,
/// never as crossings.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SegmentIntersection {
    None,
    Touching,
    ProperCrossing(Vec2),
}

fn classify_segment_intersection(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2) -> SegmentIntersection {
    let d1 = sub(a2, a1);
    let d2 = sub(b2, b1);
    let cross = d1.x * d2.y - d1.y * d2.x;
    let r = sub(b1, a1);
    const EPS: f64 = 1e-9;
    if cross.abs() < EPS {
        // Parallel or collinear: never a proper crossing. Collinear
        // overlap and endpoint touches are permitted slit geometry.
        return SegmentIntersection::None;
    }
    let t = (r.x * d2.y - r.y * d2.x) / cross;
    let u = (r.x * d1.y - r.y * d1.x) / cross;
    if t < -EPS || t > 1.0 + EPS || u < -EPS || u > 1.0 + EPS {
        return SegmentIntersection::None;
    }
    if t < EPS || t > 1.0 - EPS || u < EPS || u > 1.0 - EPS {
        return SegmentIntersection::Touching;
    }
    SegmentIntersection::ProperCrossing(add(a1, scale(d1, t)))
}

/// Crossings within this distance of a boundary vertex classify as
/// corner-region touching rather than proper crossings (schema doc §8.2).
/// Endpoint neighborhoods are where legitimate slit and corner structure
/// concentrates, and sub-millimetre hooks at curve corners are
/// production-irrelevant at print scale; interior crossings — the bowtie
/// class the contract rejects — happen away from vertices.
const CORNER_TOUCHING_TOLERANCE_MM: f64 = 1.0;

/// Validate that the evaluated piece boundary has no proper (transversal)
/// self-intersections. Adjacent segment pairs are exempt by construction;
/// touching and collinear overlap are permitted per schema doc §8.2.
pub fn validate_piece_boundary_simple(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> KernelResult<()> {
    let polygon = piece_boundary_polygon(definition, evaluation, piece)?;
    let n = polygon.len();
    if n < 4 {
        return Ok(());
    }
    for i in 0..n {
        for j in (i + 2)..n {
            // Skip the wraparound adjacency of the first and last segments.
            if i == 0 && j == n - 1 {
                continue;
            }
            if let SegmentIntersection::ProperCrossing(crossing) = classify_segment_intersection(
                polygon[i],
                polygon[(i + 1) % n],
                polygon[j],
                polygon[(j + 1) % n],
            ) {
                let near_vertex = polygon
                    .iter()
                    .any(|vertex| dist(*vertex, crossing) < CORNER_TOUCHING_TOLERANCE_MM);
                if !near_vertex {
                    return Err(KernelError::validation(format!(
                        "Piece \"{}\" boundary self-intersects (proper crossing between segments {i} and {j}); bowtie or figure-eight boundaries have no meaningful interior",
                        piece.id
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Validate every piece boundary in the definition against the evaluated
/// geometry (schema doc §8.2). This is the batch entry point invoked by the
/// render pipeline and by server-side submission validation: production
/// output paths fail closed on self-intersecting pieces while evaluation
/// itself stays permissive so editing tools keep their intermediate-state
/// feedback.
pub fn validate_pieces_geometric(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
) -> KernelResult<()> {
    for piece in &definition.pieces {
        validate_piece_boundary_simple(definition, evaluation, piece)?;
    }
    Ok(())
}

struct OffsetEdge {
    is_curve: bool,
    start: Vec2,
    end: Vec2,
    start_tangent: Vec2,
    end_tangent: Vec2,
    cubics: Vec<Cubic>,
    allowance_mm: f64,
}

pub fn compute_seam_allowance_boundary(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
) -> KernelResult<SeamAllowanceBoundary> {
    let n = piece.boundary.len();
    if n == 0 {
        return Ok(SeamAllowanceBoundary {
            segments: Vec::new(),
            curves: Vec::new(),
        });
    }

    let paths = piece
        .boundary
        .iter()
        .map(|boundary_edge| resolve_edge_path(definition, evaluation, &boundary_edge.edge, 24))
        .collect::<KernelResult<Vec<_>>>()?;
    // Outward determination probes the fabric side of each edge directly:
    // a small perpendicular step to either side of the edge midpoint is
    // tested against the boundary polygon, and the outside direction is
    // outward. This is correct for convex edges, deep concavities, and the
    // self-touching dart-mouth geometry of canonical pieces, where neither
    // the previous centroid heuristic nor a global winding sign is
    // universally correct; see the adversarial catalog in
    // docs/cad-modernization/seam-allowance-adversarial-catalog.md.
    // Ambiguous probes (both sides reading the same) fall back to the
    // winding-consistent direction, which is provably correct for simple
    // polygons.
    let polygon = piece_boundary_polygon(definition, evaluation, piece)?;
    let area = signed_area(&polygon);
    if area.abs() < EPSILON {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" boundary is degenerate: near-zero signed area (self-intersecting or collapsed)",
            piece.id
        )));
    }
    let winding_sign = if area >= 0.0 { -1.0 } else { 1.0 };

    let outward_sign = |path: &EdgePath| -> KernelResult<f64> {
        let mid_index = path.polyline.len() / 2;
        let mid = path.polyline[mid_index];
        let before = path.polyline[mid_index.saturating_sub(1)];
        let after = path.polyline[(mid_index + 1).min(path.polyline.len() - 1)];
        let dir = normalize(sub(after, before))?;
        let n = perp(dir);
        let probe = 0.5;
        let plus = Vec2::new(mid.x + n.x * probe, mid.y + n.y * probe);
        let minus = Vec2::new(mid.x - n.x * probe, mid.y - n.y * probe);
        match (
            point_in_polygon(plus, &polygon),
            point_in_polygon(minus, &polygon),
        ) {
            (false, true) => Ok(1.0),
            (true, false) => Ok(-1.0),
            _ => Ok(winding_sign),
        }
    };

    let mut offsets = Vec::with_capacity(n);
    for (i, path) in paths.iter().enumerate() {
        // Schema doc section 9.3: fold edges have no allowance by
        // construction. Validation already rejects a non-zero written
        // allowance on the fold edge; the zero here is the semantic itself.
        let allowance = if piece.fold_edge == Some(i) {
            0.0
        } else {
            piece.boundary[i].allowance_mm
        };
        let sign = outward_sign(path)?;
        if !path.is_curve {
            let normal = scale(perp(path.end_tangent), allowance * sign);
            offsets.push(OffsetEdge {
                is_curve: false,
                start: add(path.start, normal),
                end: add(path.end, normal),
                start_tangent: path.start_tangent,
                end_tangent: path.end_tangent,
                cubics: Vec::new(),
                allowance_mm: allowance,
            });
        } else {
            let mut cubics = Vec::new();
            for cubic in &path.cubics {
                cubics.extend(offset_cubic(
                    *cubic,
                    allowance,
                    if sign >= 0.0 { 1 } else { -1 },
                    24,
                )?);
            }
            if cubics.is_empty() {
                return Err(KernelError::evaluation(format!(
                    "Piece \"{}\" curve edge produced no offset geometry",
                    piece.id
                )));
            }
            offsets.push(OffsetEdge {
                is_curve: true,
                start: cubics[0].p0,
                end: cubics[cubics.len() - 1].p3,
                start_tangent: path.start_tangent,
                end_tangent: path.end_tangent,
                cubics,
                allowance_mm: allowance,
            });
        }
    }

    // Join semantics at boundary vertices. The miter point is the
    // intersection of the two adjacent offset edge lines, measured from the
    // vertex along the incoming offset line. At CONVEX vertices the outward
    // offsets diverge away from the fabric corner and the miter sits outside
    // the piece, trimming cleanly along the angle bisector. At REFLEX
    // (concave) vertices — notch corners, slit tips, dart mouths — the
    // outward offsets converge into the void and the geometric intersection
    // can run arbitrarily deep inside the concavity; the same bounded rule
    // therefore applies in both cases: a miter join is kept only when it
    // lands within `3 x allowance` of the vertex, otherwise the join
    // degrades to a bounded bridge connecting the raw offset endpoints.
    // This is uniform for convex and reflex joins by design: the bound, not
    // the vertex type, controls pathological intersections.
    let mut join_points = vec![None; n];
    for i in 0..n {
        let prev = &offsets[(i + n - 1) % n];
        let next = &offsets[i];
        let vertex = paths[i].start;
        let d1 = prev.end_tangent;
        let d2 = next.start_tangent;
        let cross = d1.x * d2.y - d1.y * d2.x;
        if cross.abs() < EPSILON {
            continue;
        }
        let p1 = prev.end;
        let p2 = next.start;
        let t = ((p2.x - p1.x) * d2.y - (p2.y - p1.y) * d2.x) / cross;
        let m = Vec2::new(p1.x + d1.x * t, p1.y + d1.y * t);
        let limit = 3.0 * prev.allowance_mm.max(next.allowance_mm);
        if dist(m, vertex) <= limit + EPSILON {
            join_points[i] = Some(m);
        }
    }

    let mut segments = Vec::new();
    let mut curves = Vec::new();
    let emit_join =
        |from: Vec2, via: Option<Vec2>, to: Vec2, segments: &mut Vec<SegmentGeometry>| {
            let mut pts = vec![from];
            if let Some(via) = via {
                if dist(via, from) > 1e-6 && dist(via, to) > 1e-6 {
                    pts.push(via);
                }
            }
            pts.push(to);
            for pair in pts.windows(2) {
                if dist(pair[0], pair[1]) > 1e-6 {
                    segments.push(SegmentGeometry {
                        a: pair[0],
                        b: pair[1],
                    });
                }
            }
        };

    let mut prev_end = None;
    let mut first_start = None;
    for i in 0..n {
        let edge = &offsets[i];
        let join_in = join_points[i];
        let join_out = join_points[(i + 1) % n];
        let effective_start = if !edge.is_curve {
            join_in.unwrap_or(edge.start)
        } else {
            edge.start
        };
        let effective_end = if !edge.is_curve {
            join_out.unwrap_or(edge.end)
        } else {
            edge.end
        };
        if first_start.is_none() {
            first_start = Some(effective_start);
        }
        if let Some(previous) = prev_end {
            emit_join(previous, join_in, effective_start, &mut segments);
        }
        if edge.is_curve {
            curves.extend(edge.cubics.iter().copied());
        } else {
            segments.push(SegmentGeometry {
                a: effective_start,
                b: effective_end,
            });
        }
        prev_end = Some(effective_end);
    }
    if let (Some(previous), Some(first)) = (prev_end, first_start) {
        emit_join(previous, join_points[0], first, &mut segments);
    }

    Ok(SeamAllowanceBoundary { segments, curves })
}

pub fn boundary_point_frame(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    point_name: &str,
) -> KernelResult<Option<BoundaryPointFrame>> {
    let centroid = piece_centroid(definition, evaluation, piece)?;
    // Vertex-notch orientation (schema doc §8.5): at a boundary vertex the
    // notch tangent is the angle bisector of the two incident edge tangents,
    // each taken as a unit vector pointing away from the vertex. This
    // replaces the previous edge-order-dependent first-match behavior.
    // Curve-interior through-points keep the exact containing-curve tangent;
    // degenerate reversal or non-manifold incidence falls back to the first
    // incident edge tangent.
    let mut incident_away: Vec<Vec2> = Vec::new();
    let mut first_traversal: Option<(Vec2, Vec2)> = None; // (pos, tangent)
    for boundary_edge in &piece.boundary {
        let (is_curve, point_names, tension) = edge_geometry(definition, &boundary_edge.edge)?;
        if !is_curve {
            if point_names[0] != point_name && point_names[1] != point_name {
                continue;
            }
            let a = *point_pos(evaluation, &point_names[0])?;
            let b = *point_pos(evaluation, &point_names[1])?;
            let traversal = normalize(sub(b, a))?;
            let is_start = point_names[0] == point_name;
            let pos = if is_start { a } else { b };
            if first_traversal.is_none() {
                first_traversal = Some((pos, traversal));
            }
            incident_away.push(if is_start {
                traversal
            } else {
                scale(traversal, -1.0)
            });
            continue;
        }
        let Some(index) = point_names.iter().position(|name| name == point_name) else {
            continue;
        };
        let through = point_names
            .iter()
            .map(|name| point_pos(evaluation, name).copied())
            .collect::<KernelResult<Vec<_>>>()?;
        let cubics = catmull_rom_to_cubics(&through, tension)?;
        let cubic_index = index.min(cubics.len() - 1);
        let t = if index >= point_names.len() - 1 {
            1.0
        } else {
            0.0
        };
        let traversal = normalize(cubic_derivative(cubics[cubic_index], t))?;
        let pos = *point_pos(evaluation, point_name)?;
        let is_interior = index > 0 && index < point_names.len() - 1;
        if is_interior {
            // Curve-interior notch: exact containing-curve tangent, unchanged.
            return Ok(Some(BoundaryPointFrame {
                pos,
                tangent: traversal,
                inward: inward_normal(traversal, pos, centroid)?,
            }));
        }
        if first_traversal.is_none() {
            first_traversal = Some((pos, traversal));
        }
        // At the curve start the traversal tangent points away from the
        // vertex; at the curve end it points into the vertex, so flip it.
        incident_away.push(if index == 0 {
            traversal
        } else {
            scale(traversal, -1.0)
        });
    }
    if !incident_away.is_empty() {
        let (pos, fallback) = first_traversal.expect("incidence implies a first edge");
        let tangent = if incident_away.len() == 2 {
            let sum = add(incident_away[0], incident_away[1]);
            normalize(sum).unwrap_or(fallback)
        } else {
            fallback
        };
        return Ok(Some(BoundaryPointFrame {
            pos,
            tangent,
            inward: inward_normal(tangent, pos, centroid)?,
        }));
    }

    let target = match evaluation.points.get(point_name) {
        Some(point) => *point,
        None => return Ok(None),
    };
    let polygon = piece_boundary_polygon(definition, evaluation, piece)?;
    let mut best: Option<(Vec2, Vec2, f64)> = None;
    for i in 0..polygon.len() {
        let a = polygon[i];
        let b = polygon[(i + 1) % polygon.len()];
        let ab = sub(b, a);
        let len_sq = dot(ab, ab);
        if len_sq < 1e-12 {
            continue;
        }
        let t = (dot(sub(target, a), ab) / len_sq).clamp(0.0, 1.0);
        let projection = add(a, scale(ab, t));
        let d = dist(target, projection);
        if best.is_none_or(|(_, _, best_d)| d < best_d) {
            best = Some((projection, normalize(ab)?, d));
        }
    }
    match best {
        Some((pos, tangent, _)) => Ok(Some(BoundaryPointFrame {
            pos,
            tangent,
            inward: inward_normal(tangent, pos, centroid)?,
        })),
        None => Ok(None),
    }
}

fn inward_normal(tangent: Vec2, at: Vec2, centroid: Vec2) -> KernelResult<Vec2> {
    let n = perp(tangent);
    if len(n) < EPSILON {
        return Err(KernelError::evaluation(
            "Cannot derive an inward normal from a zero tangent",
        ));
    }
    Ok(if dot(n, sub(centroid, at)) >= 0.0 {
        n
    } else {
        scale(n, -1.0)
    })
}

pub fn piece_entity_names(
    definition: &PatternDefinition,
    piece: &Piece,
) -> KernelResult<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut boundary_shapes = Vec::new();
    for boundary_edge in &piece.boundary {
        let (is_curve, point_names, _) = edge_geometry(definition, &boundary_edge.edge)?;
        match &boundary_edge.edge {
            EdgeRef::Segment { segment, .. } => {
                names.insert(segment.clone());
            }
            EdgeRef::Curve { curve, .. } => {
                names.insert(curve.clone());
            }
            EdgeRef::InlinePoints { .. } => {}
        }
        names.extend(point_names.iter().cloned());
        boundary_shapes.push((is_curve, point_names));
    }

    for (name, segment) in &definition.segments {
        let matches_boundary = boundary_shapes.iter().any(|(is_curve, points)| {
            !is_curve
                && points.len() == 2
                && ((points[0] == segment.from && points[1] == segment.to)
                    || (points[0] == segment.to && points[1] == segment.from))
        });
        if matches_boundary {
            names.insert(name.clone());
        }
    }
    for (name, curve) in &definition.curves {
        let matches_boundary = boundary_shapes
            .iter()
            .any(|(is_curve, points)| *is_curve && same_point_sequence(points, &curve.through));
        if matches_boundary {
            names.insert(name.clone());
        }
    }
    if let Some(grainline) = &piece.grainline {
        names.insert(grainline.from.clone());
        names.insert(grainline.to.clone());
    }
    names.extend(piece.notches.iter().map(|notch| notch.point.clone()));
    names.extend(piece.dart_intakes.iter().cloned());
    names.extend(piece.dart_folds.iter().cloned());
    names.extend(piece.drill_holes.iter().map(|hole| hole.center.clone()));
    Ok(names)
}

fn same_point_sequence(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && (a.iter().zip(b).all(|(left, right)| left == right)
            || a.iter()
                .zip(b.iter().rev())
                .all(|(left, right)| left == right))
}
