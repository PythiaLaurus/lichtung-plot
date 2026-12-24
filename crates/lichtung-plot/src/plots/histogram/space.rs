//! Train bin coordinates in the requested scientific space. Segments used
//! by the drawing and the source-row reducer keep original sample coordinates.
use super::{prepare_edges, valid_edges};
use crate::{
    data::source::collect_source,
    stats::{BinSpace, HistogramBins},
    Error, Result,
};

#[derive(Debug)]
pub(super) struct Edges {
    pub original: Vec<f64>,
    pub transformed: Option<std::sync::Arc<LogGrid>>,
}

#[derive(Debug)]
pub(super) struct LogGrid {
    pub nodes: Vec<f64>,
    pub widths: Vec<f64>,
}

impl Edges {
    pub(super) fn train(values: &[f64], bins: &HistogramBins, space: BinSpace) -> Result<Self> {
        let BinSpace::Log10 { reference } = space else {
            return Ok(Self {
                original: prepare_edges(values, bins)?,
                transformed: None,
            });
        };
        if let HistogramBins::Edges(explicit) = bins {
            return Self::explicit(explicit.as_slice(), space);
        }
        let (low, high) = crate::data::min_max(values.iter().copied(), "histogram")?;
        let anchored = matches!(bins, HistogramBins::Anchored { .. });
        // A change of reference translates logarithms. Only an explicit
        // anchor depends on that translation. Work from the sample minimum
        // otherwise, so rounding the translation cannot move a boundary.
        let origin = if anchored { reference } else { low };
        let scaled = collect_source(values.iter().map(|&x| log_ratio(x, origin)))?;
        let mut grid = prepare_edges(&scaled, bins)?;
        let exact_extent =
            matches!(bins, HistogramBins::Auto | HistogramBins::Count(_)) && low < high;
        let invert = |nodes: &[f64]| {
            collect_source(nodes.iter().enumerate().map(|(i, &node)| {
                if exact_extent && i == 0 {
                    Ok(low)
                } else if exact_extent && i == nodes.len() - 1 {
                    Ok(high)
                } else {
                    unscale(node, origin)
                }
            }))
        };
        let mut x = invert(&grid)?;
        if x[0] > low || x[x.len() - 1] < high {
            // A neighbour of a lattice edge can have the very same rounded
            // logarithm. Extend the lattice instead of replacing its edge.
            let mut a = log_ratio(low, origin)?;
            let mut b = log_ratio(high, origin)?;
            if x[0] > low {
                a = a.next_down();
            }
            if x[x.len() - 1] < high {
                b = b.next_up();
            }
            grid = prepare_edges(&[a, b], bins)?;
            x = invert(&grid)?;
        }
        if x[0] > low || x[x.len() - 1] < high {
            return Err(Error::Data(
                "histogram: log10 boundaries cannot enclose the sample at this precision".into(),
            ));
        }
        let z = if anchored {
            grid
        } else {
            collect_source(x.iter().map(|&edge| log_ratio(edge, reference)))?
        };
        Self::from_coordinates(x, z)
    }

    pub(super) fn explicit(values: &[f64], space: BinSpace) -> Result<Self> {
        let original = collect_source(values.iter().copied().map(Ok))?;
        match space {
            BinSpace::Data => Ok(Self {
                original,
                transformed: None,
            }),
            BinSpace::Log10 { reference } => {
                let z = collect_source(original.iter().map(|&x| log_ratio(x, reference)))?;
                Self::from_coordinates(original, z)
            }
        }
    }

    fn from_coordinates(original: Vec<f64>, z: Vec<f64>) -> Result<Self> {
        if !valid_edges(&original) || original[0] <= 0. || !valid_edges(&z) {
            return Err(Error::Data("histogram: logarithmic bin edges must be positive in the sample unit, finite and distinct in both coordinates".into()));
        }
        // Subtracting distant rounded log positions can lose the entire
        // width of a narrow bin. Use the ratio of its physical boundaries.
        let widths = collect_source(original.windows(2).map(|pair| log_ratio(pair[1], pair[0])))?;
        Ok(Self {
            original,
            transformed: Some(crate::data::source::source_arc(LogGrid {
                nodes: z,
                widths,
            })?),
        })
    }
}

fn log_ratio(x: f64, reference: f64) -> Result<f64> {
    crate::operation::check()?;
    if !x.is_finite() || x <= 0. || !reference.is_finite() || reference <= 0. {
        return Err(Error::Data(
            "histogram: log10 requires a positive finite reference and positive finite coordinates"
                .into(),
        ));
    }
    let ratio = x / reference;
    let z = if (0.5..=2.).contains(&ratio) {
        ((x - reference) / reference).ln_1p() / std::f64::consts::LN_10
    } else if ratio.is_normal() {
        ratio.log10()
    } else {
        x.log10() - reference.log10()
    };
    Ok(z)
}

fn unscale(z: f64, reference: f64) -> Result<f64> {
    crate::operation::check()?;
    let power = 10_f64.powf(z);
    let value = if z.abs() < 0.1 {
        (z * std::f64::consts::LN_10)
            .exp_m1()
            .mul_add(reference, reference)
    } else if power.is_normal() {
        reference * power
    } else {
        10_f64.powf(z + reference.log10())
    };
    if value.is_finite() && value > 0. {
        Ok(value)
    } else {
        Err(Error::Data(format!("histogram: log10 boundary {z} at reference {reference} is outside positive finite sample coordinates").into()))
    }
}

impl crate::builder::PlotDescription {
    pub(crate) fn validate_bin_space(&self) -> Result<()> {
        let geometry = self.histogram_geometry_input();
        validate_space(
            self.payload.histogram_space,
            self.payload.histogram_measure,
            self.histogram_bins_spec(),
            self.source_unit(self.payload.axis_order.pair([0, 1])[0]),
            geometry,
        )
    }
}

pub(super) fn validate_space(
    space: BinSpace,
    measure: crate::stats::BinMeasure,
    rule: &HistogramBins,
    unit: Option<&crate::units::Unit>,
    geometry: Option<&crate::plots::HistogramGeometry>,
) -> Result<()> {
    match space {
        BinSpace::Data
            if measure == crate::stats::BinMeasure::Transformed
                && geometry.is_none_or(|g| g.get_bins().decade_widths().is_none()) =>
        {
            Err(Error::Data(
                "histogram: transformed rates require a transformed bin space".into(),
            ))
        }
        BinSpace::Data => Ok(()),
        BinSpace::Log10 { reference } => {
            if reference <= 0. || !reference.is_finite() {
                return Err(Error::Data(
                    "histogram: log10 reference must be finite and positive".into(),
                ));
            }
            if geometry.is_some() {
                return Err(Error::Data(
                    "histogram: supplied heights cannot train a bin coordinate".into(),
                ));
            }
            if matches!(rule, HistogramBins::Integers) {
                return Err(Error::Data(
                    "histogram: integer centers require data space".into(),
                ));
            }
            if unit.is_some_and(|u| u.is_log_position() || u.may_be_temperature_point()) {
                return Err(Error::Data(
                    "histogram: log10 ratios require a linear sample unit with a meaningful zero"
                        .into(),
                ));
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_ratio_keeps_extreme_and_adjacent_positive_samples() -> Result<()> {
        assert_eq!(log_ratio(1e300, 1e-300)?.to_bits(), 600_f64.to_bits());
        assert!(log_ratio(1e300_f64.next_down(), 1e300)? < 0.);
        assert!(log_ratio(1e300_f64.next_up(), 1e300)? > 0.);
        Ok(())
    }

    #[test]
    fn unanchored_edges_ignore_the_log_origin_at_a_boundary_tie() -> Result<()> {
        let x = [1., 10_f64.next_down(), 10., 10_f64.next_up(), 100.];
        for bins in [HistogramBins::Count(2), HistogramBins::Width(1.)] {
            for reference in [1., 2., 7., 1e-300, 1e300] {
                let edges = Edges::train(&x, &bins, BinSpace::Log10 { reference })?;
                assert_eq!(edges.original, [1., 10., 100.]);
                let log = edges.transformed.unwrap();
                assert_eq!(log.widths, [1., 1.]);
                assert_eq!(log.nodes[0].to_bits(), log_ratio(1., reference)?.to_bits());
            }
        }
        let bins = HistogramBins::width(1.).boundary(0.);
        let space = BinSpace::Log10 { reference: 2. };
        let edges = Edges::train(&[20_f64.next_down(), 200_f64.next_up()], &bins, space)?;
        assert_eq!(edges.original, [2., 20., 200., 2000.]);
        Ok(())
    }
}
