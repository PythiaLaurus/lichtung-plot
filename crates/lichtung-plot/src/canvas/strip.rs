//! Parent-owned facet strips share the grid's text census, hard minima and
//! header placement. A child's title block consumes the rest of its cell.

use std::sync::Arc;

use crate::{
    layout::{
        fit::{self, FitScope, PlanError},
        AddressRole, FacetCell, FacetKey, PhysicalTextAlignment, PixelRect, ResolvedTextPlan,
    },
    text::TextRequestContext,
    theme::composition::{capacity, hard},
    Error, Text,
};

pub(super) struct FacetSlot {
    // Stable acquisition index, even after both grid axes are reordered.
    pub ordinal: usize,
    pub cell: Arc<FacetCell>,
    pub title: Text,
}

fn level(key: &FacetKey) -> String {
    if let Some(raw) = key.get_raw() {
        crate::labels::format_raw_key_display(raw)
    } else if let Some(parts) = key.get_nested() {
        parts.iter().map(level).collect::<Vec<_>>().join(" / ")
    } else {
        "Total".into()
    }
}

pub(super) fn crossing_label(row: &FacetKey, column: &FacetKey) -> String {
    format!("{} | {}", level(row), level(column))
}

impl FacetSlot {
    pub(super) fn new(cell: Arc<FacetCell>, ordinal: usize) -> Self {
        let label = match cell.grid_levels() {
            Some((row, column)) => crossing_label(row, column),
            None => level(cell.single_level().expect("single key")),
        };
        Self {
            cell,
            ordinal,
            title: label.into(),
        }
    }
}

pub(super) use crate::orchestrator::facets::FacetStripText as Strip;

fn height(parent: &TextRequestContext<'_, '_>, text: f64) -> Result<f64, Error> {
    let spacing = parent.facet_strip_lengths()?;
    hard(
        &spacing
            .padding
            .vertical()
            .add_length(&spacing.content_clearance)
            .add_pixels(text)?,
    )
}

pub(super) fn add_minimum(
    size: &mut (f64, f64),
    source: &Text,
    parent: &TextRequestContext<'_, '_>,
) -> Result<f64, Error> {
    let appearance = source.appearance(&parent.typography.composition.facet_header);
    let (width, preferred, text_height) =
        fit::authored_intrinsics(parent, source, appearance, "facet strip")?;
    let padding = parent.facet_strip_lengths()?.padding;
    size.0 = size.0.max(hard(&padding.horizontal().add_pixels(width)?)?);
    size.1 += height(parent, text_height)?;
    hard(&padding.horizontal().add_pixels(preferred)?)
}

fn plan(
    source: &Text,
    parent: &TextRequestContext<'_, '_>,
    width: f64,
    scope: &FitScope,
) -> Result<ResolvedTextPlan, PlanError> {
    let span = capacity(width, &parent.facet_strip_lengths()?.padding.horizontal())?;
    fit::measured(fit::single_authored(
        parent,
        source,
        source.appearance(&parent.typography.composition.facet_header),
        span,
        PhysicalTextAlignment::Center,
        "facet strip",
        scope,
    ))
}

pub(super) fn preferred_height(
    source: &Text,
    parent: &TextRequestContext<'_, '_>,
    width: f64,
) -> Result<f64, Error> {
    let plan = plan(source, parent, width, &FitScope::root()).map_err(PlanError::into_error)?;
    height(parent, plan.occupied_size().1)
}

pub(super) fn measure(
    source: &Text,
    parent: &TextRequestContext<'_, '_>,
    cell: PixelRect,
    scope: &FitScope,
) -> Result<(Strip, PixelRect), PlanError> {
    let scope = scope.child(AddressRole::FacetHeader, 0)?;
    let plan = plan(source, parent, cell.width(), &scope)?;
    let h = plan.occupied_size().1;
    let bottom = cell.y1 - height(parent, h)?;
    if bottom <= cell.y0 {
        return Err(scope
            .failure(fit::FitKind::Text, "facet strip leaves no plot area")
            .into());
    }
    let padding = parent.facet_strip_lengths()?.padding;
    let top = padding.top.before_pixels(cell.y1)?;
    let bounds = PixelRect::new(
        padding.left.after_pixels(cell.x0)?,
        padding.right.before_pixels(cell.x1)?,
        top - h,
        top,
    );
    let text = fit::measured(super::tracks::place_header(plan, bounds, &scope))?;
    Ok((
        Strip { text, bounds },
        PixelRect::new(cell.x0, cell.x1, cell.y0, bottom),
    ))
}
