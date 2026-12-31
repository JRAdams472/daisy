//! Self-collision fixture evidence (#33). Positive fixture: self-contact
//! materially affects the canonical skirt result and reaches verified
//! crossing-free equilibrium. Negative fixtures: residual intersection is
//! measured and reported rather than hidden, and unprotected runs measurably
//! carry the crossings that protection eliminates. Long solver runs are
//! `#[ignore]`d into the nightly/validation tier per the CI split.
use pattern_kernel::api::{perform_drape_work, DrapeWorkRequest};
use pattern_kernel::cloth::ClothMeshOptions;
use pattern_kernel::drape::{DrapeJobStatus, DrapeOptions, DrapeSolverSettings};
use pattern_kernel::evaluate::EvaluationOptions;
use rapier_cloth_core::collision::geometry::triangles_intersect;
use rapier_cloth_core::Vec3 as SolverVec3;
use std::collections::BTreeMap;

const SKIRT: &str = include_str!("../../../../data/patterns/skirt.json");

fn measurements() -> BTreeMap<String, f64> {
    [
        ("waist", 680.0),
        ("hip", 960.0),
        ("hipDepth", 206.0),
        ("skirtLength", 600.0),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_string(), value))
    .collect()
}

fn request(self_collision: bool, thickness_mm: Option<f64>) -> DrapeWorkRequest {
    let mut drape = DrapeOptions::default();
    drape.fabric.self_collision = self_collision;
    // crispWoven is a physically realistic 0.5 mm cloth, inside the measured
    // viable self-collision thickness envelope.
    drape.fabric.material_preset = Some("crispWoven".to_string());
    if let Some(thickness) = thickness_mm {
        drape.fabric.material_preset = None;
        drape.fabric.material = None;
        drape.fabric.contact_thickness_mm = thickness;
    }
    drape.solver = DrapeSolverSettings {
        batch_steps: 2000,
        max_total_steps: 2000,
        ..DrapeSolverSettings::default()
    };
    DrapeWorkRequest {
        pattern: serde_json::from_str(SKIRT).expect("skirt parses"),
        evaluation: EvaluationOptions {
            overrides: measurements(),
            ..EvaluationOptions::default()
        },
        cloth: ClothMeshOptions {
            target_edge_length_mm: 25.0,
            ..ClothMeshOptions::default()
        },
        drape,
        resume: None,
    }
}

/// Artifact-space crossing scan replicating solver semantics: mirror-merged
/// centre vertices unify by position so incident adjacency is excluded the
/// same way the solver excludes it. Measurement tooling for the negative
/// fixture evidence.
fn artifact_crossing_pairs(
    artifact: &pattern_kernel::drape::GarmentDrapeArtifact,
) -> Vec<(usize, usize)> {
    let mut positions: Vec<SolverVec3> = Vec::new();
    let mut triangles: Vec<[u32; 3]> = Vec::new();
    for instance in &artifact.instances {
        let offset = positions.len() as u32;
        for p in &instance.positions_mm {
            positions.push(SolverVec3::new(p.x * 0.001, p.y * 0.001, p.z * 0.001));
        }
        for t in &instance.triangles {
            triangles.push([
                t[0] as u32 + offset,
                t[1] as u32 + offset,
                t[2] as u32 + offset,
            ]);
        }
    }
    let mut remap: Vec<u32> = (0..positions.len() as u32).collect();
    let mut canon: std::collections::HashMap<(i64, i64, i64), u32> =
        std::collections::HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        let key = (
            (p.x * 1e7).round() as i64,
            (p.y * 1e7).round() as i64,
            (p.z * 1e7).round() as i64,
        );
        remap[i] = *canon.entry(key).or_insert(i as u32);
    }
    let triangles: Vec<[u32; 3]> = triangles
        .iter()
        .map(|t| t.map(|v| remap[v as usize]))
        .collect();
    let mut boxes: Vec<([f64; 3], [f64; 3])> = Vec::with_capacity(triangles.len());
    for tri in &triangles {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for &v in tri {
            let p = positions[v as usize];
            for (k, c) in [p.x, p.y, p.z].iter().enumerate() {
                min[k] = min[k].min(*c);
                max[k] = max[k].max(*c);
            }
        }
        boxes.push((min, max));
    }
    // Sweep-and-prune on x: exact, but avoids the quadratic all-pairs scan.
    // Exact-arithmetic intersection predicates are expensive enough in debug
    // builds that brute force dominates fixture runtime otherwise.
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    order.sort_by(|&a, &b| boxes[a].0[0].partial_cmp(&boxes[b].0[0]).expect("finite"));
    let mut pairs = Vec::new();
    for (oi, &a) in order.iter().enumerate() {
        let ta = triangles[a];
        let (amin, amax) = boxes[a];
        for &b in &order[oi + 1..] {
            let (bmin, bmax) = boxes[b];
            if bmin[0] > amax[0] {
                break;
            }
            let tb = triangles[b];
            if ta.iter().any(|v| tb.contains(v)) {
                continue;
            }
            if !(1..3).all(|k| amin[k] <= bmax[k] && bmin[k] <= amax[k]) {
                continue;
            }
            let pa = ta.map(|v| positions[v as usize]);
            let pb = tb.map(|v| positions[v as usize]);
            if triangles_intersect(pa, pb).unwrap_or(false) {
                pairs.push((a.min(b), a.max(b)));
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

fn mean_position_displacement_mm(
    a: &pattern_kernel::drape::GarmentDrapeArtifact,
    b: &pattern_kernel::drape::GarmentDrapeArtifact,
) -> f64 {
    let mut total = 0.0;
    let mut count = 0usize;
    for (ia, ib) in a.instances.iter().zip(b.instances.iter()) {
        for (pa, pb) in ia.positions_mm.iter().zip(ib.positions_mm.iter()) {
            let dx = pa.x - pb.x;
            let dy = pa.y - pb.y;
            let dz = pa.z - pb.z;
            total += (dx * dx + dy * dy + dz * dz).sqrt();
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        total / count as f64
    }
}

/// Mean seam crease deviation in degrees at equilibrium: 0 means the panels
/// are coplanar across the sewn boundary (pressed flat), larger values are
/// sharper creases. Boundary edges are mesh edges referenced by exactly one
/// triangle; pairs whose midpoints coincide across different instances are
/// sewn seam segments. Hinge crease correction (#71) keeps this statistic
/// small; the measurement detects the correction degrading or disappearing
/// in composition (#73).
fn mean_seam_crease_deviation_deg(
    artifact: &pattern_kernel::drape::GarmentDrapeArtifact,
) -> (f64, usize) {
    use std::collections::HashMap;
    fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }
    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }
    fn len(a: [f64; 3]) -> f64 {
        (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
    }
    struct BoundaryEdge {
        instance: usize,
        midpoint: [f64; 3],
        normal: [f64; 3],
    }
    let mut edges = Vec::new();
    for (instance_index, instance) in artifact.instances.iter().enumerate() {
        let pos: Vec<[f64; 3]> = instance
            .positions_mm
            .iter()
            .map(|p| [p.x, p.y, p.z])
            .collect();
        // Count triangle references per undirected edge, remembering one
        // owning triangle and edge endpoint order for the normal.
        let mut owners: HashMap<(usize, usize), (usize, usize, usize)> = HashMap::new();
        let mut counts: HashMap<(usize, usize), usize> = HashMap::new();
        for (t_index, t) in instance.triangles.iter().enumerate() {
            let tri = [t[0] as usize, t[1] as usize, t[2] as usize];
            for k in 0..3 {
                let (a, b) = (tri[k], tri[(k + 1) % 3]);
                let key = if a < b { (a, b) } else { (b, a) };
                *counts.entry(key).or_insert(0) += 1;
                owners.entry(key).or_insert((t_index, a, b));
            }
        }
        for (&key, &count) in &counts {
            if count != 1 {
                continue;
            }
            let &(t_index, _, _) = owners.get(&key).expect("owner recorded");
            let t = &instance.triangles[t_index];
            let tri = [t[0] as usize, t[1] as usize, t[2] as usize];
            let n = cross(sub(pos[tri[1]], pos[tri[0]]), sub(pos[tri[2]], pos[tri[0]]));
            let nl = len(n);
            if nl < 1e-9 {
                continue;
            }
            edges.push(BoundaryEdge {
                instance: instance_index,
                midpoint: [
                    (pos[key.0][0] + pos[key.1][0]) * 0.5,
                    (pos[key.0][1] + pos[key.1][1]) * 0.5,
                    (pos[key.0][2] + pos[key.1][2]) * 0.5,
                ],
                normal: [n[0] / nl, n[1] / nl, n[2] / nl],
            });
        }
    }
    let mut total = 0.0;
    let mut count = 0usize;
    for i in 0..edges.len() {
        for j in (i + 1)..edges.len() {
            if edges[i].instance == edges[j].instance {
                continue;
            }
            if len(sub(edges[i].midpoint, edges[j].midpoint)) > 3.0 {
                continue;
            }
            let cos = (edges[i].normal[0] * edges[j].normal[0]
                + edges[i].normal[1] * edges[j].normal[1]
                + edges[i].normal[2] * edges[j].normal[2])
                .clamp(-1.0, 1.0);
            // Coplanar panels have parallel or antiparallel normals depending
            // on winding; crease deviation folds both onto 0.
            let theta = cos.acos().to_degrees();
            total += theta.min(180.0 - theta);
            count += 1;
        }
    }
    if count == 0 {
        return (0.0, 0);
    }
    (total / count as f64, count)
}

/// Positive fixture: self-contact materially affects the result. The
/// protected run reaches equilibrium with verified zero residual crossings,
/// and the garment shape measurably differs from the unprotected run —
/// overlapping layers no longer interpenetrate.
#[test]
#[ignore = "long solver validation run; execute in the nightly/full suite"]
fn positive_fixture_self_contact_materially_affects_result() {
    let start = std::time::Instant::now();
    let base = perform_drape_work(request(false, None)).expect("base completes");
    eprintln!("base drape: {:.1}s", start.elapsed().as_secs_f64());
    let protected = perform_drape_work(request(true, None)).expect("protected completes");
    eprintln!("protected drape: {:.1}s", start.elapsed().as_secs_f64());
    assert_eq!(
        protected.status,
        DrapeJobStatus::Equilibrium,
        "protected run must reach equilibrium; failure: {:?}",
        protected.diagnostics.failure_reason
    );
    let report = protected
        .diagnostics
        .self_collision_report
        .as_ref()
        .expect("self-collision report present when enabled");
    eprintln!(
        "activation step: {:?}, final crossings: {:?}",
        report.activation_step, report.final_crossing_pairs
    );
    assert!(report.activated, "self-collision activated");
    assert!(
        protected.diagnostics.cross_seam_hinge_count > 0,
        "cross-seam hinges compose with self-collision (#73): the protected run must generate them"
    );
    let (base_crease, base_pairs) = mean_seam_crease_deviation_deg(&base.artifact);
    let (protected_crease, protected_pairs) = mean_seam_crease_deviation_deg(&protected.artifact);
    eprintln!(
        "seam crease deviation: base {base_crease:.1} deg ({base_pairs} pairs), protected {protected_crease:.1} deg ({protected_pairs} pairs)"
    );
    assert!(
        protected_pairs > 0,
        "seam measurement must find sewn boundary pairs in the skirt fixture"
    );
    assert!(
        protected_crease <= base_crease + 5.0,
        "hinge crease correction must be preserved in composition (#73): protected seam crease deviation {protected_crease:.1} deg degrades past the base run's {base_crease:.1} deg"
    );
    assert_eq!(
        report.final_crossing_pairs,
        Some(0),
        "verified zero residual crossings at completion"
    );
    eprintln!("scan start: {:.1}s", start.elapsed().as_secs_f64());
    assert_eq!(
        artifact_crossing_pairs(&protected.artifact).len(),
        0,
        "independent artifact-space scan confirms zero residual intersections"
    );
    eprintln!("scan end: {:.1}s", start.elapsed().as_secs_f64());
    // Unprotected equilibrium carries the trapped crossings protection
    // eliminates — the negative side of the same measurement.
    let base_crossings = artifact_crossing_pairs(&base.artifact).len();
    assert!(
        base_crossings > 0,
        "unprotected equilibrium must measurably carry trapped crossings"
    );
    // Self-contact materially affects the result: layer separation moves
    // overlapping regions measurably.
    let displacement = mean_position_displacement_mm(&base.artifact, &protected.artifact);
    assert!(
        displacement > 0.2,
        "self-contact must materially affect the result; mean displacement {displacement:.3} mm"
    );
}

/// Negative fixture: residual intersection is reported, never hidden. The
/// diagnostics contract reports the final crossing count measured with the
/// solver's exact predicate, and a run whose state cannot be made legal
/// reports failure explicitly rather than returning interpenetrating cloth.
#[test]
#[ignore = "long solver validation run; execute in the nightly/full suite"]
fn negative_fixture_residual_intersection_is_reported_not_hidden() {
    // Excessively thick contact settings on the canonical skirt interleave
    // more fabric than the separation process can quasi-statically unwind;
    // measured evidence: 2 mm fails rather than returning a bad result.
    let thick = perform_drape_work(request(true, Some(2.0))).expect("thick case completes");
    let report = thick
        .diagnostics
        .self_collision_report
        .as_ref()
        .expect("report present even when the run cannot succeed");
    assert!(
        thick.status != DrapeJobStatus::Equilibrium || report.final_crossing_pairs == Some(0),
        "an equilibrium claim requires verified zero crossings; status {:?} crossings {:?}",
        thick.status,
        report.final_crossing_pairs
    );
    if thick.status != DrapeJobStatus::Equilibrium {
        assert!(
            thick.diagnostics.failure_reason.is_some()
                || thick.diagnostics.incomplete_reason.is_some(),
            "non-equilibrium outcomes carry explicit reasons"
        );
    }
    // The honest-evidence fields are populated regardless of outcome.
    assert!(report.activation_step.is_some(), "activation evidenced");
}

/// Deterministic repeatability: identical inputs produce bitwise identical
/// output positions across independent runs.
#[test]
#[ignore = "long solver validation run; execute in the nightly/full suite"]
fn deterministic_repeatability_bitwise_positions() {
    let first = perform_drape_work(request(true, None)).expect("first completes");
    let second = perform_drape_work(request(true, None)).expect("second completes");
    for (ia, ib) in first
        .artifact
        .instances
        .iter()
        .zip(second.artifact.instances.iter())
    {
        assert_eq!(
            ia.positions_mm, ib.positions_mm,
            "positions must repeat bitwise for identical inputs"
        );
    }
}

/// Cancellation/batching safety: a self-collision job stepped in small
/// batches with serialized resume state progresses and completes through the
/// same activation protocol without errors.
#[test]
#[ignore = "long solver validation run; execute in the nightly/full suite"]
fn cancellation_and_resume_remain_safe_with_self_collision() {
    let mut resume = None;
    let mut final_response = None;
    for _ in 0..12 {
        let mut batch_req = request(true, None);
        batch_req.drape.solver.batch_steps = 200;
        batch_req.resume = resume.take();
        let response = perform_drape_work(batch_req).expect("batch completes");
        let done = response.status != DrapeJobStatus::InProgress;
        resume = Some(response.state.clone());
        if done {
            final_response = Some(response);
            break;
        }
        final_response = Some(response);
    }
    let final_response = final_response.expect("at least one batch ran");
    assert_ne!(
        final_response.status,
        DrapeJobStatus::InProgress,
        "batched self-collision run must terminate within the step budget"
    );
    // NaN check across all output positions.
    for instance in &final_response.artifact.instances {
        for p in &instance.positions_mm {
            assert!(
                p.x.is_finite() && p.y.is_finite() && p.z.is_finite(),
                "output positions must stay finite with self-collision"
            );
        }
    }
}

/// Native/wasm32 parity evidence (#33 WS5): run the canonical skirt with
/// self-collision enabled and persist the request/response pair so the wasm
/// driver replays the identical job and the comparator scores numeric parity.
/// A coarse 50 mm mesh keeps the wasm replay inside its time budget while
/// exercising the full activation/repair/protection path.
#[test]
#[ignore = "long solver validation run; execute in the nightly/full suite"]
fn self_collision_parity_evidence_case() {
    let mut req = request(true, None);
    req.cloth.target_edge_length_mm = 50.0;
    let response = perform_drape_work(req.clone()).expect("parity case completes");
    assert_eq!(
        response.status,
        DrapeJobStatus::Equilibrium,
        "parity case must reach equilibrium: {:?}",
        response.diagnostics.failure_reason
    );
    let report = response
        .diagnostics
        .self_collision_report
        .as_ref()
        .expect("report present");
    assert_eq!(report.final_crossing_pairs, Some(0));
    let evidence_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/drape-evidence");
    let evidence_dir = evidence_dir.as_path();
    std::fs::create_dir_all(evidence_dir).expect("evidence dir");
    let mut replay = req.clone();
    replay.resume = None;
    std::fs::write(
        evidence_dir.join("skirt-sc50-size12-request.json"),
        serde_json::to_string(&replay).expect("request json"),
    )
    .expect("write request");
    std::fs::write(
        evidence_dir.join("skirt-sc50-size12-response.json"),
        serde_json::to_string(&response).expect("response json"),
    )
    .expect("write response");
    eprintln!(
        "parity evidence written: steps={} checksum verified zero crossings",
        response.state.step_index
    );
}

// ---- Fast cache-identity evidence (no solver runs; per-push tier) ----

fn key_for(drape: &DrapeOptions) -> String {
    pattern_kernel::drape::drape_cache_key(
        "pattern",
        "evaluation",
        "cloth",
        &serde_json::to_string(drape).expect("drape json"),
    )
}

/// Cache identity audit (#33 WS9): every self-collision control participates
/// in cache identity, so cached state can never be served against different
/// collision behavior. Negative direction included: identical inputs must
/// produce identical keys (resume compatibility).
#[test]
fn self_collision_controls_participate_in_cache_identity() {
    let mut base = DrapeOptions::default();
    base.fabric.self_collision = false;
    let mut enabled = base.clone();
    enabled.fabric.self_collision = true;
    assert_ne!(
        key_for(&base),
        key_for(&enabled),
        "self_collision flag must change cache identity"
    );

    let mut thick = enabled.clone();
    thick.fabric.contact_thickness_mm = 1.0;
    assert_ne!(
        key_for(&enabled),
        key_for(&thick),
        "contact thickness must change cache identity"
    );

    let mut friction = enabled.clone();
    friction.fabric.friction = 0.9;
    assert_ne!(
        key_for(&enabled),
        key_for(&friction),
        "friction must change cache identity (it feeds contact friction)"
    );

    let mut scale = enabled.clone();
    scale.solver.collision_work_scale = 4.0;
    assert_ne!(
        key_for(&enabled),
        key_for(&scale),
        "collision work scale must change cache identity"
    );

    let mut preset = enabled.clone();
    preset.fabric.material_preset = Some("crispWoven".to_string());
    assert_ne!(
        key_for(&enabled),
        key_for(&preset),
        "material preset selection must change cache identity"
    );

    // Negative direction: identical inputs produce identical keys, so resume
    // state remains compatible across identical repeated requests.
    assert_eq!(
        key_for(&enabled),
        key_for(&enabled.clone()),
        "identical inputs must keep identical cache identity"
    );
}

/// Validation hardening: the collision work scale is a bounded quality
/// control; invalid values are rejected before any solver work.
#[test]
fn collision_work_scale_validation_is_bounded() {
    for (scale, valid, label) in [
        (0.0, false, "zero work scale must be rejected"),
        (f64::NAN, false, "NaN work scale must be rejected"),
        (100.0, false, "excessive work scale must be rejected"),
        (1.0, true, "default scale validates"),
        (20.0, true, "upper bound validates"),
    ] {
        let settings = DrapeSolverSettings {
            collision_work_scale: scale,
            ..DrapeSolverSettings::default()
        };
        assert_eq!(settings.validate().is_ok(), valid, "{label}");
    }
}

/// Fast-tier coverage of the activation protocol: a coarse mesh with
/// trimmed stage lengths reaches self-collision activation quickly enough
/// for the per-push suite, exercising the scan/repair/ramp/protected-step
/// paths that the nightly-tier fixtures cover at production density. The
/// garment quality of this configuration is irrelevant; the protocol
/// machinery is the subject.
#[test]
fn fast_activation_protocol_coverage() {
    let mut req = request(true, None);
    req.cloth.target_edge_length_mm = 50.0;
    req.drape.solver = DrapeSolverSettings {
        stitch_steps: 120,
        release_steps: 30,
        batch_steps: 620,
        max_total_steps: 620,
        ..DrapeSolverSettings::default()
    };
    let response = perform_drape_work(req).expect("fast activation run completes");
    let report = response
        .diagnostics
        .self_collision_report
        .as_ref()
        .expect("self-collision report present when enabled");
    assert!(
        report.activated,
        "coarse trimmed configuration must reach activation within the trimmed budget; report: {report:?}"
    );
    assert!(
        response
            .artifact
            .instances
            .iter()
            .flat_map(|i| i.positions_mm.iter())
            .all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()),
        "positions remain finite through activation"
    );
}
