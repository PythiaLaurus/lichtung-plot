//! Internal rendering backend and native SVG implementation.

/// The `Backend` trait and shared types (points, styles, brackets).
pub mod backend;

pub(crate) mod coordinates;
pub(crate) mod geometry;
pub(crate) mod ink;
pub(crate) mod pixel_field;
pub(crate) mod primitives;
pub(crate) mod raster;
pub(crate) mod region;
pub(crate) mod vector;

pub mod svg_backend;
