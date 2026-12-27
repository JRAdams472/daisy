use pattern_kernel::api::{perform_cloth_work_json, ClothWorkRequest, ClothWorkResponse};
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_schema::PatternDefinition;
use serde::Serialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Instant;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PieceSummary {
    piece_id: String,
    vertex_count: usize,
    triangle_count: usize,
    boundary_vertex_count: usize,
    feature_vertex_count: usize,
    min_edge_length_mm: f64,
    max_edge_length_mm: f64,
    min_triangle_area_mm2: f64,
    min_triangle_angle_degrees: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StitchSummary {
    kind: String,
    a_piece_id: String,
    b_piece_id: String,
    dart_tip_point: Option<String>,
    pair_count: usize,
    a_length_mm: f64,
    b_length_mm: f64,
    ease_mm: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CaseSummary {
    garment: String,
    profile: String,
    response_json: String,
    response_bytes: usize,
    native_elapsed_ms: f64,
    piece_count: usize,
    instance_count: usize,
    pieces: Vec<PieceSummary>,
    stitches: Vec<StitchSummary>,
    collision_probe_count: usize,
    dependency_validation: pattern_kernel::cloth::DependencyValidationDiagnostics,
}

fn profile_measurements(garment: &str, profile: &str) -> BTreeMap<String, f64> {
    let mut values = BTreeMap::new();
    match (garment, profile) {
        ("bodice", "size12") => values.extend(
            [
                ("bust", 880.0),
                ("waist", 680.0),
                ("hip", 920.0),
                ("backWaistLength", 410.0),
                ("hipDepth", 206.0),
                ("armscyeDepth", 210.0),
                ("neckSize", 370.0),
                ("shoulder", 122.5),
                ("backWidth", 344.0),
                ("dart", 70.0),
                ("chest", 324.0),
                ("sizeIndex", 12.0),
                ("sleeveLength", 585.0),
                ("standHeight", 30.0),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value)),
        ),
        ("bodice", "large24") => values.extend(
            [
                ("bust", 1240.0),
                ("waist", 1120.0),
                ("hip", 1280.0),
                ("backWaistLength", 435.0),
                ("hipDepth", 220.0),
                ("armscyeDepth", 230.0),
                ("neckSize", 430.0),
                ("shoulder", 132.5),
                ("backWidth", 480.0),
                ("dart", 100.0),
                ("chest", 450.0),
                ("sizeIndex", 24.0),
                ("sleeveLength", 600.0),
                ("standHeight", 35.0),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value)),
        ),
        ("skirt", "size12") => values.extend(
            [
                ("waist", 680.0),
                ("hip", 960.0),
                ("hipDepth", 206.0),
                ("skirtLength", 600.0),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value)),
        ),
        ("skirt", "large24") => values.extend(
            [
                ("waist", 1120.0),
                ("hip", 1340.0),
                ("hipDepth", 220.0),
                ("skirtLength", 620.0),
            ]
            .into_iter()
            .map(|(name, value)| (name.to_string(), value)),
        ),
        _ => unreachable!("unknown cloth garment/profile"),
    }
    values
}

fn write_text(path: &Path, content: &str) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, content)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/cloth-evidence".to_string());
    let output = Path::new(&output);
    fs::create_dir_all(output)?;

    let mut summaries = Vec::new();
    for garment in ["bodice", "skirt"] {
        let source = fs::read_to_string(format!("data/patterns/{garment}.json"))?;
        let pattern: PatternDefinition = serde_json::from_str(&source)?;
        for profile in ["size12", "large24"] {
            let request = ClothWorkRequest {
                pattern: pattern.clone(),
                evaluation: EvaluationOptions {
                    overrides: profile_measurements(garment, profile),
                    ..EvaluationOptions::default()
                },
                cloth: Default::default(),
            };
            let request_json = serde_json::to_string(&request)?;
            let started = Instant::now();
            let response_json = perform_cloth_work_json(&request_json)
                .map_err(|error| format!("{garment}/{profile} cloth generation failed: {error}"))?;
            let native_elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            let response: ClothWorkResponse = serde_json::from_str(&response_json)?;
            let stem = format!("{garment}-{profile}");
            let response_json_path = output.join(format!("{stem}-response.json"));
            write_text(&response_json_path, &response_json)?;
            write_text(
                &output.join(format!("{stem}-artifact.json")),
                &serde_json::to_string_pretty(&response.artifact)?,
            )?;
            summaries.push(CaseSummary {
                garment: garment.to_string(),
                profile: profile.to_string(),
                response_json: response_json_path.display().to_string(),
                response_bytes: response_json.len(),
                native_elapsed_ms,
                piece_count: response.artifact.pieces.len(),
                instance_count: response.artifact.instances.len(),
                pieces: response
                    .artifact
                    .pieces
                    .iter()
                    .map(|piece| PieceSummary {
                        piece_id: piece.piece_id.clone(),
                        vertex_count: piece.statistics.vertex_count,
                        triangle_count: piece.statistics.triangle_count,
                        boundary_vertex_count: piece.statistics.boundary_vertex_count,
                        feature_vertex_count: piece.statistics.feature_vertex_count,
                        min_edge_length_mm: piece.statistics.min_edge_length_mm,
                        max_edge_length_mm: piece.statistics.max_edge_length_mm,
                        min_triangle_area_mm2: piece.statistics.min_triangle_area_mm2,
                        min_triangle_angle_degrees: piece.statistics.min_triangle_angle_degrees,
                    })
                    .collect(),
                stitches: response
                    .artifact
                    .stitch_sets
                    .iter()
                    .map(|set| StitchSummary {
                        kind: format!("{:?}", set.kind),
                        a_piece_id: set.a_piece_id.clone(),
                        b_piece_id: set.b_piece_id.clone(),
                        dart_tip_point: set.dart_tip_point.clone(),
                        pair_count: set.pairs.len(),
                        a_length_mm: set.a_length_mm,
                        b_length_mm: set.b_length_mm,
                        ease_mm: set.ease_mm,
                    })
                    .collect(),
                collision_probe_count: response.diagnostics.collision_probes.len(),
                dependency_validation: response.diagnostics.dependency_validation.clone(),
            });
        }
    }
    write_text(
        &output.join("summary.json"),
        &serde_json::to_string_pretty(&summaries)?,
    )?;
    println!("{}", serde_json::to_string_pretty(&summaries)?);
    Ok(())
}
