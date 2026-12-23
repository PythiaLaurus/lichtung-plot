//! Monthly counts of four phytoplankton groups in a synthetic spring bloom.

#[path = "support/output.rs"]
mod output;
#[path = "support/paper.rs"]
mod paper;

use lichtung_plot::{
    coordinates::{CategoryLabelSelection, TickGeneration},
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
    let mut months = Vec::new();
    let mut taxa = Vec::new();
    let mut counts = Vec::new();
    for (month, sample) in [
        ("Jan", [6., 3., 2., 1.]),
        ("Feb", [10., 4., 3., 2.]),
        ("Mar", [32., 6., 5., 4.]),
        ("Apr", [64., 9., 7., 3.]),
        ("May", [47., 19., 13., 5.]),
        ("Jun", [25., 24., 20., 6.]),
        ("Jul", [11., 20., 24., 7.]),
        ("Aug", [6., 11., 23., 5.]),
        ("Sep", [13., 10., 14., 6.]),
        ("Oct", [26., 8., 7., 3.]),
        ("Nov", [16., 6., 3., 2.]),
        ("Dec", [8., 3., 2., 2.]),
    ] {
        for (taxon, count) in ["Diatoms", "Dinoflagellates", "Cyanobacteria", "Other"]
            .into_iter()
            .zip(sample)
        {
            months.push(month);
            taxa.push(taxon);
            counts.push(count);
        }
    }
    let colors = ["#284674", "#008780", "#E29939", "#AF425A"]
        .map(OpaqueColor::hex)
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let page = Plot::stacked_bar(
        CategoryValues::new("Month", months)?,
        NumericValues::new("Abundance (10³ cells/L)", counts),
        CategoryValues::new("Taxon", taxa)?,
    )
    .categorical_color_scale(QualitativePalette::extendable(colors)?)
    .labels(Labels::raw())
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .size_with_unit(89., 78., SizeUnit::Millimeter)?
    .x_category_labels(CategoryLabelSelection::every(2)?)
    .y_limits(0., 100.)
    .y_tick_generation(TickGeneration::target(6)?)
    .legend(LegendPolicy::Visible(LegendPosition::InsideTopRight))
    .render()?;
    paper::publish(&page, &directory, "plankton_bloom", 1)
}
