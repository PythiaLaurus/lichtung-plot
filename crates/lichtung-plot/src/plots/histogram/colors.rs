//! Draw each local group with the color and ordering of its original hue.
use super::HistogramSemantics;
use crate::{
    builder::PlotDescription,
    data::{source::reserve_source, CollectivePair},
    decorations::legend::{
        source::{FillRole, LineRole},
        GuideSourceKey,
    },
    font::canonical::OperationContext,
    orchestrator::registration::CategoricalBinding,
    spec::HistogramElement,
    theme::{AccentColors, CategoryColors, ResolvedTheme},
    Result,
};
pub(super) struct Colors {
    map: std::sync::Arc<CategoryColors>,
    accent: AccentColors,
}
impl Colors {
    pub(super) fn color(&self, identity: &CollectivePair) -> Result<(u8, u8, u8)> {
        match &identity.hue {
            Some(hue) => self.map.color(hue),
            None => self.accent.color(0),
        }
    }
}
impl HistogramSemantics {
    pub(crate) fn hue_levels(&self) -> impl Iterator<Item = &str> + Clone {
        CollectivePair::hue_levels(self.series.iter().map(|s| &s.identity))
    }
    pub(super) fn colors(
        &self,
        binding: &CategoricalBinding,
        theme: &ResolvedTheme,
        resources: &OperationContext,
    ) -> Result<Colors> {
        let map = binding.resolve(self.hue_levels(), theme, resources)?;
        let accent = AccentColors::resolve(
            theme.marks.get_accents(),
            usize::from(self.series.iter().any(|s| s.identity.hue.is_none())),
        )?;
        Ok(Colors { map, accent })
    }

    pub(crate) fn group_order(
        &self,
        collectives: Option<&[CollectivePair]>,
    ) -> Result<Vec<(usize, usize)>> {
        crate::data::CollectivePair::order(self.series.iter().map(|s| &s.identity), collectives)
    }

    pub(crate) fn guide_entries_in_order(
        &self,
        chart: &PlotDescription,
        binding: &CategoricalBinding,
        theme: &ResolvedTheme,
        operation: &OperationContext,
        order: &[(usize, usize)],
    ) -> Result<Vec<GuideSourceKey>> {
        let colors = self.colors(binding, theme, operation)?;
        let mut entries = Vec::new();
        reserve_source(&mut entries, order.len())?;
        let fill = theme.marks.get_fills().get_bodies().get_histogram_bin();
        let line = theme.marks.get_data_lines().get_density_line();
        let element = chart.histogram_element_spec();
        for &(_, index) in order {
            let identity = &self.series[index].identity;
            if identity.hue.is_some() {
                let entry = GuideSourceKey::collective(
                    chart.collective_legend_identity(identity)?,
                    chart,
                    false,
                )?;
                let color = colors.color(identity)?;
                let entry = match element {
                    HistogramElement::Bars => entry.with_fill(fill, color, FillRole::HistogramBin),
                    HistogramElement::Step | HistogramElement::FrequencyPolygon => {
                        entry.with_line(line.backend_style(color), LineRole::HistogramBin)
                    }
                };
                entries.push(entry);
            }
        }
        Ok(entries)
    }
}
