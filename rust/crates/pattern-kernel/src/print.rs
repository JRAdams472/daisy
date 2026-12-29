use crate::error::{KernelError, KernelResult};
use crate::geometry::{add, scale, sub, Cubic, Vec2};
use crate::render::{RenderedPattern, RenderedPiece};
use pattern_schema::PatternDefinition;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use ts_rs::TS;

const PIECE_NAME_SIZE_MM: f64 = 4.0;
const PIECE_CUT_SIZE_MM: f64 = 3.0;
const POINT_LABEL_SIZE_MM: f64 = 2.5;
const NOTCH_DOUBLE_OFFSET_MM: f64 = 4.0;
const ARROWHEAD_MM: f64 = 4.0;

pub const PACK_GAP_MM: f64 = 15.0;
pub const DEFAULT_MARGIN_MM: f64 = 5.0;
pub const DEFAULT_OVERLAP_MM: f64 = 10.0;
pub const A0_MARGIN_MM: f64 = 10.0;
pub const MAX_PRINT_TILES: usize = 500;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PrintStyle {
    Outline,
    Dash,
    Dot,
    DashDot,
    Marking,
    Label,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum PrintPrimitive {
    Line {
        a: Vec2,
        b: Vec2,
        style: PrintStyle,
    },
    Cubics {
        segments: Vec<Cubic>,
        style: PrintStyle,
    },
    Circle {
        center: Vec2,
        radius_mm: f64,
        style: PrintStyle,
    },
    Text {
        pos: Vec2,
        text: String,
        size_mm: f64,
    },
    Vnotch {
        tip: Vec2,
        tangent: Vec2,
        inward: Vec2,
        depth_mm: f64,
        width_mm: f64,
        style: PrintStyle,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BoundsMm {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrintableContent {
    pub primitives: Vec<PrintPrimitive>,
    pub bounds_mm: BoundsMm,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece_spans: Option<Vec<PrintSpan>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PrintSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PageFormat {
    A0,
    A4,
    Letter,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PageSpec {
    pub width_mm: f64,
    pub height_mm: f64,
}

pub fn page_spec(format: PageFormat) -> PageSpec {
    match format {
        PageFormat::A0 => PageSpec {
            width_mm: 841.0,
            height_mm: 1189.0,
        },
        PageFormat::A4 => PageSpec {
            width_mm: 210.0,
            height_mm: 297.0,
        },
        PageFormat::Letter => PageSpec {
            width_mm: 215.9,
            height_mm: 279.4,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Tile {
    pub row: usize,
    pub col: usize,
    pub origin_x_mm: f64,
    pub origin_y_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
}

fn layer_visible(definition: &PatternDefinition, layer_id: &str) -> bool {
    definition
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .and_then(|layer| layer.visible)
        .unwrap_or(true)
}

fn point_visible(definition: &PatternDefinition, name: &str) -> bool {
    definition
        .points
        .get(name)
        .is_some_and(|point| layer_visible(definition, &point.layer))
}

fn segment_visible(definition: &PatternDefinition, name: &str) -> bool {
    definition
        .segments
        .get(name)
        .is_some_and(|segment| layer_visible(definition, &segment.layer))
}

fn curve_visible(definition: &PatternDefinition, name: &str) -> bool {
    definition
        .curves
        .get(name)
        .is_some_and(|curve| layer_visible(definition, &curve.layer))
}

fn is_construction_layer_id(layer_id: &str) -> bool {
    layer_id.trim().eq_ignore_ascii_case("construction")
}

fn point_is_construction(definition: &PatternDefinition, name: &str) -> bool {
    definition
        .points
        .get(name)
        .is_some_and(|point| is_construction_layer_id(&point.layer))
}

fn entity_is_construction(definition: &PatternDefinition, name: &str) -> bool {
    if let Some(segment) = definition.segments.get(name) {
        return is_construction_layer_id(&segment.layer);
    }
    if let Some(curve) = definition.curves.get(name) {
        return is_construction_layer_id(&curve.layer);
    }
    point_is_construction(definition, name)
}

fn emit_point_label(primitives: &mut Vec<PrintPrimitive>, name: &str, pos: Vec2) {
    primitives.push(PrintPrimitive::Text {
        pos: Vec2::new(pos.x + 2.0, pos.y - 2.0),
        text: name.to_string(),
        size_mm: POINT_LABEL_SIZE_MM,
    });
}

fn internal_path_visible(
    definition: &PatternDefinition,
    path: &crate::render::RenderedInternalPath,
) -> bool {
    if let Some(entity) = &path.entity_name {
        return segment_visible(definition, entity) || curve_visible(definition, entity);
    }
    path.edge
        .point_names
        .first()
        .is_some_and(|point| point_visible(definition, point))
}

fn internal_path_print_style(style: pattern_schema::InternalPathStyle) -> PrintStyle {
    match style {
        pattern_schema::InternalPathStyle::Placement => PrintStyle::Dash,
        pattern_schema::InternalPathStyle::Buttonhole => PrintStyle::Marking,
        pattern_schema::InternalPathStyle::Topstitching => PrintStyle::DashDot,
        pattern_schema::InternalPathStyle::FoldGuide => PrintStyle::Dot,
    }
}

fn substitute_label_template(
    template: &str,
    piece: &RenderedPiece,
    definition: &PatternDefinition,
    parameters: &std::collections::BTreeMap<String, f64>,
    print_date: Option<&str>,
) -> String {
    let mut text = template.to_string();
    text = text.replace("{name}", &piece.name);
    text = text.replace("{quantity}", &piece.cut_quantity.to_string());
    text = text.replace("{patternName}", &definition.meta.name);
    let size_index = parameters.get("sizeIndex").copied().unwrap_or(0.0);
    let size_text = if size_index.fract().abs() < 1e-9 {
        format!("{}", size_index as i64)
    } else {
        format!("{size_index}")
    };
    text = text.replace("{sizeIndex}", &size_text);
    text = text.replace("{date}", print_date.unwrap_or(""));
    text
}

fn emit_piece_printables(
    primitives: &mut Vec<PrintPrimitive>,
    definition: &PatternDefinition,
    piece: &RenderedPiece,
    include_seam_allowance: bool,
    parameters: &std::collections::BTreeMap<String, f64>,
    print_date: Option<&str>,
) {
    for boundary_edge in &piece.boundary {
        if boundary_edge.edge.is_curve {
            primitives.push(PrintPrimitive::Cubics {
                segments: boundary_edge.edge.cubics.clone(),
                style: PrintStyle::Outline,
            });
        } else {
            primitives.push(PrintPrimitive::Line {
                a: boundary_edge.edge.start,
                b: boundary_edge.edge.end,
                style: PrintStyle::Outline,
            });
        }
    }

    if include_seam_allowance {
        for segment in &piece.seam_allowance.segments {
            primitives.push(PrintPrimitive::Line {
                a: segment.a,
                b: segment.b,
                style: PrintStyle::Dash,
            });
        }
        if !piece.seam_allowance.curves.is_empty() {
            primitives.push(PrintPrimitive::Cubics {
                segments: piece.seam_allowance.curves.clone(),
                style: PrintStyle::Dash,
            });
        }
    }

    for dart in &piece.dart_intakes {
        if segment_visible(definition, &dart.name) {
            primitives.push(PrintPrimitive::Line {
                a: dart.a,
                b: dart.b,
                style: PrintStyle::Dash,
            });
        }
    }
    for dart in &piece.dart_folds {
        if segment_visible(definition, &dart.name) {
            primitives.push(PrintPrimitive::Line {
                a: dart.a,
                b: dart.b,
                style: PrintStyle::Dot,
            });
        }
    }

    if let Some(grainline) = &piece.grainline {
        if point_visible(definition, &grainline.from) && point_visible(definition, &grainline.to) {
            let a = grainline.a;
            let b = grainline.b;
            primitives.push(PrintPrimitive::Line {
                a,
                b,
                style: PrintStyle::Marking,
            });
            let angle = (b.y - a.y).atan2(b.x - a.x);
            let mut head = |tip: Vec2, dir_angle: f64| {
                for off in [
                    std::f64::consts::PI * 5.0 / 6.0,
                    -std::f64::consts::PI * 5.0 / 6.0,
                ] {
                    primitives.push(PrintPrimitive::Line {
                        a: tip,
                        b: Vec2::new(
                            tip.x + (dir_angle + off).cos() * ARROWHEAD_MM,
                            tip.y + (dir_angle + off).sin() * ARROWHEAD_MM,
                        ),
                        style: PrintStyle::Marking,
                    });
                }
            };
            head(b, angle);
            head(a, angle + std::f64::consts::PI);
        }
    }

    for notch in &piece.notches {
        if !point_visible(definition, &notch.point) {
            continue;
        }
        let Some(frame) = notch.frame else {
            continue;
        };
        let emit = |tip: Vec2, primitives: &mut Vec<PrintPrimitive>| {
            primitives.push(PrintPrimitive::Vnotch {
                tip,
                tangent: frame.tangent,
                inward: frame.inward,
                depth_mm: notch.depth_mm,
                width_mm: notch.width_mm,
                style: PrintStyle::Outline,
            });
        };
        match notch.style {
            pattern_schema::NotchStyle::Single => emit(frame.pos, primitives),
            pattern_schema::NotchStyle::Double => {
                emit(
                    add(frame.pos, scale(frame.tangent, NOTCH_DOUBLE_OFFSET_MM)),
                    primitives,
                );
                emit(
                    sub(frame.pos, scale(frame.tangent, NOTCH_DOUBLE_OFFSET_MM)),
                    primitives,
                );
            }
        }
    }

    for hole in &piece.drill_holes {
        if point_visible(definition, &hole.center) {
            primitives.push(PrintPrimitive::Circle {
                center: hole.position,
                radius_mm: hole.radius_mm,
                style: PrintStyle::Marking,
            });
        }
    }

    // Internal construction/marking paths (schema doc section 9.2): printed
    // inside the piece span so packing carries them with the piece.
    for path in &piece.internal_paths {
        if !internal_path_visible(definition, path) {
            continue;
        }
        let style = internal_path_print_style(path.style);
        if path.edge.is_curve {
            primitives.push(PrintPrimitive::Cubics {
                segments: path.edge.cubics.clone(),
                style,
            });
        } else {
            primitives.push(PrintPrimitive::Line {
                a: path.edge.start,
                b: path.edge.end,
                style,
            });
        }
    }

    // Cut-on-fold notation (schema doc section 9.3): 8 mm ticks pointing
    // into the fabric, starting 10 mm in from each end of the fold edge,
    // plus a centered "fold" label offset 6 mm inward.
    if let Some(fold_edge) = piece.fold_edge {
        if let Some(boundary_edge) = piece.boundary.get(fold_edge) {
            let edge = &boundary_edge.edge;
            let centroid = piece.centroid;
            let inward_at = |pos: Vec2, tangent: Vec2| -> Vec2 {
                let n = crate::geometry::perp(tangent);
                if crate::geometry::dot(n, crate::geometry::sub(centroid, pos)) >= 0.0 {
                    n
                } else {
                    crate::geometry::scale(n, -1.0)
                }
            };
            let edge_len = crate::geometry::dist(edge.start, edge.end);
            if edge_len > 24.0 {
                for (from, towards) in [(edge.start, edge.end), (edge.end, edge.start)] {
                    let dir = crate::geometry::normalize(crate::geometry::sub(towards, from));
                    if let Ok(dir) = dir {
                        let base = crate::geometry::add(from, crate::geometry::scale(dir, 10.0));
                        let inward = inward_at(base, dir);
                        primitives.push(PrintPrimitive::Line {
                            a: base,
                            b: crate::geometry::add(base, crate::geometry::scale(inward, 8.0)),
                            style: PrintStyle::Marking,
                        });
                    }
                }
                let mid = crate::geometry::scale(crate::geometry::add(edge.start, edge.end), 0.5);
                let mid_dir =
                    crate::geometry::normalize(crate::geometry::sub(edge.end, edge.start));
                if let Ok(dir) = mid_dir {
                    let inward = inward_at(mid, dir);
                    primitives.push(PrintPrimitive::Text {
                        pos: crate::geometry::add(mid, crate::geometry::scale(inward, 6.0)),
                        text: "fold".to_string(),
                        size_mm: 3.0,
                    });
                }
            }
        }
    }

    // Piece label (schema doc section 9.4): a template replaces the v0
    // default two-line rendering; without one the default applies unchanged.
    if let Some(label) = &piece.label {
        let text =
            substitute_label_template(&label.template, piece, definition, parameters, print_date);
        primitives.push(PrintPrimitive::Text {
            pos: piece.centroid,
            text,
            size_mm: label.size_mm.unwrap_or(3.5),
        });
    } else {
        primitives.push(PrintPrimitive::Text {
            pos: piece.centroid,
            text: piece.name.clone(),
            size_mm: PIECE_NAME_SIZE_MM,
        });
        primitives.push(PrintPrimitive::Text {
            pos: Vec2::new(
                piece.centroid.x,
                piece.centroid.y + PIECE_NAME_SIZE_MM + PIECE_CUT_SIZE_MM,
            ),
            text: format!("Cut {}", piece.cut_quantity),
            size_mm: PIECE_CUT_SIZE_MM,
        });
    }
}

pub fn collect_printable(
    definition: &PatternDefinition,
    render: &RenderedPattern,
    include_seam_allowance: bool,
    print_date: Option<&str>,
) -> PrintableContent {
    let mut primitives = Vec::new();

    if !render.pieces.is_empty() {
        let mut piece_entities = BTreeSet::new();
        for piece in &render.pieces {
            piece_entities.extend(piece.entity_names.iter().cloned());
        }
        let mut spans = Vec::new();
        for piece in &render.pieces {
            let start = primitives.len();
            emit_piece_printables(
                &mut primitives,
                definition,
                piece,
                include_seam_allowance,
                &render.parameters,
                print_date,
            );
            for name in &piece.entity_names {
                if definition.points.contains_key(name)
                    && point_visible(definition, name)
                    && !point_is_construction(definition, name)
                {
                    if let Some(pos) = render.points.get(name) {
                        emit_point_label(&mut primitives, name, *pos);
                    }
                }
            }
            spans.push(PrintSpan {
                start,
                end: primitives.len(),
            });
        }

        for (name, edge) in &render.segments {
            if piece_entities.contains(name)
                || !segment_visible(definition, name)
                || entity_is_construction(definition, name)
            {
                continue;
            }
            primitives.push(PrintPrimitive::Line {
                a: edge.start,
                b: edge.end,
                style: PrintStyle::Outline,
            });
        }
        for (name, edge) in &render.curves {
            if piece_entities.contains(name)
                || !curve_visible(definition, name)
                || entity_is_construction(definition, name)
            {
                continue;
            }
            primitives.push(PrintPrimitive::Cubics {
                segments: edge.cubics.clone(),
                style: PrintStyle::Outline,
            });
        }
        for (name, pos) in &render.points {
            if piece_entities.contains(name)
                || !point_visible(definition, name)
                || point_is_construction(definition, name)
            {
                continue;
            }
            emit_point_label(&mut primitives, name, *pos);
        }
        return PrintableContent {
            bounds_mm: compute_bounds(&primitives),
            primitives,
            piece_spans: Some(spans),
        };
    }

    for (name, edge) in &render.segments {
        if segment_visible(definition, name) {
            primitives.push(PrintPrimitive::Line {
                a: edge.start,
                b: edge.end,
                style: PrintStyle::Outline,
            });
        }
    }
    for (name, edge) in &render.curves {
        if curve_visible(definition, name) {
            primitives.push(PrintPrimitive::Cubics {
                segments: edge.cubics.clone(),
                style: PrintStyle::Outline,
            });
        }
    }
    for (name, pos) in &render.points {
        if point_visible(definition, name) {
            emit_point_label(&mut primitives, name, *pos);
        }
    }
    PrintableContent {
        bounds_mm: compute_bounds(&primitives),
        primitives,
        piece_spans: None,
    }
}

pub fn compute_bounds(primitives: &[PrintPrimitive]) -> BoundsMm {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut grow = |x: f64, y: f64| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    for primitive in primitives {
        match primitive {
            PrintPrimitive::Line { a, b, .. } => {
                grow(a.x, a.y);
                grow(b.x, b.y);
            }
            PrintPrimitive::Cubics { segments, .. } => {
                for cubic in segments {
                    for point in [cubic.p0, cubic.c1, cubic.c2, cubic.p3] {
                        grow(point.x, point.y);
                    }
                }
            }
            PrintPrimitive::Circle {
                center, radius_mm, ..
            } => {
                grow(center.x - radius_mm, center.y - radius_mm);
                grow(center.x + radius_mm, center.y + radius_mm);
            }
            PrintPrimitive::Vnotch {
                tip,
                tangent,
                inward,
                depth_mm,
                width_mm,
                ..
            } => {
                let half_width = width_mm / 2.0;
                grow(
                    tip.x - tangent.x.abs() * half_width,
                    tip.y - tangent.y.abs() * half_width,
                );
                grow(
                    tip.x + tangent.x.abs() * half_width,
                    tip.y + tangent.y.abs() * half_width,
                );
                grow(tip.x + inward.x * depth_mm, tip.y + inward.y * depth_mm);
            }
            PrintPrimitive::Text { pos, text, size_mm } => {
                grow(pos.x, pos.y - size_mm);
                grow(
                    pos.x + text.len() as f64 * size_mm * 0.6,
                    pos.y + size_mm * 0.3,
                );
            }
        }
    }
    if !min_x.is_finite() {
        return BoundsMm::default();
    }
    BoundsMm {
        min_x,
        min_y,
        max_x,
        max_y,
    }
}

pub fn content_size_mm(bounds: BoundsMm) -> (f64, f64) {
    (
        (bounds.max_x - bounds.min_x).max(0.0),
        (bounds.max_y - bounds.min_y).max(0.0),
    )
}

#[derive(Clone, Debug)]
struct PackBox {
    bounds: BoundsMm,
    spans: Vec<PrintSpan>,
}

fn boxes_of(content: &PrintableContent) -> Vec<PackBox> {
    let Some(piece_spans) = &content.piece_spans else {
        return if content.primitives.is_empty() {
            Vec::new()
        } else {
            vec![PackBox {
                bounds: compute_bounds(&content.primitives),
                spans: vec![PrintSpan {
                    start: 0,
                    end: content.primitives.len(),
                }],
            }]
        };
    };
    if piece_spans.is_empty() {
        return if content.primitives.is_empty() {
            Vec::new()
        } else {
            vec![PackBox {
                bounds: compute_bounds(&content.primitives),
                spans: vec![PrintSpan {
                    start: 0,
                    end: content.primitives.len(),
                }],
            }]
        };
    }

    let mut boxes = piece_spans
        .iter()
        .map(|span| PackBox {
            bounds: compute_bounds(&content.primitives[span.start..span.end]),
            spans: vec![*span],
        })
        .collect::<Vec<_>>();
    let mut owned = BTreeSet::new();
    for span in piece_spans {
        for index in span.start..span.end {
            owned.insert(index);
        }
    }
    let free = content
        .primitives
        .iter()
        .enumerate()
        .filter(|(index, _)| !owned.contains(index))
        .map(|(_, primitive)| primitive.clone())
        .collect::<Vec<_>>();
    if !free.is_empty() {
        let mut spans = Vec::new();
        let mut index = 0;
        while index < content.primitives.len() {
            if owned.contains(&index) {
                index += 1;
                continue;
            }
            let start = index;
            while index < content.primitives.len() && !owned.contains(&index) {
                index += 1;
            }
            spans.push(PrintSpan { start, end: index });
        }
        boxes.push(PackBox {
            bounds: compute_bounds(&free),
            spans,
        });
    }
    boxes
}

pub fn translate_primitive(primitive: &PrintPrimitive, dx: f64, dy: f64) -> PrintPrimitive {
    let v = |q: Vec2| Vec2::new(q.x + dx, q.y + dy);
    match primitive {
        PrintPrimitive::Line { a, b, style } => PrintPrimitive::Line {
            a: v(*a),
            b: v(*b),
            style: *style,
        },
        PrintPrimitive::Cubics { segments, style } => PrintPrimitive::Cubics {
            segments: segments
                .iter()
                .map(|c| Cubic {
                    p0: v(c.p0),
                    c1: v(c.c1),
                    c2: v(c.c2),
                    p3: v(c.p3),
                })
                .collect(),
            style: *style,
        },
        PrintPrimitive::Circle {
            center,
            radius_mm,
            style,
        } => PrintPrimitive::Circle {
            center: v(*center),
            radius_mm: *radius_mm,
            style: *style,
        },
        PrintPrimitive::Text { pos, text, size_mm } => PrintPrimitive::Text {
            pos: v(*pos),
            text: text.clone(),
            size_mm: *size_mm,
        },
        PrintPrimitive::Vnotch {
            tip,
            tangent,
            inward,
            depth_mm,
            width_mm,
            style,
        } => PrintPrimitive::Vnotch {
            tip: v(*tip),
            tangent: *tangent,
            inward: *inward,
            depth_mm: *depth_mm,
            width_mm: *width_mm,
            style: *style,
        },
    }
}

fn shelf_pack(boxes: &[PackBox], max_width: f64, max_height: f64, gap: f64) -> Option<Vec<Vec2>> {
    let mut order = boxes
        .iter()
        .enumerate()
        .map(|(index, pack_box)| {
            (
                index,
                pack_box.bounds.max_x - pack_box.bounds.min_x,
                pack_box.bounds.max_y - pack_box.bounds.min_y,
            )
        })
        .collect::<Vec<_>>();
    order.sort_by(|a, b| {
        b.2.partial_cmp(&a.2)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut placements: Vec<Option<Vec2>> = vec![None; boxes.len()];
    let mut x = 0.0;
    let mut y = 0.0;
    let mut shelf_h = 0.0;
    for (index, width, height) in order {
        if width > max_width {
            return None;
        }
        if x > 0.0 && x + width > max_width {
            y += shelf_h + gap;
            x = 0.0;
            shelf_h = 0.0;
        }
        placements[index] = Some(Vec2::new(x, y));
        x += width + gap;
        shelf_h = shelf_h.max(height);
    }
    if y + shelf_h > max_height {
        return None;
    }
    placements.into_iter().collect()
}

fn lattice_pack(boxes: &[PackBox], snap_y: f64, gap: f64) -> Vec<Vec2> {
    let mut order = boxes
        .iter()
        .enumerate()
        .map(|(index, pack_box)| (index, pack_box.bounds.max_y - pack_box.bounds.min_y))
        .collect::<Vec<_>>();
    order.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut placements: Vec<Option<Vec2>> = vec![None; boxes.len()];
    let mut cursor_y = 0.0;
    for (index, height) in order {
        let snapped_y = ((cursor_y - 1e-9) / snap_y).ceil() * snap_y;
        placements[index] = Some(Vec2::new(0.0, snapped_y));
        cursor_y = snapped_y + height + gap;
    }
    placements.into_iter().flatten().collect()
}

fn apply_placements(
    content: &PrintableContent,
    boxes: &[PackBox],
    placements: &[Vec2],
) -> PrintableContent {
    let mut primitives = content.primitives.clone();
    for (box_index, pack_box) in boxes.iter().enumerate() {
        let dx = placements[box_index].x - pack_box.bounds.min_x;
        let dy = placements[box_index].y - pack_box.bounds.min_y;
        for span in &pack_box.spans {
            for primitive in primitives.iter_mut().take(span.end).skip(span.start) {
                *primitive = translate_primitive(&primitive.clone(), dx, dy);
            }
        }
    }
    PrintableContent {
        bounds_mm: compute_bounds(&primitives),
        primitives,
        piece_spans: content.piece_spans.clone(),
    }
}

pub fn pack_for_print(content: &PrintableContent, format: PageFormat) -> Option<PrintableContent> {
    let boxes = boxes_of(content);
    if boxes.is_empty() {
        return Some(content.clone());
    }

    if format == PageFormat::A0 {
        let spec = page_spec(PageFormat::A0);
        let portrait = (
            spec.width_mm - 2.0 * A0_MARGIN_MM,
            spec.height_mm - 2.0 * A0_MARGIN_MM,
        );
        let landscape = (portrait.1, portrait.0);
        for (width, height) in [portrait, landscape] {
            if let Some(placements) = shelf_pack(&boxes, width, height, PACK_GAP_MM) {
                return Some(apply_placements(content, &boxes, &placements));
            }
        }
        return None;
    }

    let spec = page_spec(format);
    let step_y = spec.height_mm - 2.0 * DEFAULT_MARGIN_MM - DEFAULT_OVERLAP_MM;
    let placements = lattice_pack(&boxes, step_y, PACK_GAP_MM);
    Some(apply_placements(content, &boxes, &placements))
}

pub fn compute_tiles(
    bounds_mm: BoundsMm,
    page_spec: PageSpec,
    margin_mm: f64,
    overlap_mm: f64,
) -> KernelResult<Vec<Tile>> {
    let tile_w = page_spec.width_mm - 2.0 * margin_mm;
    let tile_h = page_spec.height_mm - 2.0 * margin_mm;
    let step_x = tile_w - overlap_mm;
    let step_y = tile_h - overlap_mm;
    if step_x <= 0.0 || step_y <= 0.0 {
        return Err(KernelError::validation(format!(
            "Page {}x{} mm leaves no printable step (margin {} mm, overlap {} mm)",
            page_spec.width_mm, page_spec.height_mm, margin_mm, overlap_mm
        )));
    }
    let content_w = (bounds_mm.max_x - bounds_mm.min_x).max(0.0);
    let content_h = (bounds_mm.max_y - bounds_mm.min_y).max(0.0);
    let cols = ((content_w - overlap_mm) / step_x).ceil().max(1.0) as usize;
    let rows = ((content_h - overlap_mm) / step_y).ceil().max(1.0) as usize;
    if cols.saturating_mul(rows) > MAX_PRINT_TILES {
        return Err(KernelError::validation(format!(
            "Print layout requires {}x{} tiles, exceeding the {}-tile safety limit",
            rows, cols, MAX_PRINT_TILES
        )));
    }
    let mut tiles = Vec::new();
    for row in 0..rows {
        for col in 0..cols {
            tiles.push(Tile {
                row,
                col,
                origin_x_mm: bounds_mm.min_x + col as f64 * step_x,
                origin_y_mm: bounds_mm.min_y + row as f64 * step_y,
                width_mm: tile_w,
                height_mm: tile_h,
            });
        }
    }
    Ok(tiles)
}

pub fn tile_label(row: usize, col: usize) -> String {
    let mut n = row as i64;
    let mut letters = String::new();
    loop {
        letters.insert(0, (b'A' + (n.rem_euclid(26)) as u8) as char);
        n = n.div_euclid(26) - 1;
        if n < 0 {
            break;
        }
    }
    format!("{letters}{}", col + 1)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum A0Orientation {
    Portrait,
    Landscape,
}

pub fn a0_orientation(bounds_mm: BoundsMm, margin_mm: f64) -> Option<A0Orientation> {
    let w = bounds_mm.max_x - bounds_mm.min_x;
    let h = bounds_mm.max_y - bounds_mm.min_y;
    let spec = page_spec(PageFormat::A0);
    let usable_w = spec.width_mm - 2.0 * margin_mm;
    let usable_h = spec.height_mm - 2.0 * margin_mm;
    if w <= usable_w && h <= usable_h {
        Some(A0Orientation::Portrait)
    } else if h <= usable_w && w <= usable_h {
        Some(A0Orientation::Landscape)
    } else {
        None
    }
}
