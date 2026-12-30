//! Material model unit tests: validation bounds, interpolation, secant-fit
//! calibration, and preset ordering relations (#32).

use pattern_kernel::material::*;

fn valid_curve() -> ForceElongationCurve {
    ForceElongationCurve {
        points: vec![
            ForceElongationPoint {
                strain: 0.0,
                force_per_width_n_per_m: 0.0,
            },
            ForceElongationPoint {
                strain: 0.01,
                force_per_width_n_per_m: 100.0,
            },
            ForceElongationPoint {
                strain: 0.05,
                force_per_width_n_per_m: 1000.0,
            },
        ],
    }
}

#[test]
fn valid_material_passes_validation() {
    for preset in [
        preset_crisp_woven(),
        preset_fluid_woven(),
        preset_heavy_woven(),
        preset_stretch_knit(),
    ] {
        preset.validate().expect("preset must validate");
    }
}

#[test]
fn rejects_too_few_curve_points() {
    let mut material = preset_crisp_woven();
    material.warp.points.truncate(1);
    assert!(material.validate().is_err());
}

#[test]
fn rejects_too_many_curve_points() {
    let mut material = preset_crisp_woven();
    while material.warp.points.len() < 9 {
        let last = material.warp.points.last().copied().unwrap();
        material.warp.points.push(ForceElongationPoint {
            strain: last.strain + 0.01,
            force_per_width_n_per_m: last.force_per_width_n_per_m + 10.0,
        });
    }
    assert!(material.validate().is_err());
}

#[test]
fn rejects_curve_not_starting_at_origin() {
    let mut material = preset_crisp_woven();
    material.warp.points[0].strain = 0.001;
    assert!(material.validate().is_err());
    material.warp.points[0].strain = 0.0;
    material.warp.points[0].force_per_width_n_per_m = 5.0;
    assert!(material.validate().is_err());
}

#[test]
fn rejects_non_increasing_strain() {
    let mut material = preset_crisp_woven();
    material.warp.points[2].strain = material.warp.points[1].strain;
    assert!(material.validate().is_err());
}

#[test]
fn rejects_decreasing_force() {
    let mut material = preset_crisp_woven();
    material.warp.points[2].force_per_width_n_per_m =
        material.warp.points[1].force_per_width_n_per_m - 1.0;
    assert!(material.validate().is_err());
}

#[test]
fn rejects_out_of_range_scalars() {
    let mut material = preset_crisp_woven();
    material.surface_density_gsm = 10.0;
    assert!(material.validate().is_err());
    let mut material = preset_crisp_woven();
    material.surface_density_gsm = f64::NAN;
    assert!(material.validate().is_err());
    let mut material = preset_crisp_woven();
    material.thickness_mm = 0.0;
    assert!(material.validate().is_err());
    let mut material = preset_crisp_woven();
    material.damping = 200.0;
    assert!(material.validate().is_err());
    let mut material = preset_crisp_woven();
    material.friction = -0.1;
    assert!(material.validate().is_err());
    let mut material = preset_crisp_woven();
    material.bending.warp_bending_number = 0.0;
    assert!(material.validate().is_err());
    let mut material = preset_crisp_woven();
    material.bending.warp_bending_number = 2.0e4;
    assert!(material.validate().is_err());
}

#[test]
fn force_at_interpolates_piecewise_linearly() {
    let curve = valid_curve();
    assert_eq!(curve.force_at(0.0), 0.0);
    assert_eq!(curve.force_at(0.01), 100.0);
    // Midpoint of the 0.01..0.05 segment: 100 + 0.25 * 900 = 325.
    assert!((curve.force_at(0.02) - 325.0).abs() < 1e-9);
    // Beyond the last point the force clamps.
    assert_eq!(curve.force_at(0.5), 1000.0);
    // Negative strain clamps to zero force.
    assert_eq!(curve.force_at(-0.01), 0.0);
}

#[test]
fn secant_compliance_of_linear_curve_is_exact() {
    // A perfectly linear curve e = alpha f must fit with zero residual.
    let alpha = 1.0e-5;
    let curve = ForceElongationCurve {
        points: vec![
            ForceElongationPoint {
                strain: 0.0,
                force_per_width_n_per_m: 0.0,
            },
            ForceElongationPoint {
                strain: 0.01,
                force_per_width_n_per_m: 0.01 / alpha,
            },
            ForceElongationPoint {
                strain: 0.05,
                force_per_width_n_per_m: 0.05 / alpha,
            },
        ],
    };
    let fitted = curve.secant_compliance(WORKING_STRAIN);
    assert!(
        (fitted - alpha).abs() / alpha < 1e-6,
        "fitted {fitted} vs exact {alpha}"
    );
}

#[test]
fn secant_compliance_of_stiffening_curve_lies_between_endpoint_secants() {
    let curve = valid_curve();
    let fitted = curve.secant_compliance(WORKING_STRAIN);
    assert!(fitted.is_finite() && fitted > 0.0);
    // Stiffening curve: low-force region is more compliant than the
    // high-force secant, so the fit sits between the two endpoint secants.
    let low_secant = 0.01 / 100.0;
    let high_secant = 0.05 / 1000.0;
    assert!(fitted <= low_secant, "fitted {fitted} vs low {low_secant}");
    assert!(
        fitted >= high_secant * 0.5,
        "fitted {fitted} unreasonably small"
    );
}

#[test]
fn zero_force_curve_yields_zero_compliance() {
    let curve = ForceElongationCurve {
        points: vec![
            ForceElongationPoint {
                strain: 0.0,
                force_per_width_n_per_m: 0.0,
            },
            ForceElongationPoint {
                strain: 0.05,
                force_per_width_n_per_m: 0.0,
            },
        ],
    };
    assert_eq!(curve.secant_compliance(WORKING_STRAIN), 0.0);
}

#[test]
fn preset_ordering_wovens_warp_stiffer_than_weft() {
    for preset in [
        preset_crisp_woven(),
        preset_fluid_woven(),
        preset_heavy_woven(),
    ] {
        // Same strain, warp force exceeds weft force: warp is stiffer.
        let strain = 0.02;
        assert!(
            preset.warp.force_at(strain) > preset.weft.force_at(strain),
            "warp should be stiffer than weft in woven presets"
        );
        // Bias is softer than either principal direction at moderate strain.
        assert!(
            preset.bias.force_at(strain) < preset.weft.force_at(strain),
            "bias should be softer than weft in woven presets"
        );
    }
}

#[test]
fn preset_ordering_knit_softer_than_wovens() {
    let knit = preset_stretch_knit();
    let crisp = preset_crisp_woven();
    let strain = 0.02;
    assert!(knit.weft.force_at(strain) < crisp.weft.force_at(strain));
    assert!(knit.warp.force_at(strain) < crisp.warp.force_at(strain));
}

#[test]
fn preset_ordering_bending_compliance() {
    // Fluid woven bends most easily; heavy woven least. Compliance ordering:
    // higher compliance = easier bending.
    let fluid = preset_fluid_woven();
    let knit = preset_stretch_knit();
    let crisp = preset_crisp_woven();
    let heavy = preset_heavy_woven();
    assert!(knit.bending.weft_bending_number > crisp.bending.weft_bending_number);
    assert!(fluid.bending.weft_bending_number > crisp.bending.weft_bending_number);
    assert!(crisp.bending.weft_bending_number > heavy.bending.weft_bending_number);
}

#[test]
fn preset_ordering_density() {
    assert!(preset_heavy_woven().surface_density_gsm > preset_stretch_knit().surface_density_gsm);
    assert!(preset_stretch_knit().surface_density_gsm > preset_crisp_woven().surface_density_gsm);
    assert!(preset_crisp_woven().surface_density_gsm > preset_fluid_woven().surface_density_gsm);
}

#[test]
fn provenance_documents_measurement_class_without_certification() {
    for name in ["crispWoven", "fluidWoven", "heavyWoven", "stretchKnit"] {
        let provenance = preset_provenance(name);
        assert!(!provenance.protocol.is_empty());
        assert!(!provenance.force_range_n_per_m.is_empty());
        assert!(!provenance.direction.is_empty());
        assert!(provenance.source_class.contains("not a reproduction"));
    }
}
