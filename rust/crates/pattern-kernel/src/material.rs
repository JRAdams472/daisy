//! Kernel-owned fabric material model (N12).
//!
//! The model is bounded validated **data**: multi-point force-elongation
//! curves per fabric direction, directional bending behavior, damping,
//! friction, surface density, and thickness. It is deliberately independent
//! of any solver. The curve-to-solver mapping is a documented calibration
//! problem solved once at mesh construction; the swatch harness in
//! `swatch.rs` demonstrates the mapping error across the working strain
//! range.
//!
//! Validation target honesty (#32 bullet 9a): peer-reviewed validation of
//! industry-leading commercial garment simulation reports roughly 6% average
//! agreement (8% standard deviation) between simulated and physically
//! measured garment deformation in dynamic tests. Daisy does not claim
//! better agreement than this class of result without its own validation
//! evidence, and dynamic wear-zone behavior is explicitly a different regime
//! from the static drape this model serves. Preset families are qualitative
//! ordering references within measurement-tradition classes, never certified
//! reproductions of commercial fabrics.
//!
//! Units: force-elongation curves express force per unit fabric width in
//! newtons per metre (the standard tensile-test reporting unit) against
//! dimensionless engineering strain. Surface density is grams per square
//! metre at the user level. Compliance values are solver-behavioral XPBD
//! parameters in metres per newton and are documented as such; they are not
//! calibrated continuum moduli.

use crate::error::{KernelError, KernelResult};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// One point on a force-elongation curve: dimensionless engineering strain
/// and the force per unit fabric width in newtons per metre at that strain.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ForceElongationPoint {
    pub strain: f64,
    pub force_per_width_n_per_m: f64,
}

/// Bounded multi-point force-elongation relationship for one fabric
/// direction. Points are piecewise-linearly interpolated. The first point
/// must sit at zero strain and zero force; strain is strictly increasing;
/// force is non-decreasing (textile tensile response is monotonic over the
/// working range). Two to eight points bound both expressiveness and cost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ForceElongationCurve {
    pub points: Vec<ForceElongationPoint>,
}

impl ForceElongationCurve {
    pub fn validate(&self, direction: &str) -> KernelResult<()> {
        if !(2..=8).contains(&self.points.len()) {
            return Err(KernelError::validation(format!(
                "Fabric {direction} curve requires 2..=8 points, found {}",
                self.points.len()
            )));
        }
        let first = self.points[0];
        if first.strain != 0.0 || first.force_per_width_n_per_m != 0.0 {
            return Err(KernelError::validation(format!(
                "Fabric {direction} curve must start at zero strain and zero force"
            )));
        }
        let mut previous_strain = first.strain;
        let mut previous_force = first.force_per_width_n_per_m;
        for point in &self.points[1..] {
            if !point.strain.is_finite() || !(0.0..=0.5).contains(&point.strain) {
                return Err(KernelError::validation(format!(
                    "Fabric {direction} curve strain requires a finite value in 0..=0.5"
                )));
            }
            if !point.force_per_width_n_per_m.is_finite()
                || !(0.0..=5000.0).contains(&point.force_per_width_n_per_m)
            {
                return Err(KernelError::validation(format!(
                    "Fabric {direction} curve force requires a finite value in 0..=5000 N/m"
                )));
            }
            if point.strain <= previous_strain {
                return Err(KernelError::validation(format!(
                    "Fabric {direction} curve strain must be strictly increasing"
                )));
            }
            if point.force_per_width_n_per_m < previous_force {
                return Err(KernelError::validation(format!(
                    "Fabric {direction} curve force must be non-decreasing"
                )));
            }
            previous_strain = point.strain;
            previous_force = point.force_per_width_n_per_m;
        }
        // A curve with zero terminal force describes fabric offering no
        // tensile resistance at any strain; that is non-physical for drape
        // and inverts the compliance fit, so it is rejected here.
        if self
            .points
            .last()
            .map(|p| p.force_per_width_n_per_m)
            .unwrap_or(0.0)
            <= 0.0
        {
            return Err(KernelError::validation(format!(
                "Fabric {direction} curve requires positive terminal force"
            )));
        }
        Ok(())
    }

    /// Piecewise-linear interpolated force per width at `strain`, clamped to
    /// the curve's range. Deterministic and total.
    pub fn force_at(&self, strain: f64) -> f64 {
        let points = &self.points;
        if strain <= 0.0 {
            return 0.0;
        }
        for window in points.windows(2) {
            let (a, b) = (window[0], window[1]);
            if strain <= b.strain {
                let span = b.strain - a.strain;
                if span <= 0.0 {
                    return b.force_per_width_n_per_m;
                }
                let t = (strain - a.strain) / span;
                return a.force_per_width_n_per_m
                    + t * (b.force_per_width_n_per_m - a.force_per_width_n_per_m);
            }
        }
        points
            .last()
            .map(|p| p.force_per_width_n_per_m)
            .unwrap_or(0.0)
    }

    /// Secant XPBD compliance in metres per newton fitted across the working
    /// strain range `0..=working_strain` by least squares over the curve:
    /// alpha = sum(f * e) / sum(f^2) minimizes sum((alpha f - e)^2) for the
    /// linear response e = alpha f the solver actually implements. Points
    /// beyond the working range do not influence the fit; the swatch harness
    /// documents the resulting error at every curve point instead.
    pub fn secant_compliance(&self, working_strain: f64) -> f64 {
        let mut numerator = 0.0;
        let mut denominator = 0.0;
        // Sample the piecewise-linear curve densely and uniformly so the fit
        // depends only on the curve shape, not on point spacing.
        let samples = 64;
        for i in 1..=samples {
            let strain = working_strain * (i as f64) / (samples as f64);
            let force = self.force_at(strain);
            numerator += force * strain;
            denominator += force * force;
        }
        if denominator <= 0.0 {
            return 0.0;
        }
        numerator / denominator
    }
}

/// Directional bending behavior as dimensionless bending numbers
/// (solver-behavioral). Raw XPBD bending compliance is meaningless in
/// physically plausible ranges: the inverse-mass-weighted hinge gradient
/// terms in the constraint denominator are of order 1e9, so any compliance
/// below roughly 1e2 saturates rigid and the parameter has no effect at all
/// (measured in the swatch harness). The kernel therefore normalizes: the
/// solver compliance is derived at run time as `B * h^2 * mean_hinge(sum
/// w_i |grad_i|^2)` over the rest mesh, so one unit of bending number is the
/// threshold at which hinge constraints begin to yield, independent of mesh
/// resolution, vertex mass, and timestep. Larger values bend more easily.
/// `warp` governs hinges whose fold axis lies along the warp (the cloth
/// bends across the weft), matching the directional convention used for
/// stretch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DirectionalBending {
    pub warp_bending_number: f64,
    pub weft_bending_number: f64,
}

/// Measurement provenance documentation every preset must carry. `source_class`
/// states the measurement tradition the representative values belong to;
/// presets never claim certified reproduction of a specific commercial fabric.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MaterialProvenance {
    pub protocol: String,
    pub force_range_n_per_m: String,
    pub direction: String,
    pub source_class: String,
}

/// The kernel-owned fabric material model. All fields participate in drape
/// cache identity through the fabric-settings hash.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FabricMaterial {
    /// Physical input: fabric mass per unit area in grams per square metre.
    pub surface_density_gsm: f64,
    /// Physical input: cloth midsurface contact offset in millimetres.
    pub thickness_mm: f64,
    /// Tensile response along the grainline warp direction.
    pub warp: ForceElongationCurve,
    /// Tensile response across the grainline (weft).
    pub weft: ForceElongationCurve,
    /// Tensile response at 45 degrees to the grainline. Bias behavior is
    /// represented through directional constraint interpolation — the mesh
    /// has no separate shear element; this is the documented approximation
    /// the issue contract allows, and the swatch harness measures it.
    pub bias: ForceElongationCurve,
    pub bending: DirectionalBending,
    /// Exponential velocity damping in inverse seconds (solver-behavioral).
    pub damping: f64,
    /// Combined Coulomb friction coefficient against the dress form.
    pub friction: f64,
    /// Solver-behavioral XPBD stitch compliance; zero keeps rest lengths.
    pub stitch_compliance: f64,
}

impl FabricMaterial {
    pub fn validate(&self) -> KernelResult<()> {
        if !self.surface_density_gsm.is_finite()
            || !(40.0..=600.0).contains(&self.surface_density_gsm)
        {
            return Err(KernelError::validation(
                "Fabric surface density requires a finite value in 40..=600 gsm",
            ));
        }
        if !self.thickness_mm.is_finite() || !(0.1..=10.0).contains(&self.thickness_mm) {
            return Err(KernelError::validation(
                "Fabric thickness requires a finite value in 0.1..=10 mm",
            ));
        }
        self.warp.validate("warp")?;
        self.weft.validate("weft")?;
        self.bias.validate("bias")?;
        for (value, name) in [
            (self.bending.warp_bending_number, "warp bending number"),
            (self.bending.weft_bending_number, "weft bending number"),
        ] {
            if !value.is_finite() || !(1.0e-3..=1.0e4).contains(&value) {
                return Err(KernelError::validation(format!(
                    "Fabric {name} requires a finite value in 1e-3..=1e4"
                )));
            }
        }
        if !self.stitch_compliance.is_finite() || !(0.0..=1.0e-1).contains(&self.stitch_compliance)
        {
            return Err(KernelError::validation(
                "Fabric stitch compliance requires a finite value in 0..=1e-1",
            ));
        }
        if !self.damping.is_finite() || !(0.0..=100.0).contains(&self.damping) {
            return Err(KernelError::validation(
                "Fabric damping requires a finite value in 0..=100 inverse seconds",
            ));
        }
        if !self.friction.is_finite() || !(0.0..=2.0).contains(&self.friction) {
            return Err(KernelError::validation(
                "Fabric friction requires a finite value in 0..=2",
            ));
        }
        Ok(())
    }
}

/// The working strain range of the drape calibration. Garment cloth in a
/// static drape rarely exceeds a few percent strain; the curve-to-solver
/// mapping is fitted inside this range and the swatch harness reports the
/// mapping error at every curve point, including beyond it.
pub const WORKING_STRAIN: f64 = 0.05;

fn curve(points: &[(f64, f64)]) -> ForceElongationCurve {
    ForceElongationCurve {
        points: points
            .iter()
            .map(|&(strain, force)| ForceElongationPoint {
                strain,
                force_per_width_n_per_m: force,
            })
            .collect(),
    }
}

/// The crisp woven preset: a shirting/poplin-class fabric. Low tensile
/// response in both directions with the warp stiffer than the weft, and a
/// firm hand — bending resistance is high for its weight.
pub fn preset_crisp_woven() -> FabricMaterial {
    FabricMaterial {
        surface_density_gsm: 110.0,
        thickness_mm: 0.5,
        warp: curve(&[
            (0.0, 0.0),
            (0.005, 150.0),
            (0.01, 500.0),
            (0.02, 1400.0),
            (0.05, 3200.0),
        ]),
        weft: curve(&[
            (0.0, 0.0),
            (0.005, 90.0),
            (0.01, 320.0),
            (0.02, 950.0),
            (0.05, 2400.0),
        ]),
        bias: curve(&[
            (0.0, 0.0),
            (0.01, 40.0),
            (0.02, 120.0),
            (0.05, 500.0),
            (0.1, 1600.0),
        ]),
        bending: DirectionalBending {
            warp_bending_number: 0.025,
            weft_bending_number: 0.04,
        },
        damping: 30.0,
        friction: 0.5,
        stitch_compliance: 0.0,
    }
}

/// The fluid woven preset: a charmeuse/crepe-class fabric. Tensile response
/// comparable to other wovens, but bending resistance is very low — the
/// fabric drapes in small soft folds.
pub fn preset_fluid_woven() -> FabricMaterial {
    FabricMaterial {
        surface_density_gsm: 100.0,
        thickness_mm: 0.4,
        warp: curve(&[
            (0.0, 0.0),
            (0.005, 130.0),
            (0.01, 460.0),
            (0.02, 1300.0),
            (0.05, 3000.0),
        ]),
        weft: curve(&[
            (0.0, 0.0),
            (0.005, 100.0),
            (0.01, 350.0),
            (0.02, 1000.0),
            (0.05, 2500.0),
        ]),
        bias: curve(&[
            (0.0, 0.0),
            (0.01, 30.0),
            (0.02, 90.0),
            (0.05, 400.0),
            (0.1, 1400.0),
        ]),
        bending: DirectionalBending {
            warp_bending_number: 0.08,
            weft_bending_number: 0.12,
        },
        damping: 30.0,
        friction: 0.4,
        stitch_compliance: 0.0,
    }
}

/// The heavy woven preset: a denim/duck-class fabric. Very low tensile
/// response everywhere and high bending resistance; the fabric holds shape.
pub fn preset_heavy_woven() -> FabricMaterial {
    FabricMaterial {
        surface_density_gsm: 350.0,
        thickness_mm: 1.2,
        warp: curve(&[
            (0.0, 0.0),
            (0.005, 300.0),
            (0.01, 900.0),
            (0.02, 2400.0),
            (0.05, 4800.0),
        ]),
        weft: curve(&[
            (0.0, 0.0),
            (0.005, 220.0),
            (0.01, 700.0),
            (0.02, 1900.0),
            (0.05, 4200.0),
        ]),
        bias: curve(&[
            (0.0, 0.0),
            (0.01, 90.0),
            (0.02, 260.0),
            (0.05, 1000.0),
            (0.1, 3000.0),
        ]),
        bending: DirectionalBending {
            warp_bending_number: 0.008,
            weft_bending_number: 0.012,
        },
        damping: 30.0,
        friction: 0.7,
        stitch_compliance: 0.0,
    }
}

/// The stretch knit preset: a single-jersey-class fabric. Tensile response
/// is soft in every direction — most strongly across the weft and on the
/// bias — and bending resistance is very low.
pub fn preset_stretch_knit() -> FabricMaterial {
    FabricMaterial {
        surface_density_gsm: 180.0,
        thickness_mm: 0.8,
        warp: curve(&[
            (0.0, 0.0),
            (0.01, 25.0),
            (0.02, 80.0),
            (0.05, 350.0),
            (0.1, 1100.0),
            (0.2, 3200.0),
        ]),
        weft: curve(&[
            (0.0, 0.0),
            (0.02, 15.0),
            (0.05, 60.0),
            (0.1, 220.0),
            (0.2, 900.0),
            (0.3, 2600.0),
        ]),
        bias: curve(&[
            (0.0, 0.0),
            (0.02, 12.0),
            (0.05, 45.0),
            (0.1, 170.0),
            (0.2, 700.0),
            (0.3, 2200.0),
        ]),
        bending: DirectionalBending {
            warp_bending_number: 0.2,
            weft_bending_number: 0.3,
        },
        damping: 35.0,
        friction: 0.6,
        stitch_compliance: 0.0,
    }
}

/// The documented qualitative preset ordering provenance. Fixture tests
/// assert the ordering relations; they are representative ordering claims
/// within measurement tradition classes, never certified reproduction of
/// commercial fabrics.
pub fn preset_provenance(name: &str) -> MaterialProvenance {
    let (protocol, direction) = match name {
        "crispWoven" => (
            "strip tensile, woven shirting class",
            "warp stiffer than weft; bias softest",
        ),
        "fluidWoven" => (
            "strip tensile, woven charmeuse class",
            "warp stiffer than weft; bias softest",
        ),
        "heavyWoven" => (
            "strip tensile, heavy woven class",
            "warp stiffer than weft; bias softest",
        ),
        "stretchKnit" => (
            "strip tensile, single jersey class",
            "weft and bias softer than warp",
        ),
        _ => ("strip tensile", "unspecified"),
    };
    MaterialProvenance {
        protocol: protocol.to_string(),
        force_range_n_per_m:
            "0..=5000 N/m instrument class; curves representative within 0..=20% strain"
                .to_string(),
        direction: direction.to_string(),
        source_class: "Representative values in the tradition of published textile-test-instrument response classes (KES/FAST-style strip tensile and pure-bending measurement); synthetic calibration, not a reproduction or certification of any commercial fabric".to_string(),
    }
}

/// Resolve a preset by its stable public name. Returns None for unknown
/// names; validation turns that into a contract error at job submission.
pub fn preset_by_name(name: &str) -> Option<FabricMaterial> {
    match name {
        "crispWoven" => Some(preset_crisp_woven()),
        "fluidWoven" => Some(preset_fluid_woven()),
        "heavyWoven" => Some(preset_heavy_woven()),
        "stretchKnit" => Some(preset_stretch_knit()),
        _ => None,
    }
}
