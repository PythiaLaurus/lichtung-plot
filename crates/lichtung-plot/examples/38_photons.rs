#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;
#[path = "support/synthetic.rs"]
mod synthetic;

use lichtung_plot::{
    coordinates::TickGeneration,
    formatting::Labels,
    guides::LegendPolicy,
    layout::SizeUnit,
    scales::{AlphaEncoding, QualitativePalette},
    stats::{Bandwidth, Kernel},
    style::OpaqueColor,
    theme::ReadingContext,
    units::Equivalency,
    Canvas, CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut wavelength = Vec::new();
    let mut channels = Vec::new();
    for (channel, center, offset) in [("Blue", 460., 0), ("Green", 535., 200), ("Red", 640., 400)] {
        for i in 0..160 {
            wavelength.push(center + 19. * synthetic::normal(i + offset));
            channels.push(channel);
        }
    }
    // Estimate in wavelength once per view. The frequency view transforms
    // both the original grid and the probability density at every node.
    let spectrum = Plot::density(NumericValues::new("Wavelength", wavelength).unit("nm")?)
        .hue(CategoryValues::new("Band", channels)?)
        .kernel(Kernel::Epanechnikov)
        .fill_alpha(AlphaEncoding::fixed(0.57)?)?
        .bandwidth(Bandwidth::Absolute(16.))
        .labels(Labels::raw())
        .categorical_color_scale(QualitativePalette::extendable([
            OpaqueColor::hex("#243F97")?,
            OpaqueColor::hex("#15AD72")?,
            OpaqueColor::hex("#D72F47")?,
        ])?)
        .x_tick_generation(TickGeneration::target(6)?)
        .y_tick_generation(TickGeneration::target(3)?)
        .legend(LegendPolicy::Hidden);
    let frequency = spectrum
        .clone()
        .x_target_unit_with("THz", Equivalency::spectral())?
        .x_label("Frequency (THz)")
        .y_label("Density (1/THz)");
    let page = Canvas::grid(2, 1)?
        .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
        .size_with_unit(89., 72., SizeUnit::Millimeter)?
        .panel(
            0,
            0,
            spectrum
                .x_label("Wavelength (nm)")
                .y_label("Density (1/nm)"),
        )?
        .panel(1, 0, frequency)?
        .render()?;
    paper::publish(&page, &directory, "photons", 1)
}
