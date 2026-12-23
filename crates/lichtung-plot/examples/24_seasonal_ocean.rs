//! Read a seasonal temperature field as a depth section, a time series and a profile.

#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use std::f64::consts::TAU;

use lichtung_plot::{
    coordinates::{CategoryLabelSelection, TickGeneration},
    formatting::Labels,
    guides::{LegendPolicy, LegendPosition},
    kind,
    layout::SizeUnit,
    layout::TrackSize,
    plots::LinePathStyle,
    scales::{
        ColorDomain, ColorSpace, ContinuousColorScale, QualitativePalette, SequentialGradient,
    },
    style::OpaqueColor,
    theme::ReadingContext,
    Canvas, CategoryValues, NumericValues, Plot, Result, Text, Theme,
};

// A synthetic 360-day year. A warm layer deepens in late summer, with
// shorter oscillations in its depth. All three views sample this function.
fn temperature(day: f64, depth: f64) -> f64 {
    let phase = TAU * (day - 210.0) / 360.0;
    let summer = (0.5 + 0.5 * phase.cos()).powf(1.8);
    let mixing = 22.0 + 14.0 * phase.sin() + 2.4 * (5.0 * phase).sin() + 1.8 * (11.0 * phase).sin();
    let surface = 13.0 * summer / (1.0 + ((depth - mixing) / 4.8).exp());
    let deep = 3.2 * (phase - 0.018 * depth).cos() * (-depth / 50.0).exp();
    9.5 - 0.038 * depth + deep + surface
}

fn section() -> Result<Plot<kind::Heatmap>> {
    let mut days = Vec::new();
    let mut depths = Vec::new();
    let mut water = Vec::new();
    for depth in (1..60).step_by(2) {
        for day in (0..=360).step_by(6) {
            days.push(day.to_string());
            depths.push(depth.to_string());
            water.push(temperature(f64::from(day), f64::from(depth)));
        }
    }
    let colors = [
        "#182D57", "#1B6A9E", "#0F9796", "#74D0BB", "#F2E6A0", "#F39B50", "#C4443A",
    ]
    .map(OpaqueColor::hex)
    .into_iter()
    .collect::<Result<Vec<_>>>()?;
    let gradient = SequentialGradient::blend(colors, ColorSpace::Oklab)?;
    Ok(Plot::heatmap(
        CategoryValues::new("Time (d)", days)?,
        CategoryValues::new("Depth (m)", depths)?,
        NumericValues::new("°C", water),
    )
    .continuous_color_scale(ContinuousColorScale::sequential(
        Some(gradient),
        Some(ColorDomain::exact(5., 26.)?),
    )?)
    .x_category_labels(CategoryLabelSelection::every(10)?.offset(5)?)
    .y_category_labels(CategoryLabelSelection::every(5)?.offset(2)?)
    .labels(Labels::raw()))
}

fn records() -> Result<Plot<kind::Line>> {
    let mut days = Vec::new();
    let mut water = Vec::new();
    let mut sensors = Vec::new();
    for depth in [0, 20, 50] {
        for day in 0..=360 {
            days.push(f64::from(day));
            water.push(temperature(f64::from(day), f64::from(depth)));
            sensors.push(format!("{depth} m"));
        }
    }
    Ok(Plot::line(
        NumericValues::new("Time (d)", days),
        NumericValues::new("Temperature (°C)", water),
    )
    .hue(CategoryValues::new("Depth", sensors)?)
    .show_markers(false)
    .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
    .x_limits(0., 360.)
    .x_ticks(
        (0..=360)
            .step_by(60)
            .map(|d| (f64::from(d), Text::new(d.to_string())))
            .collect(),
    )
    .y_limits(4., 27.)
    .y_tick_generation(TickGeneration::target(5)?)
    .labels(Labels::raw()))
}

fn profiles() -> Result<Plot<kind::LinePath>> {
    let mut water = Vec::new();
    let mut depths = Vec::new();
    let mut days = Vec::new();
    for day in [120, 210, 270] {
        for depth in 0..=60 {
            water.push(temperature(f64::from(day), f64::from(depth)));
            depths.push(f64::from(depth));
            days.push(day.to_string());
        }
    }
    let days = CategoryValues::new("Day", days)?;
    // Preserve the sampling order down each profile even when x doubles back.
    Ok(Plot::line_path_grouped(
        NumericValues::new("Temperature (°C)", water),
        NumericValues::new("Depth (m)", depths),
        days.clone(),
    )
    .hue(days)
    .categorical_color_scale(QualitativePalette::extendable([
        OpaqueColor::hex("#4D3677")?,
        OpaqueColor::hex("#C46824")?,
        OpaqueColor::hex("#14734A")?,
    ])?)
    .style(LinePathStyle::Hue)
    .show_markers(false)
    .legend(LegendPolicy::Visible(LegendPosition::OutsideRight))
    .y_reversed(true)
    .y_limits(0., 60.)
    .x_limits(4., 27.)
    .x_tick_generation(TickGeneration::target(5)?)
    .labels(Labels::raw()))
}

fn theme() -> Result<Theme> {
    let base = Theme::nature().for_reading(ReadingContext::Paper)?;
    let colors = ["#C26225", "#007977", "#293D79"]
        .map(OpaqueColor::hex)
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    base.customize()
        .color_scales(
            base.color_scales()
                .clone()
                .qualitative(QualitativePalette::extendable(colors)?)?,
        )
        .build()
}

fn main() -> Result<()> {
    let directory = output::directory()?;
    let theme = theme()?;
    let page = Canvas::grid(2, 2)?
        .theme(theme)
        .size_with_unit(183., 108., SizeUnit::Millimeter)?
        .column_track(0, TrackSize::weight(1.22)?)?
        .row_track(0, TrackSize::weight(1.1)?)?
        .panel_span(0, 0, 1, 2, section()?)?
        .panel(1, 0, records()?)?
        .panel(1, 1, profiles()?)?
        .render()?;
    paper::publish(&page, &directory, "seasonal_ocean", 2)?;
    Ok(())
}
