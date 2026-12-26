//! Facet Grid assignments retain sparse coordinates and separate measured
//! decoration gutters from the aligned data-panel tracks.

use super::space::GridInputs;
use crate::layout::canvas::EdgeSpaceRequirements;
use crate::layout::fit::{FitOutcome, FitScope};
use crate::layout::kernel::{allocate_grid_axis, nearest_spatial_quanta, FitKind, GridRequirement};
use crate::layout::{AddressRole, PixelRect};
use crate::orchestrator::root::Root;
use crate::Error;

#[expect(
    clippy::cast_precision_loss,
    reason = "all facet tracks remain within the public u32 root"
)]
fn pixels(quanta: i64) -> f64 {
    quanta as f64 / 1024.0
}

pub(super) fn required(value: f64) -> Result<i64, Error> {
    nearest_spatial_quanta(crate::layout::kernel::required_length(value)?)
}

fn checked(value: i128) -> Result<i64, Error> {
    i64::try_from(value).map_err(|_| Error::Render("facet track arithmetic overflowed".into()))
}

pub(super) struct ContentSizing<'a, 'src> {
    pub root: &'a Root<'src>,
    pub windows: [Option<(f64, f64)>; 2],
    pub round: &'a crate::layout::kernel::FeedbackRound,
    pub natural_width: bool,
    pub natural_height: bool,
}

pub(super) struct GridAssignment {
    /// Producers followed by retained empty cells, never indexed by physical GridSlot.
    pub cells: Vec<PixelRect>,
    pub size: (f64, f64),
}

pub(super) fn allocate(
    outer: PixelRect,
    inputs: &GridInputs<'_>,
    gutters: &[(usize, usize, EdgeSpaceRequirements)],
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_, '_>>,
) -> Result<FitOutcome<GridAssignment>, Error> {
    Ok(
        match measure(
            outer,
            inputs,
            gutters,
            theme,
            scope,
            content,
            Phase::Complete,
        )? {
            FitOutcome::Measured(Measurement::Complete(grid)) => FitOutcome::Measured(grid),
            FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            FitOutcome::Measured(Measurement::Columns(_)) => {
                unreachable!("complete facet Grid phase")
            }
        },
    )
}

pub(super) fn natural_width(
    inputs: &GridInputs<'_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: &ContentSizing<'_, '_>,
) -> Result<FitOutcome<f64>, Error> {
    if !content.natural_width {
        return Err(Error::Render(
            "natural facet columns require a natural-width assignment".into(),
        ));
    }
    Ok(
        match measure(
            PixelRect::new(0.0, 0.0, 0.0, 0.0),
            inputs,
            &[],
            theme,
            scope,
            Some(content),
            Phase::Columns,
        )? {
            FitOutcome::Measured(Measurement::Columns(width)) => FitOutcome::Measured(width),
            FitOutcome::Miss(failure) => FitOutcome::Miss(failure),
            FitOutcome::Measured(Measurement::Complete(_)) => {
                unreachable!("facet column preference phase")
            }
        },
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Columns,
    Complete,
}
enum Measurement {
    Columns(f64),
    Complete(GridAssignment),
}

#[expect(
    clippy::too_many_lines,
    reason = "one measured facet Grid retains row-major sparse cells, gutters, and both axis vectors"
)]
fn measure(
    outer: PixelRect,
    inputs: &GridInputs<'_>,
    gutters: &[(usize, usize, EdgeSpaceRequirements)],
    theme: &crate::text::TextRequestContext<'_, '_>,
    scope: &FitScope,
    content: Option<&ContentSizing<'_, '_>>,
    phase: Phase,
) -> Result<FitOutcome<Measurement>, Error> {
    let panels = &inputs.topology.producers;
    let minima = &inputs.minima;
    let (rows, columns) = (inputs.topology.rows, inputs.topology.columns);
    if rows == 0 || columns == 0 || panels.len() + inputs.topology.empty.len() != minima.len() {
        return Err(Error::Render(
            "facet Grid has invalid shape or intrinsic ownership".into(),
        ));
    }
    rows.checked_mul(columns)
        .ok_or_else(|| Error::Render("facet Grid topology overflowed".into()))?;
    theme.text.prepared_font_environment()?;
    let mut column_insets = Vec::new();
    let mut row_insets = Vec::new();
    crate::data::source::reserve_source(&mut column_insets, columns)?;
    crate::data::source::reserve_source(&mut row_insets, rows)?;
    column_insets.resize(columns, [0_i64; 2]);
    row_insets.resize(rows, [0_i64; 2]);
    let gaps = theme.facet_gaps()?;
    let column_gap = required(gaps.column)?;
    let row_gap = required(gaps.row)?;
    let em = required(theme.typography.composition.facet_header.get_font_size())?;
    if let Some(content) = content.filter(|content| content.natural_width) {
        // Initial root width owns the same external axis columns as assigned
        // layout. Feedback can refine those requirements, but cannot grow a
        // root whose natural selection omitted them entirely.
        for (slot, id) in panels {
            let registered = content.root.plot(id)?;
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, theme.text);
            let (left, right) = crate::layout::interior::sizing::horizontal_gutter_preference(
                registered.source,
                Some(registered),
                &content.root.operation,
                theme,
            )?;
            let insets = column_insets.get_mut(slot.0 % columns).ok_or_else(|| {
                Error::Render("facet child is outside declared Grid topology".into())
            })?;
            insets[0] = insets[0].max(required(left)?);
            insets[1] = insets[1].max(required(right)?);
        }
    }
    for &(row, column, req) in gutters {
        if row >= rows || column >= columns {
            return Err(Error::Render(
                "facet gutter is outside declared Grid topology".into(),
            ));
        }
        let col = &mut column_insets[column];
        col[0] = col[0].max(required(req.left)?);
        col[1] = col[1].max(required(req.right)?);
        let row_track = &mut row_insets[row];
        row_track[0] = row_track[0].max(required(req.bottom)?);
        row_track[1] = row_track[1].max(required(req.top)?);
    }
    let grid = &scope.address;
    let mut owners = Vec::new();
    crate::data::source::reserve_source(&mut owners, panels.len())?;
    for (slot, _) in panels {
        if slot.0 / columns >= rows {
            return Err(Error::Render(
                "facet child is outside declared Grid topology".into(),
            ));
        }
        owners.push(
            grid.child(
                AddressRole::FacetCell,
                u32::try_from(slot.0)
                    .map_err(|_| Error::Render("facet cell address overflowed".into()))?,
            )?,
        );
    }
    let mut widths = Vec::new();
    let mut heights = Vec::new();
    crate::data::source::reserve_source(&mut widths, panels.len())?;
    crate::data::source::reserve_source(&mut heights, panels.len())?;
    let bodies = inputs.bodies.as_ref().unwrap_or(minima);
    for ((((slot, id), minimum), body), address) in
        panels.iter().zip(minima).zip(bodies).zip(&owners)
    {
        let preferred = if let Some(content) = content {
            let registered = content.root.plot(id)?;
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, theme.text);
            let preference = crate::layout::interior::sizing::body_preference(
                registered.source,
                Some(registered),
                content.root.plot_intrinsic(id)?,
                &content.root.operation,
                theme,
                *body,
            )?;
            let guided = if matches!(
                registered.source.kind(),
                crate::plots::PlotKind::Heatmap
                    | crate::plots::PlotKind::ConfusionMatrix
                    | crate::plots::PlotKind::Beeswarm
            ) {
                crate::layout::interior::sizing::guided_preference(
                    registered.source,
                    Some(content.root.plot(&panels[0].1)?),
                )?
            } else {
                None
            };
            let preferred = if let Some(guide) = &guided {
                let size = guide.preference(theme)?;
                if guide.horizontal() {
                    preference.0.max(size.0)
                } else {
                    preference.0 + size.0 + guide.gap(theme)?
                }
            } else {
                preference.0
            };
            let rails = content
                .root
                .plot_intrinsic(id)?
                .rail_set()
                .filter(|set| !set.rails.is_empty());
            let preferred = if let Some(set) = rails {
                let width = preferred.max(set.preferred_axis_span(true, [0.; 2]));
                crate::layout::rail::envelope(Some(set))?
                    .preferred((width, preference.1))
                    .0
            } else {
                preferred
            };
            preferred.max(crate::theme::composition::hard(
                &theme
                    .facet_strip_lengths()?
                    .padding
                    .horizontal()
                    .add_pixels(
                        super::rendering::strip_widths(
                            registered.source,
                            registered
                                .scope
                                .numeric_owner
                                .facet
                                .as_ref()
                                .expect("prepared facet occurrence"),
                            theme,
                        )?
                        .1,
                    )?,
            )?)
        } else {
            minimum.0
        };
        widths.push(GridRequirement {
            start: slot.0 % columns,
            span: 1,
            hard: required(minimum.0)?,
            preferred: required(preferred.max(minimum.0))?,
            fill: true,
            address,
        });
        heights.push(GridRequirement {
            start: slot.0 / columns,
            span: 1,
            hard: required(minimum.1)?,
            preferred: required(minimum.1)?,
            fill: true,
            address,
        });
    }
    let x0 = nearest_spatial_quanta(outer.x0)?;
    let x1 = nearest_spatial_quanta(outer.x1)?;
    let y0 = nearest_spatial_quanta(outer.y0)?;
    let y1 = nearest_spatial_quanta(outer.y1)?;
    let horizontal_reserved = column_insets
        .iter()
        .flat_map(|edges| edges.iter())
        .map(|&value| i128::from(value))
        .sum::<i128>();
    let mut vertical_reserved = row_insets
        .iter()
        .flat_map(|edges| edges.iter())
        .map(|&value| i128::from(value))
        .sum::<i128>();
    let width = i128::from(x1) - i128::from(x0) - horizontal_reserved;
    let mut height = i128::from(y1) - i128::from(y0) - vertical_reserved;
    if (width <= 0 && !content.is_some_and(|value| value.natural_width))
        || (phase == Phase::Complete
            && height <= 0
            && !content.is_some_and(|value| value.natural_height))
    {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "facet gutters leave no room for declared tracks",
        )));
    }
    let columns = match allocate_grid_axis(
        &inputs.columns,
        &widths,
        if content.is_some_and(|value| value.natural_width) {
            None
        } else {
            Some(checked(width)?)
        },
        [0, 0],
        column_gap,
        Some(em),
        &[],
        true,
        scope,
    )? {
        FitOutcome::Measured(value) => value.sizes,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    let grid_width = checked(
        columns.iter().map(|&value| i128::from(value)).sum::<i128>()
            + horizontal_reserved
            + i128::from(column_gap)
                * i128::try_from(columns.len().saturating_sub(1))
                    .map_err(|_| Error::Render("facet gap count overflowed".into()))?,
    )?;
    if phase == Phase::Columns {
        return Ok(FitOutcome::Measured(Measurement::Columns(pixels(
            grid_width,
        ))));
    }
    for cell in &inputs.topology.empty {
        crate::operation::check()?;
        let local = crate::text::TextRequestContext::new(cell.theme(inputs.topology), theme.text);
        let width = pixels(columns[cell.slot.0 % columns.len()]);
        let top = &mut row_insets[cell.slot.0 / columns.len()][1];
        let needed = match crate::layout::fit::outcome(super::rendering::strip_height(
            inputs.source,
            &cell.label,
            &local,
            width,
            scope,
        ))? {
            FitOutcome::Measured(height) => required(height)?,
            FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
        };
        if needed > *top {
            let extra = i128::from(needed - *top);
            vertical_reserved += extra;
            height -= extra;
            *top = needed;
        }
    }
    if height <= 0 && !content.is_some_and(|value| value.natural_height) {
        return Ok(FitOutcome::Miss(scope.failure(
            FitKind::TrackOrResidual,
            "facet strips leave no room for declared tracks",
        )));
    }
    if let Some(content) = content {
        for (((slot, id), child), minimum) in panels.iter().zip(&mut heights).zip(bodies) {
            let registered = content.root.plot(id)?;
            let theme = &crate::text::TextRequestContext::new(&registered.appearance, theme.text);
            let address = &registered.scope.address;
            let mut windows = content.windows;
            for (side, kind) in [
                crate::layout::kernel::FeedbackKind::AutomaticDomainX,
                crate::layout::kernel::FeedbackKind::AutomaticDomainY,
            ]
            .into_iter()
            .enumerate()
            {
                if registered.axes.sources()[side].canvas.is_some() {
                    windows[side] = Some(
                        inputs
                            .topology
                            .canvas_domains
                            .as_deref()
                            .expect("mounted range member")
                            .extent(registered, side)?,
                    );
                } else if let Some(domain) = content.round.feedback_domain(address, kind) {
                    windows[side] = Some(
                        windows[side]
                            .map_or(domain, |base| (base.0.min(domain.0), base.1.max(domain.1))),
                    );
                }
            }
            let preference = crate::layout::interior::sizing::body_preference(
                registered.source,
                Some(registered),
                content.root.plot_intrinsic(id)?,
                &content.root.operation,
                theme,
                *minimum,
            )?;
            let cell_width = pixels(columns[slot.0 % columns.len()]);
            let rails = content
                .root
                .plot_intrinsic(id)?
                .rail_set()
                .filter(|set| !set.rails.is_empty());
            let [left, right, bottom, top] = if rails.is_some() {
                crate::orchestrator::assignment::ParentInsets::consumed(
                    content.round,
                    &registered.scope.address,
                )
                .assigned_gutters()
            } else {
                [0.; 4]
            };
            let (envelope, width) = match crate::layout::rail::envelope_for_width(
                rails,
                cell_width,
                minimum.0 + left + right,
                theme,
                &registered.scope.address,
                content.round,
            )? {
                FitOutcome::Measured(value) => value,
                FitOutcome::Miss(failure) => return Ok(FitOutcome::Miss(failure)),
            };
            let width = width - left - right;
            let guide = if matches!(
                registered.source.kind(),
                crate::plots::PlotKind::Heatmap
                    | crate::plots::PlotKind::ConfusionMatrix
                    | crate::plots::PlotKind::Beeswarm
            ) {
                crate::layout::interior::sizing::guided_preference(
                    registered.source,
                    Some(content.root.plot(&panels[0].1)?),
                )?
            } else {
                None
            };
            let mut height = if guide.is_some() {
                crate::layout::interior::sizing::guided_body_height(
                    registered.source,
                    Some(registered),
                    content.root.plot_intrinsic(id)?,
                    &content.root.operation,
                    theme,
                    width,
                    guide.as_ref(),
                    scope,
                    Some(std::array::from_fn(|side| {
                        windows[side].unwrap_or(registered.axes.ranges()[side])
                    })),
                )?
            } else {
                registered.source.natural_body_height(
                    Some(registered),
                    content.root.plot_intrinsic(id)?,
                    &content.root.operation,
                    theme,
                    width,
                    preference.1,
                    Some(std::array::from_fn(|side| {
                        windows[side].unwrap_or(registered.axes.ranges()[side])
                    })),
                )?
            };
            if let Some(set) = rails {
                height = envelope
                    .preferred((
                        width,
                        height.max(set.preferred_axis_span(false, [0.; 2])) + bottom + top,
                    ))
                    .1;
            }
            if row_insets[slot.0 / columns.len()][1] == 0 {
                let strips = super::rendering::strip_plans(
                    registered.source,
                    registered
                        .scope
                        .numeric_owner
                        .facet
                        .as_ref()
                        .expect("prepared facet occurrence"),
                    theme,
                    cell_width,
                    scope,
                )
                .map_err(crate::layout::fit::PlanError::into_error)?;
                height = crate::theme::composition::hard(
                    &theme
                        .facet_strip_lengths()?
                        .content_clearance
                        .add_pixels(
                            strips
                                .iter()
                                .map(crate::layout::ResolvedTextPlan::height)
                                .sum(),
                        )?
                        .add_pixels(height)?,
                )?;
            }
            child.preferred = required(height)?.max(child.hard);
        }
    }
    let rows = match allocate_grid_axis(
        &inputs.rows,
        &heights,
        if content.is_some_and(|value| value.natural_height) {
            None
        } else {
            Some(checked(height)?)
        },
        [0, 0],
        row_gap,
        Some(em),
        &[],
        true,
        scope,
    )? {
        FitOutcome::Measured(value) => value.sizes,
        FitOutcome::Miss(reason) => return Ok(FitOutcome::Miss(reason)),
    };
    let grid_height = checked(
        rows.iter().map(|&value| i128::from(value)).sum::<i128>()
            + vertical_reserved
            + i128::from(row_gap)
                * i128::try_from(rows.len().saturating_sub(1))
                    .map_err(|_| Error::Render("facet gap count overflowed".into()))?,
    )?;
    let y1 = if content.is_some_and(|value| value.natural_height) {
        checked(i128::from(y0) + i128::from(grid_height))?
    } else {
        y1
    };
    let mut x_positions = Vec::new();
    let mut y_positions = Vec::new();
    crate::data::source::reserve_source(&mut x_positions, columns.len())?;
    crate::data::source::reserve_source(&mut y_positions, rows.len())?;
    let mut cursor = i128::from(x0);
    for (index, &width) in columns.iter().enumerate() {
        cursor += i128::from(column_insets[index][0]);
        x_positions.push(checked(cursor)?);
        cursor += i128::from(width) + i128::from(column_insets[index][1]);
        if index + 1 < columns.len() {
            cursor += i128::from(column_gap);
        }
    }
    let mut cursor = i128::from(y1);
    for (index, &height) in rows.iter().enumerate() {
        cursor -= i128::from(row_insets[index][1]);
        y_positions.push(checked(cursor)?);
        cursor -= i128::from(height) + i128::from(row_insets[index][0]);
        if index + 1 < rows.len() {
            cursor -= i128::from(row_gap);
        }
    }
    let mut cells = Vec::new();
    crate::data::source::reserve_source(&mut cells, minima.len())?;
    for slot in inputs.topology.slots() {
        crate::operation::check()?;
        let column = slot.0 % columns.len();
        let row = slot.0 / columns.len();
        let left = x_positions[column];
        let top = y_positions[row];
        cells.push(PixelRect::new(
            pixels(left),
            pixels(checked(i128::from(left) + i128::from(columns[column]))?),
            pixels(checked(i128::from(top) - i128::from(rows[row]))?),
            pixels(top),
        ));
    }
    Ok(FitOutcome::Measured(Measurement::Complete(
        GridAssignment {
            cells,
            size: (pixels(grid_width), pixels(grid_height)),
        },
    )))
}
