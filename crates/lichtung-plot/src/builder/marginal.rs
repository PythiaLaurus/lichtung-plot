//! Member-changing edits on a mapped Marginal acquire the replacement now.

use super::Plot;
use crate::{
    data::{IntoPanelDraw, SourceRows},
    kind::{MappedMarginal, Marginal, MarginalFamily},
    layout::PanelPath,
    plots::marginal::{MarginalStrip, StripPanel},
    CategoryValues, Error, Result,
};
use std::marker::PhantomData;

impl<K: MarginalFamily> Plot<K> {
    /// Full-length parent roles for capturing a regional constructor before
    /// selecting the paired observations used by its mounted drawing.
    #[doc(hidden)]
    pub fn marginal_inputs(
        &self,
        region: crate::layout::MarginalRegion,
    ) -> Result<crate::data::PanelInputs> {
        self.description
            .strip_inputs(MarginalStrip::from_region(region))
    }

    /// Replace the top density with a scientific plot sharing the Joint x axis.
    ///
    /// An existing plot keeps its own observations. A function runs now,
    /// once for the paired observations in input order.
    /// Its univariate value is x. Further member edits on the returned plot
    /// are fallible because they rebuild the child from the new projection.
    ///
    /// ```
    /// use lichtung_plot::{data::PanelData, plots::HistogramInput, stats::HistogramBins, NumericValues, Plot};
    /// let joint = Plot::marginal(
    ///     NumericValues::new("time", [0., 1., 3., 4.]),
    ///     NumericValues::new("value", [1., 2., 2., 4.]),
    /// ).top(|s: &PanelData| {
    ///     Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(2)))
    /// })?;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn top(self, draw: impl IntoPanelDraw) -> Result<Plot<MappedMarginal>> {
        self.mount(MarginalStrip::Top, draw)
    }

    /// Replace the right density with a scientific drawing of the paired y values.
    ///
    /// The factory receives y as `Value`. Q-Q, vertical dotplots and rugs
    /// on the left or right edge already place observations on logical y.
    /// Other strip drawings use (value, statistic) order.
    /// The mounted child has physical (statistic, value) axes, including for
    /// panel-local axis edits, overlays, projection and picking.
    pub fn right(self, draw: impl IntoPanelDraw) -> Result<Plot<MappedMarginal>> {
        self.mount(MarginalStrip::Right, draw)
    }

    /// Replace the central scatter with a scientific plot sharing both measurement axes.
    ///
    /// Projected draws receive paired observations as X and Y. An existing
    /// plot retains its own source and participates in both common windows.
    pub fn joint(self, draw: impl IntoPanelDraw) -> Result<Plot<MappedMarginal>> {
        self.mount(MarginalStrip::Joint, draw)
    }

    fn mount(
        mut self,
        strip: MarginalStrip,
        draw: impl IntoPanelDraw,
    ) -> Result<Plot<MappedMarginal>> {
        self.description.validate_mapping()?;
        let draw = draw.into_panel_draw();
        if !self.description.payload.strips[strip.slot()]
            .as_ref()
            .is_some_and(|panel| panel.binding.draw.same_declaration(&draw))
        {
            self.description.validate_value_alignment()?;
            let panel = StripPanel::bind(&self.description, strip, draw)?;
            self.description.payload_mut().strips[strip.slot()] = Some(panel);
            self.description.retire_native_insets()?;
        }
        Ok(Plot {
            description: self.description,
            marker: PhantomData,
        })
    }
}

impl Plot<MappedMarginal> {
    /// Effective drawing for an explicitly mounted region. Native regions
    /// have no independent declaration.
    #[must_use]
    pub fn panel_draw(
        &self,
        region: crate::layout::MarginalRegion,
    ) -> Option<&crate::data::PanelDraw> {
        let strip = MarginalStrip::from_region(region);
        self.description.payload.strips[strip.slot()]
            .as_ref()
            .map(|panel| &panel.binding.draw)
    }

    fn rebind(self, edit: impl FnOnce(Plot<Marginal>) -> Plot<Marginal>) -> Result<Self> {
        let base = Plot {
            description: self.description,
            marker: PhantomData,
        };
        let mut description = edit(base).into_description();
        description.validate_value_alignment()?;
        for strip in MarginalStrip::ALL {
            let slot = strip.slot();
            if let Some(previous) = &description.payload.strips[slot] {
                if previous.binding.draw.get_plot().is_some() {
                    continue;
                }
                let panel = StripPanel::bind(&description, strip, previous.binding.draw.clone())?;
                description.payload_mut().strips[slot] = Some(panel);
            }
        }
        Ok(Plot {
            description,
            marker: PhantomData,
        })
    }

    /// Update parent observation IDs and regenerate projected drawings.
    pub fn source_rows(self, rows: SourceRows) -> Result<Self> {
        if self.description.source_row_map().is_some_and(|old| {
            old == &rows && old.vector_source().same_binding(rows.vector_source())
        }) {
            return Ok(self);
        }
        self.rebind(|plot| plot.source_rows(rows))
    }

    /// Update the categorical color channel and regenerate projected drawings.
    pub fn hue(self, values: CategoryValues) -> Result<Self> {
        if self.description.payload.hue.as_ref().is_some_and(|old| {
            old == &values && old.vector_source().same_binding(values.vector_source())
        }) {
            return Ok(self);
        }
        self.rebind(|plot| plot.hue(values))
    }

    /// Update the graphical grouping channel and regenerate projected drawings.
    pub fn group(self, values: CategoryValues) -> Result<Self> {
        if self.description.payload.group.as_ref().is_some_and(|old| {
            old == &values && old.vector_source().same_binding(values.vector_source())
        }) {
            return Ok(self);
        }
        self.rebind(|plot| plot.group(values))
    }

    /// Identity of the actual mount, retained when a channel edit is a no-op.
    #[doc(hidden)]
    #[must_use]
    pub fn marginal_occurrence(&self, path: &PanelPath) -> Option<&crate::data::InstanceId> {
        self.description
            .mounted_strip(path)
            .map(|panel| &panel.identity)
    }

    /// Whether acquiring this child exchanged its producer's axes. Bindings
    /// use the same permutation for axis-owned resources on each acquisition.
    #[doc(hidden)]
    #[must_use]
    pub fn marginal_axes_swapped(&self, path: &PanelPath) -> bool {
        self.description
            .mounted_strip(path)
            .is_some_and(|panel| panel.axes_swapped)
    }

    /// Snapshot an independently owned scientific child without rerunning its draw.
    pub fn get_panel(&self, panel: &PanelPath) -> Result<Plot> {
        let mounted = self
            .description
            .mounted_strip(panel)
            .ok_or_else(|| Error::Data(format!("no mounted Marginal child at {panel:?}").into()))?;
        Ok(Plot {
            description: mounted.child.clone(),
            marker: PhantomData,
        })
    }
}
