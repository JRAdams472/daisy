use crate::assemble::{assemble_garment, PieceAssembly, PieceRegion, SeamOrientation, SEAM_ROLES};
use crate::error::{KernelError, KernelResult};
use crate::evaluate::Evaluation;
use crate::form::{DressForm, FormCollisionResult};
use crate::geometry::{add, dist, dot, lerp, normalize, scale, sub, Vec2, EPSILON};
use crate::pieces::resolve_edge_path;
use crate::wrap::PreviewSide;
use pattern_schema::{EdgeRef, PatternDefinition, Piece};
use serde::{Deserialize, Serialize};
use spade::{
    AngleLimit, ConstrainedDelaunayTriangulation, Point2, RefinementParameters, Triangulation,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use ts_rs::TS;

const FEATURE_ROLES: [&str; 8] = [
    "side-seam",
    "shoulder",
    "neckline",
    "armscye",
    "hem",
    "waistline",
    "centre-back",
    "centre-front",
];

// Cloth meshing is a browser- and native-safe bounded operation. These are
// conservative garment-pattern limits, not schema-wide geometry limits.
const MAX_CLOTH_PIECE_EXTENT_MM: f64 = 10_000.0;
const MAX_CLOTH_COORDINATE_MM: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothMeshOptions {
    pub target_edge_length_mm: f64,
    pub curve_steps: usize,
    pub max_output_vertices_per_piece: usize,
    pub max_triangles_per_piece: usize,
    pub max_stitch_samples: usize,
    pub stitch_rest_length_mm: f64,
    pub dart_root_projection_tolerance_mm: f64,
}

impl Default for ClothMeshOptions {
    fn default() -> Self {
        Self {
            target_edge_length_mm: 15.0,
            curve_steps: 24,
            max_output_vertices_per_piece: 12_000,
            max_triangles_per_piece: 24_000,
            max_stitch_samples: 256,
            stitch_rest_length_mm: 1.0,
            dart_root_projection_tolerance_mm: 5.0,
        }
    }
}

impl ClothMeshOptions {
    pub fn validate(self) -> KernelResult<()> {
        if !self.target_edge_length_mm.is_finite()
            || !(4.0..=50.0).contains(&self.target_edge_length_mm)
        {
            return Err(KernelError::validation(
                "Cloth target edge length must be finite and within 4..=50 mm",
            ));
        }
        if !(4..=64).contains(&self.curve_steps) {
            return Err(KernelError::validation(
                "Cloth curve sampling requires 4..=64 steps per cubic",
            ));
        }
        if !(256..=12_000).contains(&self.max_output_vertices_per_piece)
            || !(256..=24_000).contains(&self.max_triangles_per_piece)
        {
            return Err(KernelError::validation(
                "Cloth tessellation limits are outside the supported bounded ranges",
            ));
        }
        if !(8..=512).contains(&self.max_stitch_samples) {
            return Err(KernelError::validation(
                "Cloth stitch sampling requires 8..=512 samples",
            ));
        }
        if !self.stitch_rest_length_mm.is_finite()
            || !(0.001..=10.0).contains(&self.stitch_rest_length_mm)
        {
            return Err(KernelError::validation(
                "Cloth stitch rest length must be finite and within 0.001..=10 mm",
            ));
        }
        if !self.dart_root_projection_tolerance_mm.is_finite()
            || !(0.1..=10.0).contains(&self.dart_root_projection_tolerance_mm)
        {
            return Err(KernelError::validation(
                "Dart root projection tolerance must be finite and within 0.1..=10 mm",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum ClothVertexKind {
    Boundary,
    BoundaryFeature,
    InteriorFeature,
    Interior,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothVertexProvenance {
    pub kind: ClothVertexKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary_edge_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feature_roles: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothTriangleProvenance {
    pub source_piece_id: String,
    pub triangle_index: usize,
    pub vertex_indices: [usize; 3],
    pub feature_vertex_count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothRestEdge {
    pub a_vertex: usize,
    pub b_vertex: usize,
    pub rest_length_mm: f64,
    pub boundary: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothMeshStatistics {
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub boundary_vertex_count: usize,
    pub feature_vertex_count: usize,
    pub min_edge_length_mm: f64,
    pub max_edge_length_mm: f64,
    pub min_triangle_area_mm2: f64,
    pub max_triangle_area_mm2: f64,
    pub min_triangle_angle_degrees: f64,
    pub uv_coverage_count: usize,
    pub material_axis_coverage_count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum ClothFeatureStatus {
    Covered,
    NotPresent,
    ConstructionOnly,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothFeatureCoverage {
    pub feature: String,
    pub status: ClothFeatureStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vertex_indices: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boundary_edge_indices: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothPieceMesh {
    pub piece_id: String,
    pub piece_name: String,
    pub region: PieceRegion,
    pub cut_quantity: u32,
    pub mirror_pair: bool,
    pub centre_point: Vec2,
    pub horizontal_axis: Vec2,
    pub positions_mm: Vec<Vec2>,
    /// Unique rest edges derived deterministically from the cloth triangles.
    /// Boundary marks edges incident to exactly one triangle, including dart
    /// openings routed into the rest-mesh boundary.
    pub rest_edges: Vec<ClothRestEdge>,
    /// Physical flat-pattern UV coordinates in millimetres. For the flat rest
    /// mesh these intentionally coincide with source piece positions; solver
    /// instance transforms must not mutate them.
    pub uvs_mm: Vec<Vec2>,
    pub triangles: Vec<[usize; 3]>,
    pub vertex_provenance: Vec<ClothVertexProvenance>,
    pub triangle_provenance: Vec<ClothTriangleProvenance>,
    /// Oriented warp axis for each triangle in source rest space, derived from
    /// the grainline `from -> to`. XPBD treats the axis as unsigned; mirroring
    /// a piece reflects the horizontal component through the documented
    /// instance transform.
    pub material_axes: Vec<Vec2>,
    pub feature_coverage: Vec<ClothFeatureCoverage>,
    pub statistics: ClothMeshStatistics,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothPieceInstance {
    pub instance_id: String,
    pub source_piece_id: String,
    pub side: PreviewSide,
    pub mirrored_across_centre: bool,
    pub centre_point: Vec2,
    pub horizontal_axis: Vec2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum StitchLengthDistribution {
    NormalizedArcLength,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothStitchPair {
    pub a_piece_id: String,
    pub a_vertex: usize,
    pub b_piece_id: String,
    pub b_vertex: usize,
    pub normalized_position: f64,
    pub a_arc_mm: f64,
    pub b_arc_mm: f64,
    pub rest_length_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothStitchSet {
    /// Seam role or "dart": the join-oriented identity of the stitch set.
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dart_tip_point: Option<String>,
    pub a_piece_id: String,
    pub b_piece_id: String,
    pub a_length_mm: f64,
    pub b_length_mm: f64,
    pub ease_mm: f64,
    pub distribution: StitchLengthDistribution,
    pub instantiate_for_mirror_pairs: bool,
    pub pairs: Vec<ClothStitchPair>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothFormLevel {
    pub name: String,
    pub z_mm: f64,
    pub circumference_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothFormArtifact {
    pub levels: Vec<ClothFormLevel>,
    pub depth_to_width_ratio: f64,
    pub z_min_mm: f64,
    pub z_max_mm: f64,
    pub representation: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GarmentClothArtifact {
    pub artifact_version: u32,
    pub canonical_units: String,
    pub pieces: Vec<ClothPieceMesh>,
    pub instances: Vec<ClothPieceInstance>,
    pub stitch_sets: Vec<ClothStitchSet>,
    pub form: ClothFormArtifact,
    pub material_axis_convention: String,
    pub dart_opening_convention: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DependencyValidationDiagnostics {
    pub spade_version: String,
    pub spade_validated: bool,
    pub spade_method: String,
    pub rapier_cloth_core_version: String,
    pub rapier_mesh_validated: bool,
    pub rapier_material_axes_validated: bool,
    pub rapier_directional_stretch_scaling_validated: bool,
    pub rapier_hinge_scaling_validated: bool,
    pub rapier_stitch_consumption_validated: bool,
    pub independent_shear_support: String,
    pub implicit_shell_feature_compiled: bool,
    pub implicit_shell_note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CollisionProbeDiagnostic {
    pub label: String,
    pub result: FormCollisionResult,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DartProjectionDiagnostic {
    pub piece_id: String,
    pub dart_tip_point: String,
    pub point_name: String,
    pub projection_distance_mm: f64,
    pub boundary_projection_used: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothDiagnostics {
    pub dependency_validation: DependencyValidationDiagnostics,
    pub collision_probes: Vec<CollisionProbeDiagnostic>,
    pub dart_projections: Vec<DartProjectionDiagnostic>,
    pub artifact_json_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GarmentClothResult {
    pub artifact: GarmentClothArtifact,
    pub diagnostics: ClothDiagnostics,
}

#[derive(Clone, Debug)]
struct BoundarySample {
    position: Vec2,
    edge_index: usize,
    point_name: Option<String>,
    roles: BTreeSet<String>,
    inserted_feature: Option<String>,
}

#[derive(Clone, Debug)]
struct InputVertexMeta {
    kind: ClothVertexKind,
    boundary_edge_index: Option<usize>,
    point_name: Option<String>,
    feature_roles: Vec<String>,
    feature: Option<String>,
}

#[derive(Clone, Debug)]
struct DartGeometryPlan {
    tip_point: String,
    length_a_mm: f64,
    length_b_mm: f64,
    leg_a_positions: Vec<Vec2>,
    leg_b_positions: Vec<Vec2>,
    leg_a_indices: Vec<usize>,
    leg_b_indices: Vec<usize>,
}

#[derive(Clone, Debug)]
struct PieceBuildResult {
    mesh: ClothPieceMesh,
    seam_vertices: BTreeMap<usize, Vec<usize>>,
    seam_lengths: BTreeMap<usize, f64>,
    seam_fractions: BTreeMap<usize, Vec<f64>>,
    darts: Vec<DartGeometryPlan>,
    dart_projections: Vec<DartProjectionDiagnostic>,
}

fn edge_entity_roles(definition: &PatternDefinition, edge: &EdgeRef) -> Vec<String> {
    match edge {
        EdgeRef::Segment { segment, .. } => definition
            .segments
            .get(segment)
            .map(|segment| segment.roles.clone())
            .unwrap_or_default(),
        EdgeRef::Curve { curve, .. } => definition
            .curves
            .get(curve)
            .map(|curve| curve.roles.clone())
            .unwrap_or_default(),
        EdgeRef::InlinePoints { .. } => Vec::new(),
    }
}

fn append_polyline_position(polyline: &mut Vec<Vec2>, position: Vec2) {
    if polyline
        .last()
        .is_some_and(|last| dist(*last, position) <= 1e-8)
    {
        return;
    }
    polyline.push(position);
}

fn cloth_resolution_seam_polyline(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    assembly_piece: &PieceAssembly,
    span: &crate::assemble::SeamSpan,
    curve_steps: usize,
) -> KernelResult<Option<Vec<Vec2>>> {
    let mut polyline = Vec::new();
    for index in &span.edge_indices {
        let boundary_edge = &piece.boundary[*index];
        let path = resolve_edge_path(definition, evaluation, &boundary_edge.edge, curve_steps)?;
        for position in path.polyline {
            append_polyline_position(&mut polyline, position);
        }
    }
    if polyline.len() < 2 {
        return Ok(None);
    }
    let u_of = |position: Vec2| {
        dot(
            sub(position, assembly_piece.centre_point),
            assembly_piece.horizontal_axis,
        )
    };
    let reverse = match span.orientation {
        SeamOrientation::IncreasingY => polyline[0].y > polyline[polyline.len() - 1].y,
        SeamOrientation::IncreasingU => u_of(polyline[0]) > u_of(polyline[polyline.len() - 1]),
    };
    if reverse {
        polyline.reverse();
    }
    Ok(Some(polyline))
}

fn merge_sample(target: &mut BoundarySample, source: &BoundarySample) {
    if target.point_name.is_none() {
        target.point_name = source.point_name.clone();
    }
    target.roles.extend(source.roles.iter().cloned());
    if target.inserted_feature.is_none() {
        target.inserted_feature = source.inserted_feature.clone();
    }
}

fn append_boundary_sample(samples: &mut Vec<BoundarySample>, sample: BoundarySample) {
    if let Some(last) = samples.last_mut() {
        if dist(last.position, sample.position) <= 1e-8 {
            merge_sample(last, &sample);
            return;
        }
    }
    samples.push(sample);
}

fn build_boundary_samples(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    curve_steps: usize,
) -> KernelResult<Vec<BoundarySample>> {
    let mut samples = Vec::new();
    let mut previous_edge_end: Option<Vec2> = None;
    let mut first_edge_start: Option<Vec2> = None;
    for (edge_index, boundary_edge) in piece.boundary.iter().enumerate() {
        let path = resolve_edge_path(definition, evaluation, &boundary_edge.edge, curve_steps)?;
        let path_start = *path.polyline.first().ok_or_else(|| {
            KernelError::validation(format!(
                "Piece \"{}\" cloth boundary edge {edge_index} is empty",
                piece.id
            ))
        })?;
        let path_end = *path.polyline.last().expect("non-empty edge path");
        if dist(path_start, path_end) <= 1e-9 {
            return Err(KernelError::validation(format!(
                "Piece \"{}\" cloth boundary edge {edge_index} is zero length or duplicated",
                piece.id
            )));
        }
        if first_edge_start.is_none() {
            first_edge_start = Some(path_start);
        }
        if let Some(previous_end) = previous_edge_end {
            if dist(previous_end, path_start) > 1e-7 {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" cloth boundary is unclosed before edge {edge_index}",
                    piece.id
                )));
            }
        }
        previous_edge_end = Some(path_end);
        let entity_roles = edge_entity_roles(definition, &boundary_edge.edge);
        for (sample_index, position) in path.polyline.iter().copied().enumerate() {
            if !position.x.is_finite() || !position.y.is_finite() {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" boundary contains a non-finite coordinate",
                    piece.id
                )));
            }
            if position.x.abs() > MAX_CLOTH_COORDINATE_MM
                || position.y.abs() > MAX_CLOTH_COORDINATE_MM
            {
                return Err(KernelError::validation(format!(
                    "Piece \"{}\" boundary exceeds the bounded cloth coordinate range",
                    piece.id
                )));
            }
            let through_index = if path.is_curve && sample_index % curve_steps == 0 {
                Some(sample_index / curve_steps)
            } else if !path.is_curve {
                if sample_index == 0 {
                    Some(0)
                } else if sample_index + 1 == path.polyline.len() {
                    Some(path.point_names.len() - 1)
                } else {
                    None
                }
            } else {
                None
            };
            let point_name = through_index.and_then(|index| path.point_names.get(index).cloned());
            let mut roles = entity_roles.iter().cloned().collect::<BTreeSet<_>>();
            if let Some(name) = &point_name {
                if let Some(point) = definition.points.get(name) {
                    roles.extend(point.roles.iter().cloned());
                }
            }
            append_boundary_sample(
                &mut samples,
                BoundarySample {
                    position,
                    edge_index,
                    point_name,
                    roles,
                    inserted_feature: None,
                },
            );
        }
    }
    if let (Some(first_start), Some(last_end)) = (first_edge_start, previous_edge_end) {
        if dist(last_end, first_start) > 1e-7 {
            return Err(KernelError::validation(format!(
                "Piece \"{}\" cloth boundary does not close at its final edge",
                piece.id
            )));
        }
    }
    if samples.len() > 1 && dist(samples[0].position, samples[samples.len() - 1].position) <= 1e-8 {
        let last = samples.pop().expect("non-empty boundary");
        merge_sample(&mut samples[0], &last);
    }
    if samples.len() < 3 {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" cloth boundary requires at least three distinct vertices",
            piece.id
        )));
    }
    let duplicate_cell_size = 1e-8;
    let mut duplicate_cells = BTreeMap::<(i64, i64), Vec<usize>>::new();
    for (index, sample) in samples.iter().enumerate() {
        let cell = (
            (sample.position.x / duplicate_cell_size).floor() as i64,
            (sample.position.y / duplicate_cell_size).floor() as i64,
        );
        for x_offset in -1..=1 {
            for y_offset in -1..=1 {
                if let Some(indices) = duplicate_cells.get(&(cell.0 + x_offset, cell.1 + y_offset))
                {
                    if indices
                        .iter()
                        .any(|other| dist(sample.position, samples[*other].position) <= 1e-9)
                    {
                        return Err(KernelError::validation(format!(
                            "Piece \"{}\" cloth boundary contains duplicated non-adjacent vertices",
                            piece.id
                        )));
                    }
                }
            }
        }
        duplicate_cells.entry(cell).or_default().push(index);
    }
    for index in 0..samples.len() {
        let next = (index + 1) % samples.len();
        if dist(samples[index].position, samples[next].position) <= 1e-9 {
            return Err(KernelError::validation(format!(
                "Piece \"{}\" cloth boundary contains duplicated adjacent vertices",
                piece.id
            )));
        }
    }
    let area = crate::geometry::signed_area(
        &samples
            .iter()
            .map(|sample| sample.position)
            .collect::<Vec<_>>(),
    );
    if !area.is_finite() || area.abs() <= EPSILON {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" cloth boundary has zero or non-finite signed area",
            piece.id
        )));
    }
    Ok(samples)
}

fn polygon_positions(samples: &[BoundarySample]) -> Vec<Vec2> {
    samples.iter().map(|sample| sample.position).collect()
}

fn point_in_polygon(point: Vec2, polygon: &[Vec2]) -> bool {
    let mut inside = false;
    let mut previous = polygon.len() - 1;
    for current in 0..polygon.len() {
        let a = polygon[current];
        let b = polygon[previous];
        let intersects = (a.y > point.y) != (b.y > point.y)
            && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x;
        if intersects {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

fn horizontal_crossings(polygon: &[Vec2], y: f64) -> Vec<f64> {
    let mut crossings = Vec::new();
    let mut previous = polygon.len() - 1;
    for current in 0..polygon.len() {
        let a = polygon[current];
        let b = polygon[previous];
        if (a.y > y) != (b.y > y) {
            crossings.push((b.x - a.x) * (y - a.y) / (b.y - a.y) + a.x);
        }
        previous = current;
    }
    crossings.sort_by(f64::total_cmp);
    crossings
}

fn inside_from_horizontal_crossings(x: f64, crossings: &[f64]) -> bool {
    crossings.partition_point(|crossing| *crossing <= x) % 2 == 1
}

fn point_segment_distance(point: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = sub(b, a);
    let length_squared = dot(ab, ab);
    if length_squared <= EPSILON {
        return dist(point, a);
    }
    let t = (dot(sub(point, a), ab) / length_squared).clamp(0.0, 1.0);
    dist(point, add(a, scale(ab, t)))
}

struct BoundaryProximityIndex<'a> {
    samples: &'a [BoundarySample],
    clearance_mm: f64,
    cells: BTreeMap<(i64, i64), Vec<usize>>,
}

impl<'a> BoundaryProximityIndex<'a> {
    fn new(samples: &'a [BoundarySample], clearance_mm: f64) -> Self {
        let mut cells = BTreeMap::<(i64, i64), Vec<usize>>::new();
        let cell_of = |value: f64| (value / clearance_mm).floor() as i64;
        for index in 0..samples.len() {
            let a = samples[index].position;
            let b = samples[(index + 1) % samples.len()].position;
            let min_x = cell_of(a.x.min(b.x));
            let max_x = cell_of(a.x.max(b.x));
            let min_y = cell_of(a.y.min(b.y));
            let max_y = cell_of(a.y.max(b.y));
            for x in min_x..=max_x {
                for y in min_y..=max_y {
                    cells.entry((x, y)).or_default().push(index);
                }
            }
        }
        Self {
            samples,
            clearance_mm,
            cells,
        }
    }

    fn any_within_clearance(&self, point: Vec2) -> bool {
        let cell = (
            (point.x / self.clearance_mm).floor() as i64,
            (point.y / self.clearance_mm).floor() as i64,
        );
        let mut checked = Vec::<usize>::new();
        for x_offset in -1..=1 {
            for y_offset in -1..=1 {
                if let Some(indices) = self.cells.get(&(cell.0 + x_offset, cell.1 + y_offset)) {
                    for index in indices.iter().copied() {
                        if checked.contains(&index) {
                            continue;
                        }
                        checked.push(index);
                        let a = self.samples[index].position;
                        let b = self.samples[(index + 1) % self.samples.len()].position;
                        if point_segment_distance(point, a, b) < self.clearance_mm {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

#[derive(Clone, Copy, Debug)]
struct BoundaryProjection {
    distance_mm: f64,
    position: Vec2,
    segment_index: usize,
}

fn closest_boundary_projection(
    samples: &[BoundarySample],
    point: Vec2,
) -> KernelResult<BoundaryProjection> {
    let mut best: Option<BoundaryProjection> = None;
    for index in 0..samples.len() {
        let a = samples[index].position;
        let b = samples[(index + 1) % samples.len()].position;
        let ab = sub(b, a);
        let length_squared = dot(ab, ab);
        if length_squared <= EPSILON {
            continue;
        }
        let t = (dot(sub(point, a), ab) / length_squared).clamp(0.0, 1.0);
        let projected = add(a, scale(ab, t));
        let distance_mm = dist(point, projected);
        if best.is_none_or(|best| distance_mm < best.distance_mm) {
            best = Some(BoundaryProjection {
                distance_mm,
                position: projected,
                segment_index: index,
            });
        }
    }
    best.ok_or_else(|| KernelError::validation("Cannot project onto an empty cloth boundary"))
}

fn insert_boundary_position(
    samples: &mut Vec<BoundarySample>,
    desired: Vec2,
    tolerance_mm: f64,
    feature: &str,
    point_name: Option<&str>,
) -> KernelResult<(usize, f64, Vec2)> {
    for (index, sample) in samples.iter_mut().enumerate() {
        if dist(sample.position, desired) <= 1e-7 {
            sample.roles.insert(feature.to_string());
            if sample.inserted_feature.is_none() {
                sample.inserted_feature = Some(feature.to_string());
            }
            if sample.point_name.is_none() {
                sample.point_name = point_name.map(str::to_string);
            }
            return Ok((index, 0.0, sample.position));
        }
    }
    let projection = closest_boundary_projection(samples, desired)?;
    if projection.distance_mm > tolerance_mm {
        return Err(KernelError::validation(format!(
            "Feature point {} is {:.6} mm from the piece boundary, exceeding the {:.6} mm tolerance",
            point_name.unwrap_or(feature),
            projection.distance_mm,
            tolerance_mm
        )));
    }
    let insert_at = projection.segment_index + 1;
    let mut roles = samples[projection.segment_index].roles.clone();
    roles.insert(feature.to_string());
    let sample = BoundarySample {
        position: projection.position,
        edge_index: samples[projection.segment_index].edge_index,
        point_name: point_name.map(str::to_string),
        roles,
        inserted_feature: Some(feature.to_string()),
    };
    if insert_at >= samples.len() {
        samples.push(sample);
    } else {
        samples.insert(insert_at, sample);
    }
    Ok((insert_at, projection.distance_mm, projection.position))
}

fn boundary_index_of(
    samples: &[BoundarySample],
    position: Vec2,
    label: &str,
) -> KernelResult<usize> {
    samples
        .iter()
        .position(|sample| position_key(sample.position) == position_key(position))
        .ok_or_else(|| {
            KernelError::validation(format!(
                "Interior dart opening is missing required boundary position {label}"
            ))
        })
}

fn forward_arc_contains(len: usize, start: usize, end: usize, index: usize) -> bool {
    index < len
        && if start <= end {
            (start..=end).contains(&index)
        } else {
            index >= start || index <= end
        }
}

fn forward_arc_length(samples: &[BoundarySample], start: usize, end: usize) -> f64 {
    let mut total = 0.0;
    let mut index = start;
    while index != end {
        let next = (index + 1) % samples.len();
        total += dist(samples[index].position, samples[next].position);
        index = next;
    }
    total
}

fn opening_boundary_sample(
    position: Vec2,
    edge_index: usize,
    point_name: Option<String>,
) -> BoundarySample {
    BoundarySample {
        position,
        edge_index,
        point_name,
        roles: BTreeSet::from(["dart-intake".to_string()]),
        inserted_feature: Some("dart-intake".to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_interior_dart_opening(
    boundary: &mut Vec<BoundarySample>,
    root_a: Vec2,
    root_b: Vec2,
    leg_a_positions: &[Vec2],
    leg_b_positions: &[Vec2],
    root_a_point: &str,
    root_b_point: &str,
    tip_point: &str,
) -> KernelResult<()> {
    let a_index = boundary_index_of(boundary, root_a, root_a_point)?;
    let b_index = boundary_index_of(boundary, root_b, root_b_point)?;
    if a_index == b_index {
        return Err(KernelError::validation(
            "Interior dart opening has identical boundary root positions",
        ));
    }
    let len_ab = forward_arc_length(boundary, a_index, b_index);
    let len_ba = forward_arc_length(boundary, b_index, a_index);
    let a_to_b = len_ab <= len_ba;
    let (start_index, end_index, start_root, end_root, first_leg, second_leg) = if a_to_b {
        (
            a_index,
            b_index,
            root_a_point,
            root_b_point,
            leg_a_positions,
            leg_b_positions,
        )
    } else {
        (
            b_index,
            a_index,
            root_b_point,
            root_a_point,
            leg_b_positions,
            leg_a_positions,
        )
    };
    if first_leg.len() < 2 || second_leg.len() < 2 {
        return Err(KernelError::validation(
            "Interior dart opening requires at least two positions per dart leg",
        ));
    }

    let edge_index = boundary[start_index].edge_index;
    let mut replacement = Vec::<BoundarySample>::new();
    // Leg positions are authored tip -> root. Traverse the opening from the
    // first boundary root to the tip, then out to the second boundary root.
    for position in first_leg.iter().rev().copied() {
        let point_name = if position_key(position) == position_key(first_leg[first_leg.len() - 1]) {
            Some(start_root.to_string())
        } else if position_key(position) == position_key(first_leg[0]) {
            Some(tip_point.to_string())
        } else {
            None
        };
        replacement.push(opening_boundary_sample(position, edge_index, point_name));
    }
    for position in second_leg.iter().copied().skip(1) {
        let point_name = if position_key(position) == position_key(second_leg[second_leg.len() - 1])
        {
            Some(end_root.to_string())
        } else {
            None
        };
        replacement.push(opening_boundary_sample(position, edge_index, point_name));
    }

    let original_len = boundary.len();
    let mut rebuilt = Vec::with_capacity(original_len + replacement.len());
    for (index, sample) in boundary.iter().enumerate() {
        if index == start_index {
            rebuilt.extend(replacement.iter().cloned());
        } else if forward_arc_contains(original_len, start_index, end_index, index) {
            // The original direct boundary arc across the dart intake is empty
            // opening, not cloth. Both endpoints are supplied by the replacement.
            continue;
        } else {
            rebuilt.push(sample.clone());
        }
    }
    *boundary = rebuilt;
    Ok(())
}

fn polyline_length(polyline: &[Vec2]) -> f64 {
    polyline.windows(2).map(|pair| dist(pair[0], pair[1])).sum()
}

fn polyline_arc_projection(polyline: &[Vec2], point: Vec2) -> KernelResult<(f64, f64)> {
    if polyline.len() < 2 {
        return Err(KernelError::validation(
            "Cannot project onto a feature polyline with fewer than two points",
        ));
    }
    let mut best_distance = f64::INFINITY;
    let mut best_arc = 0.0;
    let mut covered = 0.0;
    for pair in polyline.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let ab = sub(b, a);
        let length_squared = dot(ab, ab);
        let length = length_squared.sqrt();
        if length > EPSILON {
            let t = (dot(sub(point, a), ab) / length_squared).clamp(0.0, 1.0);
            let projected = add(a, scale(ab, t));
            let distance = dist(point, projected);
            if distance < best_distance {
                best_distance = distance;
                best_arc = covered + length * t;
            }
        }
        covered += length;
    }
    if !best_distance.is_finite() {
        return Err(KernelError::validation(
            "Cannot project onto a zero-length feature polyline",
        ));
    }
    Ok((best_distance, best_arc))
}

fn position_at_arc(polyline: &[Vec2], arc_mm: f64) -> KernelResult<Vec2> {
    if polyline.len() < 2 {
        return Err(KernelError::validation(
            "Cannot sample a feature polyline with fewer than two points",
        ));
    }
    let total = polyline_length(polyline);
    if total <= EPSILON {
        return Err(KernelError::validation(
            "Cannot sample a zero-length feature polyline",
        ));
    }
    if arc_mm <= 0.0 {
        return Ok(polyline[0]);
    }
    if arc_mm >= total {
        return Ok(polyline[polyline.len() - 1]);
    }
    let mut covered = 0.0;
    for pair in polyline.windows(2) {
        let length = dist(pair[0], pair[1]);
        if covered + length >= arc_mm && length > EPSILON {
            return Ok(lerp(pair[0], pair[1], (arc_mm - covered) / length));
        }
        covered += length;
    }
    Ok(polyline[polyline.len() - 1])
}

fn merge_arc_intervals(intervals: &mut Vec<(f64, f64)>, total_length: f64) {
    intervals.retain(|(start, end)| end - start > EPSILON);
    for (start, end) in intervals.iter_mut() {
        *start = start.clamp(0.0, total_length);
        *end = end.clamp(0.0, total_length);
    }
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    intervals.dedup_by(|a, b| (a.0 - b.0).abs() <= EPSILON && (a.1 - b.1).abs() <= EPSILON);
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (start, end) in intervals.iter().copied() {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 + 1e-9 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    *intervals = merged;
}

fn seam_layout_with_dart_openings(
    polyline: &[Vec2],
    dart_root_pairs: &[(Vec2, Vec2)],
    projection_tolerance_mm: f64,
) -> KernelResult<(f64, Vec<(f64, f64)>)> {
    let total_length = polyline_length(polyline);
    if total_length <= EPSILON {
        return Err(KernelError::validation(
            "Cannot lay out a zero-length cloth seam",
        ));
    }
    let mut intervals = Vec::new();
    for (root_a, root_b) in dart_root_pairs.iter().copied() {
        let (distance_a, arc_a) = polyline_arc_projection(polyline, root_a)?;
        let (distance_b, arc_b) = polyline_arc_projection(polyline, root_b)?;
        if distance_a <= projection_tolerance_mm && distance_b <= projection_tolerance_mm {
            intervals.push((arc_a.min(arc_b), arc_a.max(arc_b)));
        }
    }
    merge_arc_intervals(&mut intervals, total_length);
    let removed = intervals
        .iter()
        .map(|(start, end)| end - start)
        .sum::<f64>();
    let sewn_length = total_length - removed;
    if sewn_length <= EPSILON {
        return Err(KernelError::validation(
            "Dart openings consume the entire cloth seam span",
        ));
    }
    Ok((sewn_length, intervals))
}

fn positions_at_sewn_fractions(
    polyline: &[Vec2],
    sewn_length: f64,
    intervals: &[(f64, f64)],
    fractions: &[f64],
) -> KernelResult<Vec<Vec2>> {
    fractions
        .iter()
        .map(|fraction| {
            let target = sewn_length * fraction.clamp(0.0, 1.0);
            let mut sewn_covered = 0.0;
            let mut source_start = 0.0;
            for (interval_start, interval_end) in intervals.iter().copied() {
                let outside_length = (interval_start - source_start).max(0.0);
                if target <= sewn_covered + outside_length + 1e-9 {
                    return position_at_arc(
                        polyline,
                        source_start + (target - sewn_covered).max(0.0),
                    );
                }
                sewn_covered += outside_length;
                source_start = interval_end;
            }
            let total_length = polyline_length(polyline);
            position_at_arc(
                polyline,
                (source_start + (target - sewn_covered).max(0.0)).min(total_length),
            )
        })
        .collect()
}

fn sample_count_for_length(
    length_mm: f64,
    target_edge_mm: f64,
    max_samples: usize,
) -> KernelResult<usize> {
    let intervals = (length_mm / target_edge_mm).ceil().max(1.0) as usize;
    let samples = intervals + 1;
    if samples > max_samples {
        return Err(KernelError::validation(format!(
            "Feature length {length_mm:.3} mm requires {samples} stitch samples, exceeding the bounded maximum {max_samples}"
        )));
    }
    Ok(samples)
}

fn fractions_for_samples(samples: usize) -> Vec<f64> {
    (0..samples)
        .map(|index| index as f64 / (samples - 1) as f64)
        .collect()
}

fn straight_positions(start: Vec2, end: Vec2, fractions: &[f64]) -> Vec<Vec2> {
    fractions
        .iter()
        .map(|fraction| {
            if *fraction <= 0.0 {
                start
            } else if *fraction >= 1.0 {
                end
            } else {
                lerp(start, end, *fraction)
            }
        })
        .collect()
}

fn orient2(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn segments_intersect(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let ab_c = orient2(a, b, c);
    let ab_d = orient2(a, b, d);
    let cd_a = orient2(c, d, a);
    let cd_b = orient2(c, d, b);
    if ab_c * ab_d < -EPSILON && cd_a * cd_b < -EPSILON {
        return true;
    }
    let on_segment = |p: Vec2, a: Vec2, b: Vec2| {
        orient2(a, b, p).abs() <= 1e-8
            && p.x >= a.x.min(b.x) - 1e-8
            && p.x <= a.x.max(b.x) + 1e-8
            && p.y >= a.y.min(b.y) - 1e-8
            && p.y <= a.y.max(b.y) + 1e-8
    };
    on_segment(c, a, b) || on_segment(d, a, b) || on_segment(a, c, d) || on_segment(b, c, d)
}

fn validate_constraint_intersections(
    piece_id: &str,
    positions: &[Vec2],
    constraints: &[[usize; 2]],
) -> KernelResult<()> {
    if constraints.len() < 2 {
        return Ok(());
    }
    let max_edge_length = constraints
        .iter()
        .map(|edge| dist(positions[edge[0]], positions[edge[1]]))
        .fold(0.0f64, f64::max);
    if !max_edge_length.is_finite() || max_edge_length <= EPSILON {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" cloth constraints have non-finite or zero lengths"
        )));
    }

    // Broadphase constraint pairs through a uniform grid. The boundary is
    // densified to the target edge length before triangulation, so using the
    // maximum constraint length as the cell size keeps every segment in only a
    // few cells while avoiding a quadratic pairwise scan on adversarial input.
    let cell_size = max_edge_length;
    let cell_of = |value: f64| (value / cell_size).floor() as i64;
    let mut cells = BTreeMap::<(i64, i64), Vec<usize>>::new();
    for (edge_index, edge) in constraints.iter().enumerate() {
        let a = positions[edge[0]];
        let b = positions[edge[1]];
        let min_x = cell_of(a.x.min(b.x));
        let max_x = cell_of(a.x.max(b.x));
        let min_y = cell_of(a.y.min(b.y));
        let max_y = cell_of(a.y.max(b.y));
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                cells.entry((x, y)).or_default().push(edge_index);
            }
        }
    }

    for edge_indices in cells.values() {
        for (offset, index) in edge_indices.iter().copied().enumerate() {
            for other_index in edge_indices.iter().copied().skip(offset + 1) {
                let edge = constraints[index];
                let other = constraints[other_index];
                if edge[0] == other[0]
                    || edge[0] == other[1]
                    || edge[1] == other[0]
                    || edge[1] == other[1]
                {
                    continue;
                }
                if segments_intersect(
                    positions[edge[0]],
                    positions[edge[1]],
                    positions[other[0]],
                    positions[other[1]],
                ) {
                    return Err(KernelError::validation(format!(
                        "Piece \"{piece_id}\" has intersecting cloth constraint edges: ({:.17},{:.17})-({:.17},{:.17}) crosses ({:.17},{:.17})-({:.17},{:.17})",
                        positions[edge[0]].x,
                        positions[edge[0]].y,
                        positions[edge[1]].x,
                        positions[edge[1]].y,
                        positions[other[0]].x,
                        positions[other[0]].y,
                        positions[other[1]].x,
                        positions[other[1]].y,
                    )));
                }
            }
        }
    }
    Ok(())
}

fn position_key(position: Vec2) -> (u64, u64) {
    (position.x.to_bits(), position.y.to_bits())
}

fn interpolate_sample_count(length_mm: f64, options: ClothMeshOptions) -> KernelResult<usize> {
    sample_count_for_length(
        length_mm,
        options.target_edge_length_mm,
        options.max_stitch_samples,
    )
}

/// A planned pairwise stitch join: two seam spans that sew together, with
/// the shared normalized-arc-length fraction ladder both sides sample at.
/// Joins are the unit of stitch correspondence. Canonical joins pair spans
/// carrying the same role on the two garment pieces; the same structure
/// covers intra-piece joins (both endpoints on one piece, as in the sleeve
/// underarm) because endpoints are identified by piece id rather than by
/// canonical garment region.
#[derive(Clone, Debug)]
struct PairwiseJoin {
    role: String,
    a_piece_id: String,
    a_span_index: usize,
    b_piece_id: String,
    b_span_index: usize,
    /// Arc fractions along each side's span. Equal for uniform pairwise
    /// joins; piecewise with landmark knots for ring correspondence.
    a_fractions: Vec<f64>,
    b_fractions: Vec<f64>,
}

impl PairwiseJoin {
    fn fractions_for_span(&self, piece_id: &str, span_index: usize) -> Option<&Vec<f64>> {
        if self.a_piece_id == piece_id && self.a_span_index == span_index {
            Some(&self.a_fractions)
        } else if self.b_piece_id == piece_id && self.b_span_index == span_index {
            Some(&self.b_fractions)
        } else {
            None
        }
    }
}

fn point_position(evaluation: &Evaluation, name: &str) -> KernelResult<Vec2> {
    evaluation
        .points
        .get(name)
        .copied()
        .ok_or_else(|| KernelError::UnknownPoint {
            name: name.to_string(),
        })
}

fn plan_piece_darts(
    evaluation: &Evaluation,
    piece: &Piece,
    assembly_piece: &PieceAssembly,
    boundary: &mut Vec<BoundarySample>,
    options: ClothMeshOptions,
) -> KernelResult<(Vec<DartGeometryPlan>, Vec<DartProjectionDiagnostic>)> {
    let mut plans = Vec::new();
    let mut diagnostics = Vec::new();
    for dart in &assembly_piece.dart_intakes {
        let original_root_a = point_position(evaluation, &dart.root_a_point)?;
        let original_root_b = point_position(evaluation, &dart.root_b_point)?;
        let tip = point_position(evaluation, &dart.tip_point)?;
        let original_fold_midpoint = point_position(evaluation, &dart.fold_midpoint)?;
        for (label, position) in [
            (&dart.root_a_point, original_root_a),
            (&dart.root_b_point, original_root_b),
            (&dart.tip_point, tip),
            (&dart.fold_midpoint, original_fold_midpoint),
        ] {
            if !position.x.is_finite() || !position.y.is_finite() {
                return Err(KernelError::validation(format!(
                    "Dart point \"{label}\" in piece \"{}\" has non-finite geometry",
                    piece.id
                )));
            }
        }

        let tip_projection = closest_boundary_projection(boundary, tip)?;
        let root_a_projection = closest_boundary_projection(boundary, original_root_a)?;
        let root_b_projection = closest_boundary_projection(boundary, original_root_b)?;
        let boundary_notch = tip_projection.distance_mm <= 1e-6
            && root_a_projection.distance_mm <= 1e-6
            && root_b_projection.distance_mm <= 1e-6;

        let (root_a, root_b, _fold_midpoint) = if boundary_notch {
            (original_root_a, original_root_b, original_fold_midpoint)
        } else {
            let mut project_root = |point: Vec2, point_name: &str| -> KernelResult<Vec2> {
                let (_, projection_distance, projected) = insert_boundary_position(
                    boundary,
                    point,
                    options.dart_root_projection_tolerance_mm,
                    "dart-intake-root",
                    Some(point_name),
                )?;
                diagnostics.push(DartProjectionDiagnostic {
                    piece_id: piece.id.clone(),
                    dart_tip_point: dart.tip_point.clone(),
                    point_name: point_name.to_string(),
                    projection_distance_mm: projection_distance,
                    boundary_projection_used: true,
                });
                Ok(projected)
            };
            let root_a = project_root(original_root_a, &dart.root_a_point)?;
            let root_b = project_root(original_root_b, &dart.root_b_point)?;
            let (_, fold_projection_distance, fold_midpoint) = insert_boundary_position(
                boundary,
                original_fold_midpoint,
                options.dart_root_projection_tolerance_mm,
                "dart-fold-root",
                Some(&dart.fold_midpoint),
            )?;
            diagnostics.push(DartProjectionDiagnostic {
                piece_id: piece.id.clone(),
                dart_tip_point: dart.tip_point.clone(),
                point_name: dart.fold_midpoint.clone(),
                projection_distance_mm: fold_projection_distance,
                boundary_projection_used: true,
            });
            (root_a, root_b, fold_midpoint)
        };

        let length_a = dist(tip, root_a);
        let length_b = dist(tip, root_b);
        if length_a <= EPSILON || length_b <= EPSILON {
            return Err(KernelError::validation(format!(
                "Dart intake tip \"{}\" has a zero-length leg in piece \"{}\"",
                dart.tip_point, piece.id
            )));
        }
        let stitch_samples = interpolate_sample_count(length_a.max(length_b), options)?;
        let stitch_fractions = fractions_for_samples(stitch_samples);
        let mut leg_a_positions = straight_positions(tip, root_a, &stitch_fractions);
        let mut leg_b_positions = straight_positions(tip, root_b, &stitch_fractions);

        if boundary_notch {
            for position in leg_a_positions.iter_mut().chain(leg_b_positions.iter_mut()) {
                let (_, _, effective) =
                    insert_boundary_position(boundary, *position, 0.01, "dart-intake", None)?;
                *position = effective;
            }
        }

        if !boundary_notch {
            apply_interior_dart_opening(
                boundary,
                root_a,
                root_b,
                &leg_a_positions,
                &leg_b_positions,
                &dart.root_a_point,
                &dart.root_b_point,
                &dart.tip_point,
            )?;
        }

        plans.push(DartGeometryPlan {
            tip_point: dart.tip_point.clone(),
            length_a_mm: length_a,
            length_b_mm: length_b,
            leg_a_positions,
            leg_b_positions,
            leg_a_indices: Vec::new(),
            leg_b_indices: Vec::new(),
        });
    }
    Ok((plans, diagnostics))
}

#[derive(Clone, Debug)]
struct ClothInput {
    positions: Vec<Vec2>,
    metas: Vec<InputVertexMeta>,
    constraints: Vec<[usize; 2]>,
    constraint_keys: HashSet<[usize; 2]>,
    index_by_key: HashMap<(u64, u64), usize>,
}

impl ClothInput {
    fn new() -> Self {
        Self {
            positions: Vec::new(),
            metas: Vec::new(),
            constraints: Vec::new(),
            constraint_keys: HashSet::new(),
            index_by_key: HashMap::new(),
        }
    }

    fn add_vertex(&mut self, position: Vec2, meta: InputVertexMeta) -> usize {
        let key = position_key(position);
        if let Some(index) = self.index_by_key.get(&key).copied() {
            let existing = &mut self.metas[index];
            if existing.kind == ClothVertexKind::Interior {
                existing.kind = meta.kind;
            }
            if existing.boundary_edge_index.is_none() {
                existing.boundary_edge_index = meta.boundary_edge_index;
            }
            if existing.point_name.is_none() {
                existing.point_name = meta.point_name;
            }
            for role in meta.feature_roles {
                if !existing.feature_roles.contains(&role) {
                    existing.feature_roles.push(role);
                }
            }
            existing.feature_roles.sort();
            existing.feature_roles.dedup();
            if existing.feature.is_none() {
                existing.feature = meta.feature;
            }
            return index;
        }
        let index = self.positions.len();
        self.positions.push(position);
        self.metas.push(meta);
        self.index_by_key.insert(key, index);
        index
    }

    fn add_constraint(&mut self, a: usize, b: usize, piece_id: &str) -> KernelResult<()> {
        if a == b {
            return Err(KernelError::validation(format!(
                "Piece \"{piece_id}\" produced a zero-length cloth constraint"
            )));
        }
        let key = [a.min(b), a.max(b)];
        if self.constraint_keys.insert(key) {
            self.constraints.push(key);
        }
        Ok(())
    }
}

fn input_meta_for_boundary(sample: &BoundarySample) -> InputVertexMeta {
    let mut feature_roles = sample
        .roles
        .iter()
        .filter(|role| FEATURE_ROLES.contains(&role.as_str()) || role.starts_with("dart-"))
        .cloned()
        .collect::<Vec<_>>();
    feature_roles.sort();
    feature_roles.dedup();
    let is_feature = sample.inserted_feature.is_some() || !feature_roles.is_empty();
    InputVertexMeta {
        kind: if is_feature {
            ClothVertexKind::BoundaryFeature
        } else {
            ClothVertexKind::Boundary
        },
        boundary_edge_index: Some(sample.edge_index),
        point_name: sample.point_name.clone(),
        feature_roles,
        feature: sample.inserted_feature.clone(),
    }
}

#[derive(Clone, Debug)]
struct TriangulatedPiece {
    positions: Vec<Vec2>,
    triangles: Vec<[usize; 3]>,
    metas: Vec<InputVertexMeta>,
    index_by_position: HashMap<(u64, u64), usize>,
}

fn canonical_point_key(position: Vec2) -> (u64, u64) {
    (position.x.to_bits(), position.y.to_bits())
}

fn triangle_sort_key(positions: &[Vec2; 3]) -> Vec<(u64, u64)> {
    positions.iter().copied().map(canonical_point_key).collect()
}

fn canonical_triangle(mut positions: [Vec2; 3]) -> [Vec2; 3] {
    let signed = (positions[1].x - positions[0].x) * (positions[2].y - positions[0].y)
        - (positions[1].y - positions[0].y) * (positions[2].x - positions[0].x);
    if signed < 0.0 {
        positions.swap(1, 2);
    }
    let mut smallest = 0;
    for index in 1..3 {
        if canonical_point_key(positions[index]) < canonical_point_key(positions[smallest]) {
            smallest = index;
        }
    }
    match smallest {
        0 => positions,
        1 => [positions[1], positions[2], positions[0]],
        _ => [positions[2], positions[0], positions[1]],
    }
}

fn validate_no_close_positions(piece_id: &str, positions: &[Vec2]) -> KernelResult<()> {
    const DUPLICATE_TOLERANCE_MM: f64 = 1e-7;
    let mut cells = BTreeMap::<(i64, i64), Vec<usize>>::new();
    for (index, position) in positions.iter().copied().enumerate() {
        let cell = (
            (position.x / DUPLICATE_TOLERANCE_MM).floor() as i64,
            (position.y / DUPLICATE_TOLERANCE_MM).floor() as i64,
        );
        for x_offset in -1..=1 {
            for y_offset in -1..=1 {
                if let Some(indices) = cells.get(&(cell.0 + x_offset, cell.1 + y_offset)) {
                    if indices
                        .iter()
                        .any(|other| dist(position, positions[*other]) <= DUPLICATE_TOLERANCE_MM)
                    {
                        return Err(KernelError::validation(format!(
                            "Piece \"{piece_id}\" cloth mesh contains duplicate vertices within {DUPLICATE_TOLERANCE_MM} mm"
                        )));
                    }
                }
            }
        }
        cells.entry(cell).or_default().push(index);
    }
    Ok(())
}

fn point_line_distance(point: Vec2, a: Vec2, b: Vec2) -> f64 {
    let ab = sub(b, a);
    let length = dot(ab, ab).sqrt();
    if length <= EPSILON {
        return dist(point, a);
    }
    ((point.x - a.x) * ab.y - (point.y - a.y) * ab.x).abs() / length
}

fn simplify_polyline_chain_indices(points: &[Vec2], tolerance_mm: f64) -> Vec<bool> {
    let mut keep = vec![false; points.len()];
    if points.len() <= 2 {
        keep.fill(true);
        return keep;
    }
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((start, end)) = stack.pop() {
        if end <= start + 1 {
            continue;
        }
        let a = points[start];
        let b = points[end];
        let mut farthest_index = start + 1;
        let mut farthest_distance = 0.0f64;
        for (offset, point) in points[start + 1..end].iter().copied().enumerate() {
            let distance = point_line_distance(point, a, b);
            if distance > farthest_distance {
                farthest_distance = distance;
                farthest_index = start + 1 + offset;
            }
        }
        if farthest_distance > tolerance_mm {
            keep[farthest_index] = true;
            stack.push((start, farthest_index));
            stack.push((farthest_index, end));
        }
    }
    keep
}

fn simplify_nonfeature_boundary_shape(samples: &mut Vec<BoundarySample>) {
    // Curve entities are initially sampled densely enough for stable stitch and
    // feature projection. Cloth boundary chords only need garment-scale shape
    // fidelity; retaining every curve sample would force sub-millimetre edges
    // and poor-quality triangles beside the coarser interior lattice. Exact
    // points, inserted stitch/dart features, and edge transitions remain fixed.
    const BOUNDARY_SHAPE_TOLERANCE_MM: f64 = 0.5;
    let len = samples.len();
    if len <= 3 {
        return;
    }
    let structural = samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let next_edge = samples[(index + 1) % len].edge_index;
            sample.point_name.is_some()
                || sample.inserted_feature.is_some()
                || sample.edge_index != next_edge
        })
        .collect::<Vec<_>>();
    let Some(start) = structural.iter().position(|value| *value) else {
        return;
    };
    let mut keep = vec![false; len];
    let mut anchor = start;
    for offset in 1..=len {
        let end = (start + offset) % len;
        if !structural[end] {
            continue;
        }
        let mut chain_indices = vec![anchor];
        while *chain_indices.last().expect("non-empty chain") != end {
            let next = (*chain_indices.last().expect("non-empty chain") + 1) % len;
            chain_indices.push(next);
        }
        let chain_points = chain_indices
            .iter()
            .map(|index| samples[*index].position)
            .collect::<Vec<_>>();
        let chain_keep =
            simplify_polyline_chain_indices(&chain_points, BOUNDARY_SHAPE_TOLERANCE_MM);
        for (chain_offset, retained) in chain_keep.iter().copied().enumerate() {
            if retained {
                keep[chain_indices[chain_offset]] = true;
            }
        }
        anchor = end;
    }
    let simplified = samples
        .iter()
        .cloned()
        .enumerate()
        .filter_map(|(index, sample)| (keep[index] || structural[index]).then_some(sample))
        .collect::<Vec<_>>();
    if simplified.len() >= 3 {
        *samples = simplified;
    }
}

fn simplify_close_nonfeature_boundary_samples(samples: &mut Vec<BoundarySample>) {
    const CLOSE_NONFEATURE_MERGE_TOLERANCE_MM: f64 = 0.75;
    let structural =
        |sample: &BoundarySample| sample.point_name.is_some() || sample.inserted_feature.is_some();
    if samples.len() > 3 {
        let first_structural = structural(&samples[0]);
        let last_index = samples.len() - 1;
        let last_structural = structural(&samples[last_index]);
        if dist(samples[0].position, samples[last_index].position)
            < CLOSE_NONFEATURE_MERGE_TOLERANCE_MM
            && !(first_structural && last_structural)
        {
            if first_structural || !last_structural {
                let removed = samples.pop().expect("non-empty boundary");
                merge_sample(&mut samples[0], &removed);
            } else {
                let removed = samples.remove(0);
                let last_index = samples.len() - 1;
                merge_sample(&mut samples[last_index], &removed);
            }
        }
    }
    let mut index = 0usize;
    while samples.len() > 3 && index + 1 < samples.len() {
        let next = index + 1;
        if dist(samples[index].position, samples[next].position)
            >= CLOSE_NONFEATURE_MERGE_TOLERANCE_MM
        {
            index += 1;
            continue;
        }
        let index_structural = structural(&samples[index]);
        let next_structural = structural(&samples[next]);
        if index_structural && next_structural {
            index += 1;
            continue;
        }
        let remove = if index_structural && !next_structural {
            next
        } else if !index_structural && next_structural {
            index
        } else {
            next
        };
        let removed = samples.remove(remove);
        merge_sample(&mut samples[index], &removed);
    }
}

fn densify_boundary_samples(
    samples: &mut Vec<BoundarySample>,
    target_edge_length_mm: f64,
    max_output_vertices_per_piece: usize,
) -> KernelResult<()> {
    let mut intervals_by_index = Vec::with_capacity(samples.len());
    let mut required_len = samples.len();
    for index in 0..samples.len() {
        let current = samples[index].position;
        let next = samples[(index + 1) % samples.len()].position;
        let length = dist(current, next);
        if !length.is_finite() {
            return Err(KernelError::validation(
                "Cloth boundary edge lengths must be finite",
            ));
        }
        let ratio = length / target_edge_length_mm;
        if !ratio.is_finite() || ratio > max_output_vertices_per_piece as f64 {
            return Err(KernelError::validation(
                "Cloth boundary densification exceeds the bounded vertex budget",
            ));
        }
        let intervals = ratio.ceil().max(1.0) as usize;
        required_len = required_len.saturating_add(intervals.saturating_sub(1));
        if required_len > max_output_vertices_per_piece {
            return Err(KernelError::validation(
                "Cloth boundary densification exceeds the bounded vertex budget",
            ));
        }
        intervals_by_index.push(intervals);
    }

    let mut densified = Vec::with_capacity(required_len);
    for index in 0..samples.len() {
        let current = samples[index].clone();
        let next = samples[(index + 1) % samples.len()].clone();
        densified.push(current.clone());
        let intervals = intervals_by_index[index];
        for interval in 1..intervals {
            let fraction = interval as f64 / intervals as f64;
            densified.push(BoundarySample {
                position: lerp(current.position, next.position, fraction),
                edge_index: current.edge_index,
                point_name: None,
                roles: current.roles.clone(),
                inserted_feature: None,
            });
        }
    }
    *samples = densified;
    Ok(())
}

fn add_deterministic_interior_lattice(
    input: &mut ClothInput,
    boundary: &[BoundarySample],
    target_edge_length_mm: f64,
    max_output_vertices_per_piece: usize,
) -> KernelResult<()> {
    let polygon = polygon_positions(boundary);
    let min_x = polygon
        .iter()
        .map(|position| position.x)
        .fold(f64::INFINITY, f64::min);
    let max_x = polygon
        .iter()
        .map(|position| position.x)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_y = polygon
        .iter()
        .map(|position| position.y)
        .fold(f64::INFINITY, f64::min);
    let max_y = polygon
        .iter()
        .map(|position| position.y)
        .fold(f64::NEG_INFINITY, f64::max);
    if ![min_x, max_x, min_y, max_y]
        .iter()
        .all(|value| value.is_finite())
    {
        return Err(KernelError::validation(
            "Cloth boundary bounds must be finite",
        ));
    }
    let width_mm = max_x - min_x;
    let height_mm = max_y - min_y;
    if !width_mm.is_finite()
        || !height_mm.is_finite()
        || width_mm > MAX_CLOTH_PIECE_EXTENT_MM
        || height_mm > MAX_CLOTH_PIECE_EXTENT_MM
    {
        return Err(KernelError::validation(
            "Cloth piece extent exceeds the bounded 10000 mm garment-piece range",
        ));
    }
    let row_spacing = target_edge_length_mm * 0.866_025_403_784_438_6;
    let rows = (height_mm / row_spacing).ceil().max(0.0);
    let columns = (width_mm / target_edge_length_mm).ceil().max(0.0) + 1.0;
    if !rows.is_finite()
        || !columns.is_finite()
        || rows * columns > max_output_vertices_per_piece as f64
    {
        return Err(KernelError::validation(
            "Cloth interior lattice exceeds the bounded vertex budget",
        ));
    }
    let boundary_clearance = target_edge_length_mm * 0.3;
    let proximity = BoundaryProximityIndex::new(boundary, boundary_clearance);
    let mut row = 0usize;
    loop {
        let y = min_y + row_spacing * (row as f64 + 0.5);
        if y > max_y {
            break;
        }
        let x_offset = if row.is_multiple_of(2) {
            target_edge_length_mm * 0.5
        } else {
            target_edge_length_mm
        };
        let crossings = horizontal_crossings(&polygon, y);
        let mut column = 0usize;
        loop {
            let x = min_x + x_offset + target_edge_length_mm * column as f64;
            if x > max_x {
                break;
            }
            let position = Vec2::new(x, y);
            if inside_from_horizontal_crossings(x, &crossings)
                && !proximity.any_within_clearance(position)
            {
                input.add_vertex(
                    position,
                    InputVertexMeta {
                        kind: ClothVertexKind::Interior,
                        boundary_edge_index: None,
                        point_name: None,
                        feature_roles: Vec::new(),
                        feature: None,
                    },
                );
            }
            column += 1;
        }
        row += 1;
    }
    Ok(())
}

fn triangulate_piece_input(
    piece_id: &str,
    boundary_polygon: &[Vec2],
    input: ClothInput,
    options: ClothMeshOptions,
) -> KernelResult<TriangulatedPiece> {
    validate_constraint_intersections(piece_id, &input.positions, &input.constraints)?;
    if input.positions.len() >= options.max_output_vertices_per_piece {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" cloth input already exceeds the bounded vertex budget"
        )));
    }

    let points = input
        .positions
        .iter()
        .map(|position| Point2::new(position.x, position.y))
        .collect::<Vec<_>>();
    let mut conflicts = Vec::new();
    let mut cdt = ConstrainedDelaunayTriangulation::<Point2<f64>>::try_bulk_load_cdt(
        points,
        input.constraints.clone(),
        |edge| conflicts.push(edge),
    )
    .map_err(|error| {
        KernelError::validation(format!(
            "Piece \"{piece_id}\" constrained triangulation input is invalid: {error}"
        ))
    })?;
    if !conflicts.is_empty() {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" has conflicting cloth constraint edges"
        )));
    }

    // Interior density is supplied by the deterministic lattice above. Run a
    // zero-budget refinement pass only to reuse spade's constraint-aware outer-face
    // classification; the vertex budget check happens before any refinement mutation,
    // so platform-sensitive Steiner-point insertion ordering cannot affect topology.
    let refinement = cdt.refine(
        RefinementParameters::<f64>::new()
            .exclude_outer_faces(true)
            .with_angle_limit(AngleLimit::from_deg(0.0))
            .with_max_additional_vertices(0),
    );

    let excluded_faces = refinement
        .excluded_faces
        .iter()
        .copied()
        .collect::<HashSet<_>>();
    let mut extracted = Vec::new();
    for face in cdt.inner_faces() {
        if excluded_faces.contains(&face.fix()) {
            continue;
        }
        let positions = face.positions();
        let positions = positions.map(|point| Vec2::new(point.x, point.y));
        let centroid = scale(
            add(add(positions[0], positions[1]), positions[2]),
            1.0 / 3.0,
        );
        if point_in_polygon(centroid, boundary_polygon) {
            extracted.push(canonical_triangle(positions));
        }
    }
    extracted.sort_by_key(triangle_sort_key);
    extracted.dedup();
    if extracted.is_empty() {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" cloth triangulation contains no interior triangles (faces {}, excluded {})",
            cdt.inner_faces().count(),
            excluded_faces.len()
        )));
    }
    if extracted.len() > options.max_triangles_per_piece {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" cloth triangulation exceeds the bounded triangle budget"
        )));
    }

    let mut positions = Vec::<Vec2>::new();
    let mut triangles = Vec::<[usize; 3]>::new();
    let mut index_by_position = HashMap::<(u64, u64), usize>::new();
    for triangle_positions in extracted {
        let mut triangle = [0usize; 3];
        for (corner, position) in triangle_positions.iter().copied().enumerate() {
            let key = position_key(position);
            let index = if let Some(index) = index_by_position.get(&key).copied() {
                index
            } else {
                let index = positions.len();
                positions.push(position);
                index_by_position.insert(key, index);
                index
            };
            triangle[corner] = index;
        }
        triangles.push(triangle);
    }

    validate_no_close_positions(piece_id, &positions)?;
    let mut triangle_edges = HashSet::<[usize; 2]>::new();
    for triangle in &triangles {
        for edge in [[0, 1], [1, 2], [2, 0]] {
            let a = triangle[edge[0]];
            let b = triangle[edge[1]];
            triangle_edges.insert([a.min(b), a.max(b)]);
        }
    }
    let missing_constraint = input.constraints.iter().any(|constraint| {
        let a = input.positions[constraint[0]];
        let b = input.positions[constraint[1]];
        let Some(a_index) = index_by_position.get(&position_key(a)).copied() else {
            return true;
        };
        let Some(b_index) = index_by_position.get(&position_key(b)).copied() else {
            return true;
        };
        !triangle_edges.contains(&[a_index.min(b_index), a_index.max(b_index)])
    });
    if missing_constraint {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" cloth triangulation dropped a required boundary constraint edge"
        )));
    }
    let mut input_positions_by_key = HashMap::new();
    for (position, meta) in input.positions.iter().copied().zip(input.metas.iter()) {
        input_positions_by_key.insert(position_key(position), meta.clone());
    }
    let missing_input = input
        .positions
        .iter()
        .any(|position| !index_by_position.contains_key(&position_key(*position)));
    if missing_input {
        return Err(KernelError::validation(format!(
            "Piece \"{piece_id}\" cloth triangulation dropped a required feature vertex"
        )));
    }
    let metas = positions
        .iter()
        .map(|position| {
            input_positions_by_key
                .get(&position_key(*position))
                .cloned()
                .unwrap_or(InputVertexMeta {
                    kind: ClothVertexKind::Interior,
                    boundary_edge_index: None,
                    point_name: None,
                    feature_roles: Vec::new(),
                    feature: None,
                })
        })
        .collect::<Vec<_>>();

    Ok(TriangulatedPiece {
        positions,
        triangles,
        metas,
        index_by_position,
    })
}

fn triangle_area_positions(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs() * 0.5
}

fn build_rest_edges(
    piece_id: &str,
    positions: &[Vec2],
    triangles: &[[usize; 3]],
) -> KernelResult<Vec<ClothRestEdge>> {
    let mut incidence = BTreeMap::<(usize, usize), usize>::new();
    for triangle in triangles {
        for (a, b) in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            if a == b || a >= positions.len() || b >= positions.len() {
                return Err(KernelError::validation(format!(
                    "Piece \"{piece_id}\" cloth mesh contains an invalid triangle edge"
                )));
            }
            *incidence.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let mut edges = Vec::with_capacity(incidence.len());
    for ((a_vertex, b_vertex), count) in incidence {
        if count > 2 {
            return Err(KernelError::validation(format!(
                "Piece \"{piece_id}\" cloth mesh contains a non-manifold edge shared by {count} triangles"
            )));
        }
        let rest_length_mm = dist(positions[a_vertex], positions[b_vertex]);
        if !rest_length_mm.is_finite() || rest_length_mm <= EPSILON {
            return Err(KernelError::validation(format!(
                "Piece \"{piece_id}\" cloth mesh contains a zero-length or non-finite rest edge"
            )));
        }
        edges.push(ClothRestEdge {
            a_vertex,
            b_vertex,
            rest_length_mm,
            boundary: count == 1,
        });
    }
    Ok(edges)
}

fn cloth_mesh_statistics(
    positions: &[Vec2],
    triangles: &[[usize; 3]],
    metas: &[InputVertexMeta],
    material_axis_count: usize,
) -> KernelResult<ClothMeshStatistics> {
    let mut min_edge = f64::INFINITY;
    let mut max_edge = 0.0f64;
    let mut min_area = f64::INFINITY;
    let mut max_area = 0.0f64;
    let mut min_angle_degrees = 180.0f64;
    for triangle in triangles {
        let [a, b, c] = *triangle;
        let pa = positions[a];
        let pb = positions[b];
        let pc = positions[c];
        let lengths = [dist(pa, pb), dist(pb, pc), dist(pc, pa)];
        for length in lengths {
            if !length.is_finite() || length <= EPSILON {
                return Err(KernelError::validation(
                    "Cloth mesh contains a zero-length or non-finite edge",
                ));
            }
            min_edge = min_edge.min(length);
            max_edge = max_edge.max(length);
        }
        let area = triangle_area_positions(pa, pb, pc);
        if !area.is_finite() || area <= 1e-9 {
            return Err(KernelError::validation(format!(
                "Cloth mesh contains a zero-area or non-finite triangle: ({:.17},{:.17}) ({:.17},{:.17}) ({:.17},{:.17}) area {:.17}",
                pa.x, pa.y, pb.x, pb.y, pc.x, pc.y, area
            )));
        }
        min_area = min_area.min(area);
        max_area = max_area.max(area);
        let ab = lengths[0];
        let bc = lengths[1];
        let ca = lengths[2];
        let angles = [
            ((ab.powi(2) + ca.powi(2) - bc.powi(2)) / (2.0 * ab * ca))
                .clamp(-1.0, 1.0)
                .acos(),
            ((ab.powi(2) + bc.powi(2) - ca.powi(2)) / (2.0 * ab * bc))
                .clamp(-1.0, 1.0)
                .acos(),
            ((bc.powi(2) + ca.powi(2) - ab.powi(2)) / (2.0 * bc * ca))
                .clamp(-1.0, 1.0)
                .acos(),
        ];
        for angle in angles {
            min_angle_degrees = min_angle_degrees.min(angle.to_degrees());
        }
    }
    Ok(ClothMeshStatistics {
        vertex_count: positions.len(),
        triangle_count: triangles.len(),
        boundary_vertex_count: metas
            .iter()
            .filter(|meta| {
                matches!(
                    meta.kind,
                    ClothVertexKind::Boundary | ClothVertexKind::BoundaryFeature
                )
            })
            .count(),
        feature_vertex_count: metas
            .iter()
            .filter(|meta| {
                matches!(
                    meta.kind,
                    ClothVertexKind::BoundaryFeature | ClothVertexKind::InteriorFeature
                )
            })
            .count(),
        min_edge_length_mm: if min_edge.is_finite() { min_edge } else { 0.0 },
        max_edge_length_mm: max_edge,
        min_triangle_area_mm2: if min_area.is_finite() { min_area } else { 0.0 },
        max_triangle_area_mm2: max_area,
        min_triangle_angle_degrees: min_angle_degrees,
        uv_coverage_count: positions.len(),
        material_axis_coverage_count: material_axis_count,
    })
}

fn output_index(
    triangulated: &TriangulatedPiece,
    position: Vec2,
    piece_id: &str,
    feature: &str,
) -> KernelResult<usize> {
    triangulated
        .index_by_position
        .get(&position_key(position))
        .copied()
        .ok_or_else(|| {
            let nearest = triangulated
                .positions
                .iter()
                .copied()
                .min_by(|a, b| dist(*a, position).total_cmp(&dist(*b, position)));
            KernelError::validation(format!(
                "Piece \"{piece_id}\" cloth mesh is missing required {feature} vertex at ({:.17},{:.17}); nearest {:?} distance {:?}",
                position.x,
                position.y,
                nearest,
                nearest.map(|point| dist(point, position))
            ))
        })
}

fn provenance_from_meta(meta: &InputVertexMeta) -> ClothVertexProvenance {
    ClothVertexProvenance {
        kind: meta.kind,
        boundary_edge_index: meta.boundary_edge_index,
        point_name: meta.point_name.clone(),
        feature_roles: meta.feature_roles.clone(),
        feature: meta.feature.clone(),
    }
}

fn build_feature_coverage(
    piece: &Piece,
    boundary: &[BoundarySample],
    triangulated: &TriangulatedPiece,
    darts: &[DartGeometryPlan],
) -> KernelResult<Vec<ClothFeatureCoverage>> {
    let mut coverage = Vec::new();
    for role in FEATURE_ROLES {
        let mut vertex_indices = Vec::new();
        let mut edge_indices = BTreeSet::new();
        for sample in boundary {
            if sample.roles.iter().any(|candidate| candidate == role) {
                vertex_indices.push(output_index(
                    triangulated,
                    sample.position,
                    &piece.id,
                    role,
                )?);
                edge_indices.insert(sample.edge_index);
            }
        }
        vertex_indices.sort_unstable();
        vertex_indices.dedup();
        coverage.push(ClothFeatureCoverage {
            feature: role.to_string(),
            status: if vertex_indices.is_empty() {
                ClothFeatureStatus::NotPresent
            } else {
                ClothFeatureStatus::Covered
            },
            vertex_indices,
            boundary_edge_indices: edge_indices.into_iter().collect(),
            detail: None,
        });
    }

    let mut corner_indices = Vec::new();
    for sample in boundary {
        if sample.point_name.is_some() {
            corner_indices.push(output_index(
                triangulated,
                sample.position,
                &piece.id,
                "piece corner",
            )?);
        }
    }
    corner_indices.sort_unstable();
    corner_indices.dedup();
    coverage.push(ClothFeatureCoverage {
        feature: "piece-corners".to_string(),
        status: if corner_indices.is_empty() {
            ClothFeatureStatus::NotPresent
        } else {
            ClothFeatureStatus::Covered
        },
        vertex_indices: corner_indices,
        boundary_edge_indices: Vec::new(),
        detail: Some(
            "All named boundary through-points and corners are exact cloth vertices.".to_string(),
        ),
    });

    let mut dart_indices = Vec::new();
    let mut fold_indices = Vec::new();
    let mut construction_only_folds = 0usize;
    for dart in darts {
        for position in dart
            .leg_a_positions
            .iter()
            .chain(dart.leg_b_positions.iter())
            .copied()
        {
            dart_indices.push(output_index(
                triangulated,
                position,
                &piece.id,
                "dart intake",
            )?);
        }
        // Dart centre/fold construction lines lie inside the removed intake
        // opening for the canonical dart representations. They are retained in
        // source provenance and stitch metadata, but they are not cloth surface
        // vertices in the flat rest state.
        construction_only_folds += 1;
    }
    dart_indices.sort_unstable();
    dart_indices.dedup();
    fold_indices.sort_unstable();
    fold_indices.dedup();
    coverage.push(ClothFeatureCoverage {
        feature: "dart-intakes".to_string(),
        status: if dart_indices.is_empty() {
            ClothFeatureStatus::NotPresent
        } else {
            ClothFeatureStatus::Covered
        },
        vertex_indices: dart_indices,
        boundary_edge_indices: Vec::new(),
        detail: None,
    });
    coverage.push(ClothFeatureCoverage {
        feature: "dart-folds".to_string(),
        status: if !fold_indices.is_empty() {
            ClothFeatureStatus::Covered
        } else if construction_only_folds > 0 {
            ClothFeatureStatus::ConstructionOnly
        } else {
            ClothFeatureStatus::NotPresent
        },
        vertex_indices: fold_indices,
        boundary_edge_indices: Vec::new(),
        detail: (construction_only_folds > 0).then(|| {
            "Dart fold construction lines lie in the removed intake opening and are retained as construction metadata, not cloth vertices.".to_string()
        }),
    });
    Ok(coverage)
}

fn build_piece_mesh(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    piece: &Piece,
    assembly_piece: &PieceAssembly,
    joins: &[PairwiseJoin],
    options: ClothMeshOptions,
) -> KernelResult<PieceBuildResult> {
    let mut boundary = build_boundary_samples(definition, evaluation, piece, options.curve_steps)?;

    // Open dart intakes before sampling seam correspondence. Seam stitches belong
    // to the sewn outer boundary, not to the empty intake interval; removing
    // those arc intervals also prevents correspondence vertices from being
    // swallowed when an opening rewrites the boundary.
    let (mut dart_plans, dart_projections) =
        plan_piece_darts(evaluation, piece, assembly_piece, &mut boundary, options)?;
    let dart_root_pairs = dart_plans
        .iter()
        .filter_map(|dart| Some((*dart.leg_a_positions.last()?, *dart.leg_b_positions.last()?)))
        .collect::<Vec<_>>();

    let mut seam_positions = BTreeMap::<usize, Vec<Vec2>>::new();
    let mut seam_lengths = BTreeMap::<usize, f64>::new();
    let mut seam_fractions = BTreeMap::<usize, Vec<f64>>::new();
    for (span_index, span) in assembly_piece.seam_spans.iter().enumerate() {
        // A span may participate in several joins (the sleeve cap stitches to
        // both armscye halves). Insert the merged deduplicated fraction set in
        // ascending order - identical to the single-join insertion order for
        // canonical pairwise joins, preserving bit-identical output.
        let mut merged_fractions = joins
            .iter()
            .filter_map(|join| join.fractions_for_span(&assembly_piece.piece_id, span_index))
            .flatten()
            .copied()
            .collect::<Vec<_>>();
        merged_fractions.sort_by(f64::total_cmp);
        merged_fractions.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        if !merged_fractions.is_empty() {
            let fractions = &merged_fractions;
            let seam_polyline = cloth_resolution_seam_polyline(
                definition,
                evaluation,
                piece,
                assembly_piece,
                span,
                options.curve_steps,
            )?
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Piece \"{}\" is missing a cloth-resolution {} seam polyline",
                    piece.id, span.role
                ))
            })?;
            let (sewn_length, opening_intervals) = seam_layout_with_dart_openings(
                &seam_polyline,
                &dart_root_pairs,
                options.dart_root_projection_tolerance_mm,
            )?;
            let sampled_positions = positions_at_sewn_fractions(
                &seam_polyline,
                sewn_length,
                &opening_intervals,
                fractions,
            )?;
            let mut positions = Vec::new();
            for position in sampled_positions.iter().copied() {
                let (_, _, effective) =
                    insert_boundary_position(&mut boundary, position, 0.01, &span.role, None)?;
                positions.push(effective);
            }
            seam_positions.insert(span_index, positions);
            seam_lengths.insert(span_index, sewn_length);
            seam_fractions.insert(span_index, fractions.clone());
        }
    }

    simplify_close_nonfeature_boundary_samples(&mut boundary);
    simplify_nonfeature_boundary_shape(&mut boundary);
    simplify_close_nonfeature_boundary_samples(&mut boundary);
    densify_boundary_samples(
        &mut boundary,
        options.target_edge_length_mm,
        options.max_output_vertices_per_piece,
    )?;

    let mut input = ClothInput::new();
    let mut boundary_input_indices = Vec::new();
    for sample in &boundary {
        boundary_input_indices
            .push(input.add_vertex(sample.position, input_meta_for_boundary(sample)));
    }
    for index in 0..boundary_input_indices.len() {
        input.add_constraint(
            boundary_input_indices[index],
            boundary_input_indices[(index + 1) % boundary_input_indices.len()],
            &piece.id,
        )?;
    }
    add_deterministic_interior_lattice(
        &mut input,
        &boundary,
        options.target_edge_length_mm,
        options.max_output_vertices_per_piece,
    )?;

    let boundary_polygon = polygon_positions(&boundary);
    let triangulated = triangulate_piece_input(&piece.id, &boundary_polygon, input, options)?;

    let mut seam_vertices = BTreeMap::new();
    for (span_index, positions) in seam_positions {
        let mut indices = Vec::new();
        for position in positions {
            indices.push(output_index(
                &triangulated,
                position,
                &piece.id,
                &format!("span-{span_index}"),
            )?);
        }
        seam_vertices.insert(span_index, indices);
    }
    for dart in &mut dart_plans {
        for position in dart.leg_a_positions.iter().copied() {
            dart.leg_a_indices.push(output_index(
                &triangulated,
                position,
                &piece.id,
                "dart intake",
            )?);
        }
        for position in dart.leg_b_positions.iter().copied() {
            dart.leg_b_indices.push(output_index(
                &triangulated,
                position,
                &piece.id,
                "dart intake",
            )?);
        }
    }

    let grainline = piece.grainline.as_ref().ok_or_else(|| {
        KernelError::validation(format!(
            "Piece \"{}\" requires an explicit grainline for cloth material axes",
            piece.id
        ))
    })?;
    let grain_from = point_position(evaluation, &grainline.from)?;
    let grain_to = point_position(evaluation, &grainline.to)?;
    if !grain_from.x.is_finite()
        || !grain_from.y.is_finite()
        || !grain_to.x.is_finite()
        || !grain_to.y.is_finite()
    {
        return Err(KernelError::validation(format!(
            "Piece \"{}\" grainline has non-finite geometry",
            piece.id
        )));
    }
    let material_axis = normalize(sub(grain_to, grain_from)).map_err(|_| {
        KernelError::validation(format!(
            "Piece \"{}\" grainline is degenerate and cannot define cloth material axes",
            piece.id
        ))
    })?;
    let material_axes = vec![material_axis; triangulated.triangles.len()];
    let rest_edges = build_rest_edges(&piece.id, &triangulated.positions, &triangulated.triangles)?;
    let statistics = cloth_mesh_statistics(
        &triangulated.positions,
        &triangulated.triangles,
        &triangulated.metas,
        material_axes.len(),
    )?;
    let vertex_provenance = triangulated
        .metas
        .iter()
        .map(provenance_from_meta)
        .collect::<Vec<_>>();
    let triangle_provenance = triangulated
        .triangles
        .iter()
        .enumerate()
        .map(|(triangle_index, vertex_indices)| ClothTriangleProvenance {
            source_piece_id: piece.id.clone(),
            triangle_index,
            vertex_indices: *vertex_indices,
            feature_vertex_count: vertex_indices
                .iter()
                .filter(|index| {
                    matches!(
                        triangulated.metas[**index].kind,
                        ClothVertexKind::BoundaryFeature | ClothVertexKind::InteriorFeature
                    )
                })
                .count(),
        })
        .collect::<Vec<_>>();
    let feature_coverage = build_feature_coverage(piece, &boundary, &triangulated, &dart_plans)?;

    Ok(PieceBuildResult {
        mesh: ClothPieceMesh {
            piece_id: piece.id.clone(),
            piece_name: piece.name.clone(),
            region: assembly_piece.region,
            cut_quantity: piece.cut_quantity,
            mirror_pair: piece.mirror_pair,
            centre_point: assembly_piece.centre_point,
            horizontal_axis: assembly_piece.horizontal_axis,
            positions_mm: triangulated.positions.clone(),
            rest_edges,
            uvs_mm: triangulated.positions.clone(),
            triangles: triangulated.triangles.clone(),
            vertex_provenance,
            triangle_provenance,
            material_axes,
            feature_coverage,
            statistics,
        },
        seam_vertices,
        seam_lengths,
        seam_fractions,
        darts: dart_plans,
        dart_projections,
    })
}

/// Generalized pairwise join formation. Spans are collected across the whole
/// assembly and paired according to the role's pairing rule:
///
/// - cross-piece: exactly one span on each of exactly two distinct pieces.
///   Multi-span pieces or extra carriers are ambiguous and error rather than
///   guessing a pairing.
/// - intra-piece: exactly two spans on a single piece, joined to each other.
///
/// Absence of a role produces no join, matching historical optional-seam
/// behavior; canonical error semantics for partial coverage are preserved.
fn plan_pairwise_joins(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    assembly: &crate::assemble::GarmentAssembly,
    options: ClothMeshOptions,
) -> KernelResult<Vec<PairwiseJoin>> {
    use crate::assemble::PairingRule;
    let mut joins = Vec::new();
    for spec in SEAM_ROLES {
        // Collect (piece_index, span_index) carrying this role, in assembly
        // piece order then span order — deterministic formation order.
        let mut carriers: Vec<(usize, usize)> = Vec::new();
        for (piece_index, piece) in assembly.pieces.iter().enumerate() {
            for (span_index, span) in piece.seam_spans.iter().enumerate() {
                if span.role == spec.role {
                    carriers.push((piece_index, span_index));
                }
            }
        }
        if carriers.is_empty() {
            continue;
        }
        match spec.pairing {
            PairingRule::CrossPiece => {
                let mut piece_ids = carriers
                    .iter()
                    .map(|(piece_index, _)| *piece_index)
                    .collect::<Vec<_>>();
                piece_ids.sort_unstable();
                piece_ids.dedup();
                if piece_ids.len() == 1 && carriers.len() == 1 {
                    return Err(KernelError::validation(format!(
                        "{} seam coverage is ambiguous: only one garment piece carries the role",
                        spec.role
                    )));
                }
                if piece_ids.len() != 2 || carriers.len() != 2 {
                    return Err(KernelError::validation(format!(
                        "{} seam pairing is ambiguous: {} spans across {} pieces carry the role",
                        spec.role,
                        carriers.len(),
                        piece_ids.len()
                    )));
                }
                let mut ordered = carriers.clone();
                ordered.sort_by_key(|(piece_index, _)| {
                    match assembly.pieces[*piece_index].region {
                        PieceRegion::Back => 0,
                        PieceRegion::Front => 1,
                        PieceRegion::Component => 2,
                    }
                });
                let (a_piece, a_span) = ordered[0];
                let (b_piece, b_span) = ordered[1];
                joins.push(plan_span_pair(
                    &assembly.pieces[a_piece],
                    a_span,
                    &assembly.pieces[b_piece],
                    b_span,
                    spec.role,
                    options,
                )?);
            }
            PairingRule::IntraPiece => {
                let mut by_piece: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
                for (piece_index, span_index) in carriers {
                    by_piece.entry(piece_index).or_default().push(span_index);
                }
                for (piece_index, span_indices) in by_piece {
                    if span_indices.len() != 2 {
                        return Err(KernelError::validation(format!(
                            "{} seam pairing is ambiguous: piece \"{}\" carries {} spans of the role",
                            spec.role,
                            assembly.pieces[piece_index].piece_id,
                            span_indices.len()
                        )));
                    }
                    let piece = &assembly.pieces[piece_index];
                    joins.push(plan_span_pair(
                        piece,
                        span_indices[0],
                        piece,
                        span_indices[1],
                        spec.role,
                        options,
                    )?);
                }
            }
            PairingRule::Ring => {
                // Ring correspondence is assembled by plan_ring_joins below:
                // pairwise formation does not apply because the continuous
                // component span stitches to host spans across two pieces.
            }
        }
    }
    joins.extend(plan_ring_joins(definition, evaluation, assembly, options)?);
    Ok(joins)
}

/// Ring join formation: one continuous component span (the sleeve cap)
/// stitched to host armscye halves across the back and front pieces,
/// segmented at authored notch landmarks. Produces one pairwise join per
/// host piece with piecewise fraction correspondence. Absent or partial
/// ring carriers produce no joins, matching optional-seam absence semantics.
fn plan_ring_joins(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    assembly: &crate::assemble::GarmentAssembly,
    options: ClothMeshOptions,
) -> KernelResult<Vec<PairwiseJoin>> {
    use crate::assemble::PairingRule;
    let mut joins = Vec::new();
    for spec in SEAM_ROLES {
        if spec.pairing != PairingRule::Ring {
            continue;
        }
        // Component pieces carry the continuous attached span (the sleeve
        // cap); back/front pieces carry the host ring halves.
        let mut caps: Vec<(usize, usize)> = Vec::new();
        let mut back_hosts: Vec<(usize, usize)> = Vec::new();
        let mut front_hosts: Vec<(usize, usize)> = Vec::new();
        for (piece_index, piece) in assembly.pieces.iter().enumerate() {
            for (span_index, span) in piece.seam_spans.iter().enumerate() {
                if span.role != spec.role {
                    continue;
                }
                match piece.region {
                    PieceRegion::Component => caps.push((piece_index, span_index)),
                    PieceRegion::Back => back_hosts.push((piece_index, span_index)),
                    PieceRegion::Front => front_hosts.push((piece_index, span_index)),
                }
            }
        }
        if caps.is_empty() && back_hosts.is_empty() && front_hosts.is_empty() {
            continue;
        }
        if caps.is_empty() {
            // Host armscye without an attached component is the normal
            // sleeveless garment: no ring joins, matching optional-seam
            // absence semantics.
            continue;
        }
        if caps.len() != 1 || back_hosts.len() != 1 || front_hosts.len() != 1 {
            return Err(KernelError::validation(format!(
                "{} ring pairing is ambiguous: {} component spans, {} back spans, {} front spans carry the role",
                spec.role,
                caps.len(),
                back_hosts.len(),
                front_hosts.len()
            )));
        }
        let (cap_piece_index, cap_span_index) = caps[0];
        let cap_piece = &assembly.pieces[cap_piece_index];
        let cap_span = cap_piece.seam_spans[cap_span_index].clone();
        for host in [back_hosts[0], front_hosts[0]] {
            let (host_piece_index, host_span_index) = host;
            let host_piece = &assembly.pieces[host_piece_index];
            let host_span = host_piece.seam_spans[host_span_index].clone();
            let is_front = host_piece.region == PieceRegion::Front;
            joins.push(plan_ring_join_pair(
                definition,
                evaluation,
                cap_piece,
                cap_span_index,
                &cap_span,
                host_piece,
                host_span_index,
                &host_span,
                is_front,
                spec.role,
                options,
            )?);
        }
    }
    Ok(joins)
}

/// Cumulative arc lengths along a polyline.
fn cumulative_arcs(polyline: &[Vec2]) -> Vec<f64> {
    let mut arcs = Vec::with_capacity(polyline.len());
    arcs.push(0.0);
    for index in 1..polyline.len() {
        let step = crate::geometry::len(sub(polyline[index], polyline[index - 1]));
        arcs.push(arcs[index - 1] + step);
    }
    arcs
}

/// Arc position of the closest projection of a point onto the polyline, or
/// None when the projection is farther than `tolerance` from the polyline.
fn arc_at_projection(polyline: &[Vec2], arcs: &[f64], point: Vec2, tolerance: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for index in 0..polyline.len().saturating_sub(1) {
        let a = polyline[index];
        let b = polyline[index + 1];
        let ab = sub(b, a);
        let segment_length = crate::geometry::len(ab);
        if segment_length <= EPSILON {
            continue;
        }
        let t = (((point.x - a.x) * ab.x + (point.y - a.y) * ab.y)
            / (segment_length * segment_length))
            .clamp(0.0, 1.0);
        let projection = crate::geometry::add(a, crate::geometry::scale(ab, t));
        let distance = crate::geometry::len(sub(point, projection));
        let arc = arcs[index] + t * segment_length;
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, arc));
        }
    }
    best.and_then(|(distance, arc)| (distance <= tolerance).then_some(arc))
}

/// Landmark arc positions on one host armscye half: the authored notch
/// anchor plus the shoulder/side junction endpoints.
struct RingLandmarks {
    notch_arc: f64,
    shoulder_arc: f64,
    side_arc: f64,
}

fn host_ring_landmarks(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    span: &crate::assemble::SeamSpan,
) -> KernelResult<RingLandmarks> {
    let polyline = &span.flat_polyline;
    let arcs = cumulative_arcs(polyline);
    let total = *arcs.last().unwrap_or(&0.0);
    let tolerance = total.max(1.0) * 0.02;
    let mut notch_arc = None;
    let mut shoulder_point: Option<Vec2> = None;
    let mut side_point: Option<Vec2> = None;
    for (name, point) in &evaluation.points {
        let roles = definition
            .points
            .get(name)
            .map(|decl| decl.roles.iter().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if !roles.contains(&"armscye") {
            continue;
        }
        let Some(arc) = arc_at_projection(polyline, &arcs, *point, tolerance) else {
            continue;
        };
        if roles.contains(&"notch") && notch_arc.is_none() {
            notch_arc = Some(arc);
        }
        if roles.contains(&"shoulder") {
            shoulder_point = Some(*point);
        }
        if roles.contains(&"side-seam") {
            side_point = Some(*point);
        }
    }
    let notch_arc = notch_arc.ok_or_else(|| {
        KernelError::validation("armscye host span is missing its authored notch anchor")
    })?;
    let endpoint_arc = |target: Option<Vec2>, label: &str| -> KernelResult<f64> {
        let target = target.ok_or_else(|| {
            KernelError::validation(format!(
                "armscye host span is missing its {label} junction point"
            ))
        })?;
        let start = polyline[0];
        let end = polyline[polyline.len() - 1];
        let start_distance = crate::geometry::len(sub(target, start));
        let end_distance = crate::geometry::len(sub(target, end));
        Ok(if start_distance <= end_distance {
            0.0
        } else {
            total
        })
    };
    Ok(RingLandmarks {
        notch_arc,
        shoulder_arc: endpoint_arc(shoulder_point, "shoulder")?,
        side_arc: endpoint_arc(side_point, "side-seam")?,
    })
}

/// Cap landmark arcs: front/back notch anchors discriminated by authored
/// roles plus the shoulder top anchor.
struct CapLandmarks {
    front_notch_arc: f64,
    back_notch_arc: f64,
    top_arc: f64,
    total: f64,
}

fn cap_ring_landmarks(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    span: &crate::assemble::SeamSpan,
) -> KernelResult<CapLandmarks> {
    let polyline = &span.flat_polyline;
    let arcs = cumulative_arcs(polyline);
    let total = *arcs.last().unwrap_or(&0.0);
    let tolerance = total.max(1.0) * 0.02;
    let mut front_notch_arc = None;
    let mut back_notch_arc = None;
    let mut top_arc = None;
    for (name, point) in &evaluation.points {
        let roles = definition
            .points
            .get(name)
            .map(|decl| decl.roles.iter().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or_default();
        if !roles.contains(&"armscye") {
            continue;
        }
        let Some(arc) = arc_at_projection(polyline, &arcs, *point, tolerance) else {
            continue;
        };
        if roles.contains(&"front-armscye") && roles.contains(&"notch") {
            front_notch_arc = Some(arc);
        }
        if roles.contains(&"back-armscye") && roles.contains(&"notch") {
            back_notch_arc = Some(arc);
        }
        if roles.contains(&"shoulder") {
            top_arc = Some(arc);
        }
    }
    Ok(CapLandmarks {
        front_notch_arc: front_notch_arc.ok_or_else(|| {
            KernelError::validation("sleeve cap is missing its front notch anchor")
        })?,
        back_notch_arc: back_notch_arc.ok_or_else(|| {
            KernelError::validation("sleeve cap is missing its back notch anchor")
        })?,
        top_arc: top_arc
            .ok_or_else(|| KernelError::validation("sleeve cap is missing its shoulder anchor"))?,
        total,
    })
}

/// Piecewise ring correspondence between the continuous cap span and one
/// host armscye half. Cap knots for the front half run underarm endpoint,
/// front notch, shoulder top; for the back half they run shoulder top, back
/// notch, underarm endpoint. Host knots run side junction, notch, shoulder
/// junction. Sampling is per segment proportional to cap segment length, so
/// landmark knots are exact mesh vertices on both sides and ease distributes
/// within each segment by normalized arc length.
#[allow(clippy::too_many_arguments)]
fn plan_ring_join_pair(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    cap_piece: &PieceAssembly,
    cap_span_index: usize,
    cap_span: &crate::assemble::SeamSpan,
    host_piece: &PieceAssembly,
    host_span_index: usize,
    host_span: &crate::assemble::SeamSpan,
    is_front: bool,
    role: &str,
    options: ClothMeshOptions,
) -> KernelResult<PairwiseJoin> {
    let cap = cap_ring_landmarks(definition, evaluation, cap_span)?;
    let host = host_ring_landmarks(definition, evaluation, host_span)?;
    let cap_total = cap.total;
    let host_total = polyline_length(&host_span.flat_polyline);
    if cap_total <= EPSILON || host_total <= EPSILON {
        return Err(KernelError::validation(format!(
            "{role} ring span is zero length"
        )));
    }

    // The front underarm endpoint lies outside the notch-to-notch interval
    // on the front notch's side of the cap ring.
    let (front_end_arc, back_end_arc) = if cap.front_notch_arc < cap.back_notch_arc {
        (0.0, cap_total)
    } else {
        (cap_total, 0.0)
    };

    let (cap_knots, host_knots) = if is_front {
        (
            vec![front_end_arc, cap.front_notch_arc, cap.top_arc],
            vec![host.side_arc, host.notch_arc, host.shoulder_arc],
        )
    } else {
        (
            vec![cap.top_arc, cap.back_notch_arc, back_end_arc],
            vec![host.shoulder_arc, host.notch_arc, host.side_arc],
        )
    };

    // Per-segment sampling proportional to cap segment length; knots are
    // shared segment endpoints and deduplicated after sorting.
    let mut cap_arcs: Vec<f64> = Vec::new();
    let mut host_arcs: Vec<f64> = Vec::new();
    for segment in 0..2 {
        let cap_a = cap_knots[segment];
        let cap_b = cap_knots[segment + 1];
        let host_a = host_knots[segment];
        let host_b = host_knots[segment + 1];
        let segment_length = (cap_b - cap_a).abs();
        let samples = sample_count_for_length(
            segment_length,
            options.target_edge_length_mm,
            options.max_stitch_samples,
        )?;
        for step in 0..samples {
            let t = step as f64 / (samples - 1).max(1) as f64;
            cap_arcs.push(cap_a + (cap_b - cap_a) * t);
            host_arcs.push(host_a + (host_b - host_a) * t);
        }
    }

    let mut order: Vec<usize> = (0..cap_arcs.len()).collect();
    order.sort_by(|a, b| {
        cap_arcs[*a]
            .partial_cmp(&cap_arcs[*b])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut sorted_cap: Vec<f64> = Vec::new();
    let mut sorted_host: Vec<f64> = Vec::new();
    for index in order {
        if sorted_cap
            .last()
            .is_some_and(|last| (cap_arcs[index] - *last).abs() < 1e-9)
        {
            continue;
        }
        sorted_cap.push(cap_arcs[index]);
        sorted_host.push(host_arcs[index]);
    }

    let cap_fractions = sorted_cap
        .iter()
        .map(|arc| (arc / cap_total).clamp(0.0, 1.0))
        .collect::<Vec<_>>();
    let host_fractions = sorted_host
        .iter()
        .map(|arc| (arc / host_total).clamp(0.0, 1.0))
        .collect::<Vec<_>>();

    Ok(PairwiseJoin {
        role: role.to_string(),
        a_piece_id: cap_piece.piece_id.clone(),
        a_span_index: cap_span_index,
        b_piece_id: host_piece.piece_id.clone(),
        b_span_index: host_span_index,
        a_fractions: cap_fractions,
        b_fractions: host_fractions,
    })
}

fn plan_span_pair(
    a_piece: &PieceAssembly,
    a_span_index: usize,
    b_piece: &PieceAssembly,
    b_span_index: usize,
    role: &str,
    options: ClothMeshOptions,
) -> KernelResult<PairwiseJoin> {
    let a_span = &a_piece.seam_spans[a_span_index];
    let b_span = &b_piece.seam_spans[b_span_index];
    let a_length = polyline_length(&a_span.flat_polyline);
    let b_length = polyline_length(&b_span.flat_polyline);
    if a_length <= EPSILON || b_length <= EPSILON {
        return Err(KernelError::validation(format!(
            "{} seam span is zero length",
            role
        )));
    }
    let samples = sample_count_for_length(
        a_length.max(b_length),
        options.target_edge_length_mm,
        options.max_stitch_samples,
    )?;
    Ok(PairwiseJoin {
        role: role.to_string(),
        a_piece_id: a_piece.piece_id.clone(),
        a_span_index,
        b_piece_id: b_piece.piece_id.clone(),
        b_span_index,
        a_fractions: fractions_for_samples(samples),
        b_fractions: fractions_for_samples(samples),
    })
}

fn build_instances(pieces: &[ClothPieceMesh]) -> Vec<ClothPieceInstance> {
    let mut instances = Vec::new();
    for piece in pieces {
        instances.push(ClothPieceInstance {
            instance_id: format!("{}-right", piece.piece_id),
            source_piece_id: piece.piece_id.clone(),
            side: PreviewSide::Right,
            mirrored_across_centre: false,
            centre_point: piece.centre_point,
            horizontal_axis: piece.horizontal_axis,
        });
        if piece.mirror_pair && piece.cut_quantity > 1 {
            instances.push(ClothPieceInstance {
                instance_id: format!("{}-left", piece.piece_id),
                source_piece_id: piece.piece_id.clone(),
                side: PreviewSide::Left,
                mirrored_across_centre: true,
                centre_point: piece.centre_point,
                horizontal_axis: piece.horizontal_axis,
            });
        }
    }
    instances
}

fn build_seam_stitch_sets(
    joins: &[PairwiseJoin],
    builds: &[PieceBuildResult],
    options: ClothMeshOptions,
) -> KernelResult<Vec<ClothStitchSet>> {
    let mut sets = Vec::new();
    for join in joins {
        let role = &join.role;
        let back = builds
            .iter()
            .find(|build| build.mesh.piece_id == join.a_piece_id)
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Missing generated cloth piece \"{}\" for {} join",
                    join.a_piece_id, role
                ))
            })?;
        let front = builds
            .iter()
            .find(|build| build.mesh.piece_id == join.b_piece_id)
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Missing generated cloth piece \"{}\" for {} join",
                    join.b_piece_id, role
                ))
            })?;
        // Resolve the join's own fraction sequences against the span's
        // inserted vertices. Inserted lists are supersets for spans shared
        // across several joins (the sleeve cap), keyed by ascending merged
        // fractions; canonical single-join spans resolve to the full list in
        // insertion order, preserving historical pairing exactly.
        let resolve = |build: &PieceBuildResult,
                       span_index: usize,
                       fractions: &[f64],
                       piece_id: &str|
         -> KernelResult<Vec<usize>> {
            let inserted_fractions = build
                .seam_fractions
                .get(&span_index)
                .cloned()
                .unwrap_or_default();
            let inserted_vertices = build
                .seam_vertices
                .get(&span_index)
                .cloned()
                .unwrap_or_default();
            let mut resolved = Vec::with_capacity(fractions.len());
            for fraction in fractions {
                let position = inserted_fractions
                    .iter()
                    .position(|candidate| (*candidate - *fraction).abs() < 1e-9)
                    .ok_or_else(|| {
                        KernelError::validation(format!(
                            "Piece \"{piece_id}\" is missing an inserted vertex for {} join fraction {fraction}",
                            role
                        ))
                    })?;
                resolved.push(inserted_vertices[position]);
            }
            Ok(resolved)
        };
        let back_indices = resolve(back, join.a_span_index, &join.a_fractions, &join.a_piece_id)?;
        let front_indices = resolve(
            front,
            join.b_span_index,
            &join.b_fractions,
            &join.b_piece_id,
        )?;
        if back_indices.len() != front_indices.len() {
            return Err(KernelError::validation(format!(
                "{} stitch correspondence sample counts do not match",
                role
            )));
        }
        let a_length = back
            .seam_lengths
            .get(&join.a_span_index)
            .copied()
            .unwrap_or(0.0);
        let b_length = front
            .seam_lengths
            .get(&join.b_span_index)
            .copied()
            .unwrap_or(0.0);
        let fractions = join.a_fractions.clone();
        let mut pairs = Vec::new();
        for (index, (a_vertex, b_vertex)) in
            back_indices.iter().zip(front_indices.iter()).enumerate()
        {
            let normalized = fractions.get(index).copied().unwrap_or(0.0);
            pairs.push(ClothStitchPair {
                a_piece_id: back.mesh.piece_id.clone(),
                a_vertex: *a_vertex,
                b_piece_id: front.mesh.piece_id.clone(),
                b_vertex: *b_vertex,
                normalized_position: normalized,
                a_arc_mm: normalized * a_length,
                b_arc_mm: normalized * b_length,
                rest_length_mm: options.stitch_rest_length_mm,
            });
        }
        sets.push(ClothStitchSet {
            role: role.clone(),
            dart_tip_point: None,
            a_piece_id: back.mesh.piece_id.clone(),
            b_piece_id: front.mesh.piece_id.clone(),
            a_length_mm: a_length,
            b_length_mm: b_length,
            ease_mm: a_length - b_length,
            distribution: StitchLengthDistribution::NormalizedArcLength,
            instantiate_for_mirror_pairs: true,
            pairs,
        });
    }
    // Canonical-order-preserving sort: dart sets first, then seam joins in
    // SEAM_ROLES table order. Stable sort keeps insertion order within equal
    // keys, matching the historical enum-discriminant ordering exactly.
    let role_order = |role: &str| -> usize {
        if role == "dart" {
            return 0;
        }
        crate::assemble::SEAM_ROLES
            .iter()
            .position(|spec| spec.role == role)
            .map(|position| position + 1)
            .unwrap_or(usize::MAX)
    };
    sets.sort_by_key(|set| role_order(&set.role));
    Ok(sets)
}

fn build_dart_stitch_sets(
    pieces: &[PieceBuildResult],
    options: ClothMeshOptions,
) -> KernelResult<Vec<ClothStitchSet>> {
    let mut sets = Vec::new();
    for piece in pieces {
        for dart in &piece.darts {
            if dart.leg_a_indices.len() != dart.leg_b_indices.len() {
                return Err(KernelError::validation(format!(
                    "Dart intake tip \"{}\" has mismatched stitch sample counts",
                    dart.tip_point
                )));
            }
            let sample_count = dart.leg_a_indices.len();
            let mut pairs = Vec::new();
            for index in 0..sample_count {
                let a_vertex = dart.leg_a_indices[index];
                let b_vertex = dart.leg_b_indices[index];
                if a_vertex == b_vertex {
                    continue;
                }
                let normalized = if sample_count <= 1 {
                    0.0
                } else {
                    index as f64 / (sample_count - 1) as f64
                };
                pairs.push(ClothStitchPair {
                    a_piece_id: piece.mesh.piece_id.clone(),
                    a_vertex,
                    b_piece_id: piece.mesh.piece_id.clone(),
                    b_vertex,
                    normalized_position: normalized,
                    a_arc_mm: normalized * dart.length_a_mm,
                    b_arc_mm: normalized * dart.length_b_mm,
                    rest_length_mm: options.stitch_rest_length_mm,
                });
            }
            if pairs.is_empty() {
                return Err(KernelError::validation(format!(
                    "Dart intake tip \"{}\" produced no usable stitch correspondence",
                    dart.tip_point
                )));
            }
            sets.push(ClothStitchSet {
                role: "dart".to_string(),
                dart_tip_point: Some(dart.tip_point.clone()),
                a_piece_id: piece.mesh.piece_id.clone(),
                b_piece_id: piece.mesh.piece_id.clone(),
                a_length_mm: dart.length_a_mm,
                b_length_mm: dart.length_b_mm,
                ease_mm: dart.length_a_mm - dart.length_b_mm,
                distribution: StitchLengthDistribution::NormalizedArcLength,
                instantiate_for_mirror_pairs: true,
                pairs,
            });
        }
    }
    Ok(sets)
}

fn cloth_form_artifact(form: &DressForm) -> KernelResult<ClothFormArtifact> {
    let (z_min_mm, z_max_mm) = form.z_range().ok_or_else(|| {
        KernelError::validation("Dress form requires collision levels for cloth meshing")
    })?;
    Ok(ClothFormArtifact {
        levels: form
            .levels
            .iter()
            .map(|level| ClothFormLevel {
                name: level.name.clone(),
                z_mm: level.z_mm,
                circumference_mm: level.circumference_mm,
            })
            .collect(),
        depth_to_width_ratio: form.depth_to_width_ratio,
        z_min_mm,
        z_max_mm,
        representation: "continuous interpolated elliptical sections with flat elliptical end caps; clearance is a deterministic ray-based millimetre approximation on sloped sections".to_string(),
    })
}

fn collision_probe_diagnostics(form: &DressForm) -> KernelResult<Vec<CollisionProbeDiagnostic>> {
    let mut probes = Vec::new();
    let mut zs = form
        .levels
        .iter()
        .map(|level| (level.name.clone(), level.z_mm))
        .collect::<Vec<_>>();
    for pair in form.levels.windows(2) {
        zs.push((
            format!("{}-{}-midpoint", pair[0].name, pair[1].name),
            (pair[0].z_mm + pair[1].z_mm) * 0.5,
        ));
    }
    zs.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    zs.dedup_by(|a, b| (a.1 - b.1).abs() <= 1e-9 && a.0 == b.0);
    let (z_min, z_max) = form.z_range().ok_or_else(|| {
        KernelError::validation("Dress form requires collision levels for cloth probes")
    })?;
    for (level_name, z) in zs {
        let section = form.section_at_z(z);
        let interior_z = if (z - z_min).abs() <= 1e-9 {
            z_min + 1.0
        } else if (z - z_max).abs() <= 1e-9 {
            z_max - 1.0
        } else {
            z
        };
        for (suffix, point) in [
            (
                "inside-centre",
                crate::form::Vec3::new(0.0, 0.0, interior_z),
            ),
            (
                "surface-right",
                crate::form::Vec3::new(section.radius_x_mm, 0.0, z),
            ),
            (
                "outside-right",
                crate::form::Vec3::new(section.radius_x_mm + 10.0, 0.0, z),
            ),
        ] {
            probes.push(CollisionProbeDiagnostic {
                label: format!("{level_name}-{suffix}"),
                result: form.collision_query(point)?,
            });
        }
    }
    Ok(probes)
}

fn validate_rapier_contract(
    artifact: &GarmentClothArtifact,
) -> KernelResult<DependencyValidationDiagnostics> {
    use rapier_cloth_core::{mesh::Stitch as RapierStitch, ClothMesh as RapierClothMesh};

    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    let mut axes = Vec::new();
    let mut piece_offsets = BTreeMap::new();
    for piece in &artifact.pieces {
        let offset = positions.len() as u32;
        piece_offsets.insert(piece.piece_id.clone(), offset);
        positions.extend(piece.positions_mm.iter().map(|position| {
            rapier_cloth_core::Vec3::new(position.x * 0.001, position.y * 0.001, 0.0)
        }));
        triangles.extend(piece.triangles.iter().map(|triangle| {
            [
                triangle[0] as u32 + offset,
                triangle[1] as u32 + offset,
                triangle[2] as u32 + offset,
            ]
        }));
        axes.extend(
            piece
                .material_axes
                .iter()
                .map(|axis| rapier_cloth_core::Vec3::new(axis.x, axis.y, 0.0)),
        );
    }
    let mut mesh = RapierClothMesh::new(positions, triangles).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected the generated cloth topology: {error}"
        ))
    })?;
    mesh.set_material_axes(Some(axes)).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected cloth material axes: {error}"
        ))
    })?;
    mesh.scale_edge_compliance_by_material_axes(0.8, 1.2)
        .map_err(|error| {
            KernelError::validation(format!(
                "rapier-cloth-core rejected directional stretch scaling: {error}"
            ))
        })?;
    mesh.scale_hinge_stiffness(|_| 1.0).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected hinge stiffness scaling: {error}"
        ))
    })?;
    let mut stitches = Vec::new();
    for set in &artifact.stitch_sets {
        let a_offset = piece_offsets.get(&set.a_piece_id).copied().ok_or_else(|| {
            KernelError::validation("Stitch set references an unknown cloth piece")
        })?;
        let b_offset = piece_offsets.get(&set.b_piece_id).copied().ok_or_else(|| {
            KernelError::validation("Stitch set references an unknown cloth piece")
        })?;
        for pair in &set.pairs {
            stitches.push(RapierStitch {
                vertices: [
                    pair.a_vertex as u32 + a_offset,
                    pair.b_vertex as u32 + b_offset,
                ],
                rest_length: pair.rest_length_mm * 0.001,
                compliance: None,
            });
        }
    }
    let stitch_count = stitches.len();
    mesh.add_stitches(stitches).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected generated stitch correspondence: {error}"
        ))
    })?;
    if mesh.stitches().len() != stitch_count {
        return Err(KernelError::validation(
            "rapier-cloth-core did not retain the generated stitch count",
        ));
    }

    Ok(DependencyValidationDiagnostics {
        spade_version: "2.15.1".to_string(),
        spade_validated: true,
        spade_method: "boundary-conforming constrained Delaunay triangulation over exact boundary/feature vertices plus a deterministic interior lattice; spade Steiner refinement is intentionally not used because platform-sensitive floating-point insertion decisions can alter topology".to_string(),
        rapier_cloth_core_version: "0.4.0".to_string(),
        rapier_mesh_validated: true,
        rapier_material_axes_validated: true,
        rapier_directional_stretch_scaling_validated: true,
        rapier_hinge_scaling_validated: true,
        rapier_stitch_consumption_validated: true,
        independent_shear_support: "approximated-by-directional-edge-compliance; no calibrated independent continuum shear parameter in the XPBD path".to_string(),
        implicit_shell_feature_compiled: false,
        implicit_shell_note: "optional implicit-shell compile probes passed for native f64 and wasm32 during dependency evaluation, but the feature is not committed because its faer/gemm transitive tree currently imports unmaintained paste 1.0.15 and fails the strict cargo-audit gate; N9 therefore starts with the validated portable XPBD path".to_string(),
    })
}

pub fn generate_cloth_garment(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    form: &DressForm,
    options: ClothMeshOptions,
) -> KernelResult<GarmentClothResult> {
    options.validate()?;
    let assembly = assemble_garment(definition, evaluation)?;
    let joins = plan_pairwise_joins(definition, evaluation, &assembly, options)?;
    if !joins.iter().any(|join| join.role == "side-seam") {
        return Err(KernelError::validation(
            "Canonical cloth meshing requires side-seam coverage on both pieces",
        ));
    }

    let mut builds = Vec::new();
    let mut dart_projections = Vec::new();
    for assembly_piece in &assembly.pieces {
        let piece = definition
            .pieces
            .iter()
            .find(|piece| piece.id == assembly_piece.piece_id)
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Assembly references unknown piece \"{}\"",
                    assembly_piece.piece_id
                ))
            })?;
        let build = build_piece_mesh(
            definition,
            evaluation,
            piece,
            assembly_piece,
            &joins,
            options,
        )?;
        dart_projections.extend(build.dart_projections.clone());
        builds.push(build);
    }
    let mut stitch_sets = build_seam_stitch_sets(&joins, &builds, options)?;
    stitch_sets.extend(build_dart_stitch_sets(&builds, options)?);

    let pieces = builds
        .iter()
        .map(|build| build.mesh.clone())
        .collect::<Vec<_>>();
    let instances = build_instances(&pieces);
    let artifact = GarmentClothArtifact {
        artifact_version: 1,
        canonical_units: "mm".to_string(),
        pieces,
        instances,
        stitch_sets,
        form: cloth_form_artifact(form)?,
        material_axis_convention: "warp is the oriented grainline from-point to to-point in source flat rest space; the cross-grain direction is perpendicular; XPBD treats axes as unsigned; mirrored instances reflect axes through the centre line and reverse triangle winding when instantiated".to_string(),
        dart_opening_convention: "dart intake width is never subtracted or pre-closed; boundary-authored darts remain open notches, while interior dart intakes are routed into the rest-mesh boundary as open root-to-tip-to-root openings whose leg correspondence is closed only by stitch data; dart centre-fold construction lines inside the removed opening are provenance metadata rather than cloth surface vertices".to_string(),
    };
    let dependency_validation = validate_rapier_contract(&artifact)?;
    let collision_probes = collision_probe_diagnostics(form)?;
    Ok(GarmentClothResult {
        artifact,
        diagnostics: ClothDiagnostics {
            dependency_validation,
            collision_probes,
            dart_projections,
            artifact_json_bytes: 0,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloth_mesh_statistics_rejects_degenerate_triangles() {
        let positions = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(20.0, 0.0),
        ];
        let metas = vec![
            InputVertexMeta {
                kind: ClothVertexKind::Interior,
                boundary_edge_index: None,
                point_name: None,
                feature_roles: Vec::new(),
                feature: None,
            };
            3
        ];
        let error = cloth_mesh_statistics(&positions, &[[0, 1, 2]], &metas, 1)
            .expect_err("collinear triangles must be rejected");
        assert!(error.to_string().contains("zero-area"));
    }

    #[test]
    fn cloth_constraints_reject_crossing_edges_and_zero_lengths() {
        let positions = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(10.0, 10.0),
            Vec2::new(0.0, 10.0),
            Vec2::new(10.0, 0.0),
        ];
        let error = validate_constraint_intersections("test-piece", &positions, &[[0, 1], [2, 3]])
            .expect_err("crossing constraints must be rejected");
        assert!(error.to_string().contains("intersecting"));

        let mut input = ClothInput::new();
        let index = input.add_vertex(
            Vec2::new(0.0, 0.0),
            InputVertexMeta {
                kind: ClothVertexKind::Boundary,
                boundary_edge_index: None,
                point_name: None,
                feature_roles: Vec::new(),
                feature: None,
            },
        );
        let error = input
            .add_constraint(index, index, "test-piece")
            .expect_err("zero-length constraints must be rejected");
        assert!(error.to_string().contains("zero-length"));
    }

    #[test]
    fn sewn_seam_layout_removes_dart_opening_intervals_deterministically() {
        let polyline = vec![Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0)];
        let (sewn_length, intervals) = seam_layout_with_dart_openings(
            &polyline,
            &[(Vec2::new(40.0, 0.0), Vec2::new(60.0, 0.0))],
            0.1,
        )
        .expect("seam layout");
        assert_eq!(intervals, vec![(40.0, 60.0)]);
        assert_eq!(sewn_length, 80.0);
        let positions =
            positions_at_sewn_fractions(&polyline, sewn_length, &intervals, &[0.0, 0.5, 1.0])
                .expect("sewn positions");
        assert_eq!(positions[0], Vec2::new(0.0, 0.0));
        assert_eq!(positions[1], Vec2::new(40.0, 0.0));
        assert_eq!(positions[2], Vec2::new(100.0, 0.0));
    }
}
