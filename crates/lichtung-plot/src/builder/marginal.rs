//! Member-changing edits on a mapped Marginal acquire the replacement now.

use super::Plot;
use crate::{
    data::{IntoPanelDraw, SourceRows},
    kind::{MappedMarginal, Marginal, MarginalFamily},
    layout::PanelPath,
    plots::marginal::TopPanel,
    CategoryValues, Error, Result,
};
use std::marker::PhantomData;

impl<K: MarginalFamily> Plot<K> {
    /// Replace the top density with a scientific plot sharing the Joint x axis.
    ///
    /// The function runs now, once for the paired observations in input order.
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
    pub fn top(mut self, draw: impl IntoPanelDraw) -> Result<Plot<MappedMarginal>> {
        let draw = draw.into_panel_draw();
        if !self
            .description
            .payload
            .marginal_top
            .as_ref()
            .is_some_and(|top| top.draw.same_declaration(&draw))
        {
            let top = TopPanel::bind(&self.description, draw)?;
            self.description.payload_mut().marginal_top = Some(top);
        }
        Ok(Plot {
            description: self.description,
            marker: PhantomData,
        })
    }
}

impl Plot<MappedMarginal> {
    fn rebind(self, edit: impl FnOnce(Plot<Marginal>) -> Plot<Marginal>) -> Result<Self> {
        let draw = self
            .description
            .payload
            .marginal_top
            .as_ref()
            .expect("mapped Marginal owns its Top declaration")
            .draw
            .clone();
        let base = Plot {
            description: self.description,
            marker: PhantomData,
        };
        let mut description = edit(base).into_description();
        let top = TopPanel::bind(&description, draw)?;
        description.payload_mut().marginal_top = Some(top);
        Ok(Plot {
            description,
            marker: PhantomData,
        })
    }

    /// Rebuild the mounted drawing with the given parent observation IDs.
    pub fn source_rows(self, rows: SourceRows) -> Result<Self> {
        if self.description.source_row_map().is_some_and(|old| {
            old == &rows && old.vector_source().same_binding(rows.vector_source())
        }) {
            return Ok(self);
        }
        self.rebind(|plot| plot.source_rows(rows))
    }

    /// Rebuild the mounted drawing with a new categorical color channel.
    pub fn hue(self, values: CategoryValues) -> Result<Self> {
        if self.description.payload.hue.as_ref().is_some_and(|old| {
            old == &values && old.vector_source().same_binding(values.vector_source())
        }) {
            return Ok(self);
        }
        self.rebind(|plot| plot.hue(values))
    }

    /// Rebuild the mounted drawing with a new graphical grouping channel.
    pub fn group(self, values: CategoryValues) -> Result<Self> {
        if self.description.payload.group.as_ref().is_some_and(|old| {
            old == &values && old.vector_source().same_binding(values.vector_source())
        }) {
            return Ok(self);
        }
        self.rebind(|plot| plot.group(values))
    }

    /// Snapshot an independently owned scientific child without rerunning its draw.
    pub fn get_panel(&self, panel: &PanelPath) -> Result<Plot> {
        if !TopPanel::is_top(panel) {
            return Err(Error::Data(
                format!("no mounted Marginal child at {panel:?}").into(),
            ));
        }
        let top = self
            .description
            .payload
            .marginal_top
            .as_ref()
            .expect("mapped Marginal");
        Ok(Plot {
            description: top.child.clone(),
            marker: PhantomData,
        })
    }
}
