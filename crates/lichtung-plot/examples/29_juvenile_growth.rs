//! Paired views of synthetic fork lengths sampled at four ages.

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
    layout::{SizeUnit, TrackSize},
    plots::BarInput,
    scales::CategoricalColorMap,
    stats::{Bandwidth, Summary},
    style::OpaqueColor,
    theme::ReadingContext,
    Canvas, CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut ages = Vec::new();
    let mut lengths = Vec::new();
    for (age, length, spread, start) in [
        ("1", 14.0, 1.65, 0),
        ("2", 21.8, 2.15, 100),
        ("3", 28.0, 2.50, 200),
        ("4", 32.5, 2.70, 300),
    ] {
        for i in 0..48 {
            ages.push(age);
            lengths.push(length + spread * synthetic::normal(start + i));
        }
    }
    let ages = CategoryValues::new("Age (yr)", ages)?;
    let lengths = NumericValues::new("Fork length (cm)", lengths);
    let colors = CategoricalColorMap::new([
        ("1".into(), OpaqueColor::hex("#DC941F")?),
        ("2".into(), OpaqueColor::hex("#169B8A")?),
        ("3".into(), OpaqueColor::hex("#445A9A")?),
        ("4".into(), OpaqueColor::hex("#521D47")?),
    ])?;
    let profiles = Plot::density(lengths.clone())
        .hue(ages.clone())
        .bandwidth(Bandwidth::Silverman)
        .categorical_color_scale(colors.clone())
        .x_limits(5., 45.)
        .x_tick_generation(TickGeneration::target(7)?)
        .y_label("Density (1/cm)")
        .labels(Labels::raw())
        .legend(LegendPolicy::Visible(LegendPosition::InsideTopRight));
    let medians = Plot::bar(ages, BarInput::samples(lengths).statistic(Summary::Median))
        .categorical_color_scale(colors)
        .y_label("Median length (cm), 95% CI")
        .y_limits(0., 40.)
        .labels(Labels::raw())
        .legend(LegendPolicy::Hidden);
    let page = Canvas::grid(1, 2)?
        .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
        .size_with_unit(183., 62., SizeUnit::Millimeter)?
        .column_track(0, TrackSize::weight(1.65)?)?
        .panel(0, 0, profiles)?
        .panel(0, 1, medians)?
        .render()?;
    paper::publish(&page, &directory, "juvenile_growth", 2)
}
