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
        column(y, &density, m.height.source())?,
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
        let height = m.height.source();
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
            geometry.set_rug(
                column(rug.rug_x(), position, position)?,
                column(rug.rug_baseline(), default, height)?,
                column(rug.rug_top(), default, height)?,
            );
        }
    } else if bins.bin_upper().get_unit().is_some()
        || bins.bin_height().get_unit().is_some()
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
            (bin.lower, bin.upper) = self
                .position
                .convert_interval((bin.lower, bin.upper))
                .map_err(|e| e.with_prefix(&format!("histogram bin {slot}")))?;
            bin.height = self.height.convert(bin.height)?;
        }
        if let Some(points) = curve {
            for point in points.iter_mut() {
                point.x = self.position.convert(point.x)?;
                point.y = self.height.convert(point.y)?;
            }
            if points.windows(2).any(|p| p[0].x >= p[1].x) {
                return Err(Error::Data(
                    "histogram KDE coordinates collapse in the target unit".into(),
                ));
            }
        }
        for rug in rugs {
            crate::operation::check()?;
            rug.x = self.position.convert(rug.x)?;
            (rug.baseline, rug.top) = self.height.convert_interval((rug.baseline, rug.top))?;
        }
        if let Some(value) = bandwidth {
            *value = self.width.convert(*value)?;
        }
        Ok(())
    }
}
