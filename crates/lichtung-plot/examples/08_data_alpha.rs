//! Compare opacity for individual observations and for entire series.

// ANCHOR: example
#[path = "support/output.rs"]
mod output;

use lichtung_plot::{
    coordinates::{TickGeneration, TickRequirement, TickSpace},
    guides::{LegendPolicy, LegendPosition},
    scales::{AlphaEncoding, AlphaValues},
    Canvas, CategoryValues, NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let directory = output::directory()?;
    let points = Plot::scatter(
        NumericValues::new("time", [0.0, 1.0, 2.0, 3.0, 4.0]),
        NumericValues::new("response", [0.0, 0.8, 0.4, 1.3, 1.0]),
    )
    .point_alpha(AlphaEncoding::observations(AlphaValues::linear(
        NumericValues::new("confidence", [0.0, 0.25, 0.5, 0.75, 1.0]),
        (0.0, 1.0),
        (0.0, 1.0),
    )?))?
    .legend(LegendPolicy::Visible(LegendPosition::OutsideBottomLeft))
    .title("Original observation alpha");
    let paths = Plot::line(
        NumericValues::new("time", [0.0, 1.0, 2.0, 0.0, 1.0, 2.0]),
        NumericValues::new("response", [0.0, 0.8, 0.4, 0.5, 0.2, 1.0]),
    )
    .hue(CategoryValues::new(
        "series",
        [
            "control", "control", "control", "treated", "treated", "treated",
        ],
    )?)
    .line_alpha(AlphaEncoding::keyed(
        [CategoryValues::new("series", ["control", "treated"])?],
        AlphaValues::categorical(
            CategoryValues::new("reliability", ["limited", "strong"])?,
            |value| {
                if value == "limited" {
                    96.0 / 255.0
                } else {
                    230.0 / 255.0
                }
            },
        )?,
    )?)?
    .legend(LegendPolicy::Visible(LegendPosition::OutsideBottomLeft))
    .x_tick_generation(TickGeneration::interval(
        0.25,
        0.0,
        TickSpace::Data,
        TickRequirement::Fixed,
    )?)
    .title("Explicit series alpha");
    let destination = directory.join("data_alpha");
    let output = Canvas::grid(1, 2)?
        .panel(0, 0, points)?
        .panel(0, 1, paths)?
        .size(1080, 600)
        .svg_preserve_text(&destination)?
        .svg(destination.with_file_name("data_alpha_outlined"))?
        .png(destination.with_file_name("data_alpha_raster"))?;
    println!(
        "data_alpha: {}×{} CSS pixels",
        output.width(),
        output.height()
    );
    Ok(())
}
// ANCHOR_END: example
