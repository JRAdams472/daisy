//! N9 accurate drape kernel: physically constrained cloth draping over the
//! solid measurement-driven dress form.
//!
//! Architecture and unit contract:
//! - Canonical millimetres at the API/evidence boundary. Conversion to solver
//!   SI units (metres, kilograms, seconds) happens exactly once in this module:
//!   lengths `mm * 0.001`, surface density `gsm * 0.001` (g/m^2 to kg/m^2).
//! - The solver world frame is the dress-form frame in metres: x is positive
//!   toward the wearer's right, y is positive from back to front, z is
//!   vertical in metres above the waist level. Gravity is `(0, 0, -9.81)`
//!   scaled by the stage schedule.
//! - The solver is pinned `rapier-cloth-core` XPBD. Its compliance values are
//!   discrete behavioral parameters, not calibrated continuum fabric moduli;
//!   `DrapeFabricSettings` documents which inputs are physical-unit values and
//!   which are solver-specific behavioral parameters.
//! - The kernel is stateless: callers advance bounded step batches, receive a
//!   serializable job state, cancel by simply not resuming, and resume or
//!   deterministically restart according to the documented state contract in
//!   `DrapeJobState`.

use crate::cloth::GarmentClothArtifact;
use crate::error::{KernelError, KernelResult};
use crate::form::{DressForm, Vec3};
use crate::geometry::Vec2;
use crate::wrap::PreviewSide;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// One conservative woven-like default material. Physical-unit inputs are
/// `surface_density_gsm` and `contact_thickness_mm`; every compliance, scale,
/// damping, and friction value is a solver-specific behavioral parameter of
/// the discrete XPBD formulation, not a calibrated continuum fabric modulus.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeFabricSettings {
    /// Optional kernel-owned material preset name (#32): one of
    /// "crispWoven", "fluidWoven", "heavyWoven", "stretchKnit". Used when no
    /// explicit material model is supplied; unknown names fail validation.
    pub material_preset: Option<String>,
    /// Optional kernel-owned material model (#32). When present, its curves
    /// and fields take precedence over the legacy scalar fields below for
    /// density, thickness, damping, friction, stitch compliance, stretch, and
    /// bending: the scalars remain validated and participate in cache identity,
    /// but the material model is the authoritative fabric description.
    pub material: Option<crate::material::FabricMaterial>,
    /// Physical input: fabric mass per unit area in grams per square metre.
    pub surface_density_gsm: f64,
    /// Solver-specific XPBD stretch compliance in metres per newton. Zero is
    /// inextensible; small nonzero values avoid over-constrained stitching.
    pub stretch_compliance: f64,
    /// Directional compliance multipliers applied along the grainline warp
    /// axis and across it. Woven cloth is typically stiffer along the warp.
    pub warp_stretch_scale: f64,
    pub weft_stretch_scale: f64,
    /// Solver-specific XPBD bending compliance. Larger values bend easily.
    pub bend_compliance: f64,
    /// Exponential velocity damping in inverse seconds (solver-specific).
    pub damping: f64,
    /// Combined Coulomb friction coefficient against the dress form.
    pub friction: f64,
    /// Physical input: cloth midsurface contact offset in millimetres. The
    /// solver particle radius is half this value plus the numerical margin,
    /// so resting cloth keeps approximately this clearance from the form.
    pub contact_thickness_mm: f64,
    /// Solver-specific XPBD stitch compliance; zero keeps stitch rest lengths.
    pub stitch_compliance: f64,
    /// Self-collision is disabled in this first accurate slice. The setting is
    /// echoed in diagnostics and the limitation is part of the result contract.
    pub self_collision: bool,
}

impl Default for DrapeFabricSettings {
    fn default() -> Self {
        Self {
            material_preset: None,
            material: None,
            surface_density_gsm: 150.0,
            stretch_compliance: 1.0e-6,
            warp_stretch_scale: 0.8,
            weft_stretch_scale: 1.2,
            bend_compliance: 1.0e-4,
            // Textile internal friction is strong: garments settle in well
            // under a second of real time. Low damping leaves the solver
            // perpetually agitated and lets dressing-stage velocities exceed
            // the contact catch speed; 30 inverse seconds keeps the release
            // quasi-static without changing static equilibrium.
            damping: 30.0,
            friction: 0.5,
            contact_thickness_mm: 2.0,
            stitch_compliance: 0.0,
            self_collision: false,
        }
    }
}

impl DrapeFabricSettings {
    pub fn validate(&self) -> KernelResult<()> {
        if let Some(name) = &self.material_preset {
            if crate::material::preset_by_name(name).is_none() {
                return Err(KernelError::validation(format!(
                    "Unknown fabric material preset \"{name}\"; expected one of crispWoven, fluidWoven, heavyWoven, stretchKnit"
                )));
            }
        }
        if let Some(material) = &self.material {
            material.validate()?;
        }
        if !self.surface_density_gsm.is_finite()
            || !(40.0..=600.0).contains(&self.surface_density_gsm)
        {
            return Err(KernelError::validation(
                "Fabric surface density requires a finite value in 40..=600 gsm",
            ));
        }
        for (value, name, max) in [
            (self.stretch_compliance, "stretch compliance", 1.0e-2),
            (self.bend_compliance, "bend compliance", 1.0e-1),
            (self.stitch_compliance, "stitch compliance", 1.0e-2),
        ] {
            if !value.is_finite() || value < 0.0 || value > max {
                return Err(KernelError::validation(format!(
                    "Fabric {name} requires a finite value in 0..={max}"
                )));
            }
        }
        for (value, name) in [
            (self.warp_stretch_scale, "warp stretch scale"),
            (self.weft_stretch_scale, "weft stretch scale"),
        ] {
            if !value.is_finite() || !(0.05..=20.0).contains(&value) {
                return Err(KernelError::validation(format!(
                    "Fabric {name} requires a finite value in 0.05..=20"
                )));
            }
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
        if !self.contact_thickness_mm.is_finite()
            || !(0.1..=10.0).contains(&self.contact_thickness_mm)
        {
            return Err(KernelError::validation(
                "Fabric contact thickness requires a finite value in 0.1..=10 mm",
            ));
        }
        Ok(())
    }
}

impl DrapeFabricSettings {
    /// Effective density in gsm: the material model wins when present.
    pub fn effective_density_gsm(&self) -> f64 {
        self.effective_material()
            .as_ref()
            .map(|m| m.surface_density_gsm)
            .unwrap_or(self.surface_density_gsm)
    }
    /// Effective contact thickness in millimetres.
    pub fn effective_contact_thickness_mm(&self) -> f64 {
        self.effective_material()
            .as_ref()
            .map(|m| m.thickness_mm)
            .unwrap_or(self.contact_thickness_mm)
    }
    /// Effective exponential damping in inverse seconds.
    pub fn effective_damping(&self) -> f64 {
        self.effective_material()
            .as_ref()
            .map(|m| m.damping)
            .unwrap_or(self.damping)
    }
    /// Effective Coulomb friction coefficient.
    pub fn effective_friction(&self) -> f64 {
        self.effective_material()
            .as_ref()
            .map(|m| m.friction)
            .unwrap_or(self.friction)
    }
    /// Effective XPBD stitch compliance.
    pub fn effective_stitch_compliance(&self) -> f64 {
        self.effective_material()
            .as_ref()
            .map(|m| m.stitch_compliance)
            .unwrap_or(self.stitch_compliance)
    }
    /// Base XPBD stretch compliance in metres per newton: the warp-direction
    /// secant fit over the working strain range when a material model is
    /// present, otherwise the legacy scalar. Directional variation is applied
    /// per-edge relative to this base during mesh construction.
    pub fn base_stretch_compliance(&self) -> f64 {
        self.effective_material()
            .as_ref()
            .map(|m| m.warp.secant_compliance(crate::material::WORKING_STRAIN))
            .unwrap_or(self.stretch_compliance)
    }
    /// The effective material model: explicit material wins, then the
    /// named preset, then no model (legacy scalar path).
    pub fn effective_material(&self) -> Option<crate::material::FabricMaterial> {
        if let Some(material) = &self.material {
            return Some(material.clone());
        }
        self.material_preset
            .as_deref()
            .and_then(crate::material::preset_by_name)
    }

    /// Whether a kernel material model drives this fabric.
    pub fn has_material_model(&self) -> bool {
        self.effective_material().is_some()
    }
}

/// Solver and stage-schedule settings. Every value participates in cache
/// identity and is echoed in diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeSolverSettings {
    /// Solver substeps per simulated second; the timestep is `1 / frequency`.
    pub timestep_hz: f64,
    /// XPBD projection iterations per substep.
    pub iterations: usize,
    /// Hard total-step budget. Reaching it without equilibrium yields an
    /// explicitly marked incomplete result, never a fabricated final garment.
    pub max_total_steps: usize,
    /// Maximum substeps advanced by one kernel call. Callers drive batches.
    pub batch_steps: usize,
    /// Stage 1 length in substeps: stitching at reduced gravity with temporary
    /// attachment targets active.
    pub stitch_steps: usize,
    /// Gravity scale during the stitching stage (0 is zero gravity).
    pub stitch_gravity_scale: f64,
    /// Stage 2 length in substeps: attachments release progressively while
    /// gravity ramps linearly from the stitch scale to full gravity.
    pub release_steps: usize,
    /// Equilibrium criterion: the garment's rest velocity - the speed below
    /// which all but the fastest 1% of particles move - stays under this
    /// many millimetres per second for a full consecutive window. A
    /// percentile rather than a maximum because trapped-vertex positional
    /// jitter is numerical, not physical (#73).
    pub equilibrium_velocity_mm_per_s: f64,
    /// Consecutive substeps below the velocity threshold required for
    /// equilibrium.
    pub equilibrium_window_steps: usize,
    /// XPBD compliance in metres per newton of the temporary attachment
    /// targets. Softer than a hard pin so seam stitches can win the local
    /// convergence fight at shared vertices; firm enough to hold the garment
    /// weight during reduced-gravity stitching.
    pub attachment_compliance: f64,
    /// Centre-edge closure dressing mode; see `DrapeClosureMode`.
    pub closure_mode: DrapeClosureMode,
    /// Number of temporary attachments per instance kept after the release
    /// stage as persistent dressing pins (couture-style pins into the form).
    /// Zero releases every attachment; closure constraints, not pins, are the
    /// default means of keeping canonical garments dressed.
    pub persistent_pins_per_instance: usize,
    /// Multiplier on the upstream default collision work budgets (candidate
    /// pairs, retained contacts, continuous-collision checks), applied when
    /// self-collision is enabled (#33). Candidate work scales quadratically
    /// with mesh density in the worst case: the upstream default budget
    /// binds for fine canonical meshes (measured: 8900-triangle skirt
    /// exceeds 2M candidate pairs during the settle transition). Values
    /// above 1 raise worst-case time and memory linearly; values below 1
    /// tighten budgets for cost control at the price of earlier honest
    /// failure. Participates in cache identity through solver settings.
    ///
    /// Defaults to 1.0 when deserializing requests written before the
    /// control existed, so stored requests remain replayable.
    #[serde(default = "default_collision_work_scale")]
    pub collision_work_scale: f64,
}

fn default_collision_work_scale() -> f64 {
    1.0
}

/// Pending quasi-static repair blend state: the activation step at which the
/// blend began plus one (vertex, from, to) row per displaced particle.
type SelfCollisionBlend = (
    usize,
    Vec<(u32, rapier_cloth_core::Vec3, rapier_cloth_core::Vec3)>,
);

impl Default for DrapeSolverSettings {
    fn default() -> Self {
        Self {
            // Small-steps XPBD: more substeps converge far better than more
            // iterations at the same total cost. At 240 Hz the larger
            // garments never develop enough contact friction to wedge and
            // slide off the form no matter how long the simulation runs;
            // at 480 Hz all four canonical cases reach equilibrium in
            // roughly 10-15 seconds of wall time.
            timestep_hz: 480.0,
            // 8 iterations leave XPBD convergence too weak to hold the
            // garment hoop under sustained gravity load: the waistline ring
            // creeps open and the garment slides off the form. 32 iterations
            // reach self-supporting equilibrium on canonical garments; see
            // the N9 solver-stability evidence.
            iterations: 32,
            max_total_steps: 2400,
            batch_steps: 120,
            stitch_steps: 240,
            stitch_gravity_scale: 0.1,
            release_steps: 240,
            equilibrium_velocity_mm_per_s: 2.0,
            equilibrium_window_steps: 60,
            attachment_compliance: 1.0e-4,
            closure_mode: DrapeClosureMode::MirrorCentre,
            persistent_pins_per_instance: 0,
            collision_work_scale: 1.0,
        }
    }
}

impl DrapeSolverSettings {
    pub fn validate(self) -> KernelResult<()> {
        if !self.timestep_hz.is_finite() || !(60.0..=480.0).contains(&self.timestep_hz) {
            return Err(KernelError::validation(
                "Drape timestep frequency requires a finite value in 60..=480 Hz",
            ));
        }
        if !self.attachment_compliance.is_finite()
            || self.attachment_compliance <= 0.0
            || self.attachment_compliance > 1.0e-2
        {
            return Err(KernelError::validation(
                "Drape attachment compliance requires a finite value in (0, 1e-2] m/N",
            ));
        }
        if !(1..=64).contains(&self.iterations) {
            return Err(KernelError::validation(
                "Drape solver iterations require 1..=64",
            ));
        }
        if !(1..=200_000).contains(&self.max_total_steps) {
            return Err(KernelError::validation(
                "Drape total step budget requires 1..=200000",
            ));
        }
        if !(1..=2000).contains(&self.batch_steps) {
            return Err(KernelError::validation(
                "Drape batch steps require 1..=2000",
            ));
        }
        if !(1..=20_000).contains(&self.stitch_steps) || !(0..=20_000).contains(&self.release_steps)
        {
            return Err(KernelError::validation(
                "Drape stage lengths require stitch steps in 1..=20000 and release steps in 0..=20000",
            ));
        }
        if !self.stitch_gravity_scale.is_finite()
            || !(0.0..=1.0).contains(&self.stitch_gravity_scale)
        {
            return Err(KernelError::validation(
                "Drape stitch gravity scale requires a finite value in 0..=1",
            ));
        }
        if !self.equilibrium_velocity_mm_per_s.is_finite()
            || !(0.01..=100.0).contains(&self.equilibrium_velocity_mm_per_s)
        {
            return Err(KernelError::validation(
                "Drape equilibrium velocity requires a finite value in 0.01..=100 mm/s",
            ));
        }
        if !(0..=8).contains(&self.persistent_pins_per_instance) {
            return Err(KernelError::validation(
                "Drape persistent pins require 0..=8 per instance",
            ));
        }
        if !self.collision_work_scale.is_finite()
            || !(0.25..=20.0).contains(&self.collision_work_scale)
        {
            return Err(KernelError::validation(
                "Drape collision work scale requires a finite value in 0.25..=20",
            ));
        }
        if !(4..=2000).contains(&self.equilibrium_window_steps) {
            return Err(KernelError::validation(
                "Drape equilibrium window requires 4..=2000 steps",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DrapeStage {
    /// Reduced-gravity stitching with temporary attachment targets.
    Stitching,
    /// Progressive attachment release while gravity ramps to full.
    Release,
    /// Full-gravity settling against the solid form.
    Settle,
    /// No further steps: equilibrium, step-limit, or failure.
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DrapeJobStatus {
    InProgress,
    Equilibrium,
    IncompleteStepLimit,
    Failed,
}

/// Centre-edge closure behaviour for mirror-paired pieces. Canonical
/// schema-v0 garments carry no closure data (zippers, buttons), and mirror
/// pairs leave centre front/back edges physically open, so an unsupported
/// garment cannot stay on the form. `MirrorCentre` adds documented
/// dressing-time closure constraints between mirror-image centre-edge
/// vertices - the simulation analogue of a zipper or button closure - while
/// `None` leaves the centres open for diagnostic comparison. The mode is
/// echoed in diagnostics and participates in cache identity; it is a dressing
/// assumption of the solver, not a schema or pattern mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum DrapeClosureMode {
    MirrorCentre,
    None,
}

/// Serializable job state. Deterministic contract: a fresh run with identical
/// inputs is reproducible within documented floating-point tolerance. Resuming
/// from this state restarts the solver with the serialized positions and
/// velocities at the serialized step index; friction contact anchors are
/// solver-internal and intentionally not serialized, so a resumed run can
/// diverge slightly from an uninterrupted run once contact friction engages.
/// Cancellation is caller-driven: the kernel holds no state between calls.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeJobState {
    pub state_version: u32,
    pub step_index: usize,
    pub stage: DrapeStage,
    /// Particle positions in canonical millimetres, global solver vertex order.
    pub positions_mm: Vec<Vec3>,
    /// Particle velocities in millimetres per second, global solver vertex order.
    pub velocities_mm_per_s: Vec<Vec3>,
    /// Consecutive substeps below the equilibrium velocity threshold.
    pub equilibrium_streak: usize,
    /// Deterministic cache identity inputs echoed with the state so callers
    /// can detect stale resumes.
    pub cache_key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeStageRecord {
    pub stage: DrapeStage,
    pub start_step: usize,
    pub end_step: usize,
    pub gravity_scale: f64,
    pub attachment_count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapePenetrationDiagnostics {
    pub penetrating_vertex_count: usize,
    pub max_penetration_mm: f64,
    pub mean_penetration_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeStitchDiagnostics {
    pub pair_count: usize,
    pub max_separation_mm: f64,
    pub mean_separation_mm: f64,
    pub p95_separation_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeStrainDiagnostics {
    pub edge_count: usize,
    pub mean_positive_strain: f64,
    pub p95_strain: f64,
    pub max_strain: f64,
    /// Share of edges compressed beyond 2 percent of rest length.
    pub compressed_over_two_percent: f64,
    /// Largest absolute edge elongation in millimetres. Ratio-only max strain
    /// is dominated by degenerate sub-millimetre rest edges whose absolute
    /// displacement is small; this field makes the distinction visible.
    pub max_excess_mm: f64,
    /// 95th percentile absolute edge elongation in millimetres.
    pub p95_excess_mm: f64,
}

/// Self-collision activation and repair evidence (#33). Present whenever the
/// fabric enables self-collision; records whether activation happened, how
/// much repair the activation state needed, and the verified final state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeSelfCollisionReport {
    /// Whether self-collision was active by the end of the run. False when
    /// the run ended before the settle stage or repair could not converge.
    pub activated: bool,
    /// Substep at which activation occurred, when it did.
    pub activation_step: Option<usize>,
    /// Genuine crossing pairs measured at the activation point, using the
    /// exact geometric predicate the solver's rejection uses.
    pub initial_crossing_pairs: usize,
    /// Positional push-apart iterations applied before activation.
    pub repair_iterations: usize,
    /// Crossing pairs remaining after repair; activation proceeds only when
    /// this is zero.
    pub residual_crossing_pairs: usize,
    /// Crossing pairs measured on the final output positions. Continuous
    /// self-collision should keep this at zero for the protected run; any
    /// nonzero value is reported honestly rather than hidden.
    pub final_crossing_pairs: Option<usize>,
    /// Non-incident triangle pairs closer than the contact thickness at the
    /// activation point — the interleaved-overlap scale the separation pass
    /// had to unwind.
    pub proximity_initial_pairs: usize,
    /// Separation iterations applied by the proximity pass.
    pub proximity_iterations: usize,
    /// Pairs still below the contact separation after the pass; activation
    /// proceeds only when this is zero.
    pub proximity_residual_pairs: usize,
    /// Deepest single overlap closed by the first separation iteration, in
    /// millimetres — evidence for how deeply the collision-free equilibrium
    /// interleaves overlapping panels.
    pub proximity_max_deficit_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapeDiagnostics {
    pub cache_key: String,
    pub fabric: DrapeFabricSettings,
    pub solver: DrapeSolverSettings,
    pub parameter_classification: String,
    /// How grainline-derived material axes affect the solver mesh in this
    /// slice. rapier-cloth-core supports direction-scaled XPBD edge stretch
    /// only; hinge/bend stiffness and triangle scaling are per-element
    /// scalar, so bending is isotropic in this first accurate slice.
    pub material_axis_usage: String,
    pub self_collision_note: String,
    /// Self-collision activation/repair evidence; absent when the fabric
    /// does not enable self-collision.
    #[serde(default)]
    pub self_collision_report: Option<DrapeSelfCollisionReport>,
    /// Nonlinear strain limiting / yarn-lock decision and evidence (#32).
    pub strain_limiting_note: String,
    pub stage_records: Vec<DrapeStageRecord>,
    pub initial_penetration: DrapePenetrationDiagnostics,
    pub initial_stitch_mismatch: DrapeStitchDiagnostics,
    pub final_penetration: Option<DrapePenetrationDiagnostics>,
    pub final_stitch_separation: Option<DrapeStitchDiagnostics>,
    pub final_strain: Option<DrapeStrainDiagnostics>,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub stitch_constraint_count: usize,
    /// Cross-seam bending-continuity hinges in the solver mesh (#71). Zero
    /// only when the garment has no stitch sets; the hinges compose with
    /// self-collision since #73.
    pub cross_seam_hinge_count: usize,
    pub closure_constraint_count: usize,
    /// Centre-edge vertices merged into shared solver particles across
    /// mirrored instances (#58); zero unless the closure mode is MirrorCentre
    /// and mirror pairs with centre edges are present.
    pub merged_centre_vertex_count: usize,
    pub closure_mode: DrapeClosureMode,
    pub closure_alignment_mean_mm: f64,
    pub closure_alignment_max_mm: f64,
    pub simulated_seconds: f64,
    pub final_max_velocity_mm_per_s: f64,
    pub incomplete_reason: Option<String>,
    pub failure_reason: Option<String>,
}

/// One draped piece instance in canonical millimetres. Positions align 1:1
/// with the source piece mesh vertex order of `source_piece_id`; UVs and
/// provenance therefore carry over from the N8 cloth artifact unchanged.
/// Mirrored instances reverse triangle winding per the N8 convention.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DrapedInstanceMesh {
    pub instance_id: String,
    pub source_piece_id: String,
    pub side: PreviewSide,
    pub mirrored_across_centre: bool,
    pub positions_mm: Vec<Vec3>,
    pub triangles: Vec<[usize; 3]>,
    pub uvs_mm: Vec<Vec2>,
    /// Warp (grainline) direction in flat-pattern UV space, unit length in
    /// the source piece rest frame (#34). UVs coincide with rest positions,
    /// so this single vector orients procedural weave rendering for the
    /// whole piece. Mirrored instances keep the source-frame axis: the UV
    /// mapping travels with the cloth, so weave appearance mirrors exactly
    /// like real mirror-cut fabric. Rendering-only data — never a solver
    /// input and excluded from physics cache identity by construction.
    #[serde(default)]
    pub warp_axis_uv: Vec2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GarmentDrapeArtifact {
    pub artifact_version: u32,
    pub canonical_units: String,
    pub instances: Vec<DrapedInstanceMesh>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
#[derive(Default)]
pub struct DrapeOptions {
    #[serde(default)]
    pub fabric: DrapeFabricSettings,
    #[serde(default)]
    pub solver: DrapeSolverSettings,
}

// ---------------------------------------------------------------------------
// Combined solver mesh construction
// ---------------------------------------------------------------------------

const MM_TO_M: f64 = 0.001;

struct InstanceRegion {
    instance_id: String,
    source_piece_id: String,
    side: PreviewSide,
    mirrored: bool,
    piece_index: usize,
    /// Combined-solver vertex index for every local piece vertex, in local
    /// order. Mirror-centre closure merges corresponding centre-edge vertices
    /// of mirrored instances into shared solver particles, so the mapping is
    /// not a contiguous range in general (#58).
    global_indices: Vec<u32>,
    vertex_count: usize,
}

/// Global stitch constraint endpoints in combined solver vertex order.
struct GlobalStitch {
    a: u32,
    b: u32,
    rest_length_m: f64,
    #[allow(dead_code)]
    role: String,
}

struct SolverMeshBuild {
    mesh: rapier_cloth_core::ClothMesh,
    regions: Vec<InstanceRegion>,
    stitches: Vec<GlobalStitch>,
    cross_seam_hinge_count: usize,
    closure_pair_count: usize,
    /// Centre-edge vertices merged into shared solver particles across
    /// mirrored instances (#58). Zero unless the closure mode is MirrorCentre.
    merged_centre_vertex_count: usize,
    material_mapping: Option<MaterialMapping>,
}

fn instance_side_present(
    artifact: &GarmentClothArtifact,
    piece_id: &str,
    side: PreviewSide,
) -> bool {
    artifact
        .instances
        .iter()
        .any(|instance| instance.source_piece_id == piece_id && instance.side == side)
}

/// Mean inverse-mass-weighted hinge gradient sum over the rest mesh. This
/// is the normalization reference for dimensionless bending numbers: XPBD
/// hinge constraints only respond to compliance near `alpha/h^2 ~ sum
/// w_i |grad_i|^2`, so the solver compliance is derived as
/// `B * h^2 * stat`, making one bending-number unit the yielding threshold
/// regardless of mesh resolution, density, or timestep.
pub(crate) fn hinge_bending_stat(
    mesh: &rapier_cloth_core::ClothMesh,
    surface_density_kg_per_m2: f64,
) -> f64 {
    let rest = mesh.rest_positions();
    let areas = mesh.vertex_areas();
    let inverse_masses: Vec<f64> = areas
        .iter()
        .map(|area| {
            let mass = surface_density_kg_per_m2 * area;
            if mass > 0.0 {
                1.0 / mass
            } else {
                0.0
            }
        })
        .collect();
    let mut total = 0.0;
    let mut count = 0usize;
    for hinge in mesh.hinges() {
        let ids = hinge.vertices.map(|i| i as usize);
        if let Some((_angle, gradients)) =
            rapier_cloth_core::constraints::bend::angle_and_gradients(ids.map(|i| rest[i]))
        {
            let sum: f64 = gradients
                .iter()
                .zip(ids)
                .map(|(g, i)| inverse_masses[i] * g.length_squared())
                .sum();
            total += sum;
            count += 1;
        }
    }
    if count == 0 {
        return 1.0;
    }
    total / count as f64
}

/// Nonlinear strain limiting rejection evidence, echoed in diagnostics (#32).
pub const STRAIN_LIMITING_NOTE: &str = "nonlinear strain limiting / yarn-lock is REJECTED for the selected solver with concrete evidence: XPBD edge compliance is constant per edge and baked into the immutable Arc-shared mesh at construction, and the only position override (set_positions) zeroes velocities and clears contact history, so a kernel-side projection pass cannot limit strain without corrupting solver dynamics. Fabric tensile response is linear-secant-fitted over the documented working strain range; behavior beyond the range is reported as mapping error by the swatch harness.";

/// Directional stretch interpolation over the angle theta between an edge
/// and the grainline warp axis: exact at the three measured directions
/// (warp at 0, weft at 90 degrees, bias at 45) and smooth in between. The
/// bias contribution vanishes along the principal directions because
/// sin^2(2 theta) is zero there and peaks at the bias angle.
fn directional_compliance(cos_sq: f64, alpha_w: f64, alpha_f: f64, alpha_b: f64) -> f64 {
    let sin_sq = 1.0 - cos_sq;
    let bias_weight = 4.0 * cos_sq * sin_sq;
    alpha_w * cos_sq + alpha_f * sin_sq + (alpha_b - (alpha_w + alpha_f) * 0.5) * bias_weight
}

/// Derived curve-to-solver mapping values, echoed in diagnostics so every
/// drape result states which calibration produced its solver parameters.
#[derive(Clone, Copy, Debug)]
pub struct MaterialMapping {
    pub warp_secant_compliance: f64,
    pub weft_secant_compliance: f64,
    pub bias_secant_compliance: f64,
    pub working_strain: f64,
}

/// Applies the kernel-owned material model to the solver mesh: per-edge
/// directional stretch scaling from the secant-fitted force-elongation
/// curves, and per-hinge directional bending scaling. This is the documented
/// curve-to-solver calibration: XPBD constraints are linear, so one secant
/// compliance per direction is fitted across the working strain range and
/// the swatch harness measures the residual error at every curve point.
pub(crate) fn apply_material_directional_scaling(
    mesh: &mut rapier_cloth_core::ClothMesh,
    material: &crate::material::FabricMaterial,
    positions: &[rapier_cloth_core::Vec3],
    axes: &[rapier_cloth_core::Vec3],
) -> KernelResult<MaterialMapping> {
    use std::collections::HashMap;
    let mapping = MaterialMapping {
        warp_secant_compliance: material
            .warp
            .secant_compliance(crate::material::WORKING_STRAIN),
        weft_secant_compliance: material
            .weft
            .secant_compliance(crate::material::WORKING_STRAIN),
        bias_secant_compliance: material
            .bias
            .secant_compliance(crate::material::WORKING_STRAIN),
        working_strain: crate::material::WORKING_STRAIN,
    };
    let (alpha_w, alpha_f, alpha_b) = (
        mapping.warp_secant_compliance,
        mapping.weft_secant_compliance,
        mapping.bias_secant_compliance,
    );

    // First-incident-face grainline axis per edge vertex pair, mirroring the
    // upstream helper's semantics so the directional frame is consistent.
    let mut edge_axis: HashMap<[u32; 2], rapier_cloth_core::Vec3> = HashMap::new();
    for (k, tri) in mesh.triangles().iter().enumerate() {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            edge_axis.entry([a.min(b), a.max(b)]).or_insert(axes[k]);
        }
    }
    let pos = positions.to_vec();
    let edge_axis_for_stretch = edge_axis.clone();
    mesh.scale_edge_compliance(move |edge| {
        let d =
            (pos[edge.vertices[1] as usize] - pos[edge.vertices[0] as usize]).normalize_or_zero();
        let key = [
            edge.vertices[0].min(edge.vertices[1]),
            edge.vertices[0].max(edge.vertices[1]),
        ];
        let cos_sq = match edge_axis_for_stretch.get(&key) {
            Some(axis) => axis.normalize_or_zero().dot(d).powi(2),
            None => 1.0,
        };
        let directional = directional_compliance(cos_sq, alpha_w, alpha_f, alpha_b);
        // The base compliance carried by the cloth material is the warp
        // value, so scales are dimensionless ratios relative to it. A zero
        // warp compliance makes every edge inextensible regardless of scale
        // in the upstream solver; the ratio is meaningless there and the
        // fallback keeps the constraint rigid uniformly.
        let scale = if alpha_w > 1.0e-12 {
            directional / alpha_w
        } else {
            1.0
        };
        scale.clamp(0.05, 20.0)
    })
    .map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected material directional stretch scaling: {error}"
        ))
    })?;

    // Directional bending: the fold axis of a hinge is its shared edge. The
    // upstream scaling multiplies bending *stiffness*, which for XPBD divides
    // the hinge's bend compliance; the base compliance is the warp value, so
    // scale = warp / directional gives effective compliance = directional.
    let pos = positions.to_vec();
    let c_wb = material.bending.warp_bending_number;
    let c_fb = material.bending.weft_bending_number;
    mesh.scale_hinge_stiffness(move |hinge| {
        let d =
            (pos[hinge.vertices[1] as usize] - pos[hinge.vertices[0] as usize]).normalize_or_zero();
        let key = [
            hinge.vertices[0].min(hinge.vertices[1]),
            hinge.vertices[0].max(hinge.vertices[1]),
        ];
        let cos_sq = match edge_axis.get(&key) {
            Some(axis) => axis.normalize_or_zero().dot(d).powi(2),
            None => 1.0,
        };
        let directional = c_wb * cos_sq + c_fb * (1.0 - cos_sq);
        if directional <= 1.0e-12 {
            return 1.0;
        }
        (c_wb / directional).clamp(0.05, 20.0)
    })
    .map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected material directional bending scaling: {error}"
        ))
    })?;

    Ok(mapping)
}

/// Builds vertex adjacency from a piece mesh's triangles, deterministically
/// ordered.
fn piece_adjacency(triangles: &[[usize; 3]]) -> BTreeMap<usize, Vec<usize>> {
    let mut adjacency: BTreeMap<usize, std::collections::BTreeSet<usize>> = BTreeMap::new();
    for triangle in triangles {
        for edge in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            adjacency.entry(edge.0).or_default().insert(edge.1);
            adjacency.entry(edge.1).or_default().insert(edge.0);
        }
    }
    adjacency
        .into_iter()
        .map(|(vertex, neighbors)| (vertex, neighbors.into_iter().collect()))
        .collect()
}

/// Picks the interior neighbor of seam-chain vertex `chain[index]` that
/// reaches deepest into the piece: the mesh neighbor off the seam chain with
/// the largest component perpendicular to the local seam tangent in flat
/// pattern space. Ties break toward the lower vertex index so the selection
/// is deterministic. Returns None when no interior neighbor exists.
fn select_interior_neighbor(
    uvs: &[Vec2],
    adjacency: &BTreeMap<usize, Vec<usize>>,
    chain: &[usize],
    index: usize,
) -> Option<usize> {
    let vertex = chain[index];
    let neighbors = adjacency.get(&vertex)?;
    let in_chain: std::collections::BTreeSet<usize> = chain.iter().copied().collect();
    let uv = uvs[vertex];
    let prev_uv = if index > 0 {
        Some(uvs[chain[index - 1]])
    } else {
        None
    };
    let next_uv = if index + 1 < chain.len() {
        Some(uvs[chain[index + 1]])
    } else {
        None
    };
    let tangent = match (prev_uv, next_uv) {
        (Some(p), Some(n)) => Vec2 {
            x: n.x - p.x,
            y: n.y - p.y,
        },
        (Some(p), None) => Vec2 {
            x: uv.x - p.x,
            y: uv.y - p.y,
        },
        (None, Some(n)) => Vec2 {
            x: n.x - uv.x,
            y: n.y - uv.y,
        },
        (None, None) => Vec2 { x: 0.0, y: 0.0 },
    };
    let tangent_len = (tangent.x * tangent.x + tangent.y * tangent.y).sqrt();
    let mut best: Option<(f64, usize)> = None;
    for &neighbor in neighbors {
        if in_chain.contains(&neighbor) {
            continue;
        }
        let delta = Vec2 {
            x: uvs[neighbor].x - uv.x,
            y: uvs[neighbor].y - uv.y,
        };
        let depth = if tangent_len > 1e-9 {
            (tangent.x * delta.y - tangent.y * delta.x).abs() / tangent_len
        } else {
            (delta.x * delta.x + delta.y * delta.y).sqrt()
        };
        let dominated = match best {
            Some((best_depth, best_neighbor)) => {
                depth < best_depth - 1e-9
                    || ((depth - best_depth).abs() <= 1e-9 && neighbor >= best_neighbor)
            }
            None => false,
        };
        if best.is_none() || !dominated {
            best = Some((depth, neighbor));
        }
    }
    best.map(|(_, neighbor)| neighbor)
}

/// Cross-seam bending continuity (#71). Stitches join corresponding seam
/// vertices of different pieces as distance constraints, but the topology
/// constructor only creates bending hinges between triangles sharing a mesh
/// edge - and stitched pieces share no mesh topology. Every stitch line is
/// therefore a zero-resistance crease line, which buckles into sharp fins at
/// equilibrium. The vendored solver's `add_hinges` closes the gap: explicit
/// hinges span each seam segment with the pieces' interior vertices as
/// opposites and rest angle zero (pressed-flat memory).
///
/// Distance-constraint braces were tried first (v1/v2): they cannot
/// distinguish smooth body curvature from sharp creasing - both compress
/// cross-seam distances - and the residual compression fought stitch closure
/// (separation p95 degraded 2.5mm to 4-6mm). Dihedral hinges resist angle
/// deviation only, which is the physically correct bending response. Dart
/// stitch sets are excluded: their closed rest geometry is the folded intake
/// wedge rather than the pressed-open plane and needs separate treatment.
/// Fraction of the hinge correction applied per iteration for cross-seam
/// hinges (#71). XPBD compliance is negligible at cloth-like inverse masses,
/// so hinges are effectively rigid regardless of compliance: fully
/// projecting cross-seam hinges flattens the seam against the body
/// curvature the garment needs, holding stitches open. The projection
/// fraction is the mass-independent softness control: corrections still
/// accumulate over the 32 iterations per substep, so sharp creases are
/// corrected while gentle body-conforming curvature survives. See
/// docs/evidence/71-seam-bending/ for the calibration measurements.
const SEAM_HINGE_PROJECTION_FRACTION: f64 = 0.3;
/// Angular deadzone for cross-seam hinges (#71). Torso-scale curvature at
/// the side seam spreads over the ~24mm seam segments as roughly 15-25 deg
/// per hinge, but locally sharper hip curvature reaches ~35 deg; the crease
/// artifacts concentrate 60-150 deg in single hinges. 45 deg (pi/4)
/// passes all conforming curvature untouched while still collapsing every
/// measured crease. Calibration evidence: docs/evidence/71-seam-bending/ -
/// weaker hinges also preserve garment fit (strong configs displaced the
/// waistband 40-50 mm and re-creased the shoulders through the displaced
/// fit), so the correct value is the weakest hinge that corrects creases.
const SEAM_HINGE_DEADZONE_RADIANS: f64 = std::f64::consts::FRAC_PI_4;

struct SeamHinge {
    /// Seam-chain vertex of the A piece at the segment start (local index).
    a_seam: usize,
    /// Seam-chain vertex of the A piece at the segment end (local index).
    a_next: usize,
    /// Interior neighbor of `a_seam` inside the A piece (local index).
    a_interior: usize,
    /// Interior neighbor of the matched B seam vertex inside B (local index).
    b_interior: usize,
}

/// Computes the cross-seam hinge template for one stitch set in piece-local
/// vertex indices. Empty for dart sets and degenerate seams.
fn seam_hinge_template(
    artifact: &GarmentClothArtifact,
    set: &crate::cloth::ClothStitchSet,
) -> KernelResult<Vec<SeamHinge>> {
    // Dart sets are excluded: the dart line is structural shaping - in the
    // sewn garment it curves with the bust rather than pressing flat-open,
    // so flat-memory hinges would fight the garment's three-dimensional
    // shaping. Side and shoulder seams are the crease-artifact sites.
    if set.dart_tip_point.is_some() || set.pairs.len() < 2 {
        return Ok(Vec::new());
    }
    let piece_a = artifact
        .pieces
        .iter()
        .find(|piece| piece.piece_id == set.a_piece_id)
        .ok_or_else(|| {
            KernelError::validation(format!(
                "Stitch set references missing piece \"{}\"",
                set.a_piece_id
            ))
        })?;
    let piece_b = artifact
        .pieces
        .iter()
        .find(|piece| piece.piece_id == set.b_piece_id)
        .ok_or_else(|| {
            KernelError::validation(format!(
                "Stitch set references missing piece \"{}\"",
                set.b_piece_id
            ))
        })?;
    let a_chain: Vec<usize> = set.pairs.iter().map(|pair| pair.a_vertex).collect();
    let b_chain: Vec<usize> = set.pairs.iter().map(|pair| pair.b_vertex).collect();
    let adjacency_a = piece_adjacency(&piece_a.triangles);
    let adjacency_b = piece_adjacency(&piece_b.triangles);
    let mut hinges = Vec::new();
    for index in 0..set.pairs.len() - 1 {
        let (Some(a_interior), Some(b_interior)) = (
            select_interior_neighbor(&piece_a.uvs_mm, &adjacency_a, &a_chain, index),
            select_interior_neighbor(&piece_b.uvs_mm, &adjacency_b, &b_chain, index),
        ) else {
            continue;
        };
        hinges.push(SeamHinge {
            a_seam: a_chain[index],
            a_next: a_chain[index + 1],
            a_interior,
            b_interior,
        });
    }
    Ok(hinges)
}

fn build_solver_mesh(
    artifact: &GarmentClothArtifact,
    fabric: &DrapeFabricSettings,
    closure_mode: DrapeClosureMode,
) -> KernelResult<SolverMeshBuild> {
    use rapier_cloth_core::{mesh::Stitch as RapierStitch, ClothMesh as RapierClothMesh};

    // Mirror-centre merge sets (#58): when the closure mode is MirrorCentre,
    // corresponding centre-edge vertices of mirrored instances become shared
    // solver particles. Triangles from both instances then share real edges
    // across the centre line, so bending hinges span the junction and the
    // finished garment hoop is continuous cloth - which it physically is once
    // sewn or zipped closed. Positional closure ties alone transmit membrane
    // tension but no bending continuity, which concentrated hoop ease into a
    // sharp ridge exactly at the centre lines.
    let mut merge_sets: BTreeMap<usize, std::collections::BTreeSet<usize>> = BTreeMap::new();
    if closure_mode == DrapeClosureMode::MirrorCentre {
        for (piece_index, piece) in artifact.pieces.iter().enumerate() {
            if !piece.mirror_pair {
                continue;
            }
            let has_right = instance_side_present(artifact, &piece.piece_id, PreviewSide::Right);
            let has_left = instance_side_present(artifact, &piece.piece_id, PreviewSide::Left);
            if !has_right || !has_left {
                continue;
            }
            let locals: std::collections::BTreeSet<usize> = centre_features(piece)
                .into_iter()
                .flat_map(|feature| centre_edge_vertices(piece, feature))
                .collect();
            if !locals.is_empty() {
                merge_sets.insert(piece_index, locals);
            }
        }
    }

    let mut positions: Vec<rapier_cloth_core::Vec3> = Vec::new();
    let mut triangles = Vec::new();
    let mut axes = Vec::new();
    let mut regions = Vec::new();
    let mut region_by_instance = BTreeMap::new();
    // Shared solver vertex index for merged (piece_index, local) keys.
    let mut merged_index_of: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    let mut merged_centre_vertex_count = 0usize;
    for instance in &artifact.instances {
        let piece_index = artifact
            .pieces
            .iter()
            .position(|piece| piece.piece_id == instance.source_piece_id)
            .ok_or_else(|| {
                KernelError::validation(format!(
                    "Cloth instance \"{}\" references an unknown piece",
                    instance.instance_id
                ))
            })?;
        let piece = &artifact.pieces[piece_index];
        let merge_set = merge_sets.get(&piece_index);
        // Rest positions of mirrored instances are reflected through the
        // piece centre line (#58). Once mirrored halves share solver
        // particles, the rest mesh must represent continuous cloth: an
        // unreflected copy would overlap the unmirrored half exactly, and the
        // dihedral rest angle across the merged centre hinge would be pi
        // (back-to-back coincident) instead of 0 (flat continuation) - the
        // bending constraint would actively fold the centre line rather than
        // keep it continuous. Reflection is rigid, so edge rest lengths,
        // areas, and intra-instance hinge angles are unchanged; centre-line
        // vertices lie on the reflection line and are invariant. The transform
        // applies only where merging actually participates, so garments and
        // closure modes without shared centre particles are bitwise unchanged.
        let reflect = instance.mirrored_across_centre && merge_set.is_some();
        let rest_position = |position: &crate::geometry::Vec2| {
            if reflect {
                let relative = crate::geometry::sub(*position, piece.centre_point);
                let u = crate::geometry::dot(relative, piece.horizontal_axis);
                crate::geometry::sub(
                    *position,
                    crate::geometry::scale(piece.horizontal_axis, 2.0 * u),
                )
            } else {
                *position
            }
        };
        let mut global_indices = Vec::with_capacity(piece.positions_mm.len());
        for (local, position) in piece.positions_mm.iter().enumerate() {
            let merge_key = merge_set
                .filter(|set| set.contains(&local))
                .map(|_| (piece_index, local));
            if let Some(key) = merge_key {
                if let Some(existing) = merged_index_of.get(&key) {
                    global_indices.push(*existing);
                    continue;
                }
            }
            let fresh = positions.len() as u32;
            let rest = rest_position(position);
            positions.push(rapier_cloth_core::Vec3::new(
                rest.x * MM_TO_M,
                rest.y * MM_TO_M,
                0.0,
            ));
            if let Some(key) = merge_key {
                merged_index_of.insert(key, fresh);
                merged_centre_vertex_count += 1;
            }
            global_indices.push(fresh);
        }
        // Mirrored instances reverse triangle winding in the solver mesh.
        // Physically the mirrored half is the flat piece reflected through the
        // centre line, so reflection-corrected winding is what keeps surface
        // orientation consistent in world space; rapier-cloth-core requires
        // consistent winding mesh-wide, and this matters structurally once
        // mirrored instances share edges across merged centre lines. Within a
        // consistently-wound connected patch winding orientation is otherwise
        // behaviorally neutral for the solver constraints. Like the rest
        // reflection, the flip applies only where merging participates.
        let mirrored = instance.mirrored_across_centre && merge_set.is_some();
        triangles.extend(piece.triangles.iter().map(|triangle| {
            let a = global_indices[triangle[0]];
            let b = global_indices[triangle[1]];
            let c = global_indices[triangle[2]];
            if mirrored {
                [a, c, b]
            } else {
                [a, b, c]
            }
        }));
        // Directional material axes transform with the geometry (#32
        // negative cases): a mirrored fabric piece has mirrored anisotropy,
        // which is the physically correct transformation, so the axis vectors
        // reflect through the centre line exactly like positions do. Without
        // this, off-axis grainlines would silently reverse their directional
        // behavior relative to the cloth piece. Warp/weft responses are
        // sign-symmetric and unaffected either way; bias is not.
        axes.extend(piece.material_axes.iter().map(|axis| {
            let reflected = if reflect {
                let u = crate::geometry::dot(*axis, piece.horizontal_axis);
                crate::geometry::sub(
                    *axis,
                    crate::geometry::scale(piece.horizontal_axis, 2.0 * u),
                )
            } else {
                *axis
            };
            rapier_cloth_core::Vec3::new(reflected.x, reflected.y, 0.0)
        }));
        region_by_instance.insert(instance.instance_id.clone(), regions.len());
        regions.push(InstanceRegion {
            instance_id: instance.instance_id.clone(),
            source_piece_id: instance.source_piece_id.clone(),
            side: instance.side,
            mirrored: instance.mirrored_across_centre,
            piece_index,
            global_indices,
            vertex_count: piece.positions_mm.len(),
        });
    }

    let scaling_positions = positions.clone();
    let scaling_axes = axes.clone();
    let mut mesh = RapierClothMesh::new(positions, triangles).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected the combined drape topology: {error}"
        ))
    })?;
    mesh.set_material_axes(Some(axes)).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected drape material axes: {error}"
        ))
    })?;
    let effective_material = fabric.effective_material();
    let material_mapping = if let Some(material) = effective_material.as_ref() {
        Some(apply_material_directional_scaling(
            &mut mesh,
            material,
            &scaling_positions,
            &scaling_axes,
        )?)
    } else {
        mesh.scale_edge_compliance_by_material_axes(
            fabric.warp_stretch_scale,
            fabric.weft_stretch_scale,
        )
        .map_err(|error| {
            KernelError::validation(format!(
                "rapier-cloth-core rejected drape directional stretch scaling: {error}"
            ))
        })?;
        None
    };

    let mut stitches = Vec::new();
    let mut rapier_stitches = Vec::new();
    let mut stitch_pair_seen: std::collections::BTreeSet<[u32; 2]> =
        std::collections::BTreeSet::new();
    let mut seam_hinges: Vec<rapier_cloth_core::mesh::Hinge> = Vec::new();
    let disabled_roles: Vec<String> = std::env::var("DAISY_DISABLE_STITCH_ROLES")
        .map(|value| {
            value
                .split(',')
                .map(|role| role.trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    for set in &artifact.stitch_sets {
        if disabled_roles.iter().any(|role| role == &set.role) {
            continue;
        }
        if !set.instantiate_for_mirror_pairs {
            return Err(KernelError::validation(format!(
                "Stitch set {:?} does not declare mirror instantiation; the drape solver requires explicit per-instance correspondence",
                set.role
            )));
        }
        // Hinges compose with self-collision (#73): contact-aware yielding
        // keeps the composition intersection-safe, and the percentile rest
        // criterion treats the trapped-vertex jitter at the interleaving
        // front as the numerical noise it is rather than garment motion.
        let hinge_template = if std::env::var("DAISY_DISABLE_HINGES").is_ok() {
            Vec::new()
        } else {
            seam_hinge_template(artifact, set)?
        };
        for side in [PreviewSide::Right, PreviewSide::Left] {
            if !instance_side_present(artifact, &set.a_piece_id, side) {
                continue;
            }
            if !instance_side_present(artifact, &set.b_piece_id, side) {
                return Err(KernelError::validation(format!(
                    "Stitch set {:?} is instantiated on the {:?} side for piece \"{}\" but piece \"{}\" has no matching instance",
                    set.role, side, set.a_piece_id, set.b_piece_id
                )));
            }
            let a_instance = format!("{}-{}", set.a_piece_id, side_name(side));
            let b_instance = format!("{}-{}", set.b_piece_id, side_name(side));
            let a_region = region_by_instance
                .get(&a_instance)
                .map(|index| &regions[*index])
                .ok_or_else(|| {
                    KernelError::validation(format!(
                        "Stitch set references missing cloth instance \"{a_instance}\""
                    ))
                })?;
            let b_region = region_by_instance
                .get(&b_instance)
                .map(|index| &regions[*index])
                .ok_or_else(|| {
                    KernelError::validation(format!(
                        "Stitch set references missing cloth instance \"{b_instance}\""
                    ))
                })?;
            for pair in &set.pairs {
                if pair.a_vertex >= a_region.vertex_count || pair.b_vertex >= b_region.vertex_count
                {
                    return Err(KernelError::validation(format!(
                        "Stitch pair in {:?} references a vertex outside its piece mesh",
                        set.role
                    )));
                }
                let a = a_region.global_indices[pair.a_vertex];
                let b = b_region.global_indices[pair.b_vertex];
                let rest_length_m = pair.rest_length_mm * MM_TO_M;
                stitch_pair_seen.insert([a.min(b), a.max(b)]);
                stitches.push(GlobalStitch {
                    a,
                    b,
                    rest_length_m,
                    role: set.role.clone(),
                });
                rapier_stitches.push(RapierStitch {
                    vertices: [a, b],
                    rest_length: rest_length_m,
                    compliance: None,
                });
            }
            // Cross-seam bending-continuity hinges (#71): the seam itself is
            // continuous cloth once sewn, so folding across the stitch line
            // must cost energy. Hinges are the correct primitive: they resist
            // dihedral deviation only, so gentle body curvature (small angle
            // per row) passes while sharp creases are corrected - unlike
            // distance braces, which cannot distinguish curvature from
            // compression and fought seam closure in the v1/v2 experiments.
            // Each hinge spans one seam segment using the A-side edge, with
            // the interior neighbors of the segment start as opposite
            // vertices; rest angle zero is the pressed-flat memory.
            for hinge in &hinge_template {
                if hinge.a_seam >= a_region.vertex_count
                    || hinge.a_next >= a_region.vertex_count
                    || hinge.a_interior >= a_region.vertex_count
                    || hinge.b_interior >= b_region.vertex_count
                {
                    continue;
                }
                let verts = [
                    a_region.global_indices[hinge.a_seam],
                    a_region.global_indices[hinge.a_next],
                    a_region.global_indices[hinge.a_interior],
                    b_region.global_indices[hinge.b_interior],
                ];
                let mut unique = verts;
                unique.sort();
                if unique.windows(2).any(|w| w[0] == w[1]) {
                    continue;
                }
                seam_hinges.push(rapier_cloth_core::mesh::Hinge {
                    vertices: verts,
                    rest_angle: 0.0,
                    stiffness_scale: 1.0,
                    projection_scale: Some(SEAM_HINGE_PROJECTION_FRACTION),
                    deadzone: Some(SEAM_HINGE_DEADZONE_RADIANS),
                    yields_to_contact: true,
                });
            }
        }
    }
    let mut closure_pair_count = 0usize;
    if closure_mode == DrapeClosureMode::MirrorCentre {
        for piece in &artifact.pieces {
            if !piece.mirror_pair {
                continue;
            }
            let has_left = artifact.instances.iter().any(|instance| {
                instance.source_piece_id == piece.piece_id && instance.side == PreviewSide::Left
            });
            if !has_left {
                continue;
            }
            let right_instance = format!("{}-right", piece.piece_id);
            let left_instance = format!("{}-left", piece.piece_id);
            let right_region = region_by_instance
                .get(&right_instance)
                .map(|index| &regions[*index]);
            let left_region = region_by_instance
                .get(&left_instance)
                .map(|index| &regions[*index]);
            let (Some(right_region), Some(left_region)) = (right_region, left_region) else {
                continue;
            };
            let centre_vertices: Vec<usize> = centre_features(piece)
                .into_iter()
                .flat_map(|feature| centre_edge_vertices(piece, feature))
                .collect();
            for local in centre_vertices {
                if local >= right_region.vertex_count {
                    continue;
                }
                let a = right_region.global_indices[local];
                let b = left_region.global_indices[local];
                if a == b {
                    // Merged into one solver particle (#58): continuity is
                    // structural, no positional tie is needed or meaningful.
                    closure_pair_count += 1;
                    continue;
                }
                let rest_length_m = 0.001;
                stitches.push(GlobalStitch {
                    a,
                    b,
                    rest_length_m,
                    role: "closure".to_string(),
                });
                rapier_stitches.push(RapierStitch {
                    vertices: [a, b],
                    rest_length: rest_length_m,
                    compliance: None,
                });
                closure_pair_count += 1;
            }
        }
    }

    mesh.add_stitches(rapier_stitches).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected drape stitch correspondence: {error}"
        ))
    })?;
    let cross_seam_hinge_count = seam_hinges.len();
    mesh.add_hinges(seam_hinges).map_err(|error| {
        KernelError::validation(format!(
            "rapier-cloth-core rejected drape cross-seam hinges: {error}"
        ))
    })?;

    Ok(SolverMeshBuild {
        mesh,
        regions,
        stitches,
        cross_seam_hinge_count,
        closure_pair_count,
        merged_centre_vertex_count,
        material_mapping,
    })
}

fn side_name(side: PreviewSide) -> &'static str {
    match side {
        PreviewSide::Right => "right",
        PreviewSide::Left => "left",
    }
}

// ---------------------------------------------------------------------------
// Solid-form collision adapter (kernel-owned ContactSource)
// ---------------------------------------------------------------------------

/// Particle-level contact source against the N8 solid dress form. The form is
/// static, so surface velocity is zero and discrete queries with the small
/// solver timestep are sufficient for this phase; continuous collision is
/// documented as deferred rather than silently assumed. The clearance query is
/// the exact-sign/level-set model documented in N8 (ray-based magnitude on
/// sloped portions), and contact normals are the deterministic numeric
/// gradient of that clearance field.
struct FormContactSource<'a> {
    form: &'a DressForm,
    friction: f64,
    activation_margin_m: f64,
}

fn form_clearance_mm(form: &DressForm, point_mm: Vec3) -> KernelResult<f64> {
    Ok(form.collision_query(point_mm)?.clearance_mm)
}

/// Outward unit normal of the form clearance field at a point, in form/world
/// axes. Deterministic central differences; falls back to the horizontal
/// radial direction and then to vertical when the local gradient degenerates
/// (for example exactly on the centre axis).
fn form_contact_normal(form: &DressForm, point_mm: Vec3) -> KernelResult<rapier_cloth_core::Vec3> {
    const EPSILON_MM: f64 = 0.5;
    let component = |axis: usize| -> KernelResult<f64> {
        let mut plus = point_mm;
        let mut minus = point_mm;
        match axis {
            0 => {
                plus.x += EPSILON_MM;
                minus.x -= EPSILON_MM;
            }
            1 => {
                plus.y += EPSILON_MM;
                minus.y -= EPSILON_MM;
            }
            _ => {
                plus.z += EPSILON_MM;
                minus.z -= EPSILON_MM;
            }
        }
        Ok((form_clearance_mm(form, plus)? - form_clearance_mm(form, minus)?) / (2.0 * EPSILON_MM))
    };
    let gradient = [component(0)?, component(1)?, component(2)?];
    let length =
        (gradient[0] * gradient[0] + gradient[1] * gradient[1] + gradient[2] * gradient[2]).sqrt();
    if length.is_finite() && length > 1.0e-9 {
        return Ok(rapier_cloth_core::Vec3::new(
            gradient[0] / length,
            gradient[1] / length,
            gradient[2] / length,
        ));
    }
    let radial = (point_mm.x * point_mm.x + point_mm.y * point_mm.y).sqrt();
    if radial > 1.0e-9 {
        return Ok(rapier_cloth_core::Vec3::new(
            point_mm.x / radial,
            point_mm.y / radial,
            0.0,
        ));
    }
    Ok(rapier_cloth_core::Vec3::new(0.0, 0.0, 1.0))
}

impl rapier_cloth_core::ContactSource for FormContactSource<'_> {
    fn contacts(
        &mut self,
        _previous: &[rapier_cloth_core::Vec3],
        positions: &[rapier_cloth_core::Vec3],
        radius: rapier_cloth_core::Real,
        _stage: rapier_cloth_core::ContactStage,
        out: &mut Vec<rapier_cloth_core::Contact>,
    ) -> Result<(), rapier_cloth_core::ClothError> {
        for (index, position) in positions.iter().enumerate() {
            let point_mm = Vec3::new(
                position.x * 1000.0,
                position.y * 1000.0,
                position.z * 1000.0,
            );
            let result = self
                .form
                .collision_query(point_mm)
                .map_err(|error| rapier_cloth_core::ClothError::External(error.to_string()))?;
            let clearance_m = result.clearance_mm * MM_TO_M;
            if clearance_m >= radius + self.activation_margin_m {
                continue;
            }
            let normal = form_contact_normal(self.form, point_mm)
                .map_err(|error| rapier_cloth_core::ClothError::External(error.to_string()))?;
            // The constraint plane sits on the form surface below the particle
            // along the outward normal, keeping the particle radius of cloth
            // midsurface above it.
            let point = *position - normal * clearance_m;
            out.push(rapier_cloth_core::Contact {
                key: rapier_cloth_core::ContactKey {
                    particle: index as u32,
                    external: 0,
                    feature: 0,
                },
                normal,
                point,
                surface_velocity: rapier_cloth_core::Vec3::ZERO,
                friction: self.friction,
            });
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Job construction, staging, and stepwise driver
// ---------------------------------------------------------------------------

const GRAVITY_M_PER_S2: f64 = 9.81;

/// Iteration budget for activation-time crossing repair (#33). Measured
/// evidence: residual dressed-state crossings are shallow and clear within
/// one or two passes; a budget of 32 only engages on pathological geometry,
/// where failure is reported rather than silently absorbed.
const SELF_COLLISION_REPAIR_BUDGET: usize = 32;

/// Substeps over which self-collision thickness ramps from near zero to the
/// physical value after activation (#33). 240 substeps is half a simulated
/// second at 480 Hz — long enough for damping to absorb the separation
/// transient quasi-statically, short enough to leave most of the settle
/// budget for equilibrium at full thickness.
const SELF_COLLISION_RAMP_STEPS: usize = 240;
/// Steps over which the blend targets fade out after the thickness ramp
/// completes (#73). The repaired configuration is not a force equilibrium
/// of the cloth system: instant release converts the stored strain to a
/// 100-850 mm/s avalanche in one substep (measured), which is the
/// deterministic re-excitation event behind the metastable-equilibrium
/// failure of the hinge x self-collision composition. Fading target
/// compliance geometrically releases the same strain quasi-statically:
/// contacts engage incrementally as the hold weakens, and no substep ever
/// sees a large force discontinuity. 120 steps multiplies compliance by
/// ~1.08^120 (four orders of magnitude), effectively full release.
const SELF_COLLISION_RELEASE_FADE_STEPS: usize = 120;

/// Fraction of particles that must sit below the velocity threshold for the
/// garment to count as at rest (#73). 0.99 admits the trapped-vertex jitter
/// of the deepest compression contacts - a few vertices in a garment-scale
/// mesh - while any distributed motion (avalanche phases measure 3-33 mm/s
/// at this percentile, versus 0.5-0.8 in genuine quiet) still blocks the
/// gate.
const EQUILIBRIUM_REST_PERCENTILE: f64 = 0.99;

/// Velocity below which all but the fastest fraction of particles move:
/// the garment rest statistic for equilibrium detection (#73).
fn percentile_velocity(cloth: &rapier_cloth_core::Cloth, fraction: f64) -> f64 {
    let mut speeds: Vec<f64> = cloth
        .velocities()
        .iter()
        .map(|velocity| velocity.length())
        .collect();
    speeds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if speeds.is_empty() {
        return 0.0;
    }
    let index = ((speeds.len() - 1) as f64 * fraction).round() as usize;
    speeds[index.min(speeds.len() - 1)]
}

/// Coulomb friction while a self-collision garment dresses, separates, and
/// releases (#73). Compressed cloth layering is stick-slip at realistic
/// fabric friction: the XPBD model lacks the internal hysteresis that lets
/// real fabric dissipate slip energy, so interleaved garments avalanche
/// episodically and never reach static quiet (measured: sustained 100-850
/// mm/s events at friction 0.5; dose-response confirmed across 0.05/0.5/2.0).
/// Near-zero friction lets layers slide into low-energy configurations the
/// way hand-adjusted dressing does. A state at rest under low friction
/// remains at rest when friction rises  -  friction can only resist motion  -
/// so the equilibrium reached this way is a valid equilibrium of the real
/// system; nominal friction is restored over the post-release ramp window
/// before the artifact is captured.
const SELF_COLLISION_SEPARATION_FRICTION: f64 = 0.05;

/// Starting thickness as a fraction of the physical value. Nonzero so the
/// contact machinery exercises the full code path from the first protected
/// substep; small enough that only nearly touching cloth engages.
const SELF_COLLISION_RAMP_START_FRACTION: f64 = 0.02;

/// Substeps over which displaced vertices are pulled to repaired positions
/// by linearly moving compliant targets (#33). 120 substeps is a quarter
/// simulated second at 480 Hz; the worst-case repair displacement of a few
/// millimetres then moves vertices at single-digit mm/s, deep inside the
/// quasi-static regime the settle stage already uses.
const SELF_COLLISION_BLEND_STEPS: usize = 120;

/// Maximum garment velocity for self-collision activation, in millimetres
/// per second. 50 mm/s moves cloth 0.1 mm per 480 Hz substep — twenty times
/// under the contact thickness — and the measured settle trace drops below
/// this level within a few dozen substeps while the garment continues its
/// quasi-static settling.
const SELF_COLLISION_ACTIVATION_MAX_VELOCITY_MM_PER_S: f64 = 50.0;

/// Minimum substeps after the settle-stage boundary before self-collision
/// may activate. The boundary transition is intrinsically violent (measured
/// 2738 mm/s in the unprotected baseline as the final dressing pins release),
/// and collision protection cannot survive activation into travel of several
/// millimetres per substep; the violence decays within a few dozen substeps.
const SELF_COLLISION_SETTLE_DELAY_STEPS: usize = 60;

/// Per-iteration push-apart distance for activation repair, in metres. Half
/// the contact thickness keeps the correction within the contact activation
/// margin so the first protected substep does not fight the repair, with a
/// floor that separates barely-touching geometry in few iterations.
fn self_collision_repair_step_m(fabric: &DrapeFabricSettings) -> f64 {
    (fabric.effective_contact_thickness_mm() * 0.5).max(0.5) * 0.001
}

/// Upstream default collision budgets scaled by the solver quality control.
fn scaled_collision_limits(scale: f64) -> rapier_cloth_core::CollisionLimits {
    let defaults = rapier_cloth_core::CollisionLimits::default();
    let scaled = |value: usize| ((value as f64) * scale).round().max(1.0) as usize;
    rapier_cloth_core::CollisionLimits {
        candidate_pairs: scaled(defaults.candidate_pairs),
        retained_contacts: scaled(defaults.retained_contacts),
        ccd_checks: scaled(defaults.ccd_checks),
    }
}
/// Initial placement interpenetration beyond this depth is treated as an
/// unrecoverable dressing failure rather than silently exploding.
const MAX_INITIAL_PENETRATION_MM: f64 = 100.0;

/// Boundary vertices of the mirror-closure edge in flat y order. Selection is
/// geometric: the mirror-pair construction places the closure edge on the
/// piece centre line, so the true edge vertices are boundary vertices whose
/// flat horizontal distance from the centre line stays within a small
/// tolerance of the line measured at the named centre feature points. Feature
/// roles alone cannot select these vertices: endpoint role inheritance
/// contaminates hem and waistline vertices with centre roles.
fn centre_edge_vertices(piece: &crate::cloth::ClothPieceMesh, feature: &str) -> Vec<usize> {
    use crate::cloth::ClothVertexKind;
    let horizontal = piece.horizontal_axis;
    let u_of = |index: usize| {
        crate::geometry::dot(
            crate::geometry::sub(piece.positions_mm[index], piece.centre_point),
            horizontal,
        )
    };
    // Reference line position from the named centre feature points; these are
    // the documented drafting endpoints of the closure edge.
    let mut named: Vec<f64> = piece
        .vertex_provenance
        .iter()
        .enumerate()
        .filter(|(_, provenance)| {
            provenance.point_name.is_some()
                && provenance.feature_roles.iter().any(|role| role == feature)
        })
        .map(|(index, _)| u_of(index))
        .collect();
    if named.is_empty() {
        return Vec::new();
    }
    named.sort_by(f64::total_cmp);
    let line_u = named[named.len() / 2];
    const LINE_TOLERANCE_MM: f64 = 2.0;
    let mut vertices: Vec<(f64, usize)> = piece
        .vertex_provenance
        .iter()
        .enumerate()
        .filter(|(index, provenance)| {
            matches!(
                provenance.kind,
                ClothVertexKind::Boundary | ClothVertexKind::BoundaryFeature
            ) && provenance.feature_roles.iter().any(|role| role == feature)
                && (u_of(*index) - line_u).abs() <= LINE_TOLERANCE_MM
        })
        .map(|(index, _)| (piece.positions_mm[index].y, index))
        .collect();
    vertices.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    vertices.dedup_by_key(|(_, index)| *index);
    vertices.into_iter().map(|(_, index)| index).collect()
}

/// Centre closure features present on either mirror half of a piece, in
/// deterministic order.
fn centre_features(piece: &crate::cloth::ClothPieceMesh) -> Vec<&'static str> {
    let mut features = Vec::new();
    for feature in ["centre-back", "centre-front"] {
        if !centre_edge_vertices(piece, feature).is_empty() {
            features.push(feature);
        }
    }
    features
}

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// Stitch-anchored initial placement for attached component pieces. Ring
/// stitch correspondence pairs cap vertices with host armscye vertices whose
/// pieces are already placed, so the cap seeds onto the armhole ring exactly
/// where the stitches pull it; the rest of the component hangs below its
/// nearest cap anchor by its flat distance from the cap edge, producing a
/// hanging tube with the armhole ring as cross-section. Returns kernel-space
/// (millimetre) positions per local vertex, or None when the piece has no
/// ring correspondence - callers fall back to geometric wrapping.
fn seed_component_positions(
    artifact: &crate::cloth::GarmentClothArtifact,
    build: &SolverMeshBuild,
    placed: &[rapier_cloth_core::Vec3],
    region: &InstanceRegion,
    piece: &crate::cloth::ClothPieceMesh,
    piece_assembly: &crate::assemble::PieceAssembly,
    form: &DressForm,
) -> Option<Vec<Vec3>> {
    use crate::assemble::PairingRule;
    // Ring roles from the extraction table; the cap span is the piece's span
    // carrying one of those roles.
    let ring_roles: Vec<&str> = crate::assemble::SEAM_ROLES
        .iter()
        .filter(|spec| spec.pairing == PairingRule::Ring)
        .map(|spec| spec.role)
        .collect();
    let cap_span = piece_assembly
        .seam_spans
        .iter()
        .find(|span| ring_roles.contains(&span.role.as_str()))?;
    let cap_polyline = &cap_span.flat_polyline;
    if cap_polyline.len() < 2 {
        return None;
    }
    let mut cap_arcs = Vec::with_capacity(cap_polyline.len());
    cap_arcs.push(0.0);
    for index in 1..cap_polyline.len() {
        cap_arcs.push(
            cap_arcs[index - 1]
                + crate::geometry::dist(cap_polyline[index], cap_polyline[index - 1]),
        );
    }

    // Anchor table: cap arc position to the placed host position, gathered
    // across every ring stitch set joining this piece to a host. Stitch pair
    // orientation puts the cap on side a by construction, but the lookup is
    // defensive in both directions.
    let mut anchors: Vec<(f64, Vec3)> = Vec::new();
    for set in &artifact.stitch_sets {
        if !ring_roles.contains(&set.role.as_str()) {
            continue;
        }
        let cap_is_a = set.a_piece_id == piece.piece_id;
        let cap_is_b = set.b_piece_id == piece.piece_id;
        if !cap_is_a && !cap_is_b {
            continue;
        }
        let host_piece_id = if cap_is_a {
            set.b_piece_id.clone()
        } else {
            set.a_piece_id.clone()
        };
        let Some(host_region) = build.regions.iter().find(|candidate| {
            candidate.source_piece_id == host_piece_id && candidate.side == region.side
        }) else {
            continue;
        };
        for pair in &set.pairs {
            let (cap_arc, host_vertex) = if cap_is_a {
                (pair.a_arc_mm, pair.b_vertex)
            } else {
                (pair.b_arc_mm, pair.a_vertex)
            };
            let global = *host_region.global_indices.get(host_vertex)? as usize;
            anchors.push((cap_arc, solver_to_kernel(placed[global])));
        }
    }
    if anchors.len() < 2 {
        return None;
    }
    anchors.sort_by(|a, b| a.0.total_cmp(&b.0));
    anchors.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-6);
    if std::env::var("DAISY_DEBUG_STITCHES").is_ok() {
        if let (Some(first), Some(last)) = (anchors.first(), anchors.last()) {
            eprintln!(
                "anchors n={} first arc {:.1} at ({:.0},{:.0},{:.0}) last arc {:.1} at ({:.0},{:.0},{:.0})",
                anchors.len(),
                first.0, first.1.x, first.1.y, first.1.z,
                last.0, last.1.x, last.1.y, last.1.z,
            );
        }
    }
    if anchors.len() < 2 {
        return None;
    }
    let interpolate = |arc: f64| -> Vec3 {
        if arc <= anchors[0].0 {
            return anchors[0].1;
        }
        if arc >= anchors[anchors.len() - 1].0 {
            return anchors[anchors.len() - 1].1;
        }
        for window in anchors.windows(2) {
            if arc >= window[0].0 && arc <= window[1].0 {
                let span = window[1].0 - window[0].0;
                let t = if span <= 1e-9 {
                    0.0
                } else {
                    (arc - window[0].0) / span
                };
                let a = window[0].1;
                let b = window[1].1;
                return Vec3::new(
                    a.x + (b.x - a.x) * t,
                    a.y + (b.y - a.y) * t,
                    a.z + (b.z - a.z) * t,
                );
            }
        }
        anchors[anchors.len() - 1].1
    };

    // Cylindrical wrap parameterization. Earlier iterations keyed the seed
    // to the sleeve's crosswise width coordinate, but the measured canonical
    // cap refutes the premise: the cap curve runs nearly vertical for long
    // stretches (flat x holds at ~24.5 mm while y drops 32 -> 53 -> 71), so
    // width does not parameterize the curve and every width-keyed lookup is
    // multivalued there. Wrapping the flat sheet itself — flat x as arc
    // position on a fixed cylinder, flat y as height — is exactly isometric
    // for the sheet interior by construction and needs no cap lookups at
    // all; the cap edge correspondence is carried entirely by the anchor
    // blend at the cap boundary.
    let cap_total_arc = *cap_arcs.last()?;
    // The radius derives from the cap arc length, which deliberately leaves
    // the tube OPEN: the flat x-span is shorter than the cap arc, so the
    // tube ends do not meet. This is load-bearing, not a defect - measured
    // evidence shows a closed stiff tube explodes the solver regardless of
    // stitch configuration, torso clearance, or seed quality (free-floating
    // sleeve, both stitch roles disabled, slant-cleared of the torso:
    // velocities ~1e8 mm/s in every case). XPBD stretch constraints are
    // symmetric and stiff, so a closed loop cannot relieve bending stress
    // by buckling; an open curled sheet can flap and uncurl freely, which
    // dissipates the energy instead. The underarm seam closure is the
    // stitching stage's job, and measured end-to-end it closes to millimetre
    // separations from an open seed.
    // Experiment override (debug only): DAISY_SEED_RADIUS_SCALE scales the
    // tube radius, moving continuously between the open proven configuration
    // (1.0) and exact tube closure (~x_span/cap_arc). Interior isometry is
    // invariant under radius scaling: arc length equals flat x difference on
    // any fixed cylinder.
    let radius_scale = std::env::var("DAISY_SEED_RADIUS_SCALE")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(1.0);
    let radius = (cap_total_arc / (2.0 * std::f64::consts::PI) * radius_scale).max(1.0);
    // Ring anchors in cap-arc order trace the ring in one rotational
    // direction; the flat x coordinate must wind the same way around the
    // tube or the sleeve seeds inside-out. Both signs are scored against
    // the anchor angles and the better alignment wins — geometric sign
    // reasoning across mirrored instances proved error-prone.
    let ring_centroid_for_winding = {
        let mut sum = Vec3::new(0.0, 0.0, 0.0);
        for (_, position) in &anchors {
            sum = Vec3::new(sum.x + position.x, sum.y + position.y, sum.z + position.z);
        }
        let count = anchors.len() as f64;
        Vec3::new(sum.x / count, sum.y / count, sum.z / count)
    };
    let circular_mean_diff = |winding: f64| -> (f64, f64) {
        let mut diffs = Vec::new();
        for (index, point) in cap_polyline.iter().enumerate().step_by(6) {
            let anchor = interpolate(cap_arcs[index]);
            let anchor_angle = (anchor.y - ring_centroid_for_winding.y)
                .atan2(anchor.x - ring_centroid_for_winding.x);
            let cap_angle = winding * point.x / radius;
            let mut diff = anchor_angle - cap_angle;
            while diff > std::f64::consts::PI {
                diff -= 2.0 * std::f64::consts::PI;
            }
            while diff < -std::f64::consts::PI {
                diff += 2.0 * std::f64::consts::PI;
            }
            diffs.push(diff);
        }
        let mean = diffs.iter().sum::<f64>() / diffs.len().max(1) as f64;
        let residual = diffs
            .iter()
            .map(|diff| {
                let mut centred = diff - mean;
                while centred > std::f64::consts::PI {
                    centred -= 2.0 * std::f64::consts::PI;
                }
                while centred < -std::f64::consts::PI {
                    centred += 2.0 * std::f64::consts::PI;
                }
                centred.abs()
            })
            .sum::<f64>();
        (mean, residual)
    };
    let forward = circular_mean_diff(1.0);
    let backward = circular_mean_diff(-1.0);
    // Residual after removing the constant angular offset measures how badly
    // the winding distorts the correspondence; the systematic offset itself
    // is absorbed into theta0 either way.
    let winding = if forward.1 <= backward.1 { 1.0 } else { -1.0 };
    // theta0 aligns the wrap so cap vertices land at their anchor angles on
    // average; z0 aligns heights so cap vertices sit at their anchor heights
    // on average. Residual error is blended out to exact anchors at the cap
    // edge itself.
    let mean_diff = if winding > 0.0 { forward.0 } else { backward.0 };
    let theta0 = mean_diff
        + std::env::var("DAISY_SEED_THETA0_OFFSET")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
    let mut height_offsets = Vec::new();
    for (index, point) in cap_polyline.iter().enumerate().step_by(4) {
        let anchor = interpolate(cap_arcs[index]);
        height_offsets.push(anchor.z + point.y);
    }
    let z0 = height_offsets.iter().sum::<f64>() / height_offsets.len().max(1) as f64;
    // Measured negative results that shaped this design: closing the tube
    // radius to the flat x-span explodes the solver in every configuration
    // (free-floating sleeve included) because XPBD cannot buckle a closed
    // stiff loop, and slanting the tube axis outward to clear the torso
    // turns the sleeve into a pendulum that gravity swings back inward -
    // velocities oscillate at ~7000 mm/s instead of decaying. The open
    // ring-centred tube is the stable configuration.

    if std::env::var("DAISY_DEBUG_STITCHES").is_ok() {
        eprintln!(
            "cylindrical wrap: radius={:.1} winding={} theta0={:.2} z0={:.0} cap_arc={:.0}",
            radius, winding, theta0, z0, cap_total_arc
        );
    }

    let ring_centroid = ring_centroid_for_winding;

    let positions = piece
        .positions_mm
        .iter()
        .map(|flat| {
            // Cylindrical wrap: flat x is arc position on the tube, flat y
            // is height. Both are exact isometries of the sheet interior —
            // horizontal neighbours keep arc-length spacing (up to bending
            // chord compression) and vertical columns hang plumb.
            let theta = theta0 + winding * flat.x / radius;
            let tube = Vec3::new(
                ring_centroid.x + radius * theta.cos(),
                ring_centroid.y + radius * theta.sin(),
                z0 - flat.y,
            );
            // Anchor blend depth is the euclidean distance to the cap edge
            // in the flat sheet, and the blend target is the ring anchor at
            // the nearest cap vertex. Width-keyed lookups are impossible
            // here (the cap runs vertical for long stretches), and the
            // nearest-point slip that motivated them only matters deep
            // below the cap — inside the shallow blend zone nearest-point
            // correspondence is unambiguous.
            let mut best_distance = f64::INFINITY;
            let mut best_arc = 0.0;
            for (index, point) in cap_polyline.iter().enumerate() {
                let distance = crate::geometry::dist(*flat, *point);
                if distance < best_distance {
                    best_distance = distance;
                    best_arc = cap_arcs[index];
                }
            }
            let depth = best_distance;
            let anchor = interpolate(best_arc);
            let anchor_drop = Vec3::new(anchor.x, anchor.y, anchor.z - depth);
            let blend = (depth / SEED_RING_BLEND_MM).clamp(0.0, 1.0);
            let mut seeded = Vec3::new(
                anchor_drop.x + (tube.x - anchor_drop.x) * blend,
                anchor_drop.y + (tube.y - anchor_drop.y) * blend,
                anchor_drop.z + (tube.z - anchor_drop.z) * blend,
            );
            // Shell projection: the hanging tube must not start inside the
            // form, or contact resolution fights the stiff stitch constraints
            // from the first step. Vertices inside the elliptical section at
            // their height are pushed radially outward to the surface plus a
            // contact margin, preserving their angle around the torso.
            if let Some((z_min, z_max)) = form.z_range() {
                let z = seeded.z.clamp(z_min, z_max);
                let section = form.section_at_z(z);
                let rx = section.radius_x_mm.max(1e-9);
                let ry = section.radius_y_mm.max(1e-9);
                let normalized = ((seeded.x / rx).powi(2) + (seeded.y / ry).powi(2)).sqrt();
                if normalized < 1.0 && normalized > 1e-12 {
                    let radial = seeded.x.hypot(seeded.y);
                    let surface_radius = radial / normalized;
                    let target_radius = surface_radius + SEED_SHELL_MARGIN_MM;
                    let scale = target_radius / radial.max(1e-9);
                    seeded = Vec3::new(seeded.x * scale, seeded.y * scale, seeded.z);
                }
            }
            seeded
        })
        .collect();
    Some(positions)
}

/// Contact clearance margin for shell-projected component seeding, in
/// millimetres beyond the form surface.
const SEED_SHELL_MARGIN_MM: f64 = 4.0;

/// Depth below the cap over which component seeding blends from exact ring
/// anchors into the isometric hanging tube, in millimetres.
const SEED_RING_BLEND_MM: f64 = 80.0;

fn kernel_to_solver(point: Vec3) -> rapier_cloth_core::Vec3 {
    rapier_cloth_core::Vec3::new(point.x * MM_TO_M, point.y * MM_TO_M, point.z * MM_TO_M)
}

fn solver_to_kernel(point: rapier_cloth_core::Vec3) -> Vec3 {
    Vec3::new(point.x * 1000.0, point.y * 1000.0, point.z * 1000.0)
}

struct AttachmentSet {
    /// Global solver vertex targets held during stitching, grouped per
    /// instance in deterministic instance order so release and persistent-pin
    /// schedules treat every instance symmetrically.
    targets: Vec<(u32, rapier_cloth_core::Vec3)>,
    counts: Vec<usize>,
}

impl AttachmentSet {
    fn total_count(&self) -> usize {
        self.targets.len()
    }
}

fn feature_vertices_for_attachment(
    artifact: &GarmentClothArtifact,
    piece_index: usize,
) -> Vec<usize> {
    let piece = &artifact.pieces[piece_index];
    let preferred = ["shoulder", "waistline"];
    for feature in preferred {
        if let Some(coverage) = piece
            .feature_coverage
            .iter()
            .find(|coverage| coverage.feature == feature && !coverage.vertex_indices.is_empty())
        {
            return coverage.vertex_indices.clone();
        }
    }
    Vec::new()
}

fn build_attachments(
    artifact: &GarmentClothArtifact,
    build: &SolverMeshBuild,
    placed: &[rapier_cloth_core::Vec3],
) -> KernelResult<AttachmentSet> {
    const MAX_ATTACHMENTS_PER_INSTANCE: usize = 8;
    // Vertices constrained by stitch pairs must never be position-pinned: a
    // pin at a stitch endpoint prevents the seam from closing and leaves the
    // garment hoop permanently open.
    let mut stitched_vertices: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for stitch in &build.stitches {
        stitched_vertices.insert(stitch.a);
        stitched_vertices.insert(stitch.b);
    }
    let mut targets = Vec::new();
    let mut counts = Vec::new();
    let mut pinned_globals: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    for region in &build.regions {
        let mut candidates: Vec<usize> =
            feature_vertices_for_attachment(artifact, region.piece_index)
                .into_iter()
                .filter(|local| !stitched_vertices.contains(&region.global_indices[*local]))
                .collect();
        if candidates.is_empty() {
            return Err(KernelError::validation(format!(
                "Cloth instance \"{}\" has no shoulder or waistline feature vertices for temporary attachments",
                region.instance_id
            )));
        }
        candidates.sort_unstable();
        candidates.dedup();
        let count = candidates.len().min(MAX_ATTACHMENTS_PER_INSTANCE);
        let mut emitted = 0usize;
        for i in 0..count {
            let index = candidates[i * candidates.len() / count];
            let global = region.global_indices[index];
            // Merged centre vertices can be selected from both mirrored
            // instances; a particle must never carry two conflicting pins.
            if pinned_globals.insert(global) {
                targets.push((global, placed[global as usize]));
                emitted += 1;
            }
        }
        counts.push(emitted);
    }
    Ok(AttachmentSet { targets, counts })
}

/// Closure alignment radius in flat millimetres: vertices within this
/// horizontal distance of a centre edge share the closure displacement with a
/// cosine falloff, so pulling the closure edges together does not kink the
/// surrounding fabric.
const CLOSURE_ALIGNMENT_RADIUS_MM: f64 = 120.0;

/// Placement-time closure correction. Mirror-image centre-edge vertices are
/// pulled to their pairwise midpoint before solving, with the displacement
/// falling off into the neighbouring fabric - the dressing-time analogue of
/// closing a zipper, mirroring the N7 shoulder-alignment approach. Returns
/// (mean, max) displacement in millimetres for diagnostics.
fn apply_closure_alignment(
    artifact: &GarmentClothArtifact,
    build: &SolverMeshBuild,
    placed: &mut [rapier_cloth_core::Vec3],
) -> (f64, f64) {
    let mut displacements = Vec::new();
    for piece in &artifact.pieces {
        if !piece.mirror_pair {
            continue;
        }
        let right_index = build
            .regions
            .iter()
            .position(|region| {
                region.source_piece_id == piece.piece_id && region.side == PreviewSide::Right
            })
            .filter(|&index| !build.regions[index].mirrored);
        let left_index = build.regions.iter().position(|region| {
            region.source_piece_id == piece.piece_id && region.side == PreviewSide::Left
        });
        let (Some(right_index), Some(left_index)) = (right_index, left_index) else {
            continue;
        };
        let right_region = &build.regions[right_index];
        let left_region = &build.regions[left_index];
        // Pieces whose centre vertices are merged into shared solver
        // particles (#58) need no positional alignment: continuity is
        // structural, and corrections from the two sides would cancel on the
        // shared particle.
        let centre_locals_probe: Vec<usize> = centre_features(piece)
            .into_iter()
            .flat_map(|feature| centre_edge_vertices(piece, feature))
            .collect();
        if centre_locals_probe
            .iter()
            .any(|local| right_region.global_indices[*local] == left_region.global_indices[*local])
        {
            continue;
        }
        // Centre-edge vertices sorted by flat y, with pairwise midpoint
        // displacement measured on the right instance (the left is mirrored).
        let mut centre: Vec<(f64, usize)> = centre_features(piece)
            .into_iter()
            .flat_map(|feature| centre_edge_vertices(piece, feature))
            .map(|local| (piece.positions_mm[local].y, local))
            .collect();
        centre.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        centre.dedup_by_key(|(_, local)| *local);
        if centre.len() < 2 {
            continue;
        }
        let table: Vec<(f64, rapier_cloth_core::Vec3)> = centre
            .iter()
            .map(|(_, local)| {
                let right = placed[right_region.global_indices[*local] as usize];
                let left = placed[left_region.global_indices[*local] as usize];
                let midpoint = (right + left) * 0.5;
                (piece.positions_mm[*local].y, midpoint - right)
            })
            .collect();
        // The centre edge itself flares outward in flat space, so measure
        // distance from the edge's own u coordinate at each row rather than
        // from the piece's centre reference line.
        let edge_u: Vec<(f64, f64)> = centre
            .iter()
            .map(|(_, local)| {
                let flat = piece.positions_mm[*local];
                let relative = crate::geometry::sub(flat, piece.centre_point);
                (
                    flat.y,
                    crate::geometry::dot(relative, piece.horizontal_axis).abs(),
                )
            })
            .collect();
        let interp_u = |y: f64| -> f64 {
            if y <= edge_u[0].0 {
                return edge_u[0].1;
            }
            if y >= edge_u[edge_u.len() - 1].0 {
                return edge_u[edge_u.len() - 1].1;
            }
            for window in edge_u.windows(2) {
                if y >= window[0].0 && y <= window[1].0 {
                    let span = window[1].0 - window[0].0;
                    let t = if span <= 1e-9 {
                        0.0
                    } else {
                        (y - window[0].0) / span
                    };
                    return window[0].1 + (window[1].1 - window[0].1) * t;
                }
            }
            edge_u[edge_u.len() - 1].1
        };
        let interp = |y: f64| -> rapier_cloth_core::Vec3 {
            if y <= table[0].0 {
                return table[0].1;
            }
            if y >= table[table.len() - 1].0 {
                return table[table.len() - 1].1;
            }
            for window in table.windows(2) {
                if y >= window[0].0 && y <= window[1].0 {
                    let span = window[1].0 - window[0].0;
                    let t = if span <= 1e-9 {
                        0.0
                    } else {
                        (y - window[0].0) / span
                    };
                    return window[0].1 + (window[1].1 - window[0].1) * t;
                }
            }
            table[table.len() - 1].1
        };
        // Simpler exact approach: apply per-instance corrections computed from
        // that instance's own offset to the shared midpoint.
        for region_index in [right_index, left_index] {
            let region = &build.regions[region_index];
            for local in 0..region.vertex_count {
                let flat = piece.positions_mm[local];
                let relative = crate::geometry::sub(flat, piece.centre_point);
                let u = crate::geometry::dot(relative, piece.horizontal_axis).abs();
                let distance = (u - interp_u(flat.y)).abs();
                if distance >= CLOSURE_ALIGNMENT_RADIUS_MM {
                    continue;
                }
                let weight = 0.5
                    * (1.0 + (std::f64::consts::PI * distance / CLOSURE_ALIGNMENT_RADIUS_MM).cos());
                // Both corrections point toward the shared pairwise midpoint,
                // so the left correction is exactly the negation of the right.
                let correction = if region_index == right_index {
                    interp(flat.y)
                } else {
                    -interp(flat.y)
                };
                let applied = correction * weight;
                placed[region.global_indices[local] as usize] += applied;
                if weight > 0.999 {
                    displacements.push(applied.length() * 1000.0);
                }
            }
        }
    }
    let mean = if displacements.is_empty() {
        0.0
    } else {
        displacements.iter().sum::<f64>() / displacements.len() as f64
    };
    let max = displacements.iter().copied().fold(0.0f64, f64::max);
    (mean, max)
}

fn stage_at_step(settings: &DrapeSolverSettings, step: usize) -> DrapeStage {
    if step < settings.stitch_steps {
        DrapeStage::Stitching
    } else if step < settings.stitch_steps + settings.release_steps {
        DrapeStage::Release
    } else {
        DrapeStage::Settle
    }
}

fn gravity_scale_at_step(settings: &DrapeSolverSettings, step: usize) -> f64 {
    match stage_at_step(settings, step) {
        DrapeStage::Stitching => settings.stitch_gravity_scale,
        DrapeStage::Release => {
            let progress =
                (step - settings.stitch_steps + 1) as f64 / settings.release_steps.max(1) as f64;
            settings.stitch_gravity_scale
                + (1.0 - settings.stitch_gravity_scale) * progress.min(1.0)
        }
        _ => 1.0,
    }
}

/// Deterministic per-instance active attachment targets for a step. During
/// stitching every attachment is active. During release each instance drops
/// the same fraction of its attachments from the end of its evenly spaced
/// list. During settle only the configured persistent pins remain, taken from
/// the start of each instance's list so every instance is held symmetrically.
fn active_attachments_at_step(
    settings: &DrapeSolverSettings,
    step: usize,
    attachments: &AttachmentSet,
) -> Vec<(u32, rapier_cloth_core::Vec3)> {
    let stage = stage_at_step(settings, step);
    let mut active = Vec::new();
    let mut cursor = 0usize;
    for count in &attachments.counts {
        let group = &attachments.targets[cursor..cursor + count];
        cursor += count;
        let keep = match stage {
            DrapeStage::Stitching => *count,
            DrapeStage::Release => {
                let progress = (step - settings.stitch_steps + 1) as f64
                    / (settings.release_steps.max(1) + 1) as f64;
                ((1.0 - progress.min(1.0)) * *count as f64).ceil() as usize
            }
            _ => settings.persistent_pins_per_instance.min(*count),
        };
        active.extend_from_slice(&group[..keep.min(*count)]);
    }
    active
}

fn measure_penetration(
    form: &DressForm,
    positions: &[rapier_cloth_core::Vec3],
) -> KernelResult<DrapePenetrationDiagnostics> {
    let mut penetrating = Vec::new();
    for position in positions {
        let point_mm = solver_to_kernel(*position);
        let clearance = form.collision_query(point_mm)?.clearance_mm;
        if clearance < 0.0 {
            penetrating.push(-clearance);
        }
    }
    penetrating.sort_by(|a, b| a.total_cmp(b));
    let count = penetrating.len();
    Ok(DrapePenetrationDiagnostics {
        penetrating_vertex_count: count,
        max_penetration_mm: penetrating.last().copied().unwrap_or(0.0),
        mean_penetration_mm: if count == 0 {
            0.0
        } else {
            penetrating.iter().sum::<f64>() / count as f64
        },
    })
}

fn measure_stitches(
    positions: &[rapier_cloth_core::Vec3],
    stitches: &[GlobalStitch],
) -> DrapeStitchDiagnostics {
    let mut separations = Vec::with_capacity(stitches.len());
    for stitch in stitches {
        let a = positions[stitch.a as usize];
        let b = positions[stitch.b as usize];
        separations.push((a.distance(b) - stitch.rest_length_m).abs() * 1000.0);
    }
    if std::env::var("DAISY_DEBUG_STITCHES").is_ok() {
        let mut ordered: Vec<(usize, f64)> = separations.iter().copied().enumerate().collect();
        ordered.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (index, separation) in ordered.iter().take(10) {
            let stitch = &stitches[*index];
            let a = positions[stitch.a as usize];
            let b = positions[stitch.b as usize];
            eprintln!(
                "stitch[{index}] {} sep {separation:.1}mm a=({:.0},{:.0},{:.0}) b=({:.0},{:.0},{:.0})",
                stitch.role,
                a.x * 1000.0,
                a.y * 1000.0,
                a.z * 1000.0,
                b.x * 1000.0,
                b.y * 1000.0,
                b.z * 1000.0,
            );
        }
    }
    separations.sort_by(|a, b| a.total_cmp(b));
    let count = separations.len();
    DrapeStitchDiagnostics {
        pair_count: count,
        max_separation_mm: separations.last().copied().unwrap_or(0.0),
        mean_separation_mm: if count == 0 {
            0.0
        } else {
            separations.iter().sum::<f64>() / count as f64
        },
        p95_separation_mm: percentile(&separations, 0.95),
    }
}

fn measure_strain(
    mesh: &rapier_cloth_core::ClothMesh,
    positions: &[rapier_cloth_core::Vec3],
) -> DrapeStrainDiagnostics {
    let mut strains = Vec::with_capacity(mesh.edges().len());
    let mut excesses = Vec::with_capacity(mesh.edges().len());
    let mut compressed = 0usize;
    for edge in mesh.edges() {
        let a = positions[edge.vertices[0] as usize];
        let b = positions[edge.vertices[1] as usize];
        let length = a.distance(b);
        let strain = length / edge.rest_length - 1.0;
        strains.push(strain.max(0.0));
        excesses.push(((length - edge.rest_length) * 1000.0).max(0.0));
        if strain < -0.02 {
            compressed += 1;
        }
    }
    strains.sort_by(|a, b| a.total_cmp(b));
    excesses.sort_by(|a, b| a.total_cmp(b));
    let count = strains.len();
    DrapeStrainDiagnostics {
        edge_count: count,
        mean_positive_strain: if count == 0 {
            0.0
        } else {
            strains.iter().sum::<f64>() / count as f64
        },
        p95_strain: percentile(&strains, 0.95),
        max_strain: strains.last().copied().unwrap_or(0.0),
        compressed_over_two_percent: if count == 0 {
            0.0
        } else {
            compressed as f64 / count as f64
        },
        max_excess_mm: excesses.last().copied().unwrap_or(0.0),
        p95_excess_mm: percentile(&excesses, 0.95),
    }
}

// ---------------------------------------------------------------------------
// Orchestration
// ---------------------------------------------------------------------------

pub struct DrapeRunOutput {
    pub artifact: GarmentDrapeArtifact,
    pub state: DrapeJobState,
    pub status: DrapeJobStatus,
    pub diagnostics: DrapeDiagnostics,
}

fn build_output_artifact(
    artifact: &GarmentClothArtifact,
    build: &SolverMeshBuild,
    positions: &[rapier_cloth_core::Vec3],
) -> GarmentDrapeArtifact {
    let mut instances = Vec::new();
    for region in &build.regions {
        let piece = &artifact.pieces[region.piece_index];
        // Gather through the merged-index mapping (#58): mirror-centre pairs
        // read back the shared particle position, which keeps the artifact
        // contract of 1:1 positions per source mesh vertex while the two
        // instances of a merged pair receive identical positions by construction.
        let region_positions = region
            .global_indices
            .iter()
            .map(|global| solver_to_kernel(positions[*global as usize]))
            .collect();
        let triangles = if region.mirrored {
            piece
                .triangles
                .iter()
                .map(|triangle| [triangle[0], triangle[2], triangle[1]])
                .collect()
        } else {
            piece.triangles.clone()
        };
        instances.push(DrapedInstanceMesh {
            instance_id: region.instance_id.clone(),
            source_piece_id: region.source_piece_id.clone(),
            side: region.side,
            mirrored_across_centre: region.mirrored,
            positions_mm: region_positions,
            triangles,
            uvs_mm: piece.uvs_mm.clone(),
            warp_axis_uv: piece
                .material_axes
                .first()
                .copied()
                .unwrap_or(Vec2 { x: 0.0, y: 1.0 }),
        });
    }
    GarmentDrapeArtifact {
        artifact_version: 1,
        canonical_units: "mm".to_string(),
        instances,
    }
}

fn snapshot_state(
    cloth: &rapier_cloth_core::Cloth,
    step_index: usize,
    equilibrium_streak: usize,
    finished: bool,
    cache_key: &str,
) -> DrapeJobState {
    DrapeJobState {
        state_version: 1,
        step_index,
        stage: if finished {
            DrapeStage::Finished
        } else {
            // The stage of the next step to execute; the caller's solver
            // settings must match the resumed schedule for exact continuation.
            DrapeStage::Settle
        },
        positions_mm: cloth
            .positions()
            .iter()
            .map(|position| solver_to_kernel(*position))
            .collect(),
        velocities_mm_per_s: cloth
            .velocities()
            .iter()
            .map(|velocity| solver_to_kernel(*velocity))
            .collect(),
        equilibrium_streak,
        cache_key: cache_key.to_string(),
    }
}

struct ScheduleFrame {
    stage: DrapeStage,
    gravity_scale: f64,
}

fn stage_records(
    settings: &DrapeSolverSettings,
    final_step: usize,
    total_attachments: usize,
) -> Vec<DrapeStageRecord> {
    let mut records = Vec::new();
    let stitch_end = settings.stitch_steps.min(final_step);
    if stitch_end > 0 {
        records.push(DrapeStageRecord {
            stage: DrapeStage::Stitching,
            start_step: 0,
            end_step: stitch_end,
            gravity_scale: settings.stitch_gravity_scale,
            attachment_count: total_attachments,
        });
    }
    let release_end = (settings.stitch_steps + settings.release_steps).min(final_step);
    if release_end > settings.stitch_steps {
        records.push(DrapeStageRecord {
            stage: DrapeStage::Release,
            start_step: settings.stitch_steps,
            end_step: release_end,
            // Gravity ramps linearly during release and attachments shrink
            // progressively; -1 gravity and the stitching-stage attachment
            // count document the ramp endpoints.
            gravity_scale: -1.0,
            attachment_count: total_attachments,
        });
    }
    if final_step > settings.stitch_steps + settings.release_steps {
        records.push(DrapeStageRecord {
            stage: DrapeStage::Settle,
            start_step: settings.stitch_steps + settings.release_steps,
            end_step: final_step,
            gravity_scale: 1.0,
            attachment_count: 0,
        });
    }
    records
}

fn frame_at_step(settings: &DrapeSolverSettings, step: usize) -> ScheduleFrame {
    ScheduleFrame {
        stage: stage_at_step(settings, step),
        gravity_scale: gravity_scale_at_step(settings, step),
    }
}

/// Advance one bounded batch of the accurate drape job. The kernel is
/// stateless: `resume` carries the caller-provided job state, and the output
/// state fully describes the continuation. See `DrapeJobState` for the
/// determinism contract.
pub fn advance_drape(
    assembly: &crate::assemble::GarmentAssembly,
    form: &DressForm,
    artifact: &GarmentClothArtifact,
    cache_key: &str,
    fabric: DrapeFabricSettings,
    settings: DrapeSolverSettings,
    resume: Option<&DrapeJobState>,
) -> KernelResult<DrapeRunOutput> {
    fabric.validate()?;
    settings.validate()?;
    // Experiment overrides (debug only): step budgets can be forced from the
    // environment so convergence behaviour can be probed without recompiling.
    let settings = {
        let mut overridden = settings;
        for (variable, assign) in [
            ("DAISY_DRAPE_MAX_STEPS", 0usize),
            ("DAISY_DRAPE_BATCH_STEPS", 1),
            ("DAISY_DRAPE_STITCH_STEPS", 2),
            ("DAISY_DRAPE_RELEASE_STEPS", 3),
        ] {
            if let Ok(value) = std::env::var(variable) {
                if let Ok(parsed) = value.parse::<usize>() {
                    match assign {
                        0 => overridden.max_total_steps = parsed,
                        1 => overridden.batch_steps = parsed,
                        2 => overridden.stitch_steps = parsed,
                        _ => overridden.release_steps = parsed,
                    }
                }
            }
        }
        overridden
    };
    let build = build_solver_mesh(artifact, &fabric, settings.closure_mode)?;

    let density_kg_per_m2 = fabric.effective_density_gsm() * 0.001;
    let h = 1.0 / settings.timestep_hz;
    let bend_compliance = match &fabric.effective_material() {
        Some(model) => {
            let stat = hinge_bending_stat(&build.mesh, density_kg_per_m2);
            model.bending.warp_bending_number * h * h * stat
        }
        None => fabric.bend_compliance,
    };
    let material = rapier_cloth_core::ClothMaterial {
        surface_density: density_kg_per_m2,
        stretch_compliance: fabric.base_stretch_compliance(),
        bend_compliance,
        damping: fabric.effective_damping(),
        friction: fabric.effective_friction(),
        contact_radius: fabric.effective_contact_thickness_mm() * MM_TO_M * 0.5,
        stitch_compliance: fabric.effective_stitch_compliance(),
    };
    material.validate().map_err(|error| {
        KernelError::validation(format!(
            "Fabric settings are not solver-representable: {error}"
        ))
    })?;

    let mut cloth =
        rapier_cloth_core::Cloth::new(build.mesh.clone(), material).map_err(|error| {
            KernelError::validation(format!(
                "rapier-cloth-core rejected the drape cloth: {error}"
            ))
        })?;
    cloth
        .set_contact_settings(Some(rapier_cloth_core::ClothContactSettings {
            thickness: fabric.effective_contact_thickness_mm() * MM_TO_M,
            // Cloth-cloth Coulomb friction uses the same fabric input as
            // cloth-form friction (#33): one physical fabric property.
            static_friction: fabric.effective_friction(),
            kinetic_friction: (fabric.effective_friction() * 0.85).max(0.0),
            limits: scaled_collision_limits(settings.collision_work_scale),
            self_collision: false,
            continuous_self_collision: false,
            rigid_surface_collision: false,
            continuous_rigid_collision: false,
            ..Default::default()
        }))
        .map_err(|error| {
            KernelError::validation(format!(
                "rapier-cloth-core rejected contact settings: {error}"
            ))
        })?;

    // Initial placement: fresh runs use the N7 geometric wrapping model;
    // resumed runs restore the serialized solver state.
    let mut initial_penetration = None;
    let mut initial_stitch_mismatch = None;
    let mut closure_alignment: Option<(f64, f64)> = None;
    let mut step_index;
    let mut equilibrium_streak;
    match resume {
        None => {
            let evaluator =
                crate::wrap::PlacementEvaluator::plan(assembly, form, Default::default())?;
            // Compose through the merged-index mapping (#58). Where mirrored
            // instances share a centre particle, the two independent geometric
            // placements are averaged into one consistent position and their
            // pre-merge discrepancy is recorded for closure diagnostics: the
            // merge itself is what pulls the closure together in this mode.
            let mut placed =
                vec![rapier_cloth_core::Vec3::new(0.0, 0.0, 0.0); cloth.positions().len()];
            let mut written = vec![false; cloth.positions().len()];
            let mut merge_discrepancies_mm: Vec<f64> = Vec::new();
            // Two-pass placement: host pieces wrap around the form first;
            // attached components seed from the placed host positions through
            // the ring stitch correspondence in the second pass.
            let mut region_order: Vec<usize> = (0..build.regions.len()).collect();
            region_order.sort_by_key(|index| {
                let is_component = assembly.pieces.iter().any(|piece| {
                    piece.piece_id == build.regions[*index].source_piece_id
                        && piece.region == crate::assemble::PieceRegion::Component
                });
                usize::from(is_component)
            });
            for region_index in region_order {
                let region = &build.regions[region_index];
                let piece_assembly = assembly
                    .pieces
                    .iter()
                    .find(|piece| piece.piece_id == region.source_piece_id)
                    .ok_or_else(|| {
                        KernelError::validation(format!(
                            "Assembly has no piece \"{}\" for cloth instance \"{}\"",
                            region.source_piece_id, region.instance_id
                        ))
                    })?;
                let piece = &artifact.pieces[region.piece_index];
                let uys: Vec<(f64, f64)> = piece
                    .positions_mm
                    .iter()
                    .map(|position| {
                        let relative = crate::geometry::sub(*position, piece.centre_point);
                        (
                            crate::geometry::dot(relative, piece.horizontal_axis),
                            position.y,
                        )
                    })
                    .collect();
                let positions = if piece_assembly.region == crate::assemble::PieceRegion::Component
                {
                    seed_component_positions(
                        artifact,
                        &build,
                        &placed,
                        region,
                        piece,
                        piece_assembly,
                        form,
                    )
                    .unwrap_or_else(|| evaluator.place_piece(piece_assembly, region.side, &uys))
                } else {
                    evaluator.place_piece(piece_assembly, region.side, &uys)
                };
                if positions.len() != region.vertex_count {
                    return Err(KernelError::validation(format!(
                        "Initial placement produced {} positions for {} cloth vertices of instance \"{}\"",
                        positions.len(),
                        region.vertex_count,
                        region.instance_id
                    )));
                }
                for (local, position) in positions.iter().enumerate() {
                    let global = region.global_indices[local] as usize;
                    let solver_position = kernel_to_solver(*position);
                    if written[global] {
                        let existing = placed[global];
                        let discrepancy = existing.distance(solver_position) * 1000.0;
                        merge_discrepancies_mm.push(discrepancy);
                        placed[global] = (existing + solver_position) * 0.5;
                    } else {
                        placed[global] = solver_position;
                        written[global] = true;
                    }
                }
            }
            if written.iter().any(|done| !done) {
                return Err(KernelError::validation(
                    "Initial placement did not cover every solver vertex",
                ));
            }
            if settings.closure_mode == DrapeClosureMode::MirrorCentre {
                if build.merged_centre_vertex_count > 0 {
                    // Merged mode: continuity is structural, so the positional
                    // alignment pass has nothing left to correct; report the
                    // pre-merge placement discrepancy instead.
                    let mean = if merge_discrepancies_mm.is_empty() {
                        0.0
                    } else {
                        merge_discrepancies_mm.iter().sum::<f64>()
                            / merge_discrepancies_mm.len() as f64
                    };
                    let max = merge_discrepancies_mm.iter().copied().fold(0.0, f64::max);
                    closure_alignment = Some((mean, max));
                } else {
                    let (closure_mean_mm, closure_max_mm) =
                        apply_closure_alignment(artifact, &build, &mut placed);
                    closure_alignment = Some((closure_mean_mm, closure_max_mm));
                }
            }
            let penetration = measure_penetration(form, &placed)?;
            if penetration.max_penetration_mm > MAX_INITIAL_PENETRATION_MM {
                return Ok(failed_output(
                    artifact,
                    &build,
                    &placed,
                    cache_key,
                    fabric,
                    settings,
                    format!(
                        "initial placement interpenetration {:.1} mm exceeds the recoverable limit of {:.0} mm",
                        penetration.max_penetration_mm, MAX_INITIAL_PENETRATION_MM
                    ),
                    penetration,
                ));
            }
            let mismatch = measure_stitches(&placed, &build.stitches);
            if std::env::var("DAISY_DEBUG_STITCHES").is_ok() {
                let strain = measure_strain(cloth.mesh(), &placed);
                eprintln!(
                    "initial strain: mean+ {:.3} p95 {:.3} max {:.3} compressed2pct {:.1}%",
                    strain.mean_positive_strain,
                    strain.p95_strain,
                    strain.max_strain,
                    strain.compressed_over_two_percent
                );
                let mut ranked: Vec<(f64, f64, usize, usize)> = cloth
                    .mesh()
                    .edges()
                    .iter()
                    .map(|edge| {
                        let a = placed[edge.vertices[0] as usize];
                        let b = placed[edge.vertices[1] as usize];
                        (
                            a.distance(b) / edge.rest_length - 1.0,
                            edge.rest_length,
                            edge.vertices[0] as usize,
                            edge.vertices[1] as usize,
                        )
                    })
                    .collect();
                ranked.sort_by(|x, y| y.0.total_cmp(&x.0));
                for (strain, rest, va, vb) in ranked.iter().take(8) {
                    let pa = placed[*va];
                    let pb = placed[*vb];
                    let owner = |vertex: usize| -> String {
                        build
                            .regions
                            .iter()
                            .find(|region| region.global_indices.contains(&(vertex as u32)))
                            .map(|region| {
                                let local = region
                                    .global_indices
                                    .iter()
                                    .position(|index| *index as usize == vertex);
                                let flat = local.and_then(|index| {
                                    artifact.pieces[region.piece_index]
                                        .positions_mm
                                        .get(index)
                                        .map(|point| {
                                            format!(" flat=({:.1},{:.1})", point.x, point.y)
                                        })
                                });
                                format!(
                                    "{}:{:?}{}",
                                    region.source_piece_id,
                                    region.side,
                                    flat.unwrap_or_default()
                                )
                            })
                            .unwrap_or_else(|| "?".to_string())
                    };
                    eprintln!(
                        "  strained edge rest={:.5} strain={:.1}% a={} ({:.4},{:.4},{:.4}) b={} ({:.4},{:.4},{:.4})",
                        rest,
                        strain * 100.0,
                        owner(*va),
                        pa.x, pa.y, pa.z,
                        owner(*vb),
                        pb.x, pb.y, pb.z
                    );
                }
            }
            cloth.set_positions(&placed).map_err(|error| {
                KernelError::validation(format!(
                    "rapier-cloth-core rejected the initial drape placement: {error}"
                ))
            })?;
            initial_penetration = Some(penetration);
            initial_stitch_mismatch = Some(mismatch);
            step_index = 0;
            equilibrium_streak = 0;
        }
        Some(state) => {
            if state.state_version != 1 {
                return Err(KernelError::validation(format!(
                    "Unsupported drape job state version {}",
                    state.state_version
                )));
            }
            if state.cache_key != cache_key {
                return Err(KernelError::validation(
                    "Drape resume state cache key does not match the request inputs; restart instead of resuming",
                ));
            }
            if state.positions_mm.len() != cloth.positions().len()
                || state.velocities_mm_per_s.len() != cloth.positions().len()
            {
                return Err(KernelError::validation(
                    "Drape resume state vertex count does not match the solver mesh",
                ));
            }
            if state
                .positions_mm
                .iter()
                .chain(state.velocities_mm_per_s.iter())
                .any(|v| !v.x.is_finite() || !v.y.is_finite() || !v.z.is_finite())
            {
                return Err(KernelError::validation(
                    "Drape resume state contains non-finite positions or velocities",
                ));
            }
            let positions: Vec<_> = state
                .positions_mm
                .iter()
                .map(|p| kernel_to_solver(*p))
                .collect();
            cloth.set_positions(&positions).map_err(|error| {
                KernelError::validation(format!(
                    "rapier-cloth-core rejected the resumed drape positions: {error}"
                ))
            })?;
            for (index, velocity) in state.velocities_mm_per_s.iter().enumerate() {
                cloth
                    .set_velocity(index as u32, kernel_to_solver(*velocity))
                    .map_err(|error| {
                        KernelError::validation(format!(
                            "rapier-cloth-core rejected a resumed drape velocity: {error}"
                        ))
                    })?;
            }
            step_index = state.step_index;
            equilibrium_streak = state.equilibrium_streak;
        }
    }

    let attachments = build_attachments(artifact, &build, cloth.positions())?;
    // Experiment override (debug only): DAISY_DRAPE_ITERATIONS forces the
    // XPBD iteration count so convergence behaviour can be probed without
    // recompiling.
    let iterations_override = std::env::var("DAISY_DRAPE_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok());
    let solver_settings = rapier_cloth_core::SolverSettings {
        iterations: iterations_override.unwrap_or(settings.iterations),
        ..Default::default()
    };
    let mut solver = rapier_cloth_core::Solver::new();
    let mut source = FormContactSource {
        form,
        friction: fabric.effective_friction(),
        activation_margin_m: 0.0005,
    };

    let mut status = DrapeJobStatus::InProgress;
    let mut failure_reason: Option<String> = None;
    let mut incomplete_reason: Option<String> = None;
    let mut final_max_velocity_mm_per_s = 0.0;

    let mut self_collision_active = false;
    let mut self_collision_activation_step: Option<usize> = None;
    // Pending quasi-static repair blend: (start step, vertex/from/to rows).
    let mut self_collision_blend: Option<SelfCollisionBlend> = None;
    let mut self_collision_report = fabric.self_collision.then_some(DrapeSelfCollisionReport {
        activated: false,
        activation_step: None,
        initial_crossing_pairs: 0,
        repair_iterations: 0,
        residual_crossing_pairs: 0,
        final_crossing_pairs: None,
        proximity_initial_pairs: 0,
        proximity_iterations: 0,
        proximity_residual_pairs: 0,
        proximity_max_deficit_mm: 0.0,
    });
    let batch_limit = step_index + settings.batch_steps;
    while step_index < batch_limit {
        if step_index >= settings.max_total_steps {
            status = DrapeJobStatus::IncompleteStepLimit;
            incomplete_reason = Some(format!(
                "reached the hard step budget of {} substeps without satisfying the equilibrium criterion",
                settings.max_total_steps
            ));
            break;
        }
        let frame = frame_at_step(&settings, step_index);
        // Velocity gate (#33): the settle transition is intrinsically violent
        // — measured 2738 mm/s on the first settle substep as the final pins
        // release, decaying over the following ~50 substeps — because XPBD
        // converts positional corrections directly to velocity. Activating
        // collision protection into that window guarantees tunneled crossings
        // within a few substeps (5.7 mm of travel per substep against a 2 mm
        // thickness). Activation waits for the quasi-static regime where a
        // substep moves cloth well under the contact thickness.
        // The velocity spike is AT the settle boundary itself, so the gate
        // cannot anticipate it from the previous substep: require the settle
        // stage to be a fixed number of substeps past its violent transition
        // as well. Measured baseline: 2738 mm/s at the first settle substep,
        // decaying below 100 mm/s within ~25 and fluctuating under 50 mm/s
        // afterwards.
        let settle_elapsed =
            step_index.saturating_sub(settings.stitch_steps + settings.release_steps);
        let velocity_gate_open = final_max_velocity_mm_per_s
            < SELF_COLLISION_ACTIVATION_MAX_VELOCITY_MM_PER_S
            && settle_elapsed >= SELF_COLLISION_SETTLE_DELAY_STEPS
            && step_index > 0;
        if fabric.self_collision
            && !self_collision_active
            && self_collision_blend.is_none()
            && frame.stage == DrapeStage::Settle
            && velocity_gate_open
        {
            // Activation protocol (#33): the solver correctly refuses to
            // advance a self-intersecting cloth once self-collision is on,
            // and the dressed state still carries a handful of shallow
            // crossings trapped during stitching (measured: ~11 pairs on the
            // canonical skirt, versus ~135 in the raw wrap). Verify and, when
            // needed, repair with bounded positional push-apart before
            // enabling. Continuous collision then prevents any new crossing
            // from forming for the rest of the run.
            let repaired_target = {
                let mut repaired = cloth.positions().to_vec();
                let repair = crate::selfrepair::repair_crossings(
                    &mut repaired,
                    build.mesh.triangles(),
                    SELF_COLLISION_REPAIR_BUDGET,
                    self_collision_repair_step_m(&fabric),
                );
                if let Some(report) = &mut self_collision_report {
                    report.initial_crossing_pairs = repair.initial_pairs;
                    report.repair_iterations = repair.iterations;
                    report.residual_crossing_pairs = repair.final_pairs;
                    report.activation_step = Some(step_index);
                }
                if !repair.converged {
                    status = DrapeJobStatus::Failed;
                    failure_reason = Some(format!(
                        "self-collision activation repair did not converge: {} crossing pairs remain after {} push-apart iterations ({} present at activation); the garment cannot be draped with self-collision under the current settings",
                        repair.final_pairs, repair.iterations, repair.initial_pairs
                    ));
                    break;
                }
                // Proximity evidence is measured and reported: it documents
                // how deeply the collision-free equilibrium interleaves.
                let separation_target_m = fabric.effective_contact_thickness_mm() * MM_TO_M;
                let proximity = crate::selfrepair::scan_proximity_pairs(
                    &repaired,
                    build.mesh.triangles(),
                    separation_target_m,
                );
                if let Some(report) = &mut self_collision_report {
                    report.proximity_initial_pairs = proximity.len();
                    report.proximity_iterations = 0;
                    report.proximity_residual_pairs = 0;
                    report.proximity_max_deficit_mm = proximity
                        .iter()
                        .map(|&(_, _, distance, _)| {
                            (separation_target_m - distance).max(0.0) * 1000.0
                        })
                        .fold(0.0f64, f64::max);
                }
                repaired
            };
            // Quasi-static repositioning (#33): measured evidence shows any
            // millimetre-scale position discontinuity converts to
            // metre-per-second velocities in one XPBD substep (correction/h),
            // so teleporting to the repaired state explodes regardless of how
            // small the repair is. Instead the displaced vertices are pulled
            // to their repaired positions by compliant targets that
            // themselves move linearly over the blend window: vertex speed is
            // bounded by target speed (~0.01 mm per substep), the solver's
            // own inertia and damping keep the correction quasi-static, and
            // no solver state is reset. Self-collision activates only after
            // the blend completes and the crossing scan verifies zero.
            let current = cloth.positions();
            let blend: Vec<(u32, rapier_cloth_core::Vec3, rapier_cloth_core::Vec3)> = (0..current
                .len())
                .filter_map(|index| {
                    let from = current[index];
                    let to = repaired_target[index];
                    if (to - from).length() > 1.0e-9 {
                        Some((index as u32, from, to))
                    } else {
                        None
                    }
                })
                .collect();
            if blend.is_empty() {
                // Nothing to reposition: activate immediately.
                let mut contacts = cloth.contact_settings().unwrap_or_default();
                contacts.self_collision = true;
                contacts.continuous_self_collision = false;
                contacts.thickness = fabric.effective_contact_thickness_mm()
                    * MM_TO_M
                    * SELF_COLLISION_RAMP_START_FRACTION;
                cloth
                    .set_contact_settings(Some(contacts))
                    .map_err(|error| {
                        KernelError::validation(format!(
                            "rapier-cloth-core rejected self-collision activation: {error}"
                        ))
                    })?;
                self_collision_active = true;
                self_collision_activation_step = Some(step_index);
                if let Some(report) = &mut self_collision_report {
                    report.activated = true;
                }
            } else {
                self_collision_blend = Some((step_index, blend));
            }
        }
        // Blend progression: move the repair targets linearly toward the
        // repaired positions, one slice per substep.
        let mut blend_targets: Vec<rapier_cloth_core::Target> = Vec::new();
        if let Some((blend_start, blend)) = &self_collision_blend {
            let elapsed = step_index - blend_start + 1;
            let progress = (elapsed as f64 / SELF_COLLISION_BLEND_STEPS as f64).min(1.0);
            for &(index, from, to) in blend.iter() {
                blend_targets.push(rapier_cloth_core::Target {
                    particle: index,
                    position: from + (to - from) * progress,
                    compliance: settings.attachment_compliance,
                });
            }
            // Targets persist at their final positions through the thickness
            // ramp window after activation, then fade out geometrically
            // rather than releasing in one substep (#73 - see the constant
            // documentation for the measured avalanche evidence).
            if self_collision_active {
                if let Some(activation) = self_collision_activation_step {
                    let release_start = activation + SELF_COLLISION_RAMP_STEPS;
                    if step_index >= release_start + SELF_COLLISION_RELEASE_FADE_STEPS {
                        self_collision_blend = None;
                        blend_targets.clear();
                    } else if step_index >= release_start {
                        let fade = (step_index - release_start) as f64;
                        let factor = 1.08f64.powf(fade);
                        for target in blend_targets.iter_mut() {
                            target.compliance = settings.attachment_compliance * factor;
                        }
                    }
                }
            }
            if !self_collision_active && progress >= 1.0 && elapsed > SELF_COLLISION_BLEND_STEPS {
                // Blend complete: verify the actual state is crossing-free
                // before activating — blending is gentle but the scan is the
                // contract.
                let positions = cloth.positions().to_vec();
                let residual =
                    crate::selfrepair::scan_crossing_pairs(&positions, build.mesh.triangles());
                if residual.is_empty() {
                    let mut contacts = cloth.contact_settings().unwrap_or_default();
                    contacts.self_collision = true;
                    contacts.continuous_self_collision = false;
                    contacts.thickness = fabric.effective_contact_thickness_mm()
                        * MM_TO_M
                        * SELF_COLLISION_RAMP_START_FRACTION;
                    cloth
                        .set_contact_settings(Some(contacts))
                        .map_err(|error| {
                            KernelError::validation(format!(
                                "rapier-cloth-core rejected self-collision activation: {error}"
                            ))
                        })?;
                    self_collision_active = true;
                    self_collision_activation_step = Some(step_index);
                    // The blend is intentionally NOT cleared here: the
                    // repaired state is not an equilibrium of the cloth
                    // system, and releasing the targets while the thickness
                    // ramp is still weak lets the stored strain snap the
                    // fabric back through itself within one substep
                    // (measured: re-crossing failure one step after
                    // activation). The targets hold the repaired
                    // configuration quasi-statically until the ramp reaches
                    // full thickness and contacts can resist the snap-back.
                    if let Some(report) = &mut self_collision_report {
                        report.activated = true;
                        report.residual_crossing_pairs = 0;
                    }
                } else {
                    status = DrapeJobStatus::Failed;
                    failure_reason = Some(format!(
                        "self-collision blend completed but {} crossing pairs remain; the garment cannot be draped with self-collision under the current settings",
                        residual.len()
                    ));
                    break;
                }
            }
        }
        if self_collision_active {
            if let Some(activation) = self_collision_activation_step {
                let target_m = fabric.effective_contact_thickness_mm() * MM_TO_M;
                let elapsed = step_index - activation + 1;
                let fraction = SELF_COLLISION_RAMP_START_FRACTION
                    + (1.0 - SELF_COLLISION_RAMP_START_FRACTION)
                        * (elapsed as f64 / SELF_COLLISION_RAMP_STEPS as f64).min(1.0);
                let mut contacts = cloth.contact_settings().unwrap_or_default();
                let wanted = target_m * fraction;
                if (contacts.thickness - wanted).abs() > 1.0e-9 {
                    contacts.thickness = wanted;
                    cloth
                        .set_contact_settings(Some(contacts))
                        .map_err(|error| {
                            KernelError::validation(format!(
                                "rapier-cloth-core rejected a thickness ramp update: {error}"
                            ))
                        })?;
                }
            }
        }
        // Self-collision friction choreography (#73): near-zero friction
        // while the garment dresses, separates, and releases (see the
        // constant documentation for the stick-slip mechanism), then a
        // linear restoration to nominal fabric friction over the thickness
        // ramp window after release. Applies only to self-collision runs:
        // form-only drapes already converge at nominal friction.
        if fabric.self_collision {
            let low = SELF_COLLISION_SEPARATION_FRICTION;
            let nominal = fabric.effective_friction();
            let wanted = if let Some(activation) = self_collision_activation_step {
                let release_end =
                    activation + SELF_COLLISION_RAMP_STEPS + SELF_COLLISION_RELEASE_FADE_STEPS;
                if step_index >= release_end + SELF_COLLISION_RAMP_STEPS {
                    nominal
                } else if step_index >= release_end {
                    let t = (step_index - release_end) as f64 / SELF_COLLISION_RAMP_STEPS as f64;
                    low + (nominal - low) * t
                } else {
                    low
                }
            } else {
                low
            };
            if (cloth.material().friction - wanted).abs() > 1.0e-9 {
                cloth.set_material_friction(wanted).map_err(|error| {
                    KernelError::validation(format!(
                        "rapier-cloth-core rejected a friction ramp update: {error}"
                    ))
                })?;
            }
        }
        let gravity =
            rapier_cloth_core::Vec3::new(0.0, 0.0, -GRAVITY_M_PER_S2 * frame.gravity_scale);
        let active = active_attachments_at_step(&settings, step_index, &attachments);
        let mut targets: Vec<rapier_cloth_core::Target> = active
            .iter()
            .map(|(particle, position)| rapier_cloth_core::Target {
                particle: *particle,
                position: *position,
                // Compliant rather than hard targets: dressing pins hold the
                // garment during stitching but cannot create the hard-target/
                // contact conflict that aborts a substep, and stitches can win
                // the local convergence fight at shared waistline vertices.
                compliance: settings.attachment_compliance,
            })
            .collect();
        targets.extend(blend_targets.iter().copied());
        match solver.step_with_contacts(
            &mut cloth,
            h,
            gravity,
            &solver_settings,
            &targets,
            &mut source,
        ) {
            Ok(_report) => {}
            Err(error) => {
                status = DrapeJobStatus::Failed;
                failure_reason = Some(format!(
                    "solver terminated at substep {step_index} of stage {:?}: {error}",
                    frame.stage
                ));
                break;
            }
        }
        step_index += 1;
        let max_velocity = cloth
            .velocities()
            .iter()
            .map(|velocity| velocity.length())
            .fold(0.0f64, f64::max);
        final_max_velocity_mm_per_s = max_velocity * 1000.0;
        // Equilibrium is a percentile property of the garment, not a max
        // property (#73). In dense contact networks a handful of vertices
        // trapped in the deepest compression oscillate with positional
        // jitter of order +/-0.01 mm per substep, which the velocity
        // reconstruction amplifies into 5-50 mm/s spikes while 99% of the
        // garment sits below 1 mm/s (measured). Max-instantaneous-velocity
        // therefore measures numerical jitter of trapped vertices, not
        // garment rest — and degrades with mesh refinement, while the
        // percentile statistic is density-robust. Distributed violence is
        // still caught: avalanche phases read p99 of 3-33 mm/s.
        let rest_velocity = percentile_velocity(&cloth, EQUILIBRIUM_REST_PERCENTILE);
        if frame.stage == DrapeStage::Settle
            && rest_velocity * 1000.0 < settings.equilibrium_velocity_mm_per_s
        {
            equilibrium_streak += 1;
            if equilibrium_streak >= settings.equilibrium_window_steps {
                status = DrapeJobStatus::Equilibrium;
                break;
            }
        } else if frame.stage == DrapeStage::Settle {
            equilibrium_streak = 0;
        }
        // Periodic strain-concentration probe (debug only): where do the
        // highest-stretch edges live as the run evolves. Enabled with
        // DAISY_DEBUG_STRAIN_STEPS=<interval>.
        if let Ok(interval) = std::env::var("DAISY_DEBUG_STRAIN_STEPS") {
            if let Ok(interval) = interval.parse::<usize>() {
                if interval > 0 && step_index % interval == 0 {
                    let positions_now = cloth.positions();
                    let mut ranked: Vec<(f64, f64, usize, usize)> = build
                        .mesh
                        .edges()
                        .iter()
                        .map(|edge| {
                            let a = positions_now[edge.vertices[0] as usize];
                            let b = positions_now[edge.vertices[1] as usize];
                            (
                                a.distance(b) / edge.rest_length - 1.0,
                                edge.rest_length,
                                edge.vertices[0] as usize,
                                edge.vertices[1] as usize,
                            )
                        })
                        .collect();
                    ranked.sort_by(|x, y| y.0.total_cmp(&x.0));
                    let owner = |vertex: usize| -> String {
                        build
                            .regions
                            .iter()
                            .find(|region| region.global_indices.contains(&(vertex as u32)))
                            .map(|region| format!("{}:{:?}", region.source_piece_id, region.side))
                            .unwrap_or_else(|| "?".to_string())
                    };
                    eprintln!(
                        "strain at step {}: mean+ {:.3} maxvel {:.1} mm/s",
                        step_index,
                        {
                            let positive: Vec<f64> =
                                ranked.iter().map(|row| row.0.max(0.0)).collect();
                            positive.iter().sum::<f64>() / positive.len().max(1) as f64
                        },
                        max_velocity * 1000.0
                    );
                    for (strain, rest, va, vb) in ranked.iter().take(4) {
                        let pa = positions_now[*va];
                        eprintln!(
                            "  hot edge rest={:.4} strain={:.0}% a={} ({:.3},{:.3},{:.3}) b={}",
                            rest,
                            strain * 100.0,
                            owner(*va),
                            pa.x,
                            pa.y,
                            pa.z,
                            owner(*vb)
                        );
                    }
                }
            }
        }
    }
    if status == DrapeJobStatus::InProgress && step_index >= settings.max_total_steps {
        status = DrapeJobStatus::IncompleteStepLimit;
        incomplete_reason = Some(format!(
            "reached the hard step budget of {} substeps without satisfying the equilibrium criterion",
            settings.max_total_steps
        ));
    }

    let finished = status != DrapeJobStatus::InProgress;
    let positions = cloth.positions().to_vec();
    let output_artifact = build_output_artifact(artifact, &build, &positions);
    let mut state = snapshot_state(&cloth, step_index, equilibrium_streak, finished, cache_key);
    if !finished {
        state.stage = stage_at_step(&settings, step_index);
    }

    let final_penetration = measure_penetration(form, &positions).ok();
    let final_stitch_separation = Some(measure_stitches(&positions, &build.stitches));
    let final_strain = Some(measure_strain(cloth.mesh(), &positions));
    if self_collision_active {
        if let Some(report) = &mut self_collision_report {
            report.final_crossing_pairs = Some(
                crate::selfrepair::scan_crossing_pairs(&positions, build.mesh.triangles()).len(),
            );
        }
    }

    let diagnostics = DrapeDiagnostics {
        cache_key: cache_key.to_string(),
        fabric: fabric.clone(),
        solver: settings,
        parameter_classification: "physical-unit inputs: surface_density_gsm, contact_thickness_mm; solver-specific behavioral XPBD parameters: stretch_compliance, warp/weft_stretch_scale, bend_compliance, damping, friction, stitch_compliance. Results are physically constrained simulation, not calibrated physical fabric measurement.".to_string(),
        material_axis_usage: match &build.material_mapping {
            Some(mapping) => format!(
                "kernel material model (#32): secant-fitted directional XPBD edge stretch (warp {:.3e}, weft {:.3e}, bias {:.3e} m/N over working strain {:.1}%) with per-hinge directional bending; curve-to-solver mapping error is measured by the swatch harness",
                mapping.warp_secant_compliance,
                mapping.weft_secant_compliance,
                mapping.bias_secant_compliance,
                mapping.working_strain * 100.0
            ),
            None => format!(
                "legacy direction-scaled XPBD edge stretch using N8 grainline material axes (warp scale {}, weft scale {}); isotropic scalar XPBD bending",
                fabric.warp_stretch_scale, fabric.weft_stretch_scale
            ),
        },
        self_collision_note: if fabric.self_collision {
            "self-collision enabled: activates at the settle stage after verified positional repair of residual dressed-state crossings, with continuous collision protection for the remainder of the run; see selfCollisionReport for activation and verification evidence. Cross-seam bending hinges (#71) compose with self-collision: bending corrections yield to cloth-cloth contact pressure, and garment rest is measured by the percentile criterion of #73".to_string()
        } else {
            "self-collision disabled; cloth can pass through itself where panels overlap, and the dressed equilibrium may depend on interpenetration that protective collision would prevent".to_string()
        },
        self_collision_report,
        strain_limiting_note: STRAIN_LIMITING_NOTE.to_string(),
        stage_records: stage_records(&settings, step_index, attachments.total_count()),
        initial_penetration: initial_penetration.unwrap_or(DrapePenetrationDiagnostics {
            penetrating_vertex_count: 0,
            max_penetration_mm: 0.0,
            mean_penetration_mm: 0.0,
        }),
        initial_stitch_mismatch: initial_stitch_mismatch.unwrap_or(DrapeStitchDiagnostics {
            pair_count: 0,
            max_separation_mm: 0.0,
            mean_separation_mm: 0.0,
            p95_separation_mm: 0.0,
        }),
        final_penetration,
        final_stitch_separation,
        final_strain,
        vertex_count: positions.len(),
        triangle_count: build.mesh.triangles().len(),
        stitch_constraint_count: build.stitches.len(),
        cross_seam_hinge_count: build.cross_seam_hinge_count,
        closure_constraint_count: build.closure_pair_count,
        merged_centre_vertex_count: build.merged_centre_vertex_count,
        closure_mode: settings.closure_mode,
        closure_alignment_mean_mm: closure_alignment.map(|(mean, _)| mean).unwrap_or(0.0),
        closure_alignment_max_mm: closure_alignment.map(|(_, max)| max).unwrap_or(0.0),
        simulated_seconds: step_index as f64 / settings.timestep_hz,
        final_max_velocity_mm_per_s,
        incomplete_reason,
        failure_reason,
    };

    Ok(DrapeRunOutput {
        artifact: output_artifact,
        state,
        status,
        diagnostics,
    })
}

#[allow(clippy::too_many_arguments)]
fn failed_output(
    artifact: &GarmentClothArtifact,
    build: &SolverMeshBuild,
    positions: &[rapier_cloth_core::Vec3],
    cache_key: &str,
    fabric: DrapeFabricSettings,
    settings: DrapeSolverSettings,
    reason: String,
    penetration: DrapePenetrationDiagnostics,
) -> DrapeRunOutput {
    let state = DrapeJobState {
        state_version: 1,
        step_index: 0,
        stage: DrapeStage::Finished,
        positions_mm: positions
            .iter()
            .map(|position| solver_to_kernel(*position))
            .collect(),
        velocities_mm_per_s: positions.iter().map(|_| Vec3::new(0.0, 0.0, 0.0)).collect(),
        equilibrium_streak: 0,
        cache_key: cache_key.to_string(),
    };
    DrapeRunOutput {
        artifact: build_output_artifact(artifact, build, positions),
        state,
        status: DrapeJobStatus::Failed,
        diagnostics: DrapeDiagnostics {
            cache_key: cache_key.to_string(),
            fabric,
            solver: settings,
            parameter_classification: String::new(),
            material_axis_usage: String::new(),
            self_collision_note: String::new(),
            self_collision_report: None,
            strain_limiting_note: STRAIN_LIMITING_NOTE.to_string(),
            stage_records: Vec::new(),
            initial_penetration: penetration,
            initial_stitch_mismatch: DrapeStitchDiagnostics {
                pair_count: 0,
                max_separation_mm: 0.0,
                mean_separation_mm: 0.0,
                p95_separation_mm: 0.0,
            },
            final_penetration: None,
            final_stitch_separation: None,
            final_strain: None,
            vertex_count: positions.len(),
            triangle_count: build.mesh.triangles().len(),
            stitch_constraint_count: build.stitches.len(),
            cross_seam_hinge_count: build.cross_seam_hinge_count,
            closure_constraint_count: build.closure_pair_count,
            merged_centre_vertex_count: build.merged_centre_vertex_count,
            closure_mode: settings.closure_mode,
            closure_alignment_mean_mm: 0.0,
            closure_alignment_max_mm: 0.0,
            simulated_seconds: 0.0,
            final_max_velocity_mm_per_s: 0.0,
            incomplete_reason: None,
            failure_reason: Some(reason),
        },
    }
}

/// Deterministic cache identity over every input that can change the result.
pub fn drape_cache_key(
    pattern_json: &str,
    evaluation_json: &str,
    cloth_json: &str,
    drape_json: &str,
) -> String {
    // v2: mirror-centre vertex merging (#58) changed solver topology and
    // output shape for the same inputs; pre-merge cached results must never
    // be served against post-merge behavior.
    // v3: cross-seam bending braces (#71) add stitch constraints for the same
    // inputs; pre-brace cached results must never be served against
    // post-brace behavior.
    // v4: percentile rest-velocity equilibrium (#73) changes the substep at
    // which convergence fires for the same inputs, and self-collision runs
    // additionally dress and separate under reduced friction; pre-criterion
    // cached results must never be served against post-criterion behavior.
    fnv1a_hex(&format!(
        "drape-v4|{pattern_json}|{evaluation_json}|{cloth_json}|{drape_json}"
    ))
}
