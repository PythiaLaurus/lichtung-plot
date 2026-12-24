#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use std::f64::consts::PI;

use lichtung_plot::{
    coordinates::{CategoryLabelSelection, TickGeneration},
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
    let mut hours = Vec::new();
    let mut sources = Vec::new();
    let mut generation = Vec::new();
    for hour in 0..24 {
        let t = f64::from(hour);
        let wind = 43. + 23. * (0.35 * t + 0.45).cos() + 8. * (0.86 * t).sin();
        let hydro = 18. + 27. * (-((t - 19.) / 2.5).powi(2)).exp();
        let solar = if (6..19).contains(&hour) {
            108. * (PI * (t - 5.) / 14.).sin().powf(1.6)
        } else {
            0.
        };
        for (source, power) in [("Hydro", hydro), ("Wind", wind), ("Solar", solar)] {
            hours.push(hour.to_string());
            sources.push(source);
            generation.push(power);
        }
    }
    let page = Plot::stacked_bar(
        CategoryValues::new("Hour (local time)", hours)?,
        NumericValues::new("Power (MW)", generation),
        CategoryValues::new("Source", sources)?,
    )
    .categorical_color_scale(QualitativePalette::extendable([
        OpaqueColor::hex("#334D88")?,
        OpaqueColor::hex("#159F9A")?,
        OpaqueColor::hex("#F2AC32")?,
    ])?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .x_category_labels(CategoryLabelSelection::every(3)?)
    .y_tick_generation(TickGeneration::target(5)?)
    .legend(LegendPolicy::Visible(LegendPosition::InsideTopLeft))
    .render()?;
    paper::publish(&page, &directory, "generation", 1)
}
