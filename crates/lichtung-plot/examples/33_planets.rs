#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;
#[path = "support/synthetic.rs"]
mod synthetic;

use lichtung_plot::{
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
    let mut mass = Vec::new();
    let mut radius = Vec::new();
    let mut period = Vec::new();
    let mut classes = Vec::new();
    // Synthetic masses and radii in Earth units; orbital periods in days.
    for (class, m, r, p, start) in [
        ("Rocky", 1., 1., 8., 0),
        ("Ice", 16., 3.8, 40., 100),
        ("Gas", 220., 11., 85., 200),
    ] {
        for i in 0..40 {
            let z = synthetic::normal(i + start);
            let w = synthetic::normal(37 * i + start + 741);
            mass.push(m * (0.69 * z).exp());
            radius.push(r * (0.16 * z + 0.1 * w).exp());
            period.push(p * (0.18 * z + 1.3 * synthetic::normal(17 * i + 7 * start + 43)).exp());
            classes.push(class);
        }
    }
    let colors = ["#D6671D", "#007971", "#38215D"]
        .map(OpaqueColor::hex)
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let page = Plot::matrix(vec![
        NumericValues::new(
            "log(M/M⊕)",
            mass.into_iter().map(f64::log10).collect::<Vec<_>>(),
        ),
        NumericValues::new(
            "log(R/R⊕)",
            radius.into_iter().map(f64::log10).collect::<Vec<_>>(),
        ),
        NumericValues::new(
            "log(P/d)",
            period.into_iter().map(f64::log10).collect::<Vec<_>>(),
        ),
    ])
    .hue(CategoryValues::new("Type", classes)?)
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 72., SizeUnit::Millimeter)?
    .legend(LegendPolicy::Visible(LegendPosition::OutsideRightTop))
    .render()?;
    paper::publish(&page, &directory, "planets", 1)
}
