//! Synthetic tidal velocities from a semidiurnal current and its overtide.

#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use std::f64::consts::TAU;

use lichtung_plot::{
    coordinates::{Aspect, TickGeneration},
    formatting::Labels,
    guides::{LegendPolicy, LegendPosition},
    layout::SizeUnit,
    plots::LinePathStyle,
    scales::QualitativePalette,
    style::OpaqueColor,
    theme::ReadingContext,
    CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut east = Vec::new();
    let mut north = Vec::new();
    let mut layers = Vec::new();
    for (depth, major, minor, tilt, overtide) in [
        ("2 m", 0.87, 0.38, 0.54_f64, 0.14),
        ("8 m", 0.69, 0.30, 0.32, 0.11),
        ("14 m", 0.51, 0.21, -0.08, 0.06),
        ("20 m", 0.33, 0.12, -0.41, 0.03),
    ] {
        for step in 0..=240 {
            let phase = TAU * f64::from(step % 240) / 240.;
            let u = major * phase.cos() + overtide * (2. * phase + 0.3).cos();
            let v = minor * phase.sin() + overtide * (2. * phase - 0.6).sin();
            east.push(u * tilt.cos() - v * tilt.sin());
            north.push(u * tilt.sin() + v * tilt.cos());
            layers.push(depth);
        }
    }
    let depth = CategoryValues::new("Depth", layers)?;
    let colors = ["#A9394A", "#DA802B", "#008780", "#363468"]
        .map(OpaqueColor::hex)
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    // A velocity loop must retain the time order, even when the current reverses.
    let page = Plot::line_path_grouped(
        NumericValues::new("Eastward velocity (m/s)", east),
        NumericValues::new("Northward velocity (m/s)", north),
        depth.clone(),
    )
    .hue(depth)
    .style(LinePathStyle::Hue)
    .show_markers(false)
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 78., SizeUnit::Millimeter)?
    .aspect(Aspect::Equal)
    .x_limits(-1., 1.)
    .y_limits(-0.85, 0.85)
    .x_tick_generation(TickGeneration::target(5)?)
    .y_tick_generation(TickGeneration::target(6)?)
    .legend(LegendPolicy::Visible(LegendPosition::InsideTopLeft))
    .render()?;
    paper::publish(&page, &directory, "tidal_currents", 1)
}
