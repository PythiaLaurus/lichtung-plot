//! Normalize supplied domains to the producer reference before comparing
//! support bounds. No supplied column passes through a statistical reducer.
use super::{Bin, HistogramGeometry, HistogramKde, KdePoint, RugSegment};
use crate::{
    builder::PlotDescription, plots::distribution_units::Measure, Error, NumericValues, Result,
};

fn column(
    values: &NumericValues,
    default: &crate::units::Unit,
    target: &crate::units::Unit,
) -> Result<NumericValues> {
    values.convert_measurements(values.get_unit().unwrap_or(default), target)
}

pub(super) fn author_curve(
    x: &NumericValues,
    y: &NumericValues,
    measure: Option<&Measure>,
) -> Result<(NumericValues, NumericValues)> {
    let Some(m) = measure else {
        if x.get_unit().is_some() || y.get_unit().is_some() {
            return Err(Error::Data(
                "a measured KDE requires a histogram position unit".into(),
            ));
        }
        return Ok((x.clone(), y.clone()));
    };
    let reference = m.position.source();
    let density = x.get_unit().unwrap_or(reference).difference()?.pow(-1)?;
    Ok((
        column(x, reference, reference)?,
        column(y, &density, &m.author_height)?,
    ))
}

pub(super) fn author_geometry(
    chart: &PlotDescription,
    input: &HistogramGeometry,
    measure: Option<&Measure>,
) -> Result<HistogramGeometry> {
    let bins = input.get_bins();
    let mut geometry = input.clone();
    if let Some(m) = measure {
        let side = chart.payload.axis_order.pair([0, 1])[1];
        let position = m.position.source();
        // The incoming bins describe the original statistic. In cumulative
        // mode the eventual ordinate may have a different dimension.
        let input_unit = crate::plots::distribution_units::height_unit(
            bins.bin_stat(),
            position,
            chart.histogram_mass_unit()?.as_ref(),
        )?;
        let height = &input_unit;
        let default = chart.source_unit(side).unwrap_or(height);
        if let Some(declared) = bins.bin_height().get_unit() {
            if chart.source_unit(side).is_some() && !default.same_representation(declared) {
                return Err(Error::Data(
                    "histogram height source conflicts with supplied column".into(),
                ));
            }
        }
        geometry.replace_bins(
            column(bins.bin_lower(), position, position)?,
            column(bins.bin_upper(), position, position)?,
            column(bins.bin_height(), default, height)?,
        );
        if let Some(rug) = input.get_rug() {
            let height = &m.author_height;
            let default = if chart.payload.histogram_cumulative == crate::stats::Cumulative::Off {
                default
            } else {
                height
            };
            geometry.set_rug(
                column(rug.rug_x(), position, position)?,
                column(rug.rug_baseline(), default, height)?,
                column(rug.rug_top(), default, height)?,
            );
        }
    } else if bins.bin_upper().get_unit().is_some()
        || (bins.bin_height().get_unit().is_some()
            && bins.bin_stat() != crate::stats::HistogramStat::Count)
        || input.get_rug().is_some_and(|r| {
            [r.rug_x(), r.rug_baseline(), r.rug_top()]
                .iter()
                .any(|v| v.get_unit().is_some())
        })
    {
        return Err(Error::Data(
            "measured histogram geometry requires a position unit".into(),
        ));
    }
    if let Some((x, y)) = input.get_kde().and_then(HistogramKde::get_precomputed) {
        let (x, y) = author_curve(x, y, measure)?;
        geometry.set_kde(x, y);
    }
    Ok(geometry)
}

/// Retain the independent original field in the displayed coordinate
/// without applying any target selected for the cumulative ordinate.
pub(super) fn original_heights(
    chart: &PlotDescription,
    measure: Option<&Measure>,
    input: &HistogramGeometry,
    bins: &[Bin],
) -> Result<NumericValues> {
    let source = input.get_bins();
    let Some(m) = measure else {
        return Ok(source.bin_height().clone());
    };
    let side = chart.payload.axis_order.pair([0, 1])[0];
    let raw = Measure::for_position(
        m.position.clone(),
        chart.axis_equivalency(side),
        source.bin_stat(),
        None,
        chart.histogram_mass_unit()?.as_ref(),
    )?;
    let mut original = crate::data::source::collect_source(bins.iter().copied().map(Ok))?;
    raw.histogram(&mut original, None, &mut [], &mut None)?;
    raw.ordered_column(
        source.bin_height(),
        original.iter().map(|b| b.height),
        raw.height.target(),
    )
}

/// A mass axis can be measured even when positions are plain numbers.
pub(super) fn convert_mass(
    chart: &PlotDescription,
    mass: Option<&crate::units::Unit>,
    bins: &mut [Bin],
    rugs: &mut [RugSegment],
) -> Result<Option<crate::units::Unit>> {
    let Some(mass) = mass else { return Ok(None) };
    let side = chart.payload.axis_order.pair([0, 1])[1];
    if chart
        .source_unit(side)
        .is_some_and(|u| !u.same_representation(mass))
    {
        return Err(Error::Data(
            "histogram: declared height conflicts with mass unit".into(),
        ));
    }
    let target = chart.payload.axes[side].effective_unit().unwrap_or(mass);
    let converter = mass.converter_to(target)?;
    for bin in bins {
        bin.height = converter.convert(bin.height)?;
    }
    for rug in rugs {
        rug.baseline = converter.convert(rug.baseline)?;
        rug.top = converter.convert(rug.top)?;
    }
    Ok(Some(target.clone()))
}

impl Measure {
    pub(super) fn histogram(
        &self,
        bins: &mut [Bin],
        curve: Option<&mut [KdePoint]>,
        rugs: &mut [RugSegment],
        bandwidth: &mut Option<f64>,
    ) -> Result<()> {
        for (slot, bin) in bins.iter_mut().enumerate() {
            crate::operation::check()?;
            let input = (bin.lower, bin.upper);
            let output = self
                .position
                .convert_interval(input)
                .map_err(|e| e.with_prefix(&format!("histogram bin {slot}")))?;
            bin.height = if self.density && !self.position.is_affine() {
                self.height
                    .convert(self.position.convert_bin_density(input, bin.height)?)?
            } else {
                self.ordinate(bin.lower, bin.height)?
            };
            (bin.lower, bin.upper) = output;
        }
        if self.position.is_decreasing() {
            bins.reverse();
        }
        if let Some(points) = curve {
            for (slot, point) in points.iter_mut().enumerate() {
                crate::operation::check()?;
                point.y = self
                    .ordinate(point.x, point.y)
                    .map_err(|e| e.with_prefix(&format!("histogram KDE node {slot}")))?;
                point.x = self.position.convert(point.x)?;
            }
            if self.position.is_decreasing() {
                points.reverse();
            }
            if points.windows(2).any(|p| p[0].x >= p[1].x) {
                return Err(Error::Data(
                    "histogram KDE coordinates collapse in the target unit".into(),
                ));
            }
        }
        // Rug rows are independent observations, not ordered curve nodes.
        for (slot, rug) in rugs.iter_mut().enumerate() {
            crate::operation::check()?;
            rug.baseline = self.ordinate(rug.x, rug.baseline)?;
            rug.top = self.ordinate(rug.x, rug.top)?;
            rug.x = self.position.convert(rug.x)?;
            if rug.baseline >= rug.top {
                return Err(Error::Data(
                    format!("histogram rug {slot} collapses in the target unit").into(),
                ));
            }
        }
        if let Some(value) = bandwidth {
            *value = self.bandwidth.convert(*value)?;
        }
        Ok(())
    }

    pub(super) fn bin_geometry(
        &self,
        input: &HistogramGeometry,
        bins: &[Bin],
    ) -> Result<HistogramGeometry> {
        let mut geometry = input.clone();
        let original = input.get_bins();
        let (mut lower, mut upper) = (original.bin_lower(), original.bin_upper());
        if self.position.is_decreasing() {
            std::mem::swap(&mut lower, &mut upper);
        }
        geometry.replace_bins(
            self.ordered_column(lower, bins.iter().map(|b| b.lower), self.position.target())?,
            self.ordered_column(upper, bins.iter().map(|b| b.upper), self.position.target())?,
            self.ordered_column(
                original.bin_height(),
                bins.iter().map(|b| b.height),
                self.height.target(),
            )?,
        );
        Ok(geometry)
    }

    pub(super) fn ordered_column(
        &self,
        column: &NumericValues,
        values: impl Iterator<Item = f64>,
        unit: &crate::units::Unit,
    ) -> Result<NumericValues> {
        if self.position.is_decreasing() {
            let slots = crate::data::source::collect_source((0..column.len()).rev().map(Ok))?;
            column.select(&slots)?.measured_result(values, unit)
        } else {
            column.measured_result(values, unit)
        }
    }
}
