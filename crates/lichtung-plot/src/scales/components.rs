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
use crate::theme::{ColorDomain, ColorScales, ContinuousColorScale, ContinuousColors};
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

    /// Prepare a frozen evaluator over resolved per-component `(min, max)` domains.
    pub(crate) fn prepare(
        &self,
        domains: &[(f64, f64)],
        owner_scales: Option<&ColorScales>,
    ) -> Result<ResolvedComponentScale> {
        self.prepare_for(
            domains,
            owner_scales,
            crate::theme::ContinuousColorRole::Point,
        )
    }

    pub(crate) fn prepare_for(
        &self,
        domains: &[(f64, f64)],
        owner_scales: Option<&ColorScales>,
        role: crate::theme::ContinuousColorRole,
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
                let mut resolved = Vec::with_capacity(scales.len());
                for (scale, &dom) in scales.iter().zip(domains.iter()) {
                    let sel = if let Some(owner) = owner_scales {
                        scale.resolved_for(owner, role)?
                    } else if scale.has_gradient() {
                        scale.clone()
                    } else {
                        return Err(Error::Data(
                            "ComponentColorScale::combine component scale has no gradient (attach a gradient or resolve inside a theme)".into(),
                        ));
                    };
                    resolved.push(ContinuousColors::selected(dom, &sel)?);
                }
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
        let arity = self.arity();
        if columns.len() != arity {
            return Err(Error::Data(
                format!(
                    "ComponentColorScale expected {arity} data components; got {}",
                    columns.len()
                )
                .into(),
            ));
        }
        let len = columns[0].len();
        for (idx, col) in columns.iter().enumerate() {
            if col.len() != len {
                return Err(Error::Data(
                    format!(
                        "component {idx} length {} does not match component 0 length {len}",
                        col.len()
                    )
                    .into(),
                ));
            }
        }
        self.finish_training(self.joint_bounds(0..len, |idx, row| columns[idx][row])?)
    }

    /// The numeric channels already hold the selected, unit-converted views.
    /// Read those views directly, applying an optional original row selection.
    pub(crate) fn train_numeric_domains(
        &self,
        columns: &[crate::NumericValues],
        rows: impl IntoIterator<Item = usize>,
    ) -> Result<Vec<(f64, f64)>> {
        self.finish_training(self.joint_bounds(rows, |idx, row| columns[idx].get(row).flatten())?)
    }

    pub(crate) fn joint_bounds(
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
    #[expect(
        clippy::too_many_lines,
        reason = "evaluates both 2D table (square/circle radial clamp) and multivariate sRGB add/sub with exact alpha product"
    )]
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
                let mut sum_r = 0.0_f64;
                let mut sum_g = 0.0_f64;
                let mut sum_b = 0.0_f64;
                let mut prod_a = 1.0_f64;
                for (scale, &entry) in scales.iter().zip(values.iter()) {
                    let c = scale.color_rgba(entry)?;
                    sum_r += f64::from(c.red()) / 255.0;
                    sum_g += f64::from(c.green()) / 255.0;
                    sum_b += f64::from(c.blue()) / 255.0;
                    prod_a *= c.get_alpha();
                }
                #[expect(clippy::cast_precision_loss, reason = "small component scale count")]
                let m_minus_1 = (scales.len() - 1) as f64;
                let (r, g, b) = match mode {
                    ColorCombination::SrgbAdd => (
                        sum_r.clamp(0.0, 1.0),
                        sum_g.clamp(0.0, 1.0),
                        sum_b.clamp(0.0, 1.0),
                    ),
                    ColorCombination::SrgbSub => (
                        (sum_r - m_minus_1).clamp(0.0, 1.0),
                        (sum_g - m_minus_1).clamp(0.0, 1.0),
                        (sum_b - m_minus_1).clamp(0.0, 1.0),
                    ),
                };
                if prod_a == 0.0 {
                    prod_a = 0.0;
                }
                Color::rgba(
                    unit_to_u8(r),
                    unit_to_u8(g),
                    unit_to_u8(b),
                    prod_a.clamp(0.0, 1.0),
                )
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
}
