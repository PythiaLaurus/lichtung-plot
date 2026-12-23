#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use std::f64::consts::TAU;

use lichtung_plot::{
    coordinates::CategoryLabelSelection,
    formatting::Labels,
    layout::SizeUnit,
    scales::{ColorDomain, ColorStop, ContinuousColorScale, DivergingGradient},
    style::OpaqueColor,
    theme::ReadingContext,
    CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut amplitude = Vec::new();
    // Sample two in-phase circular wave fronts on a 1 mm lattice.
    for y in (-19..=19).rev() {
        for x in -22..=22 {
            let wave = |center| (TAU * f64::from(x - center).hypot(f64::from(y)) / 16.).cos();
            xs.push(x.to_string());
            ys.push(y.to_string());
            amplitude.push(0.5 * (wave(-10) + wave(10)));
        }
    }
    let scale = DivergingGradient::new([
        ColorStop::new(0., OpaqueColor::hex("#1B276A")?)?,
        ColorStop::new(0.25, OpaqueColor::hex("#2889C0")?)?,
        ColorStop::new(0.5, OpaqueColor::hex("#FAF6EB")?)?,
        ColorStop::new(0.75, OpaqueColor::hex("#FB8553")?)?,
        ColorStop::new(1., OpaqueColor::hex("#AA1543")?)?,
    ])?;
    let page = Plot::heatmap(
        CategoryValues::new("x (mm)", xs)?,
        CategoryValues::new("y (mm)", ys)?,
        NumericValues::new("A/A₀", amplitude),
    )
    .continuous_color_scale(ContinuousColorScale::diverging(
        0.,
        Some(scale),
        Some(ColorDomain::exact(-1., 1.)?),
    )?)
    .x_category_labels(CategoryLabelSelection::every(9)?.offset(4)?)
    .y_category_labels(CategoryLabelSelection::every(8)?.offset(3)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .render()?;
    paper::publish(&page, &directory, "interference", 1)
}
