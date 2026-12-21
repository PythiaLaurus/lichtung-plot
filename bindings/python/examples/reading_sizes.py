"""Compare the same synthetic calibration data at different physical sizes."""
from pathlib import Path
import sys

import lichtung_plot as lp
from lichtung_plot.output import PublicationSpec


def calibration(theme: lp.Theme, width_mm: float, height_mm: float) -> lp.Output:
    return (
        lp.scatter(
            x=[0.3, 0.6, 1.0, 1.3, 1.6, 2.0, 2.3, 2.5],
            y=[0.17, 0.25, 0.44, 0.49, 0.66, 0.74, 0.9, 0.95],
        )
        .hide_point_outline()
        .x_label("Concentration (mg/L)")
        .y_label("Absorbance")
        .x_limits(0, 2.8)
        .y_limits(0, 1.1)
        .alt_text("Absorbance rises from 0.17 to 0.95 as concentration increases.")
        .theme(theme)
        .size(width_mm, height_mm, unit="mm")
        .render()
    )


def save(output: lp.Output, directory: Path, name: str) -> None:
    (directory / f"{name}.svg").write_bytes(output.encode("svg"))
    (directory / f"{name}.pdf").write_bytes(output.encode("pdf", text="embedded"))


def main(directory: Path) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    # Lay out each figure at its intended width. Reusing the wide page at
    # single-column width would shrink its text and data symbols together.
    single = PublicationSpec.nature(1)
    double = PublicationSpec.nature(2)
    paper = lp.Theme.nature().for_reading("paper")
    narrow = calibration(paper, single.width_mm, 57.0)
    wide = calibration(paper, double.width_mm, 88.0)
    save(narrow, directory, "single-column")
    save(wide, directory, "double-column")
    for label, page, spec in [
        ("Single column", narrow, single),
        ("Double column", wide, double),
        ("Double reduced to single", wide, single),
    ]:
        report = page.publication_report(spec)
        print(f"{label}: {spec.preset} check at {spec.dpi} DPI sampled {report.sample_width_px} × {report.sample_height_px} pixels")
        if report.min_text_pt is not None:
            print(f"{label}: smallest lettering is {report.min_text_pt:.2f} pt")
        for issue in report.findings:
            print(f"  {issue.severity}: {issue.message}")

    # Four CSS pixels of radius give a 6 pt diameter at print size.
    science = PublicationSpec.science(1)
    base = lp.Theme.science().for_reading("paper")
    points = base.marks.points
    large_points = points.copy_with(radii=points.radii.copy_with(scatter=4))
    theme = base.copy_with(marks=base.marks.copy_with(points=large_points))
    column = calibration(theme, science.width_mm, 46.0)
    save(column, directory, "science-column")
    print("Science marker diameter (pt):", column.publication_report(science).min_marker_pt)

    # Change the reading distance independently of the color palette.
    for context, width, height in [
        ("screen", 184.0, 115.0),
        ("presentation", 295.0, 166.0),
        ("poster", 420.0, 280.0),
    ]:
        theme = lp.Theme.chi().for_reading(context)
        save(calibration(theme, width, height), directory, context)


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path.cwd())
