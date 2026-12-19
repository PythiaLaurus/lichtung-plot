//! Distribution estimators consume the authored coordinates. Only the finished
//! nodes, bin endpoints and summaries are mapped to the axes used for training.
use crate::{
    builder::PlotDescription,
    plots::{HistogramInput, PlotKind, RaincloudInput},
    stats::HistogramStat,
    units::{Converter, Unit},
    Error, NumericValues, Result,
};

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

pub(super) fn height_unit(stat: HistogramStat, position: &Unit) -> Result<Unit> {
    match stat {
        HistogramStat::Count => Unit::parse("count"),
        HistogramStat::Probability => Unit::parse("1"),
        HistogramStat::Density => position.difference()?.pow(-1),
    }
}

impl PlotDescription {
    /// Logical ordinate of the scientific result for a given abscissa unit.
    /// Resolve the position first, including axis transposition and inheritance.
    pub(crate) fn distribution_height_unit(&self, position: Option<&Unit>) -> Result<Option<Unit>> {
        let stat = match self.kind() {
            PlotKind::Histogram => self.histogram_stat_spec(),
            PlotKind::Density => HistogramStat::Density,
            _ => return Ok(None),
        };
        position.map(|unit| height_unit(stat, unit)).transpose()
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
        source.converter_to(target.unwrap_or(source)).map(Some)
    }
}

/// Compiled once per producer; no unit lookup in kernel or geometry loops.
#[derive(Debug)]
pub(crate) struct Measure {
    pub position: Converter,
    pub width: Converter,
    pub height: Converter,
}

impl Measure {
    pub fn new(chart: &PlotDescription, logical: usize) -> Result<Option<Box<Self>>> {
        let Some(position) = chart.distribution_position(logical)? else {
            return Ok(None);
        };
        let width = position
            .source()
            .difference()?
            .converter_to(&position.target().difference()?)?;
        let height = if logical == 0 {
            let side = chart.payload.axis_order.pair([0, 1])[1];
            let source = chart
                .distribution_height_unit(Some(position.source()))?
                .expect("distribution height");
            let natural = chart
                .distribution_height_unit(Some(position.target()))?
                .expect("distribution height");
            let target = chart.payload.axes[side]
                .effective_unit()
                .unwrap_or(&natural);
            if let Some(declared) = chart.source_unit(side) {
                if !declared.same_representation(&source)
                    && chart.histogram_geometry_input().is_none()
                {
                    return Err(Error::Data("computed distribution height has a derived unit; use a target to change it".into()));
                }
            }
            source.converter_to(target)?
        } else {
            width
                .source()
                .pow(-1)?
                .converter_to(&width.target().pow(-1)?)?
        };
        Ok(Some(Box::new(Self {
            position,
            width,
            height,
        })))
    }

    pub fn grid(&self, grid: &mut [f64]) -> Result<()> {
        for value in grid.iter_mut() {
            *value = self.position.convert(*value)?;
        }
        if grid.windows(2).any(|p| p[0] >= p[1]) {
            return Err(Error::Data(
                "density coordinates collapse in the target unit".into(),
            ));
        }
        Ok(())
    }

    pub fn densities(&self, values: &mut [f64]) -> Result<()> {
        for value in values {
            *value = self.height.convert(*value)?;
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
