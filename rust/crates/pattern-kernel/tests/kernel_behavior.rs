use pattern_kernel::error::KernelError;
use pattern_kernel::evaluate::{
    edge_endpoint_names, evaluate_pattern, referenced_expression_names, validate_definition,
    EvaluationOptions, UnitSystem,
};
use pattern_kernel::expr::{expression_dependencies, parse_expression};
use pattern_kernel::geometry::{
    catmull_rom_to_cubics, cubic_length, eval_cubic, from_angle, nearly_equal, offset_cubic,
    polygon_centroid, signed_area, split_cubic, Vec2,
};
use pattern_kernel::pieces::{
    boundary_point_frame, compute_seam_allowance_boundary, piece_boundary_polygon, piece_centroid,
    piece_entity_names, resolve_edge_path, validate_piece_closure,
};
use pattern_schema::{
    BoundaryEdge, Curve, DrillHole, EdgeRef, Layer, Parameter, ParameterKind, PatternDefinition,
    PatternMeta, Piece, Point, Segment,
};
use std::collections::BTreeMap;

fn meta() -> PatternMeta {
    PatternMeta {
        name: "test".to_string(),
        description: None,
        source: None,
        tags: vec![],
        author_user_id: None,
        parent_id: None,
    }
}

fn base_definition() -> PatternDefinition {
    PatternDefinition {
        schema_version: 1,
        meta: meta(),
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

fn point(x: &str, y: &str) -> Point {
    Point {
        layer: "main".to_string(),
        x: x.to_string(),
        y: y.to_string(),
        roles: vec![],
    }
}

fn body_parameter() -> Parameter {
    Parameter {
        kind: ParameterKind::Body,
        default_mm: None,
        min_mm: None,
        max_mm: None,
        expr: None,
    }
}

fn add_output(definition: &mut PatternDefinition, expression: &str) {
    definition
        .points
        .insert("out".to_string(), point(expression, "0"));
}

fn evaluate_x(
    definition: &PatternDefinition,
    overrides: &[(&str, f64)],
) -> Result<f64, KernelError> {
    let evaluation = evaluate_pattern(
        definition,
        &EvaluationOptions {
            units: UnitSystem::Metric,
            overrides: overrides
                .iter()
                .map(|(name, value)| ((*name).to_string(), *value))
                .collect(),
            ..EvaluationOptions::default()
        },
    )?;
    Ok(evaluation.points["out"].x)
}

fn expression_value(expression: &str, parameters: &[(&str, f64)]) -> Result<f64, KernelError> {
    let mut definition = base_definition();
    for (name, _) in parameters {
        definition
            .parameters
            .insert((*name).to_string(), body_parameter());
    }
    add_output(&mut definition, expression);
    evaluate_x(&definition, parameters)
}

fn inline_piece(id: &str, chains: &[&[&str]], allowance_mm: f64) -> Piece {
    Piece {
        id: id.to_string(),
        name: id.to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary: chains
            .iter()
            .map(|points| BoundaryEdge {
                edge: EdgeRef::InlinePoints {
                    points: points.iter().map(|point| (*point).to_string()).collect(),
                    tension: Some(0.8),
                    reverse: None,
                },
                allowance_mm,
            })
            .collect(),
        grainline: None,
        notches: vec![],
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    }
}

#[test]
fn expression_arithmetic_precedence_unary_and_units_match_v1() {
    assert_eq!(expression_value("2 + 3 * 4", &[]).unwrap(), 14.0);
    assert_eq!(expression_value("(2 + 3) * 4", &[]).unwrap(), 20.0);
    assert_eq!(expression_value("20 / 4 / 5", &[]).unwrap(), 1.0);
    assert_eq!(expression_value("10 - 3 - 2", &[]).unwrap(), 5.0);
    assert_eq!(expression_value("-3 + +5", &[]).unwrap(), 2.0);
    assert_eq!(expression_value("--4", &[]).unwrap(), 4.0);
    assert_eq!(expression_value("10mm", &[]).unwrap(), 10.0);
    assert_eq!(expression_value("10cm", &[]).unwrap(), 100.0);
    assert!((expression_value("2in", &[]).unwrap() - 50.8).abs() < 1e-9);
    assert!((expression_value("2in + 1cm + 5", &[]).unwrap() - 65.8).abs() < 1e-9);
}

#[test]
fn expression_functions_and_measurements_evaluate() {
    assert_eq!(
        expression_value("waist / 4 + ease", &[("waist", 720.0), ("ease", 12.0)]).unwrap(),
        192.0
    );
    assert_eq!(
        expression_value("round(waist / 4, unitStep)", &[("waist", 722.0)]).unwrap(),
        180.0
    );
    assert!((expression_value("round(30.8, 6.35)", &[]).unwrap() - 31.75).abs() < 1e-9);
    assert_eq!(expression_value("sqrt(144)", &[]).unwrap(), 12.0);
    assert_eq!(expression_value("abs(-4)", &[]).unwrap(), 4.0);
    assert_eq!(expression_value("min(4, 7)", &[]).unwrap(), 4.0);
    assert_eq!(expression_value("max(4, 7)", &[]).unwrap(), 7.0);
    assert_eq!(
        expression_value("select(2 > 1, 10, 20)", &[]).unwrap(),
        10.0
    );
    assert_eq!(
        expression_value("select(2 < 1, 10, 20)", &[]).unwrap(),
        20.0
    );
    assert_eq!(expression_value("select(0, 10, 20)", &[]).unwrap(), 20.0);
}

#[test]
fn expression_parser_reports_dependencies() {
    let ast = parse_expression("hip + waist / 4 - hip + backWaistLength").unwrap();
    let deps = expression_dependencies(&ast);
    assert_eq!(
        deps.parameters.into_iter().collect::<Vec<_>>(),
        vec!["backWaistLength", "hip", "waist"]
    );

    let ast = parse_expression(
        "point(\"cb waist\").x + len(\"back waist\", \"cb waist\", \"side waist\")",
    )
    .unwrap();
    let deps = expression_dependencies(&ast);
    assert!(deps.points.contains("cb waist"));
    assert!(deps.points.contains("side waist"));
    assert!(deps.length_entities.contains("back waist"));
}

#[test]
fn malformed_expressions_reject_descriptively() {
    for (expression, expected) in [
        ("", "empty"),
        ("waist +", "Unexpected end"),
        ("(waist + 2", "Unmatched parenthesis"),
        ("waist + 2)", "Unmatched parenthesis"),
        ("12px", "Invalid unit suffix"),
        ("waist @ 2", "Unexpected character"),
        ("sin(1)", "Unknown function"),
        ("round(1)", "expects 2 arguments, got 1"),
        ("round(1, 2, 3)", "expects 2 arguments, got 3"),
        ("point(a).x", "quoted point name"),
        ("point(\"a\").z", ".x or .y"),
    ] {
        let error = parse_expression(expression).unwrap_err().to_string();
        assert!(
            error.contains(expected),
            "{expression}: {error} did not contain {expected}"
        );
    }
}

#[test]
fn point_references_evaluate_by_coordinate() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("10", "20"));
    add_output(&mut definition, "point(\"a\").x + point(\"a\").y");
    assert_eq!(evaluate_x(&definition, &[]).unwrap(), 30.0);
}

#[test]
fn len_measures_segments_and_curves() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition
        .points
        .insert("b".to_string(), point("300", "400"));
    definition.segments.insert(
        "straight".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    definition.curves.insert(
        "curve".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string(), "b".to_string()],
            roles: vec![],
        },
    );
    add_output(&mut definition, "len(\"straight\", \"a\", \"b\")");
    assert!((evaluate_x(&definition, &[]).unwrap() - 500.0).abs() < 1e-6);

    definition.points.get_mut("out").unwrap().x = "len(\"curve\", \"b\", \"a\")".to_string();
    assert!((evaluate_x(&definition, &[]).unwrap() - 500.0).abs() < 1e-4);
}

#[test]
fn len_rejects_wrong_endpoints_and_unknown_entities() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.points.insert("c".to_string(), point("20", "0"));
    definition.segments.insert(
        "straight".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    add_output(&mut definition, "len(\"straight\", \"a\", \"c\")");
    let error = evaluate_x(&definition, &[]).unwrap_err().to_string();
    assert!(error.contains("not endpoints"), "{error}");

    definition.points.get_mut("out").unwrap().x = "len(\"missing\", \"a\", \"b\")".to_string();
    assert!(matches!(
        evaluate_x(&definition, &[]),
        Err(KernelError::UnknownEntity { .. })
    ));
}

#[test]
fn dependency_cycles_fail_cleanly() {
    let mut definition = base_definition();
    definition.parameters.insert(
        "a".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("b + 1".to_string()),
        },
    );
    definition.parameters.insert(
        "b".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("a + 1".to_string()),
        },
    );
    let error = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap_err();
    assert!(matches!(error, KernelError::Cycle { .. }), "{error}");

    let mut definition = base_definition();
    definition
        .points
        .insert("a".to_string(), point("point(\"b\").x", "0"));
    definition
        .points
        .insert("b".to_string(), point("point(\"a\").x", "0"));
    let error = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap_err();
    assert!(matches!(error, KernelError::Cycle { .. }), "{error}");
}

#[test]
fn len_cycle_is_dependency_tracked() {
    let mut definition = base_definition();
    definition.parameters.insert(
        "length".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("len(\"straight\", \"a\", \"b\")".to_string()),
        },
    );
    definition
        .points
        .insert("a".to_string(), point("length", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.segments.insert(
        "straight".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    let error = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap_err();
    assert!(matches!(error, KernelError::Cycle { .. }), "{error}");
    assert!(error.to_string().contains("length"), "{error}");
}

#[test]
fn arithmetic_domain_and_missing_values_are_errors() {
    assert!(expression_value("1 / 0", &[])
        .unwrap_err()
        .to_string()
        .contains("Division by zero"));
    assert!(expression_value("round(10, 0)", &[])
        .unwrap_err()
        .to_string()
        .contains("Round step must be positive"));
    assert!(expression_value("sqrt(-1)", &[])
        .unwrap_err()
        .to_string()
        .contains("sqrt of a negative"));
    assert!(expression_value("missing", &[])
        .unwrap_err()
        .to_string()
        .contains("Unknown parameter"));

    let mut definition = base_definition();
    definition
        .parameters
        .insert("waist".to_string(), body_parameter());
    add_output(&mut definition, "waist / 4");
    assert!(evaluate_x(&definition, &[])
        .unwrap_err()
        .to_string()
        .contains("Missing measurement"));
    assert_eq!(
        evaluate_x(
            &definition,
            &[("waist", 700.0), ("unusedProfileValue", 1.0)]
        )
        .unwrap(),
        175.0
    );
}

#[test]
fn parameter_defaults_ranges_and_imperial_unit_step_work() {
    let mut definition = base_definition();
    definition.parameters.insert(
        "waist".to_string(),
        Parameter {
            kind: ParameterKind::Body,
            default_mm: Some(722.0),
            min_mm: Some(400.0),
            max_mm: Some(1600.0),
            expr: None,
        },
    );
    add_output(&mut definition, "round(waist / 4, unitStep)");
    assert_eq!(evaluate_x(&definition, &[]).unwrap(), 180.0);

    let evaluation = evaluate_pattern(
        &definition,
        &EvaluationOptions {
            units: UnitSystem::Imperial,
            overrides: BTreeMap::new(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap();
    assert_eq!(evaluation.parameters["unitStep"], 6.35);

    assert!(evaluate_x(&definition, &[("waist", 100.0)])
        .unwrap_err()
        .to_string()
        .contains("below minMm"));
}

#[test]
fn structural_validation_rejects_bad_references_and_geometry() {
    let mut definition = base_definition();
    definition.points.insert(
        "bad layer".to_string(),
        Point {
            layer: "missing".to_string(),
            x: "0".to_string(),
            y: "0".to_string(),
            roles: vec![],
        },
    );
    assert!(matches!(
        validate_definition(&definition),
        Err(KernelError::UnknownLayer { .. })
    ));

    let mut definition = base_definition();
    definition.segments.insert(
        "bad segment".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "missing".to_string(),
            to: "also missing".to_string(),
            roles: vec![],
        },
    );
    assert!(matches!(
        validate_definition(&definition),
        Err(KernelError::UnknownPoint { .. })
    ));

    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.curves.insert(
        "degenerate".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string()],
            roles: vec![],
        },
    );
    assert!(validate_definition(&definition)
        .unwrap_err()
        .to_string()
        .contains("at least two"));

    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.curves.insert(
        "bad tension".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.0,
            through: vec!["a".to_string(), "b".to_string()],
            roles: vec![],
        },
    );
    assert!(validate_definition(&definition)
        .unwrap_err()
        .to_string()
        .contains("tension"));
}

#[test]
fn non_closed_piece_boundaries_are_rejected() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.points.insert("c".to_string(), point("10", "10"));
    definition
        .pieces
        .push(inline_piece("broken", &[&["a", "b"], &["b", "c"]], 10.0));
    let error = validate_definition(&definition).unwrap_err().to_string();
    assert!(error.contains("not closed"), "{error}");
}

fn rectangle_definition() -> PatternDefinition {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("100", "0"));
    definition
        .points
        .insert("c".to_string(), point("100", "50"));
    definition.points.insert("d".to_string(), point("0", "50"));
    for (name, from, to) in [
        ("ab", "a", "b"),
        ("bc", "b", "c"),
        ("cd", "c", "d"),
        ("da", "d", "a"),
    ] {
        definition.segments.insert(
            name.to_string(),
            Segment {
                layer: "main".to_string(),
                from: from.to_string(),
                to: to.to_string(),
                roles: vec![],
            },
        );
    }
    definition.pieces.push(Piece {
        id: "rect".to_string(),
        name: "rect".to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary: ["ab", "bc", "cd", "da"]
            .iter()
            .map(|segment| BoundaryEdge {
                edge: EdgeRef::Segment {
                    segment: (*segment).to_string(),
                    reverse: None,
                },
                allowance_mm: 10.0,
            })
            .collect(),
        grainline: None,
        notches: vec![],
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    });
    definition
}

#[test]
fn rectangle_piece_offsets_outward_with_mitered_corners() {
    let definition = rectangle_definition();
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let piece = &definition.pieces[0];
    let result = compute_seam_allowance_boundary(&definition, &evaluation, piece).unwrap();
    assert_eq!(result.curves.len(), 0);
    assert_eq!(result.segments.len(), 4);

    let mut horizontal = result
        .segments
        .iter()
        .filter(|segment| (segment.a.y - segment.b.y).abs() < 1e-9)
        .collect::<Vec<_>>();
    horizontal.sort_by(|a, b| a.a.y.partial_cmp(&b.a.y).unwrap());
    let mut vertical = result
        .segments
        .iter()
        .filter(|segment| (segment.a.x - segment.b.x).abs() < 1e-9)
        .collect::<Vec<_>>();
    vertical.sort_by(|a, b| a.a.x.partial_cmp(&b.a.x).unwrap());
    assert_eq!(horizontal.len(), 2);
    assert_eq!(vertical.len(), 2);
    assert!((horizontal[0].a.y + 10.0).abs() < 1e-6);
    assert!((horizontal[0].a.x.min(horizontal[0].b.x) + 10.0).abs() < 1e-6);
    assert!((horizontal[0].a.x.max(horizontal[0].b.x) - 110.0).abs() < 1e-6);
    assert!((horizontal[1].a.y - 60.0).abs() < 1e-6);
    assert!((vertical[0].a.x + 10.0).abs() < 1e-6);
    assert!((vertical[1].a.x - 110.0).abs() < 1e-6);
}

#[test]
fn piece_polygon_centroid_frame_and_entity_names_are_available() {
    let definition = rectangle_definition();
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let piece = &definition.pieces[0];
    let polygon = piece_boundary_polygon(&definition, &evaluation, piece).unwrap();
    assert_eq!(polygon.len(), 4);
    let centroid = piece_centroid(&definition, &evaluation, piece).unwrap();
    assert!((centroid.x - 50.0).abs() < 1e-6);
    assert!((centroid.y - 25.0).abs() < 1e-6);

    let frame = boundary_point_frame(&definition, &evaluation, piece, "b")
        .unwrap()
        .unwrap();
    assert!((frame.pos.x - 100.0).abs() < 1e-6);
    assert!((frame.pos.y).abs() < 1e-6);
    // Schema doc §8.5: vertex notches orient along the angle bisector of the
    // incident edge tangents. At b=(100,0) the incident edges run back toward
    // a (-x) and onward toward c (+y), so the bisector is (-1,1)/sqrt(2) —
    // independent of boundary edge order, unlike the previous first-match
    // behavior.
    let half_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    assert!((frame.tangent.x + half_sqrt2).abs() < 1e-6);
    assert!((frame.tangent.y - half_sqrt2).abs() < 1e-6);
    // The inward normal must point toward the piece interior.
    let to_centroid_x = 50.0 - frame.pos.x;
    let to_centroid_y = 25.0 - frame.pos.y;
    assert!(frame.inward.x * to_centroid_x + frame.inward.y * to_centroid_y > 0.0);

    let names = piece_entity_names(&definition, piece).unwrap();
    for name in ["a", "b", "c", "d"] {
        assert!(names.contains(name));
    }
}

#[test]
fn degenerate_piece_geometry_errors_without_panicking() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("0", "0"));
    definition.pieces.push(inline_piece(
        "degenerate",
        &[&["a", "b"], &["b", "a"]],
        10.0,
    ));
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let error = compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0])
        .unwrap_err()
        .to_string();
    assert!(error.contains("zero-length"), "{error}");
}

#[test]
fn bezier_primitives_pass_through_points_split_and_measure_length() {
    let points = [
        Vec2::new(0.0, 0.0),
        Vec2::new(100.0, 20.0),
        Vec2::new(200.0, 120.0),
        Vec2::new(180.0, 260.0),
    ];
    let cubics = catmull_rom_to_cubics(&points, 1.0).unwrap();
    assert_eq!(cubics.len(), 3);
    assert!(nearly_equal(eval_cubic(cubics[0], 0.0), points[0], 1e-6));
    assert!(nearly_equal(eval_cubic(cubics[0], 1.0), points[1], 1e-6));
    assert!(nearly_equal(eval_cubic(cubics[1], 1.0), points[2], 1e-6));
    assert!(nearly_equal(eval_cubic(cubics[2], 1.0), points[3], 1e-6));

    let line = catmull_rom_to_cubics(&[Vec2::new(0.0, 0.0), Vec2::new(300.0, 400.0)], 1.0).unwrap();
    assert!((cubic_length(line[0], 32).unwrap() - 500.0).abs() < 1e-4);

    let curve = catmull_rom_to_cubics(
        &[
            Vec2::new(0.0, 0.0),
            Vec2::new(50.0, 80.0),
            Vec2::new(120.0, 40.0),
        ],
        1.0,
    )
    .unwrap()[0];
    let [left, right] = split_cubic(curve, 0.4);
    assert!(nearly_equal(
        eval_cubic(left, 1.0),
        eval_cubic(curve, 0.4),
        1e-6
    ));
    assert!(nearly_equal(
        eval_cubic(right, 0.0),
        eval_cubic(curve, 0.4),
        1e-6
    ));
    let total = cubic_length(left, 32).unwrap() + cubic_length(right, 32).unwrap();
    assert!((total - cubic_length(curve, 32).unwrap()).abs() < 0.01);
}

#[test]
fn parser_and_evaluator_depth_are_bounded() {
    let nested = format!("{}1{}", "(".repeat(140), ")".repeat(140));
    assert!(parse_expression(&nested)
        .unwrap_err()
        .to_string()
        .contains("too deep"));

    let unary = "-".repeat(300) + "1";
    assert!(parse_expression(&unary)
        .unwrap_err()
        .to_string()
        .contains("too deep"));

    let mut definition = base_definition();
    for index in 0..300 {
        let name = format!("p{index:03}");
        let expr = if index == 299 {
            "1".to_string()
        } else {
            format!("p{:03}", index + 1)
        };
        definition.parameters.insert(
            name,
            Parameter {
                kind: ParameterKind::Derived,
                default_mm: None,
                min_mm: None,
                max_mm: None,
                expr: Some(expr),
            },
        );
    }
    let error = evaluate_pattern(&definition, &EvaluationOptions::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("maximum evaluation depth"), "{error}");
}

#[test]
fn select_is_lazy_and_rounding_matches_javascript_for_negative_halves() {
    assert_eq!(expression_value("select(1, 2, 1 / 0)", &[]).unwrap(), 2.0);
    assert_eq!(expression_value("select(0, 1 / 0, 3)", &[]).unwrap(), 3.0);
    assert_eq!(expression_value("round(-2.5, 1)", &[]).unwrap(), -2.0);
    assert_eq!(expression_value("round(-3.5, 1)", &[]).unwrap(), -3.0);
}

#[test]
fn len_measures_a_curve_subspan_between_interior_endpoints() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("100", "0"));
    definition.points.insert("c".to_string(), point("200", "0"));
    definition.points.insert("d".to_string(), point("300", "0"));
    definition.curves.insert(
        "curve".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 1.0,
            through: vec![
                "a".to_string(),
                "b".to_string(),
                "c".to_string(),
                "d".to_string(),
            ],
            roles: vec![],
        },
    );
    add_output(&mut definition, "len(\"curve\", \"b\", \"c\")");
    let measured = evaluate_x(&definition, &[]).unwrap();
    assert!((measured - 100.0).abs() < 1e-3, "measured {measured}");

    definition.points.get_mut("out").unwrap().x = "len(\"curve\", \"c\", \"c\")".to_string();
    assert!(evaluate_x(&definition, &[])
        .unwrap_err()
        .to_string()
        .contains("distinct"));

    definition.points.get_mut("out").unwrap().x = "len(curve, \"b\", \"c\")".to_string();
    assert!(evaluate_x(&definition, &[])
        .unwrap_err()
        .to_string()
        .contains("quoted name"));
}

#[test]
fn inline_two_point_spans_are_straight_when_tension_is_omitted() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let edge = EdgeRef::InlinePoints {
        points: vec!["a".to_string(), "b".to_string()],
        tension: None,
        reverse: None,
    };
    let path = resolve_edge_path(&definition, &evaluation, &edge, 4).unwrap();
    assert!(!path.is_curve);
    assert_eq!(path.polyline.len(), 2);

    let edge = EdgeRef::InlinePoints {
        points: vec!["a".to_string(), "b".to_string()],
        tension: Some(0.8),
        reverse: None,
    };
    let path = resolve_edge_path(&definition, &evaluation, &edge, 4).unwrap();
    assert!(path.is_curve);
    assert_eq!(path.polyline.len(), 5);
    assert!(resolve_edge_path(&definition, &evaluation, &edge, 0).is_err());
}

#[test]
fn named_curve_pieces_compute_allowances_frames_and_entity_names() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("50", "20"));
    definition.points.insert("c".to_string(), point("100", "0"));
    definition
        .points
        .insert("helper".to_string(), point("50", "5"));
    definition.curves.insert(
        "cap".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string(), "b".to_string(), "c".to_string()],
            roles: vec![],
        },
    );
    definition.pieces.push(Piece {
        id: "cap piece".to_string(),
        name: "cap piece".to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary: vec![
            BoundaryEdge {
                edge: EdgeRef::Curve {
                    curve: "cap".to_string(),
                    reverse: None,
                },
                allowance_mm: 5.0,
            },
            BoundaryEdge {
                edge: EdgeRef::InlinePoints {
                    points: vec!["c".to_string(), "a".to_string()],
                    tension: None,
                    reverse: None,
                },
                allowance_mm: 5.0,
            },
        ],
        grainline: None,
        notches: vec![],
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    });
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let piece = &definition.pieces[0];
    validate_piece_closure(&definition, &evaluation, piece, 1e-6).unwrap();
    let allowance = compute_seam_allowance_boundary(&definition, &evaluation, piece).unwrap();
    assert!(!allowance.curves.is_empty());
    assert!(!allowance.segments.is_empty());

    let frame = boundary_point_frame(&definition, &evaluation, piece, "b")
        .unwrap()
        .unwrap();
    assert!((frame.pos.x - 50.0).abs() < 1e-6);
    assert!((frame.pos.y - 20.0).abs() < 1e-6);
    let projected = boundary_point_frame(&definition, &evaluation, piece, "helper")
        .unwrap()
        .unwrap();
    assert!(projected.pos.y < 10.0);
    assert!(
        boundary_point_frame(&definition, &evaluation, piece, "missing")
            .unwrap()
            .is_none()
    );

    let names = piece_entity_names(&definition, piece).unwrap();
    assert!(names.contains("cap"));
    assert!(names.contains("a"));
    assert!(names.contains("b"));
    assert!(names.contains("c"));
}

#[test]
fn validation_rejects_malformed_structure_matrix() {
    let mut duplicate_layers = base_definition();
    duplicate_layers.layers.push(Layer {
        id: "main".to_string(),
        visible: Some(true),
    });
    assert!(validate_definition(&duplicate_layers)
        .unwrap_err()
        .to_string()
        .contains("Duplicate layer"));

    let mut bad_parameter = base_definition();
    bad_parameter
        .parameters
        .insert(" ".to_string(), body_parameter());
    assert!(validate_definition(&bad_parameter)
        .unwrap_err()
        .to_string()
        .contains("Parameter names"));

    let mut bad_range = base_definition();
    bad_range.parameters.insert(
        "waist".to_string(),
        Parameter {
            kind: ParameterKind::Body,
            default_mm: Some(700.0),
            min_mm: Some(800.0),
            max_mm: Some(400.0),
            expr: None,
        },
    );
    assert!(validate_definition(&bad_range)
        .unwrap_err()
        .to_string()
        .contains("minMm greater"));

    let mut bad_piece = base_definition();
    bad_piece.points.insert("a".to_string(), point("0", "0"));
    bad_piece.pieces.push(Piece {
        id: "empty".to_string(),
        name: "empty".to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary: vec![],
        grainline: None,
        notches: vec![],
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    });
    assert!(validate_definition(&bad_piece)
        .unwrap_err()
        .to_string()
        .contains("empty boundary"));

    let mut bad_inline = base_definition();
    bad_inline.points.insert("a".to_string(), point("0", "0"));
    bad_inline.pieces.push(inline_piece("bad", &[&["a"]], 10.0));
    assert!(validate_definition(&bad_inline)
        .unwrap_err()
        .to_string()
        .contains("at least two points"));

    let mut bad_schema = base_definition();
    bad_schema.schema_version = 99;
    assert!(validate_definition(&bad_schema)
        .unwrap_err()
        .to_string()
        .contains("Unsupported schemaVersion"));
}

#[test]
fn parameter_max_and_non_finite_values_are_rejected() {
    let mut definition = base_definition();
    definition.parameters.insert(
        "waist".to_string(),
        Parameter {
            kind: ParameterKind::Body,
            default_mm: Some(700.0),
            min_mm: Some(400.0),
            max_mm: Some(1600.0),
            expr: None,
        },
    );
    add_output(&mut definition, "waist");
    assert!(evaluate_x(&definition, &[("waist", 1700.0)])
        .unwrap_err()
        .to_string()
        .contains("above maxMm"));
    assert!(evaluate_x(&definition, &[("waist", f64::INFINITY)])
        .unwrap_err()
        .to_string()
        .contains("non-finite"));
}

#[test]
fn derived_parameters_compose_body_and_construction_values() {
    let mut definition = base_definition();
    definition
        .parameters
        .insert("waist".to_string(), body_parameter());
    definition.parameters.insert(
        "waistEase".to_string(),
        Parameter {
            kind: ParameterKind::Construction,
            default_mm: Some(20.0),
            min_mm: None,
            max_mm: None,
            expr: None,
        },
    );
    definition.parameters.insert(
        "quarterWaist".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("round((waist + waistEase) / 4, unitStep)".to_string()),
        },
    );
    add_output(&mut definition, "quarterWaist + 1");
    assert_eq!(evaluate_x(&definition, &[("waist", 681.0)]).unwrap(), 176.0);
    let evaluation = evaluate_pattern(
        &definition,
        &EvaluationOptions {
            units: UnitSystem::Metric,
            overrides: [("waist".to_string(), 681.0)].into_iter().collect(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap();
    assert_eq!(evaluation.parameters["quarterWaist"], 175.0);
    assert_eq!(evaluation.parameters["waistEase"], 20.0);
}

#[test]
fn long_operator_chains_are_depth_bounded_before_evaluation() {
    let long_chain = std::iter::once("1".to_string())
        .chain(std::iter::repeat_n("+ 1".to_string(), 200))
        .collect::<String>();
    assert!(parse_expression(&long_chain)
        .unwrap_err()
        .to_string()
        .contains("too deep"));
}

#[test]
fn validation_checks_references_in_untaken_select_branches() {
    let mut definition = base_definition();
    add_output(&mut definition, "select(0, missingParameter, 5)");
    assert!(matches!(
        validate_definition(&definition),
        Err(KernelError::UnknownParameter { .. })
    ));

    let mut definition = base_definition();
    add_output(&mut definition, "select(0, point(\"missing point\").x, 5)");
    assert!(matches!(
        validate_definition(&definition),
        Err(KernelError::UnknownPoint { .. })
    ));

    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.points.insert("c".to_string(), point("20", "0"));
    definition.segments.insert(
        "straight".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    add_output(
        &mut definition,
        "select(0, len(\"straight\", \"a\", \"c\"), 5)",
    );
    let error = validate_definition(&definition).unwrap_err().to_string();
    assert!(error.contains("not endpoints"), "{error}");
}

#[test]
fn validation_detects_structural_cycles_even_when_lazy_evaluation_would_not() {
    let mut definition = base_definition();
    for (name, other) in [("a", "b"), ("b", "a")] {
        definition.parameters.insert(
            name.to_string(),
            Parameter {
                kind: ParameterKind::Derived,
                default_mm: None,
                min_mm: None,
                max_mm: None,
                expr: Some(format!("select(0, {other} + 1, 0)")),
            },
        );
    }
    let error = validate_definition(&definition).unwrap_err();
    assert!(matches!(error, KernelError::Cycle { .. }), "{error}");
}

#[test]
fn coordinate_level_dependencies_do_not_create_false_cycles() {
    let mut definition = base_definition();
    definition
        .points
        .insert("a".to_string(), point("point(\"b\").y", "1"));
    definition
        .points
        .insert("b".to_string(), point("point(\"a\").y", "2"));
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    assert_eq!(evaluation.points["a"].x, 2.0);
    assert_eq!(evaluation.points["b"].x, 1.0);
}

#[test]
fn len_depends_on_every_catmull_rom_through_point_for_cycle_detection() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert(
        "middle".to_string(),
        point("len(\"curve\", \"a\", \"b\")", "0"),
    );
    definition.points.insert("b".to_string(), point("20", "0"));
    definition.curves.insert(
        "curve".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string(), "middle".to_string(), "b".to_string()],
            roles: vec![],
        },
    );
    let error = validate_definition(&definition).unwrap_err();
    assert!(matches!(error, KernelError::Cycle { .. }), "{error}");
}

#[test]
fn non_finite_coordinates_and_allowances_are_rejected() {
    let mut definition = base_definition();
    add_output(&mut definition, "0");
    let large = "9".repeat(200);
    definition.points.get_mut("out").unwrap().x = format!("{large} * {large}");
    assert!(evaluate_x(&definition, &[])
        .unwrap_err()
        .to_string()
        .contains("non-finite"));

    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.points.insert("c".to_string(), point("10", "10"));
    definition.pieces.push(inline_piece(
        "bad",
        &[&["a", "b"], &["b", "c"], &["c", "a"]],
        f64::NAN,
    ));
    assert!(validate_definition(&definition)
        .unwrap_err()
        .to_string()
        .contains("allowances must be finite"));
}

#[test]
fn rounding_matches_javascript_at_precision_boundaries() {
    assert_eq!(
        expression_value("round(0.49999999999999994, 1)", &[]).unwrap(),
        0.0
    );
    assert_eq!(expression_value("round(0.5, 1)", &[]).unwrap(), 1.0);
    assert_eq!(expression_value("round(-0.5, 1)", &[]).unwrap(), 0.0);
    assert_eq!(expression_value("round(-1.5, 1)", &[]).unwrap(), -1.0);
}

#[test]
fn expression_lexer_and_remaining_comparison_operators_are_covered() {
    let ast = parse_expression("point(\"line\nquote\\\"tab\t\").x").unwrap();
    assert!(expression_dependencies(&ast)
        .points
        .contains("line\nquote\"tab\t"));
    assert!(parse_expression("\"unterminated")
        .unwrap_err()
        .to_string()
        .contains("Unterminated string"));
    assert!(parse_expression("\"bad escape\\")
        .unwrap_err()
        .to_string()
        .contains("Unterminated string escape"));
    assert!(parse_expression("1 < 2 < 3")
        .unwrap_err()
        .to_string()
        .contains("Unexpected token"));
    assert!(parse_expression("* 2")
        .unwrap_err()
        .to_string()
        .contains("Unexpected token"));

    assert_eq!(expression_value("select(1 == 1, 1, 0)", &[]).unwrap(), 1.0);
    assert_eq!(expression_value("select(1 != 1, 1, 0)", &[]).unwrap(), 0.0);
    assert_eq!(expression_value("select(1 <= 1, 1, 0)", &[]).unwrap(), 1.0);
    assert_eq!(expression_value("select(2 >= 1, 1, 0)", &[]).unwrap(), 1.0);
}

#[test]
fn geometry_public_error_paths_and_degenerate_fallbacks_are_safe() {
    assert!(nearly_equal(from_angle(0.0), Vec2::new(1.0, 0.0), 1e-9));
    let cubic =
        catmull_rom_to_cubics(&[Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0)], 1.0).unwrap()[0];
    assert!(offset_cubic(cubic, 1.0, 1, 0)
        .unwrap_err()
        .to_string()
        .contains("at least one step"));
    assert!(cubic_length(cubic, 0)
        .unwrap_err()
        .to_string()
        .contains("at least one step"));
    assert!(catmull_rom_to_cubics(&[Vec2::new(0.0, 0.0)], 1.0)
        .unwrap_err()
        .to_string()
        .contains("at least 2 points"));
    assert!(
        catmull_rom_to_cubics(&[Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0)], 0.0)
            .unwrap_err()
            .to_string()
            .contains("tension")
    );
    assert_eq!(signed_area(&[Vec2::new(0.0, 0.0)]), 0.0);
    assert!(polygon_centroid(&[])
        .unwrap_err()
        .to_string()
        .contains("empty polygon"));
    let degenerate = [
        Vec2::new(0.0, 0.0),
        Vec2::new(10.0, 0.0),
        Vec2::new(20.0, 0.0),
    ];
    assert!(nearly_equal(
        polygon_centroid(&degenerate).unwrap(),
        Vec2::new(10.0, 0.0),
        1e-9
    ));
    assert_eq!(pattern_kernel::schema_version(), 1);
}

#[test]
fn validation_matrix_covers_names_entities_markings_and_static_len_errors() {
    let mut empty_point_name = base_definition();
    empty_point_name
        .points
        .insert(String::new(), point("0", "0"));
    assert!(validate_definition(&empty_point_name)
        .unwrap_err()
        .to_string()
        .contains("Point names"));

    let mut duplicate_entity = base_definition();
    duplicate_entity
        .points
        .insert("a".to_string(), point("0", "0"));
    duplicate_entity
        .points
        .insert("b".to_string(), point("10", "0"));
    duplicate_entity.segments.insert(
        "shared".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    duplicate_entity.curves.insert(
        "shared".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string(), "b".to_string()],
            roles: vec![],
        },
    );
    let error = validate_definition(&duplicate_entity)
        .unwrap_err()
        .to_string();
    assert!(error.contains("Duplicate segment/curve"), "{error}");

    let mut pieces = base_definition();
    for (name, x, y) in [("a", 0.0, 0.0), ("b", 10.0, 0.0), ("c", 0.0, 10.0)] {
        pieces
            .points
            .insert(name.to_string(), point(&x.to_string(), &y.to_string()));
    }
    let piece = || inline_piece("piece", &[&["a", "b"], &["b", "c"], &["c", "a"]], 10.0);
    pieces.pieces.push(piece());
    pieces.pieces.push(piece());
    assert!(validate_definition(&pieces)
        .unwrap_err()
        .to_string()
        .contains("Duplicate piece id"));

    let mut bad_dart = base_definition();
    bad_dart.points = pieces.points.clone();
    let mut dart_piece = piece();
    dart_piece.dart_intakes.push("missing dart".to_string());
    bad_dart.pieces.push(dart_piece);
    assert!(matches!(
        validate_definition(&bad_dart),
        Err(KernelError::UnknownEntity { .. })
    ));

    let mut bad_drill = base_definition();
    bad_drill.points = pieces.points.clone();
    let mut drill_piece = piece();
    drill_piece.drill_holes.push(DrillHole {
        center: "a".to_string(),
        radius_mm: 0.0,
    });
    bad_drill.pieces.push(drill_piece);
    assert!(validate_definition(&bad_drill)
        .unwrap_err()
        .to_string()
        .contains("positive radius"));

    let mut bad_len = base_definition();
    bad_len.points = pieces.points.clone();
    bad_len.curves.insert(
        "curve".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string(), "b".to_string()],
            roles: vec![],
        },
    );
    add_output(&mut bad_len, "len(\"curve\", \"a\", \"c\")");
    assert!(validate_definition(&bad_len)
        .unwrap_err()
        .to_string()
        .contains("must lie on curve"));
}

#[test]
fn error_display_and_reference_name_extraction_are_available() {
    assert!(KernelError::UnknownPoint {
        name: "p".to_string()
    }
    .to_string()
    .contains("Unknown point"));
    assert!(KernelError::UnknownEntity {
        name: "e".to_string()
    }
    .to_string()
    .contains("Unknown segment or curve"));
    assert!(KernelError::UnknownLayer {
        id: "l".to_string()
    }
    .to_string()
    .contains("Unknown layer"));

    let mut definition = base_definition();
    definition
        .parameters
        .insert("waist".to_string(), body_parameter());
    definition.parameters.insert(
        "halfWaist".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("waist / 2".to_string()),
        },
    );
    add_output(&mut definition, "halfWaist + unitStep");
    let names = referenced_expression_names(&definition).unwrap();
    assert!(names.contains("waist"));
    assert!(names.contains("halfWaist"));
    assert!(names.contains("unitStep"));
}

#[test]
fn edge_endpoint_name_resolution_reports_bad_references() {
    let mut definition = base_definition();
    definition.points.insert("a".to_string(), point("0", "0"));
    definition.points.insert("b".to_string(), point("10", "0"));
    definition.segments.insert(
        "straight".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    definition.curves.insert(
        "degenerate".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["a".to_string()],
            roles: vec![],
        },
    );
    let endpoints = edge_endpoint_names(
        &definition,
        &EdgeRef::Segment {
            segment: "straight".to_string(),
            reverse: None,
        },
    )
    .unwrap();
    assert_eq!(endpoints, ("a".to_string(), "b".to_string()));
    assert!(matches!(
        edge_endpoint_names(
            &definition,
            &EdgeRef::Segment {
                segment: "missing".to_string(),
                reverse: None,
            }
        ),
        Err(KernelError::UnknownEntity { .. })
    ));
    assert!(matches!(
        edge_endpoint_names(
            &definition,
            &EdgeRef::Curve {
                curve: "missing".to_string(),
                reverse: None,
            }
        ),
        Err(KernelError::UnknownEntity { .. })
    ));
    assert!(edge_endpoint_names(
        &definition,
        &EdgeRef::Curve {
            curve: "degenerate".to_string(),
            reverse: None,
        }
    )
    .unwrap_err()
    .to_string()
    .contains("at least two"));
    assert!(matches!(
        edge_endpoint_names(
            &definition,
            &EdgeRef::InlinePoints {
                points: vec!["missing".to_string(), "a".to_string()],
                tension: None,
                reverse: None,
            }
        ),
        Err(KernelError::UnknownPoint { .. })
    ));
}

#[test]
fn explicit_unit_step_overrides_are_effective_and_reported() {
    let mut definition = base_definition();
    add_output(&mut definition, "round(10.1, unitStep)");
    let evaluation = evaluate_pattern(
        &definition,
        &EvaluationOptions {
            units: UnitSystem::Metric,
            overrides: [("unitStep".to_string(), 2.0)].into_iter().collect(),
            ..EvaluationOptions::default()
        },
    )
    .unwrap();
    assert_eq!(evaluation.points["out"].x, 10.0);
    assert_eq!(evaluation.parameters["unitStep"], 2.0);
}

#[test]
fn explicitly_defined_unit_step_participates_in_static_cycle_detection() {
    let mut definition = base_definition();
    definition.parameters.insert(
        "unitStep".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("select(0, unitStep, 5)".to_string()),
        },
    );
    assert!(matches!(
        validate_definition(&definition),
        Err(KernelError::Cycle { .. })
    ));
}

#[test]
fn piece_entity_names_include_coincident_named_geometry_like_v1() {
    let mut definition = base_definition();
    for (name, x, y) in [("a", 0.0, 0.0), ("b", 10.0, 0.0), ("c", 0.0, 10.0)] {
        definition
            .points
            .insert(name.to_string(), point(&x.to_string(), &y.to_string()));
    }
    definition.segments.insert(
        "base".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "a".to_string(),
            to: "b".to_string(),
            roles: vec![],
        },
    );
    definition.curves.insert(
        "closing curve".to_string(),
        Curve {
            layer: "main".to_string(),
            tension: 0.8,
            through: vec!["c".to_string(), "b".to_string()],
            roles: vec![],
        },
    );
    let mut piece = inline_piece("piece", &[&["b", "a"], &["b", "c"]], 5.0);
    if let EdgeRef::InlinePoints { tension, .. } = &mut piece.boundary[0].edge {
        *tension = None;
    }
    piece.boundary.push(BoundaryEdge {
        edge: EdgeRef::InlinePoints {
            points: vec!["c".to_string(), "a".to_string()],
            tension: None,
            reverse: None,
        },
        allowance_mm: 5.0,
    });
    let names = piece_entity_names(&definition, &piece).unwrap();
    assert!(names.contains("base"), "{names:?}");
    assert!(names.contains("closing curve"), "{names:?}");
}

#[test]
fn entity_names_are_unique_across_points_segments_and_curves() {
    let mut definition = base_definition();
    definition
        .points
        .insert("shared".to_string(), point("0", "0"));
    definition
        .points
        .insert("other".to_string(), point("1", "0"));
    definition.segments.insert(
        "shared".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "shared".to_string(),
            to: "other".to_string(),
            roles: vec![],
        },
    );
    assert!(validate_definition(&definition)
        .unwrap_err()
        .to_string()
        .contains("Duplicate segment/curve"));

    let mut empty_segment = base_definition();
    empty_segment.segments.insert(
        " ".to_string(),
        Segment {
            layer: "main".to_string(),
            from: "missing".to_string(),
            to: "missing".to_string(),
            roles: vec![],
        },
    );
    assert!(validate_definition(&empty_segment)
        .unwrap_err()
        .to_string()
        .contains("Segment names"));
}

#[test]
fn invalid_string_escapes_are_rejected() {
    assert!(parse_expression(r#"point("bad\q").x"#)
        .unwrap_err()
        .to_string()
        .contains("Invalid string escape"));
}

#[test]
fn parameter_range_metadata_must_be_finite() {
    let mut definition = base_definition();
    let mut parameter = body_parameter();
    parameter.min_mm = Some(f64::NAN);
    definition.parameters.insert("waist".to_string(), parameter);
    assert!(validate_definition(&definition)
        .unwrap_err()
        .to_string()
        .contains("non-finite minMm"));
}

#[test]
fn repeated_evaluation_is_deterministic_across_shared_dependencies() {
    let mut definition = base_definition();
    definition
        .parameters
        .insert("waist".to_string(), body_parameter());
    definition.parameters.insert(
        "quarter".to_string(),
        Parameter {
            kind: ParameterKind::Derived,
            default_mm: None,
            min_mm: None,
            max_mm: None,
            expr: Some("round(waist / 4, unitStep)".to_string()),
        },
    );
    definition
        .points
        .insert("a".to_string(), point("quarter", "0"));
    definition
        .points
        .insert("b".to_string(), point("quarter + 10", "point(\"a\").y"));
    definition.points.insert(
        "c".to_string(),
        point("point(\"a\").x + point(\"b\").x", "0"),
    );
    let options = EvaluationOptions {
        units: UnitSystem::Metric,
        overrides: [("waist".to_string(), 681.0)].into_iter().collect(),
        ..EvaluationOptions::default()
    };
    let first = evaluate_pattern(&definition, &options).unwrap();
    let second = evaluate_pattern(&definition, &options).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.points["c"].x, 350.0);
}
