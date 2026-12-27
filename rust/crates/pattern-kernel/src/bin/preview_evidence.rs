use pattern_kernel::api::{perform_preview_work_json, PreviewWorkRequest, PreviewWorkResponse};
use pattern_kernel::evaluate::EvaluationOptions;
use pattern_kernel::wrap::preview_to_obj;
use pattern_schema::PatternDefinition;
use serde::Serialize;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Instant;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SeamSummary {
    kind: String,
    side: String,
    mean_distance_mm: f64,
    max_distance_mm: f64,
    correspondence_count: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CaseSummary {
    garment: String,
    profile: String,
    json: String,
    obj: String,
    response_json: String,
    response_bytes: usize,
    native_elapsed_ms: f64,
    piece_count: usize,
    triangle_count: usize,
    seams: Vec<SeamSummary>,
}

fn profile_measurements(garment: &str, profile: &str) -> BTreeMap<String, f64> {
    let mut values = BTreeMap::new();
    match (garment, profile) {
        ("bodice", "size12") => {
            values.extend(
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
            );
        }
        ("bodice", "large24") => {
            values.extend(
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
            );
        }
        ("skirt", "size12") => {
            values.extend(
                [
                    ("waist", 680.0),
                    ("hip", 960.0),
                    ("hipDepth", 206.0),
                    ("skirtLength", 600.0),
                ]
                .into_iter()
                .map(|(name, value)| (name.to_string(), value)),
            );
        }
        ("skirt", "large24") => {
            values.extend(
                [
                    ("waist", 1120.0),
                    ("hip", 1340.0),
                    ("hipDepth", 220.0),
                    ("skirtLength", 620.0),
                ]
                .into_iter()
                .map(|(name, value)| (name.to_string(), value)),
            );
        }
        _ => unreachable!("unknown preview garment/profile"),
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
        .unwrap_or_else(|| "target/preview-evidence".to_string());
    let output = Path::new(&output);
    fs::create_dir_all(output)?;

    let mut summaries = Vec::new();
    for garment in ["bodice", "skirt"] {
        let source = fs::read_to_string(format!("data/patterns/{garment}.json"))?;
        let pattern: PatternDefinition = serde_json::from_str(&source)?;
        for profile in ["size12", "large24"] {
            let request = PreviewWorkRequest {
                pattern: pattern.clone(),
                evaluation: EvaluationOptions {
                    overrides: profile_measurements(garment, profile),
                    ..EvaluationOptions::default()
                },
                preview: Default::default(),
            };
            let request_json = serde_json::to_string(&request)?;
            let started = Instant::now();
            let response_json = perform_preview_work_json(&request_json)
                .map_err(|error| format!("{garment}/{profile} preview failed: {error}"))?;
            let native_elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            let response: PreviewWorkResponse = serde_json::from_str(&response_json)?;
            let stem = format!("{garment}-{profile}");
            let json_path = output.join(format!("{stem}.json"));
            let obj_path = output.join(format!("{stem}.obj"));
            let response_json_path = output.join(format!("{stem}-response.json"));
            write_text(
                &json_path,
                &serde_json::to_string_pretty(&response.preview)?,
            )?;
            write_text(&obj_path, &preview_to_obj(&response.preview))?;
            write_text(&response_json_path, &response_json)?;
            let triangle_count = response
                .preview
                .pieces
                .iter()
                .map(|piece| piece.mesh.triangles.len())
                .sum();
            summaries.push(CaseSummary {
                garment: garment.to_string(),
                profile: profile.to_string(),
                json: json_path.display().to_string(),
                obj: obj_path.display().to_string(),
                response_json: response_json_path.display().to_string(),
                response_bytes: response_json.len(),
                native_elapsed_ms,
                piece_count: response.preview.pieces.len(),
                triangle_count,
                seams: response
                    .preview
                    .topology
                    .mated_seams
                    .iter()
                    .map(|seam| SeamSummary {
                        kind: format!("{:?}", seam.kind),
                        side: format!("{:?}", seam.side),
                        mean_distance_mm: seam.mean_distance_mm,
                        max_distance_mm: seam.max_distance_mm,
                        correspondence_count: seam.correspondence.len(),
                    })
                    .collect(),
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
