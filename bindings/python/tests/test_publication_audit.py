"""Independent publication width presets and frozen final-size preflight."""

import math
import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset, Placement
from lichtung_plot.errors import CancelledError, DiagnosticKind
from lichtung_plot.layout import PanelPath, Rect
from lichtung_plot.operation import CancelToken
from lichtung_plot.output import (
    PublicationCoverage,
    PublicationFinding,
    PublicationSite,
    PublicationSpec,
)
from lichtung_plot.scales import SizeScale
from lichtung_plot.style import OpaqueColor, PathEffect, Stroke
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

    for spec in (n1, n2, c1, c2, custom, PublicationSpec.science(2)):
        density = 450.0 if spec.preset in ("nature", "chi") else 300.0
        assert (spec.dpi, spec.raster_width_px, spec.transparent, spec.matte) == (density, None, False, None)
        assert spec.copy_with() == spec.copy_with(raster_width_px=None) == spec
    fixed = n1.copy_with(raster_width_px=1051)
    assert (fixed.dpi, fixed.raster_width_px) == (None, 1051)
    assert fixed == fixed.copy_with(dpi=None) == n1.copy_with(dpi=None, raster_width_px=1051)
    assert fixed.copy_with(dpi=450) == n1
    assert fixed.copy_with(dpi=300) == n1.copy_with(dpi=300) != n1
    disabled = n1.copy_with(dpi=None, raster_width_px=None)
    assert n1.copy_with(dpi=None) == disabled == fixed.copy_with(raster_width_px=None)
    assert disabled.dpi is disabled.raster_width_px is None
    for spec in (n1, n1.copy_with(dpi=300), fixed, disabled):
        backed = spec.copy_with(transparent=True, matte=lp.Color(0, 0, 0))
        assert (backed.dpi, backed.raster_width_px) == (spec.dpi, spec.raster_width_px)
    assert len({n1, fixed, disabled, n1.copy_with(dpi=300.5)}) == 4
    backed = fixed.copy_with(transparent=True, matte=lp.Color(1, 2, 3))
    assert backed.transparent is True and backed.matte == OpaqueColor(1, 2, 3)
    assert backed.raster_width_px == 1051
    canonical = backed.copy_with(matte=OpaqueColor.hex("#010203"))
    assert canonical == backed and hash(canonical) == hash(backed)
    assert backed.copy_with(matte=None, transparent=False) == fixed
    assert "raster_width_px=1051" in repr(backed)
    for bad in (0, -1, 2**32, 2**100):
        with pytest.raises(lp.DataError):
            n1.copy_with(raster_width_px=bad)
    for invalid in (0.0, -1.0, math.nan, math.inf, -math.inf, 10**500):
        with pytest.raises(lp.DataError):
            n1.copy_with(dpi=invalid)
    with pytest.raises(lp.DataError, match="mutually exclusive"):
        n1.copy_with(dpi=300, raster_width_px=100)
    with pytest.raises(lp.DataError, match="opaque"):
        n1.copy_with(matte=lp.Color(1, 2, 3, alpha=0.5))
    for bad_option in ({"dpi": True}, {"raster_width_px": False}, {"raster_width_px": 1.5},
                       {"transparent": None}, {"transparent": 1}, {"matte": "#ffffff"}):
        with pytest.raises(TypeError):
            n1.copy_with(**bad_option)
    with pytest.raises(AttributeError):
        n1.dpi = 600  # type: ignore[misc]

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
    formatted = []

    def formatter(context):
        formatted.append(context.index)
        return context.format_builtin()

    scatter = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 3.0, 2.0])
        .size(science.width_mm, 80.0, unit="mm")
        .point_size([1.0, 1.0, 1.0], SizeScale.radius(2.0, 2.0))
        .point_size_legend(False)
        .x_limits(0, 4).y_limits(0, 4)
        .point_shape("circle")
        .x_tick_format(lp.NumericFormat.value_function(formatter))
        .primary_path_effects([
            # A clipped halo must not hide the three normal markers.
            PathEffect.stroke(Stroke(lp.Color(12, 30, 40), width=0.75), offset=(500, 0)),
            PathEffect.normal(),
        ])
        .panel_tag(lp.Text("a", style=_text_style(8.0, "normal")))
        .render()
    )
    assert formatted
    formatted.clear()
    png_bytes = lp.Drawing().size(100, 100).encode("png", scale=1.0)
    raster = ImageAsset.from_png_bytes(png_bytes)
    composed = scatter.compose([Placement(raster, box=Rect(10.0, 10.0, 96.0, 48.0), fit="fill")]).output
    cancel = CancelToken()
    cancel.cancel()
    with pytest.raises(CancelledError):
        composed.publication_report(science, cancel=cancel)
    with pytest.raises(lp.RenderError) as err:
        composed.publication_report(science.copy_with(raster_width_px=32769))
    assert err.value.diagnostic.kind is DiagnosticKind.BUDGET_EXCEEDED
    sci_rep = composed.publication_report(science)
    assert sci_rep.spec == science
    assert (sci_rep.sample_width_px, sci_rep.sample_height_px) == (1429, 945)
    assert sci_rep.non_opaque_pixel_count == 0 and sci_rep.max_pixel_contrast > 3.0
    assert 'preset="science"' in repr(sci_rep)
    disabled = composed.publication_report(science.copy_with(dpi=None, raster_width_px=None))
    assert disabled.sample_width_px is disabled.sample_height_px is None
    assert disabled.non_opaque_pixel_count is disabled.max_pixel_contrast is None
    assert disabled.min_raster_dpi == sci_rep.min_raster_dpi
    assert disabled.marker_count == sci_rep.marker_count
    local = disabled.local_coverage("mark_visibility")
    assert isinstance(local, PublicationCoverage)
    assert local.disabled > 0
    assert local.measured == local.unknown == local.attempted_sites == 0
    assert sci_rep.local_coverage("raster_resolution") is None
    assert disabled.local_coverage("color_scale").unknown == 1
    assert any(f.reason == "asset_without_source_mapping" for f in disabled.findings)
    transparent = science.copy_with(transparent=True, raster_width_px=121)
    unknown = composed.publication_report(transparent)
    assert unknown.non_opaque_pixel_count > 0 and unknown.max_pixel_contrast is None
    assert any(f.check == "mark_contrast" and f.severity == "limitation" for f in unknown.findings)
    assert unknown.min_raster_dpi == sci_rep.min_raster_dpi
    coverage = unknown.local_coverage("mark_contrast")
    assert isinstance(coverage, PublicationCoverage) and coverage.unknown > 0
    findings = [f for f in unknown.findings if f.check == "mark_contrast"]
    assert any(f.site is None for f in findings)
    local = [f for f in findings if f.site is not None]
    assert all(isinstance(f.site, PublicationSite) and f.affected <= f.checked for f in local)
    assert any(
        f.site is not None and isinstance(f.site.panel, PanelPath) and f.site.placement == 0
        for f in unknown.findings if f.check == "mark_visibility"
    )
    blank = lp.Drawing().size(178, 114, unit="mm").render()
    target = PublicationSpec.nature(1)
    dpi = blank.publication_report(target)
    fixed = blank.publication_report(target.copy_with(raster_width_px=1051))
    assert (dpi.spec.dpi, dpi.sample_width_px, dpi.sample_height_px) == (450, 1577, 1010)
    for spec in (target.copy_with(dpi=300), PublicationSpec.custom(89)):
        report = blank.publication_report(spec)
        assert (report.spec.dpi, report.sample_width_px, report.sample_height_px) == (300, 1051, 673)
    assert (fixed.sample_width_px, fixed.sample_height_px) == (1051, 674)
    assert dpi.min_raster_dpi is fixed.min_raster_dpi is None
    # A bitmap as wide as the rounded grid can still fall short at final size.
    for spec, pixels, severity, prefix in (
        (PublicationSpec.nature(2), 3242, "advisory", "449.982"),
        (PublicationSpec.science(1), 673, "warning", "299.898"),
    ):
        sheet = lp.Drawing().size(spec.width_mm, 5, unit="mm").render()
        bitmap = ImageAsset.from_png_bytes(lp.Drawing().size(pixels, 100).encode("png", scale=1))
        placed = sheet.compose([
            Placement(bitmap, box=Rect(0, 0, sheet.width, sheet.height), fit="fill")
        ]).output
        report = placed.publication_report(spec)
        assert report.sample_width_px == pixels
        assert report.min_raster_dpi == pytest.approx(pixels * 25.4 / spec.width_mm, abs=1e-9)
        finding, = (f for f in report.findings if f.check == "raster_resolution")
        assert finding.measured == report.min_raster_dpi and finding.severity == severity
        assert prefix in finding.message
        assert placed.publication_report(spec.copy_with(dpi=600)).min_raster_dpi == report.min_raster_dpi
    solid = blank.publication_report(transparent.copy_with(matte=OpaqueColor(7, 8, 9)))
    assert solid.non_opaque_pixel_count == 0 and solid.max_pixel_contrast == 1.0
    assert any(f.check == "mark_contrast" and f.unit == "ratio" and f.measured == 1.0
               and f.severity == "advisory" for f in solid.findings)
    assert not formatted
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
    assert any(f.check == "raster_resolution" and f.severity == "advisory" and "TAPS" in f.message
               for f in chi_rep.findings)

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

    # Equal pixels distinguish an isolated, geometrically present point from
    # a point whose appearance the report could not attribute.
    coverage_by_ink = []
    for channel, expected in [(255, 1.0), (220, 1.3713058806), (0, None)]:
        point_report = (
            lp.scatter(x=[1.177, 2.377], y=[1.311, 2.171])
            .theme(lp.Theme.publication()).size(480, 320)
            .x_limits(0., 3.).y_limits(0., 3.)
            .point_color(lp.Color(channel, channel, channel))
            .point_shape("circle").legend("hidden").render()
            .publication_report(PublicationSpec.custom(89).copy_with(raster_width_px=480))
        )
        coverage = point_report.local_coverage("mark_contrast")
        assert coverage is not None
        coverage_by_ink.append((coverage.measured, coverage.unknown, coverage.partial, coverage.measured_sites))
        series_findings = [f for f in point_report.findings if f.site and f.site.role == "series"]
        weakest = [f for f in series_findings if f.reason == "weak_contrast"]
        assert not any(f.reason == "unknown_attribution" for f in series_findings)
        assert any(f.reason == "no_sampled_separation" for f in series_findings) == (channel == 255)
        if expected is None:
            assert not weakest
        else:
            assert len(weakest) == 1
            assert (weakest[0].affected, weakest[0].checked) == (2, 2)
            assert weakest[0].measured == pytest.approx(expected, abs=1e-8)
    assert coverage_by_ink[0] == coverage_by_ink[1] == coverage_by_ink[2]
    _check_static_color_scale_on_native_placements()


def _check_static_color_scale_on_native_placements() -> None:
    import weakref

    from lichtung_plot.output import PublicationScaleScope
    from lichtung_plot.scales import ContinuousColorScale, Normalization, SequentialGradient

    gradient = SequentialGradient.blend([OpaqueColor(180, 20, 40), OpaqueColor(20, 80, 180)])
    spec = PublicationSpec.custom(89).copy_with(dpi=None, raster_width_px=None)

    def plot(scale):
        chart = lp.scatter(x=[0., 1., 2.], y=[1., 2., 1.]).size(320, 240).legend("hidden")
        chart.point_color(numeric=[0., 1., 2.])
        return chart.continuous_color_scale(scale)

    cyclic = plot(ContinuousColorScale.cyclic(0., 3., gradient=gradient))
    nested = lp.Canvas.grid(1, 1).panel(0, 0, lp.Canvas.grid(1, 1).panel(0, 0, cyclic)).render()
    sheet = lp.Drawing().size(660, 250).render()
    page = sheet.compose([
        Placement(nested, box=Rect(0., 0., 320., 240.), fit="fill"),
        Placement(nested, box=Rect(330., 0., 320., 240.), fit="fill"),
    ]).output
    report = page.publication_report(spec)
    counts = report.local_coverage("color_scale")
    assert report.sample_width_px is None
    assert (counts.measured, counts.unknown, counts.disabled, counts.attempted_sites) == (2, 0, 0, 0)
    first, second = [f for f in report.findings if f.check == "color_scale"]
    for ordinal, finding in enumerate((first, second)):
        assert (finding.reason, finding.affected, finding.checked) == ("open_periodic_seam", 1, 1)
        scope = finding.scale_scope
        assert finding.site is None and isinstance(scope, PublicationScaleScope)
        assert scope.channel == "point_color" and scope.placement == ordinal
        assert scope.panel == PanelPath.root().panel(0, 0).panel(0, 0)
    assert first.scale_scope.owner != second.scale_scope.owner

    bin_gradient = SequentialGradient.blend([
        OpaqueColor(180, 20, 40), OpaqueColor(180, 20, 40), OpaqueColor(20, 80, 180)
    ])
    binned = (
        lp.heatmap(grid=[[0., 1.], [2., 3.]])
        .legend("hidden")
        .continuous_color_scale(ContinuousColorScale.binned([0., 1., 2., 3.], gradient=bin_gradient))
        .render().publication_report(spec)
    )
    assert binned.local_coverage("color_scale").measured == 1
    finding, = [f for f in binned.findings if f.check == "color_scale"]
    assert (finding.reason, finding.affected, finding.checked) == ("identical_adjacent_bins", 1, 2)
    assert finding.scale_scope.channel == "fill_color" and finding.site is None

    calls = []
    def forward(x):
        calls.append(("forward", x))
        return x

    def inverse(x):
        calls.append(("inverse", x))
        return x

    refs = weakref.ref(forward), weakref.ref(inverse)
    custom = plot(ContinuousColorScale.sequential(normalization=Normalization.function(forward, inverse)))
    out = custom.render()
    assert calls
    del custom, forward, inverse
    assert all(ref() is None for ref in refs)
    calls.clear()
    report = out.publication_report(spec)
    assert calls == []
    assert report.local_coverage("color_scale").unknown == 1
    finding, = [f for f in report.findings if f.check == "color_scale"]
    assert finding.reason == "custom_normalization" and finding.site is None
