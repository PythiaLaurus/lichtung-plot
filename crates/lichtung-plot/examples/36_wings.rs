#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;
#[path = "support/synthetic.rs"]
mod synthetic;

use lichtung_plot::{
    coordinates::TickGeneration,
    formatting::Labels,
    guides::{LegendPolicy, LegendPosition},
    layout::SizeUnit,
    scales::QualitativePalette,
    style::OpaqueColor,
    theme::ReadingContext,
    CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut wing = Vec::new();
    let mut mass = Vec::new();
    let mut habitat = Vec::new();
    // Simulated bird populations with correlated measurements.
    for (site, length, weight, offset) in [
        ("Coast", 83., 22., 0),
        ("Forest", 111., 47., 200),
        ("Marsh", 136., 34., 400),
    ] {
        for i in 0..88 {
            let z = synthetic::normal(offset + i);
            wing.push(length + 7. * z);
            mass.push(weight + 3.1 * z + 3.3 * synthetic::normal(911 + 29 * i + offset));
            habitat.push(site);
        }
    }
    let page = Plot::marginal(
        NumericValues::new("Wing chord (mm)", wing),
        NumericValues::new("Body mass (g)", mass),
    )
    .hue(CategoryValues::new("Site", habitat)?)
    .categorical_color_scale(QualitativePalette::extendable([
        OpaqueColor::hex("#153860")?,
        OpaqueColor::hex("#C24668")?,
        OpaqueColor::hex("#E88F22")?,
    ])?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .x_tick_generation(TickGeneration::target(5)?)
    .y_tick_generation(TickGeneration::target(5)?)
    .legend(LegendPolicy::Visible(LegendPosition::OutsideRightTop))
    .render()?;
    paper::publish(&page, &directory, "wings", 1)
}
