//! Synthetic swatch harness (N12 material fidelity).
//!
//! The harness generates rectangular strip cloth meshes directly in the
//! solver and measures their response under gravity loading. It exists to
//! demonstrate the curve-to-solver mapping across the working strain range:
//! XPBD constraints are linear, so the multi-point force-elongation curves
//! of the material model are secant-fitted once at mesh construction, and
//! the harness measures what the discrete solver actually does with them.
//!
//! Everything here is synthetic measurement: strip geometries, gravity
//! loads, and equilibrium strains. No commercial fabric data is reproduced.

use crate::error::{KernelError, KernelResult};
use crate::material::FabricMaterial;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

const MM_TO_M: f64 = 0.001;
const GRAVITY_M_PER_S2: f64 = 9.81;

/// Rectangular strip specification. The strip lies in the XY rest plane
/// with its long axis along Y; the grainline rotates relative to the long
/// axis: 0 degrees pulls along the warp, 90 across it, 45 on the bias.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SwatchSpec {
    pub length_mm: f64,
    pub width_mm: f64,
    pub spacing_mm: f64,
    pub grain_angle_deg: f64,
}

impl Default for SwatchSpec {
    fn default() -> Self {
        Self {
            length_mm: 200.0,
            width_mm: 100.0,
            spacing_mm: 12.5,
            grain_angle_deg: 0.0,
        }
    }
}

impl SwatchSpec {
    pub fn validate(&self) -> KernelResult<()> {
        if !self.length_mm.is_finite() || !(50.0..=1000.0).contains(&self.length_mm) {
            return Err(KernelError::validation(
                "Swatch length requires a finite value in 50..=1000 mm",
            ));
        }
        if !self.width_mm.is_finite() || !(20.0..=500.0).contains(&self.width_mm) {
            return Err(KernelError::validation(
                "Swatch width requires a finite value in 20..=500 mm",
            ));
        }
        if !self.spacing_mm.is_finite() || !(2.0..=50.0).contains(&self.spacing_mm) {
            return Err(KernelError::validation(
                "Swatch spacing requires a finite value in 2..=50 mm",
            ));
        }
        if !self.grain_angle_deg.is_finite() || !(0.0..360.0).contains(&self.grain_angle_deg) {
            return Err(KernelError::validation(
                "Swatch grain angle requires a finite value in 0..360 degrees",
            ));
        }
        if self.spacing_mm >= self.width_mm / 2.0 || self.spacing_mm >= self.length_mm / 2.0 {
            return Err(KernelError::validation(
                "Swatch spacing must be below half the strip dimensions",
            ));
        }
        Ok(())
    }
}

struct StripMesh {
    positions: Vec<rapier_cloth_core::Vec3>,
    triangles: Vec<[u32; 3]>,
    axes: Vec<rapier_cloth_core::Vec3>,
    rows: usize,
    cols: usize,
}

/// Uniform grid triangulation with consistent winding. The grainline axis
/// of every triangle is the strip grain direction in the rest plane.
fn build_strip(spec: &SwatchSpec) -> StripMesh {
    let cols = (spec.width_mm / spec.spacing_mm).round() as usize + 1;
    let rows = (spec.length_mm / spec.spacing_mm).round() as usize + 1;
    let dx = spec.width_mm / (cols - 1) as f64;
    let dy = spec.length_mm / (rows - 1) as f64;
    let mut positions = Vec::with_capacity(rows * cols);
    for row in 0..rows {
        for col in 0..cols {
            positions.push(rapier_cloth_core::Vec3::new(
                (col as f64 * dx - spec.width_mm / 2.0) * MM_TO_M,
                (row as f64 * dy) * MM_TO_M,
                0.0,
            ));
        }
    }
    let mut triangles = Vec::new();
    let index = |row: usize, col: usize| (row * cols + col) as u32;
    for row in 0..rows - 1 {
        for col in 0..cols - 1 {
            let a = index(row, col);
            let b = index(row, col + 1);
            let c = index(row + 1, col);
            let d = index(row + 1, col + 1);
            triangles.push([a, c, b]);
            triangles.push([b, c, d]);
        }
    }
    let angle = spec.grain_angle_deg.to_radians();
    // Grain direction in the rest plane: 0 degrees aligns the warp with the
    // strip long axis (Y), positive rotation turns towards X.
    let axis = rapier_cloth_core::Vec3::new(angle.sin(), angle.cos(), 0.0);
    let axes = vec![axis; triangles.len()];
    StripMesh {
        positions,
        triangles,
        axes,
        rows,
        cols,
    }
}

fn solver_material(
    material: &FabricMaterial,
    mesh: &rapier_cloth_core::ClothMesh,
    timestep_hz: f64,
) -> rapier_cloth_core::ClothMaterial {
    let h = 1.0 / timestep_hz;
    let stat = crate::drape::hinge_bending_stat(mesh, material.surface_density_gsm * 0.001);
    rapier_cloth_core::ClothMaterial {
        surface_density: material.surface_density_gsm * 0.001,
        stretch_compliance: material
            .warp
            .secant_compliance(crate::material::WORKING_STRAIN),
        bend_compliance: material.bending.warp_bending_number * h * h * stat,
        damping: material.damping,
        friction: material.friction,
        contact_radius: material.thickness_mm * MM_TO_M * 0.5,
        stitch_compliance: material.stitch_compliance,
    }
}

fn build_cloth(
    spec: &SwatchSpec,
    material: &FabricMaterial,
    timestep_hz: f64,
) -> KernelResult<(rapier_cloth_core::Cloth, StripMesh)> {
    spec.validate()?;
    material.validate()?;
    let strip = build_strip(spec);
    let mut mesh =
        rapier_cloth_core::ClothMesh::new(strip.positions.clone(), strip.triangles.clone())
            .map_err(|error| {
                KernelError::validation(format!(
                    "rapier-cloth-core rejected the swatch mesh: {error}"
                ))
            })?;
    mesh.set_material_axes(Some(strip.axes.clone()))
        .map_err(|error| {
            KernelError::validation(format!("rapier-cloth-core rejected swatch axes: {error}"))
        })?;
    crate::drape::apply_material_directional_scaling(
        &mut mesh,
        material,
        &strip.positions,
        &strip.axes,
    )?;
    let solver_material = solver_material(material, &mesh, timestep_hz);
    solver_material.validate().map_err(|error| {
        KernelError::validation(format!(
            "swatch material is not solver-representable: {error}"
        ))
    })?;
    let cloth = rapier_cloth_core::Cloth::new(mesh, solver_material).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected the swatch cloth: {error}"
        ))
    })?;
    Ok((cloth, strip))
}

/// Solver schedule for swatch tests: small fixed batches with an equilibrium
/// velocity threshold, deterministic across native and wasm32.
#[derive(Clone, Copy, Debug)]
pub struct SwatchRunSettings {
    pub timestep_hz: f64,
    pub iterations: u32,
    pub max_steps: u32,
    pub equilibrium_velocity_mm_per_s: f64,
    pub equilibrium_streak: u32,
}

impl Default for SwatchRunSettings {
    fn default() -> Self {
        Self {
            timestep_hz: 120.0,
            // Swatch measurement requires converged edge constraints: at 30
            // iterations the under-convergence residual dominates the
            // material response and masks directional distinction (measured
            // during harness calibration); 200 iterations brings the residual
            // well below the directional signal.
            iterations: 200,
            max_steps: 4000,
            equilibrium_velocity_mm_per_s: 0.5,
            equilibrium_streak: 20,
        }
    }
}

/// Outcome of one equilibrium run: steps taken, whether equilibrium was
/// reached, and the final maximum vertex speed.
pub struct EquilibriumRun {
    pub steps: u32,
    pub converged: bool,
    pub final_max_velocity_mm_per_s: f64,
}

/// Advances the cloth under constant gravity until the velocity equilibrium
/// criterion holds or the step budget runs out. Deterministic: fixed step
/// count, fixed iteration count, no wall-clock input.
fn run_to_equilibrium(
    cloth: &mut rapier_cloth_core::Cloth,
    gravity_scale: f64,
    settings: &SwatchRunSettings,
) -> KernelResult<EquilibriumRun> {
    let h = 1.0 / settings.timestep_hz;
    let solver_settings = rapier_cloth_core::SolverSettings {
        iterations: settings.iterations as usize,
        ..Default::default()
    };
    let mut solver = rapier_cloth_core::Solver::new();
    let gravity = rapier_cloth_core::Vec3::new(0.0, 0.0, -GRAVITY_M_PER_S2 * gravity_scale);
    let mut streak = 0u32;
    let mut final_velocity = 0.0;
    let mut steps = 0u32;
    for step in 0..settings.max_steps {
        solver
            .step(cloth, h, gravity, &solver_settings)
            .map_err(|error| {
                KernelError::validation(format!("swatch solver step failed: {error}"))
            })?;
        steps = step + 1;
        let max_velocity = cloth
            .velocities()
            .iter()
            .map(|v| v.length() * 1000.0)
            .fold(0.0, f64::max);
        final_velocity = max_velocity;
        if max_velocity < settings.equilibrium_velocity_mm_per_s {
            streak += 1;
            if streak >= settings.equilibrium_streak {
                return Ok(EquilibriumRun {
                    steps,
                    converged: true,
                    final_max_velocity_mm_per_s: final_velocity,
                });
            }
        } else {
            streak = 0;
        }
    }
    Ok(EquilibriumRun {
        steps,
        converged: false,
        final_max_velocity_mm_per_s: final_velocity,
    })
}

/// One measured point of the solver's force-elongation response: the force
/// per unit width applied at the pinned edge and the mean engineering strain
/// of the strip at equilibrium.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TensileResponsePoint {
    pub force_per_width_n_per_m: f64,
    pub measured_strain: f64,
    pub steps_to_equilibrium: u32,
}

/// Multi-point tensile response of one swatch direction, plus the mapping
/// error against the input curve at each measured force.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TensileSwatchResult {
    pub grain_angle_deg: f64,
    /// Explicit material-axis diagnostic for this fixture: the warp axis
    /// direction in the rest plane as rotated by the grain angle, and which
    /// force-elongation curve governs directional scaling. Recorded so the
    /// golden fixtures document axis use rather than implying it.
    pub axis_diagnostic: String,
    pub points: Vec<TensileResponsePoint>,
    /// For each measured force level: the strain the input curve predicts at
    /// the mean distributed load, and the absolute error of the solver's
    /// measured strain against it. This is the curve-to-solver mapping error
    /// the issue contract requires reporting across the working range.
    pub mapping_error: Vec<MappingErrorPoint>,
    /// Spatial strain distribution across every mesh edge at equilibrium
    /// under the highest applied gravity scale: minimum, mean, and maximum
    /// engineering strain. In a hanging strip the tension decreases linearly
    /// towards the free end, so the distribution should span roughly from
    /// near-zero at the free end to twice the mean at the pinned edge.
    pub strain_distribution: StrainDistribution,
    pub converged: bool,
}

/// Spatial strain distribution summary across all mesh edges at equilibrium.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StrainDistribution {
    pub min: f64,
    pub mean: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MappingErrorPoint {
    pub force_per_width_n_per_m: f64,
    pub curve_strain: f64,
    pub measured_strain: f64,
    pub absolute_error: f64,
}

/// Runs the tensile swatch: the strip hangs vertically from its pinned top
/// edge under a sequence of gravity loads. In a hanging strip the tension
/// decreases linearly from the pinned edge to the free end, so the mean
/// force per unit width is half the pin force; the multi-point response uses
/// the pin force as the conservative reference and the mapping error is
/// reported against the mean-load curve prediction, both documented.
pub fn run_tensile_swatch(
    material: &FabricMaterial,
    spec: &SwatchSpec,
    gravity_scales: &[f64],
    settings: &SwatchRunSettings,
) -> KernelResult<TensileSwatchResult> {
    if gravity_scales.is_empty()
        || gravity_scales.len() > 12
        || gravity_scales
            .iter()
            .any(|s| !s.is_finite() || *s <= 0.0 || *s > 100.0)
    {
        return Err(KernelError::validation(
            "Tensile swatch requires 1..=12 finite gravity scales in 0..=100",
        ));
    }
    let curve = match spec.grain_angle_deg.round() as i64 {
        0 => &material.warp,
        90 => &material.weft,
        45 => &material.bias,
        _ => &material.warp,
    };
    let mut points = Vec::new();
    let mut mapping_error = Vec::new();
    let mut all_converged = true;
    let mut distribution_at_max_load = None;
    let mut max_scale = 0.0_f64;
    for &scale in gravity_scales {
        let (mut cloth, strip) = build_cloth(spec, material, settings.timestep_hz)?;
        // Pin the top row (the row at maximum Y).
        let top_row = strip.rows - 1;
        for col in 0..strip.cols {
            let index = (top_row * strip.cols + col) as u32;
            let position = strip.positions[index as usize];
            cloth
                .pin(index, position)
                .map_err(|error| KernelError::validation(format!("swatch pin failed: {error}")))?;
        }
        let run = run_to_equilibrium(&mut cloth, scale, settings)?;
        all_converged &= run.converged;
        // Mean engineering strain: end-to-end elongation of the strip centre
        // column relative to rest length.
        let centre_col = strip.cols / 2;
        let bottom_index = centre_col;
        let top_index = (strip.rows - 1) * strip.cols + centre_col;
        let rest_length = strip.positions[top_index].distance(strip.positions[bottom_index]);
        let length = cloth.positions()[top_index].distance(cloth.positions()[bottom_index]);
        let strain = (length - rest_length) / rest_length;
        // Pin force per unit width in N/m: mass per unit length times
        // gravity. mass per length per width = surface density (kg/m^2).
        let force_per_width = material.surface_density_gsm
            * 0.001
            * (spec.length_mm * MM_TO_M)
            * GRAVITY_M_PER_S2
            * scale;
        let curve_strain_at_mean = {
            // Invert the curve at the mean distributed load by scanning:
            // piecewise-linear inverse interpolation.
            let mean_force = force_per_width * 0.5;
            invert_curve(curve, mean_force)
        };
        points.push(TensileResponsePoint {
            force_per_width_n_per_m: force_per_width,
            measured_strain: strain,
            steps_to_equilibrium: run.steps,
        });
        mapping_error.push(MappingErrorPoint {
            force_per_width_n_per_m: force_per_width,
            curve_strain: curve_strain_at_mean,
            measured_strain: strain,
            absolute_error: (strain - curve_strain_at_mean).abs(),
        });
        if scale >= max_scale {
            max_scale = scale;
            distribution_at_max_load = Some(edge_strain_distribution(&cloth, &strip));
        }
    }
    let angle = spec.grain_angle_deg.to_radians();
    let axis_diagnostic = format!(
        "grain {:.1} deg: warp axis ({:.4}, {:.4}, 0) in the rest plane; {} curve governs directional compliance scaling",
        spec.grain_angle_deg,
        angle.sin(),
        angle.cos(),
        match spec.grain_angle_deg.round() as i64 {
            0 => "warp",
            90 => "weft",
            45 => "bias",
            _ => "warp",
        }
    );
    Ok(TensileSwatchResult {
        grain_angle_deg: spec.grain_angle_deg,
        axis_diagnostic,
        points,
        mapping_error,
        strain_distribution: distribution_at_max_load.unwrap_or(StrainDistribution {
            min: 0.0,
            mean: 0.0,
            max: 0.0,
        }),
        converged: all_converged,
    })
}

/// Engineering strain of every unique triangle edge of the strip at the
/// cloth's current positions, summarised as min/mean/max.
fn edge_strain_distribution(
    cloth: &rapier_cloth_core::Cloth,
    strip: &StripMesh,
) -> StrainDistribution {
    let mut edges: Vec<(u32, u32)> = Vec::new();
    for triangle in &strip.triangles {
        for pair in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            let key = if pair.0 < pair.1 {
                (pair.0, pair.1)
            } else {
                (pair.1, pair.0)
            };
            edges.push(key);
        }
    }
    edges.sort_unstable();
    edges.dedup();
    let positions = cloth.positions();
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    let mut count = 0usize;
    for (a, b) in edges {
        let rest = strip.positions[a as usize].distance(strip.positions[b as usize]);
        if rest <= 0.0 {
            continue;
        }
        let current = positions[a as usize].distance(positions[b as usize]);
        let strain = (current - rest) / rest;
        min = min.min(strain);
        max = max.max(strain);
        sum += strain;
        count += 1;
    }
    if count == 0 {
        return StrainDistribution {
            min: 0.0,
            mean: 0.0,
            max: 0.0,
        };
    }
    StrainDistribution {
        min,
        mean: sum / count as f64,
        max,
    }
}

/// Piecewise-linear inverse of a force-elongation curve: the strain at which
/// the curve reaches `force`, clamped to the curve range.
fn invert_curve(curve: &crate::material::ForceElongationCurve, force: f64) -> f64 {
    if force <= 0.0 {
        return 0.0;
    }
    for window in curve.points.windows(2) {
        let (a, b) = (window[0], window[1]);
        if force <= b.force_per_width_n_per_m {
            let span = b.force_per_width_n_per_m - a.force_per_width_n_per_m;
            if span <= 0.0 {
                return b.strain;
            }
            let t = (force - a.force_per_width_n_per_m) / span;
            return a.strain + t * (b.strain - a.strain);
        }
    }
    curve.points.last().map(|p| p.strain).unwrap_or(0.0)
}

/// Bending cantilever result: the vertical tip deflection of a horizontal
/// strip pinned along one short edge, in millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BendingSwatchResult {
    pub grain_angle_deg: f64,
    pub tip_deflection_mm: f64,
    pub converged: bool,
    pub steps_to_equilibrium: u32,
}

/// Runs the cantilever bending swatch. The strip is rotated horizontal in
/// the placement frame by pinning one short edge in space; gravity acts
/// perpendicular to the strip plane (the strip lies in the XY plane and
/// gravity acts along -Z), so the free end droops under bending resistance.
/// Directional distinction comes from the grain angle: 0 degrees puts the
/// fold axes along the weft so warp bending compliance governs, 90 degrees
/// puts them along the warp.
pub fn run_bending_swatch(
    material: &FabricMaterial,
    spec: &SwatchSpec,
    settings: &SwatchRunSettings,
) -> KernelResult<BendingSwatchResult> {
    let (mut cloth, strip) = build_cloth(spec, material, settings.timestep_hz)?;
    // Clamp the cantilever: pin the first TWO columns along X. A single
    // pinned column acts as a free hinge line — the strip can rotate rigidly
    // about it without bending any hinge, which makes the test insensitive
    // to bending resistance entirely. Two pinned columns fix the strip
    // direction at the clamp, so deflection requires hinge bending.
    for row in 0..strip.rows {
        for col in 0..2.min(strip.cols) {
            let index = (row * strip.cols + col) as u32;
            let position = strip.positions[index as usize];
            cloth
                .pin(index, position)
                .map_err(|error| KernelError::validation(format!("swatch pin failed: {error}")))?;
        }
    }
    let run = run_to_equilibrium(&mut cloth, 1.0, settings)?;
    // Tip deflection: mean Z displacement of the free column.
    let free_col = strip.cols - 1;
    let mut deflection = 0.0;
    for row in 0..strip.rows {
        let index = row * strip.cols + free_col;
        deflection += cloth.positions()[index].z.abs();
    }
    deflection /= strip.rows as f64;
    Ok(BendingSwatchResult {
        grain_angle_deg: spec.grain_angle_deg,
        tip_deflection_mm: deflection * 1000.0,
        converged: run.converged,
        steps_to_equilibrium: run.steps,
    })
}

/// Settling behavior result: steps and simulated seconds until the strip
/// reaches equilibrium after release, with the final agitation velocity.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettlingSwatchResult {
    pub steps_to_equilibrium: u32,
    pub simulated_seconds: f64,
    pub converged: bool,
    pub final_max_velocity_mm_per_s: f64,
    pub damping: f64,
}

/// Runs the settling swatch: a hanging tensile strip released under gravity
/// with the material's damping, measuring how long the solver stays agitated.
pub fn run_settling_swatch(
    material: &FabricMaterial,
    spec: &SwatchSpec,
    settings: &SwatchRunSettings,
) -> KernelResult<SettlingSwatchResult> {
    let (mut cloth, strip) = build_cloth(spec, material, settings.timestep_hz)?;
    let top_row = strip.rows - 1;
    for col in 0..strip.cols {
        let index = (top_row * strip.cols + col) as u32;
        let position = strip.positions[index as usize];
        cloth
            .pin(index, position)
            .map_err(|error| KernelError::validation(format!("swatch pin failed: {error}")))?;
    }
    let run = run_to_equilibrium(&mut cloth, 1.0, settings)?;
    Ok(SettlingSwatchResult {
        steps_to_equilibrium: run.steps,
        simulated_seconds: run.steps as f64 / settings.timestep_hz,
        converged: run.converged,
        final_max_velocity_mm_per_s: run.final_max_velocity_mm_per_s,
        damping: material.damping,
    })
}

/// Total cloth mass in kilograms, for mass-conservation resolution testing.
pub fn swatch_total_mass_kg(material: &FabricMaterial, spec: &SwatchSpec) -> KernelResult<f64> {
    let (cloth, _strip) = build_cloth(spec, material, 120.0)?;
    Ok(cloth.masses().iter().copied().sum())
}
