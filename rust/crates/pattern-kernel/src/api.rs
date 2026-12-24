use crate::error::KernelResult;
use crate::evaluate::{evaluate_pattern, Evaluation, EvaluationOptions};
use crate::print::{collect_printable, pack_for_print, PageFormat, PrintableContent};
use crate::render::{render_pattern, RenderedPattern};
use pattern_schema::PatternDefinition;
use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelWorkRequest {
    pub pattern: PatternDefinition,
    #[serde(default)]
    pub evaluation: EvaluationOptions,
    #[serde(default)]
    pub print: Option<PrintWorkRequest>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrintWorkRequest {
    #[serde(default = "default_true")]
    pub include_seam_allowance: bool,
    #[serde(default)]
    pub format: Option<PageFormat>,
    #[serde(default = "default_true")]
    pub pack: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelPrintResult {
    pub content: PrintableContent,
    pub format: Option<PageFormat>,
    pub packed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KernelWorkResponse {
    pub evaluation: Evaluation,
    pub render: RenderedPattern,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print: Option<KernelPrintResult>,
}

pub fn perform_kernel_work(request: KernelWorkRequest) -> KernelResult<KernelWorkResponse> {
    let evaluation = evaluate_pattern(&request.pattern, &request.evaluation)?;
    let render = render_pattern(&request.pattern, &request.evaluation)?;
    let print = request.print.map(|print_request| {
        let content = collect_printable(
            &request.pattern,
            &render,
            print_request.include_seam_allowance,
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
        KernelPrintResult {
            content,
            format: print_request.format,
            packed,
        }
    });
    Ok(KernelWorkResponse {
        evaluation,
        render,
        print,
    })
}

pub fn perform_kernel_work_json(request_json: &str) -> Result<String, String> {
    let request = serde_json::from_str::<KernelWorkRequest>(request_json)
        .map_err(|error| format!("invalid kernel work request: {error}"))?;
    let response = perform_kernel_work(request).map_err(|error| error.to_string())?;
    serde_json::to_string(&response)
        .map_err(|error| format!("failed to serialize kernel work response: {error}"))
}

#[cfg(target_arch = "wasm32")]
pub mod wasm {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(js_name = performKernelWork)]
    pub fn perform_kernel_work_wasm(request_json: &str) -> Result<String, JsValue> {
        crate::api::perform_kernel_work_json(request_json)
            .map_err(|error| JsValue::from_str(&error))
    }

    #[wasm_bindgen(js_name = schemaVersion)]
    pub fn schema_version_wasm() -> u32 {
        crate::schema_version()
    }
}
