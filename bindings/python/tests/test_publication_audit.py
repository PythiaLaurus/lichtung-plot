"""Independent publication width presets and frozen final-size preflight."""

import math
import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.layout import Rect
from lichtung_plot.output import (
    PublicationFinding,
    PublicationSpec,
)
from lichtung_plot.scales import SizeScale
from lichtung_plot.style import PathEffect, Stroke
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
    assert (n1.preset, n1.columns, n1.width_mm, n1.max_height_mm) == ("nature", 1, 89.0, 170.0)
    assert (n2.preset, n2.columns, n2.width_mm) == ("nature", 2, 183.0)
    assert n1 == PublicationSpec.nature(1) and hash(n1) == hash(PublicationSpec.nature(1))
    assert n1 != n2

    assert (PublicationSpec.science(1).width_mm, PublicationSpec.science(2).width_mm, PublicationSpec.science(3).width_mm) == (57.0, 121.0, 184.0)
    assert PublicationSpec.science(1).max_height_mm is None

    c1 = PublicationSpec.chi(1)
    c2 = PublicationSpec.chi(2)
    assert (c1.preset, c1.columns, c1.width_in, c1.width_mm, c1.max_height_mm) == ("chi", 1, 3.42, 86.868, None)
    assert (c2.width_in, c2.width_mm) == (7.0, 177.8)

    custom = PublicationSpec.custom(105.0)
    assert (custom.preset, custom.columns, custom.width_mm, custom.max_height_mm) == ("custom", None, 105.0, None)

    for bad in (0, -1, 3, 300):
        with pytest.raises(lp.DataError):
            PublicationSpec.nature(bad)
    for bad in (0, -1, 4):
        with pytest.raises(lp.DataError):
            PublicationSpec.science(bad)
    for bad in (0, -1, 3):
        with pytest.raises(lp.DataError):
            PublicationSpec.chi(bad)
    for bad_w in (0.0, -5.0, math.nan, math.inf, -math.inf):
        with pytest.raises(lp.DataError):
            PublicationSpec.custom(bad_w)
    for bad_type in (True, 1.5, "1"):
        with pytest.raises(TypeError):
            PublicationSpec.nature(bad_type)  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        PublicationSpec.custom(True)  # type: ignore[arg-type]
    with pytest.raises(AttributeError):
        n1.width_mm = 90.0  # type: ignore[misc]


def test_reuse_a_published_scatter_at_half_size_and_recheck_the_raster(tmp_path) -> None:
    science = PublicationSpec.science(2)
    scatter = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 3.0, 2.0])
        .size(science.width_mm, 80.0, unit="mm")
        .point_size([1.0, 1.0, 1.0], SizeScale.radius(2.0, 2.0))
        .point_size_legend(False)
        .x_limits(0, 4).y_limits(0, 4)
        .point_shape("circle")
        .primary_path_effects([
            # A clipped halo must not hide the three normal markers.
            PathEffect.stroke(Stroke(lp.Color(12, 30, 40), width=0.75), offset=(500, 0)),
            PathEffect.normal(),
        ])
        .panel_tag(lp.Text("a", style=_text_style(8.0, "normal")))
        .render()
    )
    png_bytes = lp.Drawing().size(100, 100).encode("png", scale=1.0)
    raster = ImageAsset.from_png_bytes(png_bytes)
    composed = scatter.compose([Placement(raster, box=Rect(10.0, 10.0, 96.0, 48.0), fit="fill")]).output
    sci_rep = composed.publication_report(science)
    assert sci_rep.marker_count == 3
    assert sci_rep.min_marker_pt == pytest.approx(3.0, abs=0.05)
    assert sci_rep.min_raster_dpi == pytest.approx(100.0, abs=1.0)
    # A 100 × 200 dpi placement contributes its lower resolution to both bounds.
    assert sci_rep.max_raster_dpi == pytest.approx(100.0, abs=1.0)
    assert sci_rep.has_warnings
    checks = {f.check for f in sci_rep.findings if f.severity == "warning"}
    assert {"panel_tag", "marker_size", "raster_resolution"}.issubset(checks)
    assert all(isinstance(f, PublicationFinding) for f in sci_rep.findings)

    # The same composition can be checked at another target width.
    chi_rep = composed.publication_report(PublicationSpec.chi(1))
    assert chi_rep.min_text_pt is not None
    assert chi_rep.min_raster_dpi is not None
    assert not chi_rep.has_warnings

    # Nested half-size transform scales markers down and raises raster effective DPI.
    parent = lp.Drawing().size(science.width_mm, 80.0, unit="mm").render()
    nested = parent.compose([
        Placement(composed, box=Rect(5.0, 5.0, composed.width * 0.5, composed.height * 0.5), fit="fill")
    ]).output
    nested_rep = nested.publication_report(science)
    assert nested_rep.min_marker_pt == pytest.approx(1.5, abs=0.05)
    assert nested_rep.min_raster_dpi == pytest.approx(200.0, abs=2.0)
    # The preflight must describe the actual page without rescaling its output.
    from xml.etree import ElementTree

    path = tmp_path / "panel.svg"
    nested.svg(path)
    page = ElementTree.parse(path).getroot()
    assert page.attrib["width"] == f"{nested_rep.spec.width_mm:g}mm"
    assert page.find(".//{*}image") is not None
    nested.pdf(tmp_path / "panel.pdf", text="embedded")
    assert (tmp_path / "panel.pdf").read_bytes().startswith(b"%PDF-")
