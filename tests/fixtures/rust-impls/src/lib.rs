//! A two-file trait fixture for the golden rust-analyzer index
//! (.github/workflows/rust-index-golden.yml). The trait is here and its
//! implementer is in `circle.rs`, so an implementer sits in a file other than
//! its trait.

pub mod circle;

/// Something with an area.
pub trait Shape {
    fn area(&self) -> f64;
}
