#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use lichtung_plot::{
    coordinates::TickGeneration, formatting::Labels, guides::LegendPolicy, layout::SizeUnit,
    scales::QualitativePalette, style::OpaqueColor, theme::ReadingContext, CategoryValues,
    NumericValues, Plot, Result, Theme,
};

// Boltzmann density proportional to exp(−U) in reduced units.
// Sample fixed quantiles of the quartic potential at each stiffness.
fn displacements(stiffness: f64) -> Vec<f64> {
    let mut total = 0.;
    let mut cdf = Vec::new();
    for step in -3400..=3400 {
        let x = f64::from(step) / 1000.;
        let potential = x.powi(4) + stiffness * x * x;
        total += (-potential).exp();
        cdf.push((total, x));
    }
    (0..384)
        .map(|i| {
            let p = total * (f64::from(i) + 0.5) / 384.;
            cdf[cdf.partition_point(|&(sum, _)| sum < p)].1
        })
        .collect()
}

fn main() -> Result<()> {
    let directory = output::directory()?;
    let mut values = Vec::new();
    let mut groups = Vec::new();
    for stiffness in [-4, -3, -2, -1, 0, 1, 2] {
        for x in displacements(f64::from(stiffness)) {
            groups.push(stiffness.to_string());
            values.push(x);
        }
    }
    let colors = [
        "#34175A", "#643479", "#9A437D", "#CD5274", "#E67B58", "#EEA046", "#F1C84F",
    ]
    .map(OpaqueColor::hex)
    .into_iter()
    .collect::<Result<Vec<_>>>()?;
    let page = Plot::violin(
        CategoryValues::new("Quadratic coefficient", groups)?,
        NumericValues::new("Reduced displacement", values),
    )
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .y_tick_generation(TickGeneration::target(5)?)
    .legend(LegendPolicy::Hidden)
    .render()?;
    paper::publish(&page, &directory, "double_well", 1)
}
