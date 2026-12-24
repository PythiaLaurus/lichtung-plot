//! Call-local output framing. Rectangles and references have different
//! coordinate frames once a composite has expanded its original viewport.

use crate::{
    layout::{InkExtent, Insets, Length, LengthUnit, PaintBatchRef, Rect, RectRef, RootSize},
    scene::RenderedScene,
    Error, Result,
};

use super::PngSizing;
#[cfg(test)]
mod frame_tests;
mod recipe;
pub(super) use recipe::pad_schema;

const TIGHT_PADDING: f64 = 9.6;

/// An absolute rectangle in the current output, or a rectangle selected from
/// the actual original native layout and translated once into the output.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RegionTarget {
    /// Current output CSS coordinates.
    Rect(Rect),
    /// Actual frozen layout reference.
    Reference(RectRef),
}
impl From<Rect> for RegionTarget {
    fn from(rect: Rect) -> Self {
        Self::Rect(rect)
    }
}
impl From<RectRef> for RegionTarget {
    fn from(reference: RectRef) -> Self {
        Self::Reference(reference)
    }
}
impl From<&RectRef> for RegionTarget {
    fn from(reference: &RectRef) -> Self {
        Self::Reference(reference.clone())
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Selection {
    Full,
    Rect(RegionTarget),
    Tight,
}

#[derive(Debug, Clone, PartialEq)]
enum Padding {
    Fixed(Insets),
    Layout,
}

/// A publication-only frame, optionally derived from actual visible ink.
/// The selected picture is clipped before its empty padding is added.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct ExportRegion {
    selection: Selection,
    padding: Option<Padding>,
    include: Vec<RectRef>,
    exclude: Vec<PaintBatchRef>,
    within: Option<RegionTarget>,
    coverage: Option<PngSizing>,
}

impl Default for ExportRegion {
    fn default() -> Self {
        Self::full()
    }
}

impl ExportRegion {
    /// Keep the complete frozen viewport.
    pub const fn full() -> Self {
        Self {
            selection: Selection::Full,
            padding: None,
            include: Vec::new(),
            exclude: Vec::new(),
            within: None,
            coverage: None,
        }
    }
    /// Select a positive CSS rectangle or an actual frozen layout reference.
    pub fn rect(target: impl Into<RegionTarget>) -> Self {
        Self {
            selection: Selection::Rect(target.into()),
            ..Self::full()
        }
    }
    /// Compute the visible content bounds, excluding structural native paper.
    pub const fn tight() -> Self {
        Self {
            selection: Selection::Tight,
            padding: None,
            include: Vec::new(),
            exclude: Vec::new(),
            within: None,
            coverage: None,
        }
    }
    /// Add four absolute CSS-pixel padding lengths.
    ///
    /// Accepts [`Insets`] (explicit four-edge padding) or [`Length`] (uniform
    /// padding on all four edges, equivalent to `Insets::all(length)`).
    pub fn pad(mut self, insets: impl Into<Insets>) -> Self {
        self.padding = Some(Padding::Fixed(insets.into()));
        self
    }
    /// Use the four actually resolved root-layout padding lengths.
    pub fn pad_layout(mut self) -> Self {
        self.padding = Some(Padding::Layout);
        self
    }
    /// Add the selected actual allocation to the tight boundary.
    /// This can deliberately retain a reserved slot that has no ink.
    pub fn include(mut self, reference: RectRef) -> Self {
        self.include.push(reference);
        self
    }
    /// Exclude one actual closed native batch from the boundary computation,
    /// while retaining its paint in the selected publication.
    pub fn exclude(mut self, reference: PaintBatchRef) -> Self {
        self.exclude.push(reference);
        self
    }
    /// Restrict the search for tight bounds to this actual rectangle.
    pub fn within(mut self, target: impl Into<RegionTarget>) -> Self {
        self.within = Some(target.into());
        self
    }
    /// Use explicit sampled alpha support rather than continuous vector ink
    /// for the tight frame, at this independently selected resolution.
    pub fn pixel_coverage(mut self, sizing: PngSizing) -> Self {
        self.coverage = Some(sizing);
        self
    }
    /// Whether the author already selected a padding policy.
    pub fn has_padding(&self) -> bool {
        self.padding.is_some()
    }

    pub(super) fn validate(&self) -> Result<()> {
        if !matches!(self.selection, Selection::Tight)
            && (!self.include.is_empty()
                || !self.exclude.is_empty()
                || self.within.is_some()
                || self.coverage.is_some())
        {
            return Err(Error::Data(
                "include, exclude, within and pixel coverage require a tight region".into(),
            ));
        }
        if let Some(Padding::Fixed(insets)) = &self.padding {
            absolute_insets(insets)?;
        }
        if let Some(sizing) = self.coverage {
            crate::render::svg_backend::validate_png_sizing(sizing)?;
        }
        Ok(())
    }

    pub(crate) fn resolve(&self, scene: &RenderedScene) -> Result<RegionPlan> {
        self.validate()?;
        let viewport = scene.viewport()?;
        let selected = match &self.selection {
            Selection::Full => viewport,
            Selection::Rect(target) => resolve_target(scene, target)?,
            Selection::Tight => {
                let (bounds, clip) = self.tight_bounds(scene, viewport)?;
                bounds.unwrap_or(clip)
            }
        };
        if selected.width() <= 0. || selected.height() <= 0. {
            return Err(Error::Data(
                "publication region must have positive dimensions".into(),
            ));
        }
        let padding = match &self.padding {
            Some(Padding::Fixed(insets)) => absolute_insets(insets)?,
            Some(Padding::Layout) => scene.layout_report()?.root_padding(),
            None if matches!(self.selection, Selection::Tight) => [TIGHT_PADDING; 4],
            None => [0.; 4],
        };
        let size = if selected == viewport {
            scene.size()
        } else {
            RootSize::new(selected.width(), selected.height())
        }
        .padded(padding)?;
        size.dimensions()?;
        Ok(RegionPlan {
            selected,
            padding,
            size,
            viewport,
        })
    }

    /// Freeze one screen for the actual delivered frames, including intermediates.
    /// Keep the selection in output coordinates so replay still applies each
    /// scene's original viewport clip and exact full-page sizing.
    pub(in crate::output) fn for_frames(&self, outputs: &[&crate::Output]) -> Result<ExportRegion> {
        crate::operation::checkpoint()?;
        self.validate()?;
        let first = outputs.first().ok_or_else(|| {
            Error::Data("a common publication region requires at least one frame".into())
        })?;
        let mut region = if matches!(self.selection, Selection::Tight) {
            let viewport = first.scene().viewport()?;
            let mut union: Option<Rect> = None;
            for (index, output) in outputs.iter().enumerate() {
                crate::operation::checkpoint()?;
                let scene = output.scene();
                if scene.viewport()? != viewport {
                    return Err(different_viewport(index));
                }
                let (bounds, _) = self
                    .tight_bounds(scene, viewport)
                    .map_err(|error| error.with_prefix(&format!("frame {}", index + 1)))?;
                if let Some(bounds) = bounds {
                    // Outward rounding commutes with union; quantum-aligned
                    // edges also keep repeated unions independent of frame order.
                    union = Some(union.map_or(bounds, |prior| prior.union(bounds)));
                }
            }
            let mut common = Self::rect(union.unwrap_or(viewport));
            common.padding = match &self.padding {
                None => Some(Padding::Fixed(Insets::all(Length::px(TIGHT_PADDING)?))),
                padding => padding.clone(),
            };
            common
        } else {
            self.clone()
        };

        // Resolve references and layout padding on every occurrence. Equal
        // raster dimensions alone cannot establish a common origin or scale.
        let plan = region
            .resolve(first.scene())
            .map_err(|error| error.with_prefix("frame 1"))?;
        for (index, output) in outputs.iter().enumerate().skip(1) {
            crate::operation::checkpoint()?;
            let current = region
                .resolve(output.scene())
                .map_err(|error| error.with_prefix(&format!("frame {}", index + 1)))?;
            if current.viewport != plan.viewport
                && !matches!(self.selection, Selection::Rect(RegionTarget::Rect(_)))
            {
                return Err(different_viewport(index));
            }
            if current.selected != plan.selected {
                return Err(Error::Data(
                    format!(
                    "frame {} resolves a different publication rectangle; specify a common Rect",
                    index + 1
                )
                    .into(),
                ));
            }
            if current.padding.map(f64::to_bits) != plan.padding.map(f64::to_bits) {
                return Err(Error::Data(
                    format!(
                        "frame {} has different layout padding; specify fixed padding",
                        index + 1
                    )
                    .into(),
                ));
            }
            if !current.size.same_dimensions(plan.size)? {
                return Err(Error::Data(format!(
                    "frame {} has a different exact publication size; publish the frames separately",
                    index + 1
                ).into()));
            }
        }
        region.selection = Selection::Rect(RegionTarget::Rect(plan.selected));
        Ok(region)
    }

    /// Return the ink separately from the search clip: a single page can
    /// fall back to the clip, but an empty frame contributes nothing to a union.
    fn tight_bounds(&self, scene: &RenderedScene, viewport: Rect) -> Result<(Option<Rect>, Rect)> {
        let scope = self
            .within
            .as_ref()
            .map(|target| resolve_target(scene, target))
            .transpose()?
            .unwrap_or(viewport);
        let Some(clip) = scope.intersection(viewport) else {
            return Err(Error::Data(
                "tight search region has no intersection with the output viewport".into(),
            ));
        };
        let mut included = InkExtent::Empty;
        for reference in &self.include {
            if let Some(rect) = scene.resolve_rect(reference)?.intersection(clip) {
                included = included.union(InkExtent::Bounds(rect));
            }
        }
        let ink = scene.tight_ink(clip, &self.exclude, self.coverage, included)?;
        match ink {
            InkExtent::Empty => Ok((None, clip)),
            InkExtent::Bounds(bounds) => Ok((Some(outward(bounds)?), clip)),
            InkExtent::Unknown => Err(Error::Render(
                "cannot determine actual visible ink for a tight region; use an explicit rectangle or pixel coverage".into(),
            )),
        }
    }
}

fn different_viewport(index: usize) -> Error {
    Error::Data(format!(
        "frame {} has a different frozen viewport; specify a common Rect or publish the frames separately",
        index + 1
    ).into())
}

fn resolve_target(scene: &RenderedScene, target: &RegionTarget) -> Result<Rect> {
    match target {
        RegionTarget::Rect(rect) => Ok(*rect),
        RegionTarget::Reference(reference) => scene.resolve_rect(reference),
    }
}

pub(crate) fn absolute_insets(insets: &Insets) -> Result<[f64; 4]> {
    let pixels = |length: &Length| {
        let value = length.value().as_f64();
        if length.unit() == LengthUnit::Px || value == 0. {
            Ok(value)
        } else {
            Err(Error::Data(
                "publication padding requires absolute CSS-pixel lengths".into(),
            ))
        }
    };
    Ok([
        pixels(insets.get_left())?,
        pixels(insets.get_right())?,
        pixels(insets.get_top())?,
        pixels(insets.get_bottom())?,
    ])
}

pub(crate) fn outward(bounds: Rect) -> Result<Rect> {
    let left = (bounds.left() * 1024.).floor() / 1024.;
    let top = (bounds.top() * 1024.).floor() / 1024.;
    let right = ((bounds.left() + bounds.width()) * 1024.).ceil() / 1024.;
    let bottom = ((bounds.top() + bounds.height()) * 1024.).ceil() / 1024.;
    Rect::new(left, top, right - left, bottom - top)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RegionPlan {
    pub(crate) selected: Rect,
    /// left, right, top, bottom
    pub(crate) padding: [f64; 4],
    pub(crate) size: RootSize,
    pub(crate) viewport: Rect,
}

/// A physical sheet in PostScript points (72 per inch).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointFrame {
    /// Lower-left and upper-right coordinates `[0, 0, width, height]` in points.
    pub page_box: [f64; 4],
    /// PostScript `[a, b, c, d, tx, ty]` mapping the original top-down CSS
    /// coordinates to the sheet's bottom-up point coordinates.
    pub css_to_pt: [f64; 6],
    /// Clip in original CSS coordinates, applied after installing the matrix.
    /// Paint any sheet background first. `None` means no content is visible.
    pub clip_css_px: Option<Rect>,
}

impl RegionPlan {
    pub(crate) fn point_frame(self) -> Result<PointFrame> {
        let (width, height) = self.size.point_dimensions()?;
        let [left, _, top, _] = self.padding;
        let scale = 72. / 96.;
        let tx = (left - self.selected.left()) * scale;
        let ty = (self.selected.top() - top).mul_add(scale, height);
        Ok(PointFrame {
            page_box: [0., 0., width, height],
            css_to_pt: [scale, 0., 0., -scale, tx, ty],
            clip_css_px: self.selected.intersection(self.viewport),
        })
    }

    pub(crate) fn full_viewport(self) -> bool {
        self.selected == self.viewport && self.padding.iter().all(|&value| value == 0.)
    }
}

#[cfg(test)]
#[expect(
    clippy::float_cmp,
    reason = "print geometry must match the exact binary64 results"
)]
mod tests {
    use super::*;
    use crate::{layout::SizeUnit, Plot};

    #[test]
    fn point_frame_preserves_physical_lengths_through_padding() -> Result<()> {
        let a4 = Plot::drawing()
            .size_with_unit(210., 297., SizeUnit::Millimeter)?
            .render()?;
        let padded = ExportRegion::full().pad(Insets::all(Length::px(4.)?));
        let sheet = padded.resolve(a4.scene())?.point_frame()?;
        assert_eq!(
            sheet.page_box,
            [
                0.,
                0.,
                (210. * 360. + 6. * 127.) / 127.,
                (297. * 360. + 6. * 127.) / 127.
            ]
        );
        let out = Plot::drawing()
            .size_with_unit(769., 144., SizeUnit::Point)?
            .render()?;
        let plan = padded.resolve(out.scene())?;
        let frame = plan.point_frame()?;
        assert_eq!(frame.page_box, [0., 0., 775., 150.]);
        assert_eq!(frame.css_to_pt, [0.75, 0., 0., -0.75, 3., 147.]);
        assert_eq!(frame.clip_css_px, Some(out.scene().viewport()?));
        assert_eq!(
            plan.size.raster_dimensions(PngSizing::Dpi(180.))?,
            (1938, 375)
        );
        Ok(())
    }

    #[test]
    fn point_frame_clips_before_padding_and_retains_off_page_space() -> Result<()> {
        let out = Plot::drawing().size(96, 96).render()?;
        let rect = Rect::new(10., 20., 40., 20.)?;
        let pad = Insets::zero()
            .left(Length::px(2.)?)
            .right(Length::px(3.)?)
            .top(Length::px(1.)?)
            .bottom(Length::px(4.)?);
        let plan = ExportRegion::rect(rect).pad(pad).resolve(out.scene())?;
        let frame = plan.point_frame()?;
        assert_eq!(frame.page_box, [0., 0., 33.75, 18.75]);
        assert_eq!(frame.css_to_pt, [0.75, 0., 0., -0.75, -6., 33.]);
        assert_eq!(frame.clip_css_px, Some(rect));
        assert_eq!(plan.size.raster_dimensions(PngSizing::Scale(2.))?, (90, 50));
        let crop = |x| {
            ExportRegion::rect(Rect::new(x, 88., 40., 20.)?)
                .resolve(out.scene())?
                .point_frame()
        };
        let partial = crop(-10.)?;
        assert_eq!(partial.page_box, [0., 0., 30., 15.]);
        assert_eq!(partial.css_to_pt, [0.75, 0., 0., -0.75, 7.5, 81.]);
        assert_eq!(partial.clip_css_px, Some(Rect::new(0., 88., 30., 8.)?));
        assert_eq!(crop(96.)?.clip_css_px, None);
        Ok(())
    }
}
