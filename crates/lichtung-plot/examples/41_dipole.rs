#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use std::f64::consts::PI;

use lichtung_plot::{
    coordinates::{Aspect, TickGeneration},
    formatting::Labels,
    guides::LegendPolicy,
    layout::SizeUnit,
    plots::LinePathStyle,
    scales::QualitativePalette,
    style::OpaqueColor,
    theme::ReadingContext,
    CategoryValues, NumericValues, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut x = Vec::new();
    let mut z = Vec::new();
    let mut lines = Vec::new();
    let mut shells = Vec::new();
    // Meridian section of an ideal dipole outside a unit sphere:
    // r = L sin²(theta), where theta is colatitude.
    let (sin, cos) = 36_f64.to_radians().sin_cos();
    for l in 2..=10 {
        let radius = f64::from(l);
        let start = radius.sqrt().recip().asin();
        for side in [-1., 1.] {
            for i in 0..=160 {
                let theta = start + (PI - 2. * start) * f64::from(i) / 160.;
                let r = radius * theta.sin().powi(2);
                let radial = side * r * theta.sin();
                let axial = r * theta.cos();
                x.push(radial * cos - axial * sin);
                z.push(radial * sin + axial * cos);
                lines.push(format!("{l}:{side}"));
                shells.push(l.to_string());
            }
        }
    }
    let colors = [
        "#FFBD46", "#FA932B", "#F76C35", "#EC4B42", "#C6325C", "#A02273", "#761A72", "#4D1461",
        "#210C40",
    ]
    .map(OpaqueColor::hex)
    .into_iter()
    .collect::<Result<Vec<_>>>()?;
    let page = Plot::line_path_grouped(
        NumericValues::new("x/R", x),
        NumericValues::new("z/R", z),
        CategoryValues::new("Field line", lines)?,
    )
    .hue(CategoryValues::new("L", shells)?)
    .style(LinePathStyle::Hue)
    .show_markers(false)
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .aspect(Aspect::Equal)
    .x_limits(-9.5, 9.5)
    .y_limits(-8., 8.)
    .x_tick_generation(TickGeneration::target(5)?)
    .y_tick_generation(TickGeneration::target(5)?)
    .legend(LegendPolicy::Hidden)
    .render()?;
    paper::publish(&page, &directory, "dipole", 1)
}
