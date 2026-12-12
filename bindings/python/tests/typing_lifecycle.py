"""Static contracts for the installed lifecycle package; these functions do not run."""

from typing_extensions import assert_type
from io import BytesIO

from lichtung_plot import Canvas, Output, Text, Theme, compose, scatter
from lichtung_plot.composition import Composite, ImageAsset, Placement
from lichtung_plot.errors import Diagnostic, DiagnosticKind, Parse, TextSpan
from lichtung_plot.output import PixelBuffer
from lichtung_plot.plots import Scatter
from lichtung_plot.text import TextLayout, TextRun, TextRunStyle, TextSyntax
from lichtung_plot.layout import LayoutReport, PanelPath, PanelSlot, PhysicalSize, PlacePoint, Rect, RectRef


def parse_diagnostic_contract(diagnostic: Diagnostic) -> None:
    details = diagnostic.details
    if diagnostic.kind is DiagnosticKind.PARSE and isinstance(details, Parse):
        assert_type(details.syntax, str)
        assert_type(details.span, TextSpan)
        assert_type(details.span.column, int)
        assert_type(diagnostic.context.span, TextSpan | None)
        details.syntax = "other"  # type: ignore[misc]
        details.span = details.span  # type: ignore[misc]


def declaration_contract() -> None:
    formula = Text.math("x", display=True, alt="x")
    assert_type(formula.parts, tuple[TextRun, ...])
    assert_type(formula.alt, str | None)
    imported = Text.from_markup("a $x$", syntax="mathtext")
    assert_type(imported.markup_source, tuple[TextSyntax, str] | None)
    assert_type(imported.get_character_span([1], 0), TextSpan | None)
    ion = TextRun.scripts("U", left_subscript="92", superscript=TextRun.math("q"))
    assert_type(ion.superscript, TextRun | None)
    assert_type(ion.subscript, TextRun | None)
    assert_type(ion.children, tuple[TextRun, ...])
    assert_type(ion.style, TextRunStyle | None)
    sub = TextRun.subscript("2", font_size=12, features={"kern": 0})
    assert_type(sub, TextRun)
    group = TextRun.span([ion, sub], relative_size=1.2, font_style="italic")
    text = Text.runs(["title", group.copy_with(underline=True)])
    assert_type(text.replace_run([1, 0], sub).copy_with(layout=TextLayout()), Text)
    TextRun.plain("x", font_style="upright")  # type: ignore[arg-type]
    Text.runs([formula])  # type: ignore[list-item]
    formula.alt = None  # type: ignore[misc]


def owner_contract(destination: str) -> None:
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    assert_type(plot, Scatter)
    assert_type(plot.title("Results").copy(), Scatter)

    canvas = Canvas.grid(1, 2)
    assert_type(
        canvas.panel(0, 0, plot, row_span=1, column_span=1, overwrite=True),
        Canvas,
    )
    assert_type(canvas.copy(), Canvas)
    assert_type(canvas.name_panel(0, 0, "overview"), Canvas)
    assert_type(canvas.slots(), tuple[PanelSlot, ...])
    assert_type(PanelPath.root().panel("overview"), PanelPath)
    assert_type(canvas.range_group("x", ["overview", (0, 1)]), Canvas)
    assert_type(canvas.panel("overview", plot, overwrite=True), Canvas)
    assert_type(canvas.panel(0, 1, title="Notes", body="Text"), Canvas)
    assert_type(canvas.reserve(0, 1, min_width=160., min_height=96.), Canvas)
    with Theme.context(Theme.nature()):
        assert_type(scatter(x=[0.0], y=[1.0]).get_default_theme(), Theme | None)
    assert_type(plot.default_theme(Theme.nature()).theme(None), Scatter)
    assert_type(canvas.theme(Theme.science()).default_theme(None), Canvas)
    assert_type(canvas.get_theme(), Theme | None)

    assert_type(plot.preflight(), None)
    assert_type(canvas.preflight(), None)
    assert_type(canvas.render(), Output)
    assert_type(canvas.layout_report(), LayoutReport)
    assert_type(plot.layout_report(), LayoutReport)
    assert_type(canvas.layout_report().rect(RectRef.panel("overview")), Rect)
    output = plot.render()
    assert_type(output, Output)
    assert_type(output.width, float)
    assert_type(output.height, float)
    assert_type(output.physical_size, PhysicalSize | None)
    assert_type(plot.size(8, 6, unit="in"), Scatter)
    assert_type(output.svg(destination, preserve_text=True), Output)
    assert_type(output.png(destination, dpi=192, compression="high"), Output)
    asset = ImageAsset.from_path("logo.svg")
    placement = Placement(asset, slot=(0, 1))
    assert_type(canvas.panel(placement), Canvas)
    assert_type(canvas.compose(placement), Composite)
    point = PlacePoint.on(RectRef.viewport(), "top_left")
    composite = compose(output, asset=plot, at=point)
    assert_type(composite, Composite)
    assert_type(composite.output, Output)
    assert_type(composite.base_origin_in_output, tuple[float, float])
    assert_type(canvas.panel(0, 1, composite), Canvas)
    assert_type(output.compose([Placement(asset, at=point)]), Composite)
    assert_type(plot.compose(asset, at=(0., 0.)), Composite)
    assert_type(plot.encode("svg", preserve_text=True), bytes)
    assert_type(output.save_with(destination, "png", width=480), Output)
    assert_type(composite.write_to(BytesIO(), "svg"), Output)
    assert_type(canvas.pixels(), PixelBuffer)
    pixels = composite.pixels(pixel_format="premultiplied_rgba8")
    assert_type(pixels.view, memoryview)
    assert_type(pixels.stride, int)
    assert_type(output.pixels_into(bytearray(400),width=10,height=10), None)
    assert_type(ImageAsset.from_pixels(pixels), ImageAsset)

    # Scatter must not inherit setters for another scientific capability.
    plot.line_alpha(None)  # type: ignore[attr-defined]
