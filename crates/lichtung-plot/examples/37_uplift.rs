#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;
#[path = "support/synthetic.rs"]
mod synthetic;

use lichtung_plot::{
    coordinates::TickGeneration, formatting::Labels, guides::LegendPolicy, layout::SizeUnit,
    plots::BarInput, scales::QualitativePalette, stats::Summary, style::OpaqueColor,
    theme::ReadingContext, CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut sites = Vec::new();
    let mut displacements = Vec::new();
    // Synthetic replicate geodetic displacements over one year, in metres.
    for (i, offset) in (1..=9).zip([-8.6, -6.9, -3.7, -2.6, -0.8, 1.9, 4.3, 6.1, 9.8]) {
        for j in 0..31 {
            sites.push(format!("S{i}"));
            displacements.push(
                (offset + (1.3 + 0.25 * f64::from(i)) * synthetic::normal(i * 100 + j)) / 1000.,
            );
        }
    }
    let colors = [
        "#102344", "#084B74", "#15739F", "#43A9A5", "#BDDFD4", "#F2BC54", "#ED9128", "#D7582D",
        "#B1283C",
    ]
    .map(OpaqueColor::hex)
    .into_iter()
    .collect::<Result<Vec<_>>>()?;
    let page = Plot::horizontal_bar(
        CategoryValues::new("Station", sites)?,
        BarInput::samples(NumericValues::new("Vertical displacement", displacements).unit("m")?),
    )
    .statistic(Summary::Median)?
    .x_target_unit("mm")?
    .x_label("Median displacement (mm)")
    .zero_line()
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .x_limits(-12., 12.)
    .x_tick_generation(TickGeneration::target(5)?)
    .legend(LegendPolicy::Hidden)
    .render()?;
    paper::publish(&page, &directory, "uplift", 1)
}
