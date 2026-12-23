use std::path::Path;

use lichtung_plot::{output::PublicationSpec, Output, Result};

pub fn publish(page: &Output, directory: &Path, name: &str, columns: u8) -> Result<()> {
    page.svg(directory.join(format!("{name}.svg")))?;
    let report = page.publication_report(PublicationSpec::nature(columns)?)?;
    println!(
        "{name}: text {:?}–{:?} pt, strokes {:?}–{:?} pt; warnings: {}",
        report.min_text_pt(),
        report.max_text_pt(),
        report.min_stroke_pt(),
        report.max_stroke_pt(),
        report.has_warnings()
    );
    for issue in report.findings() {
        println!("{:?}: {}", issue.severity(), issue.message());
    }
    Ok(())
}
