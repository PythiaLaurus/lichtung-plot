//! Paired chemistry measurements with separate distributions for each zone.

#[path = "support/estuary.rs"]
mod estuary;
#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use lichtung_plot::{
    coordinates::TickGeneration,
    formatting::Labels,
    guides::{LegendPolicy, LegendPosition},
    layout::SizeUnit,
    theme::ReadingContext,
    CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let theme = Theme::nature().for_reading(ReadingContext::Paper)?;
    let mut zones = Vec::new();
    let mut salts = Vec::new();
    let mut nutrients = Vec::new();
    for (zone, salt, nitrate, _) in estuary::bottles() {
        zones.push(zone);
        salts.push(salt);
        nutrients.push(nitrate);
    }
    let page = Plot::marginal(
        NumericValues::new("Practical salinity", salts),
        NumericValues::new("Nitrate (µmol/L)", nutrients),
    )
    .hue(CategoryValues::new("Zone", zones)?)
    .categorical_color_scale(estuary::colors()?)
    .labels(Labels::raw())
    .theme(theme)
    .size_with_unit(89., 78., SizeUnit::Millimeter)?
    .x_tick_generation(TickGeneration::target(6)?)
    .y_tick_generation(TickGeneration::target(6)?)
    .legend(LegendPolicy::Visible(LegendPosition::InsideTopRight))
    .render()?;
    paper::publish(&page, &directory, "estuary_nutrients", 1)?;
    Ok(())
}
