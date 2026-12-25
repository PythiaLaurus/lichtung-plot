//! Numeric histograms with independent sample populations and per-group marks.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::alpha::{
    marks::{fill_ink_outset, line_style},
    AlphaTarget, AlphaUnitKind, ResolvedAlpha,
};
use crate::data::PlotData;
use crate::geometry::finite;
use crate::stats::{BinClosure, Cumulative};
use crate::{Error, NumericValues};

use crate::layout::interior::MeasuredCoordinateMarks;
use crate::render::backend::{with_clip, Backend, FillStyle, LineStyle, Point2D};
use crate::spec::{
    HistogramBins, HistogramComposite, HistogramElement, HistogramKde, HistogramStat, KdeOverlay,
    PlotMeasureContext,
};
#[cfg(test)]
use crate::Plot;

use crate::plots::{distribution_units::Measure, HistogramGeometry};

mod accumulate;
mod colors;
mod element;
mod groups;
mod layer;
pub(crate) use layer::LayerPlan;
pub(crate) mod mass;
mod measure;
mod overlay;
mod placement;
mod population;
pub(crate) use population::Plan;
mod result;
mod space;
mod spacing;
mod units;
pub use result::HistogramResult;
pub(crate) use units::BinUnits;

const MAX_AUTO_BINS: usize = 512;
const MAX_EXPLICIT_BINS: usize = HistogramBins::MAX_BINS;
const KDE_GRID_POINTS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Bin {
    lower: f64,
    upper: f64,
    height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct KdePoint {
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RugSegment {
    x: f64,
    baseline: f64,
    top: f64,
}

type BinRows = std::sync::Arc<[Option<std::sync::Arc<crate::data::SourceRows>>]>;

#[derive(Debug)]
pub(crate) struct HistogramSemantics {
    pub(crate) source_ranges: [(f64, f64); 2],
    series: Vec<Series>,
}

#[derive(Debug)]
struct Series {
    identity: crate::data::CollectivePair,
    source_ranges: [(f64, f64); 2],
    bins: Vec<Bin>,
    // The original support is needed only if the display changes coordinates.
    source_edges: Option<Vec<f64>>,
    bodies: Option<Vec<placement::Body>>,
    bin_alphas: Vec<Option<ResolvedAlpha>>,
    curve: Option<Vec<KdePoint>>,
    curve_alpha: Option<ResolvedAlpha>,
    rugs: Vec<RugSegment>,
    composite_slots: Vec<usize>,
    contributions: Option<HistogramContributions>,
    bin_rows: Option<BinRows>,
    kde_bandwidth: Option<f64>,
    measure: Option<Box<Measure>>,
    cumulative: Cumulative,
    supplied_original: Option<(HistogramStat, NumericValues)>,
    mass_unit: Option<crate::units::Unit>,
    height_unit: Option<crate::units::Unit>,
    // Preserve the scaled difference independently of the rounded endpoints.
    measured_widths: Option<Vec<f64>>,
    statistical_edges: Option<std::sync::Arc<space::LogGrid>>,
    bin_measure: crate::stats::BinMeasure,
    kde_overlay: Option<KdeOverlay>,
    kde_scale: Option<f64>,
    raw_kde: Option<Vec<KdePoint>>,
    kde_internal: bool,
}

pub(crate) fn intrinsic_body_minimum(
    registered: Option<&crate::orchestrator::registration::PlotRegistration<'_>>,
    theme: &crate::text::TextRequestContext<'_, '_>,
) -> Result<(f64, f64), Error> {
    let registered = registered
        .ok_or_else(|| Error::Render("Histogram intrinsic requires root-prepared bins".into()))?;
    let crate::orchestrator::registration::FamilyRef::Histogram(prepared) =
        registered.family.as_ref()
    else {
        return Err(Error::Render(
            "Histogram intrinsic requires root-prepared bins".into(),
        ));
    };
    if prepared.primary_mark_count() == 0 {
        return Err(Error::Render(
            "Histogram has no prepared primary bins".into(),
        ));
    }
    let bin_span = match registered.source.histogram_element_spec() {
        HistogramElement::Bars => {
            let style = theme
                .marks
                .get_fills()
                .get_bodies()
                .get_histogram_bin()
                .backend_style((0, 0, 0));
            let fill = fill_ink_outset(
                &style,
                prepared
                    .series
                    .iter()
                    .flat_map(|s| s.bin_alphas.iter().copied()),
            )?;
            fill.0.max(fill.1) + 1.0 / 1024.0
        }
        HistogramElement::Step | HistogramElement::FrequencyPolygon => {
            let base = theme
                .marks
                .get_data_lines()
                .get_density_line()
                .backend_style((0, 0, 0));
            let mut max_width = 0.0_f64;
            for alpha in prepared
                .series
                .iter()
                .flat_map(|s| s.bin_alphas.iter().copied())
            {
                max_width = max_width.max(crate::render::geometry::line_ink_width(&line_style(
                    alpha,
                    base.clone(),
                ))?);
            }
            max_width
        }
    };
    let curve = if let Some(series) = prepared
        .series
        .iter()
        .find(|s| s.curve.as_ref().is_some_and(|p| p.len() >= 2))
    {
        crate::render::geometry::line_ink_width(&line_style(
            series.curve_alpha,
            theme
                .marks
                .get_strokes()
                .get_curves()
                .get_histogram_curve()
                .backend_style(),
        ))?
    } else {
        0.0
    };
    let rug = if prepared.series.iter().all(|s| s.rugs.is_empty()) {
        0.0
    } else {
        crate::render::geometry::line_ink_width(
            &theme
                .marks
                .get_strokes()
                .get_curves()
                .get_histogram_rug()
                .backend_style(),
        )?
    };
    let span = bin_span.max(curve).max(rug);
    let raw_windows = registered.raw_windows();
    Ok((
        if raw_windows[0].is_none() { span } else { 0.0 },
        if raw_windows[1].is_none() { span } else { 0.0 },
    ))
}

impl HistogramSemantics {
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        use crate::decorations::legend::alpha::{AlphaGlyphRole, AlphaUnit};
        let element = chart.histogram_element_spec();
        let fill = theme.marks.get_fills().get_bodies().get_histogram_bin();
        let line = theme.marks.get_data_lines().get_density_line();
        for series in &self.series {
            for (index, &alpha) in series.bin_alphas.iter().enumerate() {
                let identity = AlphaUnit::bin(series.member_bounds(index));
                match element {
                    HistogramElement::Bars => {
                        guide.fill(
                            AlphaGlyphRole::Fill,
                            AlphaUnitKind::Bin,
                            identity,
                            alpha,
                            fill.backend_style((0, 0, 0)),
                            fill.get_outline()
                                .is_some_and(|outline| outline.mapped_width().is_some()),
                        )?;
                    }
                    HistogramElement::Step | HistogramElement::FrequencyPolygon => {
                        guide.line_for_target(
                            AlphaTarget::Fill,
                            AlphaGlyphRole::Line,
                            AlphaUnitKind::Bin,
                            identity,
                            alpha,
                            line.backend_style((0, 0, 0)),
                            false,
                        )?;
                    }
                }
            }
            if series.curve.as_ref().is_some_and(|curve| curve.len() >= 2) {
                guide.line(
                    AlphaGlyphRole::Line,
                    AlphaUnitKind::Single,
                    AlphaUnit::Single,
                    series.curve_alpha,
                    theme
                        .marks
                        .get_strokes()
                        .get_curves()
                        .get_histogram_curve()
                        .backend_style(),
                    false,
                )?;
            }
        }
        Ok(())
    }
}
impl Series {
    fn member_bounds(&self, index: usize) -> (f64, f64) {
        let Some(edges) = &self.source_edges else {
            let bin = &self.bins[index];
            return (bin.lower, bin.upper);
        };
        let i = if self.decreasing() {
            self.bins.len() - 1 - index
        } else {
            index
        };
        (edges[i], edges[i + 1])
    }

    #[expect(
        clippy::too_many_lines,
        reason = "preserve the original bin, KDE, rug and seed production order"
    )]
    fn new(
        source: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        owner: &crate::theme::Theme,
        plan: Option<&Plan>,
        groups::Sample {
            identity,
            mut values,
            slots,
        }: groups::Sample,
    ) -> Result<Self, Error> {
        let curve_alpha = source
            .prepare_alpha(AlphaTarget::Line, AlphaUnitKind::Single, &[])?
            .single()?;
        let mut contributions = None;
        let mut bin_rows: Option<BinRows> = None;
        let mut kde_bandwidth = None;
        let mut composite_slots = Vec::new();
        let cumulative = source.payload.histogram_cumulative;
        let overlay = source.histogram_kde_overlay_spec();
        let mut supplied_original = None;
        let mut statistical_edges = None;
        let bin_measure = source.histogram_bin_measure();
        let measure = Measure::new(source, 0)?;
        let convert_edges = measure
            .as_ref()
            .is_some_and(|m| !m.position.source().same_representation(m.position.target()));
        let mut source_edges = None;
        let mass_unit = source.histogram_mass_unit()?.filter(|_| {
            measure.is_some() || source.per_decade() || source.histogram_has_mass_unit()
        });
        let mut height_unit = measure.as_ref().map(|m| m.height.target().clone());
        let mut prepared_kde: Option<overlay::PreparedKde> = None;
        let mut kde_internal = false;
        let mut source_widths: Option<Vec<f64>> = None;
        let mut raw_geometry_heights: Option<(HistogramStat, Vec<f64>)> = None;
        let mut sample_masses: Option<(mass::Total, mass::Total)> = None;
        let mut rug_values_for_overlay: Option<Vec<f64>> = None;
        let (mut range, mut bins, mut curve, mut rugs) = if let Some(input) =
            source.histogram_geometry_input()
        {
            input.validate_resupply()?;
            let input = measure::author_geometry(source, input, measure.as_deref())?;
            let range = if overlay.is_some() {
                input.validate_with_overlay(true)?
            } else {
                input.validate()?
            };
            if overlay.is_some() && input.get_kde().is_none() {
                return Err(Error::Data(
                    "histogram: kde_overlay requires a supplied KDE curve on geometry".into(),
                ));
            }
            let raw_bins = supplied_bins(input.get_bins())?;
            let raw_heights =
                crate::data::source::collect_source(raw_bins.iter().map(|bin| Ok(bin.height)))?;
            let stat = input.get_bins().bin_stat();
            raw_geometry_heights = Some((stat, raw_heights));
            if bin_measure == crate::stats::BinMeasure::Transformed {
                source_widths = Some(supplied_decade_widths(input.get_bins())?);
            }
            let mut bins = raw_bins;
            if cumulative != Cumulative::Off {
                if data.source_resources().captures_results() {
                    supplied_original = Some((
                        stat,
                        measure::original_heights(source, measure.as_deref(), &input, &bins)?,
                    ));
                }
                accumulate::integrate(
                    &mut bins,
                    stat,
                    cumulative,
                    input.get_bins().decade_widths(),
                )?;
            }
            let source_curve = input
                .get_kde()
                .and_then(HistogramKde::get_precomputed)
                .map(|(x, y)| overlay::supplied_curve(x, y))
                .transpose()?;
            let rugs = input
                .get_rug()
                .map(supplied_rugs)
                .transpose()?
                .unwrap_or_default();
            if overlay.is_some() {
                let source_curve = source_curve
                    .ok_or_else(|| Error::Data("histogram: missing supplied KDE curve".into()))?;
                let edges = bin_edges(&bins)?;
                prepared_kde = Some(overlay::prepare_supplied_kde(
                    source_curve,
                    &edges,
                    source.per_decade(),
                    overlay,
                    cumulative,
                )?);
                source_edges = convert_edges.then_some(edges);
                (range, bins, None, rugs)
            } else {
                if convert_edges {
                    source_edges = Some(bin_edges(&bins)?);
                }
                (range, bins, source_curve, rugs)
            }
        } else {
            let pick_sets = source.input_ref().sample_sets().is_some()
                && data.source_resources().pick_collector.is_some();
            let pick_ids = source
                .source_row_map()
                .filter(|_| data.source_resources().pick_collector.is_some());
            let weights = source
                .payload
                .input
                .distribution_weights()
                .map(|w| {
                    crate::data::source::collect_source((0..values.len()).map(|i| {
                        let slot = slots[i];
                        w.get(slot).flatten().ok_or_else(|| {
                            Error::Data(format!("histogram: missing weight at slot {slot}").into())
                        })
                    }))
                })
                .transpose()?;
            // The shared plan checks observations before partitioning. A
            // local grid instead has the original slots of this sample.
            if plan.is_none() && matches!(source.histogram_bins_spec(), HistogramBins::Integers) {
                for (&value, &slot) in values.iter().zip(&slots) {
                    crate::operation::check()?;
                    spacing::check_integer(
                        value,
                        crate::data::ObservationLocation::from_source(source, slot),
                    )?;
                }
            }
            let population = plan
                .filter(|_| !values.is_empty())
                .map(|p| p.resolve(slots[0]));
            statistical_edges = population.and_then(|p| p.edges.transformed.clone());
            let mut prepared = prepare_histogram(
                &values,
                weights.as_deref(),
                source.histogram_bins_spec(),
                BinPolicy {
                    stat: source.histogram_stat_spec(),
                    cumulative,
                    closure: source.payload.histogram_bin_closure,
                },
                data.source_resources().captures_results() || pick_ids.is_some() || pick_sets,
                population,
            )?;
            if let Some(membership) = &mut prepared.contributions {
                membership.restore_slots(&slots)?;
            }
            if let (Some(ids), Some(membership)) = (pick_ids, &prepared.contributions) {
                // Consume the actual bin reducer's row partition, before display
                // clipping. A bin ordinal is not a source observation slot.
                bin_rows = Some(
                    crate::data::source::collect_source(membership.members.iter().map(
                        |members| {
                            if members.is_empty() {
                                return Ok(None);
                            }
                            crate::data::source::source_arc(ids.select(members)?).map(Some)
                        },
                    ))?
                    .into(),
                );
            }
            sample_masses = Some((
                prepared.local_total.clone(),
                prepared.denominator_total.clone(),
            ));
            if data.source_resources().captures_results() || pick_sets {
                contributions = prepared.contributions;
            }
            let range = (prepared.edges[0], prepared.edges[prepared.edges.len() - 1]);
            let kde = match source.histogram_composite_spec() {
                HistogramComposite::KdeAndRug(kde) => Some(kde.clone()),
                HistogramComposite::HistogramOnly if overlay.is_some() => {
                    Some(HistogramKde::Internal)
                }
                HistogramComposite::HistogramOnly => None,
            };
            // A histogram's own KDE and rug use just the admitted sample,
            // in input order. Keep the original declaration slots for both.
            if kde.is_some() {
                crate::data::source::reserve_source(&mut composite_slots, values.len())?;
                let mut row = 0;
                values.retain(|&x| {
                    let inside = (range.0..=range.1).contains(&x);
                    if inside {
                        composite_slots.push(slots[row]);
                    }
                    row += 1;
                    inside
                });
            }
            let mut curve = None;
            if let Some(kde) = kde {
                let prepared = overlay::prepare_density_curve(
                    source,
                    &composite_slots,
                    &values,
                    range,
                    measure.as_deref(),
                    prepared.share,
                    kde,
                    overlay,
                    cumulative,
                    &prepared.edges,
                )?;
                kde_bandwidth = prepared.bandwidth;
                kde_internal = prepared.internal;
                if overlay.is_some() {
                    prepared_kde = Some(prepared);
                } else {
                    curve = Some(prepared.density);
                }
            }
            if bin_measure == crate::stats::BinMeasure::Transformed {
                source_widths = Some(
                    statistical_edges
                        .as_ref()
                        .map(|edges| edges.widths.clone())
                        .ok_or_else(|| {
                            Error::Render(
                                "histogram: transformed rate widths require a shared bin plan"
                                    .into(),
                            )
                        })?,
                );
            }
            let bins = crate::data::source::collect_source(
                prepared.heights.iter().enumerate().map(|(i, height)| {
                    Ok(Bin {
                        lower: prepared.edges[i],
                        upper: prepared.edges[i + 1],
                        height: *height,
                    })
                }),
            )?;
            source_edges = convert_edges.then_some(prepared.edges);
            let rugs = if overlay.is_some() {
                if source.histogram_composite_spec().is_enabled() {
                    rug_values_for_overlay = Some(values);
                }
                Vec::new()
            } else if let Some(curve) = &curve {
                let mut maximum = prepared.heights.iter().copied().fold(0.0_f64, f64::max);
                maximum = curve.iter().map(|p| p.y).fold(maximum, f64::max);
                let top = maximum
                    * owner
                        .marks()
                        .get_extents()
                        .get_sampled_rug_height()
                        .as_f64();
                if !top.is_finite() {
                    return Err(Error::Render(
                        "sampled rug height exceeds finite geometry".into(),
                    ));
                }
                if top > 0.0 {
                    crate::geometry::validate_rug_count(values.len())?;
                    crate::data::source::collect_source(values.iter().map(|x| {
                        Ok(RugSegment {
                            x: *x,
                            baseline: 0.0,
                            top,
                        })
                    }))?
                } else {
                    // A zero-height sampled rug has no actual segments.
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            (range, bins, curve, rugs)
        };

        let mut expected_source_values = None;
        if overlay == Some(KdeOverlay::ExpectedBinMass) {
            let prepared = prepared_kde
                .as_ref()
                .ok_or_else(|| Error::Render("histogram KDE overlay missing preparation".into()))?;
            let fractions = prepared.bin_fractions.as_ref().ok_or_else(|| {
                Error::Render("histogram expected bin masses missing KDE integrals".into())
            })?;
            let widths = if bin_measure == crate::stats::BinMeasure::Transformed {
                source_widths.clone().ok_or_else(|| {
                    Error::Data("histogram: transformed rate measure requires bin widths".into())
                })?
            } else {
                crate::data::source::collect_source(bins.iter().map(|bin| {
                    let width = bin.upper - bin.lower;
                    if width.is_finite() && width > 0. {
                        Ok(width)
                    } else {
                        Err(Error::Data(
                            "histogram: bin width is not finite positive".into(),
                        ))
                    }
                }))?
            };
            let (stat, supplied) = match &raw_geometry_heights {
                Some((stat, heights)) => (*stat, Some(heights.as_slice())),
                None => (source.histogram_stat_spec(), None),
            };
            expected_source_values = Some(overlay::expected_source_heights(
                stat,
                cumulative,
                fractions,
                &widths,
                sample_masses
                    .as_ref()
                    .map(|(local, denominator)| (local, denominator)),
                supplied,
            )?);
        }

        let alpha = source.prepare_scoped_alpha(
            AlphaTarget::Fill,
            AlphaUnitKind::Bin,
            &[],
            data.facet_selector()?,
        )?;
        let mut bin_alphas = crate::data::source::collect_source(
            bins.iter().map(|bin| alpha.bin((bin.lower, bin.upper))),
        )?;
        let mut measured_widths = None;
        if let Some(units) = measure.as_deref() {
            if data.source_resources().captures_results() && units.position.is_affine() {
                measured_widths = Some(crate::data::source::collect_source(bins.iter().map(
                    |bin| {
                        let width = bin.upper - bin.lower;
                        if width.is_finite() {
                            units.bandwidth.convert(width)
                        } else {
                            Ok(width)
                        }
                    },
                ))?);
            }
            if overlay.is_some() {
                units.histogram(&mut bins, None, &mut rugs, &mut kde_bandwidth)?;
            } else {
                units.histogram(
                    &mut bins,
                    curve.as_deref_mut(),
                    &mut rugs,
                    &mut kde_bandwidth,
                )?;
            }
            if units.position.is_decreasing() {
                bin_alphas.reverse();
                if let Some(rows) = &mut bin_rows {
                    std::sync::Arc::make_mut(rows).reverse();
                }
                if let Some(parts) = &mut contributions {
                    parts.mass.reverse();
                    parts.members.reverse();
                }
            }
            range = (bins[0].lower, bins[bins.len() - 1].upper);
        } else if overlay.is_some() {
            height_unit =
                measure::convert_unmeasured_positions(source, &mut bins, None, &mut rugs)?;
        } else {
            height_unit = measure::convert_unmeasured_positions(
                source,
                &mut bins,
                curve.as_deref_mut(),
                &mut rugs,
            )?;
        }

        let mut raw_kde = None;
        let mut kde_scale = None;
        if let Some(mode) = overlay {
            let prepared = prepared_kde
                .take()
                .ok_or_else(|| Error::Render("histogram KDE overlay missing preparation".into()))?;
            let outcome = overlay::apply(
                source,
                &overlay::OverlayInput {
                    mode,
                    prepared,
                    bins: &bins,
                    source_widths: source_widths.as_deref(),
                    measure: measure.as_deref(),
                    per_decade: source.per_decade(),
                    cumulative,
                    expected_source_values: expected_source_values.take(),
                    source_bins: source_edges
                        .as_deref()
                        .map_or(result::Intervals::Drawn(&bins), result::Intervals::Edges),
                },
            )?;
            curve = Some(outcome.curve);
            raw_kde = Some(outcome.raw_kde);
            kde_scale = outcome.scale;
        }

        if let Some(rug_values) = rug_values_for_overlay {
            let maximum = bins
                .iter()
                .map(|bin| bin.height)
                .chain(curve.iter().flatten().map(|point| point.y))
                .fold(0.0_f64, f64::max);
            let top = maximum
                * owner
                    .marks()
                    .get_extents()
                    .get_sampled_rug_height()
                    .as_f64();
            if !top.is_finite() {
                return Err(Error::Render(
                    "sampled rug height exceeds finite geometry".into(),
                ));
            }
            rugs = if top > 0.0 {
                crate::geometry::validate_rug_count(rug_values.len())?;
                crate::data::source::collect_source(rug_values.iter().enumerate().map(
                    |(slot, &x)| {
                        let x = if let Some(units) = measure.as_deref() {
                            units.position.convert(x).map_err(|error| {
                                error.with_prefix(&format!("histogram rug {slot}"))
                            })?
                        } else {
                            x
                        };
                        if !x.is_finite() {
                            return Err(Error::Data(
                                format!("histogram rug {slot} is not finite").into(),
                            ));
                        }
                        Ok(RugSegment {
                            x,
                            baseline: 0.0,
                            top,
                        })
                    },
                ))?
            } else {
                Vec::new()
            };
        }

        let maximum = bins
            .iter()
            .map(|b| b.height)
            .chain(curve.iter().flatten().map(|p| p.y))
            .chain(rugs.iter().map(|r| r.top))
            .fold(0.0_f64, f64::max);
        let order = source.payload.axis_order;
        Ok(Self {
            identity,
            source_ranges: order.pair([range, (0.0, maximum)]),
            bins,
            source_edges,
            bodies: None,
            bin_alphas,
            curve,
            curve_alpha,
            rugs,
            composite_slots,
            contributions,
            bin_rows,
            kde_bandwidth,
            measure,
            cumulative,
            supplied_original,
            mass_unit,
            height_unit,
            measured_widths,
            statistical_edges,
            bin_measure,
            kde_overlay: overlay,
            kde_scale,
            raw_kde,
            kde_internal,
        })
    }
}

fn supplied_decade_widths(bins: &crate::plots::HistogramBinsData) -> Result<Vec<f64>, Error> {
    let widths = bins.decade_widths().ok_or_else(|| {
        Error::Data("histogram: transformed rates require supplied decade widths".into())
    })?;
    crate::data::source::collect_source((0..widths.len()).map(|row| {
        let value = finite(widths, row, "histogram decade width")?;
        if value > 0. {
            Ok(value)
        } else {
            Err(Error::Data(
                format!("histogram: expected positive decade width at bin {row}").into(),
            ))
        }
    }))
}

fn bin_edges(bins: &[Bin]) -> Result<Vec<f64>, Error> {
    let first = bins
        .first()
        .ok_or_else(|| Error::Data("histogram: at least one bin is required".into()))?;
    let mut edges = Vec::new();
    crate::data::source::reserve_source(&mut edges, bins.len() + 1)?;
    edges.push(first.lower);
    for (slot, bin) in bins.iter().enumerate() {
        crate::operation::check()?;
        if !bin.lower.is_finite() || !bin.upper.is_finite() || bin.lower >= bin.upper {
            return Err(Error::Data(
                format!("histogram: bin {slot} must have finite increasing edges").into(),
            ));
        }
        edges.push(bin.upper);
    }
    Ok(edges)
}

#[derive(Debug)]
struct ProjectedRug {
    points: [Point2D; 2],
    slot: usize,
    id: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct HistogramPayload {
    clip: crate::layout::PixelRect,
    series: Vec<ProjectedSeries>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}
#[derive(Debug)]
struct ProjectedSeries {
    curve_members: Option<std::sync::Arc<crate::data::SourceMembers>>,
    group: Option<crate::data::GroupKey>,
    bins: Vec<ProjectedBin>,
    curve: Option<Vec<Point2D>>,
    rugs: Vec<ProjectedRug>,
    curve_style: LineStyle,
    rug_style: LineStyle,
}

#[derive(Debug)]
enum ProjectedBinGeometry {
    Bar {
        polygon: [Point2D; 4],
        fill: FillStyle,
    },
    Line {
        points: Vec<Point2D>,
        style: LineStyle,
    },
}

#[derive(Debug)]
struct ProjectedBin {
    index: usize,
    members: Option<std::sync::Arc<crate::data::SourceMembers>>,
    geometry: ProjectedBinGeometry,
    bounds: (f64, f64),
    rows: Option<std::sync::Arc<crate::data::SourceRows>>,
}

impl HistogramPayload {
    fn geometry(
        &self,
        clip: Option<crate::layout::PixelRect>,
    ) -> Result<crate::render::geometry::GeometrySnapshot, Error> {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        for series in &self.series {
            for bin in &series.bins {
                match &bin.geometry {
                    ProjectedBinGeometry::Bar { polygon, fill } => {
                        geometry.polygon(polygon, fill, clip)?;
                    }
                    ProjectedBinGeometry::Line { points, style } => {
                        geometry.line(points, style, clip)?;
                    }
                }
            }
            if let Some(curve) = &series.curve {
                geometry.line(curve, &series.curve_style, clip)?;
            }
            for rug in &series.rugs {
                geometry.line(&rug.points, &series.rug_style, clip)?;
            }
        }
        Ok(geometry)
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        use crate::elements::primary_emit::{with_mark_tag, PrimaryMarkTag};
        use crate::elements::{ElementRole, MemberKey};
        with_clip(backend, self.clip, |backend| {
            for series in &self.series {
                for bin in &series.bins {
                    let member = MemberKey::bin(bin.bounds.0, bin.bounds.1)?;
                    let member = if let Some(key) = &series.group {
                        member.group(key.clone())
                    } else {
                        member
                    };
                    let mut tag = PrimaryMarkTag::role(ElementRole::Bin)
                        .with_member(member)
                        .with_group(series.group.clone());
                    tag.member_rows.clone_from(&bin.rows);
                    tag.source_members.clone_from(&bin.members);
                    with_mark_tag(backend, &tag, |b| match &bin.geometry {
                        ProjectedBinGeometry::Bar { polygon, fill } => {
                            b.draw_polygon(polygon, fill)
                        }
                        ProjectedBinGeometry::Line { points, style } => b.draw_line(points, style),
                    })?;
                }
                if let Some(curve) = &series.curve {
                    let mut tag = PrimaryMarkTag::role(ElementRole::DensityCurve)
                        .with_group(series.group.clone());
                    tag.source_members.clone_from(&series.curve_members);
                    with_mark_tag(backend, &tag, |b| b.draw_line(curve, &series.curve_style))?;
                }
                for rug in &series.rugs {
                    let tag = PrimaryMarkTag::role(ElementRole::Rug)
                        .with_group(series.group.clone())
                        .with_row(rug.slot, rug.id);
                    with_mark_tag(backend, &tag, |b| {
                        b.draw_line(&rug.points, &series.rug_style)
                    })?;
                }
            }
            Ok(())
        })
    }
}

pub(crate) fn measure_marks(
    context: &PlotMeasureContext<'_, '_>,
    request: &crate::text::TextRequestContext<'_, '_>,
    layout: &crate::layout::Layout,
) -> Result<MeasuredCoordinateMarks, crate::layout::fit::PlanError> {
    let prepared = (match context.family()? {
        crate::orchestrator::registration::FamilyRef::Histogram(marks) => Some(marks),
        _ => None,
    })
    .ok_or_else(|| {
        Error::Render(
            "Histogram measurement requires root-prepared semantics for its component".into(),
        )
    })?;
    let theme = request;

    let projection = layout.projection.clone();
    let mut result = project(prepared, layout, theme, context)?;
    let crate::layout::interior::MarkPayload::Histogram(payload) = &result.marks.payload else {
        unreachable!("Histogram selected its own mark payload")
    };
    let full = payload.geometry(None)?;
    let raw_windows = context.registered.raw_windows();
    if let Some(ink) = full
        .bounds()
        .iter()
        .copied()
        .reduce(crate::render::geometry::GeometryBox::union)
    {
        let requests = crate::layout::interior::automatic_absolute_ink_expansions(
            prepared.source_ranges,
            &projection,
            ink,
            [raw_windows[0].is_none(), raw_windows[1].is_none()],
            context.fit_scope(),
        )?;
        let marks = std::sync::Arc::get_mut(&mut result.marks)
            .expect("newly selected Histogram marks have one owner");
        let crate::layout::interior::MarkPayload::Histogram(payload) = &mut marks.payload else {
            unreachable!("Histogram selected its own mark payload")
        };
        payload.domain_expansions = requests;
    }
    Ok(result)
}

fn project_rugs(
    prepared: &Series,
    layout: &crate::layout::Layout,
    source: &crate::builder::PlotDescription,
) -> Result<Vec<ProjectedRug>, Error> {
    let order = source.payload.axis_order;
    let project = |x, y| {
        let (x, y) = order.project(&layout.projection, x, y);
        Point2D::new(x, y)
    };
    crate::data::source::collect_source(prepared.rugs.iter().enumerate().map(|(index, r)| {
        let points = [project(r.x, r.baseline), project(r.x, r.top)];
        let (axis, pixels) = order.span(1, &points[0], &points[1]);
        layout.projection.validate_span(
            axis,
            (r.baseline, r.top),
            pixels,
            r.baseline < r.top,
            "histogram rug interval",
        )?;
        let slot = prepared
            .composite_slots
            .get(index)
            .copied()
            .unwrap_or(index);
        let id = source.source_row_map().and_then(|rows| rows.get(slot));
        Ok(ProjectedRug { points, slot, id })
    }))
}

fn project_series(
    prepared: &Series,
    color: (u8, u8, u8),
    layout: &crate::layout::Layout,
    theme: &crate::text::TextRequestContext<'_, '_>,
    source: &crate::builder::PlotDescription,
) -> Result<ProjectedSeries, Error> {
    let order = source.payload.axis_order;
    let project = |x, y| {
        let (x, y) = order.project(&layout.projection, x, y);
        Point2D::new(x, y)
    };
    Ok(ProjectedSeries {
        curve_members: None,
        group: crate::data::group_key::CollectiveKeys::new(source, &prepared.identity)?.key(),
        bins: element::project_bins(
            prepared,
            source.histogram_element_spec(),
            color,
            layout,
            theme,
            source,
        )?,
        curve: prepared
            .curve
            .as_ref()
            .map(|curve| {
                crate::data::source::collect_source(curve.iter().map(|p| Ok(project(p.x, p.y))))
            })
            .transpose()?,
        rugs: project_rugs(prepared, layout, source)?,
        curve_style: line_style(
            prepared.curve_alpha,
            theme
                .marks
                .get_strokes()
                .get_curves()
                .get_histogram_curve()
                .backend_style(),
        ),
        rug_style: theme
            .marks
            .get_strokes()
            .get_curves()
            .get_histogram_rug()
            .backend_style(),
    })
}

fn project(
    prepared: &HistogramSemantics,
    layout: &crate::layout::Layout,
    theme: &crate::text::TextRequestContext<'_, '_>,
    context: &PlotMeasureContext<'_, '_>,
) -> Result<MeasuredCoordinateMarks, Error> {
    let binding = context
        .registered
        .categorical
        .as_ref()
        .expect("prepared histogram color binding");
    let order = prepared.group_order(crate::orchestrator::registration::collective_pairs(Some(
        context.registered,
    )))?;
    let colors = prepared.colors(binding, theme, context.data()?.source_resources())?;
    let sources = crate::input::samples::SampleSources::for_picking(context)?;
    let series = crate::data::source::collect_source(order.into_iter().map(|(_, index)| {
        let item = &prepared.series[index];
        let mut projected = project_series(
            item,
            colors.color(&item.identity)?,
            layout,
            theme,
            context.registered.source,
        )?;
        if let (Some(sources), Some(parts)) = (&sources, &item.contributions) {
            for bin in &mut projected.bins {
                bin.members = Some(sources.shared(parts.members[bin.index].iter().copied())?);
            }
            if item.kde_internal && projected.curve.is_some() {
                projected.curve_members =
                    Some(sources.shared(item.composite_slots.iter().copied())?);
            }
        }
        Ok(projected)
    }))?;
    let payload = HistogramPayload {
        series,
        clip: layout.projection.panel_box(),
        domain_expansions: [None; 2],
    };
    let clip = crate::render::backend::validate_clip_region(payload.clip)?.panel();
    let geometry = payload.geometry(Some(clip))?;
    Ok(MeasuredCoordinateMarks::new(
        crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
            payload: crate::layout::interior::MarkPayload::Histogram(payload),
            geometry,
        })?,
    ))
}

#[derive(Debug)]
struct PreparedHistogram {
    share: Option<(f64, f64)>,
    local_total: mass::Total,
    denominator_total: mass::Total,
    edges: Vec<f64>,
    heights: Vec<f64>,
    contributions: Option<HistogramContributions>,
}

#[derive(Debug)]
struct HistogramContributions {
    mass: mass::Masses,
    members: Vec<Vec<usize>>,
}

impl HistogramContributions {
    fn restore_slots(&mut self, slots: &[usize]) -> crate::Result<()> {
        for bin in &mut self.members {
            for member in bin {
                crate::operation::check()?;
                *member = slots[*member];
            }
        }
        Ok(())
    }
}

fn supplied_bins(input: &crate::plots::HistogramBinsData) -> Result<Vec<Bin>, Error> {
    crate::data::source::collect_source((0..input.bin_lower().len()).map(|row| {
        Ok(Bin {
            lower: finite(input.bin_lower(), row, "histogram bin lower")?,
            upper: finite(input.bin_upper(), row, "histogram bin upper")?,
            height: finite(input.bin_height(), row, "histogram bin height")?,
        })
    }))
}

fn supplied_rugs(input: &crate::plots::HistogramRugData) -> Result<Vec<RugSegment>, Error> {
    crate::data::source::collect_source((0..input.rug_x().len()).map(|row| {
        Ok(RugSegment {
            x: finite(input.rug_x(), row, "histogram rug x")?,
            baseline: finite(input.rug_baseline(), row, "histogram rug baseline")?,
            top: finite(input.rug_top(), row, "histogram rug top")?,
        })
    }))
}

#[derive(Clone, Copy)]
struct BinPolicy {
    stat: HistogramStat,
    cumulative: Cumulative,
    closure: BinClosure,
}

struct Reduction<'a> {
    policy: BinPolicy,
    capture: bool,
    explicit: bool,
    pool: Option<&'a mass::Total>,
    rate_widths: Option<&'a [f64]>,
}

fn explicit_edges(bins: &HistogramBins) -> bool {
    matches!(
        bins,
        HistogramBins::Edges(_) | HistogramBins::EdgesFunction(_)
    )
}

fn prepare_histogram(
    values: &[f64],
    weights: Option<&[f64]>,
    bins: &HistogramBins,
    policy: BinPolicy,
    capture: bool,
    population: Option<population::Population<'_>>,
) -> Result<PreparedHistogram, Error> {
    let edges = if let Some(part) = population {
        crate::data::source::collect_source(part.edges.original.iter().copied().map(Ok))?
    } else {
        prepare_edges(values, bins)?
    };
    let reduction = Reduction {
        policy,
        capture,
        explicit: explicit_edges(bins),
        pool: population.map(|p| p.denominator),
        rate_widths: population
            .filter(|p| p.per_transformed)
            .and_then(|p| p.edges.transformed.as_ref().map(|v| v.widths.as_slice())),
    };
    finish_histogram(values, weights, edges, reduction)
}

pub(crate) fn prepare_edges(values: &[f64], bins: &HistogramBins) -> Result<Vec<f64>, Error> {
    if values.is_empty() {
        return Err(Error::Data(
            "histogram: value column contains no observations".into(),
        ));
    }

    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(Error::Data(
                format!("histogram: non-finite value {value} at row {index}").into(),
            ));
        }
    }
    if let HistogramBins::Edges(edges) = bins {
        return crate::data::source::collect_source(edges.as_slice().iter().copied().map(Ok));
    }
    validate_bins(bins)?;

    let (minimum, maximum) = crate::data::min_max(values.iter().copied(), "histogram")?;
    if matches!(
        bins,
        HistogramBins::WidthFunction(_) | HistogramBins::EdgesFunction(_)
    ) {
        return Err(Error::Render(
            "histogram bin function requires its sample scope".into(),
        ));
    }
    match bins {
        HistogramBins::Integers => return spacing::integers(minimum, maximum),
        HistogramBins::Anchored { width, anchor } => {
            return spacing::anchored(minimum, maximum, *width, *anchor)
        }
        _ => {}
    }
    if minimum.total_cmp(&maximum).is_eq() {
        return constant_edges(minimum, bins);
    }
    let range = maximum - minimum;
    if !range.is_finite() || range <= 0.0 {
        return Err(Error::Data(
            format!("histogram: numeric range {minimum}..{maximum} is too large to bin safely")
                .into(),
        ));
    }

    match bins {
        HistogramBins::Auto => {
            let count = automatic_bin_count(values, range)?;
            equal_edges(minimum, maximum, count)
        }
        HistogramBins::Count(count) => equal_edges(minimum, maximum, *count),
        HistogramBins::Width(width) => requested_width_edges(minimum, maximum, *width),
        HistogramBins::Edges(_)
        | HistogramBins::EdgesFunction(_)
        | HistogramBins::WidthFunction(_)
        | HistogramBins::Integers
        | HistogramBins::Anchored { .. } => {
            unreachable!("fixed, callback and aligned edges handled before equal subdivision")
        }
    }
}

fn validate_bins(bins: &HistogramBins) -> Result<(), Error> {
    match bins {
        HistogramBins::Count(0) => Err(Error::Data(
            "histogram: bin count must be greater than zero".into(),
        )),
        HistogramBins::Count(count) if *count > MAX_EXPLICIT_BINS => Err(Error::Data(
            format!("histogram: bin count {count} exceeds the safety limit of {MAX_EXPLICIT_BINS}")
                .into(),
        )),
        HistogramBins::Width(width) if !width.is_finite() || *width <= 0.0 => Err(Error::Data(
            format!("histogram: bin width must be positive and finite; got {width}").into(),
        )),
        HistogramBins::Auto
        | HistogramBins::Count(_)
        | HistogramBins::Width(_)
        | HistogramBins::WidthFunction(_)
        | HistogramBins::Anchored { .. }
        | HistogramBins::Integers
        | HistogramBins::Edges(_)
        | HistogramBins::EdgesFunction(_) => Ok(()),
    }
}

fn automatic_bin_count(values: &[f64], range: f64) -> Result<usize, Error> {
    let mut sorted = Vec::new();
    crate::data::source::reserve_source(&mut sorted, values.len())?;
    sorted.extend_from_slice(values);
    crate::data::source::sort_numeric_source(&mut sorted)?;
    let q1 = crate::stats::distribution::sorted_quantile(&sorted, 0.25);
    let q3 = crate::stats::distribution::sorted_quantile(&sorted, 0.75);
    let iqr = q3 - q1;
    let width = 2.0 * iqr * (values.len() as f64).powf(-1.0 / 3.0);
    if width.is_finite() && width > 0.0 {
        let raw_count = range / width;
        let count = if raw_count.is_finite() {
            raw_count.ceil().max(1.0) as usize
        } else {
            MAX_AUTO_BINS
        };
        return Ok(count.clamp(1, MAX_AUTO_BINS));
    }
    Ok(sturges_bin_count(values.len()).min(MAX_AUTO_BINS))
}

fn sturges_bin_count(sample_count: usize) -> usize {
    ((sample_count as f64).log2() + 1.0).ceil().max(1.0) as usize
}

fn constant_edges(value: f64, bins: &HistogramBins) -> Result<Vec<f64>, Error> {
    match bins {
        HistogramBins::Auto => constant_auto_edges(value),
        HistogramBins::Count(count) => constant_count_edges(value, *count),
        HistogramBins::Width(width) => constant_width_edges(value, *width),
        HistogramBins::Edges(_)
        | HistogramBins::EdgesFunction(_)
        | HistogramBins::WidthFunction(_)
        | HistogramBins::Integers
        | HistogramBins::Anchored { .. } => {
            unreachable!("fixed, callback and aligned edges handled before equal subdivision")
        }
    }
}

fn constant_auto_edges(value: f64) -> Result<Vec<f64>, Error> {
    let mut edges = Vec::new();
    crate::data::source::reserve_source(&mut edges, 2)?;
    let preferred = [value - 0.5, value + 0.5];
    if valid_edges(&preferred) {
        edges.extend_from_slice(&preferred);
        return Ok(edges);
    }
    let adjacent = [value.next_down(), value.next_up()];
    if valid_edges(&adjacent) {
        edges.extend_from_slice(&adjacent);
        return Ok(edges);
    }
    Err(Error::Data(format!(
        "histogram: constant value {value} is too large to construct a finite centered automatic bin"
    ).into()))
}

fn constant_count_edges(value: f64, count: usize) -> Result<Vec<f64>, Error> {
    let lower_ulp = value - value.next_down();
    let upper_ulp = value.next_up() - value;
    let required_padding = lower_ulp.max(upper_ulp) * count as f64 / 2.0;
    let mut padding = 0.5_f64.max(required_padding);
    for _ in 0..8 {
        let lower = value - padding;
        let upper = value + padding;
        if let Some(edges) = try_equal_edges(lower, upper, count)? {
            return Ok(edges);
        }
        padding *= 2.0;
    }
    Err(Error::Data(format!(
        "histogram: Count({count}) cannot produce distinct finite centered bins around constant value {value}; use fewer bins"
    ).into()))
}

fn constant_width_edges(value: f64, width: f64) -> Result<Vec<f64>, Error> {
    let half_width = width / 2.0;
    let edges = [value - half_width, value + half_width];
    if half_width > 0.0 && edges[0] < value && edges[1] > value && valid_edges(&edges) {
        let mut retained = Vec::new();
        crate::data::source::reserve_source(&mut retained, edges.len())?;
        retained.extend_from_slice(&edges);
        return Ok(retained);
    }
    Err(Error::Data(format!(
        "histogram: Width({width}) cannot produce distinct finite centered edges around constant value {value}; use a wider bin"
    ).into()))
}

fn equal_edges(lower: f64, upper: f64, count: usize) -> Result<Vec<f64>, Error> {
    try_equal_edges(lower, upper, count)?.ok_or_else(|| {
        Error::Data(
            "histogram: equal-width bin edges are not distinct and finite at this numeric scale; use fewer bins or a wider range"
                .into(),
        )
    })
}

fn try_equal_edges(lower: f64, upper: f64, count: usize) -> Result<Option<Vec<f64>>, Error> {
    if count == 0 || count > MAX_EXPLICIT_BINS || !lower.is_finite() || !upper.is_finite() {
        return Ok(None);
    }
    let range = upper - lower;
    let width = range / count as f64;
    if !range.is_finite() || !width.is_finite() || width <= 0.0 {
        return Ok(None);
    }
    let mut edges = Vec::new();
    crate::data::source::reserve_source(&mut edges, count + 1)?;
    for index in 0..=count {
        edges.push(lower + width * index as f64);
    }
    edges[count] = upper;

    Ok(valid_edges(&edges).then_some(edges))
}

fn requested_width_edges(minimum: f64, maximum: f64, width: f64) -> Result<Vec<f64>, Error> {
    let range = maximum - minimum;
    let first_upper = minimum + width;
    if !first_upper.is_finite() || first_upper <= minimum {
        return Err(Error::Data(format!(
            "histogram: width {width} cannot produce a distinct finite edge above minimum {minimum}; use a wider bin or Count"
        ).into()));
    }
    let raw_count = range / width;
    if !raw_count.is_finite() || raw_count.ceil() > MAX_EXPLICIT_BINS as f64 + 1.0 {
        return Err(Error::Data(
            format!(
                "histogram: width {width} would require too many bins for range {minimum}..{maximum}; use a larger width or Count"
            ).into(),
        ));
    }
    let mut count = raw_count.ceil().max(1.0) as usize;

    while count > 1 {
        let prior = minimum + width * (count - 1) as f64;
        if prior.is_finite() && prior >= maximum {
            count -= 1;
        } else {
            break;
        }
    }
    loop {
        let upper = minimum + width * count as f64;
        if !upper.is_finite() {
            return Err(Error::Data(format!(
                "histogram: width {width} cannot produce a finite upper edge from minimum {minimum}; use a smaller width or Count"
            ).into()));
        }
        if upper >= maximum {
            break;
        }
        count = count.checked_add(1).ok_or_else(|| {
            Error::Data("histogram: bin count overflow for requested width".into())
        })?;
        if count > MAX_EXPLICIT_BINS {
            return Err(Error::Data(format!(
                "histogram: width {width} requires more than {MAX_EXPLICIT_BINS} bins; use a larger width or Count"
            ).into()));
        }
    }
    if count > MAX_EXPLICIT_BINS {
        return Err(Error::Data(format!(
            "histogram: width {width} requires {count} bins, exceeding the safety limit of {MAX_EXPLICIT_BINS}"
        ).into()));
    }

    let mut edges = Vec::new();
    crate::data::source::reserve_source(&mut edges, count + 1)?;
    for index in 0..=count {
        edges.push(minimum + width * index as f64);
    }

    if !valid_edges(&edges) {
        return Err(Error::Data(format!(
            "histogram: width {width} cannot produce distinct finite edges at this numeric scale; use a wider bin or Count"
        ).into()));
    }
    Ok(edges)
}

pub(crate) fn valid_edges(edges: &[f64]) -> bool {
    edges.len() >= 2
        && edges.iter().all(|edge| edge.is_finite())
        && edges.windows(2).all(|window| window[1] > window[0])
}

/// Assign one value into strictly increasing `edges` under `closure`.
/// Returns `None` if `value` lies outside `[edges[0], edges[last]]`.
pub(crate) fn assign_edge_bin(edges: &[f64], value: f64, closure: BinClosure) -> Option<usize> {
    let count = edges.len().checked_sub(1)?;
    if count == 0 || value < edges[0] || value > edges[count] {
        return None;
    }
    let insertion = match closure {
        BinClosure::Left => edges.partition_point(|edge| *edge <= value),
        BinClosure::Right => edges.partition_point(|edge| *edge < value),
    };
    Some(insertion.saturating_sub(1).min(count - 1))
}

struct ReducedBins {
    mass: mass::Masses,
    members: Option<Vec<Vec<usize>>>,
}

/// Assign group-local rows once, retaining exact masses even when a
/// caller requests a scientific table without display heights.
fn reduce_bins(
    values: &[f64],
    weights: Option<&[f64]>,
    edges: &[f64],
    closure: BinClosure,
    explicit: bool,
    capture: bool,
) -> Result<ReducedBins, Error> {
    if !valid_edges(edges) {
        return Err(Error::Data(
            "histogram: computed bin edges are not distinct and finite".into(),
        ));
    }
    let count = edges.len() - 1;
    let lower = edges[0];
    let upper = edges[count];

    let mut mass = mass::Masses::new(count, weights.is_some())?;
    let mut members = if capture {
        let mut slots = Vec::new();
        crate::data::source::reserve_source(&mut slots, count)?;
        slots.resize_with(count, Vec::new);
        Some(slots)
    } else {
        None
    };

    for (index, value) in values.iter().enumerate() {
        if index.is_multiple_of(1024) {
            crate::operation::checkpoint()?;
        }
        crate::operation::check()?;
        if *value < lower || *value > upper {
            if explicit {
                continue;
            }
            return Err(Error::Data(
                format!("histogram: value {value} falls outside computed edges {lower}..{upper}")
                    .into(),
            ));
        }
        let insertion = match closure {
            BinClosure::Left => edges.partition_point(|edge| edge <= value),
            BinClosure::Right => edges.partition_point(|edge| edge < value),
        };
        let bin = insertion.saturating_sub(1).min(count - 1);
        mass.add(bin, weights.map(|w| w[index]))?;
        if let Some(members) = &mut members {
            crate::data::source::push_source(&mut members[bin], index)?;
        }
    }

    Ok(ReducedBins { mass, members })
}

fn finish_histogram(
    values: &[f64],
    weights: Option<&[f64]>,
    edges: Vec<f64>,
    Reduction {
        policy: BinPolicy {
            stat,
            cumulative,
            closure,
        },
        capture,
        explicit,
        pool,
        rate_widths,
    }: Reduction<'_>,
) -> Result<PreparedHistogram, Error> {
    let ReducedBins { mut mass, members } =
        reduce_bins(values, weights, &edges, closure, explicit, capture)?;
    let local_total = mass.total.clone();
    let share = mass.normalize(pool)?;
    let denominator_total = mass.total.clone();
    if !mass.has_mass() && !matches!(stat, HistogramStat::Count | HistogramStat::Frequency) {
        return Err(Error::Data(
            "histogram: normalization requires positive mass inside the bin edges".into(),
        ));
    }
    let heights = if cumulative == Cumulative::Off {
        crate::data::source::collect_source(edges.windows(2).enumerate().map(|(i, edge)| {
            let width = rate_widths.map_or_else(|| edge[1] - edge[0], |widths| widths[i]);
            mass.bin_value(i, stat, width, (edge[0], edge[1])).ok_or_else(|| {
                Error::Data(format!(
                    "histogram: {} overflow for representable bin width {width}; use wider or fewer bins",
                    stat.name()
                ).into())
            })
        }))?
    } else {
        mass.scan(cumulative, |count, m| {
            mass.amount(count, m, cumulative.height(stat), 1.)
                .ok_or_else(|| Error::Data("histogram: non-finite cumulative height".into()))
        })?
    };
    let contributions = members.map(|members| HistogramContributions { mass, members });
    Ok(PreparedHistogram {
        share,
        local_total,
        denominator_total,
        edges,
        heights,
        contributions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare_histogram(
        values: &[f64],
        bins: &HistogramBins,
        stat: HistogramStat,
    ) -> Result<PreparedHistogram, Error> {
        super::prepare_histogram(
            values,
            None,
            bins,
            BinPolicy {
                stat,
                cumulative: Cumulative::Off,
                closure: BinClosure::Left,
            },
            false,
            None,
        )
    }

    fn finish_histogram(
        values: &[f64],
        edges: Vec<f64>,
        stat: HistogramStat,
    ) -> Result<PreparedHistogram, Error> {
        super::finish_histogram(
            values,
            None,
            edges,
            Reduction {
                policy: BinPolicy {
                    stat,
                    cumulative: Cumulative::Off,
                    closure: BinClosure::Left,
                },
                capture: false,
                explicit: false,
                pool: None,
                rate_widths: None,
            },
        )
    }

    #[test]
    fn bin_alpha_distinguishes_equal_edges_in_different_facets() {
        let source = Plot::histogram(crate::plots::HistogramInput::samples(
            crate::NumericValues::new("sample", [1., 3., 1., 3.]),
        ))
        .bins(HistogramBins::Count(1))
        .facet(crate::layout::FacetSpec::column(
            crate::CategoryValues::new("panel", ["a", "a", "b", "b"]).unwrap(),
        ))
        .with_alpha(
            AlphaTarget::Fill,
            crate::alpha::AlphaEncoding::bins(
                crate::data::Bounds::new(
                    crate::NumericValues::new("lower", [1., 1.]),
                    crate::NumericValues::new("upper", [3., 3.]),
                ),
                [crate::CategoryValues::new("panel", ["b", "a"]).unwrap()],
                crate::alpha::AlphaValues::new("confidence", [0.75, 0.25]).unwrap(),
            )
            .unwrap(),
        )
        .erase();
        let theme = crate::Theme::publication().resolve().unwrap();
        let text = crate::text::TextService::default();
        let theme = crate::text::TextRequestContext::new(&theme, &text);
        crate::orchestrator::with_prepared_plot_for_test(
            &source,
            &theme,
            |_| Ok(()),
            |_, inputs, _, _, _| {
                let alphas = inputs
                    .plots
                    .iter()
                    .map(|panel| {
                        let crate::orchestrator::registration::PreparedFamily::Histogram(prepared) =
                            &panel.family
                        else {
                            panic!("prepared Histogram")
                        };
                        prepared.series[0].bin_alphas[0].unwrap().alpha
                    })
                    .collect::<Vec<_>>();
                assert_eq!(alphas, [0.25, 0.75]);
            },
        )
        .unwrap();
    }

    #[test]
    fn values_around_internal_edge_follow_half_open_ulp_boundaries() {
        let edge = 1.0_f64;
        let histogram = finish_histogram(
            &[0.0, edge.next_down(), edge, edge.next_up(), 2.0],
            vec![0.0, edge, 2.0],
            HistogramStat::Count,
        )
        .unwrap();

        assert_eq!(histogram.heights, [2.0, 3.0]);
    }

    #[test]
    fn explicit_support_excludes_outside_rows_before_normalization() -> crate::Result<()> {
        let fixed = HistogramBins::edges(vec![0., 1., 4.])?;
        let result = super::prepare_histogram(
            &[-1., 0., 1., 2., 4., 5.],
            None,
            &fixed,
            BinPolicy {
                stat: HistogramStat::Density,
                cumulative: Cumulative::Off,
                closure: BinClosure::Left,
            },
            true,
            None,
        )?;
        let parts = result.contributions.unwrap();
        assert_eq!(parts.mass.total.count, 4);
        assert_eq!(parts.members, [vec![1], vec![2, 3, 4]]);
        assert_eq!(result.heights, [0.25, 0.25]);
        Ok(())
    }

    #[test]
    fn density_uses_each_uneven_representable_width_at_large_scale() {
        let base = 1e16_f64;
        let histogram = prepare_histogram(
            &[base, base + 2.0, base + 4.0, base + 6.0, base + 8.0],
            &HistogramBins::Count(3),
            HistogramStat::Density,
        )
        .unwrap();
        let widths = histogram
            .edges
            .windows(2)
            .map(|window| window[1] - window[0])
            .collect::<Vec<_>>();

        assert_eq!(widths, [2.0, 4.0, 2.0]);
        assert!((density_integral(&histogram) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn unsafe_bin_allocations_and_extreme_ranges_are_rejected() {
        assert!(prepare_histogram(
            &[0.0, 1.0],
            &HistogramBins::Count(MAX_EXPLICIT_BINS + 1),
            HistogramStat::Count
        )
        .is_err());
        assert!(prepare_histogram(
            &[0.0, 1.0],
            &HistogramBins::Width(f64::MIN_POSITIVE),
            HistogramStat::Count
        )
        .is_err());
        assert!(prepare_histogram(
            &[-f64::MAX, f64::MAX],
            &HistogramBins::Count(2),
            HistogramStat::Count
        )
        .is_err());
    }

    #[test]
    fn unequal_width_bins_select_drawn_geometry_by_bin_bounds() -> crate::Result<()> {
        use crate::elements::{DrawnSelector, ElementRole, MemberKey};
        use crate::input::HistogramInput;
        use crate::plots::HistogramGeometry;
        use crate::{NumericValues, Plot};

        let out = Plot::histogram(HistogramInput::geometry(HistogramGeometry::bins(
            NumericValues::new("lo", [10.0, 12.0]),
            NumericValues::new("hi", [12.0, 20.0]),
            NumericValues::new("count", [3.0, 3.0]),
            HistogramStat::Count,
        )))
        .size(320, 220)
        .render()?;
        let bin = |lo: f64, hi: f64| -> crate::Result<_> {
            Ok(out
                .select_drawn(
                    &DrawnSelector::new()
                        .role(ElementRole::Bin)
                        .member(MemberKey::bin(lo, hi)?),
                )?
                .ink_bounds()
                .unwrap())
        };
        let (narrow, wide) = (bin(10.0, 12.0)?, bin(12.0, 20.0)?);
        assert!(narrow.left() < wide.left() && narrow.width() < wide.width());
        Ok(())
    }

    fn density_integral(histogram: &PreparedHistogram) -> f64 {
        histogram
            .heights
            .iter()
            .zip(histogram.edges.windows(2))
            .map(|(height, edge)| height * (edge[1] - edge[0]))
            .sum()
    }
}
