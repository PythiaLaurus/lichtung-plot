//! Exact integer-grid Waffle plot preparation, allocation, and rendering.

#![allow(clippy::cast_precision_loss, clippy::too_many_lines)]

use std::collections::HashSet;
use std::sync::Arc;

use num_bigint::{BigInt, BigUint};
use num_rational::BigRational;
use num_traits::{ToPrimitive, Zero};

use crate::builder::PlotDescription;
use crate::data::{ExactInteger, GroupKey, IntegerValues, RawKey, RawKeyValues};
use crate::decorations::legend::source::{FillRole, GuideSourceKey};
use crate::elements::primary_emit::PrimaryMarkTag;
use crate::elements::ElementRef;
use crate::elements::{ElementRole, MemberKey};
use crate::input::waffle::{
    WaffleInput, WaffleOrder, WaffleRounding, WaffleSpec, WaffleStart, MAX_WAFFLE_CELLS,
};
use crate::layout::{Layout, PixelRect};
use crate::numeric::binary::{signed_ratio, units};
use crate::orchestrator::registration::CategoricalBinding;
use crate::render::backend::{with_clip, Backend, FillStyle, Point2D};
use crate::spec::PlotRenderResult;
use crate::units::Unit;
use crate::{Error, NumericValues, Result};

mod result;
pub use result::{WaffleCell, WaffleResult};

/// Prepared category entry for a waffle plot.
#[derive(Debug, Clone)]
pub(crate) struct PreparedWaffleCategory {
    pub(crate) key: RawKey,
    pub(crate) token: String,
    pub(crate) share: Option<f64>,
    pub(crate) quota: f64,
    pub(crate) blocks: usize,
    pub(crate) residual: f64,
}

/// Prepared integer-grid waffle plot ready for layout, legend, rendering, and result readback.
#[derive(Debug)]
pub(crate) struct PreparedWaffle {
    pub(crate) categories: Vec<PreparedWaffleCategory>,
    pub(crate) category_keys: RawKeyValues,
    pub(crate) counts: Option<IntegerValues>,
    pub(crate) mass: Option<NumericValues>,
    pub(crate) unit: Option<Unit>,
    pub(crate) declared_unit_value: Option<f64>,
    pub(crate) value_per_block: Option<f64>,
    pub(crate) total_mass: Option<f64>,
    pub(crate) total_count: Option<ExactInteger>,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
    pub(crate) capacity: usize,
    pub(crate) used_blocks: usize,
    pub(crate) rounding: WaffleRounding,
    pub(crate) order: WaffleOrder,
    pub(crate) start: WaffleStart,
    pub(crate) gap: f64,
    pub(crate) is_exact_counts: bool,
    pub(crate) cells: Vec<(usize, WaffleCell)>,
}

/// Exact rational round-half-to-even (banker's rounding) for nonnegative rationals.
fn round_ties_even(r: &BigRational) -> BigInt {
    let floor = r.floor().to_integer();
    let frac = r - BigRational::from_integer(floor.clone());
    let half = BigRational::new(BigInt::from(1), BigInt::from(2));
    match frac.cmp(&half) {
        std::cmp::Ordering::Less => floor,
        std::cmp::Ordering::Greater => floor + BigInt::from(1),
        std::cmp::Ordering::Equal => {
            if (&floor % BigInt::from(2)).is_zero() {
                floor
            } else {
                floor + BigInt::from(1)
            }
        }
    }
}

/// Convert an exact `BigRational` to the nearest IEEE-754 `f64` via `signed_ratio`.
fn rational_to_f64(r: &BigRational, context: &str) -> Result<f64> {
    signed_ratio(r.numer().clone(), r.denom().magnitude().clone())
        .map_err(|error| error.with_prefix(context))
}

fn bigint_to_bounded_usize(value: &BigInt, context: &str) -> Result<usize> {
    value
        .to_usize()
        .filter(|&v| v <= MAX_WAFFLE_CELLS)
        .ok_or_else(|| {
            Error::Data(format!("{context}: {value} exceeds {MAX_WAFFLE_CELLS} cells").into())
        })
}
/// Allocate integer blocks from exact nonnegative rational quotas `q_i` to hit `target_total`
/// using the largest-remainder (Hamilton) method with ties broken by original category order.
fn largest_remainder_allocate(quotas: &[BigRational], target_total: usize) -> Result<Vec<usize>> {
    let n = quotas.len();
    let mut floors = Vec::new();
    let mut remainders = Vec::new();
    crate::data::source::reserve_source(&mut floors, n)?;
    crate::data::source::reserve_source(&mut remainders, n)?;
    let mut floor_sum: usize = 0;

    for (i, q) in quotas.iter().enumerate() {
        crate::operation::check()?;
        let fl_bi = q.floor().to_integer();
        let fl = bigint_to_bounded_usize(&fl_bi, "waffle largest_remainder floor")?;
        floor_sum = floor_sum
            .checked_add(fl)
            .ok_or_else(|| Error::Data("waffle: allocated cell sum overflows usize".into()))?;
        let rem = q - BigRational::from_integer(fl_bi);
        floors.push(fl);
        remainders.push((i, rem));
    }

    if floor_sum > target_total {
        return Err(Error::Data(
            "waffle: internal error — sum of floored quotas exceeds target total".into(),
        ));
    }

    let remaining = target_total - floor_sum;
    if remaining > n {
        return Err(Error::Data(
            "waffle: internal error — remainder count exceeds category count".into(),
        ));
    }

    // Exact remainder descending; exact ties broken by original category index ascending.
    if remaining == 0 {
        return Ok(floors);
    }
    crate::data::source::sort_source_by(&mut remainders, |(i_a, rem_a), (i_b, rem_b)| {
        rem_b.cmp(rem_a).then_with(|| i_a.cmp(i_b))
    })?;

    for &(cat_idx, _) in remainders.iter().take(remaining) {
        crate::operation::check()?;
        floors[cat_idx] = floors[cat_idx]
            .checked_add(1)
            .ok_or_else(|| Error::Data("waffle: category cell count overflows usize".into()))?;
    }
    Ok(floors)
}

fn placement_coords(
    rows: usize,
    columns: usize,
    order: WaffleOrder,
    start: WaffleStart,
    index: usize,
) -> (usize, usize) {
    let (local_r, local_c) = match order {
        WaffleOrder::RowMajor => (index / columns, index % columns),
        WaffleOrder::ColumnMajor => (index % rows, index / rows),
    };
    let row = match start {
        WaffleStart::TopLeft | WaffleStart::TopRight => local_r,
        WaffleStart::BottomLeft | WaffleStart::BottomRight => rows - 1 - local_r,
    };
    let col = match start {
        WaffleStart::TopLeft | WaffleStart::BottomLeft => local_c,
        WaffleStart::TopRight | WaffleStart::BottomRight => columns - 1 - local_c,
    };
    (row, col)
}

crate::orchestrator::science::stat_result_api!(Waffle, WaffleResult, |source, _data, layer| {
    prepare(source)?.build_result(source, layer)
});

fn source_rows(
    chart: &PlotDescription,
    owner: &ElementRef,
) -> Result<crate::input::samples::SampleSources> {
    use crate::data::DataRole;
    crate::input::samples::SampleSources::new(
        &chart.primary_layer_data(&owner.declaration()),
        &[DataRole::Category, DataRole::Count, DataRole::Mass],
    )
}

fn effective_value(spec: &WaffleSpec, unit: Option<&Unit>) -> Result<Option<f64>> {
    let Some(v) = spec.unit_value else {
        return Ok(None);
    };
    let v = match (&spec.unit, unit) {
        (Some(from), Some(to)) => from.converter_to(to)?.convert(v)?,
        (None, None) => v,
        _ => {
            return Err(Error::Data(
                "waffle: unit_value and mass must have compatible source units".into(),
            ))
        }
    };
    if !v.is_finite() || v <= 0. {
        return Err(Error::Data(
            "waffle: converted unit_value is outside positive finite range".into(),
        ));
    }
    Ok(Some(v))
}

pub(crate) fn legend_title(chart: &PlotDescription) -> Result<String> {
    let crate::input::PlotInput::Waffle(input) = chart.input_ref() else {
        return Err(Error::Render("waffle input missing".into()));
    };
    let Some(mass) = input.mass_values() else {
        return Ok("1 cell = 1 count (exact)".into());
    };
    let spec = &chart.payload.waffle;
    let value = if let Some(v) = effective_value(spec, mass.get_unit())? {
        format!(
            "{v}{}",
            mass.get_unit()
                .map(|u| format!(" {}", u.expression()))
                .unwrap_or_default()
        )
    } else {
        format!(
            "1/{} of total",
            crate::input::waffle::capacity(spec.rows.unwrap_or(0), spec.columns.unwrap_or(0))?
        )
    };
    Ok(format!(
        "1 cell = {value} (rounded: {})",
        spec.rounding.as_str().replace('_', " ")
    ))
}

pub(crate) fn prepare(chart: &PlotDescription) -> Result<PreparedWaffle> {
    let crate::input::PlotInput::Waffle(input) = chart.input_ref() else {
        return Err(Error::Render("waffle input missing".into()));
    };
    let spec = &chart.payload.waffle;
    spec.validate(input)?;
    let cat = input.categories();
    let unit = input
        .mass_values()
        .and_then(NumericValues::get_unit)
        .cloned();
    let declared_unit_value = effective_value(spec, unit.as_ref())?;
    let mut seen = HashSet::new();
    seen.try_reserve(cat.len())
        .map_err(|e| Error::Data(format!("waffle category storage: {e}").into()))?;
    let mut total = BigInt::zero();
    let values = crate::data::source::collect_source((0..cat.len()).map(|i| {
        crate::operation::check()?;
        let key = cat
            .key_at(i)
            .ok_or_else(|| Error::Data(format!("waffle: missing category at row {i}").into()))?;
        if !seen.insert(key.clone()) {
            return Err(Error::Data(
                format!("waffle: duplicate category {key:?}").into(),
            ));
        }
        let amount = match input {
            WaffleInput::Counts { counts, .. } => {
                let n = counts.get(i).flatten().ok_or_else(|| {
                    Error::Data(format!("waffle: missing count at row {i}").into())
                })?;
                if n.is_negative() {
                    return Err(Error::Data(
                        format!("waffle: negative count at row {i}").into(),
                    ));
                }
                if n.magnitude_be().len() > 16 {
                    return Err(Error::Data(
                        format!(
                            "waffle: count at row {i} exceeds the {MAX_WAFFLE_CELLS} cell limit"
                        )
                        .into(),
                    ));
                }
                n.to_bigint()
            }
            WaffleInput::Mass { mass, .. } => {
                let v = mass
                    .get(i)
                    .flatten()
                    .filter(|v| v.is_finite() && *v >= 0.)
                    .ok_or_else(|| {
                        Error::Data(
                            format!("waffle: expected finite nonnegative mass at row {i}").into(),
                        )
                    })?;
                units(v)?
            }
        };
        total += &amount;
        Ok((key, amount))
    }))?;
    let counts = input.is_exact_counts();
    if !counts && total.is_zero() {
        return Err(Error::Data("waffle: total mass must be positive".into()));
    }
    let denom = total.magnitude();
    let binary_scale = BigUint::from(1_u8) << 1074usize;
    let total_mass = if counts {
        None
    } else {
        signed_ratio(total.clone(), binary_scale.clone()).ok()
    };

    let (multiplier, divisor, target, value_per_block) = if counts {
        let n = bigint_to_bounded_usize(&total, "waffle count total")?;
        (1, BigInt::from(1), n, None)
    } else if let Some(v) = declared_unit_value {
        let d = units(v)?;
        let n = if spec.rounding == WaffleRounding::LargestRemainder {
            bigint_to_bounded_usize(
                &round_ties_even(&BigRational::new(total.clone(), d.clone())),
                "waffle rounded total",
            )?
        } else {
            0
        };
        (1, d, n, Some(v))
    } else {
        let n = crate::input::waffle::capacity(spec.rows.unwrap_or(0), spec.columns.unwrap_or(0))?;
        let per = signed_ratio(total.clone(), binary_scale * n)
            .ok()
            .filter(|v| *v > 0.);
        (n, total.clone(), n, per)
    };
    let total_count = counts.then(|| ExactInteger::from(target));
    let quotas = crate::data::source::collect_source(values.iter().map(|(_, v)| {
        crate::operation::check()?;
        Ok(BigRational::new(v * multiplier, divisor.clone()))
    }))?;
    let allocated = if spec.rounding == WaffleRounding::LargestRemainder {
        largest_remainder_allocate(&quotas, target)?
    } else {
        crate::data::source::collect_source(quotas.iter().map(|q| {
            crate::operation::check()?;
            let n = match spec.rounding {
                WaffleRounding::Nearest => round_ties_even(q),
                WaffleRounding::Floor => q.floor().to_integer(),
                WaffleRounding::Ceil => q.ceil().to_integer(),
                WaffleRounding::LargestRemainder => unreachable!(),
            };
            bigint_to_bounded_usize(&n, "waffle rounded quota")
        }))?
    };
    let used_blocks = allocated
        .iter()
        .try_fold(0usize, |sum, &n| sum.checked_add(n))
        .ok_or_else(|| Error::Data("waffle: block sum overflow".into()))?;
    if used_blocks > MAX_WAFFLE_CELLS {
        return Err(Error::Data(
            format!("waffle: requires {used_blocks} cells; limit is {MAX_WAFFLE_CELLS}").into(),
        ));
    }
    let (rows, columns) = resolve_grid_dims(spec.rows, spec.columns, used_blocks)?;
    let capacity = crate::input::waffle::capacity(rows, columns)?;
    if used_blocks > capacity {
        return Err(Error::Data(
            format!("waffle: requires {used_blocks} cells but grid capacity is {capacity}").into(),
        ));
    }
    let category_keys = RawKeyValues::new(cat.name(), values.iter().map(|(k, _)| k.clone()))?
        .with_vector_source(cat.vector_source().clone());
    let categories = crate::data::source::collect_source(
        values
            .into_iter()
            .zip(quotas)
            .zip(allocated)
            .enumerate()
            .map(|(i, (((key, v), q), blocks))| {
                crate::operation::check()?;
                Ok(PreparedWaffleCategory {
                    key,
                    token: cat.get(i).flatten().expect("validated category").to_owned(),
                    share: (!total.is_zero())
                        .then(|| signed_ratio(v, denom.clone()))
                        .transpose()?,
                    quota: rational_to_f64(&q, "waffle quota")?,
                    blocks,
                    residual: rational_to_f64(
                        &(BigRational::from_integer(BigInt::from(blocks)) - q),
                        "waffle residual",
                    )?,
                })
            }),
    )?;
    let cells = build_cells(&categories, rows, columns, spec.order, spec.start)?;
    Ok(PreparedWaffle {
        categories,
        category_keys,
        counts: input.exact_counts().cloned(),
        mass: input.mass_values().cloned(),
        unit,
        declared_unit_value,
        value_per_block,
        total_mass,
        total_count,
        rows,
        columns,
        capacity,
        used_blocks,
        rounding: spec.rounding,
        order: spec.order,
        start: spec.start,
        gap: spec.gap,
        is_exact_counts: counts,
        cells,
    })
}

fn resolve_grid_dims(
    rows: Option<usize>,
    columns: Option<usize>,
    used_blocks: usize,
) -> Result<(usize, usize)> {
    match (rows, columns) {
        (Some(r), Some(c)) => Ok((r, c)),
        (Some(r), None) => Ok((r, used_blocks.div_ceil(r).max(1))),
        (None, Some(c)) => Ok((used_blocks.div_ceil(c).max(1), c)),
        (None, None) => Err(Error::Data(
            "waffle: at least one of rows or columns must be specified".into(),
        )),
    }
}

fn build_cells(
    categories: &[PreparedWaffleCategory],
    rows: usize,
    columns: usize,
    order: WaffleOrder,
    start: WaffleStart,
) -> Result<Vec<(usize, WaffleCell)>> {
    let total: usize = categories.iter().map(|c| c.blocks).sum();
    let mut cells = Vec::new();
    crate::data::source::reserve_source(&mut cells, total)?;

    for (cat_idx, cat) in categories.iter().enumerate() {
        for ordinal in 0..cat.blocks {
            crate::operation::check()?;
            let (r, c) = placement_coords(rows, columns, order, start, cells.len());
            cells.push((cat_idx, WaffleCell::new(cat.key.clone(), ordinal, r, c)));
        }
    }
    Ok(cells)
}

impl PreparedWaffle {
    /// Observed category tokens in supplied order.
    pub(crate) fn observed_hue_levels(&self) -> Vec<&str> {
        self.categories.iter().map(|c| c.token.as_str()).collect()
    }

    /// Build categorical legend entries for this waffle panel.
    pub(crate) fn guide_entries(
        &self,
        chart: &PlotDescription,
        binding: &CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>> {
        let field = chart
            .legend_hue_values()
            .map(crate::CategoryValues::raw_field)
            .ok_or_else(|| {
                Error::Render("waffle guide entry has no prepared category field".into())
            })?;
        let levels = self.observed_hue_levels();
        let colors = binding.resolve(levels.iter().copied(), theme, operation)?;
        let body = theme.marks.get_fills().get_bodies().get_bar_body();
        let mapped_outline = body
            .get_outline()
            .is_some_and(|outline| outline.mapped_width().is_some());

        let mut entries = Vec::new();
        crate::data::source::reserve_source(&mut entries, self.categories.len())?;
        for cat in &self.categories {
            crate::operation::check()?;
            let rgb = colors.color_key(&cat.key)?;
            let fill = body.backend_style(rgb);
            let identity = crate::decorations::legend::GuideEntryIdentity::category(
                field.clone(),
                crate::data::category::RawCategory::from_key(
                    crate::data::category::shared_text(&cat.token)?,
                    cat.key.clone(),
                ),
            );
            entries.push(GuideSourceKey::hue_only(identity)?.with_fill_style(
                fill,
                mapped_outline,
                FillRole::BarBody,
            ));
        }
        Ok(entries)
    }

    /// Build the scientific readback result for `render_with_results()`.
    pub(crate) fn build_result(
        &self,
        chart: &PlotDescription,
        owner: &ElementRef,
    ) -> Result<WaffleResult> {
        WaffleResult::build(owner, self, &source_rows(chart, owner)?)
    }
}

#[derive(Debug)]
pub(crate) struct WafflePayload {
    clip: PixelRect,
    cells: Vec<([Point2D; 4], FillStyle, PrimaryMarkTag)>,
}
impl WafflePayload {
    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<()> {
        with_clip(backend, self.clip, |b| {
            for (corners, fill, tag) in &self.cells {
                crate::operation::check()?;
                crate::elements::primary_emit::with_mark_tag(b, tag, |b| {
                    b.draw_polygon(corners, fill)
                })?;
            }
            Ok(())
        })
    }
}

pub(crate) fn measure(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> std::result::Result<PlotRenderResult, crate::layout::fit::PlanError> {
    let registered = context.registered;
    let crate::orchestrator::registration::PreparedFamily::Waffle(marks) = &registered.family
    else {
        return Err(Error::Render("waffle preparation missing".into()).into());
    };
    let binding = registered
        .categorical
        .as_ref()
        .expect("waffle color binding");
    let colors = binding.resolve(
        marks.observed_hue_levels().into_iter(),
        theme,
        context.operation,
    )?;
    let body = theme.marks.get_fills().get_bodies().get_bar_body();
    let sources = if context.operation.pick_collector.is_some() {
        let owner =
            crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
        Some(source_rows(registered.source, &owner)?)
    } else {
        None
    };
    let clip = context.assignment.local.body;
    let stride = (clip.width() / marks.columns as f64).min(clip.height() / marks.rows as f64);
    let left = clip.x0 + (clip.width() - stride * marks.columns as f64) * 0.5;
    let top = clip.y1 - (clip.height() - stride * marks.rows as f64) * 0.5;
    let pad = stride * marks.gap * 0.5;
    let side = stride * (1. - marks.gap);
    let mut geometry = crate::render::geometry::GeometrySnapshot::new();
    let mut cells = Vec::new();
    crate::data::source::reserve_source(&mut cells, marks.cells.len())?;
    let mut current = None;
    let mut members = None;
    for (i, cell) in &marks.cells {
        crate::operation::check()?;
        if current != Some(*i) {
            current = Some(*i);
            members = sources.as_ref().map(|s| s.shared([*i])).transpose()?;
        }
        let key = GroupKey::single(cell.category().clone());
        let base = MemberKey::aggregate(key)?;
        let member = if marks.is_exact_counts {
            MemberKey::repeat(base, cell.ordinal())?
        } else {
            base
        };
        let mut tag = PrimaryMarkTag::role(ElementRole::Cell).with_member(member);
        if let Some(m) = &members {
            tag = tag.with_source_members(Arc::clone(m));
        }
        let x = left + stride * cell.column() as f64 + pad;
        let y = top - stride * cell.row() as f64 - pad;
        let corners = [
            Point2D::new(x, y),
            Point2D::new(x + side, y),
            Point2D::new(x + side, y - side),
            Point2D::new(x, y - side),
        ];
        let fill = body.backend_style(colors.color_key(cell.category())?);
        geometry.polygon(&corners, &fill, Some(clip))?;
        cells.push((corners, fill, tag));
    }
    let mut result = PlotRenderResult::new(
        Layout::envelope(clip),
        crate::orchestrator::registration::guide_descriptor(Some(registered))?,
    );
    result.decoration_mode = crate::spec::DecorationMode::Axisless;
    result.marks = Some(crate::data::source::source_arc(
        crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Waffle(WafflePayload { clip, cells }),
            geometry,
        },
    )?);
    Ok(result)
}
