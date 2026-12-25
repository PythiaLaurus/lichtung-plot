//! Distribution estimators consume the authored coordinates. Only the finished
//! nodes, bin endpoints and summaries are mapped to the axes used for training.
use crate::{
    builder::PlotDescription,
    plots::{HistogramInput, PlotKind, RaincloudInput},
    stats::HistogramStat,
    units::{Converter, Unit},
    Error, NumericValues, Result,
};
use num_rational::BigRational;

impl HistogramInput {
    pub(crate) fn measurement(&self) -> &NumericValues {
        self.samples_input().unwrap_or_else(|| {
            self.get_geometry()
                .expect("histogram geometry")
                .get_bins()
                .bin_lower()
        })
    }
}

impl RaincloudInput {
    pub(crate) fn measurement(&self) -> &NumericValues {
        self.samples_input().map_or_else(
            || {
                self.geometry_input()
                    .expect("raincloud geometry")
                    .density_y()
            },
            |(_, values)| values,
        )
    }
}

pub(super) fn measured(values: NumericValues, unit: Option<&Unit>) -> Result<NumericValues> {
    match unit {
        Some(unit) => values.unit(unit),
        None => Ok(values),
    }
}

pub(super) fn height_unit(
    stat: HistogramStat,
    position: &Unit,
    mass: Option<&Unit>,
) -> Result<Unit> {
    let mass = || mass.cloned().map_or_else(|| Unit::parse("count"), Ok);
    match stat {
        HistogramStat::Count => mass(),
        HistogramStat::Frequency => mass()?.div(&position.difference()?),
        HistogramStat::Percent => Unit::parse("%"),
        HistogramStat::Probability => Unit::parse("1"),
        HistogramStat::Density => position.difference()?.pow(-1),
    }
}

impl PlotDescription {
    pub(crate) fn histogram_bin_measure(&self) -> crate::stats::BinMeasure {
        if self
            .histogram_geometry_input()
            .is_some_and(|g| g.get_bins().decade_widths().is_some())
        {
            crate::stats::BinMeasure::Transformed
        } else {
            self.payload.histogram_measure
        }
    }

    pub(super) fn per_decade(&self) -> bool {
        self.kind() == PlotKind::Histogram
            && self.histogram_bin_measure() == crate::stats::BinMeasure::Transformed
    }

    /// Unweighted bins count records. A supplied mass or frequency may also
    /// carry the additive unit of a previously weighted histogram.
    pub(super) fn histogram_mass_unit(&self) -> Result<Option<Unit>> {
        if let Some(w) = self.payload.input.distribution_weights() {
            return w
                .get_unit()
                .cloned()
                .map_or_else(|| Unit::parse("1"), Ok)
                .map(Some);
        }
        if let Some(input) = self.histogram_geometry_input() {
            let bins = input.get_bins();
            if let Some(unit) = bins.bin_height().get_unit() {
                let mass = match bins.bin_stat() {
                    HistogramStat::Count => unit.clone(),
                    HistogramStat::Frequency if self.per_decade() => {
                        unit.mul(&Unit::parse("decade")?.difference()?)?
                    }
                    HistogramStat::Frequency => {
                        let side = self.payload.axis_order.pair([0, 1])[0];
                        let Some(position) = self.source_unit(side) else {
                            return Ok(None);
                        };
                        unit.mul(&position.difference()?)?
                    }
                    _ => return Ok(None),
                };
                if mass.is_log_position() || mass.may_be_temperature_point() {
                    return Err(Error::Data(
                        "histogram mass must have an additive unit".into(),
                    ));
                }
                return Ok(Some(mass));
            }
        }
        Ok(None)
    }

    /// A filled axis displays shares; its source statistics keep their own units.
    pub(crate) fn displayed_height_unit(&self, position: Option<&Unit>) -> Result<Option<Unit>> {
        if self.payload.position.fills() {
            return Ok(Some(Unit::parse("1")?));
        }
        self.distribution_height_unit(position)
    }

    /// Logical ordinate of the scientific result for a given abscissa unit.
    /// Resolve the position first, including axis transposition and inheritance.
    pub(crate) fn distribution_height_unit(&self, position: Option<&Unit>) -> Result<Option<Unit>> {
        let stat = match self.kind() {
            PlotKind::Histogram => self
                .payload
                .histogram_cumulative
                .height(self.histogram_stat_spec()),
            PlotKind::Density if self.payload.density_domain.cumulative => {
                return Ok(Some(Unit::parse("1")?))
            }
            PlotKind::Density => HistogramStat::Density,
            PlotKind::Ecdf => {
                return match self.ecdf_stat_spec() {
                    crate::spec::EcdfStat::Proportion => Ok(Some(Unit::parse("1")?)),
                    crate::spec::EcdfStat::Percent => Ok(Some(Unit::parse("%")?)),
                    crate::spec::EcdfStat::Count => {
                        if let Some(weights) = self.payload.input.distribution_weights() {
                            Ok(Some(weights.get_unit().cloned().unwrap_or_else(|| {
                                Unit::parse("1").expect("dimensionless unit")
                            })))
                        } else if position.is_some() {
                            Ok(Some(Unit::parse("count")?))
                        } else {
                            Ok(None)
                        }
                    }
                };
            }
            _ => return Ok(None),
        };
        let mass = self.histogram_mass_unit()?;
        if self.per_decade() {
            return height_unit(stat, &Unit::parse("decade")?, mass.as_ref()).map(Some);
        }
        if let Some(unit) = position {
            return height_unit(stat, unit, mass.as_ref()).map(Some);
        }
        if stat == HistogramStat::Count && self.histogram_has_mass_unit() {
            return Ok(mass);
        }
        Ok(None)
    }

    pub(super) fn histogram_has_mass_unit(&self) -> bool {
        self.payload
            .input
            .distribution_weights()
            .and_then(NumericValues::get_unit)
            .is_some()
            || self
                .histogram_geometry_input()
                .and_then(|g| g.get_bins().bin_height().get_unit())
                .is_some()
    }

    pub(super) fn distribution_position(&self, logical: usize) -> Result<Option<Converter>> {
        let side = self.payload.axis_order.pair([0, 1])[logical];
        let target = self.payload.axes[side].effective_unit();
        let Some(source) = self.source_unit(side) else {
            if target.is_some() {
                return Err(Error::Data(
                    "distribution requires a common analysis unit for mixed measurements".into(),
                ));
            }
            return Ok(None);
        };
        source
            .converter_in(target.unwrap_or(source), self.axis_equivalency(side))
            .map(Some)
    }
}

/// One scientific measurement and its derived fields. After a nonlinear
/// change of variable a single kernel bandwidth exists only in author units.
#[derive(Debug)]
pub(crate) struct Measure {
    pub position: Converter,
    pub bandwidth: Converter,
    pub height: Converter,
    source_height: Option<Converter>,
    pub density: bool,
    jacobian: bool,
}

impl Measure {
    pub fn new(chart: &PlotDescription, logical: usize) -> Result<Option<Box<Self>>> {
        let supplied_profile_height = chart
            .supplied_profiles_input()
            .and_then(|p| p.density().get_unit());
        let Some(position) = chart.distribution_position(logical)? else {
            if supplied_profile_height.is_some() {
                return Err(Error::Data(
                    "density profiles: a measured density requires a coordinate unit".into(),
                ));
            }
            return Ok(None);
        };
        let [x, y] = chart.payload.axis_order.pair([0, 1]);
        let stat = if chart.kind() == PlotKind::Histogram {
            chart
                .payload
                .histogram_cumulative
                .height(chart.histogram_stat_spec())
        } else {
            HistogramStat::Density
        };
        let mass = chart.histogram_mass_unit()?;
        let decade = chart
            .per_decade()
            .then(|| Unit::parse("decade"))
            .transpose()?;
        let target = if chart.kind() == PlotKind::Density && chart.payload.density_domain.cumulative
        {
            // The axis target belongs to probability. The measured
            // statistic itself follows the displayed position unit.
            None
        } else if logical == 0
            && !matches!(
                chart.kind(),
                PlotKind::Violin | PlotKind::Ridgeline | PlotKind::Raincloud
            )
        {
            if let Some(declared) = chart.source_unit(y) {
                if chart.histogram_geometry_input().is_none()
                    && !chart.is_supplied_density()
                    && !declared.same_representation(&height_unit(
                        stat,
                        decade.as_ref().unwrap_or(position.source()),
                        mass.as_ref(),
                    )?)
                {
                    return Err(Error::Data("computed distribution height has a derived unit; use a target to change it".into()));
                }
            }
            // A fill target converts the share after stacking. Any source
            // declaration above must still describe the original statistic.
            chart.payload.axes[y]
                .effective_unit()
                .filter(|_| !chart.payload.position.fills())
        } else {
            None
        };
        let supplied_height = if logical == 0 && chart.is_supplied_density() {
            chart
                .supplied_density_curve()
                .and_then(|(_, density)| density.get_unit())
                .or_else(|| chart.source_unit(y))
        } else {
            supplied_profile_height
        };
        Self::for_measure(
            position,
            chart.axis_equivalency([x, y][logical]),
            stat,
            target,
            mass.as_ref(),
            decade.as_ref(),
            supplied_height,
        )
        .map(Box::new)
        .map(Some)
    }

    pub(super) fn for_position(
        position: Converter,
        relation: Option<crate::units::Equivalency>,
        stat: HistogramStat,
        target: Option<&Unit>,
        mass: Option<&Unit>,
    ) -> Result<Self> {
        Self::for_measure(position, relation, stat, target, mass, None, None)
    }

    // A fixed integration coordinate (e.g. log10) is independent of the
    // physical representation chosen for drawing positions and bandwidths.
    fn for_measure(
        position: Converter,
        relation: Option<crate::units::Equivalency>,
        stat: HistogramStat,
        target: Option<&Unit>,
        mass: Option<&Unit>,
        fixed: Option<&Unit>,
        supplied_height: Option<&Unit>,
    ) -> Result<Self> {
        let source_width = position.source().difference()?;
        let width = position.target().difference()?;
        let bandwidth = if position.is_affine() {
            source_width.converter_in(&width, relation)?
        } else {
            source_width.converter_to(&source_width)?
        };
        let density =
            fixed.is_none() && matches!(stat, HistogramStat::Density | HistogramStat::Frequency);
        let author_height = height_unit(stat, fixed.unwrap_or(position.source()), mass)?;
        let natural = height_unit(stat, fixed.unwrap_or(position.target()), mass)?;
        let target = target.unwrap_or(&natural);
        if let Some(declared) = supplied_height {
            declared.converter_to(&author_height)?;
        }
        // Ordinary inverse units already include the exact affine factor.
        // Physical equivalencies instead change the measure itself first.
        let jacobian = density
            && (!position.is_affine() || !position.source().is_compatible(position.target()));
        let (source_height, height) = if jacobian {
            let source = supplied_height
                .filter(|unit| !unit.same_representation(&author_height))
                .map(|unit| unit.converter_to(&author_height))
                .transpose()?;
            (source, natural.converter_to(target)?)
        } else {
            let input = supplied_height.unwrap_or(&author_height);
            (None, input.converter_to(target)?)
        };
        Ok(Self {
            position,
            bandwidth,
            height,
            source_height,
            density,
            jacobian,
        })
    }

    pub fn ordinate(&self, x: f64, value: f64) -> Result<f64> {
        if self.jacobian {
            self.position.convert_density_between(
                x,
                value,
                self.source_height.as_ref(),
                &self.height,
            )
        } else {
            self.height.convert(value)
        }
    }

    pub(super) fn convert_bin_height_ratio(
        &self,
        bounds: (f64, f64),
        height: &BigRational,
    ) -> Result<f64> {
        if self.density && !self.position.is_affine() {
            let natural = self.position.convert_bin_density_ratio(bounds, height)?;
            self.height.convert(natural)
        } else {
            self.ordinate_ratio(bounds.0, height)
        }
    }

    pub(super) fn convert_height_ratio(&self, height: &BigRational) -> Result<f64> {
        self.height.convert_ratio(height)
    }

    fn ordinate_ratio(&self, x: f64, value: &BigRational) -> Result<f64> {
        if self.jacobian {
            let natural = self.position.convert_density_ratio(x, value)?;
            self.height.convert(natural)
        } else {
            self.height.convert_ratio(value)
        }
    }

    pub fn grid(&self, grid: &mut [f64]) -> Result<()> {
        for (slot, value) in grid.iter_mut().enumerate() {
            crate::operation::check()?;
            *value = self
                .position
                .convert(*value)
                .map_err(|e| e.with_prefix(&format!("density grid node {slot}")))?;
        }
        if self.position.is_decreasing() {
            grid.reverse();
        }
        if grid.windows(2).any(|p| p[0] >= p[1]) {
            return Err(Error::Data(
                "density coordinates collapse in the target unit".into(),
            ));
        }
        Ok(())
    }

    pub fn densities(&self, grid: &[f64], values: &mut [f64]) -> Result<()> {
        debug_assert_eq!(grid.len(), values.len());
        for (slot, (&x, value)) in grid.iter().zip(values.iter_mut()).enumerate() {
            crate::operation::check()?;
            *value = self
                .ordinate(x, *value)
                .map_err(|e| e.with_prefix(&format!("density node {slot}")))?;
        }
        if self.position.is_decreasing() {
            values.reverse();
        }
        Ok(())
    }
}

pub(super) fn summary(
    position: &Converter,
    median: &mut f64,
    pairs: [(&mut f64, &mut f64); 3],
) -> Result<()> {
    *median = position.convert(*median)?;
    for (lower, upper) in pairs {
        (*lower, *upper) = position.convert_interval((*lower, *upper))?;
    }
    Ok(())
}

#[test]
fn supplied_distributions_convert_without_evaluating_kernels() -> Result<()> {
    use crate::{
        plots::{HistogramGeometry, RaincloudInput},
        stats::distribution::KDE_CALLS,
        CategoryValues, Plot,
    };
    let geometry = Plot::raincloud(RaincloudInput::samples(
        CategoryValues::new("group", ["a"; 3])?,
        NumericValues::new("length", [10., 20., 30.]).unit("mm")?,
    ))
    .stat_result()?;
    let rain = Plot::raincloud(RaincloudInput::geometry(geometry)).y_target_unit("cm")?;
    let bins = HistogramGeometry::bins(
        NumericValues::new("lower", [0., 10.]),
        NumericValues::new("upper", [10., 20.]),
        NumericValues::new("height", [0.05, 0.05]),
        HistogramStat::Density,
    )
    .kde(
        NumericValues::new("grid", [2., 18.]),
        NumericValues::new("density", [0.03, 0.07]),
    );
    let hist = Plot::histogram(HistogramInput::geometry(bins))
        .x_unit("mm")?
        .x_target_unit("cm")?;
    KDE_CALLS.with(|count| count.set(0));
    let result = hist.stat_result()?;
    assert_eq!(
        result.geometry().get_bins().bin_height().get(1),
        Some(Some(0.5))
    );
    assert_eq!(rain.stat_result()?.median().get(0), Some(Some(2.)));
    hist.render()?;
    rain.render()?;
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 0);
    Ok(())
}

#[test]
fn nonlinear_supplied_geometry_never_calls_the_estimator() -> Result<()> {
    use crate::{
        plots::{HistogramGeometry, RaincloudInput},
        stats::distribution::KDE_CALLS,
        units::Equivalency,
        CategoryValues, Plot,
    };
    let input = Plot::raincloud(RaincloudInput::samples(
        CategoryValues::new("group", ["a"; 3])?,
        NumericValues::new("period", [10., 11., 12.]).unit("s")?,
    ))
    .stat_result()?;
    let rain = Plot::raincloud(RaincloudInput::geometry(input))
        .y_target_unit_with("Hz", Equivalency::period_frequency())?
        .size(900, 700);
    let bins = HistogramGeometry::bins(
        NumericValues::new("lower", [1., 2.]).unit("s")?,
        NumericValues::new("upper", [2., 4.]),
        NumericValues::new("height", [0.5, 0.25]),
        HistogramStat::Density,
    )
    .kde(
        NumericValues::new("grid", [1., 4.]),
        NumericValues::new("density", [0.125, 0.125]),
    );
    let hist = Plot::histogram(HistogramInput::geometry(bins))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?
        .size(900, 700);
    KDE_CALLS.with(|count| count.set(0));
    assert_eq!(
        hist.stat_result()?
            .geometry()
            .get_bins()
            .bin_height()
            .get(0),
        Some(Some(2.))
    );
    assert_eq!(rain.stat_result()?.median().get(0), Some(Some(1. / 11.)));
    hist.render_with_results()?;
    rain.render_with_results()?;
    assert_eq!(KDE_CALLS.with(std::cell::Cell::get), 0);
    Ok(())
}
