use crate::error::{KernelError, KernelResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
}

pub fn dist3(a: Vec3, b: Vec3) -> f64 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    let dz = a.z - b.z;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Mesh {
    pub vertices: Vec<Vec3>,
    pub triangles: Vec<[usize; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormLevel {
    pub name: String,
    pub z_mm: f64,
    pub circumference_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DressForm {
    pub levels: Vec<FormLevel>,
    pub depth_to_width_ratio: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FormSection {
    pub z_mm: f64,
    pub circumference_mm: f64,
    pub radius_x_mm: f64,
    pub radius_y_mm: f64,
    pub half_perimeter_mm: f64,
}

fn measurement(parameters: &BTreeMap<String, f64>, name: &str, fallback: f64) -> f64 {
    parameters.get(name).copied().unwrap_or(fallback)
}

/// Builds the prototype measurement-driven form. Vertical coordinates are millimetres
/// above the waist (positive upwards), matching the wrapping stage.
pub fn dress_form_from_measurements(parameters: &BTreeMap<String, f64>) -> KernelResult<DressForm> {
    const MAX_FORM_MEASUREMENT_MM: f64 = 5_000.0;
    for name in [
        "waist",
        "hip",
        "bust",
        "neckSize",
        "hipDepth",
        "backWaistLength",
        "armscyeDepth",
        "skirtLength",
    ] {
        if let Some(value) = parameters.get(name).copied() {
            if !value.is_finite() {
                return Err(KernelError::validation(format!(
                    "Dress-form measurement {name} must be finite"
                )));
            }
            if value <= 0.0 || value > MAX_FORM_MEASUREMENT_MM {
                return Err(KernelError::validation(format!(
                    "Dress-form measurement {name} must be within 1..={MAX_FORM_MEASUREMENT_MM} mm"
                )));
            }
        }
    }

    let waist = measurement(parameters, "waist", 700.0);
    let hip = measurement(parameters, "hip", waist * 1.35);
    let bust = measurement(parameters, "bust", hip);
    let neck = measurement(parameters, "neckSize", bust * 0.42);
    let hip_depth = measurement(parameters, "hipDepth", 206.0).abs().max(1.0);
    let back_waist_length = measurement(parameters, "backWaistLength", hip_depth * 2.0)
        .abs()
        .max(hip_depth + 50.0);
    let armscye_depth = measurement(parameters, "armscyeDepth", back_waist_length * 0.5)
        .abs()
        .max(1.0);
    let lower_length = measurement(parameters, "skirtLength", hip_depth + 10.0)
        .abs()
        .max(hip_depth + 20.0);

    for (name, value) in [
        ("waist", waist),
        ("hip", hip),
        ("bust", bust),
        ("neckSize", neck),
        ("hipDepth", hip_depth),
        ("backWaistLength", back_waist_length),
        ("armscyeDepth", armscye_depth),
        ("skirtLength", lower_length),
    ] {
        if !value.is_finite() {
            return Err(KernelError::validation(format!(
                "Dress-form measurement {name} must be finite"
            )));
        }
        if value <= 0.0 || value > MAX_FORM_MEASUREMENT_MM {
            return Err(KernelError::validation(format!(
                "Dress-form measurement {name} must be within 1..={MAX_FORM_MEASUREMENT_MM} mm"
            )));
        }
    }

    let bust_z = (back_waist_length - armscye_depth).max(back_waist_length * 0.35);
    let mut levels = vec![
        FormLevel {
            name: "lower-form".to_string(),
            z_mm: -lower_length - 20.0,
            circumference_mm: hip * 0.58,
        },
        FormLevel {
            name: "hip".to_string(),
            z_mm: -hip_depth,
            circumference_mm: hip,
        },
        FormLevel {
            name: "waist".to_string(),
            z_mm: 0.0,
            circumference_mm: waist,
        },
        FormLevel {
            name: "bust".to_string(),
            z_mm: bust_z,
            circumference_mm: bust,
        },
        FormLevel {
            name: "shoulder".to_string(),
            z_mm: back_waist_length * 0.88,
            circumference_mm: bust * 0.86,
        },
        FormLevel {
            name: "neck".to_string(),
            z_mm: back_waist_length,
            circumference_mm: neck * 1.15,
        },
    ];
    levels.sort_by(|a, b| a.z_mm.total_cmp(&b.z_mm));
    levels.dedup_by(|next, previous| {
        if (next.z_mm - previous.z_mm).abs() < 1.0 {
            previous.circumference_mm = next.circumference_mm;
            true
        } else {
            false
        }
    });
    Ok(DressForm {
        levels,
        depth_to_width_ratio: 0.72,
    })
}

fn ellipse_radii(circumference_mm: f64, ratio: f64) -> (f64, f64) {
    let r = ratio.clamp(0.2, 1.0);
    let denominator = PI * (3.0 * (1.0 + r) - ((3.0 + r) * (1.0 + 3.0 * r)).sqrt());
    let radius_x = circumference_mm / denominator;
    (radius_x, radius_x * r)
}

impl DressForm {
    pub fn circumference_at_z(&self, z_mm: f64) -> f64 {
        if self.levels.is_empty() {
            return 1.0;
        }
        if z_mm <= self.levels[0].z_mm {
            return self.levels[0].circumference_mm;
        }
        if z_mm >= self.levels[self.levels.len() - 1].z_mm {
            return self.levels[self.levels.len() - 1].circumference_mm;
        }
        for pair in self.levels.windows(2) {
            let lower = &pair[0];
            let upper = &pair[1];
            if z_mm >= lower.z_mm && z_mm <= upper.z_mm {
                let span = upper.z_mm - lower.z_mm;
                if span.abs() < 1e-9 {
                    return upper.circumference_mm;
                }
                let t = (z_mm - lower.z_mm) / span;
                return lower.circumference_mm
                    + (upper.circumference_mm - lower.circumference_mm) * t;
            }
        }
        self.levels[self.levels.len() - 1].circumference_mm
    }

    pub fn section_at_z(&self, z_mm: f64) -> FormSection {
        let circumference = self.circumference_at_z(z_mm).max(1.0);
        let (radius_x_mm, radius_y_mm) = ellipse_radii(circumference, self.depth_to_width_ratio);
        FormSection {
            z_mm,
            circumference_mm: circumference,
            radius_x_mm,
            radius_y_mm,
            half_perimeter_mm: circumference / 2.0,
        }
    }

    pub fn mesh(&self, ring_steps: usize) -> KernelResult<Mesh> {
        if !(8..=256).contains(&ring_steps) {
            return Err(KernelError::validation(
                "Dress-form meshes require 8..=256 ring steps",
            ));
        }
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for level in &self.levels {
            let section = self.section_at_z(level.z_mm);
            for step in 0..ring_steps {
                let theta = 2.0 * PI * step as f64 / ring_steps as f64;
                vertices.push(Vec3::new(
                    section.radius_x_mm * theta.cos(),
                    section.radius_y_mm * theta.sin(),
                    level.z_mm,
                ));
            }
        }
        for ring in 0..self.levels.len().saturating_sub(1) {
            let next_ring = ring + 1;
            for step in 0..ring_steps {
                let following = (step + 1) % ring_steps;
                let a = ring * ring_steps + step;
                let b = ring * ring_steps + following;
                let c = next_ring * ring_steps + step;
                let d = next_ring * ring_steps + following;
                triangles.push([a, c, b]);
                triangles.push([b, c, d]);
            }
        }
        Ok(Mesh {
            vertices,
            triangles,
        })
    }
}

/// Samples the right half of a centred ellipse from back centre (theta -pi/2)
/// through the wearer's right side to front centre (theta +pi/2).
pub fn sample_half_section(
    radius_x_mm: f64,
    radius_y_mm: f64,
    steps: usize,
) -> (Vec<(f64, f64)>, Vec<f64>) {
    let steps = steps.max(2);
    let mut points = Vec::with_capacity(steps + 1);
    let mut cumulative = Vec::with_capacity(steps + 1);
    cumulative.push(0.0);
    for step in 0..=steps {
        let theta = -PI / 2.0 + PI * step as f64 / steps as f64;
        points.push((radius_x_mm * theta.cos(), radius_y_mm * theta.sin()));
        if step > 0 {
            let previous = points[step - 1];
            let current = points[step];
            let dx = current.0 - previous.0;
            let dy = current.1 - previous.1;
            cumulative.push(cumulative[step - 1] + dx.hypot(dy));
        }
    }
    (points, cumulative)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HalfSectionLookup {
    pub points: Vec<(f64, f64)>,
    pub cumulative_lengths: Vec<f64>,
    pub total_length: f64,
    pub depth_to_width_ratio: f64,
}

/// Builds a reusable arc-length lookup for the unit-width half ellipse.
/// Because every form section shares the same aspect ratio, one lookup serves
/// all vertical levels and garment ease scales without per-point resampling.
pub fn half_section_lookup(depth_to_width_ratio: f64, steps: usize) -> HalfSectionLookup {
    let (points, cumulative_lengths) = sample_half_section(1.0, depth_to_width_ratio, steps);
    let total_length = *cumulative_lengths.last().unwrap_or(&0.0);
    HalfSectionLookup {
        points,
        cumulative_lengths,
        total_length,
        depth_to_width_ratio,
    }
}

pub fn point_at_scaled_half_section_arc(
    lookup: &HalfSectionLookup,
    radius_x_mm: f64,
    radius_y_mm: f64,
    arc_mm: f64,
) -> (f64, f64) {
    if lookup.total_length <= 1e-9 || radius_x_mm <= 1e-9 {
        return (0.0, -radius_y_mm);
    }
    let target = (arc_mm / radius_x_mm).clamp(0.0, lookup.total_length);
    let cumulative = &lookup.cumulative_lengths;
    let points = &lookup.points;
    let mut index = 0;
    while index + 1 < cumulative.len() && cumulative[index + 1] < target {
        index += 1;
    }
    // The unit lookup bakes the depth-to-width aspect into its y coordinates.
    // Divide that aspect back out before scaling by the section depth radius,
    // otherwise depth is squashed by the aspect ratio twice.
    let y_scale = if lookup.depth_to_width_ratio > 1e-9 {
        radius_y_mm / lookup.depth_to_width_ratio
    } else {
        radius_x_mm
    };
    if index + 1 >= cumulative.len() {
        let point = points[points.len() - 1];
        return (point.0 * radius_x_mm, point.1 * y_scale);
    }
    let span = cumulative[index + 1] - cumulative[index];
    let t = if span <= 1e-9 {
        0.0
    } else {
        (target - cumulative[index]) / span
    };
    let a = points[index];
    let b = points[index + 1];
    (
        (a.0 + (b.0 - a.0) * t) * radius_x_mm,
        (a.1 + (b.1 - a.1) * t) * y_scale,
    )
}

pub fn point_at_half_section_arc(
    radius_x_mm: f64,
    radius_y_mm: f64,
    arc_mm: f64,
    steps: usize,
) -> (f64, f64) {
    let (points, cumulative) = sample_half_section(radius_x_mm, radius_y_mm, steps);
    let total = *cumulative.last().unwrap_or(&0.0);
    if total <= 1e-9 {
        return (0.0, -radius_y_mm);
    }
    let target = arc_mm.clamp(0.0, total);
    let mut index = 0;
    while index + 1 < cumulative.len() && cumulative[index + 1] < target {
        index += 1;
    }
    if index + 1 >= cumulative.len() {
        return points[points.len() - 1];
    }
    let span = cumulative[index + 1] - cumulative[index];
    let t = if span <= 1e-9 {
        0.0
    } else {
        (target - cumulative[index]) / span
    };
    let a = points[index];
    let b = points[index + 1];
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipse_radii_reproduce_circle_circumference_at_unit_ratio() {
        let circumference = 1000.0;
        let (rx, ry) = ellipse_radii(circumference, 1.0);
        assert!((rx - ry).abs() < 1e-9);
        assert!((2.0 * PI * rx - circumference).abs() < 0.5);
    }

    #[test]
    fn direct_negative_measurements_are_validation_errors() {
        let mut parameters = BTreeMap::new();
        parameters.insert("hipDepth".to_string(), -1.0);
        assert!(dress_form_from_measurements(&parameters).is_err());
    }

    #[test]
    fn arc_position_reaches_back_side_and_front() {
        let (rx, ry) = (150.0, 100.0);
        let (_, cumulative) = sample_half_section(rx, ry, 128);
        let half = *cumulative.last().unwrap();
        let back = point_at_half_section_arc(rx, ry, 0.0, 128);
        let front = point_at_half_section_arc(rx, ry, half, 128);
        assert!((back.0).abs() < 1e-6);
        assert!((back.1 + ry).abs() < 1e-6);
        assert!((front.0).abs() < 1e-6);
        assert!((front.1 - ry).abs() < 1e-6);
        let side = point_at_half_section_arc(rx, ry, half / 2.0, 128);
        assert!(side.0 > rx * 0.8);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum FormSurfaceRelation {
    Inside,
    OnSurface,
    Outside,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FormCollisionResult {
    pub point: Vec3,
    pub relation: FormSurfaceRelation,
    /// Positive outside the solid form, negative inside it, and approximately
    /// zero on the surface. The value is a continuous millimetre clearance
    /// measure for the interpolated elliptical torso. Along sloped portions it
    /// is a ray-based clearance approximation rather than an exact Euclidean
    /// signed distance; the sign and zero level set are exact for the model.
    pub clearance_mm: f64,
    pub z_min_mm: f64,
    pub z_max_mm: f64,
}

impl DressForm {
    pub fn z_range(&self) -> Option<(f64, f64)> {
        let first = self.levels.first()?;
        let last = self.levels.last()?;
        Some((first.z_mm, last.z_mm))
    }

    /// Deterministic solid-form collision query for the measurement-driven
    /// torso. The torso is modelled as horizontally interpolated elliptical
    /// sections with flat elliptical caps at its lowest and highest levels.
    /// The zero level set is continuous and exact for that model. Clearance
    /// magnitude is ray-based horizontally; it is intentionally documented as
    /// an approximate clearance rather than a mathematically exact Euclidean
    /// SDF on sloped torso portions.
    pub fn collision_query(&self, point: Vec3) -> KernelResult<FormCollisionResult> {
        if !point.x.is_finite() || !point.y.is_finite() || !point.z.is_finite() {
            return Err(KernelError::validation(
                "Dress-form collision query point must be finite",
            ));
        }
        if self.levels.len() < 2 {
            return Err(KernelError::validation(
                "Dress-form collision levels require positive vertical extent",
            ));
        }
        if !self.depth_to_width_ratio.is_finite() || self.depth_to_width_ratio <= 0.0 {
            return Err(KernelError::validation(
                "Dress-form collision depth-to-width ratio must be finite and positive",
            ));
        }
        for level in &self.levels {
            if !level.z_mm.is_finite()
                || !level.circumference_mm.is_finite()
                || level.circumference_mm <= 0.0
            {
                return Err(KernelError::validation(
                    "Dress-form collision levels must be finite with positive circumferences",
                ));
            }
        }
        if self
            .levels
            .windows(2)
            .any(|pair| pair[1].z_mm <= pair[0].z_mm)
        {
            return Err(KernelError::validation(
                "Dress-form collision levels must be strictly ordered by z",
            ));
        }
        let (z_min, z_max) = self
            .z_range()
            .ok_or_else(|| KernelError::validation("Dress form requires collision levels"))?;
        if z_max - z_min <= 1e-9 {
            return Err(KernelError::validation(
                "Dress-form collision levels require positive vertical extent",
            ));
        }

        let section = self.section_at_z(point.z.clamp(z_min, z_max));
        let rx = section.radius_x_mm.max(1e-9);
        let ry = section.radius_y_mm.max(1e-9);
        let normalized = ((point.x / rx).powi(2) + (point.y / ry).powi(2)).sqrt();
        let radial = point.x.hypot(point.y);
        let horizontal = if normalized <= 1e-12 {
            -rx.min(ry)
        } else {
            // Distance to the ellipse along the ray through the point. For the
            // moderate depth/width ratios used by the form this is continuous,
            // stable at the centre, and close to perpendicular clearance.
            radial * (normalized - 1.0) / normalized
        };

        let vertical = if point.z < z_min {
            z_min - point.z
        } else if point.z > z_max {
            point.z - z_max
        } else {
            -((point.z - z_min).min(z_max - point.z))
        };

        let outside_horizontal = horizontal.max(0.0);
        let outside_vertical = vertical.max(0.0);
        let clearance = if outside_horizontal > 0.0 || outside_vertical > 0.0 {
            outside_horizontal.hypot(outside_vertical)
        } else {
            // Inside a capped cylinder-like solid, the nearest surface is the
            // closer of the side wall and either flat end cap.
            -((-horizontal).min(-vertical))
        };

        const SURFACE_TOLERANCE_MM: f64 = 1e-7;
        let relation = if clearance.abs() <= SURFACE_TOLERANCE_MM {
            FormSurfaceRelation::OnSurface
        } else if clearance < 0.0 {
            FormSurfaceRelation::Inside
        } else {
            FormSurfaceRelation::Outside
        };
        Ok(FormCollisionResult {
            point,
            relation,
            clearance_mm: clearance,
            z_min_mm: z_min,
            z_max_mm: z_max,
        })
    }
}
