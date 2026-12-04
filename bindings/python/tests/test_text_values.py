"""Complete authored text programs through immutable values and real title slots."""

from inspect import signature
from pathlib import Path
from xml.etree import ElementTree

import pytest

from lichtung_plot import Color, DataError, Text, Theme, scatter
from lichtung_plot.text import (
    TextAnchor,
    TextBounds,
    TextEllipsis,
    TextFit,
    TextLayout,
    TextOffset,
    TextOrientation,
    TextOverflow,
    TextRotation,
    TextVisibility,
)

SVG_TEXT = "{http://www.w3.org/2000/svg}text"


def test_ellipsis_constructor_signature_and_defaults():
    parameters = signature(TextEllipsis).parameters
    assert parameters["marker"].default == "…"
    assert parameters["max_lines"].default == 1
    assert parameters["distinct"].default is None
    value = TextEllipsis("end")
    assert value.marker == "…"
    assert value.max_lines == 1
    assert value.distinct is None
    assert TextEllipsis("end", max_lines=None).max_lines is None


def _title_view(plot, path):
    plot.svg(path, preserve_text=True)
    root = ElementTree.parse(path).getroot()
    titles = [node for node in root.iter(SVG_TEXT) if node.get("fill") == "#194A75"]
    assert len(titles) == 1
    return "".join(titles[0].itertext()), float(titles[0].get("font-size"))


def test_full_layout_publication_uses_fit_overflow_and_preserves_authored_source(tmp_path):
    source = "Complete text program retains its unmodified authored source"
    style = Theme.publication().typography.root.title.copy_with(
        font_size=18, color=Color.hex("#194A75"),
    )
    ellipsis = TextEllipsis("end", marker="...", distinct=False)
    layout = TextLayout(
        alignment="center",
        fit_priority="content_first",
        direction="left_to_right",
        rotation_mode="rotate_about_anchor",
        offset=TextOffset(0, 0, frame="text_local"),
        bounds=TextBounds(max_width=100, max_lines=1),
        wrapping="no_soft_wrap",
        overlap="allow",
        fit=TextFit.range(10, 10),
        orientation=TextOrientation.fixed(TextRotation.horizontal()),
        anchor=TextAnchor.center(),
        overflow=TextOverflow(failure="error", ellipsis=ellipsis),
        visibility=TextVisibility.all(),
    )
    authored = Text(source, style=style, layout=layout)
    plot = scatter(x=[0, 1], y=[2, 3]).size(640, 480).title(authored)
    abbreviated, fitted_size = _title_view(plot, tmp_path / "complete-bounded.svg")
    assert abbreviated != source and abbreviated.endswith("...")
    assert fitted_size == layout.fit.minimum == layout.fit.maximum
    expanded = authored.copy_with(layout=layout.copy_with(bounds=None))
    complete, same_size = _title_view(
        plot.copy().title(expanded), tmp_path / "complete-unbounded.svg",
    )
    assert complete == source and same_size == fitted_size
    preferred = expanded.copy_with(layout=expanded.layout.copy_with(fit=None))
    complete, preferred_size = _title_view(
        plot.copy().title(preferred), tmp_path / "complete-preferred.svg",
    )
    assert complete == source and preferred_size == style.font_size > fitted_size
    assert authored.source == source and authored.layout == layout

    bad_marker = layout.overflow.copy_with(ellipsis=ellipsis.copy_with(marker="\t"))
    unused = expanded.copy_with(layout=expanded.layout.copy_with(overflow=bad_marker))
    assert _title_view(
        plot.copy().title(unused), tmp_path / "unused-marker.svg",
    )[0] == source
    reached = authored.copy_with(layout=layout.copy_with(overflow=bad_marker))
    with pytest.raises(DataError, match="ellipsis marker.*U\\+0009"):
        plot.copy().title(reached).svg(tmp_path / "reached-marker.svg", preserve_text=True)


def test_font_selections_are_original_ordered_values_and_discovery_is_native(tmp_path):
    from lichtung_plot.text import check_fonts, font_families
    import lichtung_plot.text as text

    original = Theme.publication()
    selections = ['"serif"', "SERIF", '"serif"', '"A \\"quoted\\" \\\\ family"']
    style = original.typography.root.title.copy_with(family=selections)
    assert style.family == selections
    returned = style.family
    returned.clear()
    assert style.family == selections
    assert style.copy_with(font_size=15).family == selections
    assert style.copy_with(family="sans-serif").family == ["sans-serif"]
    assert not hasattr(text, "FontFamily")
    assert not hasattr(text, "FontStack")
    with pytest.raises(TypeError):
        style.copy_with(stack=[])
    for bad in ([], "", '"broken', '"bad\\z"'):
        with pytest.raises(DataError):
            style.copy_with(family=bad)
    with pytest.raises(TypeError):
        style.copy_with(family=("Arial",))
    for args, kwargs in [((), {}), (("serif",), {"all": True})]:
        with pytest.raises(TypeError):
            check_fonts(*args, **kwargs)
    with pytest.raises(DataError):
        check_fonts([])

    names = font_families()
    assert names and len(names) == len(set(names))
    reports = check_fonts(["SERIF", '"serif"', "sans-serif", "Lichtung Nonexistent 8e6b76e"])
    assert [report.requested for report in reports] == ["SERIF", '"serif"', "sans-serif", "Lichtung Nonexistent 8e6b76e"]
    assert reports[-1].discovery in ("not_found", "undetermined")
    assert reports[-1].support == "not_checked"
    assert not reports[-1].variants
    # The mapped name, not a fuzzy substitute for the literal name, is checked.
    for report in reports:
        assert all(isinstance(issue.path, Path) for issue in report.source_issues)
        if report.discovery == "found":
            assert report.family in names
            identities = [(variant.style, variant.weight, variant.width) for variant in report.variants]
            assert len(identities) == len(set(identities))
            for variant in report.variants:
                assert variant.supported == (variant.reason is None)
        else:
            assert report.family is None

    # The explicit all scope returns the same actual literal family inventory.
    all_reports = check_fonts(all=True)
    assert [report.requested for report in all_reports] == names
    usable = next((report for report in reports[:3] if any(variant.supported for variant in report.variants)), None)
    if usable is None:
        usable = next(report for report in all_reports if any(variant.supported for variant in report.variants))
    preferences = [usable.family, *original.typography.root.title.family]
    themed = original.with_font_family(preferences)
    assert themed.typography.root.title.family == preferences
    assert themed.typography.axes.tick_label.family == preferences
    assert themed.typography.annotations.significance_label.family == preferences
    assert original.typography.root.title.family != themed.typography.root.title.family
    out = tmp_path / "font-preferences.svg"
    scatter(x=[0, 1], y=[2, 3]).theme(themed).title("Font check").svg(out, preserve_text=True)
    assert out.is_file()
