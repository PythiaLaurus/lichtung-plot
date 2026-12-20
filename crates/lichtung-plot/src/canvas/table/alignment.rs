//! Column positions belong to the supplier. Only text requirements and
//! scale-space operands survive across trials, never pixel coordinates.
use super::{CellAt, Entry, Mount, TableSource};
use crate::{
    coordinates::{scale::PiecewiseBreakMap, AxisScale},
    data::source::collect_source,
    layout::{
        fit::{self, FitKind, PlanError},
        AuthoredAxisSpec, AxisSide, PixelRect, Projection,
    },
    orchestrator::registration::PlotRegistration,
    plots::table::ColumnAlignment,
    units::Converter,
    Error, Result,
};
use std::sync::Arc;

pub(super) struct Binding {
    request: Arc<ColumnAlignment>,
    pub supplier: usize,
    reversed: bool,
    physical: Option<Vec<f64>>,
    decreasing: bool,
}

impl Binding {
    pub(super) fn resolve(request: &Arc<ColumnAlignment>, mount: Mount<'_, '_>) -> Result<Self> {
        let (placements, index) = match mount {
            Mount::Root => {
                return Err(Error::Data(
                    "aligned table requires a Canvas grid or a horizontal Plot rail".into(),
                ))
            }
            Mount::Rail { host, .. } => {
                return Self::mounted(request, host.scope.id.slot, &host.local_ticks(0).0)
            }
            Mount::Grid {
                placements, index, ..
            } => (placements, index),
        };
        let [step] = request.panel.steps() else {
            return Err(Error::Data(
                format!(
                    "table alignment requires a direct grid plot, got {:?}",
                    request.panel
                )
                .into(),
            ));
        };
        let supplier = placements.resolve_step(step)?;
        let plot = placements.plot(supplier).ok_or_else(|| {
            Error::Data(
                format!(
                    "table target {:?} has no horizontal scientific projection",
                    request.panel
                )
                .into(),
            )
        })?;
        let track = |i| placements.footprint(i).map(|f| (f.column, f.column_span));
        if track(index).is_none() || track(index) != track(supplier) {
            return Err(Error::Data(
                "aligned table and supplier must occupy the same Canvas grid columns".into(),
            ));
        }
        let (spec, ..) =
            plot.effective_primary_axis_spec(0, None, &crate::layout::PanelPath::root());
        Self::mounted(request, supplier, &spec)
    }

    // Resolve on the operation's measured copy. Grid siblings and independent
    // rails may mount the same immutable table against different X targets.
    fn mounted(
        request: &Arc<ColumnAlignment>,
        supplier: usize,
        spec: &AuthoredAxisSpec,
    ) -> Result<Self> {
        let mut binding = Self {
            request: request.clone(),
            supplier,
            reversed: spec.reversed,
            physical: None,
            decreasing: false,
        };
        let Some(units) = &request.references else {
            return Ok(binding);
        };
        let target = spec.effective_unit().ok_or_else(|| {
            Error::Data(
                format!(
                    "table column 0 position in {} requires a physical x axis unit at {:?}",
                    units[0].expression(),
                    request.panel
                )
                .into(),
            )
        })?;
        let relation = spec.units.as_ref().and_then(|u| u.equivalency);
        let mut converter: Option<Converter> = None;
        let mut previous = None;
        let values = collect_source(units.iter().enumerate().map(|(i, unit)| {
            let context = |e: Error| {
                e.with_prefix(&format!(
                    "table column {i} position at {:?}, {} to x axis {}",
                    request.panel,
                    unit.expression(),
                    target.expression()
                ))
            };
            if converter.as_ref().is_none_or(|c| c.source() != unit) {
                converter = Some(unit.converter_in(target, relation).map_err(context)?);
            }
            let convert = converter.as_ref().expect("compiled position conversion");
            let value = convert
                .convert(
                    request.positions[i]
                        .as_numeric()
                        .expect("validated physical position"),
                )
                .map_err(context)?;
            if i == 0 {
                binding.decreasing = convert.is_decreasing();
            }
            if binding.decreasing != convert.is_decreasing()
                || previous.replace(value).is_some_and(|last| {
                    if binding.decreasing {
                        last <= value
                    } else {
                        last >= value
                    }
                })
            {
                return Err(context(Error::Data(
                    "converted positions must be strictly ordered".into(),
                )));
            }
            Ok(value)
        }))?;
        binding.physical = Some(values);
        Ok(binding)
    }

    pub(super) fn order(&self, entries: &mut [Entry], columns: usize) {
        for cell in entries {
            if let Some(c) = cell.owner.at.axes().1 {
                if self.reversed != self.decreasing {
                    cell.column = columns - c - cell.span[1];
                }
            }
        }
    }

    fn positions(&self, plot: &PlotRegistration<'_>) -> Result<Vec<f64>> {
        let request = &self.request;
        let axes = plot
            .axes
            .coordinate()
            .filter(|_| {
                plot.source.coordinates_spec().is_cartesian()
                    && plot.primary_has_domain(0)
                    && crate::layout::interior::InteriorRoute::classify(plot.kind())
                        .supports_primary_axis_components()
            })
            .ok_or_else(|| {
                Error::Data(
                    format!(
                        "table target {:?} has no separable horizontal scientific projection",
                        request.panel
                    )
                    .into(),
                )
            })?;
        if axes.categories(0).is_some() {
            return Err(Error::Data(
                "table axis positions require a continuous or temporal x axis, got categorical"
                    .into(),
            ));
        }
        let temporal = axes.sources()[0].temporal.as_ref();
        if request.positions[0].temporal_kind() != temporal.map(|t| t.kind) {
            return Err(Error::Data(
                format!(
                    "table positions have type {}, but x axis is {}",
                    request.positions[0].type_name(),
                    temporal.map_or("numeric", |t| t.kind.label())
                )
                .into(),
            ));
        }
        let (policy, _) = plot.effective_ticks(0);
        if let (Some(unit), Some(axis)) = (
            &request.unit,
            policy
                .format
                .as_ref()
                .and_then(|f| f.unit_reference())
                .filter(|u| !u.is_empty()),
        ) {
            if unit != axis {
                return Err(Error::Data(
                    format!(
                        "table position unit {unit:?} conflicts with x axis unit {axis:?} at {:?}",
                        request.panel
                    )
                    .into(),
                ));
            }
        }
        let (spec, _) = plot.local_ticks(0);
        let forest = axes.logarithmic();
        // Complete structural and break checks before invoking any user scale.
        collect_source(request.positions.iter().enumerate().map(|(i, p)| {
            let value = if let Some(t) = temporal {
                t.to_display(p.exact_temporal().expect("checked temporal kind"))?
            } else {
                let n = self.physical.as_ref().map_or_else(
                    || p.as_numeric().expect("checked numeric axis"),
                    |values| values[i],
                );
                if forest {
                    AxisScale::Log10.forward(n)?
                } else {
                    n
                }
            };
            if spec.breaks.iter().any(|b| b.contains_open(value)) {
                return Err(Error::Data(
                    format!(
                        "table column {i} position {p:?} lies inside an open x axis break at {:?}",
                        request.panel
                    )
                    .into(),
                ));
            }
            Ok(value)
        }))
    }

    fn operands(&self, plot: &PlotRegistration<'_>) -> Result<(Vec<f64>, Vec<f64>)> {
        let mut raw = self.positions(plot)?;
        if self.decreasing {
            raw.reverse();
        }
        let (spec, _) = plot.local_ticks(0);
        let axes = &plot.axes;
        let forest = axes.logarithmic();
        let scale = if forest {
            &AxisScale::Linear
        } else {
            &spec.scale
        };
        let mut scaled = collect_source(raw.iter().map(|&v| scale.forward(v)))?;
        // Only the intrinsic preference needs fractions of the trained extent.
        // The final window, direction, gaps and rounding come from the plot plan.
        let range = spec
            .window
            .filter(|_| !forest)
            .map_or(axes.ranges()[0], crate::layout::RawWindow::pair);
        let bound = |v: f64| match raw.binary_search_by(|x| x.total_cmp(&v)) {
            Ok(i) => Ok(scaled[i]),
            Err(_) => scale.forward(v),
        };
        let domain = (bound(range.0)?, bound(range.1)?);
        let breaks = PiecewiseBreakMap::build(range, scale, &spec.breaks)?;
        if self.reversed {
            scaled.reverse();
        }
        let fractions = collect_source(scaled.iter().map(|&s| {
            let f = breaks
                .as_ref()
                .and_then(|m| m.project_scaled(s))
                .unwrap_or_else(|| crate::numeric::mapping::linear_fraction(domain, s));
            Ok(if self.reversed { 1. - f } else { f })
        }))?;
        Ok((scaled, fractions))
    }
}

pub(in crate::canvas) struct Columns {
    pub supplier: usize,
    scaled: Vec<f64>,
    header: Option<f64>,
    pub overhang: [f64; 2],
    pub minimum: f64,
    pub preferred: f64,
}

impl Columns {
    pub(super) fn prepare(
        binding: &Binding,
        plot: &PlotRegistration<'_>,
        source: &TableSource,
        widths: &[(i64, i64)],
    ) -> Result<Self> {
        let (scaled, fractions) = binding.operands(plot)?;
        let offset = source.columns.len() - scaled.len();
        let mut header = 0_f64;
        let mut overhang = [0_f64; 2];
        let mut span = [0_f64; 2];
        for (cell, &(hard, preferred)) in source.entries.iter().zip(widths) {
            crate::operation::check()?;
            if matches!(cell.owner.at, CellAt::RowHeader(_)) {
                header = header.max(super::pixels(preferred));
                continue;
            }
            let first = cell.column - offset;
            let last = first + cell.span[1] - 1;
            // The anchor of a span is halfway between its endpoint anchors.
            // A midpoint boundary is half the distance to the opposite
            // endpoint's outside neighbor. Solve each half independently.
            let gaps = [
                first.checked_sub(1).map(|i| fractions[last] - fractions[i]),
                fractions.get(last + 1).map(|f| f - fractions[first]),
            ];
            let padding = [&cell.padding.left, &cell.padding.right];
            for (size, width) in span.iter_mut().zip([hard, preferred]) {
                let half = super::pixels(width) / 2.;
                for (side, gap) in gaps.into_iter().enumerate() {
                    let need = crate::theme::composition::hard(&padding[side].add_pixels(half)?)?;
                    if let Some(gap) = gap {
                        if gap > 0. {
                            *size = size.max(2. * need / gap);
                        }
                    } else {
                        overhang[side] = overhang[side].max(need);
                    }
                }
            }
        }
        overhang[0] += header;
        Ok(Self {
            supplier: binding.supplier,
            scaled,
            header: (offset > 0).then_some(header),
            overhang,
            minimum: span[0],
            preferred: span[1],
        })
    }

    pub(super) fn project(
        &self,
        projection: &Projection,
        outer: PixelRect,
        source: &TableSource,
    ) -> std::result::Result<Partition, PlanError> {
        projection.precheck_primary_axis(AxisSide::Bottom, "table x")?;
        let domain = projection.axis_mapping(AxisSide::Bottom).scaled_range;
        let anchors = collect_source(self.scaled.iter().map(|&s| {
            if s < domain.0 || s > domain.1 {
                return Err(Error::Data(
                    format!(
                        "table column position {s} outside the visible x axis window {domain:?}"
                    )
                    .into(),
                ));
            }
            Ok(projection.try_project_scaled_axis(AxisSide::Bottom, s)? - outer.x0)
        }))?;
        let mut edges = Vec::new();
        fit::reserve(&mut edges, source.columns.len() + 1, "aligned table edges")?;
        edges.push(0.);
        if let Some(header) = self.header {
            edges.push(header);
        }
        for pair in anchors.windows(2) {
            if pair[0] >= pair[1] {
                return Err(source
                    .scope
                    .failure(
                        FitKind::TrackOrResidual,
                        "table positions coincide on the assigned x axis",
                    )
                    .into());
            }
            edges.push(f64::midpoint(pair[0], pair[1]));
        }
        edges.push(outer.width());
        Ok(Partition { edges, anchors })
    }
}

pub(super) struct Partition {
    pub edges: Vec<f64>,
    pub anchors: Vec<f64>,
}

impl Partition {
    // Padding and border clearance are asymmetric. Only the interval about
    // the projected anchor that fits on BOTH sides is available for text.
    pub(super) fn region(
        &self,
        cell: &Entry,
        rect: PixelRect,
        origin: f64,
    ) -> std::result::Result<PixelRect, PlanError> {
        let mut inner = cell.padding.inset(rect)?;
        if !self.anchors.is_empty() && cell.owner.at.axes().1.is_some() {
            let first = cell.column - (self.edges.len() - 1 - self.anchors.len());
            let anchor =
                origin + f64::midpoint(self.anchors[first], self.anchors[first + cell.span[1] - 1]);
            let radius = (anchor - inner.x0).min(inner.x1 - anchor);
            if radius < 0. {
                return Err(cell
                    .scope
                    .failure(
                        FitKind::TrackOrResidual,
                        "table column has no clearance around its scientific anchor",
                    )
                    .into());
            }
            inner.x0 = anchor - radius;
            inner.x1 = anchor + radius;
        }
        Ok(inner)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        coordinates::{AxisInterval, AxisRef, AxisScale},
        data::{TimeValues, Timestamp},
        formatting::{NumericUnit, NumericUnitPlacement},
        layout::{Insets, Length, RectRef, TrackSize},
        plots::Cell,
        Canvas, NumericFormat, NumericValues, Plot, Result, Theme,
    };

    #[test]
    fn physical_columns_keep_their_fraction_across_target_changes_and_frozen_plans() -> Result<()> {
        use crate::units::Quantity;
        let table = Plot::table([["left", "sample", "right"]])?
            .align_columns("clock", AxisRef::X, [0., 2., 10.])?
            .column_position_reference("s")?;
        let typed = table.clone().align_columns(
            "clock",
            AxisRef::X,
            [
                Quantity::new(0., "s")?,
                Quantity::new(2000., "ms")?,
                Quantity::new(10., "s")?,
            ],
        )?;
        let clock = Plot::line(
            NumericValues::new("time", [0., 10000.]),
            NumericValues::new("v", [0., 1.]),
        )
        .x_unit("ms")?
        .x_limits(0., 10000.);
        let mount = |plot: Plot<crate::kind::Line>, t: &Plot<crate::kind::Table>| {
            Canvas::grid(2, 1)?
                .panel(1, 0, t)?
                .panel(0, 0, plot)?
                .name_panel(0, 0, "clock")?
                .preflight_plan()
        };
        let first = mount(clock.clone(), &table)?;
        let next = mount(clock.clone().x_target_unit("s")?, &table)?;
        let last = mount(clock.x_target_unit("us")?.x_reversed(true), &typed)?;
        for (scene, fraction) in [(&first, 0.2), (&next, 0.2), (&last, 0.8)] {
            let rect = scene
                .plan()
                .layout_report
                .as_ref()
                .unwrap()
                .rect(&RectRef::plot_area("clock"))?;
            let texts = scene.plan().retained_text();
            let (placed, _) = texts.iter().find(|(_, t)| t.source == "sample").unwrap();
            assert!(
                (placed.0.center.value().x - rect.left() - fraction * rect.width()).abs() < 0.002
            );
        }
        assert_eq!(
            typed.get_column_position_references().unwrap()[1].expression(),
            "ms"
        );
        Ok(())
    }

    #[test]
    fn physical_positions_convert_before_breaks_and_do_not_read_literal_units() -> Result<()> {
        let table = Plot::table([["first", "sample", "last"]])?.align_columns(
            (0, 0),
            AxisRef::X,
            [0., 2., 10.],
        )?;
        let seconds = table.clone().column_position_reference("s")?;
        let clock = Plot::line(
            NumericValues::new("time", [0., 10000.]),
            NumericValues::new("value", [0., 1.]),
        )
        .x_unit("ms")?
        .x_limits(0., 10000.)
        .y_limits(0., 1.);
        let broken = clock.x_breaks([AxisInterval::open(1000., 3000.)?])?;
        let page = Canvas::grid(2, 1)?.panel(0, 0, broken)?;
        let err = page
            .clone()
            .panel(1, 0, &seconds)?
            .preflight()
            .unwrap_err()
            .to_string();
        assert!(err.contains("column 1") && err.contains("break"), "{err}");
        let wrong = table.clone().column_position_reference("kg")?;
        let err = page
            .panel(1, 0, wrong)?
            .preflight()
            .unwrap_err()
            .to_string();
        for detail in ["column 0", "kg", "ms", "x axis"] {
            assert!(err.contains(detail), "{err}");
        }
        // A parseable tick label alone must never supply a physical reference.
        let fmt = NumericFormat::default()
            .unit(Some(NumericUnit::new("s", NumericUnitPlacement::PerLabel)))?;
        let bare = Plot::drawing()
            .x_limits(0., 10.)
            .y_limits(0., 1.)
            .x_tick_format(fmt);
        let plain = Canvas::grid(2, 1)?.panel(0, 0, bare)?;
        assert!(plain.clone().panel(1, 0, &seconds)?.preflight().is_err());
        plain
            .panel(1, 0, table.column_position_unit("s")?)?
            .preflight()?;
        Ok(())
    }

    #[test]
    fn decreasing_physical_relation_preserves_column_identity_on_a_plot_rail() -> Result<()> {
        use crate::{
            coordinates::AxisSide,
            layout::{ComponentOptions, PanelPath},
            orchestrator::{plan_scene, root::RootSource},
            units::Equivalency,
        };
        let table = Plot::table([["slow", "fast"]])?
            .align_columns(PanelPath::root(), AxisRef::X, [1., 2.])?
            .column_position_reference("s")?;
        let clock = Plot::line(
            NumericValues::new("period", [1., 2.]),
            NumericValues::new("v", [0., 1.]),
        )
        .x_unit("s")?
        .x_limits(1., 2.)
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .component_with(table, ComponentOptions::side(AxisSide::Bottom))?;
        let scene = plan_scene(RootSource::Plot(clock.description()))?;
        let rect = scene
            .plan()
            .layout_report
            .as_ref()
            .unwrap()
            .rect(&RectRef::plot_area(PanelPath::root()))?;
        let texts = scene.plan().retained_text();
        for (label, fraction) in [("slow", 1.), ("fast", 0.)] {
            let (placed, _) = texts.iter().find(|(_, t)| t.source == label).unwrap();
            assert!(
                (placed.0.center.value().x - rect.left() - fraction * rect.width()).abs() < 0.002
            );
        }
        Ok(())
    }

    #[test]
    fn measured_columns_follow_the_plot_despite_header_and_unequal_midpoints() -> Result<()> {
        // Force an exact left band with authored header clearance, independent
        // of glyph metrics. The 200 px grid track is the axis, not the table.
        let base = Theme::publication();
        let comp = base.composition().clone().root_padding(Insets::zero())?;
        let table = Plot::table([[12, 45, 789]])?
            .column_headers([
                Cell::missing().padding(Insets::zero().left(Length::px(40.)?)),
                Cell::new("B"),
                Cell::new("C"),
            ])?
            .align_columns("curve", AxisRef::X, [0., 2., 10.])?;
        let scene = Canvas::grid(2, 1)?
            .theme(base.customize().composition(comp).build()?)
            .column_track(0, TrackSize::fixed(200.)?)?
            .panel(1, 0, table)?
            .panel(0, 0, Plot::drawing().x_limits(0., 10.).y_limits(0., 1.))?
            .name_panel(0, 0, "curve")?
            .preflight_plan()?;
        let report = scene.plan().layout_report.as_ref().unwrap();
        let area = report.rect(&RectRef::plot_area("curve"))?;
        let table = report.rect(&RectRef::panel((1, 0)))?;
        assert!(
            (area.width() - 200.).abs() < 0.001 && (area.left() - 40.).abs() < 0.001,
            "{area:?}"
        );
        assert!(
            table.left() < area.left() && table.left() + table.width() > area.left() + area.width()
        );
        let texts = scene.plan().retained_text();
        for (label, expected) in [("12", 40.), ("45", 80.), ("B", 80.), ("789", 240.)] {
            let (placed, _) = texts.iter().find(|(_, t)| t.source == label).unwrap();
            let x = placed.0.center.value().x;
            assert!((x - expected).abs() < 0.002, "{label}: {x}, {area:?}");
        }
        Ok(())
    }

    #[test]
    fn positions_use_the_supplier_type_and_reject_gaps_and_conflicting_units() -> Result<()> {
        let table = Plot::table([["alpha", "beta", "gamma"]])?
            .row_headers(["Participants under observation"])?;
        assert!(table
            .clone()
            .align_columns((0, 0), AxisRef::Y, [0., 2., 10.])
            .is_err());
        let times = |i| Timestamp::from_unix_ns(1_844_993_112_999_999_993_i128 + i);
        let plot = Plot::line(
            TimeValues::new("clock", [times(0)?, times(10)?])?,
            NumericValues::new("y", [0., 1.]),
        )
        .x_limits(times(0)?, times(10)?)
        .x_reversed(true);
        let page = Canvas::grid(2, 1)?.panel(0, 0, plot)?;
        let numeric = table
            .clone()
            .align_columns((0, 0), AxisRef::X, [0., 2., 10.])?;
        let err = page.clone().panel(1, 0, &numeric)?.preflight().unwrap_err();
        assert!(err.to_string().contains("instant"), "{err}");
        let scene = page
            .panel(
                1,
                0,
                table.align_columns((0, 0), AxisRef::X, [times(0)?, times(2)?, times(10)?])?,
            )?
            .preflight_plan()?;
        let area = scene
            .plan()
            .layout_report
            .as_ref()
            .unwrap()
            .rect(&RectRef::plot_area((0, 0)))?;
        let (placed, _) = scene
            .plan()
            .retained_text()
            .into_iter()
            .find(|(_, t)| t.source == "beta")
            .unwrap();
        assert!((placed.0.center.value().x - area.left() - 0.8 * area.width()).abs() < 0.002);
        let plot = Plot::drawing().x_limits(0., 10.).y_limits(0., 1.);
        let err = Canvas::grid(2, 1)?
            .panel(0, 0, plot.clone().x_breaks([AxisInterval::open(1., 3.)?])?)?
            .panel(1, 0, &numeric)?
            .preflight()
            .unwrap_err();
        assert!(
            err.to_string().contains("break") && err.to_string().contains("column 1"),
            "{err}"
        );
        let fmt = NumericFormat::default()
            .unit(Some(NumericUnit::new("ms", NumericUnitPlacement::PerLabel)))?;
        let err = Canvas::grid(2, 1)?
            .panel(0, 0, plot.x_tick_format(fmt))?
            .panel(1, 0, numeric.column_position_unit("seconds")?)?
            .preflight()
            .unwrap_err();
        assert!(
            err.to_string().contains("ms") && err.to_string().contains("seconds"),
            "{err}"
        );
        Ok(())
    }

    #[test]
    fn trials_reuse_scaled_operands_and_wrap_within_the_narrower_half_interval() -> Result<()> {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let middle = 2.123_f64;
        let scale = AxisScale::function(
            move |x| {
                if x.to_bits() == middle.to_bits() {
                    count.fetch_add(1, Ordering::Relaxed);
                }
                Ok(x)
            },
            Ok,
        );
        let plot = Plot::line(
            NumericValues::new("x", [0., 10.]),
            NumericValues::new("y", [1., 2.]),
        )
        .x_limits(0., 10.)
        .x_scale(scale);
        let table = Plot::table([["a", "one two six", "b"]])?.align_columns(
            (0, 0),
            AxisRef::X,
            [0., middle, 10.],
        )?;
        let scene = Canvas::grid(2, 1)?
            .column_track(0, TrackSize::fixed(240.)?)?
            .panel(0, 0, plot)?
            .panel(1, 0, table)?
            .preflight_plan()?;
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        let (placed, _) = scene
            .plan()
            .retained_text()
            .into_iter()
            .find(|(_, t)| t.source == "one two six")
            .unwrap();
        assert!(placed.0.lines.len() > 1);
        Ok(())
    }
}
