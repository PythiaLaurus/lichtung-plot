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
    supplied_per_decade: bool,
) -> Result<(NumericValues, NumericValues)> {
    let Some(m) = measure else {
        if x.get_unit().is_some() || (!supplied_per_decade && y.get_unit().is_some()) {
            return Err(Error::Data(
                "a measured KDE requires a histogram position unit".into(),
            ));
        }
        let y = if supplied_per_decade {
            let density = crate::units::Unit::parse("decade")?.difference()?.pow(-1)?;
            column(y, &density, &density)?
        } else {
            y.clone()
        };
        return Ok((x.clone(), y));
    };
    let reference = m.position.source();
    let density = if supplied_per_decade {
        crate::units::Unit::parse("decade")?.difference()?.pow(-1)?
    } else {
        x.get_unit().unwrap_or(reference).difference()?.pow(-1)?
    };
    let target = if supplied_per_decade {
        density.clone()
    } else {
        reference.difference()?.pow(-1)?
    };
    Ok((
        column(x, reference, reference)?,
        column(y, &density, &target)?,
    ))
}

pub(super) fn author_geometry(
    chart: &PlotDescription,
    input: &HistogramGeometry,
    measure: Option<&Measure>,
) -> Result<HistogramGeometry> {
    let bins = input.get_bins();
    let mut geometry = input.clone();
    let position = measure.map(|m| m.position.source());
    let decade = chart
        .per_decade()
        .then(|| crate::units::Unit::parse("decade"))
        .transpose()?;
    if let Some(rate_unit) = decade.as_ref().or(position) {
        let side = chart.payload.axis_order.pair([0, 1])[1];
        let physical = |v: &NumericValues| match position {
            Some(unit) => column(v, unit, unit),
            None if v.get_unit().is_none() => Ok(v.clone()),
            None => Err(Error::Data(
                "measured histogram coordinates require a position unit".into(),
            )),
        };
        // The incoming bins describe the original statistic. In cumulative
        // mode the eventual ordinate may have a different dimension.
        let input_unit = crate::plots::distribution_units::height_unit(
            bins.bin_stat(),
            rate_unit,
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
            physical(bins.bin_lower())?,
            physical(bins.bin_upper())?,
            column(bins.bin_height(), default, height)?,
        );
        if let Some(rug) = input.get_rug() {
            let height = crate::plots::distribution_units::height_unit(
                chart.payload.histogram_cumulative.height(bins.bin_stat()),
                rate_unit,
                chart.histogram_mass_unit()?.as_ref(),
            )?;
            let height = &height;
            let default = if chart.payload.histogram_cumulative == crate::stats::Cumulative::Off {
                default
            } else {
                height
            };
            geometry.set_rug(
                physical(rug.rug_x())?,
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
        let (x, y) = author_curve(x, y, measure, chart.per_decade())?;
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
    if chart.per_decade() {
        let unit = crate::plots::distribution_units::height_unit(
            source.bin_stat(),
            &crate::units::Unit::parse("decade")?,
            chart.histogram_mass_unit()?.as_ref(),
        )?;
        let mut values = crate::data::source::collect_source(bins.iter().map(|b| Ok(b.height)))?;
        if m.position.is_decreasing() {
            values.reverse();
        }
        return m.ordered_column(source.bin_height(), values.into_iter(), &unit);
    }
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

/// A mass or per-decade axis can be measured even when positions are
/// plain numbers. Never manufacture a dimensionless position declaration.
pub(super) fn unmeasured_height_conversion(
    chart: &PlotDescription,
) -> Result<Option<(crate::units::Converter, crate::units::Unit)>> {
    let Some(height) = chart.distribution_height_unit(None)? else {
        return Ok(None);
    };
    let side = chart.payload.axis_order.pair([0, 1])[1];
    if chart.histogram_geometry_input().is_none()
        && chart
            .source_unit(side)
            .is_some_and(|u| !u.same_representation(&height))
    {
        return Err(Error::Data(
            "histogram: declared height conflicts with derived unit".into(),
        ));
    }
    let target = if chart.payload.position.fills() {
        &height
    } else {
        chart.payload.axes[side].effective_unit().unwrap_or(&height)
    };
    let converter = height.converter_to(target)?;
    Ok(Some((converter, target.clone())))
}

pub(super) fn convert_unmeasured_positions(
    chart: &PlotDescription,
    bins: &mut [Bin],
    curve: Option<&mut [KdePoint]>,
    rugs: &mut [RugSegment],
) -> Result<Option<crate::units::Unit>> {
    let Some((converter, target)) = unmeasured_height_conversion(chart)? else {
        return Ok(None);
    };
    for bin in bins {
        crate::operation::check()?;
        bin.height = converter.convert(bin.height)?;
    }
    for point in curve.into_iter().flatten() {
        crate::operation::check()?;
        point.y = converter.convert(point.y)?;
    }
    for rug in rugs {
        crate::operation::check()?;
        rug.baseline = converter.convert(rug.baseline)?;
        rug.top = converter.convert(rug.top)?;
    }
    Ok(Some(target))
}

impl Measure {
    pub(super) fn convert_density_at(&self, x: f64, density: f64, per_decade: bool) -> Result<f64> {
        if per_decade {
            Ok(density)
        } else {
            self.position.convert_density(x, density)
        }
    }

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
        if let Some(widths) = original.decade_widths() {
            if self.position.is_decreasing() {
                let slots = crate::data::source::collect_source((0..widths.len()).rev().map(Ok))?;
                geometry = geometry.decade_widths(widths.select(&slots)?);
            }
        }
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
