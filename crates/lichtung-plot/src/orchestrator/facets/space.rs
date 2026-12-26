//! Resolve scientific lengths before allocating pixels. A window belongs
//! to a registered occurrence, a track to its physical row or column.

use crate::coordinates::{scale::PiecewiseBreakMap, time::TemporalKind, AxisScale};
use crate::layout::kernel::{FeedbackKind, FeedbackRound, TrackSizing, TrackSpec};
use crate::orchestrator::{
    registration::PlotRegistration,
    root::{CanvasDomains, PreparedFacetTopology, Root},
};
use crate::spec::FacetSpace;
use crate::Error;

#[derive(PartialEq)]
enum Units {
    Numeric(AxisScale),
    Temporal(TemporalKind),
    Bands,
}

fn span(
    plot: &PlotRegistration<'_>,
    side: usize,
    window: (f64, f64),
    axis: &str,
    options: &crate::layout::panel::AuthoredAxisSpec,
) -> Result<(Units, f64), Error> {
    let source = &plot.axes.sources()[side];
    if let Some(time) = &source.temporal {
        if !options.scale.is_linear() || !options.breaks.is_empty() {
            return Err(Error::Data(
                format!("FacetSpace {axis} requires an unbroken linear temporal axis").into(),
            ));
        }
        // A continuous group slot can have fractional edges. Other temporal
        // producers have whole time units; their pixel clearance is not an
        // additional fraction of a day or nanosecond in the scientific span.
        let length = if source.positions.is_some() {
            time.geometry_span(window)?
        } else {
            let (lo, hi) = time.tick_bounds(window);
            #[expect(
                clippy::cast_precision_loss,
                reason = "subtract exact temporal endpoints first"
            )]
            let span = hi.abs_diff(lo) as f64;
            span
        };
        return Ok((Units::Temporal(time.kind), length));
    }
    if source.categories.is_some() {
        if !options.scale.is_linear() || !options.breaks.is_empty() {
            return Err(Error::Data(
                format!("FacetSpace {axis} requires uniform category bands").into(),
            ));
        }
        return Ok((Units::Bands, window.1 - window.0));
    }
    // Forest's logarithmic display extent is already expressed in exponents.
    let scale = if plot.resolved_forest_x(side) {
        &AxisScale::Linear
    } else {
        &options.scale
    };
    let length = if let Some(map) = PiecewiseBreakMap::build(window, scale, &options.breaks)? {
        map.visible_span()
    } else {
        let (lo, hi) = scale.validate_range(window, axis)?;
        hi - lo
    };
    let units = if plot.resolved_forest_x(side) {
        AxisScale::Log10
    } else {
        scale.clone()
    };
    Ok((Units::Numeric(units), length))
}

/// One comparison set per selected dimension, across all physical tracks.
#[derive(Default)]
pub(crate) struct SpanAxis {
    units: Option<Units>,
    literal: crate::orchestrator::registration::SharedUnit,
}

impl SpanAxis {
    pub(crate) fn include(
        &mut self,
        track: &mut TrackSpec,
        plot: &PlotRegistration<'_>,
        side: usize,
        groups: Option<&CanvasDomains>,
        feedback: Option<(f64, f64)>,
    ) -> Result<(), Error> {
        let name = ["x", "y"][side];
        if !plot.source.coordinates_spec().is_cartesian() {
            return Err(Error::Data(
                "FacetSpace requires separable Cartesian axes".into(),
            ));
        }
        if plot.family.as_ref().is_axisless() {
            return Err(Error::Data(
                format!(
                    "FacetSpace {name}: {} has no scientific span at {:?}",
                    plot.kind().name(),
                    plot.scope.panel_path()
                )
                .into(),
            ));
        }
        let axes = plot.axes.coordinate().ok_or_else(|| {
            Error::Data(
                format!(
                    "FacetSpace {name}: Matrix has no unique span at {:?}",
                    plot.scope.panel_path()
                )
                .into(),
            )
        })?;
        let window = if axes.sources()[side].canvas.is_some() {
            groups.expect("mounted range member").extent(plot, side)?
        } else {
            plot.facet_extent(side, feedback)?
        };
        let (options, _) = plot.local_ticks(side);
        let (unit, length) = span(plot, side, window, name, &options)?;
        if self.units.as_ref().is_some_and(|prior| *prior != unit) {
            return Err(Error::Data(format!(
                "FacetSpace {name} requires comparable axis kinds and scales; incompatible panel {:?}",
                plot.scope.panel_path()
            ).into()));
        }
        if !length.is_finite() || length <= 0. {
            return Err(Error::Data(
                format!(
                    "FacetSpace {name} requires a positive finite span at {:?}",
                    plot.scope.panel_path()
                )
                .into(),
            ));
        }
        self.literal.include(
            options.format.as_deref(),
            &plot.scope,
            ["FacetSpace x", "FacetSpace y"][side],
        )?;
        self.units = Some(unit);
        track.sizing = TrackSizing::Span;
        track.weight = track.weight.max(length);
        Ok(())
    }
}

pub(super) struct GridInputs<'a> {
    pub source: &'a crate::builder::PlotDescription,
    pub topology: &'a PreparedFacetTopology,
    pub minima: Vec<(f64, f64)>,
    // Only rail-bearing grids need a separate pre-rail body minimum.
    pub bodies: Option<Vec<(f64, f64)>>,
    pub columns: Vec<TrackSpec>,
    pub rows: Vec<TrackSpec>,
}

impl<'a> GridInputs<'a> {
    pub fn new(
        root: &'a Root<'_>,
        topology: &'a PreparedFacetTopology,
        theme: &crate::text::TextRequestContext<'_, '_>,
        round: &FeedbackRound,
    ) -> Result<Self, Error> {
        let mut minima = topology.body_minima(root, theme)?;
        let source = root.plot(&topology.shared_titles_from)?.source;
        let bodies = if source.has_rail_components() {
            let mut bodies = Vec::new();
            crate::data::source::reserve_source(&mut bodies, topology.producers.len())?;
            for ((_, id), hard) in topology.producers.iter().zip(&mut minima) {
                crate::operation::check()?;
                bodies.push(*hard);
                *hard =
                    crate::layout::rail::envelope(root.plot_intrinsic(id)?.rail_set())?.hard(*hard);
            }
            Some(bodies)
        } else {
            None
        };
        let mode = source
            .facet_spec()
            .map_or(FacetSpace::Equal, crate::spec::FacetSpec::get_space);
        let mut columns = axis(root, topology, round, 0, mode.columns())?;
        let mut rows = axis(root, topology, round, 1, mode.rows())?;
        for (cell, &(width, height)) in topology
            .empty
            .iter()
            .zip(&minima[topology.producers.len()..])
        {
            crate::operation::check()?;
            let column = &mut columns[cell.slot.0 % topology.columns];
            column.min = column.min.max(super::tracks::required(width)?);
            column.preferred = column.preferred.max(column.min);
            let row = &mut rows[cell.slot.0 / topology.columns];
            row.min = row.min.max(super::tracks::required(height)?);
            row.preferred = row.preferred.max(row.min);
        }
        Ok(Self {
            source,
            topology,
            minima,
            bodies,
            columns,
            rows,
        })
    }
}

fn axis(
    root: &Root<'_>,
    topology: &PreparedFacetTopology,
    round: &FeedbackRound,
    side: usize,
    weighted: bool,
) -> Result<Vec<TrackSpec>, Error> {
    let (count, kind) = if side == 0 {
        (topology.columns, FeedbackKind::AutomaticDomainX)
    } else {
        (topology.rows, FeedbackKind::AutomaticDomainY)
    };
    let mut specs = Vec::new();
    crate::data::source::reserve_source(&mut specs, count)?;
    specs.resize(
        count,
        TrackSpec {
            min: 0,
            preferred: 0,
            max: None,
            flexible: false,
            sizing: if weighted {
                TrackSizing::Span
            } else {
                TrackSizing::Legacy
            },
            weight: 0.,
        },
    );
    if !weighted {
        return Ok(specs);
    }

    let fixed = !topology.shared_axis_members[side].is_empty();
    let shared = if fixed {
        round.facet_feedback_domain(
            &root.plot(&topology.shared_titles_from)?.scope.address,
            kind,
        )
    } else {
        None
    };
    let mut spans = SpanAxis::default();
    for (slot, id) in &topology.producers {
        crate::operation::check()?;
        let plot = root.plot(id)?;
        let feedback = if fixed {
            shared
        } else {
            round.feedback_domain(&plot.scope.address, kind)
        };
        let index = if side == 0 {
            slot.0 % topology.columns
        } else {
            slot.0 / topology.columns
        };
        spans.include(
            &mut specs[index],
            plot,
            side,
            topology.canvas_domains.as_deref(),
            feedback,
        )?;
    }
    Ok(specs)
}
