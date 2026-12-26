use crate::assemble::{
    point_in_uv_polygon, sample_polyline, GarmentAssembly, PieceAssembly, PieceRegion, SeamKind,
};
use crate::error::{KernelError, KernelResult};
use crate::form::{
    dist3, half_section_lookup, point_at_scaled_half_section_arc, DressForm, HalfSectionLookup,
    Mesh, Vec3,
};
use crate::geometry::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewOptions {
    pub grid_rows: usize,
    pub grid_columns: usize,
    pub seam_samples: usize,
    pub section_steps: usize,
    pub form_ring_steps: usize,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            grid_rows: 32,
            grid_columns: 32,
            seam_samples: 32,
            section_steps: 128,
            form_ring_steps: 48,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewSide {
    Right,
    Left,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceParameterization {
    pub source_piece_id: String,
    pub rows: usize,
    pub columns: usize,
    pub retessellatable: bool,
    pub uv_vertices: Vec<Vec2>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewPieceMesh {
    pub piece_id: String,
    pub instance_id: String,
    pub side: PreviewSide,
    pub region: PieceRegion,
    pub mesh: Mesh,
    pub parameterization: PieceParameterization,
    pub seam_vertex_indices: BTreeMap<String, Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamCorrespondence {
    pub back_vertex: usize,
    pub front_vertex: usize,
    pub distance_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatedSeam {
    pub kind: SeamKind,
    pub side: PreviewSide,
    pub back_instance_id: String,
    pub front_instance_id: String,
    pub correspondence: Vec<SeamCorrespondence>,
    pub mean_distance_mm: f64,
    pub max_distance_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GarmentTopology {
    pub mated_seams: Vec<MatedSeam>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDiagnostics {
    pub width_samples: Vec<WidthModelSample>,
    pub piece_triangle_counts: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GarmentPreview {
    pub form: Mesh,
    pub pieces: Vec<PreviewPieceMesh>,
    pub topology: GarmentTopology,
    pub diagnostics: PreviewDiagnostics,
}

fn seam_key(kind: SeamKind) -> &'static str {
    match kind {
        SeamKind::SideSeam => "side-seam",
        SeamKind::Shoulder => "shoulder",
    }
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
    let (back_width, front_width) = width_pair_at_y(assembly, y_mm);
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
        PieceRegion::Back => sewn_u,
        PieceRegion::Front => garment_half_perimeter - sewn_u,
    };
    let (x, y) = point_at_scaled_half_section_arc(context.arc_lookup, radius_x, radius_y, arc);
    Vec3::new(x * side_sign(side), y, z_mm)
}

fn build_piece_instance(
    piece: &PieceAssembly,
    side: PreviewSide,
    options: PreviewOptions,
    context: &WrapContext<'_>,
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
    for row in 0..=rows {
        let y = piece.min_y_mm + (piece.max_y_mm - piece.min_y_mm) * row as f64 / rows as f64;
        let width = piece.raw_width_at_y(y);
        for column in 0..=columns {
            let u = width * column as f64 / columns as f64;
            uv_vertices.push(Vec2::new(u, y));
            vertices.push(wrap_uv(piece, u, y, side, context));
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
        let samples = sample_polyline(&span.flat_polyline, options.seam_samples)?;
        let mut indices = Vec::with_capacity(samples.len());
        for flat in samples {
            let u = crate::geometry::dot(
                crate::geometry::sub(flat, piece.centre_point),
                piece.horizontal_axis,
            );
            let wrapped = wrap_uv(piece, u, flat.y, side, context);
            indices.push(vertices.len());
            vertices.push(wrapped);
        }
        seam_vertex_indices.insert(seam_key(span.kind).to_string(), indices);
    }

    let side_name = match side {
        PreviewSide::Right => "right",
        PreviewSide::Left => "left",
    };
    Ok(PreviewPieceMesh {
        piece_id: piece.piece_id.clone(),
        instance_id: format!("{}-{side_name}", piece.piece_id),
        side,
        region: piece.region,
        mesh: Mesh {
            vertices,
            triangles,
        },
        parameterization: PieceParameterization {
            source_piece_id: piece.piece_id.clone(),
            rows,
            columns,
            retessellatable: true,
            uv_vertices,
        },
        seam_vertex_indices,
    })
}

fn build_topology(pieces: &[PreviewPieceMesh]) -> GarmentTopology {
    let mut mated_seams = Vec::new();
    for side in [PreviewSide::Right, PreviewSide::Left] {
        for kind in [SeamKind::SideSeam, SeamKind::Shoulder] {
            let key = seam_key(kind);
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
                kind,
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
    let ease_ratio = reference_ease_ratio(assembly, form);
    let arc_lookup = half_section_lookup(form.depth_to_width_ratio, options.section_steps);
    let context = WrapContext {
        assembly,
        form,
        ease_ratio,
        arc_lookup: &arc_lookup,
    };
    let mut pieces = Vec::new();
    for piece in &assembly.pieces {
        for side in [PreviewSide::Right, PreviewSide::Left] {
            pieces.push(build_piece_instance(piece, side, options, &context)?);
        }
    }
    let topology = build_topology(&pieces);
    let piece_triangle_counts = pieces
        .iter()
        .map(|piece| (piece.instance_id.clone(), piece.mesh.triangles.len()))
        .collect();
    Ok(GarmentPreview {
        form: form.mesh(options.form_ring_steps)?,
        pieces,
        topology,
        diagnostics: PreviewDiagnostics {
            width_samples: width_diagnostics(assembly, form, 16, ease_ratio),
            piece_triangle_counts,
        },
    })
}

pub fn preview_to_obj(preview: &GarmentPreview) -> String {
    let mut output = String::from("# Daisy S1 prototype garment preview; units are millimetres\n");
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
        output.push_str(&format!("o {}\n", piece.instance_id.replace(' ', "_")));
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
                    uv_vertices: vec![],
                },
                seam_vertex_indices: BTreeMap::new(),
            }],
            topology: GarmentTopology {
                mated_seams: vec![],
            },
            diagnostics: PreviewDiagnostics {
                width_samples: vec![],
                piece_triangle_counts: BTreeMap::new(),
            },
        };
        let obj = preview_to_obj(&preview);
        assert!(obj.contains("o dress_form"));
        assert!(obj.contains("o piece-right"));
        assert!(obj.contains("f 2 3 4"));
    }
}
