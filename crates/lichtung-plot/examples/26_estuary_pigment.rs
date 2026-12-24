//! Read the skew of a concentration distribution alongside individual samples.

#[path = "support/estuary.rs"]
mod estuary;
#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use lichtung_plot::{
    coordinates::TickGeneration, formatting::Labels, guides::LegendPolicy, layout::SizeUnit,
    plots::RaincloudInput, theme::ReadingContext, CategoryValues, NumericValues, Plot, Result,
    Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let theme = Theme::nature().for_reading(ReadingContext::Paper)?;
    let (zones, pigment): (Vec<_>, Vec<_>) = estuary::bottles()
        .map(|(zone, _, _, pigment)| (zone, pigment))
        .unzip();
    let page = Plot::raincloud(RaincloudInput::samples(
        CategoryValues::new("Zone", zones)?,
        NumericValues::new("Chlorophyll a (µg/L)", pigment),
    ))
    .categorical_color_scale(estuary::colors()?)
    .labels(Labels::raw())
    .theme(theme)
    .size_with_unit(89., 78., SizeUnit::Millimeter)?
    .y_tick_generation(TickGeneration::target(6)?)
    .legend(LegendPolicy::Hidden)
    .render()?;
    paper::publish(&page, &directory, "estuary_pigment", 1)?;
    Ok(())
}
