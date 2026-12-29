//! Piece-metadata vNext regression suite (#44), implementing schema doc §9.
//! Each test names the clause it pins. All five features are additive —
//! every test here uses the new fields explicitly; migration-proof behavior
//! (v0 documents evaluating identically) is covered by the pre-existing
//! canonical/golden suites passing unchanged.

use pattern_kernel::evaluate::{edge_endpoint_names, validate_definition, EvaluationOptions};
use pattern_kernel::print::{collect_printable, pack_for_print, PageFormat, PrintPrimitive};
use pattern_kernel::render::render_pattern;
use pattern_schema::{
    BoundaryEdge, EdgeRef, InternalPath, InternalPathStyle, Layer, Notch, NotchStyle,
    PatternDefinition, PatternMeta, Piece, PieceLabel, Point, Segment,
};
use std::collections::BTreeMap;

fn base_definition() -> PatternDefinition {
    PatternDefinition {
        schema_version: 1,
        meta: PatternMeta {
            name: "vnext test".to_string(),
            description: None,
            source: None,
            tags: vec![],
            author_user_id: None,
            parent_id: None,
        },
        parameters: BTreeMap::new(),
        layers: vec![Layer {
            id: "main".to_string(),
            visible: Some(true),
        }],
        points: BTreeMap::new(),
        segments: BTreeMap::new(),
        curves: BTreeMap::new(),
        pieces: vec![],
        ops: vec![],
    }
}

fn add_point(definition: &mut PatternDefinition, name: &str, x: f64, y: f64) {
    definition.points.insert(
        name.to_string(),
        Point {
            layer: "main".to_string(),
            x: x.to_string(),
            y: y.to_string(),
            roles: vec![],
        },
    );
}

fn inline_edge(a: &str, b: &str) -> EdgeRef {
    EdgeRef::InlinePoints {
        points: vec![a.to_string(), b.to_string()],
        tension: None,
        reverse: None,
    }
}

fn empty_piece(id: &str) -> Piece {
    Piece {
        id: id.to_string(),
        name: id.to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary: vec![],
        grainline: None,
        notches: vec![],
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: vec![],
        fold_edge: None,
        label: None,
    }
}

/// A 100x100 square piece clockwise-ish: a(0,0) b(100,0) c(100,100) d(0,100).
fn square_piece(id: &str, allowances: [f64; 4]) -> (PatternDefinition, Piece) {
    let mut definition = base_definition();
    add_point(&mut definition, "a", 0.0, 0.0);
    add_point(&mut definition, "b", 100.0, 0.0);
    add_point(&mut definition, "c", 100.0, 100.0);
    add_point(&mut definition, "d", 0.0, 100.0);
    let mut piece = empty_piece(id);
    let order = ["a", "b", "c", "d", "a"];
    for (i, window) in order.windows(2).enumerate() {
        piece.boundary.push(BoundaryEdge {
            edge: inline_edge(window[0], window[1]),
            allowance_mm: allowances[i],
        });
    }
    (definition, piece)
}

fn evaluation_options() -> EvaluationOptions {
    EvaluationOptions::default()
}

// ---------- §9.1 richer notch geometry ----------

#[test]
fn notch_default_geometry_matches_v0_constants() {
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.notches.push(Notch {
        point: "b".to_string(),
        style: NotchStyle::Single,
        depth_mm: None,
        width_mm: None,
        angle_deg: None,
    });
    definition.pieces.push(piece);
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let notch = &render.pieces[0].notches[0];
    assert_eq!(notch.depth_mm, 4.0, "v0 depth constant");
    assert_eq!(notch.width_mm, 6.0, "v0 width constant (half-width 3mm)");
}

#[test]
fn notch_explicit_width_and_angle_derivation() {
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.notches.push(Notch {
        point: "b".to_string(),
        style: NotchStyle::Single,
        depth_mm: Some(8.0),
        width_mm: Some(10.0),
        angle_deg: None,
    });
    // angleDeg alternative: width derives as 2*depth*tan(angle/2).
    piece.notches.push(Notch {
        point: "c".to_string(),
        style: NotchStyle::Single,
        depth_mm: Some(4.0),
        width_mm: None,
        angle_deg: Some(90.0),
    });
    definition.pieces.push(piece);
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let explicit = &render.pieces[0].notches[0];
    assert_eq!(explicit.depth_mm, 8.0);
    assert_eq!(explicit.width_mm, 10.0);
    let derived = &render.pieces[0].notches[1];
    assert_eq!(derived.depth_mm, 4.0);
    let expected = 2.0 * 4.0 * (90.0_f64.to_radians() / 2.0).tan();
    assert!(
        (derived.width_mm - expected).abs() < 1e-9,
        "angle derivation: {} vs {expected}",
        derived.width_mm
    );
}

#[test]
fn notch_validation_rejects_bad_geometry() {
    type NotchCase = (Option<f64>, Option<f64>, Option<f64>, &'static str);
    let cases: Vec<NotchCase> = vec![
        (Some(-1.0), None, None, "depthMm negative"),
        (Some(0.0), None, None, "depthMm zero"),
        (None, Some(-2.0), None, "widthMm negative"),
        (None, None, Some(170.0), "angleDeg at 170 bound"),
        (None, None, Some(200.0), "angleDeg beyond"),
        (Some(f64::NAN), None, None, "non-finite"),
        (None, Some(5.0), Some(45.0), "width+angle both present"),
    ];
    for (depth, width, angle, label) in cases {
        let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
        piece.notches.push(Notch {
            point: "b".to_string(),
            style: NotchStyle::Single,
            depth_mm: depth,
            width_mm: width,
            angle_deg: angle,
        });
        definition.pieces.push(piece);
        let error = validate_definition(&definition)
            .expect_err(&format!("{label} must be rejected"))
            .to_string();
        assert!(
            error.contains("b") || error.contains("widthMm") || error.contains("angleDeg"),
            "{label}: error should name the notch or fields: {error}"
        );
    }
}

#[test]
fn notch_geometry_reaches_print_primitives() {
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.notches.push(Notch {
        point: "b".to_string(),
        style: NotchStyle::Single,
        depth_mm: Some(7.5),
        width_mm: Some(9.0),
        angle_deg: None,
    });
    definition.pieces.push(piece);
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let printable = collect_printable(&definition, &render, true, None);
    let vnotch = printable
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            PrintPrimitive::Vnotch {
                depth_mm, width_mm, ..
            } => Some((*depth_mm, *width_mm)),
            _ => None,
        })
        .expect("a vnotch primitive");
    assert_eq!(vnotch, (7.5, 9.0));
}

// ---------- §9.2 internal construction/marking paths ----------

fn square_with_internal_path(
    style: InternalPathStyle,
    edge: EdgeRef,
) -> (PatternDefinition, Piece) {
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.internal_paths.push(InternalPath { edge, style });
    definition.pieces.push(piece.clone());
    (definition, piece)
}

#[test]
fn internal_paths_render_inside_piece_with_style_mapping() {
    use pattern_kernel::print::PrintStyle;
    // placement -> dash, buttonhole -> marking, topstitching -> dashdot, foldGuide -> dot
    for (style, expected) in [
        (InternalPathStyle::Placement, PrintStyle::Dash),
        (InternalPathStyle::Buttonhole, PrintStyle::Marking),
        (InternalPathStyle::Topstitching, PrintStyle::DashDot),
        (InternalPathStyle::FoldGuide, PrintStyle::Dot),
    ] {
        let (definition, _piece) = square_with_internal_path(style, inline_edge("a", "c"));
        let render = render_pattern(&definition, &evaluation_options()).expect("renders");
        let printable = collect_printable(&definition, &render, true, None);
        let found = printable.primitives.iter().any(|primitive| {
            matches!(
                primitive,
                PrintPrimitive::Line { style: line_style, .. } if *line_style == expected
            )
        });
        assert!(found, "{style:?} must map to {expected:?} in print");
    }
}

#[test]
fn internal_paths_travel_with_piece_in_packing() {
    // Two pieces: one with an internal path. After packing, the path must
    // remain inside its piece's primitive span (schema doc §9.2: traveling).
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.internal_paths.push(InternalPath {
        edge: inline_edge("a", "c"),
        style: InternalPathStyle::Placement,
    });
    definition.pieces.push(piece);
    let mut second = empty_piece("q");
    second.boundary = definition.pieces[0].boundary.clone();
    definition.pieces.push(second);
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let printable = collect_printable(&definition, &render, true, None);
    let packed = pack_for_print(&printable, PageFormat::A4).expect("packs");
    let spans = packed.piece_spans.expect("piece spans");
    // Find the placement-styled line (the internal path: a(0,0)-c(100,100)
    // diagonal is the only dash line that is a diagonal; seam allowances are
    // axis-aligned for a square).
    let path_index = packed
        .primitives
        .iter()
        .position(|primitive| matches!(primitive, PrintPrimitive::Line { style: pattern_kernel::print::PrintStyle::Dash, a, b }
            if (a.x - b.x).abs() > 1.0 && (a.y - b.y).abs() > 1.0))
        .expect("internal path line");
    let owner = spans
        .iter()
        .position(|span| path_index >= span.start && path_index < span.end)
        .expect("path must be inside a piece span");
    // Piece p is emitted first; its span owns the path, not piece q's.
    assert_eq!(owner, 0, "internal path must travel with its own piece");
}

#[test]
fn internal_path_unknown_entity_fails_closed() {
    let (definition, _piece) = square_with_internal_path(
        InternalPathStyle::Placement,
        EdgeRef::Segment {
            segment: "nonexistent".to_string(),
            reverse: None,
        },
    );
    let error = validate_definition(&definition)
        .expect_err("unknown entity must reject")
        .to_string();
    assert!(error.contains("nonexistent"), "{error}");
}

#[test]
fn internal_path_duplicating_boundary_is_rejected() {
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    // Boundary uses the entity "seam ab" for its first edge.
    definition.segments.insert(
        "seam ab".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    piece.boundary[0].edge = EdgeRef::Segment {
        segment: "seam ab".to_string(),
        reverse: None,
    };
    piece.internal_paths.push(InternalPath {
        edge: EdgeRef::Segment {
            segment: "seam ab".to_string(),
            reverse: None,
        },
        style: InternalPathStyle::Placement,
    });
    definition.pieces.push(piece);
    let error = validate_definition(&definition)
        .expect_err("boundary duplication must reject")
        .to_string();
    assert!(
        error.contains("already part of the piece boundary"),
        "{error}"
    );
}

// ---------- §9.3 cut-on-fold ----------

#[test]
fn fold_edge_produces_no_allowance_offset() {
    use pattern_kernel::evaluate::evaluate_pattern;
    use pattern_kernel::pieces::compute_seam_allowance_boundary;
    // Edge 0 (a->b along y=0) is the fold: zero allowance by construction.
    let (mut definition, mut piece) = square_piece("p", [0.0, 10.0, 10.0, 10.0]);
    piece.fold_edge = Some(0);
    definition.pieces.push(piece);
    validate_definition(&definition).expect("valid");
    let evaluation = evaluate_pattern(&definition, &evaluation_options()).expect("evaluates");
    let allowance =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0])
            .expect("allowance computes");
    // The fold edge a(0,0)-b(100,0) must not produce an offset segment near
    // y=±10 parallel to it — allowance boundary stays on the seam line.
    let offset_parallel = allowance.segments.iter().any(|segment| {
        let horizontal = (segment.a.y - segment.b.y).abs() < 1e-9;
        let length = (segment.a.x - segment.b.x).abs() > 50.0;
        horizontal && length && (segment.a.y - 0.0).abs() > 5.0 && segment.a.y < 50.0
    });
    assert!(
        !offset_parallel,
        "fold edge must not grow an allowance offset parallel to a-b"
    );
}

#[test]
fn fold_edge_rejects_nonzero_allowance_and_bad_index() {
    let (mut definition, mut piece) = square_piece("p", [5.0, 10.0, 10.0, 10.0]);
    piece.fold_edge = Some(0);
    definition.pieces.push(piece.clone());
    let error = validate_definition(&definition)
        .expect_err("nonzero fold allowance must reject")
        .to_string();
    assert!(error.contains("no allowance"), "{error}");

    piece.fold_edge = Some(9);
    piece.boundary[0].allowance_mm = 0.0;
    definition.pieces[0] = piece;
    let error = validate_definition(&definition)
        .expect_err("out-of-range fold index must reject")
        .to_string();
    assert!(error.contains("outside"), "{error}");
}

#[test]
fn fold_marking_renders_ticks_and_text() {
    let (mut definition, mut piece) = square_piece("p", [0.0, 10.0, 10.0, 10.0]);
    piece.fold_edge = Some(0);
    definition.pieces.push(piece);
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let printable = collect_printable(&definition, &render, true, None);
    let fold_text = printable.primitives.iter().any(|primitive| {
        matches!(
            primitive,
            PrintPrimitive::Text { text, .. } if text == "fold"
        )
    });
    assert!(fold_text, "fold text must print");
    // Two marking-styled ticks perpendicular to the fold edge (a-b is
    // horizontal along y=0; ticks are vertical 8mm lines near x=10 and x=90).
    let ticks: Vec<_> = printable
        .primitives
        .iter()
        .filter(|primitive| {
            matches!(primitive, PrintPrimitive::Line {
            style: pattern_kernel::print::PrintStyle::Marking, a, b
        } if (a.x - b.x).abs() < 1e-6 && ((a.y - b.y).abs() - 8.0).abs() < 1e-6)
        })
        .collect();
    assert_eq!(ticks.len(), 2, "two fold ticks print");
}

// ---------- §9.4 piece labels ----------

fn labeled_square(template: &str) -> (PatternDefinition, Piece) {
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.label = Some(PieceLabel {
        template: template.to_string(),
        size_mm: None,
    });
    definition.pieces.push(piece.clone());
    (definition, piece)
}

#[test]
fn label_template_substitutes_bounded_placeholders() {
    let (mut definition, _piece) =
        labeled_square("{name} x{quantity} {patternName} size {sizeIndex}");
    definition.parameters.insert(
        "sizeIndex".to_string(),
        pattern_schema::Parameter {
            kind: pattern_schema::ParameterKind::Body,
            default_mm: Some(12.0),
            min_mm: None,
            max_mm: None,
            expr: None,
        },
    );
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let printable = collect_printable(&definition, &render, true, None);
    let label = printable
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            PrintPrimitive::Text { text, pos, .. } if *pos == render.pieces[0].centroid => {
                Some(text.clone())
            }
            _ => None,
        })
        .expect("label text at centroid");
    assert_eq!(label, "p x1 vnext test size 12");
    // The default "Cut 1" line is replaced, not duplicated.
    let cut_line = printable.primitives.iter().any(|primitive| {
        matches!(
            primitive,
            PrintPrimitive::Text { text, .. } if text == "Cut 1"
        )
    });
    assert!(!cut_line, "template replaces the default cut line");
}

#[test]
fn label_date_substitution_is_explicit() {
    let (definition, _piece) = labeled_square("made {date}");
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let without_date = collect_printable(&definition, &render, true, None);
    let text_without = without_date
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            PrintPrimitive::Text { text, pos, .. } if *pos == render.pieces[0].centroid => {
                Some(text.clone())
            }
            _ => None,
        })
        .expect("label");
    assert_eq!(text_without, "made ", "no date metadata means empty");

    let with_date = collect_printable(&definition, &render, true, Some("2026-06-10"));
    let text_with = with_date
        .primitives
        .iter()
        .find_map(|primitive| match primitive {
            PrintPrimitive::Text { text, pos, .. } if *pos == render.pieces[0].centroid => {
                Some(text.clone())
            }
            _ => None,
        })
        .expect("label");
    assert_eq!(text_with, "made 2026-06-10");
}

#[test]
fn label_validation_rejects_bad_templates() {
    for (template, label) in [
        ("{bogus}", "unsupported placeholder"),
        ("{name", "unterminated placeholder"),
        (&"x".repeat(201), "over-length template"),
    ] {
        let (definition, _piece) = labeled_square(template);
        let error = validate_definition(&definition)
            .expect_err(&format!("{label} must reject"))
            .to_string();
        assert!(
            error.contains("placeholder") || error.contains("200-character"),
            "{label}: {error}"
        );
    }
    // Invalid sizeMm.
    let (mut definition, mut piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
    piece.label = Some(PieceLabel {
        template: "x".to_string(),
        size_mm: Some(-1.0),
    });
    definition.pieces.push(piece);
    assert!(validate_definition(&definition).is_err(), "negative sizeMm");
}

#[test]
fn absent_label_keeps_v0_default_rendering() {
    let (definition, _piece) = {
        let (mut definition, piece) = square_piece("p", [10.0, 10.0, 10.0, 10.0]);
        definition.pieces.push(piece.clone());
        (definition, piece)
    };
    let render = render_pattern(&definition, &evaluation_options()).expect("renders");
    let printable = collect_printable(&definition, &render, true, None);
    let has_cut = printable.primitives.iter().any(|primitive| {
        matches!(
            primitive,
            PrintPrimitive::Text { text, .. } if text == "Cut 1"
        )
    });
    assert!(has_cut, "v0 default cut line unchanged without a label");
}

// ---------- §9.5 reverse-traversal flag ----------

#[test]
fn reverse_flag_flips_segment_and_curve_endpoints() {
    let mut definition = base_definition();
    add_point(&mut definition, "a", 0.0, 0.0);
    add_point(&mut definition, "b", 100.0, 0.0);
    definition.segments.insert(
        "seam".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    let forward = edge_endpoint_names(
        &definition,
        &EdgeRef::Segment {
            segment: "seam".to_string(),
            reverse: None,
        },
    )
    .expect("forward");
    assert_eq!(forward, ("a".to_string(), "b".to_string()));
    let reversed = edge_endpoint_names(
        &definition,
        &EdgeRef::Segment {
            segment: "seam".to_string(),
            reverse: Some(true),
        },
    )
    .expect("reversed");
    assert_eq!(reversed, ("b".to_string(), "a".to_string()));
}

#[test]
fn reverse_composes_with_closure_validation() {
    // A square written with one reversed segment entity: edges a->b, b->c,
    // then entity "cd seam" (stored c->d) traversed in reverse becomes
    // d->c — wrong direction, closure must FAIL; correct use traverses
    // forward as c->d. Pin both directions.
    let mut definition = base_definition();
    add_point(&mut definition, "a", 0.0, 0.0);
    add_point(&mut definition, "b", 100.0, 0.0);
    add_point(&mut definition, "c", 100.0, 100.0);
    add_point(&mut definition, "d", 0.0, 100.0);
    definition.segments.insert(
        "cd seam".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "c".to_string(),
            to: "d".to_string(),
            roles: vec![],
        },
    );
    let mut piece = empty_piece("p");
    piece.boundary = vec![
        BoundaryEdge {
            edge: inline_edge("a", "b"),
            allowance_mm: 10.0,
        },
        BoundaryEdge {
            edge: inline_edge("b", "c"),
            allowance_mm: 10.0,
        },
        BoundaryEdge {
            edge: EdgeRef::Segment {
                segment: "cd seam".to_string(),
                reverse: None,
            },
            allowance_mm: 10.0,
        },
        BoundaryEdge {
            edge: inline_edge("d", "a"),
            allowance_mm: 10.0,
        },
    ];
    definition.pieces.push(piece.clone());
    assert!(
        validate_definition(&definition).is_ok(),
        "forward traversal closes: {:?}",
        validate_definition(&definition).err()
    );

    // Reverse the SAME entity: c->d becomes d->c, breaking closure.
    piece.boundary[2].edge = EdgeRef::Segment {
        segment: "cd seam".to_string(),
        reverse: Some(true),
    };
    definition.pieces[0] = piece;
    let error = validate_definition(&definition)
        .expect_err("reversed traversal breaks closure")
        .to_string();
    assert!(error.contains("not closed"), "{error}");
}

#[test]
fn reverse_preserves_entity_identity_for_piece_ownership() {
    // The feature's purpose: reversed edges keep entity names for piece
    // ownership and len() — unlike inline reversed spans.
    let mut definition = base_definition();
    add_point(&mut definition, "a", 0.0, 0.0);
    add_point(&mut definition, "b", 100.0, 0.0);
    definition.segments.insert(
        "seam".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    let mut piece = empty_piece("p");
    piece.boundary = vec![BoundaryEdge {
        edge: EdgeRef::Segment {
            segment: "seam".to_string(),
            reverse: Some(true),
        },
        allowance_mm: 10.0,
    }];
    use pattern_kernel::pieces::piece_entity_names;
    let names = piece_entity_names(&definition, &piece).expect("entity names");
    assert!(
        names.contains("seam"),
        "reversed entity reference keeps entity identity"
    );
}

#[test]
fn reverse_on_inline_spans_is_rejected() {
    for value in [Some(true), Some(false)] {
        let mut piece = empty_piece("p");
        piece.boundary = vec![BoundaryEdge {
            edge: EdgeRef::InlinePoints {
                points: vec!["a".to_string(), "b".to_string()],
                tension: None,
                reverse: value,
            },
            allowance_mm: 10.0,
        }];
        let mut definition = base_definition();
        add_point(&mut definition, "a", 0.0, 0.0);
        add_point(&mut definition, "b", 100.0, 0.0);
        definition.pieces.push(piece);
        let error = validate_definition(&definition)
            .expect_err("reverse on inline span must reject regardless of value")
            .to_string();
        assert!(error.contains("meaningless"), "{error}");
    }
}

// ---------- additive-schema proof ----------

#[test]
fn v0_document_without_new_fields_parses_and_serializes_identically() {
    // Additive-minor contract: a schema v0 piece JSON carries none of the
    // new keys, and round-tripping through the schema types reproduces it
    // byte-for-byte (skip_serializing_if discipline).
    let json = r#"{
        "id": "back", "name": "Back", "cutQuantity": 2, "mirrorPair": true,
        "boundary": [
            { "edge": { "points": ["a", "b"] }, "allowanceMm": 15.0 }
        ],
        "notches": [{ "point": "a", "style": "single" }]
    }"#;
    let piece: Piece = serde_json::from_str(json).expect("v0 piece parses");
    assert_eq!(piece.fold_edge, None);
    assert!(piece.internal_paths.is_empty());
    assert_eq!(piece.label, None);
    let serialized = serde_json::to_string(&piece).expect("serializes");
    let reparsed: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    let original: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(reparsed, original, "round-trip is lossless for v0 pieces");
}
