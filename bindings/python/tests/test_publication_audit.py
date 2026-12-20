"""Independent publication width presets and frozen final-size preflight."""

import math
import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.elements import Path2D
from lichtung_plot.errors import DataError
from lichtung_plot.layout import Rect
from lichtung_plot.output import (
    PublicationFinding,
    PublicationReport,
    PublicationSpec,
)
from lichtung_plot.scales import SizeScale
from lichtung_plot.style import Stroke
from lichtung_plot.theme import TextTheme


def _text_style(pt: float, weight: str = "normal") -> TextTheme:
    return TextTheme(
        family="sans-serif",
        color=lp.Color(0, 0, 0),
        font_size=pt * (4.0 / 3.0),
        weight=weight,
        line_height=1.2,
    )


def test_publication_spec_presets_and_validation() -> None:
    n1 = PublicationSpec.nature(1)
    n2 = PublicationSpec.nature(2)
    assert (n1.venue, n1.columns, n1.width_mm, n1.max_height_mm) == ("nature", 1, 89.0, 170.0)
    assert (n2.venue, n2.columns, n2.width_mm) == ("nature", 2, 183.0)
    assert n1 == PublicationSpec.nature(1) and hash(n1) == hash(PublicationSpec.nature(1))
    assert n1 != n2

    assert (PublicationSpec.science(1).width_mm, PublicationSpec.science(2).width_mm, PublicationSpec.science(3).width_mm) == (57.0, 121.0, 184.0)
    assert PublicationSpec.science(1).max_height_mm is None

    c1 = PublicationSpec.chi(1)
    c2 = PublicationSpec.chi(2)
    assert (c1.venue, c1.columns, c1.width_in, c1.width_mm, c1.max_height_mm) == ("chi", 1, 3.42, 86.868, None)
    assert (c2.width_in, c2.width_mm) == (7.0, 177.8)

    custom = PublicationSpec.custom(105.0)
    assert (custom.venue, custom.columns, custom.width_mm, custom.max_height_mm) == ("custom", None, 105.0, None)

    for bad in (0, -1, 3, 300):
        with pytest.raises(DataError):
            PublicationSpec.nature(bad)
    for bad in (0, -1, 4):
        with pytest.raises(DataError):
            PublicationSpec.science(bad)
    for bad in (0, -1, 3):
        with pytest.raises(DataError):
            PublicationSpec.chi(bad)
    for bad_w in (0.0, -5.0, math.nan, math.inf, -math.inf):
        with pytest.raises(DataError):
            PublicationSpec.custom(bad_w)
    for bad_type in (True, 1.5, "1"):
        with pytest.raises(TypeError):
            PublicationSpec.nature(bad_type)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        PublicationSpec.custom(True)  # type: ignore[arg-type]
    with pytest.raises(AttributeError):
        n1.width_mm = 90.0  # type: ignore[misc]


def test_frozen_publication_report_nature_science_chi_and_no_evidence() -> None:
    nature = PublicationSpec.nature(1)

    # Blank figure at exact Nature width distinguishes no evidence from passing checks.
    blank = lp.Drawing().theme(lp.Theme.science()).size(nature.width_mm, 60.0, unit="mm").render()
    blank_report = blank.publication_report(nature)
    assert isinstance(blank_report, PublicationReport)
    assert blank_report.spec == nature
    assert (blank_report.final_width_mm, blank_report.final_height_mm, blank_report.scale) == (89.0, 60.0, 1.0)
    assert blank_report.min_text_pt is None and blank_report.max_text_pt is None
    assert blank_report.text_run_count == 0
    assert blank_report.min_stroke_pt is None and blank_report.stroke_count == 0
    assert blank_report.min_marker_pt is None and blank_report.marker_count == 0
    assert blank_report.min_raster_dpi is None and blank_report.raster_image_count == 0
    assert blank_report.font_count == 0 and blank_report.findings == ()
    assert not blank_report.has_warnings and not blank_report.has_limitations
    with pytest.raises(AttributeError):
        blank_report.scale = 2.0  # type: ignore[misc]

    # Nature clean: 6 pt ordinary text, 8 pt bold lowercase panel tag exception, 0.5 pt stroke, 60 mm height.
    line = (
        lp.Element.path(Path2D([(20.0, 120.0), (160.0, 120.0)], closed=False))
        .transform("figure_px")
        .fill(False)
        .stroke(Stroke(lp.Color(0, 0, 0), 0.5 * (4.0 / 3.0)))
    )
    clean_nature = (
        lp.Drawing()
        .size(nature.width_mm, 60.0, unit="mm")
        .add(lp.Element.text(lp.Text("body", style=_text_style(6.0))).at((120.0, 80.0), transform="figure_px"))
        .panel_tag(lp.Text("a", style=_text_style(8.0, "bold")))
        .add(line)
        .render()
    )
    rep = clean_nature.publication_report(nature)
    assert rep.panel_tag_count == 1
    assert rep.panel_tag_min_pt == pytest.approx(8.0, abs=0.05)
    assert rep.ordinary_text_min_pt == pytest.approx(6.0, abs=0.05)
    assert rep.min_stroke_pt == pytest.approx(0.5, abs=0.05)
    assert rep.font_count >= 1
    assert rep.embeddable_font_count + rep.non_embeddable_font_count == rep.font_count
    assert not rep.has_warnings

    # Science audit on scatter with small markers + low-DPI raster + nested half-scale composition.
    science = PublicationSpec.science(2)
    scatter = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 3.0, 2.0])
        .size(science.width_mm, 80.0, unit="mm")
        .point_size([1.0, 1.0, 1.0], SizeScale.radius(2.0, 2.0))
        .point_size_legend(False)
        .panel_tag(lp.Text("a", style=_text_style(8.0, "normal")))
        .render()
    )
    png_bytes = lp.Drawing().size(100, 100).encode("png", scale=1.0)
    raster = ImageAsset.from_png_bytes(png_bytes)
    composed = scatter.compose([Placement(raster, box=Rect(10.0, 10.0, 96.0, 96.0), fit="fill")]).output()
    sci_rep = composed.publication_report(science)
    assert sci_rep.min_marker_pt == pytest.approx(3.0, abs=0.05)
    assert sci_rep.min_raster_dpi == pytest.approx(100.0, abs=1.0)
    assert sci_rep.has_warnings
    checks = {f.check for f in sci_rep.findings if f.severity == "warning"}
    assert {"panel_tag", "marker_size", "raster_resolution"}.issubset(checks)
    assert all(isinstance(f, PublicationFinding) for f in sci_rep.findings)

    # CHI applies no mandatory figure font/stroke/marker/raster thresholds.
    chi_rep = composed.publication_report(PublicationSpec.chi(1))
    assert chi_rep.min_text_pt is not None
    assert chi_rep.min_raster_dpi is not None
    assert not chi_rep.has_warnings

    # Nested half-size transform scales markers down and raises raster effective DPI.
    parent = lp.Drawing().size(science.width_mm, 80.0, unit="mm").render()
    nested = parent.compose([
        Placement(composed, box=Rect(5.0, 5.0, composed.width * 0.5, composed.height * 0.5), fit="fill")
    ]).output()
    nested_rep = nested.publication_report(science)
    assert nested_rep.min_marker_pt == pytest.approx(1.5, abs=0.05)
    assert nested_rep.min_raster_dpi == pytest.approx(200.0, abs=2.0)
