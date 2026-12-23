//! Draw each local group with the color and ordering of its original hue.
use super::HistogramSemantics;
use crate::{
    builder::PlotDescription,
    data::{
        source::{collect_source, reserve_source, sort_source_by},
        CollectivePair,
    },
    decorations::legend::{source::FillRole, GuideSourceKey},
    font::canonical::OperationContext,
    orchestrator::registration::CategoricalBinding,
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
        let mut order = collect_source(self.series.iter().enumerate().map(|(index, group)| {
            let ordinal = collectives
                .and_then(|pairs| pairs.iter().position(|pair| *pair == group.identity))
                .unwrap_or(index);
            Ok((ordinal, index))
        }))?;
        sort_source_by(&mut order, Ord::cmp)?;
        Ok(order)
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
        for &(_, index) in order {
            let identity = &self.series[index].identity;
            if identity.hue.is_some() {
                let entry = GuideSourceKey::collective(
                    chart.collective_legend_identity(identity)?,
                    chart,
                    false,
                )?;
                entries.push(entry.with_fill(
                    fill,
                    colors.color(identity)?,
                    FillRole::HistogramBin,
                ));
            }
        }
        Ok(entries)
    }
}
