#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use std::f64::consts::PI;

use lichtung_plot::{
    coordinates::{Aspect, TickGeneration},
    formatting::Labels,
    layout::SizeUnit,
    scales::{ColorDomain, ColorSpace, ContinuousColorScale, SequentialGradient},
    style::OpaqueColor,
    theme::ReadingContext,
    NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut ranks = Vec::new();
    let angle = PI * (3. - 5_f64.sqrt());
    for index in 1..=600 {
        let rank = f64::from(index);
        let radius = rank.sqrt();
        xs.push(radius * (rank * angle).cos());
        ys.push(radius * (rank * angle).sin());
        ranks.push(rank);
    }
    let colors = [
        "#FFD23E", "#FF9510", "#FA5931", "#D22A60", "#8D227E", "#3B2072",
    ]
    .map(OpaqueColor::hex)
    .into_iter()
    .collect::<Result<Vec<_>>>()?;
    let scale = SequentialGradient::blend(colors, ColorSpace::Oklab)?;
    let rank = NumericValues::new("Rank", ranks);
    let page = Plot::scatter(
        NumericValues::new("x (mm)", xs),
        NumericValues::new("y (mm)", ys),
    )
    .point_color(rank)
    .continuous_color_scale(
        ContinuousColorScale::sequential(Some(scale), Some(ColorDomain::exact(0., 600.)?))?
            .tick_count(4)?,
    )
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .aspect(Aspect::Equal)
    .x_limits(-26., 26.)
    .y_limits(-26., 26.)
    .x_tick_generation(TickGeneration::target(5)?)
    .y_tick_generation(TickGeneration::target(5)?)
    .render()?;
    paper::publish(&page, &directory, "phyllotaxis", 1)
}
