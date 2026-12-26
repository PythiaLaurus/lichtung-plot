#![allow(
    clippy::many_single_char_names,
    clippy::similar_names,
    reason = "2D element geometry comparisons use concise coordinate bindings"
)]
//! Authorable native vector elements, pixel images, per-row/per-group custom
//! element hooks, and authored scientific layers (`01` / `03` / `03a` / `04` / `27bk` / `27cb`).

use std::sync::Arc;

use crate::composition::{ImageAsset, ImageRendering};
use crate::coordinates::{AxisRef, DataClip, NumericCoordinate, Transform2D};
use crate::data::{AxisValues, InstanceId, RawKey, SourceRows};
use crate::elements::path::{
    canon_bits, check_finite_pair, AngleUnit, CurveShape, Geometry2D, MultiPolygon, Path2D, Polygon,
};
use crate::layers::GuideRangeEffect;
use crate::layout::{Anchor, ComponentLayout, InkExtent, Rect, SharedComponentLayout};
use crate::scales::{
    ColorChannel, ComponentColorScale, ContinuousColorScale, SizeScale, WidthScale,
};
use crate::style::{
    ArrowStyle, BlendMode, FillRule, Isolation, LineCap, Paint, PathEffect, PointShape, Stroke,
    StyleOverride,
};
use crate::{CategoryValues, Color, Error, NumericValues, Result, Text};

/// Vertical origin convention for [`PixelData`] arrays (`01a` / `04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ImageOrigin {
    /// Row 0 is at the top edge (`extent.3` in y-up coordinates, default).
    #[default]
    Upper,
    /// Row 0 is at the bottom edge (`extent.2` in y-up coordinates).
    Lower,
}

impl ImageOrigin {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Upper => "upper",
            Self::Lower => "lower",
        }
    }

    /// Parse `"upper"` or `"lower"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "upper" => Ok(Self::Upper),
            "lower" => Ok(Self::Lower),
            _ => Err(Error::Data(
                format!("unknown image origin {value:?}; expected \"upper\" or \"lower\"").into(),
            )),
        }
    }
}

/// Resampling filter for [`PixelData`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ImageSampling {
    /// Sharp nearest-neighbor texel lookup (default).
    #[default]
    Nearest,
    /// Smooth bilinear resampling.
    Bilinear,
}

impl ImageSampling {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Bilinear => "bilinear",
        }
    }

    /// Parse `"nearest"` or `"bilinear"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "nearest" => Ok(Self::Nearest),
            "bilinear" => Ok(Self::Bilinear),
            _ => Err(Error::Data(
                format!("unknown image sampling {value:?}; expected \"nearest\" or \"bilinear\"")
                    .into(),
            )),
        }
    }
}

/// Interpolation stage for scalar images (`01a` / `04`): filter numeric values
/// before colormapping (`Values`) vs colormap first then filter RGBA (`Rgba`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum InterpolationStage {
    /// Colormap each valid cell then sample RGBA (default).
    #[default]
    Rgba,
    /// Filter numeric values first on a fine grid, then apply the color scale.
    Values,
}

impl InterpolationStage {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rgba => "rgba",
            Self::Values => "values",
        }
    }

    /// Parse `"rgba"` or `"values"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "rgba" => Ok(Self::Rgba),
            "values" => Ok(Self::Values),
            _ => Err(Error::Data(
                format!("unknown interpolation stage {value:?}; expected \"rgba\" or \"values\"")
                    .into(),
            )),
        }
    }
}

/// Regular 2D scientific pixel grid: either scalar data mapped through a color
/// scale or direct straight-alpha `RGBA8` texels (`01a` / `04`).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PixelData {
    /// `[height, width]` row-major scalar values with explicit missingness (`None`).
    Scalar {
        /// Grid column count (`>= 1`).
        width: usize,
        /// Grid row count (`>= 1`).
        height: usize,
        /// Row-major `height * width` values (`None` or non-finite renders transparent).
        values: Vec<Option<f64>>,
        /// Optional explicit continuous color scale override.
        color_scale: Option<ContinuousColorScale>,
        /// Optional explicit extent `(x_min, x_max, y_min, y_max)`; default half-integer cell edges.
        extent: Option<(f64, f64, f64, f64)>,
        /// Row-0 origin (`Upper` default).
        origin: ImageOrigin,
        /// Resampling filter.
        sampling: ImageSampling,
        /// Whether resampling occurs on scalar values before colormapping or on RGBA after.
        stage: InterpolationStage,
        /// Color used for missing/non-finite cells (default transparent).
        missing_color: Color,
        #[doc(hidden)]
        source: Option<crate::data::DataSourceInfo>,
    },
    /// `[height, width, 4]` row-major straight `RGBA8` pixels (never trains a scalar scale).
    Rgba8 {
        /// Grid column count (`>= 1`).
        width: usize,
        /// Grid row count (`>= 1`).
        height: usize,
        /// Row-major `height * width * 4` bytes `[r, g, b, a, ...]`.
        pixels: Vec<u8>,
        /// Optional explicit extent `(x_min, x_max, y_min, y_max)`; default half-integer cell edges.
        extent: Option<(f64, f64, f64, f64)>,
        /// Row-0 origin (`Upper` default).
        origin: ImageOrigin,
        /// Resampling filter.
        sampling: ImageSampling,
        #[doc(hidden)]
        source: Option<crate::data::DataSourceInfo>,
    },
    /// Ordered `[height, width]` row-major scientific component grids mapped through [`ComponentColorScale`] (`22a`).
    Components {
        /// Grid column count (`>= 1`).
        width: usize,
        /// Grid row count (`>= 1`).
        height: usize,
        /// Ordered component grids (`components.len() == scale.arity()`), each `height * width` values.
        components: Vec<Vec<Option<f64>>>,
        /// Bivariate lookup table or multivariate scale combination.
        scale: ComponentColorScale,
        /// Optional explicit extent `(x_min, x_max, y_min, y_max)`; default half-integer cell edges.
        extent: Option<(f64, f64, f64, f64)>,
        /// Row-0 origin (`Upper` default).
        origin: ImageOrigin,
        /// Resampling filter.
        sampling: ImageSampling,
        #[doc(hidden)]
        sources: Vec<Option<crate::data::DataSourceInfo>>,
    },
}

impl PixelData {
    /// Construct a scalar pixel grid from row-major `values` of length `width * height`.
    pub fn scalar(
        width: usize,
        height: usize,
        values: impl IntoIterator<Item = Option<f64>>,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::Data(
                format!("scalar pixel grid dimensions must be positive; got {width}x{height}")
                    .into(),
            ));
        }
        let expected = width
            .checked_mul(height)
            .ok_or_else(|| Error::Data("scalar pixel grid size overflow".into()))?;
        let vals: Vec<Option<f64>> = values.into_iter().collect();
        if vals.len() != expected {
            return Err(Error::Data(
                format!(
                    "scalar pixel grid expected {expected} ({height}x{width}) values; got {}",
                    vals.len()
                )
                .into(),
            ));
        }
        for (i, v) in vals.iter().enumerate() {
            if let Some(x) = v {
                if !x.is_finite() {
                    let row = i / width;
                    let col = i % width;
                    return Err(Error::Data(
                        format!(
                            "scalar pixel grid value at row {row}, col {col} must be finite (use None for missing); got {x}"
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(Self::Scalar {
            width,
            height,
            values: vals,
            color_scale: None,
            extent: None,
            origin: ImageOrigin::Upper,
            sampling: ImageSampling::Nearest,
            stage: InterpolationStage::Rgba,
            missing_color: Color::TRANSPARENT,
            source: None,
        })
    }

    /// Construct a direct straight-alpha `RGBA8` grid of length `width * height * 4`.
    pub fn rgba8(width: usize, height: usize, pixels: impl Into<Vec<u8>>) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::Data(
                format!("rgba8 pixel grid dimensions must be positive; got {width}x{height}")
                    .into(),
            ));
        }
        let expected = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| Error::Data("rgba8 pixel grid size overflow".into()))?;
        let bytes = pixels.into();
        if bytes.len() != expected {
            return Err(Error::Data(
                format!(
                    "rgba8 pixel grid expected {expected} ({height}x{width}x4) bytes; got {}",
                    bytes.len()
                )
                .into(),
            ));
        }
        Ok(Self::Rgba8 {
            width,
            height,
            pixels: bytes,
            extent: None,
            origin: ImageOrigin::Upper,
            sampling: ImageSampling::Nearest,
            source: None,
        })
    }

    /// Construct a multi-component scientific pixel grid from `(height, width, row_major_values)` tuples (`22a`).
    ///
    /// Rejects mismatched or transposed component shapes (e.g. `[2, 3]` vs `[3, 2]`),
    /// reporting the component role index and both 2D shapes.
    pub fn components(
        grids: impl IntoIterator<Item = (usize, usize, Vec<Option<f64>>)>,
        scale: ComponentColorScale,
    ) -> Result<Self> {
        let items: Vec<(usize, usize, Vec<Option<f64>>)> = grids.into_iter().collect();
        if items.len() != scale.arity() {
            return Err(Error::Data(
                format!(
                    "PixelData::components expected {} grids matching scale arity; got {}",
                    scale.arity(),
                    items.len()
                )
                .into(),
            ));
        }
        let (height, width, _) = items[0];
        if height == 0 || width == 0 {
            return Err(Error::Data(
                format!(
                    "PixelData::components grid dimensions must be positive; got [{height}, {width}]"
                )
                .into(),
            ));
        }
        let expected = height
            .checked_mul(width)
            .ok_or_else(|| Error::Data("component pixel grid size overflow".into()))?;
        let mut components = Vec::with_capacity(items.len());
        for (idx, (h, w, vals)) in items.into_iter().enumerate() {
            if h != height || w != width {
                return Err(Error::Data(
                    format!(
                        "PixelData::components shape mismatch at component {idx}: got [{h}, {w}], expected [{height}, {width}] (transposed or mismatched grids are rejected)"
                    )
                    .into(),
                ));
            }
            if vals.len() != expected {
                return Err(Error::Data(
                    format!(
                        "PixelData::components component {idx} expected {expected} ([{height}, {width}]) values; got {}",
                        vals.len()
                    )
                    .into(),
                ));
            }
            for (i, v) in vals.iter().enumerate() {
                if let Some(x) = v {
                    if !x.is_finite() {
                        let row = i / width;
                        let col = i % width;
                        return Err(Error::Data(
                            format!(
                                "PixelData::components value at component {idx}, row {row}, col {col} must be finite (use None for missing); got {x}"
                            )
                            .into(),
                        ));
                    }
                }
            }
            components.push(vals);
        }
        let source_count = components.len();
        Ok(Self::Components {
            width,
            height,
            components,
            scale,
            extent: None,
            origin: ImageOrigin::Upper,
            sampling: ImageSampling::Nearest,
            sources: vec![None; source_count],
        })
    }

    /// Set explicit physical extent `(x_min, x_max, y_min, y_max)`.
    pub fn extent(mut self, x_min: f64, x_max: f64, y_min: f64, y_max: f64) -> Result<Self> {
        if ![x_min, x_max, y_min, y_max].iter().all(|v| v.is_finite())
            || x_max <= x_min
            || y_max <= y_min
        {
            return Err(Error::Data(
                format!(
                    "pixel image extent must be finite with x_min < x_max and y_min < y_max; got ({x_min}, {x_max}, {y_min}, {y_max})"
                )
                .into(),
            ));
        }
        match &mut self {
            Self::Scalar { extent, .. }
            | Self::Rgba8 { extent, .. }
            | Self::Components { extent, .. } => {
                *extent = Some((x_min, x_max, y_min, y_max));
            }
        }
        Ok(self)
    }

    /// Set row-0 origin (`Upper` or `Lower`).
    #[must_use]
    pub const fn origin(mut self, origin: ImageOrigin) -> Self {
        match &mut self {
            Self::Scalar { origin: o, .. }
            | Self::Rgba8 { origin: o, .. }
            | Self::Components { origin: o, .. } => *o = origin,
        }
        self
    }

    /// Set resampling filter (`Nearest` or `Bilinear`).
    #[must_use]
    pub const fn sampling(mut self, sampling: ImageSampling) -> Self {
        match &mut self {
            Self::Scalar { sampling: s, .. }
            | Self::Rgba8 { sampling: s, .. }
            | Self::Components { sampling: s, .. } => *s = sampling,
        }
        self
    }

    /// Set scalar color scale (rejects `Rgba8` and `Components`).
    pub fn color_scale(mut self, scale: ContinuousColorScale) -> Result<Self> {
        match &mut self {
            Self::Scalar { color_scale, .. } => {
                *color_scale = Some(scale);
                Ok(self)
            }
            Self::Rgba8 { .. } => Err(Error::Data(
                "RGBA8 PixelData uses literal colors and does not accept a scalar color scale"
                    .into(),
            )),
            Self::Components { .. } => Err(Error::Data(
                "component PixelData owns a ComponentColorScale and does not accept a scalar color scale"
                    .into(),
            )),
        }
    }

    /// Set scalar interpolation stage (`Rgba` or `Values`; rejects `Rgba8` and `Components`).
    pub fn interpolation_stage(mut self, stage: InterpolationStage) -> Result<Self> {
        match &mut self {
            Self::Scalar { stage: s, .. } => {
                *s = stage;
                Ok(self)
            }
            Self::Rgba8 { .. } | Self::Components { .. } => Err(Error::Data(
                "interpolation_stage applies only to scalar PixelData".into(),
            )),
        }
    }

    /// Set missing-value display color on scalar grids (or `ComponentColorScale::missing` on component grids).
    pub fn missing_color(mut self, color: Color) -> Result<Self> {
        match &mut self {
            Self::Scalar { missing_color, .. } => {
                *missing_color = color;
                Ok(self)
            }
            Self::Components { scale, .. } => {
                *scale = scale.clone().missing(Some(color));
                Ok(self)
            }
            Self::Rgba8 { .. } => Err(Error::Data(
                "missing_color applies only to scalar or component PixelData".into(),
            )),
        }
    }

    /// Effective `(width, height)` in source texels.
    #[must_use]
    pub const fn dimensions(&self) -> (usize, usize) {
        match *self {
            Self::Scalar { width, height, .. }
            | Self::Rgba8 { width, height, .. }
            | Self::Components { width, height, .. } => (width, height),
        }
    }

    /// Effective physical extent `(x_min, x_max, y_min, y_max)`.
    /// Defaults to half-integer pixel edges `(-0.5, width - 0.5, -0.5, height - 0.5)`.
    #[must_use]
    pub fn resolved_extent(&self) -> (f64, f64, f64, f64) {
        let (w, h) = self.dimensions();
        match *self {
            Self::Scalar {
                extent: Some(e), ..
            }
            | Self::Rgba8 {
                extent: Some(e), ..
            }
            | Self::Components {
                extent: Some(e), ..
            } => e,
            _ => {
                #[expect(clippy::cast_precision_loss, reason = "bounded image dimensions")]
                let (wf, hf) = (w as f64, h as f64);
                (-0.5, wf - 0.5, -0.5, hf - 0.5)
            }
        }
    }

    /// True if this grid is direct `RGBA8`.
    #[must_use]
    pub const fn is_rgba8(&self) -> bool {
        matches!(self, Self::Rgba8 { .. })
    }

    /// Configured row-0 origin (`Upper` or `Lower`).
    #[must_use]
    pub const fn image_origin(&self) -> ImageOrigin {
        match *self {
            Self::Scalar { origin, .. }
            | Self::Rgba8 { origin, .. }
            | Self::Components { origin, .. } => origin,
        }
    }

    /// Configured sampling mode (`Nearest` or `Bilinear`).
    #[must_use]
    pub const fn image_sampling(&self) -> ImageSampling {
        match *self {
            Self::Scalar { sampling, .. }
            | Self::Rgba8 { sampling, .. }
            | Self::Components { sampling, .. } => sampling,
        }
    }

    /// Attach retained recipe source provenance to a `Scalar` or `Rgba8` grid.
    #[doc(hidden)]
    #[must_use]
    pub fn with_source(mut self, info: crate::data::DataSourceInfo) -> Self {
        match &mut self {
            Self::Scalar { source, .. } | Self::Rgba8 { source, .. } => *source = Some(info),
            Self::Components { .. } => {}
        }
        self
    }

    /// Attach ordered per-component recipe source provenance to a `Components` grid.
    #[doc(hidden)]
    #[must_use]
    pub fn with_component_sources(
        mut self,
        infos: Vec<Option<crate::data::DataSourceInfo>>,
    ) -> Self {
        if let Self::Components {
            components,
            sources,
            ..
        } = &mut self
        {
            if infos.len() == components.len() {
                *sources = infos;
            }
        }
        self
    }

    pub(crate) fn is_portable(&self) -> bool {
        match self {
            Self::Scalar { color_scale, .. } => color_scale
                .as_ref()
                .is_none_or(ContinuousColorScale::is_portable),
            Self::Rgba8 { .. } => true,
            Self::Components { scale, .. } => scale.is_portable(),
        }
    }

    /// Configured sampling mode mapped to fixed-image `ImageRendering`.
    #[must_use]
    pub const fn image_rendering(&self) -> ImageRendering {
        match self.image_sampling() {
            ImageSampling::Nearest => ImageRendering::CrispEdges,
            ImageSampling::Bilinear => ImageRendering::Auto,
        }
    }

    /// Validate contents and prepare a callback-free [`FrozenPixelSource`] for
    /// single-stage value or RGBA resampling (`04` / `22`).
    #[expect(
        clippy::too_many_lines,
        reason = "validates Scalar, Rgba8, and Components pixel grids uniformly and freezes color callbacks once"
    )]
    pub(crate) fn prepare_frozen_source(
        &self,
        theme: &crate::theme::ResolvedTheme,
        layer_color_scale: Option<&ContinuousColorScale>,
    ) -> Result<(
        usize,
        usize,
        ImageSampling,
        bool,
        crate::render::pixel_field::FrozenPixelSource,
    )> {
        use crate::render::pixel_field::{
            allocate_rgba8_buffer, color_to_premul, color_to_rgba8_ties_even, FrozenPixelSource,
            FrozenScalarScale,
        };

        let (width, height) = self.dimensions();
        if width == 0 || height == 0 {
            return Err(Error::Data(
                "PixelData dimensions must be at least 1x1".into(),
            ));
        }
        let cell_count = width
            .checked_mul(height)
            .ok_or_else(|| Error::Data("PixelData cell count overflow".into()))?;
        match self {
            Self::Rgba8 {
                pixels, sampling, ..
            } => {
                let expected = cell_count
                    .checked_mul(4)
                    .ok_or_else(|| Error::Data("PixelData RGBA8 byte count overflow".into()))?;
                if pixels.len() != expected {
                    return Err(Error::Data(
                        format!(
                            "PixelData::Rgba8 buffer length {} does not match {width}x{height}x4 ({expected})",
                            pixels.len()
                        )
                        .into(),
                    ));
                }
                let mut retained = Vec::new();
                retained.try_reserve_exact(pixels.len()).map_err(|_| {
                    Error::Render("unable to reserve RGBA8 pixel image buffer".into())
                })?;
                retained.extend_from_slice(pixels);
                Ok((
                    width,
                    height,
                    *sampling,
                    false,
                    FrozenPixelSource::Rgba8 {
                        pixels: retained.into(),
                    },
                ))
            }
            Self::Scalar {
                values,
                color_scale,
                sampling,
                stage,
                missing_color,
                ..
            } => {
                if values.len() != cell_count {
                    return Err(Error::Data(
                        format!(
                            "PixelData::Scalar length {} does not match {width}x{height} ({cell_count})",
                            values.len()
                        )
                        .into(),
                    ));
                }
                let effective_scale = color_scale.as_ref().or(layer_color_scale);
                let selection = if let Some(sel) = effective_scale {
                    sel.resolved_area_in(theme.color_scales())?
                } else {
                    crate::theme::ContinuousColorScale::sequential(None, None)?
                        .resolved_area_in(theme.color_scales())?
                };
                for (idx, item) in values.iter().enumerate() {
                    if idx % 4096 == 0 {
                        crate::operation::checkpoint()?;
                    }
                    if let Some(v) = *item {
                        if !v.is_finite() {
                            return Err(Error::Data(
                                format!(
                                    "PixelData::Scalar contains non-finite value {v} at index {idx}; use None for missing cells"
                                )
                                .into(),
                            ));
                        }
                        selection.get_normalization().validate_input(v)?;
                    }
                }
                let domain_opt = scalar_domain_opt(values, effective_scale);
                let (frozen_scale, miss_color) = if let Some((lo, hi)) = domain_opt {
                    let resolved = crate::theme::ContinuousColors::selected((lo, hi), &selection)?;
                    let miss = resolved.missing_color().unwrap_or(*missing_color);
                    if *stage == InterpolationStage::Values && *sampling == ImageSampling::Bilinear
                    {
                        let cb_free = resolved.freeze_without_callbacks(values)?;
                        (FrozenScalarScale::Continuous(Box::new(cb_free)), miss)
                    } else {
                        (FrozenScalarScale::Continuous(Box::new(resolved)), miss)
                    }
                } else {
                    let miss = selection.get_extremes().missing.unwrap_or(*missing_color);
                    (FrozenScalarScale::AllMissing, miss)
                };
                let value_bilinear =
                    *stage == InterpolationStage::Values && *sampling == ImageSampling::Bilinear;
                if value_bilinear {
                    let mut retained = Vec::new();
                    retained.try_reserve_exact(values.len()).map_err(|_| {
                        Error::Render("unable to reserve frozen scalar pixel field".into())
                    })?;
                    retained.extend_from_slice(values);
                    Ok((
                        width,
                        height,
                        *sampling,
                        true,
                        FrozenPixelSource::Scalar {
                            values: retained.into(),
                            scale: frozen_scale,
                            missing: color_to_premul(miss_color),
                        },
                    ))
                } else {
                    let (_, _, mut rgba) = allocate_rgba8_buffer(width, height)?;
                    let miss_bytes = color_to_rgba8_ties_even(miss_color);
                    for (idx, item) in values.iter().enumerate() {
                        if idx % 4096 == 0 {
                            crate::operation::checkpoint()?;
                        }
                        let px = match (item, &frozen_scale) {
                            (Some(v), FrozenScalarScale::Continuous(scale)) => {
                                color_to_rgba8_ties_even(scale.color_rgba(Some(*v))?)
                            }
                            _ => miss_bytes,
                        };
                        let d = idx * 4;
                        rgba[d..d + 4].copy_from_slice(&px);
                    }
                    Ok((
                        width,
                        height,
                        *sampling,
                        false,
                        FrozenPixelSource::Rgba8 {
                            pixels: rgba.into(),
                        },
                    ))
                }
            }
            Self::Components {
                components,
                scale,
                sampling,
                ..
            } => {
                for (k, grid) in components.iter().enumerate() {
                    if grid.len() != cell_count {
                        return Err(Error::Data(
                            format!(
                                "PixelData::Components grid {k} length {} does not match {width}x{height} ({cell_count})",
                                grid.len()
                            )
                            .into(),
                        ));
                    }
                    for (idx, item) in grid.iter().enumerate() {
                        if idx % 4096 == 0 {
                            crate::operation::checkpoint()?;
                        }
                        if let Some(v) = *item {
                            if !v.is_finite() {
                                return Err(Error::Data(
                                    format!(
                                        "PixelData::Components grid {k} contains non-finite value {v} at index {idx}; use None for missing cells"
                                    )
                                    .into(),
                                ));
                            }
                        }
                    }
                }
                let slices: Vec<&[Option<f64>]> = components.iter().map(Vec::as_slice).collect();
                let domains = scale.train_domains(&slices)?;
                let resolved = scale.prepare(&domains, Some(theme.color_scales()))?;
                let (_, _, mut rgba) = allocate_rgba8_buffer(width, height)?;
                let mut tuple = vec![None; components.len()];
                for idx in 0..cell_count {
                    if idx % 4096 == 0 {
                        crate::operation::checkpoint()?;
                    }
                    for (k, grid) in components.iter().enumerate() {
                        tuple[k] = grid[idx];
                    }
                    let c = resolved.color(&tuple)?;
                    let d = idx * 4;
                    rgba[d..d + 4].copy_from_slice(&color_to_rgba8_ties_even(c));
                }
                Ok((
                    width,
                    height,
                    *sampling,
                    false,
                    FrozenPixelSource::Rgba8 {
                        pixels: rgba.into(),
                    },
                ))
            }
        }
    }

    /// Encode this pixel grid into an immutable inline image operand (`04` / `22`) for an
    /// affine placement covering `[0, img_w] x [0, img_h]` mapped to normalized raw source
    /// bounds `(u_start, u_span, v_start, v_span)` (negative spans represent reversals).
    #[expect(
        clippy::too_many_arguments,
        reason = "passes placement rect, sub-rect source span, optional affine, and layer scale without extra wrapper struct"
    )]
    pub(crate) fn encode_affine_inline(
        &self,
        theme: &crate::theme::ResolvedTheme,
        layer_color_scale: Option<&ContinuousColorScale>,
        x: f64,
        y: f64,
        img_w: f64,
        img_h: f64,
        u_start: f64,
        u_span: f64,
        v_start: f64,
        v_span: f64,
        transform: Option<crate::coordinates::Affine2D>,
    ) -> Result<crate::render::vector::CanonicalInlineImage> {
        use crate::render::pixel_field::{
            allocate_rgba8_buffer, encode_rgba8_png_data_uri, resolve_css_axis_pixels,
            FrozenPixelImage, FrozenPixelMapping, FrozenPixelSource,
        };

        let (width, height, sampling, value_bilinear, source) =
            self.prepare_frozen_source(theme, layer_color_scale)?;
        let pixelated = sampling == ImageSampling::Nearest;
        let is_full_axis = |start: f64, span: f64| {
            (start == 0.0 && span.to_bits() == 1.0_f64.to_bits())
                || (start.to_bits() == 1.0_f64.to_bits() && span.to_bits() == (-1.0_f64).to_bits())
        };
        let full_unclipped = is_full_axis(u_start, u_span) && is_full_axis(v_start, v_span);
        if !value_bilinear && full_unclipped {
            if let FrozenPixelSource::Rgba8 { ref pixels } = source {
                let flip_x = u_span < 0.0;
                let flip_y = v_span < 0.0;
                let (w32, h32, mut ordered) = allocate_rgba8_buffer(width, height)?;
                for row in 0..height {
                    crate::operation::checkpoint()?;
                    let src_row = if flip_y { height - 1 - row } else { row };
                    let dst_row_off = row * width * 4;
                    let src_row_off = src_row * width * 4;
                    if flip_x {
                        for col in 0..width {
                            let s0 = src_row_off + (width - 1 - col) * 4;
                            let d0 = dst_row_off + col * 4;
                            ordered[d0..d0 + 4].copy_from_slice(&pixels[s0..s0 + 4]);
                        }
                    } else {
                        ordered[dst_row_off..dst_row_off + width * 4]
                            .copy_from_slice(&pixels[src_row_off..src_row_off + width * 4]);
                    }
                }
                let data_uri = encode_rgba8_png_data_uri(w32, h32, &ordered)?;
                return Ok(crate::render::vector::CanonicalInlineImage {
                    resource: crate::composition::AssetView::encoded(data_uri),
                    x,
                    y,
                    width: img_w,
                    height: img_h,
                    pixelated,
                    transform,
                    deferred: None,
                });
            }
        }
        let field = Arc::new(FrozenPixelImage {
            width,
            height,
            sampling,
            source,
            mapping: FrozenPixelMapping::Affine {
                img_w,
                img_h,
                u_start,
                u_span,
                v_start,
                v_span,
            },
        });
        let ow = resolve_css_axis_pixels(img_w, width, true)? as usize;
        let oh = resolve_css_axis_pixels(img_h, height, true)? as usize;
        let data_uri = field.bake_png_data_uri(ow, oh, img_w, img_h)?;
        Ok(crate::render::vector::CanonicalInlineImage {
            resource: crate::composition::AssetView::encoded(data_uri),
            x,
            y,
            width: img_w,
            height: img_h,
            pixelated,
            transform,
            deferred: Some(field),
        })
    }

    /// Encode this pixel grid under a nonlinear `Projection` by back-projecting exact pixel
    /// centers through the inverse mapping once (retaining the deferred field only when the
    /// projection itself carries zero user callbacks).
    #[expect(
        clippy::too_many_arguments,
        reason = "passes clipped CSS box, figure height, projection, pre/post affine inverses, extent, and origin"
    )]
    pub(crate) fn encode_nonlinear_inline(
        &self,
        theme: &crate::theme::ResolvedTheme,
        layer_color_scale: Option<&ContinuousColorScale>,
        box_left: f64,
        box_top: f64,
        box_w: f64,
        box_h: f64,
        figure_height: f64,
        projection: &crate::layout::Projection,
        before_inv: Option<crate::coordinates::Affine2D>,
        after_inv: Option<crate::coordinates::Affine2D>,
        extent: (f64, f64, f64, f64),
        row0_at_ey1: bool,
    ) -> Result<crate::render::vector::CanonicalInlineImage> {
        use crate::render::pixel_field::{
            resolve_css_axis_pixels, FrozenPixelImage, FrozenPixelMapping,
        };

        let (width, height, sampling, _, source) =
            self.prepare_frozen_source(theme, layer_color_scale)?;
        let pixelated = sampling == ImageSampling::Nearest;
        let retain_deferred = !projection.has_callbacks();
        let field = Arc::new(FrozenPixelImage {
            width,
            height,
            sampling,
            source,
            mapping: FrozenPixelMapping::Nonlinear {
                box_left,
                box_top,
                figure_height,
                projection: Box::new(projection.clone()),
                before_inv,
                after_inv,
                extent,
                row0_at_ey1,
            },
        });
        let ow = resolve_css_axis_pixels(box_w, width, false)? as usize;
        let oh = resolve_css_axis_pixels(box_h, height, false)? as usize;
        let data_uri = field.bake_png_data_uri(ow, oh, box_w, box_h)?;
        Ok(crate::render::vector::CanonicalInlineImage {
            resource: crate::composition::AssetView::encoded(data_uri),
            x: box_left,
            y: box_top,
            width: box_w,
            height: box_h,
            pixelated,
            transform: None,
            deferred: retain_deferred.then_some(field),
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "canonical bit-level equality across Scalar, Rgba8, and Components pixel grids"
    )]
    fn content_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Scalar {
                    width: w1,
                    height: h1,
                    values: v1,
                    color_scale: s1,
                    extent: e1,
                    origin: o1,
                    sampling: sm1,
                    stage: st1,
                    missing_color: m1,
                    ..
                },
                Self::Scalar {
                    width: w2,
                    height: h2,
                    values: v2,
                    color_scale: s2,
                    extent: e2,
                    origin: o2,
                    sampling: sm2,
                    stage: st2,
                    missing_color: m2,
                    ..
                },
            ) => {
                w1 == w2
                    && h1 == h2
                    && v1.len() == v2.len()
                    && v1
                        .iter()
                        .zip(v2)
                        .all(|(a, b)| a.map(canon_bits) == b.map(canon_bits))
                    && s1 == s2
                    && e1.map(|t| {
                        [
                            canon_bits(t.0),
                            canon_bits(t.1),
                            canon_bits(t.2),
                            canon_bits(t.3),
                        ]
                    }) == e2.map(|t| {
                        [
                            canon_bits(t.0),
                            canon_bits(t.1),
                            canon_bits(t.2),
                            canon_bits(t.3),
                        ]
                    })
                    && o1 == o2
                    && sm1 == sm2
                    && st1 == st2
                    && m1 == m2
            }
            (
                Self::Rgba8 {
                    width: w1,
                    height: h1,
                    pixels: p1,
                    extent: e1,
                    origin: o1,
                    sampling: sm1,
                    ..
                },
                Self::Rgba8 {
                    width: w2,
                    height: h2,
                    pixels: p2,
                    extent: e2,
                    origin: o2,
                    sampling: sm2,
                    ..
                },
            ) => {
                w1 == w2
                    && h1 == h2
                    && p1 == p2
                    && e1.map(|t| {
                        [
                            canon_bits(t.0),
                            canon_bits(t.1),
                            canon_bits(t.2),
                            canon_bits(t.3),
                        ]
                    }) == e2.map(|t| {
                        [
                            canon_bits(t.0),
                            canon_bits(t.1),
                            canon_bits(t.2),
                            canon_bits(t.3),
                        ]
                    })
                    && o1 == o2
                    && sm1 == sm2
            }
            (
                Self::Components {
                    width: w1,
                    height: h1,
                    components: c1,
                    scale: s1,
                    extent: e1,
                    origin: o1,
                    sampling: sm1,
                    ..
                },
                Self::Components {
                    width: w2,
                    height: h2,
                    components: c2,
                    scale: s2,
                    extent: e2,
                    origin: o2,
                    sampling: sm2,
                    ..
                },
            ) => {
                w1 == w2
                    && h1 == h2
                    && s1 == s2
                    && c1.len() == c2.len()
                    && c1.iter().zip(c2.iter()).all(|(a, b)| {
                        a.len() == b.len()
                            && a.iter()
                                .zip(b.iter())
                                .all(|(x, y)| x.map(canon_bits) == y.map(canon_bits))
                    })
                    && e1.map(|t| {
                        [
                            canon_bits(t.0),
                            canon_bits(t.1),
                            canon_bits(t.2),
                            canon_bits(t.3),
                        ]
                    }) == e2.map(|t| {
                        [
                            canon_bits(t.0),
                            canon_bits(t.1),
                            canon_bits(t.2),
                            canon_bits(t.3),
                        ]
                    })
                    && o1 == o2
                    && sm1 == sm2
            }
            _ => false,
        }
    }
}

fn scalar_domain_opt(
    values: &[Option<f64>],
    scale: Option<&ContinuousColorScale>,
) -> Option<(f64, f64)> {
    if let Some(dom) = scale.and_then(ContinuousColorScale::get_domain) {
        return Some(dom.as_pair());
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &v in values.iter().flatten() {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

/// Invocation granularity of [`Element::custom`] (`01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CustomElementScope {
    /// Invoke once per observation row.
    #[default]
    Row,
    /// Invoke once per distinct group/hue key.
    Group,
}

impl CustomElementScope {
    /// Canonical string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::Group => "group",
        }
    }

    /// Parse `"row"` or `"group"`.
    pub fn parse_str(value: &str) -> Result<Self> {
        match value {
            "row" => Ok(Self::Row),
            "group" => Ok(Self::Group),
            _ => Err(Error::Data(
                format!("unknown custom element scope {value:?}; expected \"row\" or \"group\"")
                    .into(),
            )),
        }
    }
}

/// Read-only view supplied to an [`Element::custom`] callback during preparation.
#[derive(Debug, Clone)]
pub struct CustomElementContext {
    /// Whether this call is for one row or one group.
    pub scope: CustomElementScope,
    /// Zero-based row slot indices included in this unit.
    pub row_slots: Vec<usize>,
    /// Original source-row identities (from `source_rows` if bound, else row slots).
    pub source_rows: Vec<usize>,
    /// Optional raw group/hue key for this unit.
    pub group: Option<RawKey>,
    /// Numeric `x` values aligned with `row_slots` (`None` when missing or unbound).
    pub x: Vec<Option<f64>>,
    /// Numeric `y` values aligned with `row_slots` (`None` when missing or unbound).
    pub y: Vec<Option<f64>>,
    /// Raw category `x` keys aligned with `row_slots` when `x` is categorical.
    pub x_keys: Vec<Option<RawKey>>,
    /// Raw category `y` keys aligned with `row_slots` when `y` is categorical.
    pub y_keys: Vec<Option<RawKey>>,
    /// Per-row text labels aligned with `row_slots` when `Layer::text` is bound.
    pub text: Vec<Option<String>>,
}

type CustomBuildFn = dyn Fn(&CustomElementContext) -> Result<Vec<Element>> + Send + Sync + 'static;

/// Opaque, non-portable callback backing [`Element::custom`].
#[derive(Clone)]
pub struct CustomElementCallback(Arc<CustomBuildFn>);

impl PartialEq for CustomElementCallback {
    fn eq(&self, other: &Self) -> bool {
        self.ptr_eq(other)
    }
}

impl Eq for CustomElementCallback {}

impl std::hash::Hash for CustomElementCallback {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::ptr::hash(Arc::as_ptr(&self.0).cast::<()>(), state);
    }
}

impl std::panic::UnwindSafe for CustomElementCallback {}
impl std::panic::RefUnwindSafe for CustomElementCallback {}

impl std::fmt::Debug for CustomElementCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CustomElementCallback(<fn>)")
    }
}

impl CustomElementCallback {
    /// Wrap a `Send + Sync` closure producing native [`Element`] items for one row or group.
    pub fn new(
        func: impl Fn(&CustomElementContext) -> Result<Vec<Element>> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(func))
    }

    /// Invoke the callback for a single prepared unit.
    pub fn call(&self, ctx: &CustomElementContext) -> Result<Vec<Element>> {
        (self.0)(ctx)
    }

    /// True if two handles share the same underlying closure allocation.
    #[must_use]
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Specific geometry/content variant carried by an [`Element`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum ElementKind {
    /// A dual-target layout declaration; never a scientific layer.
    Connector {
        /// Original endpoints and shape.
        spec: Box<super::ConnectorSpec>,
    },
    /// A scientific guide, projected against the receiving axes.
    Guide {
        /// Original geometry, styling, range policy and facet key.
        guide: Box<crate::elements::GuideSpec>,
    },
    /// Point/marker collection (direct coordinates or bound from owning `Layer`).
    Point {
        /// Optional inline `x` coordinates.
        x: Option<Vec<f64>>,
        /// Optional inline `y` coordinates.
        y: Option<Vec<f64>>,
    },
    /// Open polyline (direct coordinates or bound from owning `Layer`).
    Line {
        /// Optional inline `x` coordinates.
        x: Option<Vec<f64>>,
        /// Optional inline `y` coordinates.
        y: Option<Vec<f64>>,
        /// Optional dual-axis template for adjacent bound layer vertices.
        connection: Option<crate::plots::ConnectionTemplate>,
    },
    /// Directed pair with a screen-space bracket.
    Bracket {
        /// Original endpoints and arm geometry.
        spec: Box<super::BracketSpec>,
    },
    /// Independent finite line segments `(x0, y0) -> (x1, y1)`.
    Segment {
        /// Optional inline start `x0`.
        x0: Option<Vec<f64>>,
        /// Optional inline start `y0`.
        y0: Option<Vec<f64>>,
        /// Optional inline end `x1`.
        x1: Option<Vec<f64>>,
        /// Optional inline end `y1`.
        y1: Option<Vec<f64>>,
    },
    /// Explicit [`Path2D`] (multi-contour, Béziers, holes, or directed arcs).
    Path {
        /// Owned path geometry.
        path: Path2D,
    },
    /// Per-row directed arcs (`27bk`, inline or bound from owning `Layer`).
    Arc {
        /// Optional inline center `x`.
        cx: Option<Vec<f64>>,
        /// Optional inline center `y`.
        cy: Option<Vec<f64>>,
        /// Optional inline radii.
        radius: Option<Vec<f64>>,
        /// Optional inline start angles.
        start: Option<Vec<f64>>,
        /// Optional inline stop or sweep angles.
        end: Option<Vec<f64>>,
        /// `false` = `stop`, `true` = `sweep`.
        is_sweep: bool,
        /// Angular unit (`Degree` or `Radian`).
        unit: AngleUnit,
    },
    /// Open curvature connectors (`27cb`, `grid::curveGrob`).
    Curve {
        /// Optional inline start `x0`.
        x0: Option<Vec<f64>>,
        /// Optional inline start `y0`.
        y0: Option<Vec<f64>>,
        /// Optional inline end `x1`.
        x1: Option<Vec<f64>>,
        /// Optional inline end `y1`.
        y1: Option<Vec<f64>>,
        /// Curvature parameters (`curvature`, `angle`, `control_point_count`).
        shape: CurveShape,
    },
    /// Explicit rectangle `(x, y, width, height)`.
    Rect {
        /// Origin `x`.
        x: f64,
        /// Origin `y`.
        y: f64,
        /// Non-negative width.
        width: f64,
        /// Non-negative height.
        height: f64,
    },
    /// Explicit polygon or multi-polygon (preserving holes and fill rule).
    Polygon {
        /// Owned single region.
        geometry: Geometry2D,
    },
    /// Independent supplied records.
    Geometry {
        /// Owned geometry.
        geometry: Geometry2D,
    },
    /// Absolute rectangle edges supplied by the owning layer.
    Rects,
    /// Band/ribbon spanning `(x, lower)` to `(x, upper)`.
    Ribbon {
        /// Optional inline `x`.
        x: Option<Vec<f64>>,
        /// Optional inline `lower`.
        lower: Option<Vec<f64>>,
        /// Optional inline `upper`.
        upper: Option<Vec<f64>>,
    },
    /// Supplied box bounds and middle line (`Element::crossbar`).
    Crossbar {
        /// Original declaration (inline columns or layer template, orientation, width, notches).
        spec: Box<super::CrossbarSpec>,
    },
    /// Native text element.
    Text {
        /// Complete text value.
        text: Text,
        /// Semantic reference for a panel annotation, including corner inset semantics.
        position: Option<Box<crate::text::TextPosition>>,
        /// An explicit panel identifier, distinct from an ordinary corner note.
        panel_tag: bool,
    },
    /// A single text unit placed along a non-painting path.
    PathText {
        /// Complete text value.
        text: Text,
        /// Carrier and placement instructions.
        guide: Box<super::PathTextGuide>,
    },
    /// Fixed local [`ImageAsset`] placed at an anchor or local viewport.
    ImageAsset {
        /// Retained image bytes.
        asset: ImageAsset,
        /// Optional explicit display width in CSS pixels.
        width: Option<f64>,
        /// Optional explicit display height in CSS pixels.
        height: Option<f64>,
        /// Resampling preference.
        rendering: ImageRendering,
    },
    /// Scientific regular pixel grid (`Scalar` or `Rgba8`).
    PixelImage {
        /// Owned pixel grid.
        pixels: PixelData,
    },
    /// Ordered composite group with optional isolation, opacity, blend mode, clip, and viewport.
    Group {
        /// Ordered child elements.
        children: Vec<Element>,
    },
    /// Repeated local symbol stamped at each observation anchor `(x[i], y[i])` (`01`).
    Markers {
        /// Horizontal observation coordinates.
        x: AxisValues,
        /// Vertical observation coordinates.
        y: AxisValues,
        /// Optional source-row identities for picking.
        source_rows: Option<SourceRows>,
        /// Local prototype element stamped at every valid observation.
        symbol: Box<Element>,
    },
    /// Preparation-time custom builder invoked once per row or once per group (`01`).
    Custom {
        /// Row vs group granularity.
        scope: CustomElementScope,
        /// Non-portable callback.
        callback: CustomElementCallback,
    },
    /// Immutable frozen native vector fragment extracted from an [`crate::Output`] (`01a`).
    Frozen {
        /// Self-contained frozen fragment.
        fragment: crate::elements::DrawnElement,
    },
}

/// Closed read-only data & property environment captured when reading a child declaration via `read_element` (`02`).
#[derive(Clone)]
pub(crate) struct ClosedElementEnv {
    pub(crate) data_values: Vec<crate::data::DataValue>,
    pub(crate) properties: crate::elements::ElementProperties,
    pub(crate) label_collection: Option<super::point_labels::LabelCollection>,
    pub(crate) authored_layer: Option<Arc<AuthoredLayer>>,
    pub(crate) role_override: Option<crate::elements::ElementRole>,
    /// Reason why a snapshot needs scientific preparation and cannot be
    /// flattened into an authored leaf. A closed label collection retains
    /// that preparation when mounted directly.
    pub(crate) dependency_error: Option<String>,
}

impl std::fmt::Debug for ClosedElementEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClosedElementEnv")
            .field("roles", &self.data_values.len())
            .field("role_override", &self.role_override)
            .finish_non_exhaustive()
    }
}

impl ElementKind {
    pub(crate) fn layer_xy_guide(&self) -> bool {
        matches!(self, Self::PathText { guide, .. } if matches!(guide.carrier, super::PathTextCarrier::LayerXY))
    }

    pub(crate) fn declared_text(&self) -> Option<&Text> {
        match self {
            ElementKind::Bracket { spec } => Some(&spec.text),
            ElementKind::Text { text, .. } | ElementKind::PathText { text, .. } => Some(text),
            _ => None,
        }
    }

    pub(crate) fn declared_text_mut(&mut self) -> Option<&mut Text> {
        match self {
            ElementKind::Bracket { spec } => Some(&mut spec.text),
            ElementKind::Text { text, .. } | ElementKind::PathText { text, .. } => Some(text),
            _ => None,
        }
    }
}

/// An authorable, immutable-when-shared native vector element (`01` / `03` / `03a` / `04`).
#[derive(Debug)]
pub struct Element {
    pub(crate) mappings: Vec<super::ElementMapping>,
    pub(crate) references: Option<Box<super::measurements::References>>,
    pub(crate) id: InstanceId,
    pub(crate) name: Option<String>,
    pub(crate) kind: ElementKind,
    pub(crate) visible: Option<bool>,
    pub(crate) transform: Option<Transform2D>,
    pub(crate) anchor: Option<Anchor>,
    pub(crate) at: Option<((f64, f64), Transform2D)>,
    pub(crate) offset: Option<(f64, f64)>,
    pub(crate) clip: Option<DataClip>,
    pub(crate) opacity: Option<f64>,
    pub(crate) blend: Option<BlendMode>,
    pub(crate) isolation: Option<Isolation>,
    pub(crate) path_effects: Vec<PathEffect>,
    pub(crate) fill: StyleOverride<Paint>,
    pub(crate) fill_rule: Option<FillRule>,
    pub(crate) stroke: StyleOverride<Stroke>,
    pub(crate) point_shape: Option<PointShape>,
    pub(crate) point_radius: Option<f64>,
    pub(crate) point_outline: StyleOverride<Stroke>,
    pub(crate) arrow: Option<ArrowStyle>,
    pub(crate) rotation: Option<f64>,
    pub(crate) viewport: Option<Rect>,
    pub(crate) range_effect: Option<GuideRangeEffect>,
    pub(crate) component_layout: Option<SharedComponentLayout>,
    pub(crate) closed_env: Option<Arc<ClosedElementEnv>>,
    pub(crate) local_edits: Option<Arc<super::ops::local::LocalEdits>>,
    pub(crate) mapped_fill_alpha: Option<f64>,
    pub(crate) mapped_stroke_alpha: Option<f64>,
}

enum ElementCloneFrame<'a> {
    Group {
        el: &'a Element,
        children: &'a [Element],
        next: usize,
        built: Vec<Element>,
    },
    Markers {
        el: &'a Element,
        x: AxisValues,
        y: AxisValues,
        source_rows: Option<SourceRows>,
    },
}

impl<'a> ElementCloneFrame<'a> {
    fn group<const CHECKED: bool>(el: &'a Element, children: &'a [Element]) -> Result<Self> {
        let built = if CHECKED {
            let mut copy = Vec::new();
            crate::layout::fit::reserve(&mut copy, children.len(), "Element snapshot children")?;
            copy
        } else {
            Vec::with_capacity(children.len())
        };
        Ok(Self::Group {
            el,
            children,
            next: 0,
            built,
        })
    }
}

impl Clone for Element {
    fn clone(&self) -> Self {
        self.clone_tree::<false>()
            .expect("ordinary Clone has no operation checks")
    }
}

impl Element {
    /// Readback shares the stack-safe clone traversal, but can stop before
    /// allocating the next sibling list or descending into a child.
    pub(crate) fn try_snapshot(&self) -> Result<Self> {
        self.clone_tree::<true>()
    }

    fn clone_tree<const CHECKED: bool>(&self) -> Result<Self> {
        use crate::layout::fit;
        if !matches!(
            self.kind,
            ElementKind::Group { .. } | ElementKind::Markers { .. }
        ) {
            return Ok(self.clone_shallow(self.kind.clone()));
        }
        let mut stack: Vec<ElementCloneFrame<'_>> = Vec::new();
        let mut current = Some(self);
        let mut finished: Option<Element> = None;
        loop {
            if CHECKED {
                crate::operation::check()?;
            }
            if let Some(el) = current.take() {
                match &el.kind {
                    ElementKind::Group { children } if !children.is_empty() => {
                        if CHECKED {
                            fit::reserve_growth(&mut stack, 1, "Element snapshot stack")?;
                        }
                        stack.push(ElementCloneFrame::group::<CHECKED>(el, children)?);
                        continue;
                    }
                    ElementKind::Group { .. } => {
                        finished = Some(el.clone_shallow(ElementKind::Group {
                            children: Vec::new(),
                        }));
                    }
                    ElementKind::Markers {
                        x,
                        y,
                        source_rows,
                        symbol,
                    } => {
                        if CHECKED {
                            fit::reserve_growth(&mut stack, 1, "Element snapshot stack")?;
                        }
                        stack.push(ElementCloneFrame::Markers {
                            el,
                            x: x.clone(),
                            y: y.clone(),
                            source_rows: source_rows.clone(),
                        });
                        current = Some(symbol);
                        continue;
                    }
                    _ => {
                        finished = Some(el.clone_shallow(el.kind.clone()));
                    }
                }
            }
            if let Some(done) = finished.take() {
                let Some(top) = stack.last_mut() else {
                    return Ok(done);
                };
                match top {
                    ElementCloneFrame::Group { built, .. } => built.push(done),
                    ElementCloneFrame::Markers { .. } => {
                        let Some(ElementCloneFrame::Markers {
                            el,
                            x,
                            y,
                            source_rows,
                        }) = stack.pop()
                        else {
                            unreachable!();
                        };
                        finished = Some(el.clone_shallow(ElementKind::Markers {
                            x,
                            y,
                            source_rows,
                            symbol: Box::new(done),
                        }));
                        continue;
                    }
                }
            }
            match stack.last_mut() {
                Some(ElementCloneFrame::Group { children, next, .. }) if *next < children.len() => {
                    let child = &children[*next];
                    *next += 1;
                    current = Some(child);
                }
                Some(ElementCloneFrame::Group { .. }) => {
                    let Some(ElementCloneFrame::Group { el, built, .. }) = stack.pop() else {
                        unreachable!();
                    };
                    finished = Some(el.clone_shallow(ElementKind::Group { children: built }));
                }
                Some(ElementCloneFrame::Markers { .. }) | None => unreachable!(),
            }
        }
    }
}

impl Drop for ElementKind {
    fn drop(&mut self) {
        let needs_iterative_drop = |kind: &ElementKind| match kind {
            ElementKind::Group { children } => !children.is_empty(),
            ElementKind::Markers { symbol, .. } => {
                !matches!(&symbol.kind, ElementKind::Group { children } if children.is_empty())
            }
            _ => false,
        };
        if !needs_iterative_drop(self) {
            return;
        }
        let mut work = Vec::new();
        let take_children = |kind: &mut ElementKind, work: &mut Vec<Element>| match kind {
            ElementKind::Group { children } => work.extend(std::mem::take(children)),
            ElementKind::Markers { symbol, .. } => {
                let dummy = Element::new(ElementKind::Group {
                    children: Vec::new(),
                });
                work.push(std::mem::replace(symbol.as_mut(), dummy));
            }
            _ => {}
        };
        take_children(self, &mut work);
        while let Some(mut el) = work.pop() {
            if needs_iterative_drop(&el.kind) {
                take_children(&mut el.kind, &mut work);
            }
        }
    }
}

impl Element {
    pub(super) fn new(kind: ElementKind) -> Self {
        Self {
            id: InstanceId::new(),
            references: None,
            mappings: Vec::new(),
            name: None,
            kind,
            visible: None,
            transform: None,
            anchor: None,
            at: None,
            offset: None,
            clip: None,
            opacity: None,
            blend: None,
            isolation: None,
            path_effects: Vec::new(),
            fill: StyleOverride::Inherited,
            fill_rule: None,
            stroke: StyleOverride::Inherited,
            point_shape: None,
            point_radius: None,
            point_outline: StyleOverride::Inherited,
            arrow: None,
            rotation: None,
            viewport: None,
            range_effect: None,
            component_layout: None,
            closed_env: None,
            local_edits: None,
            mapped_fill_alpha: None,
            mapped_stroke_alpha: None,
        }
    }

    /// Mint a fresh internal instance identity (used when re-inserting or replacing).
    #[must_use]
    pub(crate) fn with_fresh_identity(mut self) -> Self {
        self.refresh_identity(&mut |_, _| {});
        self
    }

    fn clone_shallow(&self, kind: ElementKind) -> Self {
        Self {
            id: self.id.clone(),
            references: self.references.clone(),
            mappings: self.mappings.clone(),
            name: self.name.clone(),
            kind,
            visible: self.visible,
            transform: self.transform.clone(),
            anchor: self.anchor,
            at: self.at.clone(),
            offset: self.offset,
            clip: self.clip.clone(),
            opacity: self.opacity,
            blend: self.blend,
            isolation: self.isolation,
            path_effects: self.path_effects.clone(),
            fill: self.fill.clone(),
            fill_rule: self.fill_rule,
            stroke: self.stroke.clone(),
            point_shape: self.point_shape.clone(),
            point_radius: self.point_radius,
            point_outline: self.point_outline.clone(),
            arrow: self.arrow,
            rotation: self.rotation,
            viewport: self.viewport,
            range_effect: self.range_effect,
            component_layout: self.component_layout.clone(),
            closed_env: self.closed_env.clone(),
            local_edits: self.local_edits.clone(),
            mapped_fill_alpha: self.mapped_fill_alpha,
            mapped_stroke_alpha: self.mapped_stroke_alpha,
        }
    }

    fn refresh_identity(&mut self, record: &mut impl FnMut(InstanceId, InstanceId)) {
        let old = std::mem::replace(&mut self.id, InstanceId::new());
        record(old, self.id.clone());
        let ElementKind::Group { children } = &mut self.kind else {
            return;
        };
        if children.is_empty() {
            return;
        }
        let mut stack: Vec<&mut Element> = children.iter_mut().rev().collect();
        while let Some(el) = stack.pop() {
            let old = std::mem::replace(&mut el.id, InstanceId::new());
            record(old, el.id.clone());
            if let ElementKind::Group { children } = &mut el.kind {
                stack.extend(children.iter_mut().rev());
            }
        }
    }

    /// Unbound point template (reads `x`/`y` from its owning [`crate::Layer`]).
    #[must_use]
    pub fn point() -> Self {
        Self::new(ElementKind::Point { x: None, y: None })
    }

    /// Single point or point collection at explicit `(x, y)` coordinates.
    pub fn points(
        x: impl IntoIterator<Item = f64>,
        y: impl IntoIterator<Item = f64>,
    ) -> Result<Self> {
        let xv: Vec<f64> = x.into_iter().collect();
        let yv: Vec<f64> = y.into_iter().collect();
        if xv.len() != yv.len() {
            return Err(Error::Data(
                format!(
                    "Element::points length mismatch: x has {}, y has {}",
                    xv.len(),
                    yv.len()
                )
                .into(),
            ));
        }
        Ok(Self::new(ElementKind::Point {
            x: Some(xv),
            y: Some(yv),
        }))
    }

    /// Single point at `(x, y)`.
    pub fn point_at(
        x: impl Into<NumericCoordinate>,
        y: impl Into<NumericCoordinate>,
    ) -> Result<Self> {
        let (NumericCoordinate(x, xu), NumericCoordinate(y, yu)) = (x.into(), y.into());
        let (x, y) = check_finite_pair((x, y), "point")?;
        Ok(Self::points([x], [y])?.with_units([xu, yu], [None, None]))
    }

    /// Unbound open polyline template (reads `x`/`y` from its owning `Layer`).
    #[must_use]
    pub fn line() -> Self {
        Self::new(ElementKind::Line {
            x: None,
            y: None,
            connection: None,
        })
    }

    /// Set the dual-axis connection template for this line element.
    ///
    /// The template applies to adjacent retained layer endpoints; a complete
    /// inline `line_xy` path is not re-templated. Non-line elements reject the
    /// declaration.
    pub fn connection(mut self, template: crate::plots::ConnectionTemplate) -> Result<Self> {
        let ElementKind::Line { connection, .. } = &mut self.kind else {
            return Err(Error::Data("connection requires a line element".into()));
        };
        *connection = Some(template);
        Ok(self)
    }

    /// Borrow the declared line connection template.
    #[must_use]
    pub fn get_connection(&self) -> Option<&crate::plots::ConnectionTemplate> {
        match &self.kind {
            ElementKind::Line { connection, .. } => connection.as_ref(),
            _ => None,
        }
    }

    /// Open polyline with explicit `(x, y)` vertices.
    pub fn line_xy(
        x: impl IntoIterator<Item = f64>,
        y: impl IntoIterator<Item = f64>,
    ) -> Result<Self> {
        let xv: Vec<f64> = x.into_iter().collect();
        let yv: Vec<f64> = y.into_iter().collect();
        if xv.len() != yv.len() {
            return Err(Error::Data(
                format!(
                    "Element::line_xy length mismatch: x has {}, y has {}",
                    xv.len(),
                    yv.len()
                )
                .into(),
            ));
        }
        Ok(Self::new(ElementKind::Line {
            x: Some(xv),
            y: Some(yv),
            connection: None,
        }))
    }

    /// Unbound segment template (reads `endpoints` from its owning `Layer`).
    #[must_use]
    pub fn segment_template() -> Self {
        Self::new(ElementKind::Segment {
            x0: None,
            y0: None,
            x1: None,
            y1: None,
        })
    }

    /// Statistical line segment template from four coordinate mappings.
    #[must_use]
    pub fn segment(
        x0: super::MappingExpression,
        y0: super::MappingExpression,
        x1: super::MappingExpression,
        y1: super::MappingExpression,
    ) -> Self {
        Self::segment_template()
            .map_data_role(crate::data::DataRole::X0, x0)
            .map_data_role(crate::data::DataRole::Y0, y0)
            .map_data_role(crate::data::DataRole::X1, x1)
            .map_data_role(crate::data::DataRole::Y1, y1)
    }

    /// Single finite line segment `(x0, y0) -> (x1, y1)`.
    pub fn segment_xy(
        x0: impl Into<NumericCoordinate>,
        y0: impl Into<NumericCoordinate>,
        x1: impl Into<NumericCoordinate>,
        y1: impl Into<NumericCoordinate>,
    ) -> Result<Self> {
        let NumericCoordinate(x0, x0_unit) = x0.into();
        let NumericCoordinate(y0, y0_unit) = y0.into();
        let NumericCoordinate(x1, x1_unit) = x1.into();
        let NumericCoordinate(y1, y1_unit) = y1.into();

        let (x0, y0) = check_finite_pair((x0, y0), "segment start")?;
        let (x1, y1) = check_finite_pair((x1, y1), "segment end")?;
        Ok(Self::new(ElementKind::Segment {
            x0: Some(vec![x0]),
            y0: Some(vec![y0]),
            x1: Some(vec![x1]),
            y1: Some(vec![y1]),
        })
        .with_units([x0_unit, y0_unit], [x1_unit, y1_unit]))
    }

    /// Multiple independent finite segments.
    pub fn segments(
        x0: impl IntoIterator<Item = f64>,
        y0: impl IntoIterator<Item = f64>,
        x1: impl IntoIterator<Item = f64>,
        y1: impl IntoIterator<Item = f64>,
    ) -> Result<Self> {
        let (a, b, c, d): (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) = (
            x0.into_iter().collect(),
            y0.into_iter().collect(),
            x1.into_iter().collect(),
            y1.into_iter().collect(),
        );
        if a.len() != b.len() || a.len() != c.len() || a.len() != d.len() {
            return Err(Error::Data(
                format!(
                    "Element::segments length mismatch: ({}, {}, {}, {})",
                    a.len(),
                    b.len(),
                    c.len(),
                    d.len()
                )
                .into(),
            ));
        }
        Ok(Self::new(ElementKind::Segment {
            x0: Some(a),
            y0: Some(b),
            x1: Some(c),
            y1: Some(d),
        }))
    }

    /// Vector path element (`Path2D`).
    #[must_use]
    pub fn path(path: Path2D) -> Self {
        let rule = path.get_fill_rule();
        let mut el = Self::new(ElementKind::Path { path });
        el.fill_rule = Some(rule);
        el
    }

    /// Unbound per-row directed arc template (`27bk`, reads `arc_stop`/`arc_sweep` from `Layer`).
    #[must_use]
    pub fn arc() -> Self {
        Self::new(ElementKind::Arc {
            cx: None,
            cy: None,
            radius: None,
            start: None,
            end: None,
            is_sweep: false,
            unit: AngleUnit::Degree,
        })
    }

    /// Single open curvature connector (`27cb`, `grid::curveGrob`).
    pub fn curve(
        start: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
        end: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
        shape: CurveShape,
    ) -> Result<Self> {
        let (NumericCoordinate(x0, xu), NumericCoordinate(y0, yu)) =
            (start.0.into(), start.1.into());
        let (NumericCoordinate(x1, xv), NumericCoordinate(y1, yv)) = (end.0.into(), end.1.into());
        let (x0, y0) = check_finite_pair((x0, y0), "curve start")?;
        let (x1, y1) = check_finite_pair((x1, y1), "curve end")?;
        if xu == xv && yu == yv && (x1 - x0).hypot(y1 - y0) < 1e-12 {
            return Err(Error::Data(
                "curve endpoints are coincident and cannot be oriented".into(),
            ));
        }
        Ok(Self::new(ElementKind::Curve {
            x0: Some(vec![x0]),
            y0: Some(vec![y0]),
            x1: Some(vec![x1]),
            y1: Some(vec![y1]),
            shape,
        })
        .with_units([xu, yu], [xv, yv]))
    }

    /// Unbound curvature connector template (reads `endpoints` from `Layer`).
    #[must_use]
    pub fn curve_template(shape: CurveShape) -> Self {
        Self::new(ElementKind::Curve {
            x0: None,
            y0: None,
            x1: None,
            y1: None,
            shape,
        })
    }

    /// Multiple open curvature connectors (`27cb`).
    pub fn curves(
        x0: impl IntoIterator<Item = f64>,
        y0: impl IntoIterator<Item = f64>,
        x1: impl IntoIterator<Item = f64>,
        y1: impl IntoIterator<Item = f64>,
        shape: CurveShape,
    ) -> Result<Self> {
        let (a, b, c, d): (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) = (
            x0.into_iter().collect(),
            y0.into_iter().collect(),
            x1.into_iter().collect(),
            y1.into_iter().collect(),
        );
        if a.len() != b.len() || a.len() != c.len() || a.len() != d.len() {
            return Err(Error::Data(
                format!(
                    "Element::curves length mismatch: ({}, {}, {}, {})",
                    a.len(),
                    b.len(),
                    c.len(),
                    d.len()
                )
                .into(),
            ));
        }
        Ok(Self::new(ElementKind::Curve {
            x0: Some(a),
            y0: Some(b),
            x1: Some(c),
            y1: Some(d),
            shape,
        }))
    }

    /// Explicit rectangle `(x, y, width, height)`.
    /// In data space, bare values use the axis reference at installation.
    /// The origin is a position; width and height are differences, so a
    /// temperature offset only shifts the origin. Other frames stay local.
    pub fn rect(
        x: impl Into<NumericCoordinate>,
        y: impl Into<NumericCoordinate>,
        width: impl Into<NumericCoordinate>,
        height: impl Into<NumericCoordinate>,
    ) -> Result<Self> {
        let NumericCoordinate(x, x_unit) = x.into();
        let NumericCoordinate(y, y_unit) = y.into();
        let NumericCoordinate(width, width_unit) = width.into();
        let NumericCoordinate(height, height_unit) = height.into();

        let (x, y) = check_finite_pair((x, y), "rect origin")?;
        if !width.is_finite() || !height.is_finite() || width < 0.0 || height < 0.0 {
            return Err(Error::Data(
                format!("rect size must be finite and non-negative; got {width}x{height}").into(),
            ));
        }
        Ok(Self::new(ElementKind::Rect {
            x,
            y,
            width,
            height,
        })
        .with_units([x_unit, y_unit], [width_unit, height_unit]))
    }

    /// Explicit polygon, multi-polygon, or `Geometry2D`.
    #[must_use]
    pub fn polygon(geometry: impl Into<Geometry2D>) -> Self {
        let g = geometry.into();
        let rule = match &g {
            Geometry2D::Points(_)
            | Geometry2D::Segments(_)
            | Geometry2D::Rects(_)
            | Geometry2D::Paths(_) => None,
            _ => Some(g.fill_rule()),
        };
        let mut el = Self::new(match g {
            Geometry2D::Path(_)
            | Geometry2D::Polygon(_)
            | Geometry2D::MultiPolygon(_)
            | Geometry2D::KeyedPolygons(_)
            | Geometry2D::KeyedEllipses(_) => ElementKind::Polygon { geometry: g },
            _ => ElementKind::Geometry { geometry: g },
        });
        el.fill_rule = rule;
        el
    }

    /// Unbound ribbon template (reads `x`, `lower`, `upper` from `Layer`).
    #[must_use]
    pub fn ribbon_template() -> Self {
        Self::new(ElementKind::Ribbon {
            x: None,
            lower: None,
            upper: None,
        })
    }

    /// Map the lower and upper bounds of a statistical band. Supply `x` for
    /// a separate interval domain, or inherit the producer's default position.
    #[must_use]
    pub fn ribbon(lower: super::MappingExpression, upper: super::MappingExpression) -> Self {
        Self::ribbon_template().lower(lower).upper(upper)
    }

    /// Ribbon spanning explicit `(x, lower)` and `(x, upper)` coordinates.
    pub fn ribbon_xy(
        x: impl IntoIterator<Item = f64>,
        lower: impl IntoIterator<Item = f64>,
        upper: impl IntoIterator<Item = f64>,
    ) -> Result<Self> {
        let (xv, lv, uv): (Vec<f64>, Vec<f64>, Vec<f64>) = (
            x.into_iter().collect(),
            lower.into_iter().collect(),
            upper.into_iter().collect(),
        );
        if xv.len() != lv.len() || xv.len() != uv.len() {
            return Err(Error::Data(
                format!(
                    "Element::ribbon_xy length mismatch: x={}, lower={}, upper={}",
                    xv.len(),
                    lv.len(),
                    uv.len()
                )
                .into(),
            ));
        }
        Ok(Self::new(ElementKind::Ribbon {
            x: Some(xv),
            lower: Some(lv),
            upper: Some(uv),
        }))
    }

    /// Native text element.
    #[must_use]
    pub fn text(text: impl Into<Text>) -> Self {
        Self::new(ElementKind::Text {
            text: text.into(),
            position: None,
            panel_tag: false,
        })
    }

    pub(crate) fn panel_annotation(
        position: crate::text::TextPosition,
        text: crate::Text,
        panel_tag: bool,
    ) -> Self {
        Self::new(ElementKind::Text {
            text,
            position: Some(Box::new(position)),
            panel_tag,
        })
    }

    /// Authored text of a text leaf, including panel tags, notes and path text.
    #[must_use]
    pub fn get_text(&self) -> Option<&Text> {
        self.kind.declared_text()
    }

    /// Original typed reference of an attached panel annotation.
    #[must_use]
    pub fn get_at(&self) -> Option<&crate::text::TextPosition> {
        match &self.kind {
            ElementKind::Text { position, .. } => position.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn text_role<'a>(
        &self,
        theme: &'a crate::theme::ResolvedTheme,
    ) -> &'a crate::theme::TextTheme {
        if self.role() == crate::elements::ElementRole::PanelTag {
            &theme.typography.annotations.panel_tag
        } else if self.get_at().is_some() {
            &theme.typography.annotations.panel_text
        } else {
            &theme.typography.axes.tick_label
        }
    }

    /// Visit declared text even in hidden branches. Callback products are
    /// checked separately, once, when the operation expands them.
    pub(crate) fn visit_text(
        &self,
        visit: &mut impl FnMut(&Text, &str) -> Result<()>,
    ) -> Result<()> {
        match &self.kind {
            ElementKind::Bracket { spec } => {
                return spec.get_text().map_or(Ok(()), |t| visit(t, "bracket text"))
            }
            ElementKind::PathText { text, .. } => return visit(text, "path text element"),
            ElementKind::Text { text, .. } => return visit(text, "text element"),
            ElementKind::Group { children } if !children.is_empty() => {}
            ElementKind::Markers { .. } => {}
            _ => return Ok(()),
        }
        let mut stack = Vec::new();
        crate::layout::fit::reserve_growth(&mut stack, 1, "element text traversal")?;
        stack.push(self);
        while let Some(el) = stack.pop() {
            crate::operation::check()?;
            match &el.kind {
                ElementKind::Bracket { spec } => {
                    if let Some(t) = spec.get_text() {
                        visit(t, "bracket text")?;
                    }
                }
                ElementKind::PathText { text, .. } => visit(text, "path text element")?,
                ElementKind::Text { text, .. } => visit(text, "text element")?,
                ElementKind::Group { children } => {
                    crate::layout::fit::reserve_growth(
                        &mut stack,
                        children.len(),
                        "element text traversal",
                    )?;
                    stack.extend(children.iter().rev());
                }
                ElementKind::Markers { symbol, .. } => {
                    crate::layout::fit::reserve_growth(&mut stack, 1, "element text traversal")?;
                    stack.push(symbol);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Fixed local [`ImageAsset`] element.
    #[must_use]
    pub fn image_asset(asset: ImageAsset) -> Self {
        let mut el = Self::new(ElementKind::ImageAsset {
            asset,
            width: None,
            height: None,
            rendering: ImageRendering::Auto,
        });
        // Per DF16 §04: decorative image assets default to Exclude from data range.
        el.range_effect = Some(GuideRangeEffect::Exclude);
        el
    }

    /// A numeric reference line, band or scale bar. Missing style fields resolve on the receiving plot.
    #[must_use]
    pub fn guide(guide: crate::elements::GuideSpec) -> Self {
        let transform = guide.default_transform();
        Self::new(ElementKind::Guide {
            guide: Box::new(guide),
        })
        .transform(transform)
    }

    pub(crate) fn validate_guide_placement(&self) -> Result<()> {
        if (self.at.is_some() || self.anchor.is_some()) && self.get_guide().is_some() {
            return Err(Error::Data(
                "a reference guide already has scientific coordinates; use offset for a CSS shift or set at/anchor on the outer Placement".into(),
            ));
        }
        Ok(())
    }

    /// Borrow the scientific reference declaration, including its original facet target.
    #[must_use]
    pub fn get_guide(&self) -> Option<&crate::elements::GuideSpec> {
        match &self.kind {
            ElementKind::Guide { guide } => Some(guide),
            _ => None,
        }
    }

    /// Scientific [`PixelData`] (`Scalar` or `Rgba8`) element.
    #[must_use]
    pub fn image(pixels: PixelData) -> Self {
        Self::new(ElementKind::PixelImage { pixels })
    }

    /// Ordered composite group element (`01` / `03`).
    #[must_use]
    pub fn group(children: impl IntoIterator<Item = Self>) -> Self {
        Self::new(ElementKind::Group {
            children: children.into_iter().collect(),
        })
    }

    /// Attach a responsive layout to this composite group.
    ///
    /// Only `Element::group` declarations accept a component layout. In a
    /// standalone local Canvas panel, intrinsic requirements and constraint
    /// measurements run in the native preparation and finite feedback
    /// lifecycle; frozen output, reports and picking replay the accepted plan.
    pub fn layout<L: ComponentLayout>(mut self, layout: L) -> Result<Self> {
        if !matches!(self.kind, ElementKind::Group { .. }) {
            return Err(Error::Data(
                "Element::layout is only valid on Element::group".into(),
            ));
        }
        self.component_layout = Some(SharedComponentLayout::new(layout));
        Ok(self)
    }

    /// The declared responsive component layout, when present.
    #[must_use]
    pub fn get_layout(&self) -> Option<&dyn ComponentLayout> {
        self.component_layout
            .as_ref()
            .map(SharedComponentLayout::layout)
    }

    pub(crate) fn set_mapped_alphas(&mut self, fill: Option<f64>, stroke: Option<f64>) {
        if fill.is_some() {
            self.mapped_fill_alpha = fill;
        }
        if stroke.is_some() {
            self.mapped_stroke_alpha = stroke;
        }
    }

    pub(crate) const fn mapped_fill_alpha(&self) -> Option<f64> {
        self.mapped_fill_alpha
    }

    pub(crate) const fn mapped_stroke_alpha(&self) -> Option<f64> {
        self.mapped_stroke_alpha
    }

    pub(crate) fn has_component_layout(&self) -> bool {
        self.component_layout.is_some()
    }

    pub(crate) fn component_layout_handle(&self) -> Option<SharedComponentLayout> {
        self.component_layout.clone()
    }

    pub(crate) fn has_component_layout_in_tree(&self) -> bool {
        if self.component_layout.is_some() {
            return true;
        }
        match &self.kind {
            ElementKind::Group { children } if !children.is_empty() => {}
            ElementKind::Markers { .. } => {}
            _ => return false,
        }
        let mut stack = vec![self];
        while let Some(el) = stack.pop() {
            if el.component_layout.is_some() {
                return true;
            }
            match &el.kind {
                ElementKind::Group { children } => stack.extend(children),
                ElementKind::Markers { symbol, .. } => stack.push(symbol),
                _ => {}
            }
        }
        false
    }

    /// Stamp a local prototype `symbol` at every valid `(x[i], y[i])` observation (`01`).
    pub fn markers(
        x: impl Into<AxisValues>,
        y: impl Into<AxisValues>,
        symbol: Self,
    ) -> Result<Self> {
        let xv = x.into();
        let yv = y.into();
        if xv.len() != yv.len() {
            return Err(Error::Data(
                format!(
                    "Element::markers length mismatch: x has {}, y has {}",
                    xv.len(),
                    yv.len()
                )
                .into(),
            ));
        }
        Ok(Self::new(ElementKind::Markers {
            x: xv,
            y: yv,
            source_rows: None,
            symbol: Box::new(symbol),
        }))
    }

    /// Attach aligned [`SourceRows`] to an `Element::markers` declaration.
    pub fn marker_source_rows(mut self, rows: SourceRows) -> Result<Self> {
        match &mut self.kind {
            ElementKind::Markers { x, source_rows, .. } => {
                if rows.len() != x.len() {
                    return Err(Error::Data(
                        format!(
                            "marker source_rows has length {}; expected {}",
                            rows.len(),
                            x.len()
                        )
                        .into(),
                    ));
                }
                *source_rows = Some(rows);
                Ok(self)
            }
            _ => Err(Error::Data(
                "marker_source_rows is only valid on Element::markers".into(),
            )),
        }
    }

    /// Per-row or per-group preparation callback element (`01`).
    #[must_use]
    pub fn custom(scope: CustomElementScope, callback: CustomElementCallback) -> Self {
        Self::new(ElementKind::Custom { scope, callback })
    }

    /// Assign an authored sibling name to this element.
    pub fn name(mut self, name: impl Into<String>) -> Result<Self> {
        let name = name.into();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(Error::Data(
                "element name must be nonempty and contain no control characters".into(),
            ));
        }
        self.name = Some(name);
        Ok(self)
    }

    /// Set display width in CSS pixels (valid on `ImageAsset` elements).
    pub fn width(mut self, width: f64) -> Result<Self> {
        if !width.is_finite() || width <= 0.0 {
            return Err(Error::Data(
                format!("element image width must be positive and finite; got {width}").into(),
            ));
        }
        match &mut self.kind {
            ElementKind::ImageAsset { width: w, .. } => {
                *w = Some(width);
                Ok(self)
            }
            _ => Err(Error::Data(
                "width() is only valid on Element::image_asset".into(),
            )),
        }
    }

    /// Set display height in CSS pixels (valid on `ImageAsset` elements).
    pub fn height(mut self, height: f64) -> Result<Self> {
        if !height.is_finite() || height <= 0.0 {
            return Err(Error::Data(
                format!("element image height must be positive and finite; got {height}").into(),
            ));
        }
        match &mut self.kind {
            ElementKind::ImageAsset { height: h, .. } => {
                *h = Some(height);
                Ok(self)
            }
            _ => Err(Error::Data(
                "height() is only valid on Element::image_asset".into(),
            )),
        }
    }

    /// Set image rendering filter on an `ImageAsset` element.
    pub fn image_rendering(mut self, rendering: ImageRendering) -> Result<Self> {
        match &mut self.kind {
            ElementKind::ImageAsset { rendering: r, .. } => {
                *r = rendering;
                Ok(self)
            }
            _ => Err(Error::Data(
                "image_rendering() is only valid on Element::image_asset".into(),
            )),
        }
    }

    /// Set visibility flag (`false` hides ink and picking while preserving members).
    #[must_use]
    pub const fn visible(mut self, visible: bool) -> Self {
        self.visible = Some(visible);
        self
    }

    /// Set the coordinate transform (`Transform2D`) for this element.
    #[must_use]
    pub fn transform(mut self, transform: Transform2D) -> Self {
        self.transform = Some(transform);
        self
    }

    /// Anchor this element at `(x, y)` resolved through `transform` (`04`).
    pub fn at(
        mut self,
        point: (impl Into<NumericCoordinate>, impl Into<NumericCoordinate>),
        transform: Transform2D,
    ) -> Result<Self> {
        let (NumericCoordinate(x, xu), NumericCoordinate(y, yu)) = (point.0.into(), point.1.into());
        let point = check_finite_pair((x, y), "element at")?;
        if (xu.is_some() && !transform.uses_data_x()) || (yu.is_some() && !transform.uses_data_y())
        {
            return Err(Error::Data(
                "element anchor: Quantity requires a data coordinate".into(),
            ));
        }
        if self.references.is_some() || xu.is_some() || yu.is_some() {
            let refs = self.references.get_or_insert_with(Default::default);
            refs.at = [xu, yu];
            refs.at_relations = [None; 2];
        }
        self.at = Some((point, transform));
        Ok(self)
    }

    /// Set content viewport alignment anchor (`04`).
    #[must_use]
    pub const fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = Some(anchor);
        self
    }

    /// Set named terminal CSS-pixel offset `(dx, dy)` (right and down positive, `04`).
    pub fn offset(mut self, dx: f64, dy: f64) -> Result<Self> {
        self.offset = Some(check_finite_pair((dx, dy), "element offset")?);
        Ok(self)
    }

    /// Set visual clipping region (`DataClip::Panel`, `Visible`, or `Path`).
    #[must_use]
    pub fn clip(mut self, clip: DataClip) -> Self {
        self.clip = Some(clip);
        if let Some(refs) = &mut self.references {
            refs.clip = [None, None];
            refs.clip_relations = [None; 2];
        }
        self
    }

    /// Configure isolated group compositing opacity (`[0, 1]`) and W3C [`BlendMode`] (`03`).
    pub fn composite(mut self, opacity: f64, blend: BlendMode) -> Result<Self> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(Error::Data(
                format!("group composite opacity must be finite in [0, 1]; got {opacity}").into(),
            ));
        }
        self.opacity = Some(opacity);
        self.blend = Some(blend);
        if opacity < 1.0 || blend != BlendMode::Normal {
            self.isolation = Some(Isolation::Isolate);
        }
        Ok(self)
    }

    /// Set group opacity in `[0, 1]`.
    pub fn opacity(mut self, opacity: f64) -> Result<Self> {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(Error::Data(
                format!("opacity must be finite in [0, 1]; got {opacity}").into(),
            ));
        }
        self.opacity = Some(opacity);
        Ok(self)
    }

    /// Set W3C [`BlendMode`].
    #[must_use]
    pub const fn blend(mut self, blend: BlendMode) -> Self {
        self.blend = Some(blend);
        self
    }

    /// Set explicit group isolation mode (`Auto` or `Isolate`).
    #[must_use]
    pub const fn isolation(mut self, isolation: Isolation) -> Self {
        self.isolation = Some(isolation);
        self
    }

    /// Replace ordered multi-pass [`PathEffect`] sequence (`[]` clears to default single pass).
    #[must_use]
    pub fn path_effects(mut self, effects: impl IntoIterator<Item = PathEffect>) -> Self {
        self.path_effects = effects.into_iter().collect();
        self
    }

    fn clear_property_mappings_for(&mut self, properties: &[super::mapping::AestheticProperty]) {
        self.mappings.retain(|m| match m.target() {
            super::mapping::MappingTarget::Property(property) => !properties.contains(&property),
            super::mapping::MappingTarget::Data(_) => true,
        });
    }

    /// Convenience: set solid or gradient fill from any `impl Into<Paint>`.
    #[must_use]
    pub fn fill_paint(mut self, paint: impl Into<Paint>) -> Self {
        self.clear_property_mappings_for(&[
            super::mapping::AestheticProperty::FillPaint,
            super::mapping::AestheticProperty::PointColor,
        ]);
        self.fill = StyleOverride::Set(paint.into());
        self
    }

    /// Explicitly disable fill (`fill=False`).
    #[must_use]
    pub fn no_fill(mut self) -> Self {
        self.clear_property_mappings_for(&[
            super::mapping::AestheticProperty::FillPaint,
            super::mapping::AestheticProperty::PointColor,
        ]);
        self.fill = StyleOverride::Disabled;
        self
    }

    /// Set fill rule (`NonZero` or `EvenOdd`).
    #[must_use]
    pub const fn fill_rule(mut self, rule: FillRule) -> Self {
        self.fill_rule = Some(rule);
        self
    }

    /// Set stroke override (`Stroke` or `StyleOverride::Disabled`).
    #[must_use]
    pub fn stroke(mut self, stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        self.clear_property_mappings_for(&[super::mapping::AestheticProperty::StrokePaint]);
        self.stroke = stroke.into();
        self
    }

    /// Explicitly disable stroke (`stroke=False`).
    #[must_use]
    pub fn no_stroke(mut self) -> Self {
        self.clear_property_mappings_for(&[super::mapping::AestheticProperty::StrokePaint]);
        self.stroke = StyleOverride::Disabled;
        self
    }

    /// Set marker shape (`Circle`, `Square`, `Diamond`, `TriangleUp`,
    /// `TriangleDown`, `Plus`, `Cross`, `Asterisk`, `HollowCircle`,
    /// `HollowSquare`, `HollowTriangleUp`, `HollowDiamond`, or
    /// `PointShape::path(...)`).
    #[must_use]
    pub fn point_shape(mut self, shape: PointShape) -> Self {
        self.point_shape = Some(shape);
        self
    }

    /// Set point/marker radius in CSS pixels (`> 0`, finite).
    pub fn point_radius(mut self, radius: f64) -> Result<Self> {
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Error::Data(
                format!("point radius must be positive and finite; got {radius}").into(),
            ));
        }
        self.point_radius = Some(radius);
        Ok(self)
    }

    /// Set point outline stroke override.
    #[must_use]
    pub fn point_outline(mut self, stroke: impl Into<StyleOverride<Stroke>>) -> Self {
        self.clear_property_mappings_for(&[super::mapping::AestheticProperty::StrokePaint]);
        self.point_outline = stroke.into();
        self
    }

    /// Set arrowhead style on segments, paths, or curves (`27cb`).
    #[must_use]
    pub const fn arrow(mut self, arrow: ArrowStyle) -> Self {
        self.arrow = Some(arrow);
        self
    }

    /// Declare an explicit local CSS viewport box (preserving negative origins and padding, `01a`).
    #[must_use]
    pub const fn viewport(mut self, rect: Rect) -> Self {
        self.viewport = Some(rect);
        self
    }

    /// Control whether this element's data coordinates contribute to auto-ranging (`04`).
    #[must_use]
    pub const fn range_effect(mut self, effect: GuideRangeEffect) -> Self {
        self.range_effect = Some(effect);
        self
    }

    /// Authored sibling name, if set.
    #[must_use]
    pub fn get_name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// Geometry variant of this element.
    #[must_use]
    pub const fn kind(&self) -> &ElementKind {
        &self.kind
    }

    /// Visibility override, if set.
    #[must_use]
    pub const fn get_visible(&self) -> Option<bool> {
        self.visible
    }

    /// Transform override, if set.
    #[must_use]
    pub const fn get_transform(&self) -> Option<&Transform2D> {
        self.transform.as_ref()
    }

    /// Path effect sequence.
    #[must_use]
    pub fn get_path_effects(&self) -> &[PathEffect] {
        &self.path_effects
    }

    /// Opacity override, if set.
    #[must_use]
    pub const fn get_opacity(&self) -> Option<f64> {
        self.opacity
    }

    /// Blend mode override, if set.
    #[must_use]
    pub const fn get_blend(&self) -> Option<BlendMode> {
        self.blend
    }

    /// Isolation override, if set.
    #[must_use]
    pub const fn get_isolation(&self) -> Option<Isolation> {
        self.isolation
    }

    /// Explicit local viewport, if set.
    #[must_use]
    pub const fn get_viewport(&self) -> Option<Rect> {
        self.viewport
    }

    /// Fill override.
    #[must_use]
    pub const fn get_fill(&self) -> &StyleOverride<Paint> {
        &self.fill
    }

    /// Stroke override.
    #[must_use]
    pub const fn get_stroke(&self) -> &StyleOverride<Stroke> {
        &self.stroke
    }

    /// Clip override.
    #[must_use]
    pub const fn get_clip(&self) -> Option<&DataClip> {
        self.clip.as_ref()
    }

    /// Arrow override.
    #[must_use]
    pub const fn get_arrow(&self) -> Option<ArrowStyle> {
        self.arrow
    }

    /// Wrap an immutable frozen [`crate::elements::DrawnElement`] as a non-domain-contributing element (`01a`).
    #[must_use]
    pub fn frozen(fragment: crate::elements::DrawnElement) -> Self {
        Self::new(ElementKind::Frozen { fragment })
    }

    /// Semantic [`crate::elements::ElementRole`] of this element.
    #[must_use]
    pub fn role(&self) -> crate::elements::ElementRole {
        use crate::elements::ElementRole as R;
        if let Some(role) = self.closed_env.as_ref().and_then(|e| e.role_override) {
            return role;
        }
        match &self.kind {
            ElementKind::Point { .. } | ElementKind::Markers { .. } => R::Point,
            ElementKind::Line { .. } => R::Line,
            ElementKind::Guide { guide } if guide.is_scale_bar() => R::ScaleBar,
            ElementKind::Guide { guide } if guide.is_band() => R::ReferenceBand,
            ElementKind::Guide { .. } => R::ReferenceLine,
            ElementKind::Connector { .. } => R::Connector,
            ElementKind::Segment { .. } => R::Segment,
            ElementKind::Bracket { .. } => R::Bracket,
            ElementKind::Path { .. } | ElementKind::Arc { .. } | ElementKind::Curve { .. } => {
                R::Path
            }
            ElementKind::Rect { .. } | ElementKind::Rects => R::Rectangle,
            ElementKind::Polygon { .. } => R::Polygon,
            ElementKind::Geometry { geometry } => match geometry {
                Geometry2D::Points(_) => R::Point,
                Geometry2D::Segments(_) => R::Segment,
                Geometry2D::Rects(_) => R::Rectangle,
                Geometry2D::Paths(_) => R::Path,
                Geometry2D::Path(_)
                | Geometry2D::Polygon(_)
                | Geometry2D::MultiPolygon(_)
                | Geometry2D::KeyedPolygons(_)
                | Geometry2D::KeyedEllipses(_)
                | Geometry2D::Polygons(_) => R::Polygon,
            },
            ElementKind::Ribbon { .. } => R::Band,
            ElementKind::Crossbar { .. } => R::BoxBody,
            ElementKind::Text {
                panel_tag: true, ..
            } => R::PanelTag,
            ElementKind::Text { .. } => R::Text,
            ElementKind::PathText { .. } => R::PathText,
            ElementKind::ImageAsset { .. } | ElementKind::PixelImage { .. } => R::Image,
            ElementKind::Group { .. } => R::Group,
            ElementKind::Custom { .. } => R::Custom,
            ElementKind::Frozen { .. } => R::Frozen,
        }
    }

    /// Inspect ordered direct children when this is a composite `Element::group`.
    #[must_use]
    pub fn get_elements(&self) -> Option<&[Self]> {
        match &self.kind {
            ElementKind::Group { children } => Some(children),
            _ => None,
        }
    }

    /// Inspect the local prototype symbol when this is `Element::markers`.
    #[must_use]
    pub fn get_symbol(&self) -> Option<&Self> {
        match &self.kind {
            ElementKind::Markers { symbol, .. } => Some(symbol),
            _ => None,
        }
    }

    /// Inspect an explicit [`Path2D`]. Layer coordinates and references
    /// do not store a vector path on the label.
    #[must_use]
    pub const fn get_path(&self) -> Option<&Path2D> {
        match &self.kind {
            ElementKind::Path { path } => Some(path),
            ElementKind::PathText { guide, .. } => match &guide.carrier {
                super::PathTextCarrier::Path(path) => Some(path),
                super::PathTextCarrier::LayerXY | super::PathTextCarrier::Element(_) => None,
            },
            _ => None,
        }
    }

    /// Set an explicit [`Path2D`], removing any previous label dependency.
    pub fn with_path(mut self, path: Path2D) -> Result<Self> {
        match &mut self.kind {
            ElementKind::PathText { guide, .. } => {
                if guide.gap.is_some() {
                    return Err(Error::Data(
                        "pathtext gap requires a referenced carrier".into(),
                    ));
                }
                if guide.repeat_groups {
                    return Err(Error::Data(
                        "pathtext repeat_groups conflicts with an explicit path".into(),
                    ));
                }
                guide.carrier = path.into();
                Ok(self)
            }
            ElementKind::Path { path: slot } => {
                *slot = path;
                if let Some(env) = self.closed_env.as_ref() {
                    let owner = env
                        .data_values
                        .iter()
                        .find(|v| v.info().role() == Some(crate::data::DataRole::Geometry))
                        .and_then(|v| v.info().reference().owner());
                    let original = crate::builder::data_access::inline_geometry(&self, owner, None);
                    let env = Arc::make_mut(self.closed_env.as_mut().expect("present environment"));
                    env.data_values
                        .retain(|v| v.info().role() != Some(crate::data::DataRole::Geometry));
                    env.data_values.extend(original);
                }
                Ok(self)
            }
            _ => Err(Error::Data(
                "with_path() is only valid on path and pathtext declarations".into(),
            )),
        }
    }

    /// Inspect local property directives of this element snapshot (`02`).
    #[must_use]
    pub fn properties(&self) -> crate::elements::ElementProperties {
        if let Some(env) = &self.closed_env {
            let mut properties = env.properties.clone();
            if let Some(spec) = self.get_bracket() {
                properties.record.bracket_depth_px = spec.bracket_depth_px;
                properties.record.bracket_offset_px = spec.bracket_offset_px;
                properties.record.text = spec.get_text().cloned();
            }
            if self.get_at().is_some() || self.get_guide().is_some() {
                properties.record.placement_offset = self.offset;
            }
            return properties;
        }
        crate::elements::ops::element_own_properties(self, self.local_record())
    }

    /// Discover actual original input roles carried by this element snapshot (`02`).
    #[must_use]
    pub fn data_roles(&self) -> Vec<crate::data::DataRoleInfo> {
        let mut roles = self
            .closed_env
            .iter()
            .flat_map(|e| &e.data_values)
            .map(|v| v.info().clone())
            .collect::<Vec<_>>();
        if self.closed_env.is_none() {
            if let Some(value) = crate::builder::data_access::inline_geometry(self, None, None) {
                roles.push(value.info().clone());
            }
        }
        self.visit_direct_inputs(|value| roles.push(value.info().clone()));
        roles
    }

    /// The statistical callbacks retained by a closed leaf.
    #[doc(hidden)]
    #[must_use]
    pub fn binding_stat(&self) -> Option<&crate::stats::Stat> {
        self.closed_env
            .as_ref()?
            .authored_layer
            .as_ref()?
            .stat
            .as_ref()
    }

    /// A closed snapshot reuses these bindings even when the selected
    /// declaration does not itself expose a point-color property.
    #[doc(hidden)]
    #[must_use]
    pub fn binding_colors(&self) -> (Option<&ColorChannel>, Option<&ContinuousColorScale>) {
        match self
            .closed_env
            .as_ref()
            .and_then(|env| env.authored_layer.as_ref())
        {
            Some(layer) => (
                layer.point_color.as_ref(),
                layer.continuous_color_scale.as_ref(),
            ),
            None => (None, None),
        }
    }

    pub(crate) fn label_collection(&self) -> Option<&super::point_labels::LabelCollection> {
        self.closed_env.as_ref()?.label_collection.as_ref()
    }

    /// Original display options of a bound observation label declaration.
    pub fn get_point_labels(&self) -> Option<&crate::elements::PointLabels> {
        self.label_collection()?
            .source()
            .payload
            .point_labels
            .as_ref()
            .map(|labels| &labels.options)
    }

    /// Read the actual original value of a bound role captured with this element snapshot (`02`).
    pub fn values(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> Result<crate::data::DataValue> {
        let vals = self
            .closed_env
            .as_ref()
            .map_or(&[][..], |e| e.data_values.as_slice());
        let selector = selector.into();
        if matches!(&selector,crate::data::DataSelector::Reference(r) if r.direct_axis().is_some())
        {
            let mut direct = Vec::new();
            self.visit_direct_inputs(|value| direct.push(value));
            return crate::data::select_value(&direct, selector);
        }
        if self.closed_env.is_none() {
            if let Some(value) = crate::builder::data_access::inline_geometry(self, None, None) {
                return crate::data::select_value(&[value], selector);
            }
        }
        crate::data::select_value(vals, selector)
    }

    /// Read an actual unique numeric vector captured with this element snapshot.
    pub fn numeric(&self, selector: impl Into<crate::data::DataSelector>) -> Result<NumericValues> {
        self.values(selector)?.numeric()
    }

    /// Read an actual unique categorical string vector captured with this element snapshot.
    pub fn category(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> Result<CategoryValues> {
        self.values(selector)?.category()
    }

    /// Read an actual Boolean vector captured with this element snapshot.
    pub fn boolean(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> Result<crate::BooleanValues> {
        self.values(selector)?.boolean()
    }

    /// Read an actual coordinate vector captured with this element snapshot.
    pub fn axis(&self, selector: impl Into<crate::data::DataSelector>) -> Result<AxisValues> {
        self.values(selector)?.axis()
    }

    /// True if this element or any descendant contains a non-portable callback
    /// (custom elements, mapping functions, pixel normalization or tile paint).
    #[must_use]
    pub fn has_custom_callback(&self) -> bool {
        fn has_own_callback(el: &Element) -> bool {
            let kind_cb = match &el.kind {
                ElementKind::Custom { .. } => true,
                ElementKind::PixelImage { pixels } => !pixels.is_portable(),
                _ => false,
            };
            if kind_cb || el.mappings.iter().any(|m| m.expression().has_function()) {
                return true;
            }
            if let StyleOverride::Set(p) = &el.fill {
                if p.has_custom_callback() {
                    return true;
                }
            }
            if let StyleOverride::Set(s) = &el.stroke {
                if s.has_custom_callback() {
                    return true;
                }
            }
            if let StyleOverride::Set(s) = &el.point_outline {
                if s.has_custom_callback() {
                    return true;
                }
            }
            for fx in &el.path_effects {
                match fx {
                    PathEffect::Stroke { stroke, .. } if stroke.has_custom_callback() => {
                        return true;
                    }
                    PathEffect::Paint { fill, stroke, .. }
                        if fill.as_ref().is_some_and(Paint::has_custom_callback)
                            || stroke.as_ref().is_some_and(Stroke::has_custom_callback) =>
                    {
                        return true;
                    }
                    _ => {}
                }
            }
            if let Some(env) = &el.closed_env {
                if env
                    .authored_layer
                    .as_deref()
                    .is_some_and(AuthoredLayer::has_custom_callback)
                {
                    return true;
                }
            }
            false
        }
        if has_own_callback(self) {
            return true;
        }
        match &self.kind {
            ElementKind::Group { children } if !children.is_empty() => {}
            ElementKind::Markers { .. } => {}
            _ => return false,
        }
        let mut stack = vec![self];
        while let Some(el) = stack.pop() {
            if has_own_callback(el) {
                return true;
            }
            match &el.kind {
                ElementKind::Group { children } => stack.extend(children),
                ElementKind::Markers { symbol, .. } => stack.push(symbol),
                _ => {}
            }
        }
        false
    }

    pub(crate) fn has_non_portable_pixel_scale(&self) -> bool {
        match &self.kind {
            ElementKind::PixelImage { pixels } => !pixels.is_portable(),
            ElementKind::Group { children } => {
                children.iter().any(Self::has_non_portable_pixel_scale)
            }
            ElementKind::Markers { symbol, .. } => symbol.has_non_portable_pixel_scale(),
            _ => false,
        }
    }

    /// Structural equality ignoring internal birth [`InstanceId`].
    #[must_use]
    pub(crate) fn content_eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.visible == other.visible
            && self.transform == other.transform
            && self.anchor == other.anchor
            && self.at == other.at
            && self.references == other.references
            && self.offset.map(|p| (canon_bits(p.0), canon_bits(p.1)))
                == other.offset.map(|p| (canon_bits(p.0), canon_bits(p.1)))
            && self.clip == other.clip
            && self.opacity.map(canon_bits) == other.opacity.map(canon_bits)
            && self.rotation.map(canon_bits) == other.rotation.map(canon_bits)
            && self.blend == other.blend
            && self.isolation == other.isolation
            && self.path_effects == other.path_effects
            && self.fill == other.fill
            && self.fill_rule == other.fill_rule
            && self.stroke == other.stroke
            && self.point_shape == other.point_shape
            && self.point_radius.map(canon_bits) == other.point_radius.map(canon_bits)
            && self.point_outline == other.point_outline
            && self.arrow == other.arrow
            && self.viewport == other.viewport
            && self.range_effect == other.range_effect
            && match (&self.component_layout, &other.component_layout) {
                (None, None) => true,
                (Some(left), Some(right)) => left.same(right),
                _ => false,
            }
            && kind_eq(&self.kind, &other.kind)
    }

    /// Compute exact local CSS ink bounding box (top-left y-down convention),
    /// including stroke half-width, caps, point radius, multi-pass `PathEffect`
    /// offsets/strokes (`03a`), local affines, and `DataClip::Path` intersection (`01a`).
    #[allow(
        clippy::too_many_lines,
        reason = "exact local ink bounds across all ElementKind variants, path effects, and group clips"
    )]
    pub fn local_ink_bounds(&self) -> Result<InkExtent> {
        if self.visible == Some(false) || self.opacity == Some(0.0) {
            return Ok(InkExtent::Empty);
        }
        if self.has_component_layout_in_tree() {
            return Ok(InkExtent::Unknown);
        }
        let raw_bb = match &self.kind {
            ElementKind::Point {
                x: Some(xv),
                y: Some(yv),
            } => {
                let r = self.point_radius.unwrap_or(3.5);
                let mut acc: Option<(f64, f64, f64, f64)> = None;
                let outline_pad = match &self.point_outline {
                    StyleOverride::Set(s) if !s.is_invisible() => s.get_width() * 0.5,
                    _ => 0.0,
                };
                for (&x, &y) in xv.iter().zip(yv) {
                    if !x.is_finite() || !y.is_finite() {
                        continue;
                    }
                    let shape_bb = match &self.point_shape {
                        Some(PointShape::Path(p)) => {
                            let ext = p.max_axial_extent_from_origin();
                            let scale = if ext > 1e-12 { r / ext } else { 1.0 };
                            p.bounds().map(|(x0, y0, x1, y1)| {
                                (
                                    x + x0 * scale,
                                    y + y0 * scale,
                                    x + x1 * scale,
                                    y + y1 * scale,
                                )
                            })
                        }
                        _ => Some((x - r, y - r, x + r, y + r)),
                    };
                    if let Some((bx0, by0, bx1, by1)) = shape_bb {
                        let b = apply_path_effects_bounds(
                            (bx0, by0, bx1, by1),
                            outline_pad,
                            true,
                            &self.path_effects,
                        );
                        acc = union_opt(acc, b);
                    }
                }
                acc
            }
            ElementKind::Segment {
                x0: Some(a),
                y0: Some(b),
                x1: Some(c),
                y1: Some(d),
            } => {
                let mut acc = None;
                let (pad_x, pad_y, has_base) = stroke_pad_for_segment(&self.stroke);
                for (((&x0, &y0), &x1), &y1) in a.iter().zip(b).zip(c).zip(d) {
                    if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                        continue;
                    }
                    let horizontal = (y1 - y0).abs() <= 1e-12;
                    let vertical = (x1 - x0).abs() <= 1e-12;
                    let base = (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
                    let (px, py) = if horizontal {
                        (pad_x, pad_y)
                    } else if vertical {
                        (pad_y, pad_x)
                    } else {
                        let m = pad_x.max(pad_y);
                        (m, m)
                    };
                    let bb = if self.path_effects.is_empty() {
                        has_base.then_some((base.0 - px, base.1 - py, base.2 + px, base.3 + py))
                    } else {
                        apply_path_effects_bounds(base, pad_y, has_base, &self.path_effects)
                    };
                    acc = union_opt(acc, bb);
                }
                acc
            }
            ElementKind::Line {
                x: Some(xv),
                y: Some(yv),
                ..
            } => {
                let path = Path2D::from_points(
                    xv.iter()
                        .zip(yv)
                        .filter(|(x, y)| x.is_finite() && y.is_finite())
                        .map(|(&x, &y)| (x, y)),
                    false,
                )?;
                path_ink_bounds(
                    &path,
                    &StyleOverride::Disabled,
                    &self.stroke,
                    &self.path_effects,
                )
            }
            ElementKind::Path { path } => {
                path_ink_bounds(path, &self.fill, &self.stroke, &self.path_effects)
            }
            ElementKind::Rect {
                x,
                y,
                width,
                height,
            } => {
                let base = (*x, *y, *x + *width, *y + *height);
                let has_fill = !matches!(&self.fill, StyleOverride::Disabled)
                    && !matches!(&self.fill, StyleOverride::Set(p) if p.is_fully_transparent());
                let stroke_half = match &self.stroke {
                    StyleOverride::Set(s) if !s.is_invisible() => s.get_width() * 0.5,
                    _ => 0.0,
                };
                if *width == 0.0 && *height == 0.0 && stroke_half == 0.0 {
                    None
                } else {
                    apply_path_effects_bounds(
                        base,
                        stroke_half,
                        has_fill || stroke_half > 0.0,
                        &self.path_effects,
                    )
                }
            }
            ElementKind::Geometry { geometry } if geometry.independent() => {
                let mut acc = None;
                for slot in 0..geometry.len() {
                    crate::operation::check()?;
                    let path = geometry.record_path(slot)?;
                    acc = union_opt(
                        acc,
                        path_ink_bounds(&path, &self.fill, &self.stroke, &self.path_effects),
                    );
                }
                acc
            }
            ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
                let path = geometry.to_path2d()?;
                path_ink_bounds(&path, &self.fill, &self.stroke, &self.path_effects)
            }
            ElementKind::Curve {
                x0: Some(a),
                y0: Some(b),
                x1: Some(c),
                y1: Some(d),
                shape,
            } => {
                let mut acc = None;
                for (slot, (((&x0, &y0), &x1), &y1)) in a.iter().zip(b).zip(c).zip(d).enumerate() {
                    if ![x0, y0, x1, y1].into_iter().all(f64::is_finite) {
                        continue;
                    }
                    crate::operation::check()?;
                    let path = match shape.get_space() {
                        crate::layers::LineSpace::Projected => {
                            shape.screen_path((x0, y0), (x1, y1))
                        }
                        crate::layers::LineSpace::Data => shape.path((x0, y0), (x1, y1)),
                    }
                    .map_err(|err| err.with_prefix(&format!("native curve row_slot({slot})")))?;
                    acc = union_opt(
                        acc,
                        path_ink_bounds(
                            &path,
                            &StyleOverride::Disabled,
                            &self.stroke,
                            &self.path_effects,
                        ),
                    );
                }
                acc
            }
            ElementKind::ImageAsset {
                asset,
                width,
                height,
                ..
            } => {
                let (w, h) = resolve_asset_dimensions(asset, *width, *height);
                (w > 0.0 && h > 0.0).then_some((0.0, 0.0, w, h))
            }
            ElementKind::PixelImage { pixels } => {
                let (x0, x1, y0, y1) = pixels.resolved_extent();
                Some((x0, y0, x1, y1))
            }
            ElementKind::Frozen { fragment } => (!fragment.is_empty()).then(|| {
                let (ox, oy) = fragment.origin();
                (ox, oy, ox + fragment.width(), oy + fragment.height())
            }),
            ElementKind::Group { children } => {
                let mut acc = None;
                for child in children {
                    if let InkExtent::Bounds(r) = child.local_ink_bounds()? {
                        acc = union_opt(
                            acc,
                            Some((
                                r.left(),
                                r.top(),
                                r.left() + r.width(),
                                r.top() + r.height(),
                            )),
                        );
                    }
                }
                acc
            }
            _ => None,
        };

        // Intersect with local DataClip::Path before applying this element's own transform/offset.
        let clipped = match (raw_bb, &self.clip) {
            (None, _) => None,
            (Some(bb), Some(DataClip::Path { shape, .. })) => {
                if shape.is_empty() {
                    None
                } else if let Some(cb) = shape.bounds() {
                    intersect_bb(bb, cb)
                } else {
                    None
                }
            }
            (Some(bb), _) => Some(bb),
        };
        let Some(mut bb) = clipped else {
            return Ok(InkExtent::Empty);
        };
        if let Some(tf) = &self.transform {
            for a in tf.before_affines().iter().chain(tf.after_affines()) {
                bb = map_bb(bb, *a);
            }
        }
        if let Some((dx, dy)) = self.offset {
            bb = (bb.0 + dx, bb.1 + dy, bb.2 + dx, bb.3 + dy);
        }
        let w = (bb.2 - bb.0).max(0.0);
        let h = (bb.3 - bb.1).max(0.0);
        Ok(InkExtent::Bounds(Rect::new(bb.0, bb.1, w, h)?))
    }
}

pub(crate) fn resolve_asset_dimensions(
    asset: &ImageAsset,
    width: Option<f64>,
    height: Option<f64>,
) -> (f64, f64) {
    let iw = asset.width();
    let ih = asset.height();
    let ratio = asset.aspect_ratio().or_else(|| match (iw, ih) {
        (Some(w), Some(h)) if h > 0.0 => Some(w / h),
        _ => None,
    });
    match (width, height) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, ratio.map_or(w, |r| w / r)),
        (None, Some(h)) => (ratio.map_or(h, |r| h * r), h),
        (None, None) => (iw.unwrap_or(0.0), ih.unwrap_or(0.0)),
    }
}

fn union_opt(
    a: Option<(f64, f64, f64, f64)>,
    b: Option<(f64, f64, f64, f64)>,
) -> Option<(f64, f64, f64, f64)> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
    }
}

fn intersect_bb(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> Option<(f64, f64, f64, f64)> {
    let x0 = a.0.max(b.0);
    let y0 = a.1.max(b.1);
    let x1 = a.2.min(b.2);
    let y1 = a.3.min(b.3);
    (x0 < x1 || y0 < y1)
        .then_some((x0, y0, x1.max(x0), y1.max(y0)))
        .filter(|r| {
            a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3 && (r.2 > r.0 || r.3 > r.1)
        })
}

fn map_bb(bb: (f64, f64, f64, f64), a: crate::coordinates::Affine2D) -> (f64, f64, f64, f64) {
    let corners = [
        a.apply((bb.0, bb.1)),
        a.apply((bb.2, bb.1)),
        a.apply((bb.2, bb.3)),
        a.apply((bb.0, bb.3)),
    ];
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for (x, y) in corners {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x0, y0, x1, y1)
}

fn stroke_pad_for_segment(stroke: &StyleOverride<Stroke>) -> (f64, f64, bool) {
    match stroke {
        StyleOverride::Disabled => (0.0, 0.0, false),
        StyleOverride::Inherited => (0.0, 0.75, true),
        StyleOverride::Set(s) if s.is_invisible() => (0.0, 0.0, false),
        StyleOverride::Set(s) => {
            let half = s.get_width() * 0.5;
            let axial = match s.get_cap() {
                LineCap::Butt => 0.0,
                LineCap::Round | LineCap::Square => half,
            };
            (axial, half, true)
        }
    }
}

fn path_ink_bounds(
    path: &Path2D,
    fill: &StyleOverride<Paint>,
    stroke: &StyleOverride<Stroke>,
    effects: &[PathEffect],
) -> Option<(f64, f64, f64, f64)> {
    let base = path.bounds()?;
    let has_fill = match fill {
        StyleOverride::Disabled => false,
        StyleOverride::Set(p) => !p.is_fully_transparent(),
        StyleOverride::Inherited => path.has_closed_contour(),
    };
    let (stroke_pad, has_stroke) = match stroke {
        StyleOverride::Disabled => (0.0, false),
        StyleOverride::Set(s) if s.is_invisible() => (0.0, false),
        StyleOverride::Set(s) => (s.get_width() * 0.5, true),
        StyleOverride::Inherited => (0.75, !path.has_closed_contour()),
    };
    apply_path_effects_bounds(base, stroke_pad, has_fill || has_stroke, effects)
}

fn apply_path_effects_bounds(
    base: (f64, f64, f64, f64),
    base_stroke_half: f64,
    has_base_ink: bool,
    effects: &[PathEffect],
) -> Option<(f64, f64, f64, f64)> {
    let expand = |b: (f64, f64, f64, f64), pad: f64, off: (f64, f64)| {
        (
            b.0 - pad + off.0,
            b.1 - pad + off.1,
            b.2 + pad + off.0,
            b.3 + pad + off.1,
        )
    };
    if effects.is_empty() {
        return has_base_ink.then_some(expand(base, base_stroke_half, (0.0, 0.0)));
    }
    let mut acc = None;
    for fx in effects {
        let pass = match fx {
            PathEffect::Normal => {
                has_base_ink.then_some(expand(base, base_stroke_half, (0.0, 0.0)))
            }
            PathEffect::Shadow { color, offset } => (has_base_ink && color.get_alpha() > 0.0)
                .then_some(expand(base, base_stroke_half, *offset)),
            PathEffect::Stroke { stroke, offset } => {
                (!stroke.is_invisible()).then_some(expand(base, stroke.get_width() * 0.5, *offset))
            }
            PathEffect::Paint {
                fill,
                stroke,
                offset,
            } => {
                let hf = fill.as_ref().is_some_and(|p| !p.is_fully_transparent());
                let hs = stroke.as_ref().is_some_and(|s| !s.is_invisible());
                let pad = if hs {
                    stroke.as_ref().map_or(0.0, |s| s.get_width() * 0.5)
                } else {
                    0.0
                };
                (hf || hs).then_some(expand(base, pad, *offset))
            }
        };
        acc = union_opt(acc, pass);
    }
    acc
}

#[allow(
    clippy::ref_option,
    reason = "matches borrowed Option<Vec<f64>> fields in ElementKind pattern match"
)]
fn opt_vec_eq(a: &Option<Vec<f64>>, b: &Option<Vec<f64>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|(p, q)| canon_bits(*p) == canon_bits(*q))
        }
        _ => false,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "structural equality across all ElementKind variants"
)]
fn kind_eq(a: &ElementKind, b: &ElementKind) -> bool {
    match (a, b) {
        (ElementKind::Bracket { spec: a }, ElementKind::Bracket { spec: b }) => a == b,
        (ElementKind::Connector { spec: a }, ElementKind::Connector { spec: b }) => a == b,
        (ElementKind::Guide { guide: a }, ElementKind::Guide { guide: b }) => a == b,
        (ElementKind::Point { x: x1, y: y1 }, ElementKind::Point { x: x2, y: y2 }) => {
            opt_vec_eq(x1, x2) && opt_vec_eq(y1, y2)
        }
        (
            ElementKind::Line {
                x: x1,
                y: y1,
                connection: c1,
            },
            ElementKind::Line {
                x: x2,
                y: y2,
                connection: c2,
            },
        ) => opt_vec_eq(x1, x2) && opt_vec_eq(y1, y2) && c1 == c2,
        (
            ElementKind::Segment {
                x0: a1,
                y0: b1,
                x1: c1,
                y1: d1,
            },
            ElementKind::Segment {
                x0: a2,
                y0: b2,
                x1: c2,
                y1: d2,
            },
        ) => opt_vec_eq(a1, a2) && opt_vec_eq(b1, b2) && opt_vec_eq(c1, c2) && opt_vec_eq(d1, d2),
        (ElementKind::Path { path: p1 }, ElementKind::Path { path: p2 }) => p1 == p2,
        (
            ElementKind::Arc {
                cx: a1,
                cy: b1,
                radius: r1,
                start: s1,
                end: e1,
                is_sweep: sw1,
                unit: u1,
            },
            ElementKind::Arc {
                cx: a2,
                cy: b2,
                radius: r2,
                start: s2,
                end: e2,
                is_sweep: sw2,
                unit: u2,
            },
        ) => {
            opt_vec_eq(a1, a2)
                && opt_vec_eq(b1, b2)
                && opt_vec_eq(r1, r2)
                && opt_vec_eq(s1, s2)
                && opt_vec_eq(e1, e2)
                && sw1 == sw2
                && u1 == u2
        }
        (
            ElementKind::Curve {
                x0: a1,
                y0: b1,
                x1: c1,
                y1: d1,
                shape: s1,
            },
            ElementKind::Curve {
                x0: a2,
                y0: b2,
                x1: c2,
                y1: d2,
                shape: s2,
            },
        ) => {
            opt_vec_eq(a1, a2)
                && opt_vec_eq(b1, b2)
                && opt_vec_eq(c1, c2)
                && opt_vec_eq(d1, d2)
                && s1 == s2
        }
        (
            ElementKind::Rect {
                x: x1,
                y: y1,
                width: w1,
                height: h1,
            },
            ElementKind::Rect {
                x: x2,
                y: y2,
                width: w2,
                height: h2,
            },
        ) => {
            canon_bits(*x1) == canon_bits(*x2)
                && canon_bits(*y1) == canon_bits(*y2)
                && canon_bits(*w1) == canon_bits(*w2)
                && canon_bits(*h1) == canon_bits(*h2)
        }
        (ElementKind::Rects, ElementKind::Rects) => true,
        (ElementKind::Polygon { geometry: g1 }, ElementKind::Polygon { geometry: g2 })
        | (ElementKind::Geometry { geometry: g1 }, ElementKind::Geometry { geometry: g2 }) => {
            g1 == g2
        }
        (
            ElementKind::Ribbon {
                x: x1,
                lower: l1,
                upper: u1,
            },
            ElementKind::Ribbon {
                x: x2,
                lower: l2,
                upper: u2,
            },
        ) => opt_vec_eq(x1, x2) && opt_vec_eq(l1, l2) && opt_vec_eq(u1, u2),
        (ElementKind::Crossbar { spec: a }, ElementKind::Crossbar { spec: b }) => a == b,
        (
            ElementKind::PathText { text: a, guide: g },
            ElementKind::PathText { text: b, guide: h },
        ) => a == b && g == h,
        (
            ElementKind::Text {
                text: t1,
                position: p1,
                panel_tag: a,
            },
            ElementKind::Text {
                text: t2,
                position: p2,
                panel_tag: b,
            },
        ) => t1 == t2 && p1 == p2 && a == b,
        (
            ElementKind::ImageAsset {
                asset: a1,
                width: w1,
                height: h1,
                rendering: r1,
            },
            ElementKind::ImageAsset {
                asset: a2,
                width: w2,
                height: h2,
                rendering: r2,
            },
        ) => {
            a1.same_asset(a2)
                && w1.map(canon_bits) == w2.map(canon_bits)
                && h1.map(canon_bits) == h2.map(canon_bits)
                && r1 == r2
        }
        (ElementKind::PixelImage { pixels: p1 }, ElementKind::PixelImage { pixels: p2 }) => {
            p1.content_eq(p2)
        }
        (ElementKind::Group { children: c1 }, ElementKind::Group { children: c2 }) => {
            c1.len() == c2.len() && c1.iter().zip(c2).all(|(x, y)| x.content_eq(y))
        }
        (
            ElementKind::Custom {
                scope: s1,
                callback: c1,
            },
            ElementKind::Custom {
                scope: s2,
                callback: c2,
            },
        ) => s1 == s2 && c1.ptr_eq(c2),
        (
            ElementKind::Markers {
                x: x1,
                y: y1,
                source_rows: sr1,
                symbol: s1,
            },
            ElementKind::Markers {
                x: x2,
                y: y2,
                source_rows: sr2,
                symbol: s2,
            },
        ) => {
            axis_values_eq(x1, x2)
                && axis_values_eq(y1, y2)
                && sr1.as_ref().map(SourceRows::as_slice) == sr2.as_ref().map(SourceRows::as_slice)
                && s1.content_eq(s2)
        }
        (ElementKind::Frozen { fragment: f1 }, ElementKind::Frozen { fragment: f2 }) => {
            f1.content_eq(f2)
        }
        _ => false,
    }
}

fn axis_values_eq(a: &AxisValues, b: &AxisValues) -> bool {
    match (a, b) {
        (AxisValues::Numeric(x), AxisValues::Numeric(y)) => {
            x.name() == y.name()
                && x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|(l, r)| l.map(canon_bits) == r.map(canon_bits))
        }
        (AxisValues::Category(x), AxisValues::Category(y)) => {
            x.name() == y.name()
                && x.len() == y.len()
                && (0..x.len()).all(|i| x.key_at(i) == y.key_at(i))
        }
        (AxisValues::Keys(x), AxisValues::Keys(y)) => {
            x.name() == y.name() && x.len() == y.len() && x.iter().eq(y.iter())
        }
        (AxisValues::Date(x), AxisValues::Date(y)) => {
            x.name() == y.name() && x.len() == y.len() && x.iter().eq(y.iter())
        }
        (AxisValues::Instant(x), AxisValues::Instant(y)) => {
            x.name() == y.name() && x.len() == y.len() && x.iter().eq(y.iter())
        }
        (AxisValues::Duration(x), AxisValues::Duration(y)) => {
            x.name() == y.name()
                && x.unit() == y.unit()
                && x.len() == y.len()
                && x.iter().eq(y.iter())
        }
        _ => false,
    }
}

/// Coordinate data represented by the bindings of one authored layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoordinateBinding {
    Separate,
    Geometry,
}

/// Authored layer holding ordered [`Element`] declarations plus independent
/// columnar bindings (`x`, `y`, `hue`, `group`, `source_rows`, `endpoints`,
/// `lower`, `upper`, `text`, `arc_stop`/`arc_sweep`, aesthetic channels) (`01`).
#[derive(Debug, Clone)]
pub(crate) struct AuthoredLayer {
    /// The layer's actual coordinate bindings form one compound Geometry role.
    pub(crate) coordinate_binding: CoordinateBinding,
    // Regional factories exchange the bound columns at acquisition. Interpolation
    // parameters still refer to the original logical predictor and response.
    pub(crate) axis_order: crate::builder::AxisOrder,
    pub(crate) stat: Option<crate::stats::Stat>,
    // Present only on a transient projection. Retains the actual output
    // domain for picking and translates edits to representative input rows.
    pub(crate) mapped_result: Option<crate::stats::results::MappedDomain>,
    pub(crate) paint_columns:
        std::collections::HashMap<crate::elements::AestheticProperty, Vec<Option<AxisValues>>>,
    pub(crate) weights: Option<crate::stats::FitWeights>,
    pub(crate) sampling_units: Option<CategoryValues>,
    pub(crate) compare_key: Option<AxisValues>,
    pub(crate) id: InstanceId,
    pub(crate) name: Option<String>,
    pub(crate) elements: Vec<Element>,
    pub(crate) x: Option<AxisValues>,
    pub(crate) y: Option<AxisValues>,
    /// Pre-conversion source coordinates and unit converters for `Element::line(connection=...)`.
    pub(crate) connection_sources: [Option<(NumericValues, crate::units::Converter)>; 2],
    pub(crate) hue: Option<CategoryValues>,
    pub(crate) group: Option<CategoryValues>,
    pub(crate) source_rows: Option<SourceRows>,
    pub(crate) x0: Option<AxisValues>,
    pub(crate) y0: Option<AxisValues>,
    pub(crate) x1: Option<AxisValues>,
    pub(crate) y1: Option<AxisValues>,
    pub(crate) lower: Option<NumericValues>,
    pub(crate) middle: Option<NumericValues>,
    pub(crate) upper: Option<NumericValues>,
    pub(crate) notch_lower: Option<NumericValues>,
    pub(crate) notch_upper: Option<NumericValues>,
    pub(crate) body_width: Option<crate::plots::MarkWidth>,
    pub(crate) position: Option<crate::plots::Positions>,
    pub(crate) text: Option<CategoryValues>,
    pub(crate) arc_radius: Option<NumericValues>,
    pub(crate) arc_start: Option<NumericValues>,
    pub(crate) arc_end: Option<NumericValues>,
    pub(crate) arc_is_sweep: bool,
    pub(crate) arc_unit: AngleUnit,
    pub(crate) point_color: Option<ColorChannel>,
    pub(crate) continuous_color_scale: Option<ContinuousColorScale>,
    pub(crate) categorical_color_scale: Option<crate::theme::CategoricalColorScale>,
    pub(crate) point_size: Option<(NumericValues, SizeScale)>,
    pub(crate) line_width: Option<(NumericValues, WidthScale)>,
    pub(crate) clip: DataClip,
    pub(crate) coordinate_refs: super::measurements::LayerReferences,
    pub(crate) x_axis: Option<AxisRef>,
    pub(crate) y_axis: Option<AxisRef>,
    pub(crate) transform: Option<Transform2D>,
    pub(crate) visible: bool,
    pub(crate) facet_target: Option<crate::elements::ViewTarget>,
    pub(crate) split: Option<CategoryValues>,
    pub(crate) split_col: Option<CategoryValues>,
    /// Original input slots retained when a source facet was installed.
    pub(crate) overlay_row_mask: Option<crate::elements::overlay::RetainedRows>,
    pub(crate) domain_use: crate::elements::DomainUse,
    pub(crate) layer_key: crate::elements::LayerKey,
    pub(crate) from_read_element: bool,
    pub(crate) binding_revisions: std::collections::HashMap<crate::data::DataRole, InstanceId>,
}

impl AuthoredLayer {
    pub(crate) fn matches_destination(
        &self,
        source: &crate::builder::PlotDescription,
        facet: Option<&crate::layout::FacetCell>,
        panel: &crate::layout::PanelPath,
    ) -> bool {
        self.facet_target.as_ref().is_none_or(|target| {
            if self.panel_annotation().is_some() {
                target.matches_annotation(source, facet)
            } else {
                target.matches_panel(facet, panel)
            }
        })
    }

    pub(crate) fn validate_panel_placement(&self) -> Result<()> {
        self.validate_mappings(true)?;
        if self.elements.iter().any(|el| {
            el.get_connector()
                .is_some_and(|spec| spec.resolved.is_none())
        }) {
            return Err(Error::Data(
                "layout connectors require Placement::connector or add_connector".into(),
            ));
        }
        if let [element] = self.elements.as_slice() {
            element.validate_guide_placement()?;
        }
        if let Some(element) = self.panel_annotation() {
            if element.at.is_some()
                || element.anchor.is_some()
                || element.transform.is_some()
                || self.transform.is_some()
            {
                return Err(Error::Data(
                    "panel annotation already has a TextPosition; at, anchor and transform conflict with it. Use offset for a CSS shift or TextLayout for a text anchor".into(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn panel_annotation(&self) -> Option<&Element> {
        match self.elements.as_slice() {
            [element] if element.get_at().is_some() => Some(element),
            _ => None,
        }
    }

    pub(crate) fn try_snapshot(&self) -> Result<Self> {
        let mut elements = Vec::new();
        crate::layout::fit::reserve(
            &mut elements,
            self.elements.len(),
            "authored layer snapshot",
        )?;
        for element in &self.elements {
            crate::operation::check()?;
            elements.push(element.try_snapshot()?);
        }
        Ok(Self {
            name: self.name.clone(),
            elements,
            facet_target: self.facet_target.clone(),
            split: self.split.clone(),
            split_col: self.split_col.clone(),
            from_read_element: self.from_read_element,
            ..self.closed_bindings()
        })
    }

    pub(crate) fn has_connected_line(&self) -> bool {
        fn walk(elements: &[Element]) -> bool {
            elements.iter().any(|el| match &el.kind {
                ElementKind::Line { connection, .. } => connection.is_some(),
                ElementKind::Group { children } => walk(children),
                _ => false,
            })
        }
        walk(&self.elements)
    }

    pub(crate) fn new(elements: Vec<Element>) -> Self {
        let mut layer = Self {
            coordinate_binding: CoordinateBinding::Separate,
            axis_order: crate::builder::AxisOrder::Direct,
            stat: None,
            mapped_result: None,
            paint_columns: std::collections::HashMap::new(),
            weights: None,
            sampling_units: None,
            compare_key: None,
            id: InstanceId::new(),
            name: None,
            elements,
            x: None,
            y: None,
            connection_sources: [None, None],
            hue: None,
            group: None,
            source_rows: None,
            x0: None,
            y0: None,
            x1: None,
            y1: None,
            lower: None,
            middle: None,
            upper: None,
            notch_lower: None,
            notch_upper: None,
            body_width: None,
            position: None,
            text: None,
            arc_radius: None,
            arc_start: None,
            arc_end: None,
            arc_is_sweep: false,
            arc_unit: AngleUnit::Degree,
            point_color: None,
            continuous_color_scale: None,
            categorical_color_scale: None,
            point_size: None,
            line_width: None,
            clip: DataClip::Panel,
            coordinate_refs: super::measurements::LayerReferences::default(),
            x_axis: None,
            y_axis: None,
            transform: None,
            visible: true,
            facet_target: None,
            split: None,
            split_col: None,
            overlay_row_mask: None,
            domain_use: crate::elements::DomainUse::Include,
            layer_key: crate::elements::LayerKey::Auto,
            from_read_element: false,
            binding_revisions: std::collections::HashMap::new(),
        };
        layer.bind_geometry();
        layer
    }

    fn bind_geometry(&mut self) {
        let layer = self;
        // Bind to the standard axis columns once. This is also the route for
        // Plot::add, panel placement and a detached element snapshot.
        if let [el] = layer.elements.as_mut_slice() {
            if let ElementKind::Geometry { geometry } = &el.kind {
                match geometry {
                    Geometry2D::Points(cols) => {
                        let [x, y] = cols.as_ref().clone();
                        layer.x = Some(x);
                        layer.y = Some(y);
                        el.kind = Element::point().kind;
                        layer.coordinate_binding = CoordinateBinding::Geometry;
                    }
                    Geometry2D::Segments(cols) | Geometry2D::Rects(cols) => {
                        let [x0, b, c, y1] = cols.as_ref().clone();
                        let rects = matches!(geometry, Geometry2D::Rects(_));
                        let (y0, x1) = if rects { (c, b) } else { (b, c) };
                        layer.x0 = Some(x0);
                        layer.y0 = Some(y0);
                        layer.x1 = Some(x1);
                        layer.y1 = Some(y1);
                        el.kind = if rects {
                            ElementKind::Rects
                        } else {
                            Element::segment_template().kind
                        };
                        layer.coordinate_binding = CoordinateBinding::Geometry;
                    }
                    _ => {}
                }
            }
        }
    }

    pub(crate) fn bound_geometry(&self) -> Option<Geometry2D> {
        if self.coordinate_binding != CoordinateBinding::Geometry {
            return None;
        }
        let [el] = self.elements.as_slice() else {
            return None;
        };
        match &el.kind {
            ElementKind::Point { x: None, y: None } => Some(Geometry2D::Points(Box::new([
                self.x.clone()?,
                self.y.clone()?,
            ]))),
            ElementKind::Segment { x0: None, .. } | ElementKind::Rects => {
                let [x0, y0, x1, y1] = self.endpoint_columns()?.map(Clone::clone);
                Some(if matches!(el.kind, ElementKind::Rects) {
                    Geometry2D::Rects(Box::new([x0, x1, y0, y1]))
                } else {
                    Geometry2D::Segments(Box::new([x0, y0, x1, y1]))
                })
            }
            _ => None,
        }
    }

    /// A leaf snapshot carries the layer's inputs and defaults, not the
    /// sibling tree or its attachment. Even a cold read must not clone it.
    pub(crate) fn closed_bindings(&self) -> Self {
        Self {
            coordinate_binding: self.coordinate_binding,
            axis_order: self.axis_order,
            stat: self.stat.clone(),
            mapped_result: self.mapped_result.clone(),
            paint_columns: self.paint_columns.clone(),
            weights: self.weights.clone(),
            sampling_units: self.sampling_units.clone(),
            compare_key: self.compare_key.clone(),
            id: self.id.clone(),
            name: None,
            elements: Vec::new(),
            x: self.x.clone(),
            y: self.y.clone(),
            connection_sources: self.connection_sources.clone(),
            hue: self.hue.clone(),
            group: self.group.clone(),
            source_rows: self.source_rows.clone(),
            x0: self.x0.clone(),
            y0: self.y0.clone(),
            x1: self.x1.clone(),
            y1: self.y1.clone(),
            lower: self.lower.clone(),
            middle: self.middle.clone(),
            upper: self.upper.clone(),
            notch_lower: self.notch_lower.clone(),
            notch_upper: self.notch_upper.clone(),
            body_width: self.body_width.clone(),
            position: self.position.clone(),
            text: self.text.clone(),
            arc_radius: self.arc_radius.clone(),
            arc_start: self.arc_start.clone(),
            arc_end: self.arc_end.clone(),
            arc_is_sweep: self.arc_is_sweep,
            arc_unit: self.arc_unit,
            point_color: self.point_color.clone(),
            continuous_color_scale: self.continuous_color_scale.clone(),
            categorical_color_scale: self.categorical_color_scale.clone(),
            point_size: self.point_size.clone(),
            line_width: self.line_width.clone(),
            clip: self.clip.clone(),
            coordinate_refs: self.coordinate_refs.clone(),
            x_axis: self.x_axis.clone(),
            y_axis: self.y_axis.clone(),
            transform: self.transform.clone(),
            visible: self.visible,
            facet_target: None,
            split: None,
            split_col: None,
            overlay_row_mask: self.overlay_row_mask.clone(),
            domain_use: self.domain_use,
            layer_key: self.layer_key.clone(),
            from_read_element: true,
            binding_revisions: self.binding_revisions.clone(),
        }
    }

    pub(crate) fn bump_role(&mut self, role: crate::data::DataRole) {
        self.binding_revisions.insert(role, InstanceId::new());
        self.refresh_stat();
    }

    /// Facet routing changes the bound roles without replacing observation columns.
    pub(crate) fn refresh_stat(&mut self) {
        if let Some(stat) = self.stat.take() {
            self.stat = Some(stat.bound_to(self));
        }
    }

    pub(crate) fn refresh_identity(&mut self, mut record: impl FnMut(InstanceId, InstanceId)) {
        let old = self.id.clone();
        self.refresh_mapping_owner();
        record(old, self.id.clone());
        for el in &mut self.elements {
            el.refresh_identity(&mut record);
        }
    }

    pub(crate) fn has_custom_callback(&self) -> bool {
        let non_portable_channel = match &self.point_color {
            Some(crate::scales::ColorChannel::Components { scale, .. }) => !scale.is_portable(),
            _ => false,
        };
        let non_portable_scale = self
            .continuous_color_scale
            .as_ref()
            .is_some_and(|s| !s.is_portable());
        self.stat
            .as_ref()
            .is_some_and(crate::stats::Stat::is_function)
            || self.elements.iter().any(Element::has_custom_callback)
            || non_portable_channel
            || non_portable_scale
    }

    pub(crate) fn row_mask(&self, cell: Option<&crate::layout::FacetCell>) -> Option<Vec<bool>> {
        let mut mask = cell.and_then(|cell| {
            super::overlay::split_mask_for_cols(self.split.as_ref(), self.split_col.as_ref(), cell)
        });
        if let Some(previous) = &self.overlay_row_mask {
            if let Some(rows) = &mut mask {
                for (i, keep) in rows.iter_mut().enumerate() {
                    *keep &= previous.get(i) == Some(&true);
                }
            } else {
                return Some(previous.to_vec());
            }
        }
        mask
    }

    /// True when this layer carries genuine columnar or host bindings (distinct
    /// from inline-coordinate record counts on standalone bare elements).
    pub(crate) fn has_column_bindings(&self) -> bool {
        self.weights.is_some()
            || self.sampling_units.is_some()
            || self.compare_key.is_some()
            || self.x.is_some()
            || self.y.is_some()
            || self.x0.is_some()
            || self.y0.is_some()
            || self.x1.is_some()
            || self.y1.is_some()
            || self.lower.is_some()
            || self.middle.is_some()
            || self.upper.is_some()
            || self.notch_lower.is_some()
            || self.notch_upper.is_some()
            || self.body_width.is_some()
            || self.position.is_some()
            || self.hue.is_some()
            || self.group.is_some()
            || self.source_rows.is_some()
            || self.text.is_some()
            || self.split.is_some()
            || self.split_col.is_some()
            || self.overlay_row_mask.is_some()
            || self.arc_radius.is_some()
            || self.arc_start.is_some()
            || self.arc_end.is_some()
            || self.point_size.is_some()
            || self.line_width.is_some()
            || self
                .point_color
                .as_ref()
                .is_some_and(|c| !matches!(c, ColorChannel::Fixed(_)))
            || self.x_axis.is_some()
            || self.y_axis.is_some()
            || self.facet_target.is_some()
    }

    pub(crate) fn row_count(&self) -> Option<usize> {
        self.x
            .as_ref()
            .map(AxisValues::len)
            .or_else(|| self.y.as_ref().map(AxisValues::len))
            .or_else(|| self.x0.as_ref().map(AxisValues::len))
            .or_else(|| self.y0.as_ref().map(AxisValues::len))
            .or_else(|| self.x1.as_ref().map(AxisValues::len))
            .or_else(|| self.y1.as_ref().map(AxisValues::len))
            .or_else(|| self.lower.as_ref().map(NumericValues::len))
            .or_else(|| self.middle.as_ref().map(NumericValues::len))
            .or_else(|| self.upper.as_ref().map(NumericValues::len))
            .or_else(|| self.notch_lower.as_ref().map(NumericValues::len))
            .or_else(|| self.notch_upper.as_ref().map(NumericValues::len))
            .or_else(|| self.hue.as_ref().map(CategoryValues::len))
            .or_else(|| self.group.as_ref().map(CategoryValues::len))
            .or_else(|| self.weights.as_ref().map(crate::stats::FitWeights::len))
            .or_else(|| self.sampling_units.as_ref().map(CategoryValues::len))
            .or_else(|| self.compare_key.as_ref().map(AxisValues::len))
            .or_else(|| self.text.as_ref().map(CategoryValues::len))
            .or_else(|| self.split.as_ref().map(CategoryValues::len))
            .or_else(|| self.split_col.as_ref().map(CategoryValues::len))
            .or_else(|| self.arc_radius.as_ref().map(NumericValues::len))
            .or_else(|| self.arc_start.as_ref().map(NumericValues::len))
            .or_else(|| self.arc_end.as_ref().map(NumericValues::len))
            .or_else(|| self.point_size.as_ref().map(|(v, _)| v.len()))
            .or_else(|| self.line_width.as_ref().map(|(v, _)| v.len()))
            .or_else(|| {
                self.point_color.as_ref().and_then(|c| match c {
                    ColorChannel::Numeric { values, .. } => Some(values.len()),
                    ColorChannel::Categorical(cv) => Some(cv.len()),
                    ColorChannel::Literal(cols) => Some(cols.len()),
                    ColorChannel::Components { values, .. } => {
                        values.first().map(NumericValues::len)
                    }
                    ColorChannel::Fixed(_) => None,
                })
            })
            .or_else(|| self.single_markers().map(|(x, _, _)| x.len()))
            .or_else(|| {
                let mut leaves = super::ops::authored_declarations(&self.elements)
                    .filter(|el| !matches!(el.kind, ElementKind::Group { .. }));
                let el = leaves.next()?;
                if leaves.next().is_some() || !super::ops::record::leaf(el) {
                    return None;
                }
                super::ops::record::count(el, Some(self))
            })
    }

    pub(crate) fn markers_at_path(
        &self,
        path: &[usize],
    ) -> Option<(&AxisValues, &AxisValues, Option<&SourceRows>)> {
        let (&first, rest) = path.split_first()?;
        let mut current = self.elements.get(first)?;
        for &idx in rest {
            match &current.kind {
                ElementKind::Group { children } => current = children.get(idx)?,
                _ => return None,
            }
        }
        match &current.kind {
            ElementKind::Markers {
                x, y, source_rows, ..
            } => Some((x, y, source_rows.as_ref())),
            _ => None,
        }
    }

    pub(crate) fn single_markers(&self) -> Option<(&AxisValues, &AxisValues, Option<&SourceRows>)> {
        let mut markers = super::ops::authored_declarations(&self.elements).filter_map(|el| {
            if let ElementKind::Markers {
                x, y, source_rows, ..
            } = &el.kind
            {
                Some((x, y, source_rows.as_ref()))
            } else {
                None
            }
        });
        let first = markers.next()?;
        markers.next().is_none().then_some(first)
    }

    // LayerXY borrows the bindings, not their ordinary range contribution.
    // A sibling that actually draws from the same column still trains it.
    pub(crate) fn training_coordinate(&self, horizontal: bool) -> Option<&AxisValues> {
        let column = if horizontal {
            self.x.as_ref()
        } else {
            self.y.as_ref()
        }?;
        let mut guide = false;
        if self.text.is_none() {
            let mut only_horizontal_crossbar = false;
            for el in super::ops::authored_declarations(&self.elements) {
                match &el.kind {
                    ElementKind::Point { x: None, .. }
                    | ElementKind::Line { x: None, .. }
                    | ElementKind::Arc { cx: None, .. }
                    | ElementKind::Custom { .. } => {
                        return Some(column);
                    }
                    ElementKind::Ribbon { x: None, .. } if horizontal => {
                        return Some(column);
                    }
                    ElementKind::Crossbar { spec } if !spec.has_inline_data() => {
                        if spec.orientation == crate::coordinates::Orientation::Vertical {
                            if horizontal {
                                return Some(column);
                            }
                        } else if horizontal {
                            only_horizontal_crossbar = true;
                        }
                    }
                    kind => guide |= kind.layer_xy_guide(),
                }
            }
            if horizontal && only_horizontal_crossbar {
                return None;
            }
        }
        (!guide).then_some(column)
    }

    /// Visit every eligible `AxisValues` source (layer columns, markers and LayerXY,
    /// recursively descending into `ElementKind::Group`) mapped in scientific data space onto
    /// `target_axis`.
    ///
    /// Passes `include_bounds = true` when both layer `domain_use` and element/ancestor
    /// `range_effect` include the axis in automatic domain training.
    pub(crate) fn visit_axis_values<'a>(
        &'a self,
        horizontal: bool,
        target_axis: &AxisRef,
        mut visit: impl FnMut(&'a AxisValues, bool) -> Result<()>,
    ) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        let layer_includes = if horizontal {
            self.domain_use.includes_x()
        } else {
            self.domain_use.includes_y()
        };
        if self.binding_frame()?[usize::from(!horizontal)].matches(target_axis) {
            let cols = if horizontal {
                [
                    self.training_coordinate(true),
                    self.x0.as_ref(),
                    self.x1.as_ref(),
                ]
            } else {
                [
                    self.training_coordinate(false),
                    self.y0.as_ref(),
                    self.y1.as_ref(),
                ]
            };
            for col in cols.into_iter().flatten() {
                visit(col, layer_includes)?;
            }
        }
        self.visit_axis_leaves(
            horizontal,
            Some(target_axis),
            layer_includes,
            |el, include| {
                match &el.kind {
                    ElementKind::Markers { x, y, .. } => {
                        visit(if horizontal { x } else { y }, include)?;
                    }
                    ElementKind::Crossbar { spec } => {
                        let pos_axis = horizontal
                            == (spec.orientation == crate::coordinates::Orientation::Vertical);
                        if pos_axis {
                            if let Some(x) = &spec.x {
                                visit(x, include)?;
                            } else if !horizontal {
                                if let Some(x) = &self.x {
                                    visit(x, include)?;
                                }
                            }
                        }
                    }
                    // Check temporal bindings without extending that axis's time window.
                    kind if kind.layer_xy_guide() => {
                        if let Some(col) = if horizontal { &self.x } else { &self.y } {
                            visit(col, false)?;
                        }
                    }
                    _ => {}
                }
                Ok(())
            },
        )
    }

    /// Route each visible leaf once in its inherited frame. An excluded group
    /// still contributes binding types, but never extends the numeric range.
    fn visit_axis_leaves<'a>(
        &'a self,
        horizontal: bool,
        target: Option<&AxisRef>,
        include: bool,
        mut visit: impl FnMut(&'a Element, bool) -> Result<()>,
    ) -> Result<()> {
        let side = usize::from(!horizontal);
        super::ops::visit_authored(
            &self.elements,
            (self.space(), include, false),
            |el, (parent, include, local)| {
                if el.visible == Some(false) {
                    return Ok(None);
                }
                let include = include && el.range_effect != Some(GuideRangeEffect::Exclude);
                let tf = el
                    .transform
                    .as_ref()
                    .map_or(parent, |tf| super::measurements::frame(tf, self.base()));
                if matches!(el.kind, ElementKind::Group { .. }) {
                    return Ok(Some((tf, include, local || el.at.is_some())));
                }
                if local && el.transform.is_none() {
                    return Ok(None);
                }
                if tf[side] != super::measurements::Space::Device
                    && target.is_none_or(|t| tf[side].matches(t))
                {
                    visit(el, include)?;
                }
                Ok(None)
            },
        )
    }

    pub(crate) fn endpoint_columns(&self) -> Option<[&AxisValues; 4]> {
        Some([
            self.x0.as_ref()?,
            self.y0.as_ref()?,
            self.x1.as_ref()?,
            self.y1.as_ref()?,
        ])
    }

    /// Validate that all bound columns on this authored layer share a consistent row count
    /// and that paired geometry groups (`endpoints`, `arc_*`, `split_col`) are complete.
    pub(crate) fn validate_alignment(&self) -> Result<()> {
        self.validate_binding_sets()?;
        self.validate_column_lengths()
    }

    fn validate_binding_sets(&self) -> Result<()> {
        if self.coordinate_binding == CoordinateBinding::Geometry {
            let geometry = self.bound_geometry().ok_or_else(|| {
                Error::Data("geometry requires a single point, segment or rectangle with complete coordinate columns".into())
            })?;
            if self.stat.is_some() || ((self.x.is_some() || self.y.is_some()) && self.x0.is_some())
            {
                return Err(Error::Data(
                    "geometry owns one coordinate set and cannot be recomputed by a Stat".into(),
                ));
            }
            geometry.validate()?;
        }
        for el in super::ops::authored_declarations(&self.elements) {
            match &el.kind {
                ElementKind::Geometry { geometry } if geometry.columns().next().is_some() => {
                    return Err(Error::Data(
                        "columnar Geometry2D must own its layer; attach shapes separately".into(),
                    ))
                }
                ElementKind::Rects if self.coordinate_binding != CoordinateBinding::Geometry => {
                    return Err(Error::Data(
                        "rectangle records require geometry columns".into(),
                    ))
                }
                _ => {}
            }
        }
        let endpoint_count = [
            self.x0.is_some(),
            self.y0.is_some(),
            self.x1.is_some(),
            self.y1.is_some(),
        ]
        .into_iter()
        .filter(|present| *present)
        .count();
        if endpoint_count > 0 && endpoint_count < 4 {
            return Err(Error::Data(
                "layer endpoints require all four columns (x0, y0, x1, y1)".into(),
            ));
        }
        let arc_count = [
            self.arc_radius.is_some(),
            self.arc_start.is_some(),
            self.arc_end.is_some(),
        ]
        .into_iter()
        .filter(|present| *present)
        .count();
        if arc_count > 0 && (arc_count < 3 || self.x.is_none() || self.y.is_none()) {
            return Err(Error::Data(
                "layer arc bindings require x, y, arc_radius, arc_start, and arc_end".into(),
            ));
        }
        if self.notch_lower.is_some() != self.notch_upper.is_some() {
            let missing = if self.notch_lower.is_none() {
                "notch_lower"
            } else {
                "notch_upper"
            };
            return Err(Error::Data(
                format!(
                    "layer notches require both notch_lower and notch_upper (missing role `{missing}`)"
                )
                .into(),
            ));
        }
        if self.split_col.is_some() && self.split.is_none() {
            return Err(Error::Data("split_col requires split".into()));
        }
        Ok(())
    }

    fn validate_column_lengths(&self) -> Result<()> {
        let mut expected: Option<(&'static str, usize)> = None;
        let mut check = |role: &'static str, len: usize| -> Result<()> {
            if let Some((first_role, first_len)) = expected {
                if len != first_len {
                    return Err(Error::Data(
                        format!(
                            "layer column {role:?} has length {len}, expected {first_len} to match {first_role:?}"
                        )
                        .into(),
                    ));
                }
            } else {
                expected = Some((role, len));
            }
            Ok(())
        };
        for el in super::ops::authored_declarations(&self.elements) {
            if let ElementKind::Geometry {
                geometry: geometry @ (Geometry2D::Paths(_) | Geometry2D::Polygons(_)),
            } = &el.kind
            {
                geometry.validate()?;
                check("geometry", geometry.len())?;
            }
        }
        let lengths = [
            ("x", self.x.as_ref().map(AxisValues::len)),
            ("y", self.y.as_ref().map(AxisValues::len)),
            ("hue", self.hue.as_ref().map(CategoryValues::len)),
            ("group", self.group.as_ref().map(CategoryValues::len)),
            (
                "weights",
                self.weights.as_ref().map(crate::stats::FitWeights::len),
            ),
            (
                "sampling_units",
                self.sampling_units.as_ref().map(CategoryValues::len),
            ),
            (
                "compare_key",
                self.compare_key.as_ref().map(AxisValues::len),
            ),
            (
                "source_rows",
                self.source_rows.as_ref().map(SourceRows::len),
            ),
            ("x0", self.x0.as_ref().map(AxisValues::len)),
            ("y0", self.y0.as_ref().map(AxisValues::len)),
            ("x1", self.x1.as_ref().map(AxisValues::len)),
            ("y1", self.y1.as_ref().map(AxisValues::len)),
            ("lower", self.lower.as_ref().map(NumericValues::len)),
            ("middle", self.middle.as_ref().map(NumericValues::len)),
            ("upper", self.upper.as_ref().map(NumericValues::len)),
            (
                "notch_lower",
                self.notch_lower.as_ref().map(NumericValues::len),
            ),
            (
                "notch_upper",
                self.notch_upper.as_ref().map(NumericValues::len),
            ),
            ("text", self.text.as_ref().map(CategoryValues::len)),
            (
                "arc_radius",
                self.arc_radius.as_ref().map(NumericValues::len),
            ),
            ("arc_start", self.arc_start.as_ref().map(NumericValues::len)),
            ("arc_end", self.arc_end.as_ref().map(NumericValues::len)),
            ("point_size", self.point_size.as_ref().map(|(v, _)| v.len())),
            ("line_width", self.line_width.as_ref().map(|(v, _)| v.len())),
            ("split", self.split.as_ref().map(CategoryValues::len)),
            (
                "source facet",
                self.overlay_row_mask.as_ref().map(|m| m.len()),
            ),
            (
                "split_col",
                self.split_col.as_ref().map(CategoryValues::len),
            ),
        ];
        for (role, len) in lengths {
            if let Some(len) = len {
                check(role, len)?;
            }
        }
        if let Some(ch) = &self.point_color {
            match ch {
                ColorChannel::Fixed(_) => {}
                ColorChannel::Literal(cols) => check("point_color", cols.len())?,
                ColorChannel::Numeric { values, .. } => check("point_color", values.len())?,
                ColorChannel::Categorical(cv) => check("point_color", cv.len())?,
                ColorChannel::Components { values, .. } => {
                    for col in values {
                        check("point_color", col.len())?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Accumulate finite numeric `(x, y)` data bounds contributed by this layer.
    pub(crate) fn data_bounds(
        &self,
        scales: [Option<&crate::coordinates::AxisScale>; 2],
        x_acc: &mut Option<(f64, f64)>,
        y_acc: &mut Option<(f64, f64)>,
    ) -> Result<()> {
        if !self.visible {
            return Ok(());
        }
        if self.domain_use.includes_x() {
            self.axis_numeric_bounds_for_axis(true, Some(&AxisRef::X), None, scales[0], x_acc)?;
        }
        if self.domain_use.includes_y() {
            self.axis_numeric_bounds_for_axis(false, Some(&AxisRef::Y), None, scales[1], y_acc)?;
        }
        Ok(())
    }

    /// Compute numeric bounds contributed along one axis, optionally filtered to `target_axis`
    /// (honoring both `layer.{x,y}_axis` and per-element `Transform2D::{x,y}_axis`) and `row_mask`.
    #[expect(
        clippy::too_many_lines,
        reason = "axis numeric bounds handle vertical and horizontal interval/crossbar layers"
    )]
    pub(crate) fn axis_numeric_bounds_for_axis(
        &self,
        horizontal: bool,
        target_axis: Option<&AxisRef>,
        row_mask: Option<&[bool]>,
        scale: Option<&crate::coordinates::AxisScale>,
        acc: &mut Option<(f64, f64)>,
    ) -> Result<()> {
        let row_mask = row_mask.or(self.overlay_row_mask.as_deref());
        let owner = self.binding_frame()?[usize::from(!horizontal)];
        if owner != super::measurements::Space::Device
            && target_axis.is_none_or(|t| owner.matches(t))
        {
            let columns = if horizontal {
                [
                    self.training_coordinate(true),
                    self.x0.as_ref(),
                    self.x1.as_ref(),
                ]
            } else {
                [
                    self.training_coordinate(false),
                    self.y0.as_ref(),
                    self.y1.as_ref(),
                ]
            };
            for values in columns
                .into_iter()
                .flatten()
                .filter_map(AxisValues::as_numeric)
            {
                extend_numeric_bounds(values, row_mask, acc);
            }
            let has_horizontal_crossbar =
                super::ops::authored_declarations(&self.elements).any(|el| {
                    matches!(
                        &el.kind,
                        ElementKind::Crossbar { spec }
                            if !spec.has_inline_data()
                                && spec.orientation == crate::coordinates::Orientation::Horizontal
                    )
                });
            let has_vertical_interval = !has_horizontal_crossbar
                || super::ops::authored_declarations(&self.elements).any(|el| {
                    matches!(
                        &el.kind,
                        ElementKind::Ribbon { lower: None, .. } | ElementKind::Crossbar { spec: _ }
                    ) && !matches!(
                        &el.kind,
                        ElementKind::Crossbar { spec }
                            if spec.orientation == crate::coordinates::Orientation::Horizontal
                    )
                });
            if !horizontal && has_vertical_interval {
                for values in [
                    &self.lower,
                    &self.middle,
                    &self.upper,
                    &self.notch_lower,
                    &self.notch_upper,
                ]
                .into_iter()
                .flatten()
                {
                    extend_numeric_bounds(values, row_mask, acc);
                }
            }
            if horizontal && has_horizontal_crossbar {
                for values in [
                    &self.lower,
                    &self.middle,
                    &self.upper,
                    &self.notch_lower,
                    &self.notch_upper,
                ]
                .into_iter()
                .flatten()
                {
                    extend_numeric_bounds(values, row_mask, acc);
                }
            }
            if !horizontal && has_horizontal_crossbar {
                if let Some(x) = self.x.as_ref().and_then(AxisValues::as_numeric) {
                    extend_numeric_bounds(x, row_mask, acc);
                }
            }
        }
        // Inline element coordinates in Data space (unless explicitly excluded, frozen,
        // or a split row mask matches zero rows in this facet cell).
        if let Some(mask) = row_mask {
            if !mask.iter().any(|&b| b) {
                return Ok(());
            }
        }
        self.visit_axis_leaves(horizontal, target_axis, true, |el, include| {
            if include {
                extend_element_bounds(el, horizontal, row_mask, acc)?;
                if let ElementKind::Line {
                    x: None,
                    y: None,
                    connection: Some(template),
                } = &el.kind
                {
                    super::ops::polyline::extend_connection(
                        self,
                        template,
                        horizontal,
                        row_mask,
                        scale,
                        |v| include_bound(acc, v),
                    )?;
                }
            }
            Ok(())
        })
    }
}

fn include_bound(acc: &mut Option<(f64, f64)>, v: f64) {
    if v.is_finite() {
        *acc = Some(acc.map_or((v, v), |(lo, hi)| (lo.min(v), hi.max(v))));
    }
}

fn extend_numeric_bounds(
    values: &NumericValues,
    mask: Option<&[bool]>,
    acc: &mut Option<(f64, f64)>,
) {
    for (idx, opt) in values.iter().enumerate() {
        if mask.is_none_or(|m| m.get(idx).copied().unwrap_or(false)) {
            if let Some(v) = opt {
                include_bound(acc, v);
            }
        }
    }
}

fn extend_record_bounds(
    geometry: &Geometry2D,
    horizontal: bool,
    keep: impl Fn(usize) -> bool,
    acc: &mut Option<(f64, f64)>,
) -> Result<()> {
    for slot in 0..geometry.len() {
        crate::operation::check()?;
        if keep(slot) {
            if let Some((x0, y0, x1, y1)) = geometry.record_path(slot)?.bounds() {
                include_bound(acc, if horizontal { x0 } else { y0 });
                include_bound(acc, if horizontal { x1 } else { y1 });
            }
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "exhaustive per-element-kind inline numeric bounds collection"
)]
fn extend_element_bounds(
    el: &Element,
    horizontal: bool,
    row_mask: Option<&[bool]>,
    acc: &mut Option<(f64, f64)>,
) -> Result<()> {
    let keep = |idx: usize| row_mask.is_none_or(|m| m.get(idx).copied().unwrap_or(false));
    let mut series = |src: &Option<Vec<f64>>| {
        if let Some(values) = src {
            for (idx, &v) in values.iter().enumerate() {
                if keep(idx) {
                    include_bound(acc, v);
                }
            }
        }
    };
    match &el.kind {
        ElementKind::Point { x, y } | ElementKind::Line { x, y, .. } => {
            series(if horizontal { x } else { y });
        }
        ElementKind::Guide { guide } => {
            if el.range_effect.unwrap_or(guide.get_range_effect()) == GuideRangeEffect::Include {
                if let Some((a, b)) = guide.anchors(horizontal) {
                    include_bound(acc, a);
                    include_bound(acc, b);
                }
            }
        }
        ElementKind::Bracket { spec } if keep(0) => {
            if let Some(pair) = &spec.endpoints {
                for pos in pair {
                    if let Some(value) =
                        (if horizontal { pos.get_x() } else { pos.get_y() }).get_numeric_value()
                    {
                        include_bound(acc, value);
                    }
                }
            }
        }
        ElementKind::Segment { x0, y0, x1, y1 } | ElementKind::Curve { x0, y0, x1, y1, .. } => {
            series(if horizontal { x0 } else { y0 });
            series(if horizontal { x1 } else { y1 });
        }
        ElementKind::Arc { cx, cy, radius, .. } => {
            let center = if horizontal { cx } else { cy };
            if let Some(cs) = center {
                for (idx, &c) in cs.iter().enumerate() {
                    if !keep(idx) {
                        continue;
                    }
                    let r = radius
                        .as_ref()
                        .and_then(|rs| rs.get(idx).copied())
                        .filter(|rv| rv.is_finite() && *rv >= 0.0)
                        .unwrap_or(0.0);
                    include_bound(acc, c - r);
                    include_bound(acc, c + r);
                }
            }
        }
        ElementKind::Markers { x, y, .. } => {
            let vals = if horizontal { x } else { y };
            if let Some(num) = vals.as_numeric() {
                extend_numeric_bounds(num, row_mask, acc);
            }
        }
        ElementKind::Ribbon { x, lower, upper } => {
            if horizontal {
                series(x);
            } else {
                series(lower);
                series(upper);
            }
        }
        ElementKind::Crossbar { spec } => {
            let pos_axis =
                horizontal == (spec.orientation == crate::coordinates::Orientation::Vertical);
            if pos_axis {
                if let Some(num) = spec.x.as_ref().and_then(AxisValues::as_numeric) {
                    extend_numeric_bounds(num, row_mask, acc);
                }
            } else {
                for values in [&spec.lower, &spec.middle, &spec.upper]
                    .into_iter()
                    .flatten()
                {
                    extend_numeric_bounds(values, row_mask, acc);
                }
                if spec.notches_enabled {
                    for values in [&spec.notch_lower, &spec.notch_upper].into_iter().flatten() {
                        extend_numeric_bounds(values, row_mask, acc);
                    }
                }
            }
        }
        ElementKind::Geometry { geometry } if geometry.independent() => {
            extend_record_bounds(geometry, horizontal, keep, acc)?;
        }
        kind => {
            let bounds = match kind {
                ElementKind::Path { path } => path.bounds(),
                ElementKind::Polygon { geometry } | ElementKind::Geometry { geometry } => {
                    geometry.to_path2d()?.bounds()
                }
                ElementKind::Rect {
                    x,
                    y,
                    width,
                    height,
                } => Some((*x, *y, x + width, y + height)),
                ElementKind::PixelImage { pixels } => {
                    let (x0, x1, y0, y1) = pixels.resolved_extent();
                    Some((x0, y0, x1, y1))
                }
                _ => None,
            };
            if let Some((x0, y0, x1, y1)) = bounds {
                include_bound(acc, if horizontal { x0 } else { y0 });
                include_bound(acc, if horizontal { x1 } else { y1 });
            }
        }
    }
    Ok(())
}

/// Convenience `From` conversions allowing raw geometry into [`Element`].
impl From<Path2D> for Element {
    fn from(path: Path2D) -> Self {
        Self::path(path)
    }
}
impl From<Polygon> for Element {
    fn from(polygon: Polygon) -> Self {
        Self::polygon(polygon)
    }
}
impl From<MultiPolygon> for Element {
    fn from(polygons: MultiPolygon) -> Self {
        Self::polygon(polygons)
    }
}
impl From<Geometry2D> for Element {
    fn from(geometry: Geometry2D) -> Self {
        match geometry {
            Geometry2D::Path(path) => Self::path(path),
            value => Self::polygon(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coordinates::Affine2D;

    #[test]
    fn df16_topic03a_path_effect_exact_ink_bounds_and_clear() {
        let fx = [
            PathEffect::shadow(Color::rgba(0, 0, 0, 0.5).unwrap(), (8.0, 4.0)).unwrap(),
            PathEffect::stroke(Stroke::new(Color::rgb(255, 255, 255), 4.0).unwrap()),
            PathEffect::Normal,
        ];
        let pt = Element::point_at(30.0, 20.0)
            .unwrap()
            .point_radius(3.0)
            .unwrap()
            .fill_paint(Color::rgb(0, 0, 255))
            .path_effects(fx);
        let InkExtent::Bounds(r) = pt.local_ink_bounds().unwrap() else {
            panic!("expected ink bounds");
        };
        // Exact DF16 §03a counterexample: [25, 41] x [15, 27].
        assert_eq!(
            (
                r.left(),
                r.left() + r.width(),
                r.top(),
                r.top() + r.height()
            ),
            (25.0, 41.0, 15.0, 27.0)
        );
        // Clearing effects restores [27, 33] x [17, 23].
        let cleared = pt.path_effects([]);
        let InkExtent::Bounds(rc) = cleared.local_ink_bounds().unwrap() else {
            panic!("expected cleared ink bounds");
        };
        assert_eq!(
            (
                rc.left(),
                rc.left() + rc.width(),
                rc.top(),
                rc.top() + rc.height()
            ),
            (27.0, 33.0, 17.0, 23.0)
        );
    }

    #[test]
    fn df16_topic01a_group_translate_and_clip_ink_bounds() {
        // Group translate (10, 5), clip [2, 8] x [0, 4], solid rect [0, 6] x [1, 3]
        // -> exact ink [12, 16] x [6, 8] (size 4x2).
        let child = Element::rect(0.0, 1.0, 6.0, 2.0)
            .unwrap()
            .fill_paint(Color::rgb(20, 40, 60))
            .no_stroke();
        let clip_rect = Path2D::rect(2.0, 0.0, 6.0, 4.0).unwrap();
        let grp = Element::group([child])
            .clip(DataClip::path(clip_rect).unwrap())
            .transform(Transform2D::local().after(Affine2D::translate(10.0, 5.0).unwrap()));
        let InkExtent::Bounds(r) = grp.local_ink_bounds().unwrap() else {
            panic!("expected clipped group ink");
        };
        assert_eq!(
            (r.left(), r.top(), r.width(), r.height()),
            (12.0, 6.0, 4.0, 2.0)
        );

        // Horizontal 20px segment with 2px butt stroke -> [0, 20] x [-1, 1].
        let seg = Element::segment_xy(0.0, 0.0, 20.0, 0.0).unwrap().stroke(
            Stroke::new(Color::rgb(0, 0, 0), 2.0)
                .unwrap()
                .cap(LineCap::Butt),
        );
        let InkExtent::Bounds(rs) = seg.local_ink_bounds().unwrap() else {
            panic!("expected segment ink");
        };
        assert_eq!(
            (
                rs.left(),
                rs.left() + rs.width(),
                rs.top(),
                rs.top() + rs.height()
            ),
            (0.0, 20.0, -1.0, 1.0)
        );
    }
}
