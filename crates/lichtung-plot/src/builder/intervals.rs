//! Resolve authored interval rules before display reordering or clipping.

use crate::{
    builder::PlotDescription,
    data::{source::collect_source, GroupKey, RawKey},
    elements::{IntervalDomain, IntervalRule, IntervalSelection},
    plots::PlotKind,
    CategoryValues, Error, Plot, Result,
};
use std::collections::{HashMap, HashSet};

use crate::elements::MarkerSelection;
impl<K: crate::kind::Markers> Plot<K> {
    /// Select primary markers without changing any observation, interval or connector.
    #[must_use]
    pub fn markers_at(mut self, selection: impl Into<MarkerSelection>) -> Self {
        self.description.payload_mut().markers_at = Some(selection.into());
        self
    }
    /// Restore all primary marker positions, preserving the visibility setting.
    #[must_use]
    pub fn clear_markers_at(mut self) -> Self {
        self.description.payload_mut().markers_at = None;
        self
    }
    /// Authored selection, independent of visibility.
    #[must_use]
    pub fn get_markers_at(&self) -> Option<&MarkerSelection> {
        self.description.payload.markers_at.as_ref()
    }
}
#[derive(Default)]
pub(crate) struct MarkerPlan {
    slots: Option<Vec<bool>>,
    spacing: Option<f64>,
}
impl MarkerPlan {
    pub(crate) fn includes(&self, slot: usize) -> bool {
        self.slots
            .as_ref()
            .is_none_or(|flags| flags.get(slot) == Some(&true))
    }
    // A target belongs to the closest vertex. Compare adjacent half-distances
    // instead of iterating over targets (arbitrarily many can snap to one slot).
    pub(crate) fn run(
        &self,
        points: impl Iterator<Item = (usize, (f64, f64))>,
    ) -> Result<HashSet<usize>> {
        let mut selected = HashSet::new();
        let mut previous: Option<(usize, f64, f64)> = None;
        let mut distance = 0.0;
        let mut lower = 0.0;
        for (slot, (x, y)) in points {
            crate::operation::check()?;
            if !self.includes(slot) {
                continue;
            }
            let Some(step) = self.spacing else {
                selected.insert(slot);
                continue;
            };
            if !x.is_finite() || !y.is_finite() {
                if let Some((slot, _, _)) = previous.take() {
                    if lower <= distance {
                        selected.insert(slot);
                    }
                }
                distance = 0.;
                lower = 0.;
                continue;
            }
            if let Some((last, px, py)) = previous {
                let span = f64::hypot(x - px, y - py);
                let upper = distance + span * 0.5;
                if lower <= upper {
                    selected.insert(last);
                }
                distance += span;
                lower = upper + (step - upper.rem_euclid(step));
            }
            previous = Some((slot, x, y));
        }
        if let Some((last, _, _)) = previous {
            if lower <= distance {
                selected.insert(last);
            }
        }
        Ok(selected)
    }
}
impl PlotDescription {
    pub(crate) fn marker_plan(&self, result_len: Option<usize>) -> Result<MarkerPlan> {
        let mut plan = MarkerPlan::default();
        match &self.payload.markers_at {
            None => {}
            Some(MarkerSelection::Distance(step)) => {
                if !step.is_finite() || *step <= 0. {
                    return Err(Error::Data(
                        "markers_at: distance must be finite and positive".into(),
                    ));
                }
                plan.spacing = Some(*step);
            }
            Some(MarkerSelection::Slots(selection)) => {
                if selection.get_domain() != IntervalDomain::Full
                    || matches!(
                        selection.get_rule(),
                        IntervalRule::Cells(_)
                            | IntervalRule::Center(..)
                            | IntervalRule::Intersects(..)
                    )
                {
                    return Err(Error::Data(
                        "markers_at requires a positional, mask or source_rows rule".into(),
                    ));
                }
                if let Some(n) = result_len {
                    let mut slots = collect_source((0..n).map(|_| Ok(false)))?;
                    match selection.get_rule() {
                        IntervalRule::Indices(indices) => {
                            for &i in indices.iter() {
                                *slots.get_mut(i).ok_or_else(|| {
                                    Error::Data(
                                        format!("markers_at: result slot {i} outside {n} results")
                                            .into(),
                                    )
                                })? = true;
                            }
                        }
                        IntervalRule::Stride { start, stop, step } => {
                            for i in (*start..stop.unwrap_or(n).min(n)).step_by(step.get()) {
                                slots[i] = true;
                            }
                        }
                        IntervalRule::Mask(mask) if mask.len() == n => {
                            for (i, slot) in slots.iter_mut().enumerate() {
                                *slot = mask.get(i).flatten().ok_or_else(|| {
                                    Error::Data("markers_at: null mask entry".into())
                                })?;
                            }
                        }
                        _ => {
                            return Err(Error::Data(
                                "markers_at requires result indices or a result-aligned mask"
                                    .into(),
                            ))
                        }
                    }
                    plan.slots = Some(slots);
                } else {
                    plan.slots = self.slot_plan(selection, 0)?.slots;
                }
            }
        }
        Ok(plan)
    }
}

impl<K: crate::kind::IntervalArms> Plot<K> {
    /// Draw only the selected interval strokes and caps. Scientific results retain all bounds.
    #[must_use]
    pub fn interval_selection(mut self, selection: impl Into<IntervalSelection>) -> Self {
        let mut selection = selection.into();
        selection.bind_range(self.description.interval_source_unit());
        let payload = self.description.payload_mut();
        payload.interval_selection = Some(selection);
        payload.axis_interval_selections = [None, None];
        self
    }

    /// Bind a checked observation mask. Sample summaries require result slots or cell keys.
    pub fn interval_selection_mask(self, values: crate::BooleanValues) -> Result<Self> {
        self.description.check_arm_mask(&values)?;
        Ok(self.interval_selection(IntervalSelection::mask(values)))
    }

    /// Restore all interval strokes and the full automatic domain.
    #[must_use]
    pub fn clear_interval_selection(mut self) -> Self {
        let payload = self.description.payload_mut();
        payload.interval_selection = None;
        payload.axis_interval_selections = [None, None];
        self
    }
}

impl Plot<crate::kind::Errorbar> {
    /// Draw only the selected interval strokes and caps on one explicit axis (`AxisRef::X` or
    /// `AxisRef::Y`), independently of the other axis.
    pub fn interval_selection_on(
        mut self,
        axis: crate::coordinates::AxisRef,
        selection: impl Into<IntervalSelection>,
    ) -> Result<Self> {
        let side = errorbar_selection_axis(axis)?;
        let mut selection = selection.into();
        selection.bind_range(self.description.errorbar_axis_source_unit(side));
        self.description.payload_mut().axis_interval_selections[side] = Some(selection);
        Ok(self)
    }

    /// Bind a checked observation mask for one explicit errorbar axis (`AxisRef::X` or `AxisRef::Y`).
    pub fn interval_selection_mask_on(
        self,
        axis: crate::coordinates::AxisRef,
        values: crate::BooleanValues,
    ) -> Result<Self> {
        let _ = errorbar_selection_axis(axis.clone())?;
        self.description.check_arm_mask(&values)?;
        self.interval_selection_on(axis, IntervalSelection::mask(values))
    }

    /// Restore all interval strokes on one explicit errorbar axis (falling back to any shared
    /// rule, or full selection if none is set).
    pub fn clear_interval_selection_on(
        mut self,
        axis: crate::coordinates::AxisRef,
    ) -> Result<Self> {
        let side = errorbar_selection_axis(axis)?;
        self.description.payload_mut().axis_interval_selections[side] = None;
        Ok(self)
    }

    /// Read the authored interval selection active on one explicit axis (`AxisRef::X` or `AxisRef::Y`).
    pub fn get_interval_selection_on(
        &self,
        axis: crate::coordinates::AxisRef,
    ) -> Result<Option<&IntervalSelection>> {
        let side = errorbar_selection_axis(axis)?;
        Ok(self.description.errorbar_interval_selection(side))
    }
}

fn errorbar_selection_axis(axis: crate::coordinates::AxisRef) -> Result<usize> {
    match axis {
        crate::coordinates::AxisRef::X => Ok(0),
        crate::coordinates::AxisRef::Y => Ok(1),
        other => Err(Error::Data(
            format!("interval_selection axis must be X or Y; got {other:?}").into(),
        )),
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Read the authored rule, or `None` when all intervals are drawn by default.
    pub fn get_interval_selection(&self) -> Option<&IntervalSelection> {
        self.description.payload.interval_selection.as_ref()
    }
}

#[derive(Default)]
pub(crate) struct ArmPlan {
    slots: Option<Vec<bool>>,
    range: Option<((f64, f64), bool)>,
    pub(crate) drawn_domain: bool,
}

impl ArmPlan {
    /// The slot belongs to the complete declaration, before any facet gather.
    pub(crate) fn shows(&self, slot: usize, estimate: f64, bounds: (f64, f64)) -> bool {
        if let Some(((lo, hi), intersect)) = self.range {
            if intersect {
                bounds.0 <= hi && bounds.1 >= lo
            } else {
                (lo..=hi).contains(&estimate)
            }
        } else {
            self.slots.as_ref().is_none_or(|slots| slots[slot])
        }
    }
}

fn key_at(values: &CategoryValues, row: usize) -> Result<RawKey> {
    values.key_at(row).ok_or_else(|| {
        Error::Data(
            format!(
                "interval_selection: missing key in {:?} at slot {row}",
                values.name()
            )
            .into(),
        )
    })
}

impl PlotDescription {
    fn interval_axis(&self) -> usize {
        usize::from(matches!(self.kind(), PlotKind::Bar | PlotKind::Interaction))
    }

    pub(super) fn interval_source_unit(&self) -> Option<&crate::units::Unit> {
        if let Some(arms) = self.errorbar_arms() {
            return match (arms.get_x(), arms.get_y()) {
                (Some(_), None) => self.errorbar_axis_source_unit(0),
                (None, Some(_)) => self.errorbar_axis_source_unit(1),
                (Some(_), Some(_)) => {
                    let x = self.errorbar_axis_source_unit(0)?;
                    let y = self.errorbar_axis_source_unit(1)?;
                    x.same_representation(y).then_some(x)
                }
                (None, None) => None,
            };
        }
        self.source_unit(self.payload.axis_order.pair([0, 1])[self.interval_axis()])
    }

    pub(crate) fn errorbar_axis_source_unit(&self, side: usize) -> Option<&crate::units::Unit> {
        self.source_unit(self.payload.axis_order.pair([0, 1])[side])
    }

    pub(crate) fn errorbar_interval_selection(&self, side: usize) -> Option<&IntervalSelection> {
        self.payload.axis_interval_selections[side]
            .as_ref()
            .or(self.payload.interval_selection.as_ref())
    }

    fn arm_range_on(
        &self,
        selection: &IntervalSelection,
        side: usize,
        mut range: (f64, f64),
    ) -> Result<(f64, f64)> {
        if let Some(reference) = selection.get_reference_unit() {
            let source = self.errorbar_axis_source_unit(side).ok_or_else(|| {
                Error::Data("interval_selection: measured range requires an axis unit".into())
            })?;
            if !reference.same_representation(source) {
                range = reference
                    .converter_in(source, None)?
                    .convert_interval(range)?;
            }
        }
        if let Some(converter) = self.estimate_converter(side)? {
            range = converter.convert_interval(range)?;
        }
        Ok(range)
    }

    pub(crate) fn arm_plan_for_axis(&self, side: usize) -> Result<ArmPlan> {
        // A shared range constrains only the axes that have arms. The
        // orthogonal center can have an unrelated unit or no unit.
        if self.errorbar_arms().is_some_and(|arms| {
            if side == 0 {
                arms.get_x().is_none()
            } else {
                arms.get_y().is_none()
            }
        }) {
            return Ok(ArmPlan::default());
        }
        let Some(selection) = self.errorbar_interval_selection(side) else {
            return Ok(ArmPlan::default());
        };
        self.slot_plan(selection, side)
    }

    fn slot_plan(&self, selection: &IntervalSelection, side: usize) -> Result<ArmPlan> {
        let mut plan = ArmPlan {
            drawn_domain: selection.get_domain() == IntervalDomain::Drawn,
            ..ArmPlan::default()
        };
        let rule = selection.get_rule();
        plan.slots = match rule {
            IntervalRule::Center(lo, hi) | IntervalRule::Intersects(lo, hi) => {
                let range = self.arm_range_on(selection, side, (*lo, *hi))?;
                plan.range = Some((range, matches!(rule, IntervalRule::Intersects(..))));
                None
            }
            IntervalRule::Mask(mask) => {
                self.check_arm_mask(mask)?;
                Some(collect_source(
                    (0..mask.len()).map(|i| Ok(mask.get(i).flatten().expect("checked mask"))),
                )?)
            }
            IntervalRule::SourceRows(ids) => {
                let rows = self.configured_source_rows()?.ok_or_else(|| {
                    Error::Data(
                        "interval_selection: source_rows requires explicit record IDs".into(),
                    )
                })?;
                let mut unmatched: HashSet<_> = ids.iter().copied().collect();
                let flags =
                    collect_source(rows.as_slice().iter().map(|id| Ok(unmatched.remove(id))))?;
                let all_ids = self
                    .payload
                    .panel_rows
                    .as_ref()
                    .map_or(Some(rows), |p| p.original_ids.as_ref());
                if let Some(all) = all_ids {
                    if let Some(id) = unmatched.iter().filter(|id| all.slot(**id).is_none()).min() {
                        return Err(Error::Data(
                            format!("interval_selection: unknown source row ID {id}").into(),
                        ));
                    }
                }
                Some(flags)
            }
            _ => Some(self.arm_slots(selection)?),
        };
        Ok(plan)
    }

    fn arm_range(
        &self,
        selection: &IntervalSelection,
        mut range: (f64, f64),
    ) -> Result<(f64, f64)> {
        if let Some(reference) = selection.get_reference_unit() {
            let source = self.interval_source_unit().ok_or_else(|| {
                Error::Data("interval_selection: measured range requires an estimate unit".into())
            })?;
            if !reference.same_representation(source) {
                range = reference
                    .converter_in(source, None)?
                    .convert_interval(range)?;
            }
        }
        if let Some(converter) = self.estimate_converter(self.interval_axis())? {
            range = converter.convert_interval(range)?;
        }
        Ok(range)
    }

    fn sample_cells(&self) -> bool {
        self.bar_input()
            .is_some_and(crate::plots::BarInput::is_samples)
    }

    fn check_arm_mask(&self, mask: &crate::BooleanValues) -> Result<()> {
        if self.sample_cells() {
            return Err(Error::Data("interval_selection: a sample mask cannot select summary cells; use cells or result indices".into()));
        }
        if mask.len() != self.row_count() {
            return Err(Error::Data(
                format!(
                    "interval_selection mask has length {}, expected {} observations",
                    mask.len(),
                    self.row_count()
                )
                .into(),
            ));
        }
        if mask.has_nulls() {
            for row in 0..mask.len() {
                crate::operation::check()?;
                if mask.get(row).flatten().is_none() {
                    return Err(Error::Data(
                        format!(
                            "interval_selection mask is null at original slot {}",
                            self.observation_slot(row)
                        )
                        .into(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn arm_plan(&self) -> Result<ArmPlan> {
        let Some(selection) = self.payload.interval_selection.as_ref() else {
            return Ok(ArmPlan::default());
        };
        if self.interval_bound_cols().is_none()
            && self.interval_bands().is_none()
            && self.bar_bound_cols().is_none()
            && self
                .bar_input()
                .and_then(crate::plots::BarInput::error_spec)
                .is_none()
            && !self.sample_cells()
        {
            return Err(Error::Data(
                "interval_selection requires a plot with interval bounds".into(),
            ));
        }
        let mut plan = ArmPlan {
            drawn_domain: selection.get_domain() == IntervalDomain::Drawn,
            ..ArmPlan::default()
        };
        let rule = selection.get_rule();
        plan.slots = match rule {
            IntervalRule::Center(lo, hi) | IntervalRule::Intersects(lo, hi) => {
                let range = self.arm_range(selection, (*lo, *hi))?;
                plan.range = Some((range, matches!(rule, IntervalRule::Intersects(..))));
                None
            }
            IntervalRule::Mask(mask) => {
                self.check_arm_mask(mask)?;
                Some(collect_source(
                    (0..mask.len()).map(|i| Ok(mask.get(i).flatten().expect("checked mask"))),
                )?)
            }
            IntervalRule::SourceRows(ids) => {
                if self.sample_cells() {
                    return Err(Error::Data("interval_selection: source_rows cannot select summary cells; use cells or result indices".into()));
                }
                let rows = self.configured_source_rows()?.ok_or_else(|| {
                    Error::Data(
                        "interval_selection: source_rows requires explicit record IDs".into(),
                    )
                })?;
                let mut unmatched: HashSet<_> = ids.iter().copied().collect();
                let flags =
                    collect_source(rows.as_slice().iter().map(|id| Ok(unmatched.remove(id))))?;
                let all_ids = self
                    .payload
                    .panel_rows
                    .as_ref()
                    .map_or(Some(rows), |p| p.original_ids.as_ref());
                if let Some(all) = all_ids {
                    if let Some(id) = unmatched.iter().filter(|id| all.slot(**id).is_none()).min() {
                        return Err(Error::Data(
                            format!("interval_selection: unknown source row ID {id}").into(),
                        ));
                    }
                }
                Some(flags)
            }
            _ => Some(self.arm_slots(selection)?),
        };
        Ok(plan)
    }

    fn arm_slots(&self, selection: &IntervalSelection) -> Result<Vec<bool>> {
        let aggregate = self.sample_cells();
        let series = self.legend_group_values();
        let per_series = selection.get_by_series();
        if per_series && series.is_none() {
            return Err(Error::Data(
                "interval_selection: by series requires a series or interaction group".into(),
            ));
        }
        let rule = selection.get_rule();
        let indices = match rule {
            IntervalRule::Indices(indices) => indices.iter().copied().collect::<HashSet<_>>(),
            _ => HashSet::new(),
        };
        let mut requested = match rule {
            IntervalRule::Cells(keys) if aggregate => keys.iter().collect::<HashSet<_>>(),
            IntervalRule::Cells(_) => {
                return Err(Error::Data(
                    "interval_selection: cells requires sample summaries".into(),
                ))
            }
            _ => HashSet::new(),
        };
        let facet = self.facet_spec();
        let dimensions = [
            facet.and_then(crate::layout::FacetSpec::row_values),
            facet.and_then(crate::layout::FacetSpec::column_values),
            facet.and_then(crate::layout::FacetSpec::wrap_values),
            self.automatic_axis_category_values(self.kind(), self.kind() == PlotKind::Bar),
            series,
        ];
        let mut seen = HashMap::<GroupKey, bool>::new();
        // Interaction traces are distinct for each observed (group, hue)
        // pair. Unified bar series have only the first component.
        let hue = self
            .legend_hue_values()
            .filter(|_| self.kind() == PlotKind::Interaction);
        let mut counts = HashMap::new();
        let mut length = 0;
        let flags = collect_source((0..self.row_count()).map(|row| {
            let cell = if aggregate {
                let key = GroupKey::tuple(collect_source(
                    dimensions.iter().flatten().map(|v| key_at(v, row)),
                )?);
                if let Some(&selected) = seen.get(&key) {
                    return Ok(selected);
                }
                Some(key)
            } else {
                None
            };
            let slot = if per_series {
                let group = series.map(|v| key_at(v, row)).transpose()?;
                let color = hue.map(|v| key_at(v, row)).transpose()?;
                let next = counts.entry((group, color)).or_insert(0_usize);
                *next += 1;
                *next - 1
            } else if aggregate {
                seen.len()
            } else {
                self.observation_slot(row)
            };
            length = length.max(slot.saturating_add(1));
            let selected = match rule {
                IntervalRule::Stride { start, stop, step } => {
                    slot >= *start
                        && stop.is_none_or(|end| slot < end)
                        && (slot - *start).is_multiple_of(step.get())
                }
                IntervalRule::Indices(_) => indices.contains(&slot),
                IntervalRule::Cells(_) => requested.remove(cell.as_ref().expect("aggregate key")),
                _ => unreachable!("positional and cell selectors only"),
            };
            if let Some(key) = cell {
                seen.insert(key, selected);
            }
            Ok(selected)
        }))?;
        if let IntervalRule::Cells(keys) = rule {
            if let Some(key) = keys.iter().find(|key| requested.contains(key)) {
                return Err(Error::Data(
                    format!("interval_selection: unknown result cell {:?}", key.keys()).into(),
                ));
            }
        }
        let limit = if aggregate || per_series {
            Some(length)
        } else {
            self.payload
                .panel_rows
                .as_ref()
                .map_or(Some(length), |p| p.original_len)
        };
        if let Some(length) = limit {
            if let Some(index) = indices.iter().filter(|&&i| i >= length).min() {
                return Err(Error::Data(
                    format!("interval_selection: slot {index} out of range for {length} slots")
                        .into(),
                ));
            }
        }
        Ok(flags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout::FacetSpec, plots::BarInput, NumericValues};

    #[test]
    fn cell_ordinals_and_keys_follow_first_occurrence_across_facets() -> Result<()> {
        let plot = Plot::bar(
            CategoryValues::new("category", ["B", "B", "A", "B", "B", "A"])?,
            BarInput::samples(NumericValues::new("value", [1., 2., 3., 4., 5., 6.])),
        )
        .series(CategoryValues::new(
            "series",
            ["s", "s", "t", "s", "s", "s"],
        )?)
        .facet(FacetSpec::column(CategoryValues::new(
            "site",
            ["N", "S", "S", "N", "S", "S"],
        )?));
        let selected = |rule: IntervalSelection| -> Result<Vec<usize>> {
            let plan = plot
                .clone()
                .interval_selection(rule)
                .description()
                .arm_plan()?;
            Ok((0..6).filter(|&i| plan.shows(i, 2., (1., 3.))).collect())
        };
        assert_eq!(
            selected(IntervalSelection::cells([GroupKey::tuple([
                "S".into(),
                "B".into(),
                "s".into()
            ])]))?,
            [1, 4]
        );
        assert_eq!(selected(IntervalSelection::indices([1]))?, [1, 4]);
        Ok(())
    }
}
