//! One source-space KDE per native strip. A linked peer can extend its
//! evaluation range, but cannot change the sample membership or bandwidth.
use super::{range_from_groups, region_curves, HueGroup};
use crate::{builder::PlotDescription, layout::RawWindow, plots::kde_units::KdeUnits, Result};

#[derive(Debug)]
pub(super) struct StripMeasure {
    kernels: Vec<crate::stats::distribution::Evaluator>,
    kernel: crate::stats::Kernel,
    pub(super) units: KdeUnits,
    original_range: Option<(f64, f64)>,
    pub(super) display_range: Option<(f64, f64)>,
}

impl StripMeasure {
    pub(super) fn prepare(
        chart: &PlotDescription,
        groups: &[HueGroup],
        side: usize,
        window: Option<RawWindow>,
        active: bool,
    ) -> Result<Self> {
        let axis = &chart.payload.axes[side];
        let target = if let Some(target) = axis.effective_unit() {
            Some(target.clone())
        } else {
            PlotDescription::shared_axis_target(&[chart], side)?
        };
        let kde = groups.iter().any(|g| g.bandwidths[side].is_some());
        let units = KdeUnits::new(
            chart.source_unit(side),
            target.as_ref(),
            chart.axis_equivalency(side),
            kde,
        )?;
        let kernel = chart.density_kernel_spec().clone();
        let kernels = if kde {
            crate::data::source::collect_source(groups.iter().map(|g| {
                crate::stats::distribution::Evaluator::prepare(&kernel).map_err(|e| {
                    e.with_prefix(&format!(
                        "marginal: {} distribution for {}",
                        if side == 0 { "x" } else { "y" },
                        g.identity.description(g.collapsed)
                    ))
                })
            }))?
        } else {
            Vec::new()
        };
        let (original_range, display_range) = if !active {
            (None, None)
        } else if let Some(window) = window {
            // A standalone result sees authored endpoints. Rendering has
            // already resolved the axis, including shared physical windows.
            let range = if let (None, Some(target)) = (axis.effective_unit(), target.as_ref()) {
                let mut spec = axis.clone();
                spec.capture_pending(chart.source_unit(side).unwrap_or(target));
                spec.convert_axis(target)?;
                spec.window.expect("configured window").pair()
            } else {
                window.pair()
            };
            (None, Some(range))
        } else if !kde {
            // Padding is layout space. On a logarithmic or reciprocal axis it
            // must not turn a valid observation into an invalid source value.
            let extent = crate::data::min_max(
                groups
                    .iter()
                    .flat_map(|group| group.samples(side).iter().copied()),
                "marginal",
            )?;
            (
                None,
                Some(super::marginal_data_display_range(
                    units.display_range(extent)?,
                )),
            )
        } else {
            let raw = range_from_groups(&kernels, &kernel, groups, side)?;
            (Some(raw), Some(units.display_range(raw)?))
        };
        Ok(Self {
            kernels,
            kernel,
            units,
            original_range,
            display_range,
        })
    }

    pub(super) fn finish(
        &self,
        groups: &mut [HueGroup],
        side: usize,
        display: (f64, f64),
    ) -> Result<(Vec<f64>, Vec<Vec<f64>>)> {
        let mut result = if groups.iter().any(|g| g.bandwidths[side].is_some()) {
            let range = match self.original_range {
                Some(raw) if self.display_range == Some(display) => raw,
                _ => self.units.source_range(display)?,
            };
            region_curves(&self.kernels, &self.kernel, groups, range, side)?
        } else {
            (Vec::new(), Vec::new())
        };
        self.units.curve(&mut result.0, result.1.iter_mut())?;
        for group in groups {
            let samples = if side == 0 {
                &mut group.x
            } else {
                &mut group.y
            };
            self.units.samples(samples, &mut group.bandwidths[side])?;
        }
        Ok(result)
    }
}
