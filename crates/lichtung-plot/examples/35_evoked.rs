#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use lichtung_plot::{
    coordinates::TickGeneration,
    data::Bounds,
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
    let mut times = Vec::new();
    let mut potentials = Vec::new();
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    let mut stimuli = Vec::new();
    for (level, gain, lag) in [("40", 0.27, 14.), ("60", 0.63, 6.), ("80", 1., 0.)] {
        for step in -25..=100 {
            let time = f64::from(step) * 2.;
            let t = time - lag;
            let peak = |mean: f64, width: f64| (-0.5 * ((t - mean) / width).powi(2)).exp();
            let evoked =
                gain * (5.6 * peak(36., 12.) - 9.2 * peak(79., 18.) + 3.5 * peak(135., 21.));
            let voltage = evoked
                + 0.26 * (0.22 * t).cos()
                + 0.1 * (0.54 * t + gain).sin()
                + 0.14 * (0.33 * t + lag).cos();
            // Prescribed standard deviation of the synthetic response at this time.
            let spread = 0.52 + 1.05 * gain * peak(80., 43.);
            times.push(time);
            potentials.push(voltage);
            lower.push(voltage - spread);
            upper.push(voltage + spread);
            stimuli.push(level);
        }
    }
    let colors = ["#11857C", "#E0701C", "#55318B"]
        .map(OpaqueColor::hex)
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let page = Plot::line(
        NumericValues::new("Time (ms)", times),
        NumericValues::new("Potential (µV)", potentials),
    )
    .hue(CategoryValues::new("Level (dB)", stimuli)?)
    .band(Bounds::new(
        NumericValues::new("Mean - SD", lower),
        NumericValues::new("Mean + SD", upper),
    ))
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .show_markers(false)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .x_limits(-55., 205.)
    .x_tick_generation(TickGeneration::target(6)?)
    .y_limits(-11., 8.)
    .y_tick_generation(TickGeneration::target(5)?)
    .legend(LegendPolicy::Visible(LegendPosition::OutsideRightTop))
    .render()?;
    paper::publish(&page, &directory, "evoked", 1)
}
