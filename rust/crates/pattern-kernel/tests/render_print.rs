use pattern_kernel::evaluate::{evaluate_pattern, EvaluationOptions};
use pattern_kernel::geometry::Vec2;
use pattern_kernel::print::{
    a0_orientation, compute_bounds, compute_tiles, content_size_mm, pack_for_print, page_spec,
    tile_label, A0Orientation, BoundsMm, PageFormat, PrintPrimitive, PrintableContent,
    DEFAULT_MARGIN_MM, DEFAULT_OVERLAP_MM,
};
use pattern_kernel::render::render_pattern;
use pattern_schema::PatternDefinition;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn skirt_definition() -> PatternDefinition {
    serde_json::from_str(SKIRT).unwrap()
}

fn skirt_render() -> pattern_kernel::render::RenderedPattern {
    render_pattern(&skirt_definition(), &EvaluationOptions::default()).unwrap()
}

fn bounds_overlap(a: BoundsMm, b: BoundsMm) -> bool {
    a.min_x < b.max_x && a.max_x > b.min_x && a.min_y < b.max_y && a.max_y > b.min_y
}

fn span_bounds(content: &PrintableContent) -> Vec<BoundsMm> {
    content
        .piece_spans
        .as_ref()
        .unwrap()
        .iter()
        .map(|span| compute_bounds(&content.primitives[span.start..span.end]))
        .collect()
}

#[test]
fn render_produces_schema_geometry_and_piece_markings() {
    let render = skirt_render();
    assert_eq!(render.points.len(), 37);
    assert_eq!(render.segments.len(), 17);
    assert_eq!(render.curves.len(), 4);
    assert_eq!(render.pieces.len(), 2);
    let back = render
        .pieces
        .iter()
        .find(|piece| piece.id == "skirt-back")
        .unwrap();
    assert!(back.boundary.iter().any(|edge| edge.edge.is_curve));
    assert!(!back.seam_allowance.segments.is_empty() || !back.seam_allowance.curves.is_empty());
    assert!(back.grainline.is_some());
    assert_eq!(back.notches.len(), 1);
    assert!(!back.dart_intakes.is_empty());
    assert!(!back.dart_folds.is_empty());
    assert_eq!(back.drill_holes.len(), 2);
    assert!(back.entity_names.contains("back waist"));
}

#[test]
fn point_deltas_are_post_evaluation_and_propagate_to_dependents() {
    let mut definition = PatternDefinition {
        schema_version: 1,
        meta: pattern_schema::PatternMeta {
            name: "delta test".to_string(),
            description: None,
            source: None,
            tags: Vec::new(),
            author_user_id: None,
            parent_id: None,
        },
        parameters: BTreeMap::new(),
        layers: vec![pattern_schema::Layer {
            id: "main".to_string(),
            visible: Some(true),
        }],
        points: BTreeMap::from([
            (
                "a".to_string(),
                pattern_schema::Point {
                    layer: "main".to_string(),
                    x: "0".to_string(),
                    y: "0".to_string(),
                    roles: Vec::new(),
                },
            ),
            (
                "b".to_string(),
                pattern_schema::Point {
                    layer: "main".to_string(),
                    x: "point(\"a\").x + 10".to_string(),
                    y: "point(\"a\").y".to_string(),
                    roles: Vec::new(),
                },
            ),
        ]),
        segments: BTreeMap::new(),
        curves: BTreeMap::new(),
        pieces: Vec::new(),
        ops: Vec::new(),
    };
    let base = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    assert_eq!(base.points["b"], Vec2::new(10.0, 0.0));
    let mut options = EvaluationOptions::default();
    options
        .point_deltas
        .insert("a".to_string(), Vec2::new(5.0, -2.0));
    let altered = evaluate_pattern(&definition, &options).unwrap();
    assert_eq!(altered.points["a"], Vec2::new(5.0, -2.0));
    assert_eq!(altered.points["b"], Vec2::new(15.0, -2.0));
    definition.points.get_mut("a").unwrap().x = "1".to_string();
    assert_eq!(definition.points["a"].x, "1");
}

#[test]
fn printable_contains_every_primitive_kind_and_piece_labels() {
    let render = skirt_render();
    let printable =
        pattern_kernel::print::collect_printable(&skirt_definition(), &render, true, None);
    assert!(!printable.primitives.is_empty());
    assert!(printable
        .primitives
        .iter()
        .any(|p| matches!(p, PrintPrimitive::Line { .. })));
    assert!(printable
        .primitives
        .iter()
        .any(|p| matches!(p, PrintPrimitive::Cubics { .. })));
    assert!(printable
        .primitives
        .iter()
        .any(|p| matches!(p, PrintPrimitive::Vnotch { .. })));
    assert!(printable
        .primitives
        .iter()
        .any(|p| matches!(p, PrintPrimitive::Circle { .. })));
    let texts = printable
        .primitives
        .iter()
        .filter_map(|p| match p {
            PrintPrimitive::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(texts.contains(&"Back"));
    assert!(texts.contains(&"Front"));
    assert!(texts.contains(&"Cut 2"));
    assert_eq!(printable.piece_spans.as_ref().unwrap().len(), 2);
    assert!(printable.bounds_mm.max_y > printable.bounds_mm.min_y + 500.0);
}

#[test]
fn disabling_seam_allowance_shrinks_print_bounds() {
    let definition = skirt_definition();
    let render = skirt_render();
    let with_sa = pattern_kernel::print::collect_printable(&definition, &render, true, None);
    let without_sa = pattern_kernel::print::collect_printable(&definition, &render, false, None);
    assert!(without_sa.bounds_mm.max_y < with_sa.bounds_mm.max_y - 30.0);
    assert!(without_sa.primitives.len() < with_sa.primitives.len());
}

#[test]
fn construction_is_excluded_with_pieces_and_included_in_pieceless_fallback() {
    let mut definition = skirt_definition();
    let render = skirt_render();
    let with_pieces = pattern_kernel::print::collect_printable(&definition, &render, true, None);
    assert!(with_pieces.primitives.iter().all(|primitive| {
        !matches!(primitive, PrintPrimitive::Text { text, .. } if text == "back hip reference left")
    }));

    definition.pieces.clear();
    let fallback_render = render_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let fallback =
        pattern_kernel::print::collect_printable(&definition, &fallback_render, true, None);
    assert!(fallback.piece_spans.is_none());
    assert!(fallback.primitives.len() > with_pieces.primitives.len() / 2);
}

#[test]
fn kernel_work_json_evaluates_renders_and_packs_in_one_bulk_result() {
    let definition = skirt_definition();
    let request = serde_json::json!({
        "pattern": definition,
        "evaluation": {
            "units": "metric",
            "pointDeltas": {
                "Back Waist Mid": { "x": 2.0, "y": -1.0 }
            }
        },
        "print": {
            "includeSeamAllowance": true,
            "format": "a0",
            "pack": true
        }
    });
    let response_json =
        pattern_kernel::api::perform_kernel_work_json(&request.to_string()).unwrap();
    let response: serde_json::Value = serde_json::from_str(&response_json).unwrap();
    assert!(response["evaluation"]["points"]["Back Waist Mid"].is_object());
    assert!(response["render"]["pieces"].as_array().unwrap().len() >= 2);
    assert_eq!(response["print"]["format"], "a0");
    assert_eq!(response["print"]["packed"], true);
    assert!(
        response["print"]["content"]["primitives"]
            .as_array()
            .unwrap()
            .len()
            > 20
    );
}

#[test]
fn kernel_work_json_rejects_invalid_requests_and_pieceless_print_has_no_spans() {
    let error = pattern_kernel::api::perform_kernel_work_json("{").unwrap_err();
    assert!(error.contains("invalid kernel work request"));
    let oversized = " ".repeat(pattern_kernel::api::MAX_KERNEL_WORK_JSON_BYTES + 1);
    let error = pattern_kernel::api::perform_kernel_work_json(&oversized).unwrap_err();
    assert!(error.contains("too large"));

    let mut definition = skirt_definition();
    definition.pieces.clear();
    let request = serde_json::json!({
        "pattern": definition,
        "print": {
            "includeSeamAllowance": true,
            "format": "a0",
            "pack": true
        }
    });
    let response_json =
        pattern_kernel::api::perform_kernel_work_json(&request.to_string()).unwrap();
    let response: serde_json::Value = serde_json::from_str(&response_json).unwrap();
    assert!(response["print"]["content"]["pieceSpans"].is_null());
}

#[test]
fn tiled_print_rejects_oversized_tile_counts() {
    let error = compute_tiles(
        pattern_kernel::print::BoundsMm {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 5000.0,
            max_y: 5000.0,
        },
        page_spec(PageFormat::A4),
        DEFAULT_MARGIN_MM,
        DEFAULT_OVERLAP_MM,
    )
    .unwrap_err();
    assert!(error.to_string().contains("safety limit"));
}

#[test]
fn a0_packing_normalizes_origins_and_avoids_piece_overlap() {
    let definition = skirt_definition();
    let render = skirt_render();
    let printable = pattern_kernel::print::collect_printable(&definition, &render, true, None);
    let packed = pack_for_print(&printable, PageFormat::A0).unwrap();
    assert_eq!(packed.bounds_mm.min_x, 0.0);
    assert_eq!(packed.bounds_mm.min_y, 0.0);
    let boxes = span_bounds(&packed);
    assert_eq!(boxes.len(), 2);
    assert!(!bounds_overlap(boxes[0], boxes[1]));
    for bounds in boxes {
        assert!(bounds.max_x <= 841.0 - 20.0);
        assert!(bounds.max_y <= 1189.0 - 20.0);
    }
}

#[test]
fn tiled_packing_snaps_piece_origins_to_the_lattice() {
    let definition = skirt_definition();
    let render = skirt_render();
    let printable = pattern_kernel::print::collect_printable(&definition, &render, true, None);
    let packed = pack_for_print(&printable, PageFormat::A4).unwrap();
    let step_y = 297.0 - 2.0 * DEFAULT_MARGIN_MM - DEFAULT_OVERLAP_MM;
    for bounds in span_bounds(&packed) {
        assert!((bounds.min_x - packed.bounds_mm.min_x).abs() < 1e-6);
        let k = (bounds.min_y - packed.bounds_mm.min_y) / step_y;
        assert!((k - k.round()).abs() < 1e-6);
    }
}

#[test]
fn oversized_single_piece_does_not_fit_a0() {
    let content = PrintableContent {
        primitives: vec![PrintPrimitive::Line {
            a: Vec2::new(0.0, 0.0),
            b: Vec2::new(2000.0, 3000.0),
            style: pattern_kernel::print::PrintStyle::Outline,
        }],
        bounds_mm: BoundsMm {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 2000.0,
            max_y: 3000.0,
        },
        piece_spans: Some(vec![pattern_kernel::print::PrintSpan { start: 0, end: 1 }]),
    };
    assert!(pack_for_print(&content, PageFormat::A0).is_none());
}

#[test]
fn tiling_matches_v1_grid_overlap_labels_and_page_sizes() {
    let a4 = pattern_kernel::print::page_spec(PageFormat::A4);
    let tiles = compute_tiles(
        BoundsMm {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 450.0,
            max_y: 620.0,
        },
        a4,
        DEFAULT_MARGIN_MM,
        DEFAULT_OVERLAP_MM,
    )
    .unwrap();
    assert_eq!(tiles.len(), 9);
    assert!((tiles[1].origin_x_mm - 190.0).abs() < 1e-9);
    assert!((tiles[3].origin_y_mm - 277.0).abs() < 1e-9);
    assert_eq!(tile_label(0, 0), "A1");
    assert_eq!(tile_label(25, 0), "Z1");
    assert_eq!(tile_label(26, 0), "AA1");

    let single = compute_tiles(
        BoundsMm {
            min_x: 10.0,
            min_y: 20.0,
            max_x: 110.0,
            max_y: 70.0,
        },
        a4,
        DEFAULT_MARGIN_MM,
        DEFAULT_OVERLAP_MM,
    )
    .unwrap();
    assert_eq!(single.len(), 1);
    assert!((single[0].width_mm - 200.0).abs() < 1e-9);
    assert!((single[0].height_mm - 287.0).abs() < 1e-9);

    let letter = pattern_kernel::print::page_spec(PageFormat::Letter);
    assert!((letter.width_mm - 215.9).abs() < 1e-9);
    assert!((letter.height_mm - 279.4).abs() < 1e-9);
}

#[test]
fn a0_orientation_matches_fitting_rules_and_content_size_is_nonnegative() {
    assert_eq!(
        a0_orientation(
            BoundsMm {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 600.0,
                max_y: 800.0,
            },
            10.0,
        ),
        Some(A0Orientation::Portrait)
    );
    assert_eq!(
        a0_orientation(
            BoundsMm {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 1100.0,
                max_y: 800.0,
            },
            10.0,
        ),
        Some(A0Orientation::Landscape)
    );
    assert_eq!(
        a0_orientation(
            BoundsMm {
                min_x: 0.0,
                min_y: 0.0,
                max_x: 830.0,
                max_y: 1170.0,
            },
            10.0,
        ),
        None
    );
    assert_eq!(content_size_mm(BoundsMm::default()), (0.0, 0.0));
}
