pub mod api;
pub mod assemble;
pub mod cloth;
pub mod drape;
pub mod error;
pub mod evaluate;
pub mod expr;
pub mod form;
pub mod geometry;
pub mod material;
pub mod measurement_import;
pub mod ops;
pub mod pieces;
pub mod print;
pub mod registry;
pub mod render;
pub mod selfrepair;
pub mod sizechart;
pub mod swatch;
pub mod wrap;

pub fn schema_version() -> u32 {
    1
}
