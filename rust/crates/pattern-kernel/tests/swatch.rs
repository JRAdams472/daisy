//! Swatch harness fixture tests (#32): directional tensile distinction,
//! bias distinction, directional bending distinction, damping/settling,
//! mass conservation, and negative validation cases.

use pattern_kernel::material::*;
use pattern_kernel::swatch::*;

fn settings() -> SwatchRunSettings {
    SwatchRunSettings::default()
}

fn tensile_spec(angle: f64) -> SwatchSpec {
    SwatchSpec {
        grain_angle_deg: angle,
        ..Default::default()
    }
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn tensile_response_is_multi_point_and_monotonic() {
    let result = run_tensile_swatch(
        &preset_crisp_woven(),
        &tensile_spec(0.0),
        &[1.0, 2.0, 4.0, 8.0],
        &settings(),
    )
    .expect("tensile swatch");
    assert_eq!(result.points.len(), 4, "multi-point response curve");
    assert!(result.converged, "swatch should reach equilibrium");
    for pair in result.points.windows(2) {
        assert!(
            pair[1].measured_strain > pair[0].measured_strain,
            "strain increases with load: {} vs {}",
            pair[0].measured_strain,
            pair[1].measured_strain
        );
    }
    // Mapping error is reported at every force level.
    assert_eq!(result.mapping_error.len(), 4);
    for point in &result.mapping_error {
        assert!(point.absolute_error.is_finite());
    }
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn directional_stretch_is_measurably_distinct() {
    // The knit configures strongly distinct directions (weft compliance
    // roughly 6x warp), so the solver response must differ measurably.
    let warp = run_tensile_swatch(
        &preset_stretch_knit(),
        &tensile_spec(0.0),
        &[8.0],
        &settings(),
    )
    .expect("warp swatch");
    let weft = run_tensile_swatch(
        &preset_stretch_knit(),
        &tensile_spec(90.0),
        &[8.0],
        &settings(),
    )
    .expect("weft swatch");
    let warp_strain = warp.points[0].measured_strain;
    let weft_strain = weft.points[0].measured_strain;
    assert!(
        weft_strain > warp_strain * 1.05,
        "weft ({weft_strain}) should measurably exceed warp ({warp_strain}) in the knit"
    );
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn bias_is_measurably_distinct_from_warp_and_weft() {
    let knit = preset_stretch_knit();
    let warp = run_tensile_swatch(&knit, &tensile_spec(0.0), &[8.0], &settings()).unwrap();
    let weft = run_tensile_swatch(&knit, &tensile_spec(90.0), &[8.0], &settings()).unwrap();
    let bias = run_tensile_swatch(&knit, &tensile_spec(45.0), &[8.0], &settings()).unwrap();
    let w = warp.points[0].measured_strain;
    let f = weft.points[0].measured_strain;
    let b = bias.points[0].measured_strain;
    // The knit bias curve is the softest direction; the bias response must
    // sit measurably outside the warp response at minimum.
    assert!(
        b > w * 1.03,
        "bias ({b}) should be measurably softer than warp ({w})"
    );
    assert!(
        (b - f).abs() / f > 0.01,
        "bias ({b}) should be measurably distinct from weft ({f})"
    );
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn directional_bending_is_measurably_distinct() {
    // A synthetic material with strongly split directional bending numbers
    // must show direction-dependent cantilever deflection.
    let mut material = preset_crisp_woven();
    material.bending.warp_bending_number = 0.01;
    material.bending.weft_bending_number = 0.3;
    let zero = run_bending_swatch(&material, &tensile_spec(0.0), &settings()).unwrap();
    let ninety = run_bending_swatch(&material, &tensile_spec(90.0), &settings()).unwrap();
    assert!(
        (zero.tip_deflection_mm - ninety.tip_deflection_mm).abs()
            / zero.tip_deflection_mm.max(ninety.tip_deflection_mm)
            > 0.1,
        "directional bending should differ measurably: {:.2} vs {:.2} mm",
        zero.tip_deflection_mm,
        ninety.tip_deflection_mm
    );
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn bending_presets_are_ordered_in_response() {
    let heavy = run_bending_swatch(&preset_heavy_woven(), &tensile_spec(0.0), &settings()).unwrap();
    let crisp = run_bending_swatch(&preset_crisp_woven(), &tensile_spec(0.0), &settings()).unwrap();
    let fluid = run_bending_swatch(&preset_fluid_woven(), &tensile_spec(0.0), &settings()).unwrap();
    let knit = run_bending_swatch(&preset_stretch_knit(), &tensile_spec(0.0), &settings()).unwrap();
    assert!(
        heavy.tip_deflection_mm < crisp.tip_deflection_mm,
        "heavy ({:.2}) firmer than crisp ({:.2})",
        heavy.tip_deflection_mm,
        crisp.tip_deflection_mm
    );
    assert!(
        crisp.tip_deflection_mm < fluid.tip_deflection_mm,
        "crisp ({:.2}) firmer than fluid ({:.2})",
        crisp.tip_deflection_mm,
        fluid.tip_deflection_mm
    );
    assert!(
        fluid.tip_deflection_mm <= knit.tip_deflection_mm + 1.0,
        "fluid ({:.2}) at most as soft as knit ({:.2})",
        fluid.tip_deflection_mm,
        knit.tip_deflection_mm
    );
}

#[test]
#[ignore = "long solver validation: runs in nightly CI and locally with --include-ignored (#62)"]
fn settling_is_deterministic() {
    let a = run_settling_swatch(&preset_crisp_woven(), &tensile_spec(0.0), &settings()).unwrap();
    let b = run_settling_swatch(&preset_crisp_woven(), &tensile_spec(0.0), &settings()).unwrap();
    assert_eq!(a.steps_to_equilibrium, b.steps_to_equilibrium);
    assert!(a.converged);
    assert!(a.simulated_seconds > 0.0);
    assert!(a.final_max_velocity_mm_per_s < 1.0);
}

#[test]
fn mass_is_resolution_independent() {
    let material = preset_crisp_woven();
    let coarse = swatch_total_mass_kg(
        &material,
        &SwatchSpec {
            spacing_mm: 25.0,
            ..Default::default()
        },
    )
    .unwrap();
    let mid = swatch_total_mass_kg(
        &material,
        &SwatchSpec {
            spacing_mm: 12.5,
            ..Default::default()
        },
    )
    .unwrap();
    let fine = swatch_total_mass_kg(
        &material,
        &SwatchSpec {
            spacing_mm: 6.25,
            ..Default::default()
        },
    )
    .unwrap();
    let reference = material.surface_density_gsm * 0.001 * (0.2 * 0.1);
    for (name, mass) in [("coarse", coarse), ("mid", mid), ("fine", fine)] {
        assert!(
            (mass - reference).abs() / reference < 0.02,
            "{name} mass {mass} within 2% of sheet reference {reference}"
        );
    }
}

#[test]
fn negative_invalid_spec_fails_validation() {
    let material = preset_crisp_woven();
    for spec in [
        SwatchSpec {
            length_mm: 10.0,
            ..Default::default()
        },
        SwatchSpec {
            width_mm: 1000.0,
            ..Default::default()
        },
        SwatchSpec {
            spacing_mm: 0.0,
            ..Default::default()
        },
        SwatchSpec {
            spacing_mm: 100.0,
            ..Default::default()
        },
        SwatchSpec {
            grain_angle_deg: f64::NAN,
            ..Default::default()
        },
    ] {
        assert!(run_settling_swatch(&material, &spec, &settings()).is_err());
    }
}

#[test]
fn negative_invalid_gravity_scales_fail_validation() {
    let material = preset_crisp_woven();
    assert!(run_tensile_swatch(&material, &tensile_spec(0.0), &[], &settings()).is_err());
    assert!(run_tensile_swatch(&material, &tensile_spec(0.0), &[f64::NAN], &settings()).is_err());
    assert!(run_tensile_swatch(&material, &tensile_spec(0.0), &[-1.0], &settings()).is_err());
    assert!(run_tensile_swatch(&material, &tensile_spec(0.0), &[1.0; 13], &settings()).is_err());
}

#[test]
fn negative_invalid_material_fails_validation() {
    let mut material = preset_crisp_woven();
    material.surface_density_gsm = 0.0;
    assert!(run_settling_swatch(&material, &tensile_spec(0.0), &settings()).is_err());
}
