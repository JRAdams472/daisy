use crate::assemble::{
    point_in_uv_polygon, sample_polyline, GarmentAssembly, PieceAssembly, PieceRegion, SEAM_ROLES,
};
use crate::error::{KernelError, KernelResult};
use crate::form::{
    dist3, half_section_lookup, point_at_scaled_half_section_arc, DressForm, HalfSectionLookup,
    Mesh, Vec3,
};
use crate::geometry::Vec2;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewOptions {
    pub grid_rows: usize,
    pub grid_columns: usize,
    pub seam_samples: usize,
    pub section_steps: usize,
    pub form_ring_steps: usize,
    pub shoulder_alignment_radius_mm: f64,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            grid_rows: 32,
            grid_columns: 32,
            seam_samples: 32,
            section_steps: 128,
            form_ring_steps: 48,
            shoulder_alignment_radius_mm: 140.0,
        }
    }
}

impl PreviewOptions {
    pub fn validate(self) -> KernelResult<()> {
        if !(2..=64).contains(&self.grid_rows) || !(2..=64).contains(&self.grid_columns) {
            return Err(KernelError::validation(
                "Preview grids require 2..=64 rows and columns",
            ));
        }
        if !(2..=256).contains(&self.seam_samples) {
            return Err(KernelError::validation(
                "Preview seam sampling requires 2..=256 samples",
            ));
        }
        if !(8..=2048).contains(&self.section_steps) {
            return Err(KernelError::validation(
                "Preview form sections require 8..=2048 arc steps",
            ));
        }
        if !(8..=256).contains(&self.form_ring_steps) {
            return Err(KernelError::validation(
                "Preview form meshes require 8..=256 ring steps",
            ));
        }
        if !self.shoulder_alignment_radius_mm.is_finite()
            || !(1.0..=500.0).contains(&self.shoulder_alignment_radius_mm)
        {
            return Err(KernelError::validation(
                "Shoulder alignment radius must be finite and within 1..=500 mm",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PreviewSide {
    Right,
    Left,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PieceParameterization {
    pub source_piece_id: String,
    pub rows: usize,
    pub columns: usize,
    pub retessellatable: bool,
    pub centre_point: Vec2,
    pub horizontal_axis: Vec2,
    pub min_y_mm: f64,
    pub max_y_mm: f64,
    pub row_widths_mm: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewPieceMesh {
    pub piece_id: String,
    pub instance_id: String,
    pub side: PreviewSide,
    pub region: PieceRegion,
    pub mesh: Mesh,
    pub parameterization: PieceParameterization,
    pub seam_vertex_indices: BTreeMap<String, Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SeamCorrespondence {
    pub back_vertex: usize,
    pub front_vertex: usize,
    pub distance_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MatedSeam {
    pub kind: String,
    pub side: PreviewSide,
    pub back_instance_id: String,
    pub front_instance_id: String,
    pub correspondence: Vec<SeamCorrespondence>,
    pub mean_distance_mm: f64,
    pub max_distance_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GarmentTopology {
    pub mated_seams: Vec<MatedSeam>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WidthModelSample {
    pub source_y_mm: f64,
    pub z_mm: f64,
    pub back_raw_width_mm: f64,
    pub back_dart_intake_mm: f64,
    pub back_sewn_width_mm: f64,
    pub front_raw_width_mm: f64,
    pub front_dart_intake_mm: f64,
    pub front_sewn_width_mm: f64,
    pub garment_half_perimeter_mm: f64,
    pub form_half_perimeter_mm: f64,
    pub shell_scale: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ShoulderAlignmentDiagnostics {
    pub side: PreviewSide,
    pub radius_mm: f64,
    pub back_mean_displacement_mm: f64,
    pub back_max_displacement_mm: f64,
    pub front_mean_displacement_mm: f64,
    pub front_max_displacement_mm: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum PreviewMode {
    FastGeometric,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewContractDiagnostics {
    pub mode: PreviewMode,
    pub canonical_units: String,
    pub approximate_fit_visualization: bool,
    pub cloth_simulation: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SeamConstraintDiagnostics {
    pub kind: String,
    pub side: PreviewSide,
    pub sample_count: usize,
    pub pre_constraint_mean_distance_mm: f64,
    pub pre_constraint_max_distance_mm: f64,
    pub post_constraint_mean_distance_mm: f64,
    pub post_constraint_max_distance_mm: f64,
    pub back_mean_correction_mm: f64,
    pub back_max_correction_mm: f64,
    pub front_mean_correction_mm: f64,
    pub front_max_correction_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewDiagnostics {
    pub contract: PreviewContractDiagnostics,
    pub width_samples: Vec<WidthModelSample>,
    pub piece_triangle_counts: BTreeMap<String, usize>,
    pub shoulder_alignment: Vec<ShoulderAlignmentDiagnostics>,
    pub seam_constraints: Vec<SeamConstraintDiagnostics>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GarmentPreview {
    pub form: Mesh,
    pub pieces: Vec<PreviewPieceMesh>,
    pub topology: GarmentTopology,
    pub diagnostics: PreviewDiagnostics,
}

fn side_sign(side: PreviewSide) -> f64 {
    match side {
        PreviewSide::Right => 1.0,
        PreviewSide::Left => -1.0,
    }
}

fn width_pair_at_y(assembly: &GarmentAssembly, y_mm: f64) -> (f64, f64) {
    let back = &assembly.pieces[assembly.back_index];
    let front = &assembly.pieces[assembly.front_index];
    (
        back.sewn_width_at_y(y_mm).max(1.0),
        front.sewn_width_at_y(y_mm).max(1.0),
    )
}

fn shell_section_at_z(
    form: &DressForm,
    z_mm: f64,
    garment_half_perimeter: f64,
) -> (f64, f64, f64, f64) {
    let section = form.section_at_z(z_mm);
    let scale = (garment_half_perimeter / section.half_perimeter_mm.max(1.0)).max(0.05);
    (
        section.radius_x_mm * scale,
        section.radius_y_mm * scale,
        scale,
        section.half_perimeter_mm,
    )
}

fn reference_ease_ratio(assembly: &GarmentAssembly, form: &DressForm) -> f64 {
    let z_max = assembly
        .pieces
        .iter()
        .map(|piece| assembly.waist_y_mm - piece.min_y_mm)
        .fold(f64::NEG_INFINITY, f64::max);
    let z_min = assembly
        .pieces
        .iter()
        .map(|piece| assembly.waist_y_mm - piece.max_y_mm)
        .fold(f64::INFINITY, f64::min);
    let bust_z = form
        .levels
        .iter()
        .find(|level| level.name == "bust")
        .map(|level| level.z_mm);
    let hip_z = form
        .levels
        .iter()
        .find(|level| level.name == "hip")
        .map(|level| level.z_mm)
        .unwrap_or(0.0);
    let key_z = if bust_z.is_some_and(|z| z >= z_min && z <= z_max) {
        bust_z.unwrap_or(hip_z)
    } else {
        hip_z.clamp(z_min, z_max)
    };
    let key_y = assembly.waist_y_mm - key_z;
    let (back_width, front_width) = width_pair_at_y(assembly, key_y);
    let form_half = form.section_at_z(key_z).half_perimeter_mm;
    ((back_width + front_width) / form_half.max(1.0)).clamp(0.85, 1.45)
}

struct WrapContext<'a> {
    assembly: &'a GarmentAssembly,
    form: &'a DressForm,
    ease_ratio: f64,
    arc_lookup: &'a HalfSectionLookup,
    width_pair_cache: RefCell<BTreeMap<u64, (f64, f64)>>,
}

fn add3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn scale3(a: Vec3, scale: f64) -> Vec3 {
    Vec3::new(a.x * scale, a.y * scale, a.z * scale)
}

fn lerp3(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    add3(a, scale3(sub3(b, a), t))
}

struct ShoulderDisplacementField {
    displacements: Vec<Vec3>,
    min_u_mm: f64,
    max_u_mm: f64,
    min_y_mm: f64,
    max_y_mm: f64,
}

struct ShoulderAlignment {
    radius_mm: f64,
    fields: BTreeMap<(PieceRegion, PreviewSide), ShoulderDisplacementField>,
    diagnostics: Vec<ShoulderAlignmentDiagnostics>,
}

fn closest_polyline_parameter(point: Vec2, polyline: &[Vec2]) -> Option<(f64, f64)> {
    if polyline.len() < 2 {
        return None;
    }
    let total = polyline
        .windows(2)
        .map(|pair| crate::geometry::dist(pair[0], pair[1]))
        .sum::<f64>();
    if total <= crate::geometry::EPSILON {
        return None;
    }

    let mut best_distance = f64::INFINITY;
    let mut best_position = 0.0;
    let mut segment_start = 0.0;
    for pair in polyline.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let ab = crate::geometry::sub(b, a);
        let length_squared = crate::geometry::dot(ab, ab);
        let segment_length = length_squared.sqrt();
        if segment_length > crate::geometry::EPSILON {
            let t = (crate::geometry::dot(crate::geometry::sub(point, a), ab) / length_squared)
                .clamp(0.0, 1.0);
            let closest = crate::geometry::add(a, crate::geometry::scale(ab, t));
            let distance = crate::geometry::dist(point, closest);
            if distance < best_distance {
                best_distance = distance;
                best_position = (segment_start + t * segment_length) / total;
            }
        }
        segment_start += segment_length;
    }
    best_distance
        .is_finite()
        .then_some((best_position, best_distance))
}

fn displacement_at(displacements: &[Vec3], position: f64) -> Vec3 {
    if displacements.is_empty() {
        return Vec3::default();
    }
    if displacements.len() == 1 {
        return displacements[0];
    }
    let scaled = position.clamp(0.0, 1.0) * (displacements.len() - 1) as f64;
    let index = scaled.floor() as usize;
    let fraction = scaled - index as f64;
    if index + 1 >= displacements.len() {
        displacements[displacements.len() - 1]
    } else {
        lerp3(displacements[index], displacements[index + 1], fraction)
    }
}

fn wrap_uv(
    piece: &PieceAssembly,
    u_mm: f64,
    y_mm: f64,
    side: PreviewSide,
    context: &WrapContext<'_>,
) -> Vec3 {
    let assembly = context.assembly;
    let form = context.form;
    let z_mm = assembly.waist_y_mm - y_mm;
    let cache_key = y_mm.to_bits();
    let cached_widths = context.width_pair_cache.borrow().get(&cache_key).copied();
    let (back_width, front_width) = if let Some(widths) = cached_widths {
        widths
    } else {
        let widths = width_pair_at_y(assembly, y_mm);
        context
            .width_pair_cache
            .borrow_mut()
            .insert(cache_key, widths);
        widths
    };
    let reference_width = (back_width + front_width).max(1.0);
    // Piece widths distribute fabric around the section, but the section size
    // itself follows the measurement-driven form plus the reference ease ratio.
    // This prevents neck and armscye cutouts from being interpreted as body
    // circumference while preserving exact side-seam mating by construction.
    let garment_half_perimeter = form.section_at_z(z_mm).half_perimeter_mm * context.ease_ratio;
    let distribution_scale = garment_half_perimeter / reference_width;
    let sewn_u = piece.sewn_u_at(u_mm, y_mm) * distribution_scale;
    let (radius_x, radius_y, _, _) = shell_section_at_z(form, z_mm, garment_half_perimeter);
    let arc = match piece.region {
        PieceRegion::Back | PieceRegion::Component => sewn_u,
        PieceRegion::Front => garment_half_perimeter - sewn_u,
    };
    let (x, y) = point_at_scaled_half_section_arc(context.arc_lookup, radius_x, radius_y, arc);
    Vec3::new(x * side_sign(side), y, z_mm)
}

fn wrap_uv_with_shoulder_alignment(
    piece: &PieceAssembly,
    u_mm: f64,
    y_mm: f64,
    side: PreviewSide,
    context: &WrapContext<'_>,
    alignment: Option<&ShoulderAlignment>,
) -> Vec3 {
    let base = wrap_uv(piece, u_mm, y_mm, side, context);
    let Some(alignment) = alignment else {
        return base;
    };
    let Some(field) = alignment
        .fields
        .get(&(piece.region, side))
        .filter(|field| !field.displacements.is_empty())
    else {
        return base;
    };
    let radius = alignment.radius_mm.abs().max(1.0);
    if u_mm < field.min_u_mm - radius
        || u_mm > field.max_u_mm + radius
        || y_mm < field.min_y_mm - radius
        || y_mm > field.max_y_mm + radius
    {
        return base;
    }
    let Some(span) = piece.seam_spans.iter().find(|span| span.role == "shoulder") else {
        return base;
    };
    let Some((position, distance)) =
        closest_polyline_parameter(Vec2::new(u_mm, y_mm), &span.uv_polyline)
    else {
        return base;
    };
    if distance >= radius {
        return base;
    }
    let weight = 0.5 * (1.0 + (std::f64::consts::PI * distance / radius).cos());
    add3(
        base,
        scale3(displacement_at(&field.displacements, position), weight),
    )
}

/// N9 initial-placement evaluator: reuses the geometric wrapping model for
/// arbitrary flat-pattern `(u, y)` vertices rather than the preview grid.
/// This is initial placement only; cloth rest geometry, stitch topology, and
/// material axes always come from the N8 flat meshes.
#[doc(hidden)]
pub struct PlacementEvaluator<'a> {
    assembly: &'a GarmentAssembly,
    form: &'a DressForm,
    ease_ratio: f64,
    arc_lookup: HalfSectionLookup,
    alignment: ShoulderAlignment,
}

impl<'a> PlacementEvaluator<'a> {
    #[doc(hidden)]
    pub fn plan(
        assembly: &'a GarmentAssembly,
        form: &'a DressForm,
        options: PreviewOptions,
    ) -> KernelResult<Self> {
        let ease_ratio = reference_ease_ratio(assembly, form);
        let arc_lookup = half_section_lookup(form.depth_to_width_ratio, options.section_steps);
        let context = WrapContext {
            assembly,
            form,
            ease_ratio,
            arc_lookup: &arc_lookup,
            width_pair_cache: RefCell::new(BTreeMap::new()),
        };
        let alignment = plan_shoulder_alignment(assembly, options, &context)?;
        Ok(Self {
            assembly,
            form,
            ease_ratio,
            arc_lookup,
            alignment,
        })
    }

    /// Place one piece instance's flat `(u, y)` vertices into form space.
    #[doc(hidden)]
    pub fn place_piece(
        &self,
        piece: &PieceAssembly,
        side: PreviewSide,
        uys: &[(f64, f64)],
    ) -> Vec<Vec3> {
        let context = WrapContext {
            assembly: self.assembly,
            form: self.form,
            ease_ratio: self.ease_ratio,
            arc_lookup: &self.arc_lookup,
            width_pair_cache: RefCell::new(BTreeMap::new()),
        };
        uys.iter()
            .map(|(u_mm, y_mm)| {
                wrap_uv_with_shoulder_alignment(
                    piece,
                    *u_mm,
                    *y_mm,
                    side,
                    &context,
                    Some(&self.alignment),
                )
            })
            .collect()
    }
}

fn seam_positions(
    piece: &PieceAssembly,
    role: &str,
    side: PreviewSide,
    options: PreviewOptions,
    context: &WrapContext<'_>,
    alignment: Option<&ShoulderAlignment>,
) -> KernelResult<Option<Vec<Vec3>>> {
    let Some(span) = piece.seam_spans.iter().find(|span| span.role == role) else {
        return Ok(None);
    };
    let samples = sample_polyline(&span.flat_polyline, options.seam_samples)?;
    let mut positions = Vec::with_capacity(samples.len());
    for flat in samples {
        let u = crate::geometry::dot(
            crate::geometry::sub(flat, piece.centre_point),
            piece.horizontal_axis,
        );
        positions.push(wrap_uv_with_shoulder_alignment(
            piece, u, flat.y, side, context, alignment,
        ));
    }
    Ok(Some(positions))
}

fn shoulder_positions(
    piece: &PieceAssembly,
    side: PreviewSide,
    options: PreviewOptions,
    context: &WrapContext<'_>,
) -> KernelResult<Option<Vec<Vec3>>> {
    seam_positions(piece, "shoulder", side, options, context, None)
}

fn displacement_field(
    piece: &PieceAssembly,
    displacements: Vec<Vec3>,
) -> ShoulderDisplacementField {
    let span = piece.seam_spans.iter().find(|span| span.role == "shoulder");
    let (min_u_mm, max_u_mm, min_y_mm, max_y_mm) = span
        .map(|span| {
            span.uv_polyline.iter().fold(
                (
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                ),
                |(min_u, max_u, min_y, max_y), point| {
                    (
                        min_u.min(point.x),
                        max_u.max(point.x),
                        min_y.min(point.y),
                        max_y.max(point.y),
                    )
                },
            )
        })
        .unwrap_or((0.0, 0.0, 0.0, 0.0));
    ShoulderDisplacementField {
        displacements,
        min_u_mm,
        max_u_mm,
        min_y_mm,
        max_y_mm,
    }
}

fn plan_shoulder_alignment(
    assembly: &GarmentAssembly,
    options: PreviewOptions,
    context: &WrapContext<'_>,
) -> KernelResult<ShoulderAlignment> {
    let mut fields = BTreeMap::new();
    let mut diagnostics = Vec::new();
    let back = &assembly.pieces[assembly.back_index];
    let front = &assembly.pieces[assembly.front_index];
    for side in [PreviewSide::Right, PreviewSide::Left] {
        let (Some(back_positions), Some(front_positions)) = (
            shoulder_positions(back, side, options, context)?,
            shoulder_positions(front, side, options, context)?,
        ) else {
            continue;
        };
        if back_positions.len() != front_positions.len() || back_positions.is_empty() {
            continue;
        }
        let mut back_displacements = Vec::with_capacity(back_positions.len());
        let mut front_displacements = Vec::with_capacity(front_positions.len());
        for (back_position, front_position) in back_positions.iter().zip(front_positions.iter()) {
            let midpoint = scale3(add3(*back_position, *front_position), 0.5);
            back_displacements.push(sub3(midpoint, *back_position));
            front_displacements.push(sub3(midpoint, *front_position));
        }
        let displacement_stats = |values: &[Vec3]| {
            let mean = values
                .iter()
                .map(|value| dist3(*value, Vec3::default()))
                .sum::<f64>()
                / values.len() as f64;
            let max = values
                .iter()
                .map(|value| dist3(*value, Vec3::default()))
                .fold(0.0, f64::max);
            (mean, max)
        };
        let (back_mean_displacement_mm, back_max_displacement_mm) =
            displacement_stats(&back_displacements);
        let (front_mean_displacement_mm, front_max_displacement_mm) =
            displacement_stats(&front_displacements);
        diagnostics.push(ShoulderAlignmentDiagnostics {
            side,
            radius_mm: options.shoulder_alignment_radius_mm,
            back_mean_displacement_mm,
            back_max_displacement_mm,
            front_mean_displacement_mm,
            front_max_displacement_mm,
        });
        fields.insert(
            (PieceRegion::Back, side),
            displacement_field(back, back_displacements),
        );
        fields.insert(
            (PieceRegion::Front, side),
            displacement_field(front, front_displacements),
        );
    }
    Ok(ShoulderAlignment {
        radius_mm: options.shoulder_alignment_radius_mm,
        fields,
        diagnostics,
    })
}

fn triangle_area_mm2(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let cross = Vec3::new(
        ab.y * ac.z - ab.z * ac.y,
        ab.z * ac.x - ab.x * ac.z,
        ab.x * ac.y - ab.y * ac.x,
    );
    0.5 * (cross.x * cross.x + cross.y * cross.y + cross.z * cross.z).sqrt()
}

fn validate_preview_mesh(mesh: &Mesh, instance_id: &str) -> KernelResult<()> {
    for vertex in &mesh.vertices {
        if !vertex.x.is_finite() || !vertex.y.is_finite() || !vertex.z.is_finite() {
            return Err(KernelError::validation(format!(
                "Preview mesh \"{instance_id}\" contains a non-finite vertex"
            )));
        }
    }
    for triangle in &mesh.triangles {
        let [a, b, c] = *triangle;
        if a >= mesh.vertices.len() || b >= mesh.vertices.len() || c >= mesh.vertices.len() {
            return Err(KernelError::validation(format!(
                "Preview mesh \"{instance_id}\" contains an out-of-range triangle index"
            )));
        }
        if triangle_area_mm2(mesh.vertices[a], mesh.vertices[b], mesh.vertices[c]) <= 1e-9 {
            return Err(KernelError::validation(format!(
                "Preview mesh \"{instance_id}\" contains a zero-area triangle"
            )));
        }
    }
    Ok(())
}

fn mean_max(values: &[f64]) -> (f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0);
    }
    (
        values.iter().sum::<f64>() / values.len() as f64,
        values.iter().copied().fold(0.0, f64::max),
    )
}

fn seam_constraint_diagnostics(
    assembly: &GarmentAssembly,
    options: PreviewOptions,
    context: &WrapContext<'_>,
    alignment: &ShoulderAlignment,
) -> KernelResult<Vec<SeamConstraintDiagnostics>> {
    let back = &assembly.pieces[assembly.back_index];
    let front = &assembly.pieces[assembly.front_index];
    let mut result = Vec::new();
    for side in [PreviewSide::Right, PreviewSide::Left] {
        for spec in SEAM_ROLES {
            if spec.pairing != crate::assemble::PairingRule::CrossPiece {
                continue;
            }
            let role = spec.role;
            let (Some(raw_back), Some(raw_front)) = (
                seam_positions(back, role, side, options, context, None)?,
                seam_positions(front, role, side, options, context, None)?,
            ) else {
                continue;
            };
            let (Some(final_back), Some(final_front)) = (
                seam_positions(back, role, side, options, context, Some(alignment))?,
                seam_positions(front, role, side, options, context, Some(alignment))?,
            ) else {
                continue;
            };
            if raw_back.len() != raw_front.len()
                || final_back.len() != final_front.len()
                || raw_back.len() != final_back.len()
                || raw_back.is_empty()
            {
                continue;
            }
            let mut pre_distances = Vec::with_capacity(raw_back.len());
            let mut post_distances = Vec::with_capacity(raw_back.len());
            let mut back_corrections = Vec::with_capacity(raw_back.len());
            let mut front_corrections = Vec::with_capacity(raw_back.len());
            for index in 0..raw_back.len() {
                pre_distances.push(dist3(raw_back[index], raw_front[index]));
                post_distances.push(dist3(final_back[index], final_front[index]));
                back_corrections.push(dist3(raw_back[index], final_back[index]));
                front_corrections.push(dist3(raw_front[index], final_front[index]));
            }
            let (pre_mean, pre_max) = mean_max(&pre_distances);
            let (post_mean, post_max) = mean_max(&post_distances);
            let (back_mean, back_max) = mean_max(&back_corrections);
            let (front_mean, front_max) = mean_max(&front_corrections);
            result.push(SeamConstraintDiagnostics {
                kind: role.to_string(),
                side,
                sample_count: raw_back.len(),
                pre_constraint_mean_distance_mm: pre_mean,
                pre_constraint_max_distance_mm: pre_max,
                post_constraint_mean_distance_mm: post_mean,
                post_constraint_max_distance_mm: post_max,
                back_mean_correction_mm: back_mean,
                back_max_correction_mm: back_max,
                front_mean_correction_mm: front_mean,
                front_max_correction_mm: front_max,
            });
        }
    }
    Ok(result)
}
fn build_piece_instance(
    piece: &PieceAssembly,
    side: PreviewSide,
    options: PreviewOptions,
    context: &WrapContext<'_>,
    alignment: Option<&ShoulderAlignment>,
) -> KernelResult<PreviewPieceMesh> {
    if options.grid_rows < 2 || options.grid_columns < 2 {
        return Err(KernelError::validation(
            "Preview grids require at least two rows and columns",
        ));
    }
    let rows = options.grid_rows;
    let columns = options.grid_columns;
    let mut vertices = Vec::with_capacity((rows + 1) * (columns + 1));
    let mut uv_vertices = Vec::with_capacity(vertices.capacity());
    let mut row_widths_mm = Vec::with_capacity(rows + 1);
    for row in 0..=rows {
        let y = piece.min_y_mm + (piece.max_y_mm - piece.min_y_mm) * row as f64 / rows as f64;
        let width = piece.raw_width_at_y(y);
        row_widths_mm.push(width);
        for column in 0..=columns {
            let u = width * column as f64 / columns as f64;
            uv_vertices.push(Vec2::new(u, y));
            vertices.push(wrap_uv_with_shoulder_alignment(
                piece, u, y, side, context, alignment,
            ));
        }
    }

    let mut triangles = Vec::new();
    let stride = columns + 1;
    for row in 0..rows {
        for column in 0..columns {
            let a = row * stride + column;
            let b = a + 1;
            let c = (row + 1) * stride + column;
            let d = c + 1;
            let center_u =
                (uv_vertices[a].x + uv_vertices[b].x + uv_vertices[c].x + uv_vertices[d].x) / 4.0;
            let center_y =
                (uv_vertices[a].y + uv_vertices[b].y + uv_vertices[c].y + uv_vertices[d].y) / 4.0;
            if point_in_uv_polygon(Vec2::new(center_u, center_y), &piece.uv_polygon) {
                triangles.push([a, c, b]);
                triangles.push([b, c, d]);
            }
        }
    }

    let mut seam_vertex_indices = BTreeMap::new();
    for span in &piece.seam_spans {
        // Fast preview mates only cross-piece roles; vertices for ring or
        // intra-piece spans would carry no topology and historically were
        // never generated, so they are skipped for bit-identical output.
        let cross_piece = crate::assemble::SEAM_ROLES.iter().any(|spec| {
            spec.role == span.role && spec.pairing == crate::assemble::PairingRule::CrossPiece
        });
        if !cross_piece {
            continue;
        }
        let samples = sample_polyline(&span.flat_polyline, options.seam_samples)?;
        let mut indices = Vec::with_capacity(samples.len());
        for flat in samples {
            let u = crate::geometry::dot(
                crate::geometry::sub(flat, piece.centre_point),
                piece.horizontal_axis,
            );
            let wrapped =
                wrap_uv_with_shoulder_alignment(piece, u, flat.y, side, context, alignment);
            indices.push(vertices.len());
            vertices.push(wrapped);
        }
        seam_vertex_indices.insert(span.role.clone(), indices);
    }

    let side_name = match side {
        PreviewSide::Right => "right",
        PreviewSide::Left => "left",
    };
    let instance_id = format!("{}-{side_name}", piece.piece_id);
    let mesh = Mesh {
        vertices,
        triangles,
    };
    validate_preview_mesh(&mesh, &instance_id)?;
    Ok(PreviewPieceMesh {
        piece_id: piece.piece_id.clone(),
        instance_id,
        side,
        region: piece.region,
        mesh,
        parameterization: PieceParameterization {
            source_piece_id: piece.piece_id.clone(),
            rows,
            columns,
            retessellatable: true,
            centre_point: piece.centre_point,
            horizontal_axis: piece.horizontal_axis,
            min_y_mm: piece.min_y_mm,
            max_y_mm: piece.max_y_mm,
            row_widths_mm,
        },
        seam_vertex_indices,
    })
}

fn build_topology(pieces: &[PreviewPieceMesh]) -> GarmentTopology {
    let mut mated_seams = Vec::new();
    for side in [PreviewSide::Right, PreviewSide::Left] {
        for spec in SEAM_ROLES {
            if spec.pairing != crate::assemble::PairingRule::CrossPiece {
                continue;
            }
            let key = spec.role;
            let Some(back) = pieces
                .iter()
                .find(|piece| piece.side == side && piece.region == PieceRegion::Back)
            else {
                continue;
            };
            let Some(front) = pieces
                .iter()
                .find(|piece| piece.side == side && piece.region == PieceRegion::Front)
            else {
                continue;
            };
            let (Some(back_indices), Some(front_indices)) = (
                back.seam_vertex_indices.get(key),
                front.seam_vertex_indices.get(key),
            ) else {
                continue;
            };
            let mut correspondence = Vec::new();
            for (back_vertex, front_vertex) in back_indices.iter().zip(front_indices.iter()) {
                let distance = dist3(
                    back.mesh.vertices[*back_vertex],
                    front.mesh.vertices[*front_vertex],
                );
                correspondence.push(SeamCorrespondence {
                    back_vertex: *back_vertex,
                    front_vertex: *front_vertex,
                    distance_mm: distance,
                });
            }
            if correspondence.is_empty() {
                continue;
            }
            let mean = correspondence
                .iter()
                .map(|pair| pair.distance_mm)
                .sum::<f64>()
                / correspondence.len() as f64;
            let max = correspondence
                .iter()
                .map(|pair| pair.distance_mm)
                .fold(0.0, f64::max);
            mated_seams.push(MatedSeam {
                kind: key.to_string(),
                side,
                back_instance_id: back.instance_id.clone(),
                front_instance_id: front.instance_id.clone(),
                correspondence,
                mean_distance_mm: mean,
                max_distance_mm: max,
            });
        }
    }
    GarmentTopology { mated_seams }
}

fn width_diagnostics(
    assembly: &GarmentAssembly,
    form: &DressForm,
    samples: usize,
    ease_ratio: f64,
) -> Vec<WidthModelSample> {
    let back = &assembly.pieces[assembly.back_index];
    let front = &assembly.pieces[assembly.front_index];
    let min_y = back.min_y_mm.min(front.min_y_mm);
    let max_y = back.max_y_mm.max(front.max_y_mm);
    let samples = samples.max(2);
    let mut result = Vec::new();
    for index in 0..samples {
        let y = min_y + (max_y - min_y) * index as f64 / (samples - 1) as f64;
        let z = assembly.waist_y_mm - y;
        let back_raw = back.raw_width_at_y(y);
        let front_raw = front.raw_width_at_y(y);
        let back_intake = back.dart_intake_at_y(y);
        let front_intake = front.dart_intake_at_y(y);
        let back_sewn = back.sewn_width_at_y(y);
        let front_sewn = front.sewn_width_at_y(y);
        let half = form.section_at_z(z).half_perimeter_mm * ease_ratio;
        let (_, _, scale, form_half) = shell_section_at_z(form, z, half);
        result.push(WidthModelSample {
            source_y_mm: y,
            z_mm: z,
            back_raw_width_mm: back_raw,
            back_dart_intake_mm: back_intake,
            back_sewn_width_mm: back_sewn,
            front_raw_width_mm: front_raw,
            front_dart_intake_mm: front_intake,
            front_sewn_width_mm: front_sewn,
            garment_half_perimeter_mm: half,
            form_half_perimeter_mm: form_half,
            shell_scale: scale,
        });
    }
    result
}

pub fn wrap_garment(
    assembly: &GarmentAssembly,
    form: &DressForm,
    options: PreviewOptions,
) -> KernelResult<GarmentPreview> {
    options.validate()?;
    let ease_ratio = reference_ease_ratio(assembly, form);
    let arc_lookup = half_section_lookup(form.depth_to_width_ratio, options.section_steps);
    let context = WrapContext {
        assembly,
        form,
        ease_ratio,
        arc_lookup: &arc_lookup,
        width_pair_cache: RefCell::new(BTreeMap::new()),
    };
    let shoulder_alignment = plan_shoulder_alignment(assembly, options, &context)?;
    let mut pieces = Vec::new();
    for piece in &assembly.pieces {
        for side in [PreviewSide::Right, PreviewSide::Left] {
            pieces.push(build_piece_instance(
                piece,
                side,
                options,
                &context,
                Some(&shoulder_alignment),
            )?);
        }
    }
    let topology = build_topology(&pieces);
    let seam_constraints =
        seam_constraint_diagnostics(assembly, options, &context, &shoulder_alignment)?;
    let piece_triangle_counts = pieces
        .iter()
        .map(|piece| (piece.instance_id.clone(), piece.mesh.triangles.len()))
        .collect();
    Ok(GarmentPreview {
        form: form.mesh(options.form_ring_steps)?,
        pieces,
        topology,
        diagnostics: PreviewDiagnostics {
            contract: PreviewContractDiagnostics {
                mode: PreviewMode::FastGeometric,
                canonical_units: "mm".to_string(),
                approximate_fit_visualization: true,
                cloth_simulation: false,
            },
            width_samples: width_diagnostics(assembly, form, 16, ease_ratio),
            piece_triangle_counts,
            shoulder_alignment: shoulder_alignment.diagnostics,
            seam_constraints,
        },
    })
}

fn obj_object_name(raw: &str) -> String {
    raw.chars()
        .map(|character| {
            if character.is_control() || character.is_whitespace() {
                '_'
            } else {
                character
            }
        })
        .collect()
}

pub fn preview_to_obj(preview: &GarmentPreview) -> String {
    let mut output = String::from("# Daisy geometric garment preview; units are millimetres\n");
    let mut offset = 1usize;
    output.push_str("o dress_form\n");
    for vertex in &preview.form.vertices {
        output.push_str(&format!(
            "v {:.4} {:.4} {:.4}\n",
            vertex.x, vertex.y, vertex.z
        ));
    }
    for triangle in &preview.form.triangles {
        output.push_str(&format!(
            "f {} {} {}\n",
            triangle[0] + offset,
            triangle[1] + offset,
            triangle[2] + offset
        ));
    }
    offset += preview.form.vertices.len();
    for piece in &preview.pieces {
        output.push_str(&format!("o {}\n", obj_object_name(&piece.instance_id)));
        for vertex in &piece.mesh.vertices {
            output.push_str(&format!(
                "v {:.4} {:.4} {:.4}\n",
                vertex.x, vertex.y, vertex.z
            ));
        }
        for triangle in &piece.mesh.triangles {
            output.push_str(&format!(
                "f {} {} {}\n",
                triangle[0] + offset,
                triangle[1] + offset,
                triangle[2] + offset
            ));
        }
        offset += piece.mesh.vertices.len();
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obj_offsets_indices_across_objects() {
        let preview = GarmentPreview {
            form: Mesh {
                vertices: vec![Vec3::new(0.0, 0.0, 0.0)],
                triangles: vec![],
            },
            pieces: vec![PreviewPieceMesh {
                piece_id: "piece".to_string(),
                instance_id: "piece-right".to_string(),
                side: PreviewSide::Right,
                region: PieceRegion::Back,
                mesh: Mesh {
                    vertices: vec![
                        Vec3::new(0.0, 0.0, 0.0),
                        Vec3::new(1.0, 0.0, 0.0),
                        Vec3::new(0.0, 1.0, 0.0),
                    ],
                    triangles: vec![[0, 1, 2]],
                },
                parameterization: PieceParameterization {
                    source_piece_id: "piece".to_string(),
                    rows: 1,
                    columns: 1,
                    retessellatable: true,
                    centre_point: Vec2::default(),
                    horizontal_axis: Vec2::new(1.0, 0.0),
                    min_y_mm: 0.0,
                    max_y_mm: 1.0,
                    row_widths_mm: vec![1.0, 1.0],
                },
                seam_vertex_indices: BTreeMap::new(),
            }],
            topology: GarmentTopology {
                mated_seams: vec![],
            },
            diagnostics: PreviewDiagnostics {
                contract: PreviewContractDiagnostics {
                    mode: PreviewMode::FastGeometric,
                    canonical_units: "mm".to_string(),
                    approximate_fit_visualization: true,
                    cloth_simulation: false,
                },
                width_samples: vec![],
                piece_triangle_counts: BTreeMap::new(),
                shoulder_alignment: vec![],
                seam_constraints: vec![],
            },
        };
        let obj = preview_to_obj(&preview);
        assert!(obj.contains("o dress_form"));
        assert!(obj.contains("o piece-right"));
        assert!(obj.contains("f 2 3 4"));
    }

    #[test]
    fn obj_object_names_cannot_inject_additional_lines() {
        assert_eq!(
            obj_object_name("piece\nmalicious\tname"),
            "piece_malicious_name"
        );
    }
}
