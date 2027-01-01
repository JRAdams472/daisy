use crate::{ClothError, Real};

/// A material point on a fixed-topology mesh. It is local to one cloth; the
/// integration boundary additionally associates it with a generational handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfacePoint {
    triangle: u32,
    barycentric: [Real; 3],
}
impl SurfacePoint {
    pub fn new(triangle: u32, barycentric: [Real; 3]) -> Result<Self, ClothError> {
        let sum: Real = barycentric.iter().sum();
        if barycentric
            .iter()
            .any(|b| !b.is_finite() || !(0.0..=1.0).contains(b))
            || !sum.is_finite()
            || (sum - 1.0).abs() > 64.0 * Real::EPSILON
        {
            return Err(ClothError::InvalidParameter(
                "surface barycentric coordinates",
            ));
        }
        Ok(Self {
            triangle,
            barycentric: barycentric.map(|b| b / sum),
        })
    }
    pub fn triangle(self) -> u32 {
        self.triangle
    }
    pub fn barycentric(self) -> [Real; 3] {
        self.barycentric
    }
}
