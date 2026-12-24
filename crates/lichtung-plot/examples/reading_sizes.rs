//! Check lettering at the intended size and after a proportional reduction.

// ANCHOR: example
#[path = "support/output.rs"]
mod output;

use lichtung_plot::{
    layout::SizeUnit, output::PublicationSpec, theme::ReadingContext, NumericValues, Plot, Theme,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = output::directory()?;
    let single = PublicationSpec::nature(1)?;
    let double = PublicationSpec::nature(2)?;
    let measurements = Plot::scatter(
        NumericValues::new(
            "Concentration (mg/L)",
            [0.3, 0.6, 1., 1.3, 1.6, 2., 2.3, 2.5],
        ),
        NumericValues::new(
            "Absorbance",
            [0.17, 0.25, 0.44, 0.49, 0.66, 0.74, 0.9, 0.95],
        ),
    )
    .theme(Theme::nature().for_reading(ReadingContext::Paper)?)
    .hide_point_outline()
    .x_limits(0., 2.8)
    .y_limits(0., 1.1);

    for (spec, height, name) in [
        (single, 57., "single-column"),
        (double, 88., "double-column"),
    ] {
        let page = measurements
            .clone()
            .size_with_unit(spec.width_mm(), height, SizeUnit::Millimeter)?
            .svg(directory.join(format!("{name}.svg")))?;
        let report = page.publication_report(spec)?;
        if let (Some(dpi), Some(w), Some(h)) = (
            spec.get_dpi(),
            report.sample_width_px(),
            report.sample_height_px(),
        ) {
            println!(
                "{name}: {} check at {dpi} DPI sampled {w} × {h} pixels",
                spec.preset().as_str()
            );
        }
        if let Some(size) = report.min_text_pt() {
            println!("{name}: smallest lettering at full width is {size:.2} pt");
        }
        for issue in report.findings() {
            println!("{}", issue.message());
        }
        if spec == double {
            let reduced = page.publication_report(single)?;
            if let Some(size) = reduced.min_text_pt() {
                println!("Double-column page reduced to 89 mm: {size:.2} pt");
            }
        }
    }
    Ok(())
}
// ANCHOR_END: example
