//! Group keys and mark slots on a continuous axis. The slot map belongs
//! only to the family marks; ticks, annotations and added layers use the
//! ordinary physical projection.
use crate::{
    builder::PlotDescription,
    coordinates::{time::PreparedTemporalAxis, AxisScale},
    data::{
        source::{collect_source, sort_source_by},
        AxisValues, RawKey,
    },
    orchestrator::registration::PreparedCategorySource,
    Error, Result,
};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct NativePositions {
    pub(crate) groups: PreparedCategorySource,
    pub(crate) slots: Arc<SlotMap>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SlotMap {
    centers: Arc<[f64]>,
    step: f64,
    scale: AxisScale,
}

impl SlotMap {
    pub(crate) fn categorical(centers: Arc<[f64]>) -> Self {
        Self {
            centers,
            step: 1.,
            scale: AxisScale::Linear,
        }
    }

    pub(crate) fn center_at(&self, owner: usize) -> Option<f64> {
        self.centers.get(owner).copied()
    }

    pub(crate) const fn step(&self) -> f64 {
        self.step
    }

    pub(crate) const fn scale(&self) -> &AxisScale {
        &self.scale
    }

    /// Slot-coordinate value whose local remap projects to one axis data
    /// coordinate for the given owner. This supports asymmetric data widths
    /// on nonlinear scales without flattening both edges to one half-width.
    pub(crate) fn slot_for_data(&self, owner: usize, target: f64) -> Result<f64> {
        let center = *self
            .centers
            .get(owner)
            .ok_or_else(|| Error::Data("bar width references an absent category slot".into()))?;
        let offset = if self.scale.is_linear() {
            (target - center) / self.step
        } else {
            let target_scaled = self.scale.forward(target)?;
            let center_scaled = self.scale.forward(center)?;
            (target_scaled - center_scaled) / self.step
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "slot indices are bounded by the number of group levels"
        )]
        {
            Ok(owner as f64 + 0.5 + offset)
        }
    }

    pub(crate) fn place(&self, value: f64, owner: Option<usize>) -> Result<f64> {
        if self.centers.is_empty() || !value.is_finite() {
            return Ok(value);
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "saturating slot index, clipped at both ends"
        )]
        let index = owner.unwrap_or_else(|| (value.floor() as usize).min(self.centers.len() - 1));
        let center = *self.centers.get(index).ok_or_else(invalid)?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "slot indices are bounded by the number of group levels"
        )]
        let offset = value - (index as f64 + 0.5);
        if offset == 0. {
            return Ok(center);
        }
        if self.scale.is_linear() {
            return Ok(self.step.mul_add(offset, center));
        }
        self.scale
            .inverse(self.step.mul_add(offset, self.scale.forward(center)?))
    }
}

fn invalid() -> Error {
    Error::Data("native positions need a finite, positive spacing on the selected scale".into())
}

fn tick(key: &RawKey) -> Result<i128> {
    match key {
        RawKey::Date(v) => Ok(i128::from(v.days_since_epoch())),
        RawKey::Instant(v) => Ok(v.unix_ns()),
        RawKey::Duration(v) => Ok(v.nanoseconds()),
        _ => Err(Error::Data("expected a temporal group position".into())),
    }
}

fn temporal_step(
    positions: &AxisValues,
    keys: &[RawKey],
    frame: &PreparedTemporalAxis,
) -> Result<f64> {
    let mut ticks = collect_source(keys.iter().map(tick))?;
    let fallback = match positions {
        AxisValues::Date(_) => 1,
        AxisValues::Instant(_) => 86_400_000_000_000,
        AxisValues::Duration(v) => v.unit().nanoseconds().unsigned_abs(),
        _ => unreachable!("temporal position"),
    };
    elapsed_step(&mut ticks, fallback, frame.divisor)
}

pub(crate) fn elapsed_step(ticks: &mut [i128], fallback: u128, divisor: u128) -> Result<f64> {
    sort_source_by(ticks, i128::cmp)?;
    let span = ticks
        .windows(2)
        .map(|w| w[1].abs_diff(w[0]))
        .filter(|step| *step > 0)
        .min()
        .unwrap_or(fallback);
    crate::numeric::binary::signed_ratio(span.into(), divisor.into())
}

fn numeric_step(
    keys: &[RawKey],
    scale: &AxisScale,
    display: impl Fn(&RawKey) -> Result<f64>,
) -> Result<f64> {
    let mut scaled = collect_source(keys.iter().map(|key| scale.forward(display(key)?)))?;
    sort_source_by(&mut scaled, f64::total_cmp)?;
    sorted_step(&scaled)
}

pub(crate) fn sorted_step(scaled: &[f64]) -> Result<f64> {
    if scaled.len() < 2 {
        return Ok(1.);
    }
    let step = scaled
        .windows(2)
        .map(|p| p[1] - p[0])
        .fold(f64::INFINITY, f64::min);
    if !step.is_finite() || step <= 0. {
        return Err(invalid());
    }
    Ok(step)
}

impl NativePositions {
    pub(crate) fn prepare(
        chart: &PlotDescription,
        side: usize,
        groups: PreparedCategorySource,
        frame: Option<&PreparedTemporalAxis>,
        scale: &AxisScale,
    ) -> Result<Self> {
        let (positions, logical) = chart.input_ref().positions().expect("position role");
        let keys = positions.groups(true)?.level_keys()?;
        let converter = chart.estimate_converter(logical)?;
        let display = |key: &RawKey| -> Result<f64> {
            if let Some(time) = frame {
                return time.to_display(tick(key)?);
            }
            let RawKey::Float(x) = key else {
                return Err(invalid());
            };
            if !x.is_finite() {
                return Err(Error::Data(
                    format!("{}-axis: non-finite native position {x}", ["x", "y"][side]).into(),
                ));
            }
            converter.as_ref().map_or(Ok(*x), |map| map.convert(*x))
        };
        let step = if let Some(time) = frame {
            temporal_step(positions.values(), &keys, time)?
        } else {
            numeric_step(&keys, scale, display)?
        };
        let mut centers = collect_source(groups.keys.iter().map(display))?;
        if matches!(
            chart.kind(),
            crate::plots::PlotKind::Dumbbell | crate::plots::PlotKind::PointInterval
        ) {
            // Legacy horizontal rows count down from the top.
            centers.reverse();
        }
        let slots = SlotMap {
            centers: centers.into(),
            step,
            scale: scale.clone(),
        };
        Ok(Self {
            groups,
            slots: crate::data::source::source_arc(slots)?,
        })
    }

    pub(crate) fn extent(
        &self,
        chart: &PlotDescription,
        frame: Option<&PreparedTemporalAxis>,
        bars: Option<(
            &crate::plots::bar_data::PreparedBars,
            &crate::theme::ResolvedTheme,
        )>,
    ) -> Result<(f64, f64)> {
        use crate::elements::{
            primary_emit::{resolve_bar_width_override, resolve_body_width_override},
            ElementRole,
        };
        let slots = &self.slots;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for &center in &*slots.centers {
            let x = slots.scale.forward(center)?;
            lo = lo.min(x);
            hi = hi.max(x);
        }
        // Start with a full pitch, or the actual edited body if it is
        // wider. The final stroke and any series offsets are measured in
        // the feedback pass, once the panel size is known.
        let width = match chart.kind() {
            crate::plots::PlotKind::Bar
            | crate::plots::PlotKind::HorizontalBar
            | crate::plots::PlotKind::StackedBar
            | crate::plots::PlotKind::StackedHorizontalBar => {
                resolve_bar_width_override(chart).unwrap_or(1.)
            }
            crate::plots::PlotKind::Boxplot
            | crate::plots::PlotKind::Boxenplot
            | crate::plots::PlotKind::Violin
            | crate::plots::PlotKind::Ridgeline
            | crate::plots::PlotKind::Raincloud => [ElementRole::ViolinBody, ElementRole::BoxBody]
                .into_iter()
                .filter_map(|role| resolve_body_width_override(chart, role))
                .fold(1., f64::max),
            _ => 1.,
        };
        let half = (0.5 * width.max(1.)) * slots.step;
        if let Some((prepared, appearance)) = bars {
            let horizontal = matches!(
                chart.kind(),
                crate::plots::PlotKind::HorizontalBar
                    | crate::plots::PlotKind::StackedHorizontalBar
            );
            let geometry = appearance.marks.get_extents().get_categories();
            let (_, logical) = chart.input_ref().positions().ok_or_else(invalid)?;
            let converter = chart.estimate_converter(logical)?;
            let geoms = crate::plots::bar_data::geometry::resolve_slot_geometries(
                chart,
                prepared,
                geometry.group_span(horizontal),
                geometry.body_breadth(horizontal),
                &self.groups.raw,
                &self.groups.keys,
                Some(slots),
                converter,
                frame,
                None,
            )?;
            for (bar, geom) in prepared.bars.iter().zip(&geoms) {
                let Some(&center) = slots.centers.get(bar.category_index) else {
                    continue;
                };
                let center_scaled = slots.scale.forward(center)?;
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "category indices are bounded by admitted category levels"
                )]
                let base = bar.category_index as f64 + 0.5;
                for edge in [geom.left.fixed, geom.right.fixed] {
                    let scaled = center_scaled + (edge - base) * slots.step;
                    lo = lo.min(scaled);
                    hi = hi.max(scaled);
                }
            }
        }
        let upper_pad = if chart.kind() == crate::plots::PlotKind::Ridgeline {
            (chart.ridgeline_spec().peak_height() * 1.05 * slots.step).max(half)
        } else {
            half
        };
        let mut lower = slots.scale.inverse(lo - half)?;
        let mut upper = slots.scale.inverse(hi + upper_pad)?;
        if let Some(frame) = frame {
            let (min, max) = frame.display_extent()?;
            lower = lower.min(min);
            upper = upper.max(max);
        }
        if lower.is_finite() && upper.is_finite() && lower < upper {
            Ok((lower, upper))
        } else {
            Err(invalid())
        }
    }
}
