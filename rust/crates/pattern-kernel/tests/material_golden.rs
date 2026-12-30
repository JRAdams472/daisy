//! Material golden fixture (#32 bullet 13): deterministic swatch metrics,
//! material settings, directional axis diagnostics, strain distributions,
//! and solver approximation disclosures for the preset families.
//!
//! Regenerate with: `DAISY_GOLDEN_UPDATE=1 cargo test -p pattern-kernel --test material_golden -- --include-ignored`
//! The fixture is synthetic measurement only; no commercial fabric data.

use pattern_kernel::material::*;
use pattern_kernel::swatch::*;
use serde_json::{json, Value};
use std::sync::OnceLock;

fn quantize(value: f64) -> f64 {
    format!("{value:.6}")
        .parse::<f64>()
        .expect("quantized finite f64")
}

fn golden_spec(angle: f64) -> SwatchSpec {
    SwatchSpec {
        length_mm: 150.0,
        width_mm: 75.0,
        spacing_mm: 15.0,
        grain_angle_deg: angle,
    }
}

fn golden_settings() -> SwatchRunSettings {
    SwatchRunSettings {
        iterations: 150,
        max_steps: 2500,
        ..SwatchRunSettings::default()
    }
}

struct PresetMetrics {
    tensile: Vec<(f64, TensileSwatchResult)>,
    bending: Vec<BendingSwatchResult>,
    settling: SettlingSwatchResult,
}

fn measure_preset(material: &FabricMaterial) -> PresetMetrics {
    let settings = golden_settings();
    let mut tensile = Vec::new();
    for angle in [0.0, 45.0, 90.0] {
        let result = run_tensile_swatch(material, &golden_spec(angle), &[4.0], &settings)
            .expect("golden tensile swatch");
        tensile.push((angle, result));
    }
    let bending = [0.0, 90.0]
        .iter()
        .map(|&angle| {
            run_bending_swatch(material, &golden_spec(angle), &settings).expect("golden bending")
        })
        .collect();
    let settling =
        run_settling_swatch(material, &golden_spec(0.0), &settings).expect("golden settling");
    PresetMetrics {
        tensile,
        bending,
        settling,
    }
}

fn preset_names() -> [&'static str; 4] {
    ["crispWoven", "fluidWoven", "heavyWoven", "stretchKnit"]
}

fn metrics_cache() -> &'static Vec<(String, FabricMaterial, PresetMetrics)> {
    static CACHE: OnceLock<Vec<(String, FabricMaterial, PresetMetrics)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        preset_names()
            .iter()
            .map(|name| {
                let material = preset_by_name(name).expect("preset resolves");
                let metrics = measure_preset(&material);
                (name.to_string(), material, metrics)
            })
            .collect()
    })
}

fn metrics_json(metrics: &PresetMetrics) -> Value {
    json!({
        "tensile": metrics.tensile.iter().map(|(angle, result)| {
            json!({
                "grainAngleDeg": angle,
                "axisDiagnostic": result.axis_diagnostic,
                "strainDistribution": {
                    "min": quantize(result.strain_distribution.min),
                    "mean": quantize(result.strain_distribution.mean),
                    "max": quantize(result.strain_distribution.max),
                },
                "converged": result.converged,
                "points": result.points.iter().map(|p| json!({
                    "forcePerWidthNPerM": quantize(p.force_per_width_n_per_m),
                    "measuredStrain": quantize(p.measured_strain),
                    "stepsToEquilibrium": p.steps_to_equilibrium,
                })).collect::<Vec<_>>(),
                "mappingError": result.mapping_error.iter().map(|m| json!({
                    "forcePerWidthNPerM": quantize(m.force_per_width_n_per_m),
                    "curveStrain": quantize(m.curve_strain),
                    "measuredStrain": quantize(m.measured_strain),
                    "absoluteError": quantize(m.absolute_error),
                })).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
        "bending": metrics.bending.iter().map(|b| json!({
            "grainAngleDeg": b.grain_angle_deg,
            "tipDeflectionMm": quantize(b.tip_deflection_mm),
            "converged": b.converged,
        })).collect::<Vec<_>>(),
        "settling": {
            "stepsToEquilibrium": metrics.settling.steps_to_equilibrium,
            "simulatedSeconds": quantize(metrics.settling.simulated_seconds),
            "converged": metrics.settling.converged,
        },
    })
}

fn generate_golden() -> Value {
    let cache = metrics_cache();
    json!({
        "fixtureVersion": 1,
        "issue": 32,
        "syntheticMeasurementsOnly": true,
        "regeneration": "DAISY_GOLDEN_UPDATE=1 cargo test -p pattern-kernel --test material_golden -- --include-ignored",
        "solverApproximations": {
            "stretchMapping": "multi-point force-elongation curves are secant-fitted to linear XPBD compliance over the documented working strain range (0..5%); mapping error is reported per force level",
            "shearRepresentation": "bias/shear is approximated through directional constraint interpolation; the mesh has no separate shear element",
            "bendingNormalization": "dimensionless bending numbers normalized by hinge inverse-mass gradient statistics; bending calibration is resolution-sensitive and evidence is measured at the fixture spacing",
            "strainLimiting": "rejected for the selected solver; see diagnostics strain_limiting_note",
            "iterations": 150,
            "timestepHz": 120.0,
        },
        "spec": {
            "lengthMm": 150.0,
            "widthMm": 75.0,
            "spacingMm": 15.0,
        },
        "gravityScales": [4.0],
        "toleranceStrain": 0.002,
        "toleranceDeflectionMm": 4.0,
        "presets": cache.iter().map(|(name, material, metrics)| {
            json!({
                "name": name,
                "material": serde_json::to_value(material).expect("material serializes"),
                "provenance": serde_json::to_value(preset_provenance(name)).expect("provenance serializes"),
                "metrics": metrics_json(metrics),
            })
        }).collect::<Vec<_>>(),
    })
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn material_swatch_golden() {
    let golden = generate_golden();
    let path = format!(
        "{}/../../../data/golden/material-swatch.json",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var("DAISY_GOLDEN_UPDATE").is_ok() {
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&golden).expect("golden serializes"),
        )
        .expect("golden writes");
        eprintln!("material golden regenerated at {path}");
        return;
    }
    let existing: Value = serde_json::from_str(
        &std::fs::read_to_string(&path)
            .expect("material golden exists; regenerate with DAISY_GOLDEN_UPDATE=1"),
    )
    .expect("golden parses");
    assert_eq!(existing["fixtureVersion"], 1);
    let tolerance_strain = existing["toleranceStrain"].as_f64().unwrap();
    let tolerance_deflection = existing["toleranceDeflectionMm"].as_f64().unwrap();

    assert_eq!(
        existing["presets"].as_array().unwrap().len(),
        golden["presets"].as_array().unwrap().len()
    );
    for (expected, actual) in existing["presets"]
        .as_array()
        .unwrap()
        .iter()
        .zip(golden["presets"].as_array().unwrap())
    {
        assert_eq!(expected["name"], actual["name"]);
        assert_eq!(
            expected["material"], actual["material"],
            "material settings for {} changed; regenerate deliberately",
            actual["name"]
        );
        assert_eq!(expected["provenance"], actual["provenance"]);
        for (et, at) in expected["metrics"]["tensile"]
            .as_array()
            .unwrap()
            .iter()
            .zip(actual["metrics"]["tensile"].as_array().unwrap())
        {
            for (ep, ap) in et["points"]
                .as_array()
                .unwrap()
                .iter()
                .zip(at["points"].as_array().unwrap())
            {
                let delta = (ep["measuredStrain"].as_f64().unwrap()
                    - ap["measuredStrain"].as_f64().unwrap())
                .abs();
                assert!(
                    delta <= tolerance_strain,
                    "{} tensile strain drifted by {delta} (tolerance {tolerance_strain})",
                    actual["name"]
                );
            }
        }
        for (et, at) in expected["metrics"]["tensile"]
            .as_array()
            .unwrap()
            .iter()
            .zip(actual["metrics"]["tensile"].as_array().unwrap())
        {
            let delta = (et["strainDistribution"]["mean"].as_f64().unwrap()
                - at["strainDistribution"]["mean"].as_f64().unwrap())
            .abs();
            assert!(
                delta <= tolerance_strain,
                "{} strain distribution mean drifted by {delta} (tolerance {tolerance_strain})",
                actual["name"]
            );
        }
        for (eb, ab) in expected["metrics"]["bending"]
            .as_array()
            .unwrap()
            .iter()
            .zip(actual["metrics"]["bending"].as_array().unwrap())
        {
            let delta = (eb["tipDeflectionMm"].as_f64().unwrap()
                - ab["tipDeflectionMm"].as_f64().unwrap())
            .abs();
            assert!(
                delta <= tolerance_deflection,
                "{} bending deflection drifted by {delta}mm",
                actual["name"]
            );
        }
        assert_eq!(
            expected["metrics"]["settling"]["stepsToEquilibrium"],
            actual["metrics"]["settling"]["stepsToEquilibrium"],
            "{} settling is deterministic",
            actual["name"]
        );
    }
}

#[test]
fn golden_includes_required_content() {
    let path = format!(
        "{}/../../../data/golden/material-swatch.json",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var("DAISY_GOLDEN_UPDATE").is_ok() || !std::path::Path::new(&path).exists() {
        return;
    }
    let existing: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).expect("golden parses");
    // Bullet 13 content requirements: material settings, swatch metrics,
    // axis diagnostics, strain distributions, solver approximations.
    assert!(existing["solverApproximations"]["stretchMapping"].is_string());
    assert!(existing["solverApproximations"]["shearRepresentation"].is_string());
    assert!(existing["solverApproximations"]["strainLimiting"].is_string());
    for preset in existing["presets"].as_array().unwrap() {
        assert!(
            preset["material"]["warp"]["points"]
                .as_array()
                .unwrap()
                .len()
                >= 2
        );
        let tensile = preset["metrics"]["tensile"].as_array().unwrap();
        assert_eq!(tensile.len(), 3, "three direction diagnostics");
        for direction in tensile {
            assert!(direction["points"].as_array().unwrap()[0]["measuredStrain"].is_f64());
            assert!(direction["mappingError"].as_array().unwrap()[0]["absoluteError"].is_f64());
            assert!(
                direction["axisDiagnostic"].as_str().unwrap_or("").len() > 10,
                "axis diagnostic recorded per direction"
            );
            let distribution = &direction["strainDistribution"];
            assert!(
                distribution["min"].is_f64()
                    && distribution["mean"].is_f64()
                    && distribution["max"].is_f64(),
                "spatial strain distribution recorded per direction"
            );
        }
    }
}
