use crate::error::{KernelError, KernelResult};
use crate::evaluate::{evaluate_pattern, Evaluation, EvaluationOptions};
use crate::geometry::Vec2;
use crate::pieces::{
    boundary_point_frame, compute_seam_allowance_boundary, piece_boundary_polygon, piece_centroid,
    piece_entity_names, resolve_edge_path, BoundaryPointFrame, SeamAllowanceBoundary,
};
use pattern_schema::{EdgeRef, NotchStyle, PatternDefinition};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedEdge {
    pub is_curve: bool,
    pub point_names: Vec<String>,
    pub polyline: Vec<Vec2>,
    pub cubics: Vec<crate::geometry::Cubic>,
    pub start: Vec2,
    pub end: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedBoundaryEdge {
    pub allowance_mm: f64,
    pub edge: RenderedEdge,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedGrainline {
    pub from: String,
    pub to: String,
    pub a: Vec2,
    pub b: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedNotch {
    pub point: String,
    pub style: NotchStyle,
    pub frame: Option<BoundaryPointFrame>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedDartSegment {
    pub name: String,
    pub a: Vec2,
    pub b: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedDrillHole {
    pub center: String,
    pub radius_mm: f64,
    pub position: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedPiece {
    pub id: String,
    pub name: String,
    pub cut_quantity: u32,
    pub mirror_pair: bool,
    pub boundary: Vec<RenderedBoundaryEdge>,
    pub polygon: Vec<Vec2>,
    pub centroid: Vec2,
    pub seam_allowance: SeamAllowanceBoundary,
    pub grainline: Option<RenderedGrainline>,
    pub notches: Vec<RenderedNotch>,
    pub dart_intakes: Vec<RenderedDartSegment>,
    pub dart_folds: Vec<RenderedDartSegment>,
    pub drill_holes: Vec<RenderedDrillHole>,
    pub entity_names: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RenderedPattern {
    pub parameters: BTreeMap<String, f64>,
    pub points: BTreeMap<String, Vec2>,
    pub segments: BTreeMap<String, RenderedEdge>,
    pub curves: BTreeMap<String, RenderedEdge>,
    pub pieces: Vec<RenderedPiece>,
}

fn rendered_edge(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    edge: &EdgeRef,
) -> KernelResult<RenderedEdge> {
    let path = resolve_edge_path(definition, evaluation, edge, 24)?;
    Ok(RenderedEdge {
        is_curve: path.is_curve,
        point_names: path.point_names,
        polyline: path.polyline,
        cubics: path.cubics,
        start: path.start,
        end: path.end,
    })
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

fn dart_segment(
    definition: &PatternDefinition,
    evaluation: &Evaluation,
    name: &str,
) -> KernelResult<RenderedDartSegment> {
    let segment = definition
        .segments
        .get(name)
        .ok_or_else(|| KernelError::UnknownEntity {
            name: name.to_string(),
        })?;
    Ok(RenderedDartSegment {
        name: name.to_string(),
        a: point_position(evaluation, &segment.from)?,
        b: point_position(evaluation, &segment.to)?,
    })
}

pub fn render_pattern(
    definition: &PatternDefinition,
    options: &EvaluationOptions,
) -> KernelResult<RenderedPattern> {
    let expanded = crate::ops::expand_pattern_ops(definition, options)?;
    render_expanded_pattern(&expanded, options)
}

pub(crate) fn render_expanded_pattern(
    definition: &PatternDefinition,
    options: &EvaluationOptions,
) -> KernelResult<RenderedPattern> {
    let evaluation = evaluate_pattern(definition, options)?;
    // Production output fails closed on self-intersecting piece boundaries
    // (schema doc §8.2); evaluation alone stays permissive for editing.
    crate::pieces::validate_pieces_geometric(definition, &evaluation)?;
    let mut segments = BTreeMap::new();
    for name in definition.segments.keys() {
        segments.insert(
            name.clone(),
            rendered_edge(
                definition,
                &evaluation,
                &EdgeRef::Segment {
                    segment: name.clone(),
                },
            )?,
        );
    }
    let mut curves = BTreeMap::new();
    for name in definition.curves.keys() {
        curves.insert(
            name.clone(),
            rendered_edge(
                definition,
                &evaluation,
                &EdgeRef::Curve {
                    curve: name.clone(),
                },
            )?,
        );
    }

    let mut pieces = Vec::new();
    for piece in &definition.pieces {
        let boundary = piece
            .boundary
            .iter()
            .map(|boundary_edge| {
                Ok(RenderedBoundaryEdge {
                    allowance_mm: boundary_edge.allowance_mm,
                    edge: rendered_edge(definition, &evaluation, &boundary_edge.edge)?,
                })
            })
            .collect::<KernelResult<Vec<_>>>()?;
        let grainline = piece
            .grainline
            .as_ref()
            .map(|grainline| {
                Ok(RenderedGrainline {
                    from: grainline.from.clone(),
                    to: grainline.to.clone(),
                    a: point_position(&evaluation, &grainline.from)?,
                    b: point_position(&evaluation, &grainline.to)?,
                })
            })
            .transpose()?;
        let notches = piece
            .notches
            .iter()
            .map(|notch| {
                Ok(RenderedNotch {
                    point: notch.point.clone(),
                    style: notch.style,
                    frame: boundary_point_frame(definition, &evaluation, piece, &notch.point)?,
                })
            })
            .collect::<KernelResult<Vec<_>>>()?;
        let dart_intakes = piece
            .dart_intakes
            .iter()
            .map(|name| dart_segment(definition, &evaluation, name))
            .collect::<KernelResult<Vec<_>>>()?;
        let dart_folds = piece
            .dart_folds
            .iter()
            .map(|name| dart_segment(definition, &evaluation, name))
            .collect::<KernelResult<Vec<_>>>()?;
        let drill_holes = piece
            .drill_holes
            .iter()
            .map(|hole| {
                Ok(RenderedDrillHole {
                    center: hole.center.clone(),
                    radius_mm: hole.radius_mm,
                    position: point_position(&evaluation, &hole.center)?,
                })
            })
            .collect::<KernelResult<Vec<_>>>()?;
        pieces.push(RenderedPiece {
            id: piece.id.clone(),
            name: piece.name.clone(),
            cut_quantity: piece.cut_quantity,
            mirror_pair: piece.mirror_pair,
            boundary,
            polygon: piece_boundary_polygon(definition, &evaluation, piece)?,
            centroid: piece_centroid(definition, &evaluation, piece)?,
            seam_allowance: compute_seam_allowance_boundary(definition, &evaluation, piece)?,
            grainline,
            notches,
            dart_intakes,
            dart_folds,
            drill_holes,
            entity_names: piece_entity_names(definition, piece)?,
        });
    }

    Ok(RenderedPattern {
        parameters: evaluation.parameters,
        points: evaluation.points,
        segments,
        curves,
        pieces,
    })
}
