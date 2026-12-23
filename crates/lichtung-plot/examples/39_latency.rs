#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;
#[path = "support/synthetic.rs"]
mod synthetic;

use lichtung_plot::{
    coordinates::TickGeneration,
    formatting::Labels,
    layout::SizeUnit,
    plots::{HistogramComposite, HistogramInput, HistogramKde},
    stats::{HistogramBins, HistogramStat},
    theme::ReadingContext,
    NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut delays = Vec::new();
    for (shift, median, n, start) in [(180., 91., 176, 0), (310., 118., 76, 240)] {
        for i in 0..n {
            delays.push(shift + median * (0.37 * synthetic::normal(i + start)).exp());
        }
    }
    let page = Plot::histogram(HistogramInput::samples(
        NumericValues::new("Latency", delays).unit("ms")?,
    ))
    .bins(HistogramBins::Count(26))
    .stat(HistogramStat::Density)
    .composite(HistogramComposite::KdeAndRug(HistogramKde::Internal))
    .labels(Labels::raw())
    .x_target_unit("s")?
    .x_label("Latency (s)")
    .y_label("Density (1/s)")
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .x_tick_generation(TickGeneration::target(5)?)
    .y_tick_generation(TickGeneration::target(5)?)
    .render()?;
    paper::publish(&page, &directory, "latency", 1)
}
