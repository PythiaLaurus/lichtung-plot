#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "2D bivariate lookup coordinates use standard (u, v, i, j, x, y) symbols"
)]
//! Bivariate lookup tables and multivariate scalar color-scale combinations (`22a`).

use std::sync::Arc;

use crate::style::OpaqueColor;
use crate::theme::color_spaces::{unit_to_u8, ColorSpace, GamutPolicy, HueDirection};
use crate::theme::normalization::Normalization;
use crate::theme::scale_values::ContinuousScaleKind;
use crate::theme::{ColorDomain, ColorScales, ColorStop, ContinuousColorScale, ContinuousColors};
use crate::{Color, Error, Result};

/// Sampling rule for a 2D bivariate [`ColorLut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TableSampling {
    /// Discrete cell lookup: `i = min(floor(u * nx), nx - 1)`, `j` symmetric (`u = 1` hits last cell).
    #[default]
    Cells,
    /// Four-neighbor bilinear interpolation at `u * (nx - 1), v * (ny - 1)` in the declared color space.
    Bilinear,
}

impl TableSampling {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cells => "cells",
            Self::Bilinear => "bilinear",
        }
    }

    /// Parse `"cells"` or `"bilinear"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "cells" => Ok(Self::Cells),
            "bilinear" => Ok(Self::Bilinear),
            other => Err(Error::Data(
                format!("unknown table sampling {other:?}; expected 'cells' or 'bilinear'").into(),
            )),
        }
    }
}

/// Valid domain region shape for a 2D bivariate lookup table (`22a`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TableShape {
    /// Unit square `[0, 1] x [0, 1]`.
    #[default]
    Square,
    /// Inscribed closed disk centered at `(0.5, 0.5)` with radius `0.5` (circumference included).
    Circle,
}

impl TableShape {
    /// Canonical lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Circle => "circle",
        }
    }

    /// Parse `"square"` or `"circle"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "square" => Ok(Self::Square),
            "circle" => Ok(Self::Circle),
            other => Err(Error::Data(
                format!("unknown table shape {other:?}; expected 'square' or 'circle'").into(),
            )),
        }
    }
}

/// Policy for finite in-math-domain tuples falling outside a 2D [`TableShape`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum OutsidePolicy {
    /// Clamp to the region boundary (per-axis for `Square`; true radial projection
    /// `c + 0.5 * (p - c) / ||p - c||` WITHOUT prior square clamp for `Circle`).
    #[default]
    Clamp,
    /// Substitute an explicit complete RGBA paint outside the region (`missing` still wins).
    Color(Color),
}

/// Per-channel encoded sRGB combination formula for [`ComponentColorScale::combine`] (`22a`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColorCombination {
    /// Additive: `clip(Σ c_k, 0, 1)` on encoded sRGB `[0, 1]` channels; alpha is `∏ α_k`.
    SrgbAdd,
    /// Subtractive from white: `clip(Σ c_k - (m - 1), 0, 1)` on encoded sRGB `[0, 1]` channels; alpha is `∏ α_k`.
    SrgbSub,
}

impl ColorCombination {
    /// Canonical lowercase snake_case name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SrgbAdd => "srgb_add",
            Self::SrgbSub => "srgb_sub",
        }
    }

    /// Parse `"srgb_add"` or `"srgb_sub"`.
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "srgb_add" => Ok(Self::SrgbAdd),
            "srgb_sub" => Ok(Self::SrgbSub),
            other => Err(Error::Data(
                format!(
                    "unknown color combination mode {other:?}; expected 'srgb_add' or 'srgb_sub'"
                )
                .into(),
            )),
        }
    }
}

/// Validated non-empty row-major 2D color lookup table `[ny, nx]` (`22a`).
///
/// Row-major convention matches scientific images: first component `u` selects
/// column `i in 0..nx`, second component `v` selects row `j in 0..ny`, reading `lut[j, i]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorLut {
    ny: usize,
    nx: usize,
    entries: Arc<[Color]>,
}

impl ColorLut {
    /// Construct from row-major `entries` of length `ny * nx` (`ny >= 1, nx >= 1`).
    pub fn new(ny: usize, nx: usize, entries: impl IntoIterator<Item = Color>) -> Result<Self> {
        if ny == 0 || nx == 0 {
            return Err(Error::Data(
                format!("bivariate color LUT dimensions must be positive; got [{ny}, {nx}]").into(),
            ));
        }
        let expected = ny
            .checked_mul(nx)
            .ok_or_else(|| Error::Data("bivariate color LUT size overflow".into()))?;
        let vec: Vec<Color> = entries.into_iter().collect();
        if vec.len() != expected {
            return Err(Error::Data(
                format!(
                    "bivariate color LUT expected {expected} ([{ny}, {nx}]) entries; got {}",
                    vec.len()
                )
                .into(),
            ));
        }
        Ok(Self {
            ny,
            nx,
            entries: vec.into(),
        })
    }

    /// Construct from opaque RGB colors `[ny, nx]`.
    pub fn from_opaque(
        ny: usize,
        nx: usize,
        entries: impl IntoIterator<Item = OpaqueColor>,
    ) -> Result<Self> {
        Self::new(ny, nx, entries.into_iter().map(Color::from))
    }

    /// Construct from flat row-major RGB8 bytes `[ny, nx, 3]`.
    pub fn from_rgb8(ny: usize, nx: usize, bytes: &[u8]) -> Result<Self> {
        let expected = ny
            .checked_mul(nx)
            .and_then(|n| n.checked_mul(3))
            .ok_or_else(|| Error::Data("bivariate RGB8 LUT size overflow".into()))?;
        if bytes.len() != expected {
            return Err(Error::Data(
                format!(
                    "bivariate RGB8 LUT expected {expected} ([{ny}, {nx}, 3]) bytes; got {}",
                    bytes.len()
                )
                .into(),
            ));
        }
        Self::new(
            ny,
            nx,
            bytes.chunks_exact(3).map(|c| Color::rgb(c[0], c[1], c[2])),
        )
    }

    /// Construct from flat row-major RGBA8 bytes `[ny, nx, 4]`.
    pub fn from_rgba8(ny: usize, nx: usize, bytes: &[u8]) -> Result<Self> {
        let expected = ny
            .checked_mul(nx)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| Error::Data("bivariate RGBA8 LUT size overflow".into()))?;
        if bytes.len() != expected {
            return Err(Error::Data(
                format!(
                    "bivariate RGBA8 LUT expected {expected} ([{ny}, {nx}, 4]) bytes; got {}",
                    bytes.len()
                )
                .into(),
            ));
        }
        let mut colors = Vec::with_capacity(ny * nx);
        for c in bytes.chunks_exact(4) {
            colors.push(Color::rgba(c[0], c[1], c[2], f64::from(c[3]) / 255.0)?);
        }
        Self::new(ny, nx, colors)
    }

    /// Number of rows `ny` (indexed by second component `v`).
    #[must_use]
    pub const fn rows(&self) -> usize {
        self.ny
    }

    /// Number of columns `nx` (indexed by first component `u`).
    #[must_use]
    pub const fn cols(&self) -> usize {
        self.nx
    }

    /// Flat row-major entries `[ny * nx]`.
    #[must_use]
    pub fn entries(&self) -> &[Color] {
        &self.entries
    }

    /// Exact element lookup `lut[j, i]` where `i` is column (`0..nx`) and `j` is row (`0..ny`).
    pub fn get(&self, col_i: usize, row_j: usize) -> Result<Color> {
        if col_i >= self.nx || row_j >= self.ny {
            return Err(Error::Data(
                format!(
                    "LUT index (col={col_i}, row={row_j}) is out of bounds for table shape [rows={}, cols={}]",
                    self.ny, self.nx
                )
                .into(),
            ));
        }
        Ok(self.entries[row_j * self.nx + col_i])
    }

    /// Whether any cell carries `alpha < 1.0`.
    #[must_use]
    pub fn has_transparency(&self) -> bool {
        self.entries.iter().any(|c| c.get_alpha() < 1.0)
    }
}

/// Multi-component scientific color scale: either a 2D bivariate lookup table
/// (`table`) or an ordered combination of `>= 2` scalar [`ContinuousColorScale`]s (`combine`) (`22a`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentColorScale {
    kind: Box<ComponentScaleKind>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ComponentScaleKind {
    Table {
        lut: ColorLut,
        sampling: TableSampling,
        space: ColorSpace,
        hue_direction: HueDirection,
        gamut: GamutPolicy,
        shape: TableShape,
        outside: OutsidePolicy,
        missing: Option<Color>,
        domains: [Option<std::sync::Arc<ColorDomain>>; 2],
        normalizations: [Normalization; 2],
        labels: [Option<String>; 2],
    },
    Combine {
        scales: Vec<ContinuousColorScale>,
        mode: ColorCombination,
        missing: Option<Color>,
        labels: Vec<Option<String>>,
    },
}

impl ComponentColorScale {
    /// Construct a 2D bivariate table scale (default: `Cells`, `Oklab`, `Square`, `Clamp`, linear auto-domains).
    pub fn table(lut: ColorLut) -> Result<Self> {
        Ok(Self {
            kind: Box::new(ComponentScaleKind::Table {
                lut,
                sampling: TableSampling::Cells,
                space: ColorSpace::Oklab,
                hue_direction: HueDirection::Shorter,
                gamut: GamutPolicy::ReduceChroma,
                shape: TableShape::Square,
                outside: OutsidePolicy::Clamp,
                missing: None,
                domains: [None, None],
                normalizations: [Normalization::Linear, Normalization::Linear],
                labels: [None, None],
            }),
        })
    }

    /// Construct a multivariate combination of `>= 2` ordered scalar color scales.
    pub fn combine(
        scales: impl IntoIterator<Item = ContinuousColorScale>,
        mode: ColorCombination,
    ) -> Result<Self> {
        let vec: Vec<ContinuousColorScale> = scales.into_iter().collect();
        if vec.len() < 2 {
            return Err(Error::Data(
                format!(
                    "ComponentColorScale::combine requires at least 2 scalar scales; got {}",
                    vec.len()
                )
                .into(),
            ));
        }
        let labels = vec![None; vec.len()];
        Ok(Self {
            kind: Box::new(ComponentScaleKind::Combine {
                scales: vec,
                mode,
                missing: None,
                labels,
            }),
        })
    }

    /// Expected component count (`2` for `table`, `scales.len()` for `combine`).
    #[must_use]
    pub fn arity(&self) -> usize {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { .. } => 2,
            ComponentScaleKind::Combine { scales, .. } => scales.len(),
        }
    }

    /// `"table"` or `"combine"`.
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { .. } => "table",
            ComponentScaleKind::Combine { .. } => "combine",
        }
    }

    /// Whether this scale can be serialized into a portable TOML recipe.
    #[must_use]
    pub fn is_portable(&self) -> bool {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { normalizations, .. } => {
                normalizations.iter().all(Normalization::is_portable)
            }
            ComponentScaleKind::Combine { scales, .. } => {
                scales.iter().all(ContinuousColorScale::is_portable)
            }
        }
    }

    /// Whether any table cell, outside/missing override, or component alpha ramp is non-opaque.
    #[must_use]
    pub fn has_transparency(&self) -> bool {
        match self.kind.as_ref() {
            ComponentScaleKind::Table {
                lut,
                outside,
                missing,
                ..
            } => {
                lut.has_transparency()
                    || matches!(outside, OutsidePolicy::Color(c) if c.get_alpha() < 1.0)
                    || missing.is_some_and(|c| c.get_alpha() < 1.0)
            }
            ComponentScaleKind::Combine {
                scales, missing, ..
            } => {
                scales.iter().any(ContinuousColorScale::has_transparency)
                    || missing.is_some_and(|c| c.get_alpha() < 1.0)
            }
        }
    }

    /// Borrow the 2D LUT when this is a `table` scale.
    #[must_use]
    pub fn get_lut(&self) -> Option<&ColorLut> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { lut, .. } => Some(lut),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect table sampling mode when this is a `table` scale.
    #[must_use]
    pub fn get_sampling(&self) -> Option<TableSampling> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { sampling, .. } => Some(*sampling),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect table interpolation space when this is a `table` scale.
    #[must_use]
    pub fn get_space(&self) -> Option<ColorSpace> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { space, .. } => Some(*space),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect table hue interpolation direction when this is a `table` scale.
    #[must_use]
    pub fn get_hue_direction(&self) -> Option<HueDirection> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { hue_direction, .. } => Some(*hue_direction),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect table gamut policy when this is a `table` scale.
    #[must_use]
    pub fn get_gamut(&self) -> Option<GamutPolicy> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { gamut, .. } => Some(*gamut),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect table shape (`Square` or `Circle`) when this is a `table` scale.
    #[must_use]
    pub fn get_shape(&self) -> Option<TableShape> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { shape, .. } => Some(*shape),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect outside policy when this is a `table` scale.
    #[must_use]
    pub fn get_outside(&self) -> Option<OutsidePolicy> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { outside, .. } => Some(*outside),
            ComponentScaleKind::Combine { .. } => None,
        }
    }

    /// Inspect optional explicit missing color (missing ALWAYS overrides outside).
    #[must_use]
    pub fn get_missing(&self) -> Option<Color> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { missing, .. }
            | ComponentScaleKind::Combine { missing, .. } => *missing,
        }
    }

    /// Inspect ordered scalar scales when this is a `combine` scale.
    #[must_use]
    pub fn get_scales(&self) -> Option<&[ContinuousColorScale]> {
        match self.kind.as_ref() {
            ComponentScaleKind::Combine { scales, .. } => Some(scales),
            ComponentScaleKind::Table { .. } => None,
        }
    }

    /// Inspect combination mode when this is a `combine` scale.
    #[must_use]
    pub fn get_combination(&self) -> Option<ColorCombination> {
        match self.kind.as_ref() {
            ComponentScaleKind::Combine { mode, .. } => Some(*mode),
            ComponentScaleKind::Table { .. } => None,
        }
    }

    pub(crate) fn capture_references(&mut self, values: &[crate::NumericValues]) -> Result<()> {
        for (i, value) in values.iter().enumerate() {
            let Some(unit) = value.get_unit() else {
                continue;
            };
            match self.kind.as_mut() {
                ComponentScaleKind::Table { domains, .. } => {
                    if let Some(domain) = &mut domains[i] {
                        if domain.get_unit().is_none() {
                            let (lo, hi) = domain.as_pair();
                            *domain = std::sync::Arc::new(ColorDomain::exact(
                                crate::units::Quantity::new(lo, unit)?,
                                crate::units::Quantity::new(hi, unit)?,
                            )?);
                        }
                    }
                }
                ComponentScaleKind::Combine { scales, .. } => {
                    scales[i].capture_reference(unit.clone());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn reference_unit(&self, index: usize) -> Option<&crate::units::Unit> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { .. } => self.get_component_domain(index)?.get_unit(),
            ComponentScaleKind::Combine { scales, .. } => scales.get(index)?.get_reference_unit(),
        }
    }

    /// Restore one component's source state from an unconverted copy while
    /// retaining every other component's independent prepared state.
    pub(crate) fn restore_component_from(&mut self, original: &Self, index: usize) -> Result<()> {
        match (self.kind.as_mut(), original.kind.as_ref()) {
            (
                ComponentScaleKind::Table {
                    domains,
                    normalizations,
                    ..
                },
                ComponentScaleKind::Table {
                    domains: original_domains,
                    normalizations: original_normalizations,
                    ..
                },
            ) => {
                let domain = domains.get_mut(index).ok_or_else(|| {
                    Error::Data(format!("component index {index} exceeds table arity").into())
                })?;
                let original_domain = original_domains.get(index).ok_or_else(|| {
                    Error::Data(format!("component index {index} exceeds table arity").into())
                })?;
                domain.clone_from(original_domain);
                let normalization = normalizations.get_mut(index).ok_or_else(|| {
                    Error::Data(format!("component index {index} exceeds table arity").into())
                })?;
                let original_normalization =
                    original_normalizations.get(index).ok_or_else(|| {
                        Error::Data(format!("component index {index} exceeds table arity").into())
                    })?;
                normalization.clone_from(original_normalization);
                Ok(())
            }
            (
                ComponentScaleKind::Combine { scales, .. },
                ComponentScaleKind::Combine {
                    scales: original_scales,
                    ..
                },
            ) => {
                let scale = scales.get_mut(index).ok_or_else(|| {
                    Error::Data(format!("component index {index} exceeds combine arity").into())
                })?;
                let original_scale = original_scales.get(index).ok_or_else(|| {
                    Error::Data(format!("component index {index} exceeds combine arity").into())
                })?;
                scale.clone_from(original_scale);
                Ok(())
            }
            _ => Err(Error::Data(
                "cannot restore a component from a different component scale kind".into(),
            )),
        }
    }

    pub(crate) fn convert_measurement(
        &mut self,
        index: usize,
        source: &crate::units::Unit,
        target: &crate::units::Unit,
        relation: Option<crate::units::Equivalency>,
    ) -> Result<()> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table {
                domains,
                normalizations,
                ..
            } => {
                let domain = &mut domains[index];
                let reference = domain
                    .as_deref()
                    .and_then(ColorDomain::get_unit)
                    .unwrap_or(source);
                normalizations[index] =
                    normalizations[index].convert_physical(reference, target, relation)?;
                if let Some(d) = domain.as_deref() {
                    let (lo, hi) = reference
                        .converter_in(target, relation)?
                        .convert_interval(d.as_pair())?;
                    normalizations[index].validate_domain((lo, hi))?;
                    *domain = Some(std::sync::Arc::new(ColorDomain::exact(lo, hi)?));
                }
                Ok(())
            }
            ComponentScaleKind::Combine { scales, .. } => {
                scales[index].convert_physical(source, target, relation)
            }
        }
    }

    /// Inspect optional explicit domain for component `index`.
    #[must_use]
    pub fn get_component_domain(&self, index: usize) -> Option<&ColorDomain> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { domains, .. } => domains.get(index)?.as_deref(),
            ComponentScaleKind::Combine { scales, .. } => scales.get(index)?.get_domain(),
        }
    }

    /// Clone this multi-component scale with per-component explicit domains stripped for `Full` comparison.
    #[must_use]
    pub(crate) fn without_domains(&self) -> Self {
        let mut cloned = self.clone();
        match cloned.kind.as_mut() {
            ComponentScaleKind::Table { domains, .. } => {
                *domains = [None, None];
            }
            ComponentScaleKind::Combine { scales, .. } => {
                for s in scales {
                    *s = s.without_domain();
                }
            }
        }
        cloned
    }

    /// Inspect normalization for component `index`.
    #[must_use]
    pub fn get_component_normalization(&self, index: usize) -> Option<&Normalization> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { normalizations, .. } => normalizations.get(index),
            ComponentScaleKind::Combine { scales, .. } => scales
                .get(index)
                .map(ContinuousColorScale::get_normalization),
        }
    }

    /// Inspect optional display labels for each component axis.
    #[must_use]
    pub fn get_labels(&self) -> &[Option<String>] {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { labels, .. } => labels,
            ComponentScaleKind::Combine { labels, .. } => labels,
        }
    }

    /// Set table sampling (`Cells` or `Bilinear`). Rejects `combine` scales.
    pub fn sampling(mut self, value: TableSampling) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { sampling, .. } => {
                *sampling = value;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table sampling applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set bilinear interpolation color space. Rejects `combine` scales.
    pub fn space(mut self, value: ColorSpace) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { space, .. } => {
                *space = value;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table color space applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set polar hue direction for bilinear interpolation. Rejects `combine` scales.
    pub fn hue_direction(mut self, value: HueDirection) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { hue_direction, .. } => {
                *hue_direction = value;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table hue_direction applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set gamut mapping policy for bilinear interpolation. Rejects `combine` scales.
    pub fn gamut(mut self, value: GamutPolicy) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { gamut, .. } => {
                *gamut = value;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table gamut policy applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set table region shape (`Square` or `Circle`). Rejects `combine` scales.
    pub fn shape(mut self, value: TableShape) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { shape, .. } => {
                *shape = value;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table shape applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set out-of-region policy (`Clamp` or `Color`). Rejects `combine` scales.
    pub fn outside(mut self, value: OutsidePolicy) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { outside, .. } => {
                *outside = value;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table outside policy applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set missing-tuple color (always takes priority over `outside`).
    #[must_use]
    pub fn missing(mut self, value: Option<Color>) -> Self {
        match self.kind.as_mut() {
            ComponentScaleKind::Table { missing, .. }
            | ComponentScaleKind::Combine { missing, .. } => *missing = value,
        }
        self
    }

    /// Set optional explicit domains `[x_domain, y_domain]` for a `table` scale.
    pub fn table_domains(mut self, domains: [Option<ColorDomain>; 2]) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table {
                domains: slot,
                normalizations,
                ..
            } => {
                for (dom, norm) in domains.iter().zip(normalizations.iter()) {
                    if let Some(d) = dom {
                        norm.validate_domain(d.as_pair())?;
                    }
                }
                *slot = domains.map(|d| d.map(std::sync::Arc::new));
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table_domains applies only to ComponentColorScale::table (set domains on each component scale)".into(),
            )),
        }
    }

    /// Set component normalizations `[x_norm, y_norm]` for a `table` scale.
    pub fn table_normalizations(mut self, norms: [Normalization; 2]) -> Result<Self> {
        match self.kind.as_mut() {
            ComponentScaleKind::Table {
                domains,
                normalizations,
                ..
            } => {
                for (dom, norm) in domains.iter().zip(norms.iter()) {
                    norm.validate_log_parameters()?;
                    if let Some(d) = dom {
                        norm.validate_domain(d.as_pair())?;
                    }
                }
                *normalizations = norms;
                Ok(self)
            }
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "table_normalizations applies only to ComponentColorScale::table".into(),
            )),
        }
    }

    /// Set optional component axis labels matching `self.arity()`.
    pub fn labels(mut self, labels: impl IntoIterator<Item = Option<String>>) -> Result<Self> {
        let vec: Vec<Option<String>> = labels.into_iter().collect();
        if vec.len() != self.arity() {
            return Err(Error::Data(
                format!(
                    "component labels length {} does not match scale arity {}",
                    vec.len(),
                    self.arity()
                )
                .into(),
            ));
        }
        match self.kind.as_mut() {
            ComponentScaleKind::Table { labels: slot, .. } => {
                slot[0].clone_from(&vec[0]);
                slot[1].clone_from(&vec[1]);
            }
            ComponentScaleKind::Combine { labels: slot, .. } => *slot = vec,
        }
        Ok(self)
    }

    /// Exact 2D table index lookup `lut[row_j, col_i]` (column `i`, row `j`).
    pub fn at_index(&self, col_i: usize, row_j: usize) -> Result<Color> {
        match self.kind.as_ref() {
            ComponentScaleKind::Table { lut, .. } => lut.get(col_i, row_j),
            ComponentScaleKind::Combine { .. } => Err(Error::Data(
                "at_index is only defined on ComponentColorScale::table".into(),
            )),
        }
    }

    /// Evaluate the color for a tuple when ALL component domains are explicitly fixed.
    /// Rejects automatic domains instead of pretending `[0, 1]`.
    pub fn at(&self, values: &[Option<f64>], owner_scales: Option<&ColorScales>) -> Result<Color> {
        let arity = self.arity();
        if values.len() != arity {
            return Err(Error::Data(
                format!(
                    "ComponentColorScale expected {arity} components; got {}",
                    values.len()
                )
                .into(),
            ));
        }
        let mut domains = Vec::with_capacity(arity);
        for i in 0..arity {
            let Some(dom) = self.get_component_domain(i) else {
                return Err(Error::Data(
                    format!(
                        "ComponentColorScale::at requires an explicit domain on component {i}; automatic domains are only determined once bound to data"
                    )
                    .into(),
                ));
            };
            domains.push(dom.as_pair());
        }
        let prepared = self.prepare(&domains, owner_scales)?;
        prepared.color(values)
    }

    pub(super) fn apply_theme_locks(&mut self, owner: &ColorScales) {
        if let ComponentScaleKind::Combine { scales, .. } = self.kind.as_mut() {
            for scale in scales {
                scale.apply_component_theme_lock(owner);
            }
        }
    }

    /// Prepare a frozen evaluator over resolved per-component `(min, max)` domains.
    pub(crate) fn prepare(
        &self,
        domains: &[(f64, f64)],
        owner_scales: Option<&ColorScales>,
    ) -> Result<ResolvedComponentScale> {
        let arity = self.arity();
        if domains.len() != arity {
            return Err(Error::Data(
                format!(
                    "expected {arity} resolved component domains; got {}",
                    domains.len()
                )
                .into(),
            ));
        }
        match self.kind.as_ref() {
            ComponentScaleKind::Table {
                lut,
                sampling,
                space,
                hue_direction,
                gamut,
                shape,
                outside,
                missing,
                normalizations,
                ..
            } => {
                normalizations[0].validate_domain(domains[0])?;
                normalizations[1].validate_domain(domains[1])?;
                Ok(ResolvedComponentScale::Table {
                    lut: lut.clone(),
                    sampling: *sampling,
                    space: *space,
                    hue_direction: *hue_direction,
                    gamut: *gamut,
                    shape: *shape,
                    outside: *outside,
                    missing: missing.unwrap_or(Color::TRANSPARENT),
                    domains: [domains[0], domains[1]],
                    normalizations: normalizations.clone(),
                })
            }
            ComponentScaleKind::Combine {
                scales,
                mode,
                missing,
                ..
            } => {
                let resolved = prepare_combination(scales, domains, owner_scales, *mode)?;
                Ok(ResolvedComponentScale::Combine {
                    scales: resolved,
                    mode: *mode,
                    missing: missing.unwrap_or(Color::TRANSPARENT),
                })
            }
        }
    }

    /// Train per-component domains using **joint valid tuples** (`22a`):
    /// row `r` participates only when ALL components `0..arity` are `Some(v)`.
    /// Any present non-finite value or normalization-domain error (e.g. log `<= 0`)
    /// is rejected immediately rather than silently excluded.
    pub fn train_domains(&self, columns: &[&[Option<f64>]]) -> Result<Vec<(f64, f64)>> {
        let len = self.checked_column_lengths(columns.iter().map(|column| column.len()))?;
        self.finish_training(self.joint_bounds(0..len, |idx, row| columns[idx][row])?)
    }

    fn checked_column_lengths(
        &self,
        mut lengths: impl ExactSizeIterator<Item = usize>,
    ) -> Result<usize> {
        let arity = self.arity();
        if lengths.len() != arity {
            return Err(Error::Data(
                format!(
                    "ComponentColorScale expected {arity} data components; got {}",
                    lengths.len()
                )
                .into(),
            ));
        }
        let len = lengths.next().expect("at least two components");
        for (idx, length) in (1..).zip(lengths) {
            if length != len {
                return Err(Error::Data(
                    format!(
                        "component {idx} length {length} does not match component 0 length {len}"
                    )
                    .into(),
                ));
            }
        }
        Ok(len)
    }

    /// The numeric channels already hold the selected, unit-converted views.
    /// Read those views directly, applying an optional original row selection.
    pub(crate) fn train_numeric_domains(
        &self,
        columns: &[crate::NumericValues],
        rows: impl IntoIterator<Item = usize>,
    ) -> Result<Vec<(f64, f64)>> {
        self.finish_training(self.joint_numeric_bounds(columns, rows)?)
    }

    pub(super) fn joint_numeric_bounds(
        &self,
        columns: &[crate::NumericValues],
        rows: impl IntoIterator<Item = usize>,
    ) -> Result<Vec<(f64, f64)>> {
        self.checked_column_lengths(columns.iter().map(crate::NumericValues::len))?;
        self.joint_bounds(rows, |idx, row| columns[idx].get(row).flatten())
    }

    fn joint_bounds(
        &self,
        rows: impl IntoIterator<Item = usize>,
        mut get: impl FnMut(usize, usize) -> Option<f64>,
    ) -> Result<Vec<(f64, f64)>> {
        let arity = self.arity();
        let normalizations: Vec<_> = (0..arity)
            .map(|idx| {
                self.get_component_normalization(idx)
                    .expect("validated arity")
            })
            .collect();
        let mut tuple = vec![0.0; arity];
        let mut bounds = vec![(f64::INFINITY, f64::NEG_INFINITY); arity];
        for (index, row) in rows.into_iter().enumerate() {
            if index % 4096 == 0 {
                crate::operation::checkpoint()?;
            }
            let mut complete = true;
            for (idx, (value, normalization)) in tuple.iter_mut().zip(&normalizations).enumerate() {
                if let Some(present) = get(idx, row) {
                    normalization.validate_input(present)?;
                    *value = present;
                } else {
                    complete = false;
                }
            }
            if complete {
                for (&value, (low, high)) in tuple.iter().zip(&mut bounds) {
                    *low = low.min(value);
                    *high = high.max(value);
                }
            }
        }
        Ok(bounds)
    }

    /// Return a domain declaration or trained bounds. Leave an empty
    /// automatic domain pending so a shared contributor can supply it.
    pub(crate) fn component_domain(
        &self,
        index: usize,
        bounds: (f64, f64),
    ) -> Result<(Option<(f64, f64)>, bool)> {
        if let Some(explicit) = self.get_component_domain(index) {
            return Ok((Some(explicit.as_pair()), true));
        }
        if !bounds.0.is_finite() {
            return Ok((None, false));
        }
        let domain = if let Some(scales) = self.get_scales() {
            scales[index]
                .automatic_domain(bounds, &format!("component[{index}]"))?
                .as_pair()
        } else {
            bounds
        };
        Ok((Some(domain), false))
    }

    fn finish_training(&self, bounds: Vec<(f64, f64)>) -> Result<Vec<(f64, f64)>> {
        bounds
            .into_iter()
            .enumerate()
            .map(|(idx, bounds)| {
                let (domain, _) = self.component_domain(idx, bounds)?;
                let domain = domain.ok_or_else(|| {
                    Error::Data(
                        format!(
                            "component {idx} has no jointly valid observations to train an automatic domain; provide explicit component domain limits"
                        )
                        .into(),
                    )
                })?;
                self.get_component_normalization(idx)
                    .expect("validated arity")
                    .validate_domain(domain)?;
                Ok(domain)
            })
            .collect()
    }
}

/// Prepared immutable multi-component color evaluator shared by marks, pixel grids, and 2D guides.
#[derive(Debug, Clone)]
pub(crate) enum ResolvedComponentScale {
    Table {
        lut: ColorLut,
        sampling: TableSampling,
        space: ColorSpace,
        hue_direction: HueDirection,
        gamut: GamutPolicy,
        shape: TableShape,
        outside: OutsidePolicy,
        missing: Color,
        domains: [(f64, f64); 2],
        normalizations: [Normalization; 2],
    },
    Combine {
        scales: Vec<ContinuousColors>,
        mode: ColorCombination,
        missing: Color,
    },
}

impl ResolvedComponentScale {
    /// Evaluate exact complete RGBA color for one component tuple.
    ///
    /// Rules (`22a`):
    /// - Any `None` component -> `missing` (missing ALWAYS takes priority over `outside`).
    /// - Any present invalid input (NaN/inf, log `<= 0`) -> `Err(Error::Data)`.
    /// - Circle radial clamp does NOT clamp to the square beforehand.
    /// - Combine keeps alpha as exact `f64` product `∏ α_k` (`0.0` if any factor is `0.0`).
    pub(crate) fn color(&self, values: &[Option<f64>]) -> Result<Color> {
        match self {
            Self::Table {
                lut,
                sampling,
                space,
                hue_direction,
                gamut,
                shape,
                outside,
                missing,
                domains,
                normalizations,
            } => {
                if values.len() != 2 {
                    return Err(Error::Data(
                        format!("bivariate table expects 2 components; got {}", values.len())
                            .into(),
                    ));
                }
                // Validate any present values before taking the missing branch so NaN / non-positive log
                // are never masked by a missing sibling.
                if let Some(x) = values[0] {
                    normalizations[0].validate_input(x)?;
                }
                if let Some(y) = values[1] {
                    normalizations[1].validate_input(y)?;
                }
                let (Some(x), Some(y)) = (values[0], values[1]) else {
                    return Ok(*missing);
                };
                let mut u = normalizations[0].normalize_unclamped(domains[0], x)?;
                let mut v = normalizations[1].normalize_unclamped(domains[1], y)?;
                match shape {
                    TableShape::Square => {
                        let is_out = !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v);
                        if is_out {
                            match outside {
                                OutsidePolicy::Clamp => {
                                    u = u.clamp(0.0, 1.0);
                                    v = v.clamp(0.0, 1.0);
                                }
                                OutsidePolicy::Color(c) => return Ok(*c),
                            }
                        }
                    }
                    TableShape::Circle => {
                        let dx = u - 0.5;
                        let dy = v - 0.5;
                        let dist = dx.hypot(dy);
                        if dist > 0.5 {
                            match outside {
                                OutsidePolicy::Clamp => {
                                    // True radial projection directly from unclamped (u, v)!
                                    let scale = 0.5 / dist;
                                    u = (0.5 + dx * scale).clamp(0.0, 1.0);
                                    v = (0.5 + dy * scale).clamp(0.0, 1.0);
                                }
                                OutsidePolicy::Color(c) => return Ok(*c),
                            }
                        }
                    }
                }
                sample_lut(lut, u, v, *sampling, *space, *hue_direction, *gamut)
            }
            Self::Combine {
                scales,
                mode,
                missing,
            } => {
                if values.len() != scales.len() {
                    return Err(Error::Data(
                        format!(
                            "combined color scale expects {} components; got {}",
                            scales.len(),
                            values.len()
                        )
                        .into(),
                    ));
                }
                // Validate all present values first.
                for (scale, &entry) in scales.iter().zip(values.iter()) {
                    if let Some(v) = entry {
                        scale.validate_input(v)?;
                    }
                }
                if values.iter().any(Option::is_none) {
                    return Ok(*missing);
                }
                let paints = scales
                    .iter()
                    .zip(values)
                    .map(|(scale, &value)| scale.color_rgba(value));
                mix_component_paints(scales.len(), *mode, paints).map(|(color, _)| color)
            }
        }
    }

    /// Project one axis of a bivariate key. Table samples are normalized
    /// coordinates; combined scales use original data values. Preserve the
    /// included edge of every bin even if it has no floating-point interior.
    #[expect(clippy::cast_precision_loss, reason = "guide grid dimensions")]
    pub(crate) fn guide_axis(&self, index: usize, count: usize) -> Result<Vec<(f64, f64, f64)>> {
        let scalar = match self {
            Self::Combine { scales, .. } => Some(&scales[index]),
            Self::Table { .. } => None,
        };
        if let Some(scale) = scalar {
            if let Some(bins) = scale.guide_bins(|lo, hi, sample| Ok((lo, hi, sample)))? {
                return Ok(bins);
            }
        }
        crate::data::source::collect_source((0..count).map(|i| {
            let low = i as f64 / count as f64;
            let high = (i + 1) as f64 / count as f64;
            let mid = f64::midpoint(low, high);
            let sample = if let Some(scale) = scalar {
                scale.guide_value(mid)?
            } else {
                mid
            };
            Ok((low, high, sample))
        }))
    }

    /// Sample a pair of coordinates from `guide_axis`.
    pub(crate) fn sample_guide_2d(&self, u: f64, v: f64) -> Result<Option<Color>> {
        match self {
            Self::Table {
                lut,
                sampling,
                space,
                hue_direction,
                gamut,
                shape,
                ..
            } => {
                if *shape == TableShape::Circle && (u - 0.5).hypot(v - 0.5) > 0.5 {
                    return Ok(None);
                }
                Ok(Some(sample_lut(
                    lut,
                    u.clamp(0.0, 1.0),
                    v.clamp(0.0, 1.0),
                    *sampling,
                    *space,
                    *hue_direction,
                    *gamut,
                )?))
            }
            Self::Combine { scales, .. } if scales.len() == 2 => {
                Ok(Some(self.color(&[Some(u), Some(v)])?))
            }
            Self::Combine { .. } => Ok(None),
        }
    }
}

/// An authored Theme fallback locks the gradient just like an authored scale.
fn inherits_component_gradient(scale: &ContinuousColorScale, owner: &ColorScales) -> bool {
    !scale.has_gradient()
        && match scale.kind() {
            ContinuousScaleKind::Diverging => !owner.diverging_is_explicit(),
            _ => !owner.sequential_is_explicit(),
        }
}

#[derive(Clone, Copy)]
struct ComponentProfile {
    gray: u8,
    span: u8,
    axes: [usize; 3],
}

/// Contribution budgets in encoded sRGB8 before mixing. Rotate the axes as
/// well as their span: which component carries luminance matters in the mix.
const COMPONENT_PROFILES: [ComponentProfile; 7] = [
    ComponentProfile {
        gray: 102,
        span: 78,
        axes: [0, 1, 2],
    },
    ComponentProfile {
        gray: 93,
        span: 135,
        axes: [0, 2, 1],
    },
    ComponentProfile {
        gray: 102,
        span: 105,
        axes: [1, 2, 0],
    },
    ComponentProfile {
        gray: 118,
        span: 63,
        axes: [2, 0, 1],
    },
    ComponentProfile {
        gray: 135,
        span: 82,
        axes: [0, 2, 1],
    },
    ComponentProfile {
        gray: 92,
        span: 55,
        axes: [0, 1, 2],
    },
    ComponentProfile {
        gray: 143,
        span: 50,
        axes: [2, 1, 0],
    },
];

impl ComponentProfile {
    fn gradient(
        self,
        scale: ContinuousColorScale,
        mode: ColorCombination,
        ordinal: usize,
        unlocked: usize,
        mixed: bool,
    ) -> Result<ContinuousColorScale> {
        let kind = scale.kind();
        let axis = self.axes[ordinal % 3];
        let cross = self.axes[(ordinal + 1) % 3];
        let span = u8::try_from(usize::from(self.span) / unlocked.div_ceil(3)).unwrap();
        let share = |amount: u8| {
            let amount = usize::from(amount);
            u8::try_from(amount / unlocked + usize::from(ordinal < amount % unlocked)).unwrap()
        };
        // Leave locked contributors the most budget we can. Signed and
        // periodic channels still need room on both sides of their neutral.
        let gray = match (mode, kind, mixed) {
            (
                ColorCombination::SrgbAdd,
                ContinuousScaleKind::Diverging | ContinuousScaleKind::Cyclic,
                _,
            ) => share(self.gray.saturating_add(self.span)),
            (
                ColorCombination::SrgbSub,
                ContinuousScaleKind::Diverging | ContinuousScaleKind::Cyclic,
                _,
            )
            | (ColorCombination::SrgbSub, _, false) => 255 - share(255 - self.gray),
            (ColorCombination::SrgbAdd, _, true) => 0,
            (ColorCombination::SrgbSub, _, true) => 255,
            (ColorCombination::SrgbAdd, _, false) => share(self.gray),
        };
        let change = |channel: usize, up: bool, amount: u8| {
            let mut rgb = [gray; 3];
            rgb[channel] = if up {
                gray.saturating_add(amount)
            } else {
                gray.saturating_sub(amount)
            };
            OpaqueColor::rgb(rgb[0], rgb[1], rgb[2])
        };
        let neutral = OpaqueColor::rgb(gray, gray, gray);
        match kind {
            ContinuousScaleKind::Diverging => {
                let wing = |channel, share: u8| {
                    let mut rgb = [gray; 3];
                    rgb[axis] -= span.min(gray / 2);
                    rgb[channel] -= (span / share).min(gray / 3);
                    OpaqueColor::rgb(rgb[0], rgb[1], rgb[2])
                };
                let stops = [
                    ColorStop::new(0.0, wing(cross, 3))?,
                    ColorStop::new(0.5, neutral)?,
                    ColorStop::new(1.0, wing(self.axes[(ordinal + 2) % 3], 2))?,
                ];
                scale.with_component_stops(stops)
            }
            ContinuousScaleKind::Cyclic => {
                let radius = (span / 2).min(gray.min(255 - gray));
                let first = change(axis, true, radius);
                let stops = [
                    ColorStop::new(0.0, first)?,
                    ColorStop::new(0.25, change(cross, true, radius))?,
                    ColorStop::new(0.5, change(axis, false, radius))?,
                    ColorStop::new(0.75, change(cross, false, radius))?,
                    ColorStop::new(1.0, first)?,
                ];
                scale.with_component_stops(stops)
            }
            ContinuousScaleKind::Sequential | ContinuousScaleKind::Binned => {
                // Higher values darken on the component's own axis. Encoded
                // sRGB interpolation keeps the contribution within budget.
                let (start, end) = match mode {
                    ColorCombination::SrgbAdd => (change(axis, true, span), neutral),
                    ColorCombination::SrgbSub => (neutral, change(axis, false, span)),
                };
                scale.with_component_stops([ColorStop::new(0.0, start)?, ColorStop::new(1.0, end)?])
            }
        }
    }
}

fn prepare_combination(
    scales: &[ContinuousColorScale],
    domains: &[(f64, f64)],
    owner: Option<&ColorScales>,
    mode: ColorCombination,
) -> Result<Vec<ContinuousColors>> {
    let inherits = |scale: &ContinuousColorScale| {
        owner.is_some_and(|owner| inherits_component_gradient(scale, owner))
    };
    let unlocked = scales.iter().filter(|scale| inherits(scale)).count();
    let mixed = unlocked != scales.len();
    let mut profiles = COMPONENT_PROFILES.into_iter();
    let first = profiles.next().expect("nonempty profiles");
    let mut ordinal = 0;
    let mut best = Vec::with_capacity(scales.len());
    for (scale, &domain) in scales.iter().zip(domains) {
        let inherited = inherits(scale);
        let mut selection = match owner {
            // Custom inputs retain the usual validation and callback
            // sequence even when the inherited stops will be replaced.
            Some(owner) if !inherited || !scale.get_normalization().is_portable() => {
                scale.resolved_in(owner)?
            }
            _ if inherited || scale.has_gradient() => scale.clone(),
            _ => return Err(Error::Data(
                "ComponentColorScale::combine component scale has no gradient (attach a gradient or resolve inside a theme)".into(),
            )),
        };
        if inherited {
            selection = first.gradient(selection, mode, ordinal, unlocked, mixed)?;
            ordinal += 1;
        }
        best.push(ContinuousColors::selected(domain, &selection)?);
    }

    // An authored callback is never replayed to evaluate a candidate.
    if unlocked == 0
        || scales
            .iter()
            .any(|scale| !scale.get_normalization().is_portable())
    {
        return Ok(best);
    }
    let Some(tracks) = combination_tracks(&best, scales)? else {
        return Ok(best);
    };
    let mut score = match score_combination(&best, mode, &tracks) {
        Ok(score) => score,
        // An authored strict gamut policy can reject a speculative
        // sample that is never needed for actual marks.
        Err(Error::Data(_)) => return Ok(best),
        Err(error) => return Err(error),
    };
    for profile in profiles {
        crate::operation::check()?;
        let mut ordinal = 0;
        let mut candidate = Vec::with_capacity(best.len());
        for ((scale, &domain), previous) in scales.iter().zip(domains).zip(&best) {
            if inherits(scale) {
                let selected = profile.gradient(scale.clone(), mode, ordinal, unlocked, mixed)?;
                candidate.push(ContinuousColors::selected(domain, &selected)?);
                ordinal += 1;
            } else {
                candidate.push(previous.clone());
            }
        }
        let next = match score_combination(&candidate, mode, &tracks) {
            Ok(score) => score,
            Err(Error::Data(_)) => continue,
            Err(error) => return Err(error),
        };
        if next.better_than(score) {
            best = candidate;
            score = next;
        }
    }
    Ok(best)
}

fn combination_tracks(
    scales: &[ContinuousColors],
    declarations: &[ContinuousColorScale],
) -> Result<Option<Vec<Vec<f64>>>> {
    let mut tracks = Vec::with_capacity(scales.len());
    for (scale, declaration) in scales.iter().zip(declarations) {
        let values = if let Some(bins) = scale.guide_bins(|_, _, value| Ok(value))? {
            // Included edges select every real bin, even if the interval
            // is narrower than a guide sample or has no f64 interior.
            bins
        } else {
            let (low, high) = scale.domain();
            let mut values = vec![low, high];
            for step in 1..8 {
                let Ok(value) = scale.guide_value(f64::from(step) / 8.0) else {
                    // A forward mapping can work where an inverse cannot.
                    return Ok(None);
                };
                values.push(value);
            }
            values.extend(declaration.get_center());
            values.sort_by(f64::total_cmp);
            values.dedup_by(|a, b| a.to_bits() == b.to_bits());
            values
        };
        tracks.push(values);
    }
    Ok(Some(tracks))
}

#[derive(Clone, Copy)]
struct CombinationScore {
    interchangeable: usize,
    repeated_steps: usize,
    reference_visibility: f64,
    nearest_step: f64,
    clipped: usize,
}

impl CombinationScore {
    fn better_than(self, other: Self) -> bool {
        (self.interchangeable, self.repeated_steps)
            .cmp(&(other.interchangeable, other.repeated_steps))
            .then_with(|| {
                other
                    .reference_visibility
                    .total_cmp(&self.reference_visibility)
            })
            .then_with(|| self.clipped.cmp(&other.clipped))
            .then_with(|| other.nearest_step.total_cmp(&self.nearest_step))
            .is_lt()
    }

    fn sample(&mut self, mode: ColorCombination, tuple: &[Color]) -> Result<Color> {
        use crate::theme::contrast::{contrast, linear_channel, luminance};
        let (color, clipped) =
            mix_component_paints(tuple.len(), mode, tuple.iter().copied().map(Ok))?;
        self.clipped += usize::from(clipped);
        // Fixed reference backgrounds make the evaluator stable across point
        // and field roles. The viewing background need not be either.
        let rgb = [color.red(), color.green(), color.blue()];
        let light = luminance(rgb.map(linear_channel));
        let alpha = color.get_alpha();
        for reference in [0.0, 1.0] {
            let linear_mix = alpha.mul_add(light - reference, reference);
            let encoded_mix = rgb.map(|code| {
                crate::theme::color_spaces::srgb_decode(
                    alpha.mul_add(f64::from(code) / 255.0 - reference, reference),
                )
            });
            self.reference_visibility = self
                .reference_visibility
                .min(contrast(linear_mix, reference) / 3.0)
                .min(contrast(luminance(encoded_mix), reference) / 3.0);
        }
        Ok(color)
    }

    fn compare(&mut self, first: Color, second: Color) -> Result<()> {
        let first = first.components(ColorSpace::Oklab)?;
        let second = second.components(ColorSpace::Oklab)?;
        let distance = first
            .into_iter()
            .zip(second)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>();
        self.repeated_steps += usize::from(distance == 0.0);
        self.nearest_step = self.nearest_step.min(distance);
        Ok(())
    }
}

fn score_combination(
    scales: &[ContinuousColors],
    mode: ColorCombination,
    tracks: &[Vec<f64>],
) -> Result<CombinationScore> {
    let mut score = CombinationScore {
        interchangeable: 0,
        repeated_steps: 0,
        reference_visibility: 1.0,
        nearest_step: f64::INFINITY,
        clipped: 0,
    };
    // Evaluate each axis once per candidate. Joint probes reuse these
    // paints and run the same ordered sRGB8/alpha arithmetic as marks.
    let paints = scales
        .iter()
        .zip(tracks)
        .map(|(scale, track)| {
            crate::data::source::collect_source(
                track.iter().map(|&value| scale.color_rgba(Some(value))),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let mut tuple = vec![Color::TRANSPARENT; paints.len()];
    for section in 0..3 {
        for (selected, track) in tuple.iter_mut().zip(&paints) {
            *selected = track[section * (track.len() - 1) / 2];
        }
        // Each axis varies with the others fixed at low, middle or high.
        // This includes real bin neighbors and takes no Cartesian product.
        let mut endpoints = Vec::with_capacity(paints.len());
        for (axis, track) in paints.iter().enumerate() {
            crate::operation::check()?;
            let reference = tuple[axis];
            let mut previous = None;
            let endpoint = if section == 0 { track.len() - 1 } else { 0 };
            for (index, &paint) in track.iter().enumerate() {
                if index % 4096 == 0 {
                    crate::operation::check()?;
                }
                tuple[axis] = paint;
                let color = score.sample(mode, &tuple)?;
                if let Some(previous) = previous {
                    score.compare(previous, color)?;
                }
                if index == endpoint && track.len() > 1 {
                    endpoints.push([color.red(), color.green(), color.blue()]);
                }
                previous = Some(color);
            }
            tuple[axis] = reference;
        }
        // An identical excursion on two different axes loses the component's
        // identity. Group the tested anchors without examining all pairs.
        endpoints.sort_unstable();
        score.interchangeable += endpoints
            .windows(2)
            .filter(|pair| pair[0] == pair[1])
            .count();
    }
    Ok(score)
}

fn mix_component_paints(
    arity: usize,
    mode: ColorCombination,
    paints: impl IntoIterator<Item = Result<Color>>,
) -> Result<(Color, bool)> {
    let mut sums = [0.0; 3];
    let mut alpha = 1.0;
    for color in paints {
        let color = color?;
        sums[0] += f64::from(color.red()) / 255.0;
        sums[1] += f64::from(color.green()) / 255.0;
        sums[2] += f64::from(color.blue()) / 255.0;
        alpha *= color.get_alpha();
    }
    if mode == ColorCombination::SrgbSub {
        #[expect(clippy::cast_precision_loss, reason = "small component scale count")]
        let offset = (arity - 1) as f64;
        for channel in &mut sums {
            *channel -= offset;
        }
    }
    if alpha == 0.0 {
        alpha = 0.0;
    }
    // Ignore binary64 error at exact encoded endpoints when scoring clipping.
    let clipped = sums
        .into_iter()
        .any(|channel| !(-f64::EPSILON..=1.0 + f64::EPSILON).contains(&channel));
    let [red, green, blue] = sums.map(|channel| unit_to_u8(channel.clamp(0.0, 1.0)));
    Ok((
        Color::rgba(red, green, blue, alpha.clamp(0.0, 1.0))?,
        clipped,
    ))
}

fn sample_lut(
    lut: &ColorLut,
    u: f64,
    v: f64,
    sampling: TableSampling,
    space: ColorSpace,
    hue_direction: HueDirection,
    gamut: GamutPolicy,
) -> Result<Color> {
    let nx = lut.cols();
    let ny = lut.rows();
    match sampling {
        TableSampling::Cells => {
            #[expect(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "u/v are clamped to [0, 1] and nx/ny >= 1"
            )]
            let i = ((u.clamp(0.0, 1.0) * nx as f64).floor() as usize).min(nx - 1);
            #[expect(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "u/v are clamped to [0, 1] and nx/ny >= 1"
            )]
            let j = ((v.clamp(0.0, 1.0) * ny as f64).floor() as usize).min(ny - 1);
            lut.get(i, j)
        }
        TableSampling::Bilinear => {
            #[expect(clippy::cast_precision_loss, reason = "LUT dimension")]
            let fx = if nx == 1 {
                0.0
            } else {
                u.clamp(0.0, 1.0) * (nx - 1) as f64
            };
            #[expect(clippy::cast_precision_loss, reason = "LUT dimension")]
            let fy = if ny == 1 {
                0.0
            } else {
                v.clamp(0.0, 1.0) * (ny - 1) as f64
            };
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "fx/fy >= 0"
            )]
            let i0 = (fx.floor() as usize).min(nx - 1);
            let i1 = (i0 + 1).min(nx - 1);
            #[expect(clippy::cast_precision_loss, reason = "LUT index")]
            let tx = (fx - i0 as f64).clamp(0.0, 1.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "fx/fy >= 0"
            )]
            let j0 = (fy.floor() as usize).min(ny - 1);
            let j1 = (j0 + 1).min(ny - 1);
            #[expect(clippy::cast_precision_loss, reason = "LUT index")]
            let ty = (fy - j0 as f64).clamp(0.0, 1.0);

            let c00 = lut.get(i0, j0)?;
            let c10 = lut.get(i1, j0)?;
            let c01 = lut.get(i0, j1)?;
            let c11 = lut.get(i1, j1)?;
            crate::theme::color_spaces::mix_color_bilinear(
                c00,
                c10,
                c01,
                c11,
                tx,
                ty,
                space,
                hue_direction,
                gamut,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joint_bounds_read_every_selected_value_once() -> Result<()> {
        for n in [128, 256] {
            for m in [2, 4, 8] {
                let scale = ComponentColorScale::combine(
                    vec![ContinuousColorScale::sequential(None, None)?; m],
                    ColorCombination::SrgbAdd,
                )?;
                for incomplete in [false, true] {
                    let mut visits = 0;
                    let bounds = scale.joint_bounds(1..n, |column, row| {
                        visits += 1;
                        if incomplete && row < n - 1 && column == row % m {
                            return None;
                        }
                        Some(f64::from(u32::try_from(row + column).unwrap()))
                    })?;
                    assert_eq!(visits, (n - 1) * m);
                    for (index, (low, high)) in bounds.into_iter().enumerate() {
                        let first = if incomplete { n - 1 } else { 1 };
                        assert!(
                            (low - f64::from(u32::try_from(first + index).unwrap())).abs() < 0.1
                        );
                        assert!(
                            (high - f64::from(u32::try_from(n - 1 + index).unwrap())).abs() < 0.1
                        );
                    }
                }
            }
        }
        let scalar = ContinuousColorScale::sequential(None, None)?
            .normalization(Normalization::log(10.0)?)?;
        let scale =
            ComponentColorScale::combine([scalar.clone(), scalar], ColorCombination::SrgbAdd)?;
        assert!(scale.train_domains(&[&[None], &[Some(0.0)]]).is_err());
        Ok(())
    }
    #[test]
    fn inherited_components_match_scatter_field_and_guide() -> Result<()> {
        let theme = crate::Theme::publication();
        let appearance = theme.resolve()?;
        let scalar = ContinuousColorScale::sequential(None, Some(ColorDomain::exact(0., 1.)?))?;
        for mode in [ColorCombination::SrgbAdd, ColorCombination::SrgbSub] {
            let spec = ComponentColorScale::combine([scalar.clone(), scalar.clone()], mode)?;
            let prepared = spec.prepare(&[(0., 1.); 2], Some(theme.color_scales()))?;
            let track = prepared.guide_axis(0, 16)?;
            let low = track[1].2;
            let high = track[14].2;
            let points = [[Some(low), Some(high)], [Some(high), Some(low)]];
            let paint = [
                spec.at(&points[0], Some(theme.color_scales()))?,
                spec.at(&points[1], Some(theme.color_scales()))?,
            ];
            assert_ne!(paint[0], paint[1]);
            assert_eq!(prepared.sample_guide_2d(low, high)?, Some(paint[0]));
            assert_eq!(prepared.sample_guide_2d(high, low)?, Some(paint[1]));
            let numeric = [
                crate::NumericValues::new("u", [low, high]),
                crate::NumericValues::new("v", [high, low]),
            ];
            let scatter = crate::Plot::scatter(
                crate::NumericValues::new("x", [1., 2.]),
                crate::NumericValues::new("y", [2., 1.]),
            )
            .theme(theme.clone())
            .point_color(crate::scales::ColorChannel::components(
                numeric,
                spec.clone(),
            )?)
            .size(800, 480);
            let svg = scatter.render()?.encode(crate::output::Format::svg())?;
            let document = roxmltree::Document::parse(std::str::from_utf8(svg.as_ref()).unwrap())
                .expect("rendered SVG");
            let drawn: Vec<_> = document
                .descendants()
                .filter(|node| {
                    node.has_tag_name("circle")
                        && node
                            .parent_element()
                            .is_some_and(|parent| parent.attribute("clip-path").is_some())
                })
                .filter_map(|node| node.attribute("fill"))
                .collect();
            let hex = paint.map(|c| format!("#{:02X}{:02X}{:02X}", c.red(), c.green(), c.blue()));
            assert_eq!(drawn, hex);
            let key: Vec<_> = document
                .root_element()
                .children()
                .filter(|node| node.has_tag_name("polygon"))
                .filter_map(|node| node.attribute("fill"))
                .collect();
            assert_eq!(key.len(), 256);
            assert_eq!(key[14 * 16 + 1], hex[0]);
            assert_eq!(key[16 + 14], hex[1]);
            let pixels = crate::elements::PixelData::components(
                [
                    (1, 2, vec![Some(low), Some(high)]),
                    (1, 2, vec![Some(high), Some(low)]),
                ],
                spec,
            )?;
            let (_, _, _, _, frozen) = pixels.prepare_frozen_source(&appearance, None)?;
            let crate::render::pixel_field::FrozenPixelSource::Rgba8 { pixels } = frozen else {
                panic!("component field freezes exact RGBA");
            };
            assert_eq!(
                &*pixels,
                paint
                    .into_iter()
                    .flat_map(crate::render::pixel_field::color_to_rgba8_ties_even)
                    .collect::<Vec<_>>()
            );
        }
        Ok(())
    }

    #[test]
    fn each_component_keeps_its_real_bins_and_direction() -> Result<()> {
        let theme = crate::Theme::publication();
        for arity in [2, 3] {
            for mode in [ColorCombination::SrgbAdd, ColorCombination::SrgbSub] {
                for upper in [0.28_f64, 0.75] {
                    for right_closed in [false, true] {
                        let scalar = ContinuousColorScale::binned(
                            [0.0, 0.25, upper, 1.0],
                            right_closed,
                            None,
                        )?;
                        let spec = ComponentColorScale::combine(vec![scalar; arity], mode)?;
                        let resolved =
                            spec.prepare(&vec![(0., 1.); arity], Some(theme.color_scales()))?;
                        let mut tuple = vec![Some(0.5); arity];
                        let mut low_anchors = Vec::new();
                        for axis in 0..arity {
                            let mut sample = |value| {
                                tuple[axis] = Some(value);
                                resolved.color(&tuple)
                            };
                            let low = sample(0.)?;
                            let middle = sample(f64::midpoint(0.25, upper))?;
                            let high = sample(1.)?;
                            let l = |color: Color| {
                                Ok::<_, Error>(color.components(ColorSpace::Oklab)?[0])
                            };
                            assert!(l(low)? > l(middle)? && l(middle)? > l(high)?);
                            for (edge, before, after) in
                                [(0.25_f64, low, middle), (upper, middle, high)]
                            {
                                assert_eq!(sample(edge.next_down())?, before);
                                assert_eq!(sample(edge.next_up())?, after);
                                assert_eq!(
                                    sample(edge)?,
                                    if right_closed { before } else { after }
                                );
                            }
                            assert!(!low_anchors.contains(&low));
                            low_anchors.push(low);
                            tuple[axis] = Some(0.5);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn explicit_contributions_and_table_rgba_are_unchanged() -> Result<()> {
        use crate::theme::SequentialGradient;

        let domain = ColorDomain::exact(0., 1.)?;
        let gradient = SequentialGradient::new([
            ColorStop::new(0.0, OpaqueColor::rgb(0, 0, 0))?,
            ColorStop::new(1.0, OpaqueColor::rgb(140, 90, 20))?,
        ])?;
        let scalar = ContinuousColorScale::sequential(Some(gradient), Some(domain.clone()))?
            .alpha_range(Some((0., 0.75)))?;
        let missing = Color::rgba(7, 27, 71, 0.25)?;
        let add = ComponentColorScale::combine(
            [scalar.clone(), scalar.clone()],
            ColorCombination::SrgbAdd,
        )?
        .missing(Some(missing));
        for samples in [[Some(0.), Some(1.)], [Some(1.), Some(0.)]] {
            assert_eq!(add.at(&samples, None)?, Color::rgba(140, 90, 20, 0.)?);
        }
        assert_eq!(
            add.at(&[Some(1.); 2], None)?,
            Color::rgba(255, 180, 40, 0.5625)?
        );
        assert_eq!(add.at(&[None, Some(1.)], None)?, missing);
        assert!(add.at(&[None, Some(f64::NAN)], None).is_err());
        let sub =
            ComponentColorScale::combine([scalar.clone(), scalar], ColorCombination::SrgbSub)?;
        assert_eq!(
            sub.at(&[Some(1.); 2], None)?,
            Color::rgba(25, 0, 0, 0.5625)?
        );

        let theme = crate::Theme::publication();
        let locked = theme
            .color_scales()
            .clone()
            .sequential(theme.color_scales().get_sequential().clone())?;
        let first = ContinuousColorScale::sequential(None, Some(domain.clone()))?;
        let explicit = ContinuousColorScale::sequential(
            Some(theme.color_scales().get_sequential().clone()),
            Some(domain.clone()),
        )?;
        let inherit_spec =
            ComponentColorScale::combine([first.clone(), first], ColorCombination::SrgbAdd)?;
        let explicit_spec =
            ComponentColorScale::combine([explicit.clone(), explicit], ColorCombination::SrgbAdd)?;
        for tuple in [
            [Some(0.), Some(1.)],
            [Some(1.), Some(0.)],
            [Some(0.25), Some(0.7)],
        ] {
            assert_eq!(
                inherit_spec.at(&tuple, Some(&locked))?,
                explicit_spec.at(&tuple, None)?
            );
        }

        let entries = [
            Color::rgb(17, 31, 101),
            missing,
            Color::rgb(117, 150, 160),
            Color::rgb(183, 27, 130),
        ];
        let outside = Color::rgb(8, 9, 10);
        let table = ComponentColorScale::table(ColorLut::new(2, 2, entries)?)?
            .table_domains([Some(domain.clone()), Some(domain)])?
            .outside(OutsidePolicy::Color(outside))?
            .missing(Some(missing));
        for (idx, (u, v)) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(table.at(&[Some(u), Some(v)], Some(&locked))?, entries[idx]);
            assert_eq!(table.at_index(idx % 2, idx / 2)?, entries[idx]);
        }
        assert_eq!(table.at(&[Some(2.), Some(0.5)], Some(&locked))?, outside);
        assert_eq!(table.at(&[Some(2.), None], Some(&locked))?, missing);
        Ok(())
    }

    #[test]
    fn inherited_combination_does_not_replay_custom_normalization() -> Result<()> {
        use std::sync::Mutex;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let norm = Normalization::function(
            {
                let calls = Arc::clone(&calls);
                move |x| {
                    calls.lock().unwrap().push((true, x.to_bits()));
                    Ok(x * x)
                }
            },
            {
                let calls = Arc::clone(&calls);
                move |y| {
                    calls.lock().unwrap().push((false, y.to_bits()));
                    Ok(y.sqrt())
                }
            },
        );
        let domain = ColorDomain::exact(0., 1.)?;
        let scalar = ContinuousColorScale::sequential(None, Some(domain))?.normalization(norm)?;
        let spec = ComponentColorScale::combine(
            [scalar.clone(), scalar.clone()],
            ColorCombination::SrgbAdd,
        )?;
        let theme = crate::Theme::publication();
        let owner = theme.color_scales();
        let values = [Some(0.75), Some(0.25)];
        calls.lock().unwrap().clear();
        spec.at(&values, Some(owner))?;
        let actual = std::mem::take(&mut *calls.lock().unwrap());
        let resolve = || ContinuousColors::selected((0., 1.), &scalar.resolved_in(owner)?);
        let baseline = ResolvedComponentScale::Combine {
            scales: vec![resolve()?, resolve()?],
            mode: ColorCombination::SrgbAdd,
            missing: Color::TRANSPARENT,
        };
        baseline.color(&values)?;
        assert_eq!(*calls.lock().unwrap(), actual);
        Ok(())
    }
    #[test]
    fn full_component_domains_keep_identical_rendered_color_across_mounts() -> Result<()> {
        use crate::scales::{ColorChannel, ScaleChannel};
        let scalar = ContinuousColorScale::sequential(None, None)?;
        let scale =
            ComponentColorScale::combine([scalar.clone(), scalar], ColorCombination::SrgbSub)?;
        let scatter = |first, second| -> Result<_> {
            Ok(crate::Plot::scatter(
                crate::NumericValues::new("x", [1., 2.]),
                crate::NumericValues::new("y", [2., 1.]),
            )
            .point_color(
                ColorChannel::components(
                    [
                        crate::NumericValues::new("u", [first, 0.5]),
                        crate::NumericValues::new("v", [second, 0.5]),
                    ],
                    scale.clone(),
                )?
                .component_units([Some("m"), Some("s")])?,
            )
            .legend(crate::guides::LegendPolicy::Hidden))
        };
        let canvas = crate::Canvas::grid(1, 2)?
            .size(1200, 520)
            .panel(0, 0, scatter(0., 1.)?.theme(crate::Theme::publication()))?
            .panel(0, 1, scatter(1., 0.)?.theme(crate::Theme::nature()))?
            .scale_group(ScaleChannel::PointColor, [(0, 0), (0, 1)])?;
        let svg = canvas.render()?.encode(crate::output::Format::svg())?;
        let document = roxmltree::Document::parse(std::str::from_utf8(svg.as_ref()).unwrap())
            .expect("rendered SVG");
        let drawn: Vec<_> = document
            .descendants()
            .filter(|node| node.has_tag_name("circle"))
            .filter_map(|node| node.attribute("fill"))
            .collect();
        assert_eq!(drawn.len(), 4);
        assert_ne!(drawn[0], drawn[2]);
        assert_eq!(drawn[1], drawn[3]);

        let theme = crate::Theme::publication();
        let colors = theme
            .color_scales()
            .clone()
            .sequential(theme.color_scales().get_sequential().clone())?;
        let locked = theme.customize().color_scales(colors).build()?;
        let rejected = crate::Canvas::grid(1, 2)?
            .size(1200, 520)
            .panel(0, 0, scatter(0., 1.)?.theme(locked))?
            .panel(0, 1, scatter(1., 0.)?.theme(crate::Theme::publication()))?
            .scale_group(ScaleChannel::PointColor, [(0, 0), (0, 1)])?;
        let error = rejected.render().unwrap_err();
        assert!(error
            .to_string()
            .contains("requires identical multi-component color scale definitions"));
        Ok(())
    }
}
