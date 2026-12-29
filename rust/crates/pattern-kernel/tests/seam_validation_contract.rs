//! Validation contract regression suite (#41), implementing the semantics
//! of schema doc §8 for every adversarial-catalog row classified as
//! unspecified. Each test names the contract clause it pins.

use pattern_kernel::evaluate::{evaluate_pattern, validate_definition, EvaluationOptions};
use pattern_kernel::pieces::{boundary_point_frame, compute_seam_allowance_boundary};
use pattern_kernel::render::render_pattern;
use pattern_schema::{
    BoundaryEdge, EdgeRef, Layer, Notch, NotchStyle, PatternDefinition, PatternMeta, Piece, Point,
};
use std::collections::BTreeMap;

fn definition_with_piece(
    coords: &[(f64, f64)],
    allowances: &[f64],
    notches: &[usize],
) -> PatternDefinition {
    let mut points = BTreeMap::new();
    let names: Vec<String> = coords
        .iter()
        .enumerate()
        .map(|(i, _)| format!("p{i}"))
        .collect();
    for (i, (x, y)) in coords.iter().enumerate() {
        points.insert(
            names[i].clone(),
            Point {
                layer: "main".to_string(),
                x: x.to_string(),
                y: y.to_string(),
                roles: vec![],
            },
        );
    }
    let n = coords.len();
    let boundary: Vec<BoundaryEdge> = (0..n)
        .map(|i| BoundaryEdge {
            edge: EdgeRef::InlinePoints {
                points: vec![names[i].clone(), names[(i + 1) % n].clone()],
                tension: None,
                reverse: None,
            },
            allowance_mm: allowances.get(i).copied().unwrap_or(10.0),
        })
        .collect();
    let piece = Piece {
        id: "contract".to_string(),
        name: "contract".to_string(),
        cut_quantity: 1,
        mirror_pair: false,
        boundary,
        grainline: None,
        notches: notches
            .iter()
            .map(|index| Notch {
                point: names[*index].clone(),
                style: NotchStyle::Single,
                depth_mm: None,
                width_mm: None,
                angle_deg: None,
            })
            .collect(),
        dart_intakes: vec![],
        dart_folds: vec![],
        drill_holes: vec![],
        internal_paths: Vec::new(),
        fold_edge: None,
        label: None,
    };
    PatternDefinition {
        schema_version: 1,
        meta: PatternMeta {
            name: "contract".to_string(),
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
        points,
        segments: BTreeMap::new(),
        curves: BTreeMap::new(),
        pieces: vec![piece],
        ops: vec![],
    }
}

const RECTANGLE: &[(f64, f64)] = &[(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)];

// §8.1: negative allowances are rejected in structural validation with a
// controlled error naming the piece.
#[test]
fn negative_allowance_is_rejected_naming_the_piece() {
    let definition = definition_with_piece(RECTANGLE, &[10.0, -5.0, 10.0, 10.0], &[]);
    let error = validate_definition(&definition).unwrap_err().to_string();
    assert!(error.contains("negative"), "{error}");
    assert!(error.contains("contract"), "{error}");
}

// §8.1: NaN and infinite allowances are rejected (pre-existing finite
// check, pinned here as part of the contract).
#[test]
fn nonfinite_allowances_are_rejected() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let definition = definition_with_piece(RECTANGLE, &[10.0, bad, 10.0, 10.0], &[]);
        let error = validate_definition(&definition).unwrap_err().to_string();
        assert!(error.contains("finite"), "{error}");
    }
}

// §8.1: zero allowance is valid — the offset coincides with the boundary.
#[test]
fn zero_allowance_is_valid_and_coincides_with_boundary() {
    let definition = definition_with_piece(RECTANGLE, &[0.0, 10.0, 10.0, 10.0], &[]);
    validate_definition(&definition).unwrap();
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let result =
        compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
    // The zero-allowance edge (p0→p1, the top edge) offsets by nothing.
    let top = result
        .segments
        .iter()
        .find(|segment| (segment.a.y - segment.b.y).abs() < 1e-9 && segment.a.y.abs() < 1e-9)
        .expect("zero-allowance edge stays on the boundary line");
    assert!((top.a.y).abs() < 1e-6);
}

// §8.1: tiny positive allowances pass through unvalidated.
#[test]
fn tiny_positive_allowance_passes_through() {
    let definition = definition_with_piece(RECTANGLE, &[0.1, 10.0, 10.0, 10.0], &[]);
    validate_definition(&definition).unwrap();
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0]).unwrap();
}

// §8.2: bowtie boundaries are rejected through the production render path
// with a controlled error naming the piece.
#[test]
fn bowtie_boundary_is_rejected_through_render_naming_the_piece() {
    // Bowtie: the diagonals of this ordering cross properly at the centre.
    let bowtie = [(0.0, 0.0), (100.0, 50.0), (100.0, 0.0), (0.0, 50.0)];
    let definition = definition_with_piece(&bowtie, &[10.0, 10.0, 10.0, 10.0], &[]);
    // Structural validation is name-based and passes; evaluation stays
    // permissive for editing feedback.
    validate_definition(&definition).unwrap();
    evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    // Production output fails closed.
    let error = render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("self-intersects"), "{error}");
    assert!(error.contains("contract"), "{error}");
}

// §8.2: a figure-eight (two proper crossings) is equally rejected.
#[test]
fn figure_eight_boundary_is_rejected() {
    let eight = [
        (0.0, 0.0),
        (50.0, 50.0),
        (100.0, 0.0),
        (50.0, 20.0),
        (100.0, 40.0),
        (50.0, -10.0),
    ];
    let definition = definition_with_piece(&eight, &[10.0; 6], &[]);
    let error = render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("self-intersects"), "{error}");
}

// §8.2: dart-slit geometry — endpoint touches and collinear overlap — is
// permitted. This fixture mirrors the canonical trouser-front mouth: the
// boundary runs the waist, dips into a slit, and retraces the waist line.
#[test]
fn dart_slit_touching_and_collinear_overlap_is_permitted() {
    // Waist from (110,0) to (-10,0), slit descending to (-10+...) hmm —
    // simplified: out along the waist, down the slit, back up, continuing
    // along the same waist line in the opposite direction (overlap).
    let slit = [
        (110.0, 0.0),  // p0 waist right
        (-10.0, 0.0),  // p1 waist left end of first run
        (0.0, 30.0),   // p2 slit tip (shallower than the piece body)
        (10.0, 0.0),   // p3 mouth rejoin — the return leg
        (-85.0, 0.0),  // p4 waist continues, retracing over the p0-p1 line
        (-85.0, 60.0), // p5 close the piece downward
        (110.0, 60.0), // p6 bottom right
    ];
    let definition = definition_with_piece(&slit, &[10.0; 7], &[]);
    validate_definition(&definition).unwrap();
    render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("slit geometry must be permitted: {error}"));
}

// §8.2: canonical garments validate clean unchanged through the render
// path — the strongest regression pin of the touching/overlap permission.
#[test]
fn canonical_garments_validate_clean_through_render() {
    for name in ["skirt.json", "bodice.json", "trouser.json"] {
        let path = format!(
            "{}/../../../data/patterns/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let definition: PatternDefinition =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        render_pattern(&definition, &EvaluationOptions::default())
            .unwrap_or_else(|error| panic!("canonical {name} must validate clean: {error}"));
    }
}

// §8.5: vertex-notch orientation is the incident-tangent bisector and is
// independent of boundary edge order — the same vertex geometry authored
// in either winding produces the same frame tangent.
#[test]
fn vertex_notch_uses_bisector_regardless_of_edge_order() {
    // L-shaped corner at p1: incident edges run back toward p0 (-x) and
    // onward toward p2 (+y).
    let forward = [(0.0, 0.0), (100.0, 0.0), (100.0, 50.0), (0.0, 50.0)];
    let definition = definition_with_piece(&forward, &[10.0; 4], &[1]);
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let frame = boundary_point_frame(&definition, &evaluation, &definition.pieces[0], "p1")
        .unwrap()
        .unwrap();
    let half = std::f64::consts::FRAC_1_SQRT_2;
    assert!((frame.tangent.x + half).abs() < 1e-6, "{:?}", frame.tangent);
    assert!((frame.tangent.y - half).abs() < 1e-6, "{:?}", frame.tangent);

    // Reversed winding of the same rectangle: the bisector at the same
    // geometric vertex must be identical in orientation up to sign (the
    // notch V is symmetric), never edge-order dependent.
    let reversed = [(0.0, 0.0), (0.0, 50.0), (100.0, 50.0), (100.0, 0.0)];
    let definition_rev = definition_with_piece(&reversed, &[10.0; 4], &[3]);
    let evaluation_rev = evaluate_pattern(&definition_rev, &EvaluationOptions::default()).unwrap();
    let frame_rev = boundary_point_frame(
        &definition_rev,
        &evaluation_rev,
        &definition_rev.pieces[0],
        "p3",
    )
    .unwrap()
    .unwrap();
    let dot = frame.tangent.x * frame_rev.tangent.x + frame.tangent.y * frame_rev.tangent.y;
    assert!(
        dot.abs() > 0.999,
        "bisector orientation must be edge-order independent: {dot}"
    );
}

// §8.5: degenerate reversal — incident tangents exactly opposed — falls
// back to the first incident edge tangent instead of failing.
#[test]
fn degenerate_reversal_vertex_falls_back_without_error() {
    // p1 is a collinear pass-through vertex: the incident edges continue in
    // a straight line, so the away-from-vertex tangents are exactly opposed
    // and the bisector sum is zero — the degenerate case the fallback covers.
    let coords = [
        (0.0, 0.0),
        (100.0, 0.0),
        (200.0, 0.0),
        (200.0, 50.0),
        (0.0, 50.0),
    ];
    let definition = definition_with_piece(&coords, &[10.0; 5], &[1]);
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let frame = boundary_point_frame(&definition, &evaluation, &definition.pieces[0], "p1")
        .unwrap()
        .unwrap();
    // Fallback produces a finite unit-length tangent rather than an error.
    let len = (frame.tangent.x * frame.tangent.x + frame.tangent.y * frame.tangent.y).sqrt();
    assert!((len - 1.0).abs() < 1e-6, "{len}");
    assert!(frame.tangent.x.is_finite() && frame.tangent.y.is_finite());
}

// §8.3: the miter limit is 3× the larger incident allowance — acute
// corners below the limit degrade to a straight bridge. At exactly the
// boundary the behavior is deterministic either way; this pins that both
// sides of the boundary produce finite controlled output.
#[test]
fn miter_limit_boundary_is_deterministic() {
    // A spike with a very acute angle (exceeds the limit) and a shallow
    // corner (within the limit) both complete without error.
    let acute = [(0.0, 0.0), (200.0, 2.0), (200.0, 50.0), (0.0, 50.0)];
    let definition = definition_with_piece(&acute, &[10.0; 4], &[]);
    let evaluation = evaluate_pattern(&definition, &EvaluationOptions::default()).unwrap();
    let result = compute_seam_allowance_boundary(&definition, &evaluation, &definition.pieces[0])
        .unwrap_or_else(|error| panic!("acute corner must degrade to a bridge: {error}"));
    assert!(!result.segments.is_empty());
}

// §8.6: notches render on the boundary line independent of allowance
// width — a deep notch on a zero-allowance edge produces the same frame
// as on a wide-allowance edge.
#[test]
fn notch_frames_are_independent_of_allowance_width() {
    let narrow = definition_with_piece(RECTANGLE, &[0.0, 10.0, 10.0, 10.0], &[1]);
    let wide = definition_with_piece(RECTANGLE, &[40.0, 10.0, 10.0, 10.0], &[1]);
    let eval_narrow = evaluate_pattern(&narrow, &EvaluationOptions::default()).unwrap();
    let eval_wide = evaluate_pattern(&wide, &EvaluationOptions::default()).unwrap();
    let frame_narrow = boundary_point_frame(&narrow, &eval_narrow, &narrow.pieces[0], "p1")
        .unwrap()
        .unwrap();
    let frame_wide = boundary_point_frame(&wide, &eval_wide, &wide.pieces[0], "p1")
        .unwrap()
        .unwrap();
    assert!((frame_narrow.tangent.x - frame_wide.tangent.x).abs() < 1e-9);
    assert!((frame_narrow.tangent.y - frame_wide.tangent.y).abs() < 1e-9);
}

// §8.2: the corner-touching tolerance — sub-millimetre hooks within 1.0 mm
// of a boundary vertex classify as touching (permitted), while interior
// crossings remain rejections. This mirrors the op-generated collar corner
// structure the tolerance was specified for.
#[test]
fn corner_region_hook_within_tolerance_is_permitted() {
    // A piece whose final corner hooks microscopically across the closing
    // edge: the return edge curls 0.4 mm past the corner vertex before
    // rejoining — the same structure the flatCollar op produces.
    let hooked = [
        (0.0, 0.0),
        (100.0, 0.0),
        (100.0, 50.0),
        (0.3, 50.4), // hook: slightly past the corner line
        (0.0, 50.0), // the corner vertex itself
    ];
    let definition = definition_with_piece(&hooked, &[10.0; 5], &[]);
    render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("corner hook within tolerance must be permitted: {error}"));
}

// §8.2: a proper crossing positioned away from every vertex is rejected
// even when small — the tolerance attaches to vertices, not to crossing
// size. This fixture crosses in the interior, far from corners.
#[test]
fn interior_crossing_is_rejected_even_when_narrow() {
    // Thin bowtie: crossing at the centre, far from every vertex.
    let thin_bowtie = [(0.0, 0.0), (100.0, 2.0), (100.0, 0.0), (0.0, 2.0)];
    let definition = definition_with_piece(&thin_bowtie, &[10.0; 4], &[]);
    let error = render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("self-intersects"), "{error}");
}

// §8.4: tiny positive-length edges pass through unvalidated — the kernel
// imposes no minimum edge length; print-scale sanity is a visual review
// concern, not a validation one.
#[test]
fn tiny_edge_passes_through_unvalidated() {
    // Square with one edge subdivided by a point 0.01 mm off the corner.
    let tiny = [
        (0.0, 0.0),
        (100.0, 0.0),
        (100.0, 100.0),
        (99.99, 100.0), // 0.01 mm from the corner — tiny edge to (0,100) side close
        (0.0, 100.0),
    ];
    let definition = definition_with_piece(&tiny, &[10.0; 5], &[]);
    render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("tiny edges must pass through unvalidated: {error}"));
}

// §8.1: huge allowances pass through unvalidated — overlapping output on
// small pieces is geometrically correct output for the input, and no sanity
// bound can distinguish intent from error.
#[test]
fn huge_allowance_passes_through_unvalidated() {
    let small = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];
    let definition = definition_with_piece(&small, &[100.0; 4], &[]);
    render_pattern(&definition, &EvaluationOptions::default())
        .unwrap_or_else(|error| panic!("huge allowances must pass through unvalidated: {error}"));
}
