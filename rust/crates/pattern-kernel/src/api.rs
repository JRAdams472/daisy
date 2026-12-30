use crate::error::KernelResult;
use crate::evaluate::{evaluate_pattern, Evaluation, EvaluationOptions};
use crate::print::{
    a0_orientation, collect_printable, compute_tiles, pack_for_print, page_spec, A0Orientation,
    PageFormat, PageSpec, PrintableContent, Tile, A0_MARGIN_MM, DEFAULT_MARGIN_MM,
    DEFAULT_OVERLAP_MM,
};
use crate::render::{render_expanded_pattern, RenderedPattern};
use crate::wrap::{wrap_garment, GarmentPreview, PreviewOptions};
use pattern_schema::PatternDefinition;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const MAX_KERNEL_WORK_JSON_BYTES: usize = 4 * 1024 * 1024;

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KernelWorkRequest {
    pub pattern: PatternDefinition,
    #[serde(default)]
    pub evaluation: EvaluationOptions,
    #[serde(default)]
    pub print: Option<PrintWorkRequest>,
}

#[derive(Clone, Debug, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrintWorkRequest {
    #[serde(default = "default_true")]
    pub include_seam_allowance: bool,
    #[serde(default)]
    pub format: Option<PageFormat>,
    #[serde(default = "default_true")]
    pub pack: bool,
    #[serde(default)]
    pub print_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KernelPrintResult {
    pub content: PrintableContent,
    pub format: Option<PageFormat>,
    pub packed: bool,
    pub page: Option<PageSpec>,
    pub orientation: Option<A0Orientation>,
    pub tiles: Vec<Tile>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct KernelWorkResponse {
    pub evaluation: Evaluation,
    pub render: RenderedPattern,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print: Option<KernelPrintResult>,
}

pub fn perform_kernel_work(request: KernelWorkRequest) -> KernelResult<KernelWorkResponse> {
    let expanded = crate::ops::expand_pattern_ops(&request.pattern, &request.evaluation)?;
    let evaluation = evaluate_pattern(&expanded, &request.evaluation)?;
    let render = render_expanded_pattern(&expanded, &request.evaluation)?;
    let print = request
        .print
        .map(|print_request| -> KernelResult<KernelPrintResult> {
            let content = collect_printable(
                &expanded,
                &render,
                print_request.include_seam_allowance,
                print_request.print_date.as_deref(),
            );
            let mut packed = false;
            let content = if print_request.pack {
                if let Some(format) = print_request.format {
                    if let Some(packed_content) = pack_for_print(&content, format) {
                        packed = true;
                        packed_content
                    } else {
                        content
                    }
                } else {
                    content
                }
            } else {
                content
            };
            let page = print_request.format.map(page_spec);
            let orientation = if print_request.format == Some(PageFormat::A0) {
                a0_orientation(content.bounds_mm, A0_MARGIN_MM)
            } else {
                None
            };
            let tiles = if matches!(
                print_request.format,
                Some(PageFormat::A4 | PageFormat::Letter)
            ) {
                compute_tiles(
                    content.bounds_mm,
                    page.expect("tiled formats have a page spec"),
                    DEFAULT_MARGIN_MM,
                    DEFAULT_OVERLAP_MM,
                )?
            } else {
                Vec::new()
            };
            Ok(KernelPrintResult {
                content,
                format: print_request.format,
                packed,
                page,
                orientation,
                tiles,
            })
        })
        .transpose()?;
    Ok(KernelWorkResponse {
        evaluation,
        render,
        print,
    })
}

pub fn perform_kernel_work_json(request_json: &str) -> Result<String, String> {
    if request_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "kernel work request is too large ({} bytes; maximum {} bytes)",
            request_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    let request = serde_json::from_str::<KernelWorkRequest>(request_json)
        .map_err(|error| format!("invalid kernel work request: {error}"))?;
    let response = perform_kernel_work(request).map_err(|error| error.to_string())?;
    serde_json::to_string(&response)
        .map_err(|error| format!("failed to serialize kernel work response: {error}"))
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewWorkRequest {
    pub pattern: PatternDefinition,
    #[serde(default)]
    pub evaluation: EvaluationOptions,
    #[serde(default)]
    pub preview: PreviewOptions,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PreviewWorkResponse {
    pub evaluation: Evaluation,
    pub preview: GarmentPreview,
}

pub fn perform_preview_work(request: PreviewWorkRequest) -> KernelResult<PreviewWorkResponse> {
    let expanded = crate::ops::expand_pattern_ops(&request.pattern, &request.evaluation)?;
    let evaluation = evaluate_pattern(&expanded, &request.evaluation)?;
    let assembly = crate::assemble::assemble_garment(&expanded, &evaluation)?;
    let form = crate::form::dress_form_from_measurements(&evaluation.parameters)?;
    let preview = wrap_garment(&assembly, &form, request.preview)?;
    Ok(PreviewWorkResponse {
        evaluation,
        preview,
    })
}

pub fn perform_preview_work_json(request_json: &str) -> Result<String, String> {
    if request_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "preview work request is too large ({} bytes; maximum {} bytes)",
            request_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    let request = serde_json::from_str::<PreviewWorkRequest>(request_json)
        .map_err(|error| format!("invalid preview work request: {error}"))?;
    let response = perform_preview_work(request).map_err(|error| error.to_string())?;
    let response_json = serde_json::to_string(&response)
        .map_err(|error| format!("failed to serialize preview work response: {error}"))?;
    if response_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "preview work response is too large ({} bytes; maximum {} bytes)",
            response_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    Ok(response_json)
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothWorkRequest {
    pub pattern: PatternDefinition,
    #[serde(default)]
    pub evaluation: EvaluationOptions,
    #[serde(default)]
    pub cloth: crate::cloth::ClothMeshOptions,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ClothWorkResponse {
    pub evaluation: Evaluation,
    pub artifact: crate::cloth::GarmentClothArtifact,
    pub diagnostics: crate::cloth::ClothDiagnostics,
}

pub fn perform_cloth_work(request: ClothWorkRequest) -> KernelResult<ClothWorkResponse> {
    let expanded = crate::ops::expand_pattern_ops(&request.pattern, &request.evaluation)?;
    let evaluation = evaluate_pattern(&expanded, &request.evaluation)?;
    let form = crate::form::dress_form_from_measurements(&evaluation.parameters)?;
    let result =
        crate::cloth::generate_cloth_garment(&expanded, &evaluation, &form, request.cloth)?;
    let artifact_json_bytes = serde_json::to_string(&result.artifact)
        .map_err(|error| {
            crate::error::KernelError::evaluation(format!(
                "failed to serialize cloth artifact: {error}"
            ))
        })?
        .len();
    let mut diagnostics = result.diagnostics;
    diagnostics.artifact_json_bytes = artifact_json_bytes;
    Ok(ClothWorkResponse {
        evaluation,
        artifact: result.artifact,
        diagnostics,
    })
}

pub fn perform_cloth_work_json(request_json: &str) -> Result<String, String> {
    if request_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "cloth work request is too large ({} bytes; maximum {} bytes)",
            request_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    let request = serde_json::from_str::<ClothWorkRequest>(request_json)
        .map_err(|error| format!("invalid cloth work request: {error}"))?;
    let response = perform_cloth_work(request).map_err(|error| error.to_string())?;
    let response_json = serde_json::to_string(&response)
        .map_err(|error| format!("failed to serialize cloth work response: {error}"))?;
    if response_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "cloth work response is too large ({} bytes; maximum {} bytes)",
            response_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    Ok(response_json)
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeWorkRequest {
    pub pattern: PatternDefinition,
    #[serde(default)]
    pub evaluation: EvaluationOptions,
    #[serde(default)]
    pub cloth: crate::cloth::ClothMeshOptions,
    #[serde(default)]
    pub drape: crate::drape::DrapeOptions,
    /// Caller-provided job state for resume; omit for a deterministic fresh run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<crate::drape::DrapeJobState>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeWorkResponse {
    pub evaluation: Evaluation,
    pub artifact: crate::drape::GarmentDrapeArtifact,
    pub state: crate::drape::DrapeJobState,
    pub status: crate::drape::DrapeJobStatus,
    pub diagnostics: crate::drape::DrapeDiagnostics,
}

pub fn perform_drape_work(request: DrapeWorkRequest) -> KernelResult<DrapeWorkResponse> {
    let pattern_json = serde_json::to_string(&request.pattern).map_err(|error| {
        crate::error::KernelError::evaluation(format!(
            "failed to serialize drape pattern for cache identity: {error}"
        ))
    })?;
    let evaluation_json = serde_json::to_string(&request.evaluation).map_err(|error| {
        crate::error::KernelError::evaluation(format!(
            "failed to serialize drape evaluation options for cache identity: {error}"
        ))
    })?;
    let cloth_json = serde_json::to_string(&request.cloth).map_err(|error| {
        crate::error::KernelError::evaluation(format!(
            "failed to serialize cloth options for cache identity: {error}"
        ))
    })?;
    let drape_json = serde_json::to_string(&request.drape).map_err(|error| {
        crate::error::KernelError::evaluation(format!(
            "failed to serialize drape options for cache identity: {error}"
        ))
    })?;
    let cache_key =
        crate::drape::drape_cache_key(&pattern_json, &evaluation_json, &cloth_json, &drape_json);

    let expanded = crate::ops::expand_pattern_ops(&request.pattern, &request.evaluation)?;
    let evaluation = evaluate_pattern(&expanded, &request.evaluation)?;
    let form = crate::form::dress_form_from_measurements(&evaluation.parameters)?;
    let assembly = crate::assemble::assemble_garment(&expanded, &evaluation)?;
    let cloth_result =
        crate::cloth::generate_cloth_garment(&expanded, &evaluation, &form, request.cloth)?;
    let output = crate::drape::advance_drape(
        &assembly,
        &form,
        &cloth_result.artifact,
        &cache_key,
        request.drape.fabric,
        request.drape.solver,
        request.resume.as_ref(),
    )?;
    Ok(DrapeWorkResponse {
        evaluation,
        artifact: output.artifact,
        state: output.state,
        status: output.status,
        diagnostics: output.diagnostics,
    })
}

/// Swatch harness request: one material (or preset name) plus the strip
/// specification and gravity levels. Used for native/wasm32 parity evidence
/// and for material calibration review (#32).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SwatchWorkRequest {
    pub material: Option<crate::material::FabricMaterial>,
    pub material_preset: Option<String>,
    pub spec: crate::swatch::SwatchSpec,
    pub gravity_scales: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SwatchWorkResponse {
    pub tensile: crate::swatch::TensileSwatchResult,
    pub bending: crate::swatch::BendingSwatchResult,
    pub settling: crate::swatch::SettlingSwatchResult,
}

pub fn perform_swatch_work(request: SwatchWorkRequest) -> KernelResult<SwatchWorkResponse> {
    let material = if let Some(material) = &request.material {
        material.clone()
    } else if let Some(name) = &request.material_preset {
        crate::material::preset_by_name(name).ok_or_else(|| {
            crate::error::KernelError::validation(format!(
                "Unknown fabric material preset \"{name}\""
            ))
        })?
    } else {
        return Err(crate::error::KernelError::validation(
            "Swatch work requires a material or a material preset name",
        ));
    };
    material.validate()?;
    let settings = crate::swatch::SwatchRunSettings::default();
    let tensile = crate::swatch::run_tensile_swatch(
        &material,
        &request.spec,
        &request.gravity_scales,
        &settings,
    )?;
    let bending = crate::swatch::run_bending_swatch(&material, &request.spec, &settings)?;
    let settling = crate::swatch::run_settling_swatch(&material, &request.spec, &settings)?;
    Ok(SwatchWorkResponse {
        tensile,
        bending,
        settling,
    })
}

pub fn perform_swatch_work_json(request_json: &str) -> Result<String, String> {
    if request_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "swatch work request is too large ({} bytes; maximum {} bytes)",
            request_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    let request = serde_json::from_str::<SwatchWorkRequest>(request_json)
        .map_err(|error| format!("invalid swatch work request: {error}"))?;
    let response = perform_swatch_work(request).map_err(|error| error.to_string())?;
    serde_json::to_string(&response)
        .map_err(|error| format!("failed to serialize swatch work response: {error}"))
}

pub fn perform_drape_work_json(request_json: &str) -> Result<String, String> {
    if request_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "drape work request is too large ({} bytes; maximum {} bytes)",
            request_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    let request = serde_json::from_str::<DrapeWorkRequest>(request_json)
        .map_err(|error| format!("invalid drape work request: {error}"))?;
    let response = perform_drape_work(request).map_err(|error| error.to_string())?;
    let response_json = serde_json::to_string(&response)
        .map_err(|error| format!("failed to serialize drape work response: {error}"))?;
    if response_json.len() > MAX_KERNEL_WORK_JSON_BYTES {
        return Err(format!(
            "drape work response is too large ({} bytes; maximum {} bytes)",
            response_json.len(),
            MAX_KERNEL_WORK_JSON_BYTES
        ));
    }
    Ok(response_json)
}

#[cfg(target_arch = "wasm32")]
pub mod wasm {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(js_name = performKernelWork)]
    pub fn perform_kernel_work_wasm(request_json: &str) -> Result<String, JsValue> {
        crate::api::perform_kernel_work_json(request_json)
            .map_err(|error| JsValue::from_str(&error))
    }

    #[wasm_bindgen(js_name = performPreviewWork)]
    pub fn perform_preview_work_wasm(request_json: &str) -> Result<String, JsValue> {
        crate::api::perform_preview_work_json(request_json)
            .map_err(|error| JsValue::from_str(&error))
    }

    #[wasm_bindgen(js_name = performClothWork)]
    pub fn perform_cloth_work_wasm(request_json: &str) -> Result<String, JsValue> {
        crate::api::perform_cloth_work_json(request_json).map_err(|error| JsValue::from_str(&error))
    }

    #[wasm_bindgen(js_name = performSwatchWork)]
    pub fn perform_swatch_work_wasm(request_json: &str) -> Result<String, JsValue> {
        crate::api::perform_swatch_work_json(request_json)
            .map_err(|error| JsValue::from_str(&error))
    }

    #[wasm_bindgen(js_name = performDrapeWork)]
    pub fn perform_drape_work_wasm(request_json: &str) -> Result<String, JsValue> {
        crate::api::perform_drape_work_json(request_json).map_err(|error| JsValue::from_str(&error))
    }

    #[wasm_bindgen(js_name = schemaVersion)]
    pub fn schema_version_wasm() -> u32 {
        crate::schema_version()
    }

    #[wasm_bindgen(js_name = measurementRegistry)]
    pub fn measurement_registry_wasm() -> Result<String, JsValue> {
        let registry = crate::registry::try_measurement_registry()
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        serde_json::to_string(registry).map_err(|error| JsValue::from_str(&error.to_string()))
    }

    #[wasm_bindgen(js_name = sizeChart)]
    pub fn size_chart_wasm() -> Result<String, JsValue> {
        let chart = crate::sizechart::try_size_chart()
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        serde_json::to_string(chart).map_err(|error| JsValue::from_str(&error.to_string()))
    }

    #[wasm_bindgen(js_name = importMeasurements)]
    pub fn import_measurements_wasm(xml: &str) -> Result<String, JsValue> {
        let result = crate::measurement_import::import_measurements(xml)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        serde_json::to_string(&result).map_err(|error| JsValue::from_str(&error.to_string()))
    }

    #[wasm_bindgen(js_name = validateMeasurementValues)]
    pub fn validate_measurement_values_wasm(values_json: &str) -> Result<String, JsValue> {
        let values: std::collections::BTreeMap<String, f64> = serde_json::from_str(values_json)
            .map_err(|error| {
                JsValue::from_str(&format!(
                    "measurement values must be a JSON object of numbers: {error}"
                ))
            })?;
        let registry = crate::registry::try_measurement_registry()
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        serde_json::to_string(&registry.validate_values(&values))
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }
}
