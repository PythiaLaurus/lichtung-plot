"""Static contracts for the installed lifecycle package; these functions do not run."""

from typing import Literal
from typing_extensions import assert_type
from datetime import date, datetime, timedelta
from io import BytesIO
from fractions import Fraction
from collections.abc import Mapping
from pathlib import Path

from lichtung_plot import Canvas, Color, Element, Faceted, Layer, Output, Plot, Text, Theme, compose, facet_series, scatter
from lichtung_plot.composition import Composite, CompositionPlan, ImageAsset, Placement
from lichtung_plot.coordinates import (
    Axis, AxisOptions, AxisRef, AxisSide, AxisWindow2D, CategoryLabelSelection, DataCoordinate,
    DataPosition, GridLines, MinorTicks, TickGeneration, Ticks, TimeTicks,
)
from lichtung_plot.data import BooleanValues, CategoryValues, DataRole, DataRoleInfo, DataValue, Date, Duration, EstimateStatusBinding, IntegerValues, LocalTimestamp, NativeDataValue, NumericValues, PanelData, RawKey, RawKeyValues, TextValues, TimeValues, Timestamp
from lichtung_plot.errors import Diagnostic, DiagnosticKind, Parse, TextSpan
from lichtung_plot.elements import BracketSpec, ConnectorSpec, CurveShape, DrawnElement, ElementInfo, ElementProperties, ElementRef, Geometry2D, Hit, LayerSlot, MultiPolygon, Path2D, PathText, PickFrame, PickedElement, PlotTextAnnotation, Polygon, SignificanceLayout
from lichtung_plot.formatting import NumericExplanation, NumericOperand
from lichtung_plot.guides import (
    GuideHit, Legend, LegendAnchor, LegendContent, LegendEdit, LegendEntry, LegendGroup,
    LegendRef, LegendSymbol,
)
from lichtung_plot.operation import CancelToken
from lichtung_plot.animation import ConfiguredFrame, Frames, TimedOutput
from lichtung_plot.output import (
    DocumentMetadata, Pages, PathVerb, PdfBookmark, PixelBuffer,
    PublicationCoverage, PublicationFinding, PublicationItem, PublicationPage, PublicationSite,
    PublicationReport, PublicationSpec,
)
from lichtung_plot.scales import AlphaMapping, ColorDomain, ContinuousColorScale, ScaleChannel, ScaleRef
from lichtung_plot.plots import Bar, Heatmap, HeatmapNullRowAnnotation, Line, Raincloud, Scatter, Table, Waterfall, WaterfallLabels
from lichtung_plot.style import ArrowStyle, Paint, Stroke
from lichtung_plot.text import (
    FormulaBox, LabelRepel, LocalLatex, MathBreaks, MathDirection, TextBounds, TextCoordinate, TextFrame, TextLayout, TextLineMetrics, TextMetrics, TextPosition,
    PathFraction, PathTextMetrics, PathTextUnit, TextRun, TextRunKind, TextSyntax, TextTarget,
)
from lichtung_plot.layout import AxisCollection, AxisCollectionKind, CollectAxes, FacetBinding, FacetCell, FacetKey, FacetLayout, FacetMargin, PanelSelection, PanelTagSequence, ReadingDirection, TagNesting, TextPanel
from lichtung_plot.layout import AlignmentGroup, FreePanel, Insets, LabelConflict, LabelHideReason, LabelRepelReport, LayoutNode, LayoutRect, LayoutReport, PanelPath, PanelSlot, PhysicalSize, PlacePoint, PlotComponent, PositionComponent, Rect, RectRef, SignificanceComparison, TrackSize
from lichtung_plot.theme import TextFrameTheme, TickTheme


def color_observation_contract(out: Output) -> None:
    from lichtung_plot.scales import CvdSpec, QualitativePalette, contrast_ratio
    from lichtung_plot.style import OpaqueColor

    spec = CvdSpec.tritan(0.37)
    assert_type(spec.mode, Literal["protan", "deutan", "tritan", "grayscale"])
    assert_type(spec.severity, float | None)
    assert_type(QualitativePalette.named_ids(), tuple[str, ...])
    assert_type(QualitativePalette.named("okabe_ito"), QualitativePalette)
    sample = QualitativePalette.hls(3)
    assert_type(sample.simulate_cvd(spec), QualitativePalette)
    assert_type(sample.min_perceptual_distance(cvd="deutan"), tuple[float, int, int] | None)
    white = OpaqueColor(255, 255, 255)
    assert_type(QualitativePalette.fixed(["#1f77b4", "css:crimson", white]), QualitativePalette)
    assert_type(contrast_ratio(Color(0, 0, 0), white), float)
    assert_type(out.simulate_cvd("protan", severity=0.5, matte=white), PixelBuffer)
    assert_type(out.simulate_cvd(CvdSpec.grayscale()), PixelBuffer)
    sample.simulate_cvd("grayscale", severity=1.0)  # type: ignore[call-overload]
    out.simulate_cvd(spec, severity=0.5)  # type: ignore[call-overload]


def parse_diagnostic_contract(diagnostic: Diagnostic) -> None:
    details = diagnostic.details
    if diagnostic.kind is DiagnosticKind.PARSE and isinstance(details, Parse):
        assert_type(details.syntax, str)
        assert_type(details.span, TextSpan)
        assert_type(diagnostic.context.span, TextSpan | None)
        details.syntax = "other"  # type: ignore[misc]


def panel_data_contract(data: PanelData) -> None:
    assert_type(data.path, PanelPath)
    assert_type(data.slots, tuple[int, ...])
    assert_type(data.source_rows, tuple[int, ...] | None)
    assert_type(data.x, NumericValues)
    assert_type(data.y, NumericValues)
    assert_type(data.value, NumericValues)
    assert_type(data.data, Mapping[DataRole | str, NativeDataValue])
    assert_type(data.values("w").info.role, DataRole | None)
    assert_type(data.values("w").info.reference.role, DataRole | None)
    assert_type(data.data["w"], NativeDataValue)
    assert_type(data.data[DataRole.X], NativeDataValue)
    assert_type(len(data), int)
    assert_type(data.data_roles(), tuple[DataRoleInfo, ...])
    assert_type(data.data_roles(role=DataRole.X), tuple[DataRoleInfo, ...])
    data.data_roles(role="x")  # type: ignore[arg-type]
    assert_type(data.values("w"), DataValue)
    assert_type(data.values(DataRole.X), DataValue)
    assert_type(data.numeric("w"), NumericValues)
    assert_type(data.category("cat"), CategoryValues)
    assert_type(data.boolean("flag"), BooleanValues)
    assert_type(data.text_values("labels"), TextValues)
    assert_type(data.estimate_status("status"), EstimateStatusBinding)
    assert_type(data.id("id"), IntegerValues)
    assert_type(data.key("w"), RawKey)
    for column in (
        data.x, data.category("cat"), data.boolean("flag"), data.id("id"),
        data.text_values("labels"), data.estimate_status("status"),
    ):
        assert_type(column.row_slot(0), int | None)
        assert_type(column.source_slot(0), int | None)
    raw = data.values("raw").value
    if isinstance(raw, RawKeyValues):
        assert_type(raw.row_slot(0), int | None)
        assert_type(raw.source_slot(0), int | None)
    PanelData()  # type: ignore[call-arg]

def declaration_contract() -> None:
    formula = Text.math("x", display=True, math_breaks="relations", math_direction="right_to_left", alt="x")
    assert_type(formula.parts, tuple[TextRun, ...])
    assert_type(formula.math_breaks, MathBreaks | None)
    assert_type(formula.math_direction, MathDirection | None)
    assert_type(formula.copy_with(math_breaks="explicit", math_direction="left_to_right"), Text)
    run = TextRun.math("x+y", math_breaks="binary", math_direction="left_to_right")
    assert_type(run.copy_with(math_breaks="relations_and_binary", math_direction="right_to_left"), TextRun)
    Text.math("x", math_direction="auto")  # type: ignore[arg-type]
    run.copy_with(math_direction="rtl")  # type: ignore[arg-type]
    TextRun.math("x", math_breaks=None)  # type: ignore[arg-type]
    formula.copy_with(math_breaks=None)  # type: ignore[arg-type]
    imported = Text.from_markup("a $x$", syntax="mathtext")
    assert_type(imported.markup_source, tuple[TextSyntax, str] | None)
    assert_type(imported.get_character_span([1], 0), TextSpan | None)
    ion = TextRun.scripts("U", left_subscript="92", superscript=TextRun.math("q"))
    assert_type(ion.superscript, TextRun | None)
    assert_type(ion.subscript, TextRun | None)
    sub = TextRun.subscript("2", font_size=12, features={"kern": 0})
    assert_type(sub, TextRun)
    group = TextRun.span([ion, sub], relative_size=1.2, font_style="italic")
    text = Text.runs(["title", group.copy_with(underline=True)])
    assert_type(text.replace_run([1, 0], sub).copy_with(layout=TextLayout()), Text)
    TextRun.plain("x", font_style="upright")  # type: ignore[arg-type]
    Text.runs([formula])  # type: ignore[list-item]
    formula.alt = None  # type: ignore[misc]


def local_latex_contract() -> None:
    from pathlib import Path

    tex = LocalLatex(preamble=r"\usepackage{amsmath}", tectonic=Path("tectonic"), ghostscript=b"gs")
    assert_type(tex.math("x_i", size_px=16), FormulaBox)
    assert_type(TextRun.formula(LocalLatex().math("x", size_px=12.5)), TextRun)
    tex.math("x")  # type: ignore[call-arg]
    tex.math(b"x", size_px=16)  # type: ignore[arg-type]


def formula_box_contract(asset: ImageAsset) -> None:
    assert_type(FormulaBox.from_asset(asset, baseline=8), FormulaBox)
    assert_type(FormulaBox.from_asset(asset, baseline=8, width=20), FormulaBox)
    assert_type(FormulaBox.from_asset(asset, baseline=8, height=10), FormulaBox)
    FormulaBox.from_asset(asset, baseline=8, width=20, height=10)  # type: ignore[call-overload]
    box = FormulaBox.with_metrics(asset, advance=24, ascent=8, descent=2, viewport=Rect(-2, -8, 20, 10))
    assert_type(box.asset, ImageAsset)
    assert_type(box.viewport, Rect)
    assert_type((box.advance, box.ascent, box.descent), tuple[float, float, float])
    run = TextRun.formula(box, alt="ratio", offset=(1, 2))
    assert_type(run, TextRun)
    assert_type(run.kind, TextRunKind)
    assert_type(run.formula_box, FormulaBox | None)
    assert_type(Text.runs([run]).replace_run([0], run.copy_with(alt=None)), Text)
    TextRun.formula(asset)  # type: ignore[arg-type]
    box.advance = 1  # type: ignore[misc]


def bracket_contract(position: DataPosition) -> None:
    el = (Element.bracket(position, (2.0, 3.0))
          .bracket_shape("square").bracket_side("right")
          .bracket_text("span").bracket_depth_px(15.0).bracket_offset_px(-3.0))
    assert_type(el, Element)
    spec = el.get_bracket()
    assert_type(spec, BracketSpec | None)
    if spec is not None:
        assert_type(spec.endpoints, tuple[DataPosition, DataPosition] | None)
        assert_type(spec.shape, Literal["curly", "square"])
        assert_type(spec.side, Literal["left", "right"])
        spec.shape = "square"  # type: ignore[misc]
    assert_type(Element.bracket_template(), Element)
    assert_type(el.get_bracket_depth_px(), float | None)
    el.bracket_shape("oval")  # type: ignore[arg-type]
    el.bracket_side("above")  # type: ignore[arg-type]


def path_label_contract(plot: Line, route: ElementRef, text: Text) -> None:
    assert_type(plot.pathtext(Path2D.circle(80, 80, 40), text, bend=True), Line)
    assert_type(plot.pathtext(route, text, at=PathFraction(0.5), bend=True, name="river"), Line)
    track = {"x": [1, 2], "y": [3, 4]}
    assert_type(plot.pathtext(text=text, data=track, x="x", y="y", bend=True), Line)
    plot.pathtext(route, text, data=track, x="x", y="y")  # type: ignore[call-overload]
    label = Element.pathtext("layer_xy", text, bend=True, line_parts=[1, 0]).get_path_text()
    assert_type(label, PathText | None)
    if label is not None:
        assert_type(label.bend, bool)
        label.bend = False  # type: ignore[misc]
    metrics = plot.render().text_metrics(plot.element_ref("river"))
    assert_type(metrics.path, PathTextMetrics | None)
    path = metrics.lines[0].path
    if path is not None:
        assert_type(path.units, tuple[PathTextUnit, ...])
        path.part = 0  # type: ignore[misc]


def measurement_contract(text: Text, out: Output, ref: ElementRef) -> None:
    assert_type(text.measure(), TextMetrics)
    body = Theme.publication().typography.composition.body
    metrics = text.measure(style=body, bounds=TextBounds(max_width=120), cancel=CancelToken())
    assert_type(metrics.lines, tuple[TextLineMetrics, ...])
    assert_type(metrics.ink_bounds, Rect | None)
    assert_type(metrics.text_ink_bounds, Rect | None)
    assert_type(metrics.frame_bounds, Rect | None)
    assert_type(metrics.page_text_ink_bounds, Rect | None)
    assert_type(metrics.first_baseline, float | None)
    placed = out.text_metrics(TextTarget.title())
    assert_type(placed, TextMetrics)
    assert_type(placed.page_logical_bounds, Rect | None)
    assert_type(placed.page_ink_bounds, Rect | None)
    assert_type(placed.visible_bounds, Rect | None)
    assert_type(placed.lines[0].page_baseline, tuple[tuple[float, float], tuple[float, float]] | None)
    assert_type(TextTarget.facet_strip(index=1), TextTarget)
    assert_type(TextTarget.panel_annotation(index=0), TextTarget)
    assert_type(TextTarget.value_explanation(), TextTarget)
    assert_type(TextTarget.column_header(start_column=1), TextTarget)
    assert_type(TextTarget.row_header(start_row=0), TextTarget)
    assert_type(TextTarget.row_title(row=1), TextTarget)
    assert_type(out.text_metrics(TextTarget.text_panel_title(), panel=PanelPath.root().panel("notes")), TextMetrics)
    assert_type(out.text_metrics(TextTarget.text_panel_body(), panel=PanelPath.root().panel(0, 1)), TextMetrics)
    axis = AxisRef.secondary("top")
    assert_type(TextTarget.axis_title(AxisRef.floating("middle")), TextTarget)
    assert_type(TextTarget.tick_label(axis, index=1), TextTarget)
    assert_type(TextTarget.minor_tick_label(axis, 0), TextTarget)
    assert_type(TextTarget.axis_explanation(axis), TextTarget)
    facet_key = FacetKey.nested("N", FacetMargin.total())
    assert_type(facet_key.kind, Literal["raw", "total", "nested"])
    assert_type(facet_key.get_raw(), RawKey | None)
    assert_type(facet_key.get_nested(), tuple[FacetKey, ...] | None)
    assert_type(facet_key.is_total(), bool)
    assert_type(FacetKey.raw("B"), FacetKey)
    facet_cell = FacetCell.grid(FacetKey.raw("N"), facet_key)
    assert_type(facet_cell.single_level, FacetKey | None)
    assert_type(facet_cell.grid_levels, tuple[FacetKey, FacetKey] | None)
    assert_type(PanelPath.root().facet(facet_cell), PanelPath)
    assert_type(PanelPath.root().facet("N", "all"), PanelPath)
    assert_type(PanelPath.root().facet(row="N", column="all"), PanelPath)
    assert_type(PanelPath.root().facet((facet_key,)), PanelPath)
    assert_type(PanelPath.root().facet((facet_key, FacetMargin.total())), PanelPath)
    assert_type(TextTarget.minor_tick_explanation(axis), TextTarget)
    assert_type(TextTarget.time_context(AxisRef.x()), TextTarget)
    TextTarget.axis_title("x")  # type: ignore[arg-type]
    assert_type(TextTarget.guide_title(section=0), TextTarget)
    assert_type(TextTarget.guide_entry(0, entry=1), TextTarget)
    assert_type(TextTarget.guide_number(0, index=1), TextTarget)
    assert_type(TextTarget.guide_explanation(0), TextTarget)
    assert_type(TextTarget.guide_missing(0), TextTarget)
    color = ScaleRef.at("data", channel=ScaleChannel.POINT_COLOR, layer=0)
    assert_type(TextTarget.scale_title(scale=color.component(1)), TextTarget)
    assert_type(TextTarget.scale_entry(color, index=0), TextTarget)
    assert_type(TextTarget.scale_number(color.component(0), index=1), TextTarget)
    assert_type(TextTarget.scale_explanation(color), TextTarget)
    assert_type(out.text_metrics(TextTarget.scale_combination(color)), TextMetrics)
    TextTarget.scale_title(ScaleChannel.POINT_COLOR)  # type: ignore[arg-type]
    TextTarget.guide_title(color)  # type: ignore[arg-type]
    target = TextTarget.element(ref.row_id(42))
    assert_type(target, TextTarget)
    assert_type(out.text_metrics(ref), TextMetrics)
    assert_type(out.text_metrics(target, panel=PanelPath.root().facet("A")), TextMetrics)
    out.text_metrics(ref, panel="A")  # type: ignore[arg-type]
    out.text_metrics("title")  # type: ignore[arg-type]
    metrics.width = 1.0  # type: ignore[misc]
    metrics.lines[0].baseline = 1.0  # type: ignore[misc]
    text.measure(body)  # type: ignore[misc]
    text.measure(bounds=TextLayout())  # type: ignore[arg-type]


def text_frame_contract(theme: Theme) -> None:
    frame = TextFrame(
        shape="round",
        radius_px=4,
        padding=Insets.all(2.0),
        fill=Color(1, 2, 3),
        stroke=Stroke(Color(1, 2, 3)),
    )
    assert_type(frame.shape, Literal["square", "round", "pill"])
    assert_type(frame.radius_px, float | None)
    assert_type(frame.padding, Insets | None)
    assert_type(frame.fill, Paint | Literal[False] | None)
    assert_type(frame.stroke, Stroke | Literal[False] | None)
    assert_type(frame.copy_with(fill=False, stroke=None, padding=None), TextFrame)
    layout = TextLayout(frame=frame)
    assert_type(layout.frame, TextFrame | None)
    assert_type(layout.copy_with(frame=None), TextLayout)
    role = theme.annotations.text_frame
    assert_type(role, TextFrameTheme)
    assert_type(role.padding, Insets)
    assert_type(role.fill, Paint | None)
    assert_type(role.stroke, Stroke | None)
    assert_type(role.copy_with(fill=None), TextFrameTheme)
    annotations = theme.annotations.copy_with(text_frame=role)
    assert_type(annotations.text_frame, TextFrameTheme)
    assert_type(annotations.copy_with(label_leader=Stroke(Color(1, 2, 3))).label_leader, Stroke)
    frame.shape = "pill"  # type: ignore[misc]
    TextFrame(shape="oval")  # type: ignore[arg-type]
    ticks = theme.axes.ticks
    assert ticks is not None
    assert_type(ticks, TickTheme)
    assert_type(ticks.x_major_direction, Literal["outward", "inward", "both"])
    assert_type(ticks.x_minor_direction, Literal["outward", "inward", "both"])
    assert_type(ticks.y_major_direction, Literal["outward", "inward", "both"])
    assert_type(ticks.y_minor_direction, Literal["outward", "inward", "both"])
    assert_type(
        ticks.copy_with(
            x_major_direction="inward",
            x_minor_direction="both",
            y_major_direction="both",
            y_minor_direction="inward",
        ),
        TickTheme,
    )
    TickTheme(stroke=ticks.stroke, length=5, x_major_direction="sideways")  # type: ignore[arg-type]


def text_owner_contract(sc: Scatter, line: Line, rain: Raincloud, heat: Heatmap, waterfall: Waterfall) -> None:
    text = Text.math("x")
    assert_type(sc.panel_tag(text, corner="bottom_left"), Scatter)
    assert_type(sc.title(text).get_title(), Text | None)
    assert_type(sc.point_size_label(text).get_point_size_label(), Text | None)
    assert_type(line.line_width_label(text).get_line_width_label(), Text | None)
    assert_type(heat.color_label(text).get_color_label(), Text | None)
    assert_type(heat.color_label(None).get_color_label(), Text | None)
    assert_type(rain.hue_label(text).get_hue_label(), Text | None)
    assert_type(NumericExplanation.text(text).get_text(), Text | None)
    panel = TextPanel("heading", text)
    assert_type(panel.get_body(), Text)
    canvas = Canvas.grid(2, 2).panel(0, 0, panel)
    assert_type(canvas.panel(0, 1, text, row_span=2, name="note"), Canvas)
    assert_type(canvas.name_panel(0, 1, "note").panel("note", text, overwrite=True), Canvas)
    canvas.panel(0, 1, text, fit="cover")  # type: ignore[call-overload]
    assert_type(canvas.x_label("Time").get_x_label(), Text | None)
    assert_type(canvas.y_label(Text("Response")).clear_y_label_layout(), Canvas)
    assert_type(canvas.get_column_header(0), Text | None)
    note = PlotTextAnnotation(TextPosition.corner("top_left"), text, facet="B")
    assert_type(note.get_target(), FacetCell | Literal["all"] | tuple[PanelPath, ...] | PanelSelection | None)
    assert_type(note.facet("all"), PlotTextAnnotation)
    assert_type(note.target("all"), PlotTextAnnotation)
    selection_probe = sc.select_panels()
    assert_type(note.target(selection_probe), PlotTextAnnotation)
    assert_type(PlotTextAnnotation(TextPosition.corner("top_left"), text, target=selection_probe), PlotTextAnnotation)
    assert_type(sc.add(Element.rect(0.0, 0.0, 1.0, 1.0), target=selection_probe), Scatter)
    assert_type(sc.overlay(line, target=selection_probe), Scatter)
    assert_type(sc.text_annotation(note), Scatter)
    assert_type(sc.text_annotation(TextPosition.corner("top_left"), text, facet="B"), Scatter)
    assert_type(
        sc.text_annotation(
            TextPosition.corner("top_left"), text, target=[PanelPath.root().facet("B")],
        ),
        Scatter,
    )
    sc.text_annotation(note, facet="B")  # type: ignore[call-overload]
    assert_type(sc.guide_horizontal(0.0, target=PanelPath.root().facet("B")), Scatter)
    assert_type(sc.guide_horizontal(0.0, target=selection_probe), Scatter)
    assert_type(sc.guide_vertical(0.0, target="all"), Scatter)
    assert_type(sc.guide_vertical(0.0, target=selection_probe), Scatter)
    assert_type(sc.text_annotation(TextPosition.corner("top_left"), text, target=selection_probe), Scatter)
    assert_type(
        sc.guide_segment(0.0, 0.0, 1.0, 1.0, target=[PanelPath.root().facet("B")]), Scatter,
    )
    assert_type(sc.guide_segment(0.0, 0.0, 1.0, 1.0, target=selection_probe), Scatter)
    assert_type(sc.guide_line((0.0, 0.0), slope=1.0, target=PanelPath.root().facet("B")), Scatter)
    assert_type(sc.guide_line((0.0, 0.0), slope=1.0, target=selection_probe), Scatter)
    assert_type(sc.guide_x_band(0.0, 1.0, target="all"), Scatter)
    assert_type(sc.guide_x_band(0.0, 1.0, target=selection_probe), Scatter)
    assert_type(sc.guide_y_band(0.0, 1.0, target="all"), Scatter)
    assert_type(sc.guide_y_band(0.0, 1.0, target=selection_probe), Scatter)
    assert_type(Element.text("note").get_at(), TextPosition | None)
    assert_type(heat.heatmap_null_row_annotation(HeatmapNullRowAnnotation("x", text)), Heatmap)
    assert_type(waterfall.total_labels(WaterfallLabels(text, "end")), Waterfall)
    assert_type(sc.inset(line, rect=(0.0, 0.0, 0.5, 0.5)), Scatter)
    assert_type(sc.inset(line, rect=(0.0, 0.0, 0.5, 0.5), facet="B"), Scatter)
    assert_type(sc.inset(line, rect=(0.0, 0.0, 0.5, 0.5), target="all"), Scatter)
    assert_type(sc.inset(line, rect=(0.0, 0.0, 0.5, 0.5), target=PanelPath.root().facet("B")), Scatter)
    assert_type(
        sc.inset(line, rect=(0.0, 0.0, 0.5, 0.5), target=[PanelPath.root().facet("B")]),
        Scatter,
    )
    assert_type(sc.inset(rain, rect=LayoutRect.pixels(0.0, 0.0, 80.0, 60.0)), Scatter)
    source_window = AxisWindow2D(x=(0.0, 1.0), y=(0.0, 1.0))
    assert_type(
        sc.inset(
            line, rect=(0.0, 0.0, 0.5, 0.5), connectors=True, source_window=source_window,
        ),
        Scatter,
    )
    assert_type(PanelPath.root().inset(0), PanelPath)
    sc.inset("child", rect=(0.0, 0.0, 0.5, 0.5))  # type: ignore[arg-type]
    sc.get_line_width_label()  # type: ignore[attr-defined]
    line.get_color_label()  # type: ignore[attr-defined]


def axis_panel_contract(
    times: TimeTicks, labels: list[tuple[float, str]], start: datetime, end: Timestamp,
    fixed_image: ImageAsset, frozen_output: Output, composite: Composite, fragment: DrawnElement,
) -> None:
    axis = Axis.bottom(window=(0, 1), major=[(0, "0"), (1, Text.math("x"))])
    assert_type(axis.get_options().exact_ticks, tuple[tuple[float, Text], ...] | None)
    parts = axis.show_labels(False).show_ticks(True).show_spine(False).show_title(True)
    assert_type(parts, Axis[tuple[float, float], float, TickGeneration])
    assert_type(parts.labels_visible, bool)
    assert_type(parts.ticks_visible, bool)
    assert_type(parts.spine_visible, bool)
    assert_type(parts.title_visible, bool)
    band = Ticks.major(axis)
    assert_type(band, Ticks[tuple[float, float], float, TickGeneration])
    assert_type(band.show_labels(False), Ticks[tuple[float, float], float, TickGeneration])
    assert_type(band.labels_visible, bool)
    assert_type(band.is_minor, bool)
    assert_type(band.get_axis(), Axis[tuple[float, float], float, TickGeneration])
    minor_band = Ticks.minor(axis)
    assert_type(minor_band, Ticks[tuple[float, float], float, TickGeneration])
    Canvas.grid(1, 2).panel(0, 0, band).panel(0, 1, minor_band)
    borrowed = Axis.from_panel("hero", "x")
    assert_type(borrowed, Axis[None, float, TickGeneration])
    assert_type(borrowed.get_source(), tuple[PanelPath, AxisRef] | None)
    assert_type(borrowed.get_options(), AxisOptions[None, float, TickGeneration])
    assert_type(borrowed.show_ticks(False), Axis[None, float, TickGeneration])
    borrowed_band = Ticks.minor(borrowed)
    assert_type(borrowed_band, Ticks[None, float, TickGeneration])
    assert_type(borrowed_band.get_axis(), Axis[None, float, TickGeneration])
    borrow_band = Ticks.major(Axis.from_panel((0, 0), AxisRef.y()).show_labels(False))
    assert_type(borrow_band.get_axis().get_source(), tuple[PanelPath, AxisRef] | None)
    grid = GridLines.major(axis)
    assert_type(grid, GridLines[tuple[float, float], float, TickGeneration])
    assert_type(grid.is_minor, bool)
    assert_type(grid.get_axis(), Axis[tuple[float, float], float, TickGeneration])
    assert_type(GridLines.minor(borrowed).get_axis(), Axis[None, float, TickGeneration])
    chart = scatter(x=[0., 1.], y=[0., 1.])
    assert_type(chart.component(grid), Scatter)
    assert_type(chart.component(grid, target="all"), Scatter)
    assert_type(chart.get_grid_lines(), tuple[GridLines, ...])
    assert_type(chart.component(axis), Scatter)
    assert_type(chart.component(band, gap=4.0), Scatter)
    assert_type(chart.component(borrowed), Scatter)
    assert_type(chart.component(borrowed, facet="B"), Scatter)
    assert_type(chart.component(borrowed_band, side="top", gap=4.0), Scatter)
    assert_type(chart.component(borrow_band), Scatter)
    side: AxisSide = "right"
    rail = Element.rect(0.0, 0.0, 12.0, 8.0)
    assert_type(chart.component(rail, side=side, gap=4.0), Scatter)
    assert_type(chart.component(rail, side=side, gap=4.0, facet="B"), Scatter)
    point = PlacePoint.project((0.5, 0.5))
    assert_type(chart.component(rail, at=point, anchor="center", width=24.0, height=12.0), Scatter)
    assert_type(chart.component(rail, at=point, facet="B"), Scatter)
    assert_type(chart.component(rail, box=(0.0, 0.0, 12.0, 8.0), fit="contain", position="center"), Scatter)
    assert_type(
        chart.component(rail, box=(0.0, 0.0, 12.0, 8.0), target=[PanelPath.root().facet("B")]),
        Scatter,
    )
    assert_type(
        chart.component(
            rail, box=(0.0, 0.0, 12.0, 8.0),
            projection_from=(frozen_output, PanelPath.root()),
            x_axis="x", y_axis=AxisRef.y(),
        ), Scatter
    )
    assert_type(chart.component(fixed_image, box=(0.0, 0.0, 12.0, 8.0), image_rendering="auto"), Scatter)
    placement = Placement(rail, box=(0.0, 0.0, 12.0, 8.0))
    assert_type(chart.component(placement), Scatter)
    assert_type(chart.component(placement, target="all"), Scatter)
    assert_type(chart.component(placement, facet=FacetCell.single("all")), Scatter)
    layer = Layer([Element.point()], x=[3.0], y=[4.0])
    assert_type(layer.get_significance_layout(), SignificanceLayout | None)
    assert_type(chart.component(layer, box=(0.0, 0.0, 12.0, 8.0)), Scatter)
    assert_type(chart.component(Canvas.grid(1, 1), at=point), Scatter)
    assert_type(
        chart.component(scatter(x=[0.0, 1.0], y=[0.0, 1.0]), box=(0.0, 0.0, 12.0, 8.0)),
        Scatter,
    )
    assert_type(chart.component("badge.svg", at=point), Scatter)
    chart.component(placement, at=point)  # type: ignore[call-overload]
    chart.component(rail, at=point, box=(0.0, 0.0, 12.0, 8.0))  # type: ignore[call-overload]
    chart.component(rail, side=side, at=point)  # type: ignore[call-overload]
    chart.component(chart.element_ref("marker"), at=point)  # type: ignore[call-overload]
    boundary = frozen_output.layout_report().boundaries[0]
    chart.component(rail, at=point, boundary=boundary)  # type: ignore[call-overload]
    components = chart.get_components()
    assert_type(components, tuple[PlotComponent, ...])
    item = components[0]
    assert_type(item.side, AxisSide | None)
    assert_type(item.gap, float)
    assert_type(item.get_target(), FacetCell | Literal["all"] | tuple[PanelPath, ...] | None)
    assert_type(item.get_element(), Element | None)
    assert_type(item.get_image_asset(), ImageAsset | None)
    assert_type(item.get_output(), Output | None)
    assert_type(item.get_composite(), Composite | None)
    assert_type(item.get_drawn_element(), DrawnElement | None)
    assert_type(item.get_axis(), Axis | None)
    assert_type(item.get_ticks(), Ticks | None)
    assert_type(item.get_grid_lines(), GridLines | None)
    assert_type(item.get_placement(), Placement | None)
    assert_type(item.get_table(), Table | None)
    assert_type(item.get_text(), Text | None)
    assert_type(item.get_text_panel(), TextPanel | None)
    assert_type(item.get_legend(), Legend | None)
    assert_type(item.get_legend_group(), LegendGroup | None)
    assert_type(item.get_legend_entry(), LegendEntry | None)
    assert_type(item.get_legend_symbol(), LegendSymbol | None)
    assert_type(chart.component(item), Scatter)
    assert_type(chart.component(item, facet="B"), Scatter)
    assert_type(chart.component(item, target="all"), Scatter)
    chart.component(item, side="left", gap=2.0)
    text_rail = Text("side marker")
    panel_rail = TextPanel("Panel title", "Panel body")
    guide_group = LegendGroup.entries([
        LegendEntry("key", LegendSymbol.fill(Color(16, 32, 48))),
    ])
    assert_type(chart.component(text_rail, side=side), Scatter)
    assert_type(chart.component(panel_rail, side="bottom", gap=4.0), Scatter)
    assert_type(chart.component(guide_group, side=side), Scatter)
    assert_type(
        chart.component(LegendEntry("key", LegendSymbol.fill()), side=side), Scatter
    )
    assert_type(chart.component(LegendSymbol.fill(), side=side), Scatter)
    assert_type(chart.component(Legend.groups([guide_group]), side=side), Scatter)
    path = Path2D.rect(-2.0, 3.0, 8.0, 5.0)
    polygon = Polygon([(0.0, 0.0), (4.0, 0.0), (0.0, 3.0)])
    multi = MultiPolygon([polygon])
    geometry = Geometry2D.path(path)
    assert_type(chart.component(path, side=side), Scatter)
    assert_type(chart.component(polygon, side=side, gap=2.0), Scatter)
    assert_type(chart.component(multi, side=side), Scatter)
    assert_type(chart.component(geometry, side=side), Scatter)
    assert_type(chart.component(fixed_image, side=side, gap=4.0), Scatter)
    assert_type(chart.component("badge.svg", side=side), Scatter)
    assert_type(chart.component(Path("badge.svg"), side=side), Scatter)
    assert_type(chart.component(frozen_output, side="right"), Scatter)
    assert_type(chart.component(composite, side=side, gap=2.0), Scatter)
    assert_type(chart.component(fragment, side="bottom"), Scatter)
    chart.component(rail, side="up")  # type: ignore[call-overload]
    chart.component(rail, gap="4")  # type: ignore[call-overload]
    chart.component(axis, gap="4")  # type: ignore[call-overload]
    Axis.from_panel(PanelPath.root().panel("hero"), AxisRef.x())
    Axis.from_panel("hero", "z")  # type: ignore[arg-type]
    Axis.from_panel(1, "x")  # type: ignore[arg-type]
    Canvas.grid(1, 2).panel(0, 0, borrowed).panel(0, 1, borrow_band)
    Axis.top(window=axis.get_options().window, ticks=labels)
    clock = Axis.right(window=(start, end), major=times)
    options = clock.get_options()
    assert_type(options.generation, TimeTicks)
    Axis.left(window=options.window, major=options.generation)
    Canvas.grid(1, 2).panel(0, 0, axis).panel(0, 1, clock)
    Axis.left(window=(timedelta(), Duration(1)), ticks=[(Duration(1), Text("ns"))])
    auto = Axis.bottom(values=[start, None], major=times)
    assert_type(auto.get_options().window, None)
    captured = auto.get_values()
    if isinstance(captured, TimeValues):
        Axis.top(values=captured, window=options.window, major=auto.get_options().generation)
    Axis.left(values=[0, None, 1], window=axis.get_options().window, ticks=labels)
    Axis.top()  # type: ignore[call-overload]
    Axis.left(values="column")  # type: ignore[call-overload]
    Axis.right(window=(0, 1), major=times)  # type: ignore[arg-type]
    Axis.bottom(window=(0, 1), major=[("category", "label")])  # type: ignore[list-item]
    Axis.top(window=(start, end), minor=MinorTicks.automatic())  # type: ignore[arg-type]
    Axis.left(window=(start, end), ticks=labels)  # type: ignore[arg-type]


def category_axis_contract() -> None:
    groups = RawKeyValues("group", [True, 1, "1"])
    bands = Axis.left(
        values=groups, category_order=("1", True, 1),
        category_label=[(True, "flag"), (1, Text.math("x"))],
        category_labels=CategoryLabelSelection(every=2),
    )
    assert_type(bands.get_category_label(1), Text | None)
    Axis.top(values=groups, category_label={1: "one"})  # type: ignore[call-overload]


def guide_panel_contract(guide: GuideHit) -> None:
    from typing import Literal

    symbol = LegendSymbol.fill(Color.hex("#3B6FB6"))
    entry = LegendEntry(Text("Control"), symbol)
    keys = LegendGroup.entries([entry, LegendEntry("Other", symbol)], title="Sample")
    assert_type(keys, LegendGroup)
    reference = LegendRef.group(
        "entries", field=True, channel=ScaleChannel.POINT_COLOR,
    ).entry((True, 1))
    assert_type(reference, LegendRef)
    assert_type(
        LegendRef.group(
            "alpha", fields=("site", True), target="fill", unit="bin", domain=(0.0, 10.0),
        ).alpha_sample(1),
        LegendRef,
    )
    assert_type(LegendRef.group("colorbar", domain=(0, 1)), LegendRef)
    class PanelIndex:
        def __index__(self) -> int:
            return 0

    assert_type(LegendRef.group("entries", owner="panel"), LegendRef)
    assert_type(LegendRef.group("entries", owner=(0, 1)), LegendRef)
    assert_type(LegendRef.group("entries", owner=(PanelIndex(), PanelIndex())), LegendRef)
    assert_type(LegendRef.group("entries", owner=PanelPath.root().panel("panel")), LegendRef)
    assert_type(LegendRef.group("alpha").alpha_interval(None, 2.5), LegendRef)
    assert_type(LegendRef.group("entries").entry_pair([(True, 1), ("site", "A")]), LegendRef)
    assert_type(reference.kind, Literal["entries", "swatches", "colorbar", "alpha"])
    assert_type(reference.field_key, RawKey | None)
    assert_type(reference.fields_keys, tuple[RawKey, ...] | None)
    assert_type(reference.channel_value, ScaleChannel | None)
    assert_type(reference.target_value, Literal["point", "line", "fill"] | None)
    assert_type(reference.unit_value, Literal["observation", "series", "aggregate", "bin", "single"] | None)
    assert_type(reference.domain_bounds, tuple[float, float] | None)
    assert_type(reference.owner_path, PanelPath | None)
    assert_type(reference.entry_value, RawKey | None)
    assert_type(reference.entry_pairs, tuple[tuple[RawKey, RawKey], ...] | None)
    assert_type(reference.alpha_sample_value, RawKey | None)
    assert_type(reference.alpha_interval_bounds, tuple[float | None, float | None] | None)
    LegendRef.group("bad")  # type: ignore[arg-type]
    LegendRef.group("entries", channel="point_color")  # type: ignore[arg-type]
    LegendRef.group("alpha", target="bad")  # type: ignore[arg-type]
    LegendRef.group("alpha", unit="bad")  # type: ignore[arg-type]
    LegendRef.group("colorbar", domain=[0.0, 1.0])  # type: ignore[arg-type]
    LegendRef.group("colorbar", domain=(0.0,))  # type: ignore[arg-type]
    LegendRef.group("entries", owner=1)  # type: ignore[arg-type]
    assert_type(LegendGroup.entries([entry, reference]), LegendGroup)
    page = Canvas.grid(2, 1).panel(0, 0, keys, row_span=2)
    assert_type(page.name_panel(0, 0, "key").panel("key", keys, overwrite=True), Canvas)
    assert_type(LegendGroup.entries((entry,), title=Text("Sample")), LegendGroup)
    strip = LegendGroup.swatches(["#3B6FB6"], title=Text("Palette"))
    assert_type(strip, LegendGroup)
    legend = Legend.groups([keys, strip])
    assert_type(legend, Legend)
    mapping = AlphaMapping.linear((0., 1.), (0., 1.))
    assert_type(
        AlphaMapping.continuous(
            (0., 1.), [(0., 0.), (0.25, 0.25), (0.5, 0.5), (0.75, 0.75), (1., 1.)],
        ),
        AlphaMapping,
    )
    assert_type(AlphaMapping.continuous((0., 1.), lambda value: value, samples=[0.5]), AlphaMapping)
    assert_type(LegendGroup.alpha(mapping, symbol, component=0, examples=[0.5]), LegendGroup)
    image_asset = ImageAsset.from_svg_bytes(b"<svg/>")
    image_symbol = LegendSymbol.image(
        image_asset, fit="cover", position="center", key_size=(20.0, 12.0),
    )
    assert_type(image_symbol, LegendSymbol)
    LegendSymbol.image(image_asset, key_size="intrinsic")
    LegendSymbol.image(image_asset, key_size="bad")  # type: ignore[arg-type]
    LegendSymbol.image(image_asset, fit="stretch")  # type: ignore[arg-type]
    LegendSymbol.image("path")  # type: ignore[arg-type]
    def build_key() -> Element:
        return Element.rect(0.0, 0.0, 1.0, 1.0)
    built_symbol = LegendSymbol.build(
        build_key, fit="contain", position="center", key_size=(20.0, 12.0),
    )
    assert_type(built_symbol, LegendSymbol)
    LegendSymbol.build(build_key, key_size="intrinsic")
    LegendSymbol.build(build_key, key_size="bad")  # type: ignore[arg-type]
    LegendSymbol.build(build_key, fit="stretch")  # type: ignore[arg-type]
    LegendSymbol.build("path")  # type: ignore[arg-type]
    scale = ContinuousColorScale.sequential()
    assert_type(
        LegendGroup.colorbar(scale, domain=ColorDomain(0, 1), orientation="horizontal"),
        LegendGroup,
    )
    assert_type(legend.source, Literal["shared"] | PanelPath | tuple[LegendGroup, ...])
    anchor = LegendAnchor.before(reference)
    ins_edit = LegendEdit.insert(anchor, [entry, reference])
    upd_edit = LegendEdit.update(reference, label=Text.math("x"))
    assert_type(ins_edit.items, tuple[LegendGroup | LegendEntry | LegendRef, ...] | None)
    assert_type(LegendEdit.replace(reference, keys).item, LegendGroup | LegendEntry | LegendRef | None)
    assert_type(LegendEdit.update(reference, symbol=symbol).symbol, LegendSymbol | None)
    LegendEdit.update(reference)  # type: ignore[call-overload]
    LegendEdit.update(reference, label=None, symbol=None)  # type: ignore[call-overload]
    LegendEdit.insert(anchor, [symbol])  # type: ignore[list-item]
    assert_type(
        page.legend_content(
            prepend=keys, append=(strip,),
            edit=[ins_edit, upd_edit, LegendEdit.remove(reference), LegendEdit.move_to(reference, LegendAnchor.after(reference))],
        ),
        Canvas,
    )
    assert_type(page.legend_content(replace=[keys]), Canvas)
    assert_type(page.legend_content(replace=[reference, keys]), Canvas)
    assert_type(page.get_legend_content(), LegendContent)
    content = page.get_legend_content()
    assert_type(content.is_auto, bool)
    assert_type(content.is_replace, bool)
    assert_type(content.prepend_groups, tuple[LegendGroup, ...])
    assert_type(content.append_groups, tuple[LegendGroup, ...])
    assert_type(content.edits, tuple[LegendEdit, ...])
    assert_type(content.replace_groups, tuple[LegendGroup | LegendRef, ...] | None)
    plot = scatter(x=[0.0], y=[1.0])
    assert_type(plot.legend_content(append=keys, edit=upd_edit), Scatter)
    assert_type(plot.get_legend_content(), LegendContent)
    page.legend_content(prepend=keys, replace=keys)  # type: ignore[call-overload]
    page.legend_content(edit=upd_edit, replace=keys)  # type: ignore[call-overload]
    assert_type(
        guide.kind,
        Literal["swatch", "symbol", "image", "custom", "colorbar_tick", "colorbar_bin", "axis_tick"],
    )
    assert_type(guide.section, int | None)
    assert_type(guide.index, int)
    assert_type(guide.axis, AxisRef | None)
    assert_type(guide.is_minor, bool | None)
    assert_type(guide.value, float | date | Date | Timestamp | Duration | None)
    assert_type(guide.numeric_operand, NumericOperand | None)
    assert_type(guide.category_key, RawKey | None)
    guide.axis = AxisRef.x()  # type: ignore[misc]
    assert_type(LegendSymbol.fill("#3B6FB6"), LegendSymbol)
    assert_type(LegendSymbol.point("css:steelblue"), LegendSymbol)
    assert_type(LegendSymbol.line("#11223380"), LegendSymbol)
    LegendSymbol.fill(123)  # type: ignore[arg-type]
    LegendGroup.entries([symbol])  # type: ignore[list-item]
    assert_type(page.panel(0, 0, entry), Canvas)
    assert_type(page.panel("key", symbol), Canvas)
    assert_type(page.panel("key", plot=entry), Canvas)
    page.panel("key", plot=keys, fit="contain")  # type: ignore[call-overload]


def owner_contract(destination: str) -> None:
    from lichtung_plot.recipe import Recipe
    plot = scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    recipe = plot.get_recipe()
    headers = {"sample": "string"}
    assert_type(recipe.add_binding("data", destination, schema=headers, null_values={-1: ["NA"]}), Recipe)
    assert_type(recipe.set_binding_source("data", destination, schema={0: "u8", "0": "f64"},
                                          null_values={"0": [], -1: ["NA"]}), Recipe)
    assert_type(plot, Scatter)
    assert_type(plot.title("Results").copy(), Scatter)

    canvas = Canvas.grid(1, 2)
    target = plot.element_ref(0)
    assert_type(plot.edit_elements(iter((target,)), visible=False), Scatter)
    assert_type(plot.move_elements((item for item in (target,)), before=target), Scatter)
    assert_type(plot.remove_elements((item for item in (target,))), Scatter)
    canvas_target = canvas.element_ref(0)
    assert_type(canvas.edit_elements(iter((canvas_target,)), visible=False), Canvas)
    assert_type(canvas.move_elements((item for item in (canvas_target,)), before=canvas_target), Canvas)
    assert_type(canvas.remove_elements((item for item in (canvas_target,))), Canvas)
    free = Canvas.free()
    assert_type(free, Canvas)
    fraction = LayoutRect.fraction(0.0, 0.0, 0.5, 1.0)
    assert_type(fraction, LayoutRect)
    assert_type(LayoutRect.pixels(10.0, 20.0, 80.0, 60.0), LayoutRect)
    assert_type((fraction.left, fraction.top, fraction.width, fraction.height), tuple[float, float, float, float])
    assert_type(fraction.is_fraction, bool)
    assert_type(fraction.is_pixels, bool)
    assert_type(free.panel(plot, rect=fraction, name="free"), Canvas)
    assert_type(free.panel(plot, rect=(0.0, 0.0, 0.5, 1.0)), Canvas)
    assert_type(free.panel(plot, at=(12.0, 8.0), anchor="center", name="at-free"), Canvas)
    assert_type(
        free.panel(
            plot, box=(0.0, 0.0, 40.0, 20.0), name="box-free",
            projection_from=PanelPath.root(), x_axis="x", y_axis="y",
        ),
        Canvas,
    )
    assert_type(free.panel(Placement(plot, at=(0.0, 0.0)), name="handed"), Canvas)
    assert_type(
        free.panel(ImageAsset.from_svg_bytes(b"<svg/>"), rect=fraction, width=20.0),
        Canvas,
    )
    assert_type(free.free_panels(), tuple[FreePanel, ...])
    panels = free.free_panels()
    assert_type(panels[0].path, PanelPath)
    assert_type(panels[0].name, str | None)
    assert_type(panels[0].rect, LayoutRect | None)
    assert_type(free.get_rect(panels[0].path), LayoutRect | None)
    assert_type(free.get_rect("free"), LayoutRect | None)
    assert_type(free.set_rect(panels[0].path, LayoutRect.pixels(0.0, 0.0, 120.0, 80.0)), Canvas)
    assert_type(free.set_rect("free", (0.1, 0.1, 0.4, 0.8)), Canvas)
    assert_type(free.move_free_panels("free", to="above"), Canvas)
    assert_type(
        free.move_free_panels([panels[0].path, "free"], before=panels[0].path),
        Canvas,
    )
    assert_type(free.remove_free_panels("free"), Canvas)
    assert_type(free.remove_free_panels((panels[0].path, "free")), Canvas)
    assert_type(free.replace_free_panel("free", plot), Canvas)
    assert_type(free.replace_free_panel("free", ImageAsset.from_svg_bytes(b"<svg/>")), Canvas)
    assert_type(
        free.replace_free_panel(panels[0].path, Placement(plot, at=(0.0, 0.0))),
        Canvas,
    )
    assert_type(
        free.replace_free_panel("free", plot.element_ref(0)),
        Canvas,
    )
    free.move_free_panels("free", to="top")  # type: ignore[arg-type]
    free.move_free_panels("free", before=["free"])  # type: ignore[arg-type]
    free.remove_free_panels("free", 1)  # type: ignore[call-arg]
    free.replace_free_panel(path="free", item=plot)  # type: ignore[call-arg]
    free.replace_free_panel("free", 1)  # type: ignore[arg-type]
    free.panel(plot, rect=fraction, overwrite=True)  # type: ignore[call-overload]
    free.panel("free", plot, rect=fraction)  # type: ignore[call-overload]
    free.panel(plot, at=(0.0, 0.0), box=(0.0, 0.0, 1.0, 1.0))  # type: ignore[call-overload]
    free.panel(plot, at=(0.0, 0.0), box=None)  # type: ignore[call-overload]
    free.panel(Placement(plot, at=(0.0, 0.0)), fit="contain")  # type: ignore[call-overload]
    free.panel(Placement(plot, at=(0.0, 0.0)), rect=fraction)  # type: ignore[call-overload]
    split = Canvas.split(
        x_cuts=[120.0, PositionComponent.fraction(0.5)],
        y_cuts=(PositionComponent(0.25, 8.0),),
    )
    assert_type(split, Canvas)
    mosaic = Canvas.mosaic([["overview", "overview"], ["left", "right"]])
    assert_type(mosaic, Canvas)
    assert_type(mosaic.panel("overview", plot), Canvas)
    assert_type(Canvas.mosaic([["A"]], empty="-"), Canvas)
    assert_type(split.get_x_cuts(), tuple[PositionComponent, ...])
    assert_type(split.get_y_cuts(), tuple[PositionComponent, ...])
    assert_type(PositionComponent.fraction(0.5).get_fraction(), float)
    assert_type(PositionComponent.fraction(0.5).get_offset(), float)
    assert_type(
        canvas.panel(0, 0, plot, name="overview", row_span=1, column_span=1, overwrite=True),
        Canvas,
    )
    assert_type(canvas.copy(), Canvas)
    canvas.panel("overview", plot, name="other")  # type: ignore[call-overload]
    assert_type(canvas.slots(), tuple[PanelSlot, ...])
    assert_type(PanelPath.root().panel("overview"), PanelPath)
    class PanelIndex:
        def __index__(self) -> int:
            return 0

    assert_type(canvas.align("x", ["overview", (0, 1)]), Canvas)
    assert_type(canvas.align("x", ["overview", (PanelIndex(), PanelIndex())]), Canvas)
    assert_type(
        canvas.align(AxisRef.x(), ["overview", (0, 1)], box="plot_area", edges="end"),
        Canvas,
    )
    assert_type(
        canvas.align(AxisRef.x(), ["overview", (0, 1)], box="allocated", edges="center"),
        Canvas,
    )
    assert_type(
        canvas.align(
            AxisRef.y(), ["overview", (0, 1)], box="allocated", edges="baseline"
        ),
        Canvas,
    )
    groups = canvas.alignments()
    assert_type(groups, tuple[AlignmentGroup, ...])
    if groups:
        group = groups[0]
        assert_type(group.axis, Literal["x", "y"])
        assert_type(group.panels, tuple[PanelPath, ...])
        assert_type(group.box, Literal["plot_area", "allocated"])
        assert_type(group.edges, Literal["both", "start", "end", "center", "baseline"])
    assert_type(canvas.clear_alignment("x"), Canvas)
    assert_type(canvas.clear_alignment(AxisRef.y()), Canvas)
    assert_type(canvas.clear_alignments(), Canvas)
    canvas.align("x", ["overview", (0, 1)], box="panel")  # type: ignore[arg-type]
    canvas.align("x", ["overview", (0, 1)], edges="left")  # type: ignore[arg-type]
    canvas.align("z", ["overview", (0, 1)])  # type: ignore[arg-type]
    canvas.clear_alignment("z")  # type: ignore[arg-type]
    assert_type(canvas.range_group("x", ["overview", (0, 1)]), Canvas)
    assert_type(
        canvas.range_group(
            AxisRef.secondary("top"),
            [PanelPath.root().panel("overview").panel(0, 1), (PanelIndex(), PanelIndex())],
            mode="ticks",
        ),
        Canvas,
    )
    assert_type(canvas.clear_range_group(), Canvas)
    assert_type(canvas.clear_range_group("x"), Canvas)
    assert_type(canvas.clear_range_group(AxisRef.secondary("top")), Canvas)
    canvas.range_group("x", ["overview"], mode="full")  # type: ignore[arg-type]
    canvas.range_group("z", ["overview"])  # type: ignore[arg-type]
    canvas.range_group("x", [1])  # type: ignore[list-item]
    canvas.clear_range_group("z")  # type: ignore[arg-type]
    assert_type(canvas.panel("overview", plot, overwrite=True), Canvas)
    child = Canvas.grid(1, 2)
    assert_type(free.replace_free_panel(panels[0].path, child), Canvas)
    assert_type(canvas.subgrid(0, 0, child), Canvas)
    assert_type(canvas.subgrid(0, 0, child, row_span=1, column_span=2), Canvas)
    assert_type(canvas.panel(0, 0, child, row_span=1, column_span=2, overwrite=True), Canvas)
    assert_type(canvas.panel("overview", child, overwrite=True), Canvas)
    assert_type(canvas.panel("overview", plot=child, overwrite=True), Canvas)
    assert_type(free.panel(child, rect=fraction, name="sub"), Canvas)
    assert_type(free.panel(child, rect=(0.0, 0.0, 0.5, 0.5)), Canvas)
    assert_type(PanelPath.root().panel("overview").panel("inner"), PanelPath)
    canvas.subgrid(0, 0, plot)  # type: ignore[arg-type]
    canvas.subgrid(0, 0, child, overwrite=True)  # type: ignore[call-arg]
    canvas.panel(0, 0, child, fit="contain")  # type: ignore[call-overload]
    free.panel(child, rect=fraction, overwrite=True)  # type: ignore[call-overload]
    free.panel(child, rect=fraction, width=20.0)  # type: ignore[call-overload]
    assert_type(canvas.panel(0, 1, title="Notes", body="Text"), Canvas)
    assert_type(canvas.reserve(0, 1, min_width=160., min_height=96., name="notes"), Canvas)
    class TrackIndex:
        def __index__(self) -> int:
            return 0

    assert_type(TrackSize.natural(), TrackSize)
    assert_type(TrackSize.fixed(80), TrackSize)
    assert_type(TrackSize.weight(1.0), TrackSize)
    assert_type(TrackSize.minmax(40.0, 160.0), TrackSize)
    assert_type(TrackSize.aspect(TrackIndex(), 2.5), TrackSize)
    assert_type(canvas.column_track(TrackIndex(), TrackSize.fixed(80)), Canvas)
    assert_type(canvas.row_track(TrackIndex(), TrackSize.weight(1.0)), Canvas)
    assert_type(canvas.get_column_track(TrackIndex()), TrackSize | None)
    assert_type(canvas.get_row_track(TrackIndex()), TrackSize | None)
    assert_type(canvas.clear_column_track(TrackIndex()), Canvas)
    assert_type(canvas.clear_row_track(TrackIndex()), Canvas)
    canvas.column_track(0, 80)  # type: ignore[arg-type]
    canvas.row_track(0, TrackSize.natural(), 1)  # type: ignore[call-arg]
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
    node: LayoutNode = plot.layout_report().nodes[0]
    assert_type(node.significance, tuple[SignificanceComparison, ...])
    comparison = node.significance[0]
    assert_type(comparison.source_index, int)
    assert_type(comparison.placement, Literal["inside", "outside"])
    assert_type(comparison.is_hidden, bool)
    assert_type(comparison.level, int | None)
    assert_type(comparison.line, tuple[tuple[float, float], tuple[float, float]] | None)
    assert_type(comparison.tips, tuple[tuple[float, float], tuple[float, float]] | None)
    assert_type(canvas.layout_report().rect(RectRef.panel("overview")), Rect)
    assert_type(RectRef.slot(0, 1, owner=None), RectRef)
    assert_type(RectRef.slot(0, 1, owner=PanelPath.root().panel("overview")), RectRef)
    assert_type(RectRef.slot(0, 1, owner=(0, 0)), RectRef)
    assert_type(RectRef.slot(0, 1, owner="overview"), RectRef)
    RectRef.slot(0, 1, "overview")  # type: ignore[misc]
    RectRef.slot(0, 1, owner=1)  # type: ignore[arg-type]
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
    viewport = RectRef.viewport()
    axis_point = PlacePoint.axes(viewport.x(0.5), 60.)
    assert_type(axis_point, PlacePoint)
    assert_type(PlacePoint.axes(12., viewport.y(1.)), PlacePoint)
    projected = PlacePoint.project((10., 6.), panel=PanelPath.root().panel("overview"))
    assert_type(projected, PlacePoint)
    selected = PlacePoint.project((10., 6.), panel=PanelPath.root().panel("overview"),
                                  x_axis=AxisRef.secondary("top", 0), y_axis="y")
    assert_type(selected, PlacePoint)
    assert_type(selected.x_axis, AxisRef | None)
    assert_type(selected.y_axis, AxisRef | None)
    PlacePoint.project((10., 6.), x_axis="top")  # type: ignore[arg-type]
    assert_type(PlacePoint.project(DataPosition(x=DataCoordinate.key((True, 1)), y=DataCoordinate.duration(Duration(5)))), PlacePoint)
    assert_type(PlacePoint.project((date(2024, 1, 15), Timestamp.from_unix(100))), PlacePoint)
    assert_type(PlacePoint.project(("A", timedelta(seconds=1))), PlacePoint)
    text_position = TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(10.)),
        y=TextCoordinate.figure_fraction(0.25),
    )
    mixed = PlacePoint.project(text_position, panel=PanelPath.root().panel("overview"))
    assert_type(mixed, PlacePoint)
    assert_type(projected.projected_target, tuple[TextPosition | DataPosition, PanelPath | None] | None)
    assert_type(mixed.projected_target, tuple[TextPosition | DataPosition, PanelPath | None] | None)
    assert_type(projected.get_offset(), tuple[float, float])
    PlacePoint.project((("A", "S"), 1.))  # type: ignore[arg-type]
    PlacePoint.project((LocalTimestamp(date(2024, 1, 1), 0, 0, 0), 1.))  # type: ignore[arg-type]
    PlacePoint.project(TextCoordinate.figure_fraction(0.5))  # type: ignore[arg-type]
    connector_start = PlacePoint.xy(0.0, 0.0)
    connector_end = PlacePoint.xy(10.0, 5.0)
    connector = Element.connector(
        connector_start, connector_end, shrink_start_px=1.0, shrink_end_px=2.0,
        curve=CurveShape(), arrow=ArrowStyle.filled(), stroke=Stroke(Color(200, 0, 0), 1.5),
        name="link",
    )
    assert_type(connector, Element)
    assert_type(connector.get_connector(), ConnectorSpec | None)
    assert_type(connector.with_endpoints(connector_end, connector_start), Element)
    assert_type(connector.with_curve(CurveShape()), Element)
    assert_type(connector.shrink_px(1.0, 2.0), Element)
    assert_type(canvas.add_connector(connector, name="link"), Canvas)
    assert_type(plot.add_connector(connector), Scatter)
    connector_placement = Placement.connector(connector)
    assert_type(connector_placement, Placement)
    assert_type(connector_placement.get_connector(), Element | None)
    assert_type(Placement(asset, at=axis_point), Placement)
    external_projection = (output, PanelPath.root())
    assert_type(Placement(asset, at=axis_point, projection_from=external_projection), Placement)
    content_axis = AxisRef.secondary("top", 0)
    assert_type(Placement(asset, at=axis_point, x_axis="x", y_axis=content_axis), Placement)
    assert_type(Placement(asset, at=axis_point, projection_from=external_projection,
                          x_axis=content_axis, y_axis="y"), Placement)
    Placement(asset, at=axis_point, x_axis="top")  # type: ignore[arg-type]
    assert_type(canvas.panel(Placement(asset, slot=(0, 1), x_axis="x", y_axis="y")), Canvas)
    assert_type(output.compose(asset, box=(0., 0., 20., 20.), projection_from=external_projection), Composite)
    assert_type(output.compose(asset, box=(0., 0., 20., 20.), projection_from=external_projection,
                               x_axis="x", y_axis=content_axis), Composite)
    assert_type(plot.compose(asset, at=(0., 0.), projection_from=external_projection), Composite)
    assert_type(plot.compose(asset, at=(0., 0.), x_axis=content_axis, y_axis="y"), Composite)
    assert_type(canvas.compose(asset, at=(0., 0.), x_axis="x", y_axis=content_axis), Composite)
    assert_type(compose(output, asset, at=point, x_axis=content_axis, y_axis="y"), Composite)
    plan = CompositionPlan(output, [Placement(asset, slot=(0, 1), x_axis="x", y_axis="y")])
    assert_type(plan.then([Placement(asset, at=point, x_axis=content_axis, y_axis="y")]), CompositionPlan)
    frame = plan.render_for_picking(cancel=CancelToken())
    assert_type(frame, PickFrame)
    assert_type(frame.elements, tuple[PickedElement, ...])
    assert_type(frame.elements[0].placement_index, int | None)
    assert_type(frame.hit_test(0.0, 0.0), tuple[Hit, ...])
    assert_type(frame.hit_test(0.0, 0.0)[0].placement_index, int | None)
    frame.elements[0].placement_index = 1  # type: ignore[misc]
    frame.hit_test(0.0, 0.0)[0].placement_index = 1  # type: ignore[misc]
    composite = compose(output, asset=plot, at=point)
    assert_type(composite, Composite)
    assert_type(composite.output, Output)
    assert_type(composite.base_origin_in_output, tuple[float, float])
    assert_type(canvas.panel(0, 1, composite), Canvas)
    assert_type(output.compose([Placement(asset, at=point)]), Composite)
    assert_type(composite.compose(asset, at=(0., 0.), x_axis=content_axis, y_axis="y"), Composite)
    assert_type(Placement(Text("note"), at=point), Placement)
    assert_type(Placement(TextPanel("Heading", "Body"), box=(0., 0., 40., 20.)), Placement)
    axis = Axis.bottom(window=(0, 1), major=[(0, "0"), (1, Text.math("x"))])
    band = Ticks.major(axis)
    assert_type(Placement(axis, at=point), Placement)
    assert_type(Placement(band, box=(0., 0., 40., 20.)), Placement)
    assert_type(compose(axis, []), Composite)
    assert_type(compose(output, axis, at=(0., 0.)), Composite)
    assert_type(output.compose(axis, at=(0., 0.)), Composite)
    assert_type(output.compose([Placement(band, slot=(0, 1))]), Composite)
    assert_type(canvas.compose(axis, at=(0., 0.)), Composite)
    canvas.compose(GridLines.major(axis), at=(0., 0.))  # type: ignore[arg-type]
    guide = LegendGroup.entries([LegendEntry("key", LegendSymbol.fill(Color(1, 2, 3)))])
    legend = Legend.groups([guide])
    assert_type(Placement(legend, at=point), Placement)
    assert_type(Placement(guide, box=(0., 0., 40., 20.)), Placement)
    assert_type(Placement(LegendSymbol.fill(None), at=point), Placement)
    named_route = Legend.from_panel("overview")
    shared_route = Legend.shared()
    assert_type(named_route.source, Literal["shared"] | PanelPath | tuple[LegendGroup, ...])
    assert_type(Placement(named_route, at=point), Placement)
    assert_type(Placement(shared_route, box=(0., 0., 40., 20.)), Placement)
    assert_type(Placement(named_route, slot=(0, 1)), Placement)
    assert_type(canvas.panel(named_route, at=point), Canvas)
    assert_type(canvas.panel(shared_route, box=(0., 0., 40., 20.)), Canvas)
    assert_type(canvas.panel(Placement(named_route, slot=(0, 1))), Canvas)
    assert_type(free.replace_free_panel(panels[3].path, named_route), Canvas)
    assert_type(output.compose(Legend.groups([guide]), at=(0., 0.)), Composite)
    assert_type(output.compose(Text("single"), at=(0., 0.)), Composite)
    assert_type(output.compose([Placement(TextPanel("Heading", "Body"), slot=(0, 1))]), Composite)
    assert_type(plot.compose(asset, at=(0., 0.)), Composite)
    assert_type(plot.encode("svg", preserve_text=True, emit_element_ids=True), bytes)
    assert_type(plot.svgz(destination, compression_level=6), Output)
    assert_type(output.encode("rgba", width=800), bytes)
    output.encode("rgba", dpi=300)  # type: ignore[call-overload]
    canvas.encode("svg", compression_level=1)  # type: ignore[call-overload]
    assert_type(output.save_with(destination, "png", width=480), Output)
    assert_type(canvas.write_to(BytesIO(), "ppm", encoding="p6", maxval=1023, transfer="srgb"), Output)
    assert_type(plot.encode("sgi", compression="rle"), bytes)
    assert_type(composite.save_with(destination, "bmp", bit_depth=24), Output)
    output.encode("ppm", bit_depth=24)  # type: ignore[call-overload]
    plot.encode("bmp", bit_depth=16)  # type: ignore[call-overload]
    composite.write_to(BytesIO(), "png", compression="rle")  # type: ignore[call-overload]
    assert_type(output.pdf(destination, graphics="vector_only"), Output)
    assert_type(canvas.svg(destination, graphics="mixed", raster_dpi=192), Output)
    assert_type(composite.encode("pdf", raster_dpi=192), bytes)
    book = Pages([plot, output, composite, canvas])
    meta = DocumentMetadata(title="Run 12", keywords=["rain", "soil"], creation_time=Timestamp.from_unix(1))
    assert_type(book.encode("pdf", text="outline", graphics="mixed", metadata=meta), bytes)
    assert_type(plot.pdf(destination, text="embedded", metadata=meta), Output)
    output.encode("svg", metadata=meta)  # type: ignore[call-overload]
    assert_type(book.bookmark(0, "First").bookmark(1, Text.math("x")), Pages)
    from lichtung_plot.output import PageSnapshot
    from lichtung_plot.recipe import LayoutTarget, Recipe
    assert_type(book.get_recipe(), Recipe)
    assert_type(book.page("detail"), PageSnapshot)
    assert_type(book.replace(0, book.page(1)), Pages)
    assert_type(book.page(0).render(), Output)
    timed = TimedOutput(output, Duration(1))
    frames = Frames([(plot, 0.20), (canvas, 0.35)])
    assert_type(frames.push(composite, 1, name="detail"), Frames)
    assert_type(frames.push(frames.frame("detail")).replace(0, timed), Frames)
    assert_type(frames.push(book.page(1), 2), Frames)
    assert_type(frames.frame("detail"), ConfiguredFrame | TimedOutput)
    assert_type(frames.replace(1, output, duration=timed.duration), Frames)
    assert_type(frames.domains("per_frame").layout("per_frame").render(), tuple[TimedOutput, ...])
    assert_type(frames.render()[0].duration_ns, int)
    assert_type(frames.frame(0).duration_fraction, Fraction)
    assert_type(TimedOutput(output, Fraction(1, 30)).duration_fraction, Fraction)
    assert_type(frames.replace(0, plot, duration=Fraction(1, 30)), Frames)
    assert_type(frames.mp4(destination, fps=Fraction(30000, 1001)), None)
    assert_type(frames.write_to(BytesIO(), "apng", loop_count=3), None)
    assert_type(frames.encode("zip", image="svg"), bytes)
    assert_type(frames.mp4(destination, fps=20), None)
    assert_type(frames.html(destination, playback="video", video="webm"), None)
    assert_type(LayoutTarget.frame("1"), LayoutTarget)
    assert_type(frames.get_recipe().set_output(action="animation", output=destination, device="gif", loop_count=0), Recipe)
    frames.encode("mp4", loop_count=1)  # type: ignore[call-overload]
    frames.encode("avif", primary=1)  # type: ignore[call-overload]
    frames.encode("html", playback="frames", video="mp4")  # type: ignore[call-overload]
    frames.domains("fixed")  # type: ignore[arg-type]
    assert_type(LayoutTarget.page(2), LayoutTarget)
    assert_type(book.bookmarks(), tuple[PdfBookmark, ...])
    assert_type(book.bookmarks()[0].title, Text)
    assert_type(book.bookmarks()[0].logical_title, str)
    assert_type(book.clear_bookmarks(), Pages)
    from lichtung_plot.errors import OperationError, SequencePartial
    assert_type(book.archive(destination), None)
    assert_type(book.archive(destination, format="png", scale=1), None)
    assert_type(book.archive(destination, format="svg", preserve_text=True), None)
    assert_type(book.encode("zip", image="png", width=210), bytes)
    assert_type(book.write_to(BytesIO(), "zip", image="pdf", metadata=meta), None)
    assert_type(book.save_with(destination, "zip", image="pictex", mode="pure"), None)
    assert_type(book.write_sequence(iter([destination]), "png", scale=1), None)
    book.archive(destination, image="svg")  # type: ignore[call-overload]
    book.archive(destination, format="svg", scale=1)  # type: ignore[call-overload]
    book.encode("zip", image="zip")  # type: ignore[call-overload]
    book.write_to(BytesIO(), "zip", preserve_text=True)  # type: ignore[call-overload]
    book.save_with(destination, "zip", image="png", text="outline")  # type: ignore[call-overload]
    book.write_sequence([destination], "zip")  # type: ignore[call-overload]
    try:
        book.write_sequence([destination], "svg")
    except OperationError as exc:
        effect = exc.effect
        if isinstance(effect, SequencePartial):
            assert_type(effect.installed, tuple[Path, ...])
            assert_type(effect.failed_index, int)
            assert_type(effect.failed_path, Path)
    assert_type(plot.pgf(destination, text="document", graphics="vector_only"), Output)
    assert_type(composite.pgf_bundle(destination, raster_dpi=192), Output)
    assert_type(canvas.save_with(destination, "pgf", text="outline"), Output)
    assert_type(output.write_to(BytesIO(), "pgf_bundle", text="document"), Output)
    assert_type(output.encode("pgf", graphics="mixed"), bytes)
    assert_type(plot.get_recipe().set_output(action="image", device="pgf_bundle", output=destination, text="document"), Recipe)
    plot.get_recipe().set_output(action="image", device="pgf", output=destination, text="embedded")  # type: ignore[call-overload]
    output.encode("pgf", text="embedded")  # type: ignore[call-overload]
    canvas.save_with(destination, "pgf_bundle", metadata=meta)  # type: ignore[call-overload]
    composite.write_to(BytesIO(), "pgf", width=512)  # type: ignore[call-overload]
    book.encode("pgf_bundle")  # type: ignore[call-overload]
    assert_type(book.encode("zip", image="pgf", text="document"), bytes)
    assert_type(book.write_sequence([destination], "pgf_bundle", graphics="mixed"), None)
    book.encode("zip", image="pgf", text="embedded")  # type: ignore[call-overload]
    assert_type(book.encode("pdf", graphics="mixed"), bytes)
    assert_type(book.write_to(BytesIO(), "pdf"), None)
    assert_type(book.pdf(destination), None)
    assert_type(book.get_recipe().set_output(action="pages", output=destination, device="pictex", mode="pure"), Recipe)
    plot.get_recipe().set_output(action="image", output=destination, device="pictex", text="outline")  # type: ignore[call-overload]
    assert_type(plot.encode("pictex", text="document"), bytes)
    assert_type(output.save_with(destination, "pictex", mode="pure"), Output)
    assert_type(composite.write_to(BytesIO(), "pictex", mode="color_package"), Output)
    assert_type(book.save_with(destination, "pictex", text="document"), None)
    assert_type(book.encode("pictex", mode="color_package"), bytes)
    assert_type(book.write_to(BytesIO(), "pictex"), None)
    output.encode("pictex", text="outline")  # type: ignore[call-overload]
    plot.encode("pictex", mode="rgb")  # type: ignore[call-overload]
    canvas.encode("pictex", graphics="mixed")  # type: ignore[call-overload]
    book.write_to(BytesIO(), "pictex", dpi=96)  # type: ignore[call-overload]
    book.encode("pdf", mode="pure")  # type: ignore[call-overload]
    assert_type(book.tiff(destination, compression="lzw"), None)
    assert_type(output.webp(destination, lossless=True), Output)
    assert_type(composite.jpeg(destination, quality=85), Output)
    assert_type(composite.gif("image", palette="exact", scale=1), Output)
    assert_type(canvas.write_to(BytesIO(), "tiff", compression="deflate", dpi=144), Output)
    plot.encode("jpeg", lossless=True)  # type: ignore[call-overload]
    book.encode("tiff", compression="rle")  # type: ignore[call-overload]
    book.encode("png")  # type: ignore[call-overload]
    assert_type(composite.write_to(BytesIO(), "svg"), Output)
    assert_type(canvas.pixels(), PixelBuffer)
    pixels = composite.pixels(pixel_format="premultiplied_rgba8")
    assert_type(pixels.view, memoryview)
    assert_type(pixels.stride, int)
    assert_type(output.pixels_into(bytearray(400),width=10,height=10), None)
    assert_type(ImageAsset.from_pixels(pixels), ImageAsset)

    # Scatter must not inherit setters for another scientific capability.
    plot.line_alpha(None)  # type: ignore[attr-defined]


def point_label_contract(sc: Scatter, line: Line, bar: Bar, terms: list[str | Text | None]) -> None:
    from lichtung_plot import col
    from lichtung_plot.data import DataRole, TextValues
    from lichtung_plot.elements import PointLabels

    rule = LabelRepel(
        direction="x", box_padding_px=2.0, point_padding_px=1.0, min_leader_px=6.0,
        max_iterations=100, seed=7, max_overlaps=1, failure="hide",
        leader=Stroke(Color(1, 2, 3), width=0.75), leader_arrow=ArrowStyle.filled(),
    )
    assert_type(rule.copy_with(direction="y", leader=False, leader_arrow=None), LabelRepel)
    assert_type(sc.labels_at(col["eq"], syntax="math", repel=rule).labels_at(terms, repel=None), Scatter)
    sc.labels_at([Text("x"), None, "y"])
    assert_type(line.point_layer(x=[0], y=[1], labels_at=["x"], label_repel=rule), Line)
    LabelRepel(direction="diagonal")  # type: ignore[arg-type]
    LabelRepel(failure="ignore")  # type: ignore[arg-type]
    rule.copy_with(max_iterations="10")  # type: ignore[arg-type]
    raw = sc.data(DataRole.LABELS).value
    if isinstance(raw, TextValues):
        assert_type(raw[0], Text | None)
        assert_type(line.point_layer(x=[0], y=[1], labels_at=raw, label_alpha=.5), Line)
        raw[0] = Text("new")  # type: ignore[index]
    assert_type(line.point_layer(x=[0], y=[1], facet="B"), Line)
    assert_type(line.point_layer(x=[0], y=[1], target="all"), Line)
    point_selection = line.select_panels()
    assert_type(line.point_layer(x=[0], y=[1], target=point_selection), Line)
    assert_type(bar.point_layer(category=["a"], value=[1.0], target=point_selection), Bar)
    assert_type(line.point_layer(x=[0], y=[1], split=["A"]), Line)
    assert_type(line.point_layer(x=[0], y=[1], split_row="r", split_column="c"), Line)
    layer = line.read_element(line.element_ref(0))
    options = layer.get_point_labels()
    assert_type(options, PointLabels | None)
    if options is not None:
        assert_type(options.repel, LabelRepel | None)
    report = sc.layout_report()
    assert_type(report.label_repels, tuple[LabelRepelReport, ...])
    item = report.label_repels[0]
    assert_type(item.reference, ElementRef)
    assert_type(item.hide_reason, LabelHideReason | None)
    assert_type(item.conflicts, tuple[LabelConflict, ...])
    assert_type(item.conflicts[0].reference, ElementRef | None)
    if isinstance(layer, Layer):
        assert_type(layer.get_point_target(), FacetCell | Literal["all"] | tuple[PanelPath, ...] | None)
        assert_type(layer.get_annotation_target(), FacetCell | Literal["all"] | tuple[PanelPath, ...] | None)
        assert_type(layer.get_point_split(), FacetBinding | None)
    sc.labels_at(["x"], syntax="auto")  # type: ignore[arg-type]
    sc.labels_at([12])  # type: ignore[arg-type]
    line.labels_at(terms)  # type: ignore[attr-defined]
    line.point_layer(x=[0], y=[1], labels=["x"], labels_at=["y"])  # type: ignore[call-overload]


def series_key_contract(sc: Scatter, line: Line) -> None:
    from typing import Literal
    from lichtung_plot.plots import LinePath

    assert_type(sc.series_key("samples").series_key(False), Scatter)
    assert_type(line.series_key(Text.math("x")).series_key(None), Line)
    assert_type(sc.get_series_key(), Text | Literal[False] | None)
    line.overlay(sc, key=sc.get_series_key())
    sc.series_key(True)  # type: ignore[arg-type]
    line.overlay(sc, key=0)  # type: ignore[arg-type]
    LinePath.series_key  # type: ignore[attr-defined]


def component_layout_contract() -> None:
    from lichtung_plot import Element
    from lichtung_plot.errors import AddressRole, FitKind
    from lichtung_plot.layout import (
        BadgeLayout, ComponentFitMiss, ComponentIntrinsicContext, ComponentLayout,
        ComponentMeasureContext, ComponentPlan, Constraints, Requirements,
    )
    class CustomBadge:
        def intrinsic(self, c: ComponentIntrinsicContext) -> Requirements:
            return Requirements(c.child(0).hard, c.child(0).preferred, True)
        def measure(self, c: ComponentMeasureContext, b: Constraints) -> ComponentPlan | ComponentFitMiss:
            assert_type(c.miss(FitKind.CONSTRAINT, "miss"), ComponentFitMiss)
            assert_type(c.check_size((12.0, 8.0)), ComponentFitMiss | None)
            c.miss("constraint", "bad")  # type: ignore[arg-type]
            return c.finish((12.0, 8.0), (c.place(0, (0.0, 0.0)),))
    class BadReturn:
        def intrinsic(self, c: ComponentIntrinsicContext) -> Requirements: return c.child(0)
        def measure(self, c: ComponentMeasureContext, b: Constraints) -> None: return None
    layouts: tuple[ComponentLayout, ComponentLayout] = (BadgeLayout(), CustomBadge())
    group = Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)])
    assert_type(group.layout(layouts[0]).layout(layouts[1]), Element)
    group.layout(BadReturn())  # type: ignore[arg-type]
    ComponentPlan()  # type: ignore[call-arg]
    ComponentFitMiss()  # type: ignore[call-arg]
    _roles: tuple[AddressRole, AddressRole] = (AddressRole.COMPONENT_CHILD, AddressRole.CANVAS_FREE_PANEL)


def structured_panel_contract(scatter: Scatter) -> None:
    from lichtung_plot import coefficient
    from lichtung_plot.data import PanelDraw
    from lichtung_plot.plots import Coefficient

    plot: Coefficient = coefficient(term=["a"], estimate=[1.0], lower=[0.0], upper=[2.0])
    binding = plot.get_estimate_status()
    if binding is not None:
        assert_type(plot.with_estimate_status(binding), Coefficient)
    plot.with_estimate_status("status")  # type: ignore[arg-type]
    draw = PanelDraw.function(
        lambda s: scatter, numeric={"v": "v"},
        text_values={"labels": [Text("x"), None]},
        estimate_status={"status": {"kind": "category", "values": "state", "mapping": [("fit", "estimated")]}},
    )
    assert_type(draw, PanelDraw)
    PanelDraw.function(lambda s: scatter, text_values="labels")  # type: ignore[arg-type]
    PanelDraw.function(lambda s: scatter, estimate_status="status")  # type: ignore[arg-type]


def faceted_contract(line: Line, scatter: Scatter) -> None:
    from lichtung_plot.recipe import Recipe
    from lichtung_plot.stats import RenderWithResults

    import pandas as pd
    from lichtung_plot import bar as bar_ctor, facet_map, scatter as scatter_ctor
    from lichtung_plot.data import PanelDraw, PanelRole
    from lichtung_plot.layout import FacetVars

    fields = FacetVars.nested("region", "site")
    draw = PanelDraw.function(lambda s: line, numeric={"m": "mass"})
    recipe = line.get_recipe()
    native = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    assert_type(native, PanelDraw)
    PanelDraw.recipe(recipe, bind={"data": "data"})  # type: ignore[dict-item]
    assert_type(scatter.facet_row(["a"]).map_facets(scatter_ctor), Faceted)
    assert_type(scatter.facet_row(["a"]).map_facets(line), Faceted)
    assert_type(facet_map(pd.DataFrame(), row=fields, draw=line), Faceted)
    mapped = facet_map(pd.DataFrame(), row=fields, column="season", draw=native)
    assert_type(mapped.facet_margins(over=["season"], draw=native), Faceted)
    assert_type(mapped.facet_margins(over=["season"], draw=line), Faceted)
    assert_type(mapped.map_facets(native, target="all"), Faceted)
    assert_type(mapped.map_facets(line, target="all", mode="overlay"), Faceted)
    assert_type(mapped.facet_shrink(True), Faceted)
    assert_type(mapped.get_facet_shrink(), bool | None)
    assert_type(mapped.source_rows("id").facet_margins(over=["site"]), Faceted)
    assert_type(mapped.map_facets(draw, target="all", mode="overlay"), Faceted)
    mapped.map_facets(draw, target="all", mode="extra")  # type: ignore[arg-type]
    direct = facet_map(pd.DataFrame(), row=fields, draw=scatter_ctor,
                       draw_options={"x": "t", "y": "v"})
    assert_type(direct, Faceted)
    assert_type(direct.facet_margins(over=["site"], draw=bar_ctor,
                                    draw_options={"category": "site", "samples": "v"}), Faceted)
    assert_type(FacetLayout.row(), FacetLayout)
    assert_type(FacetLayout.column(), FacetLayout)
    assert_type(FacetLayout.grid(), FacetLayout)
    assert_type(FacetLayout.wrap(columns=2), FacetLayout)

    layout = FacetLayout.wrap(columns=2)
    faceted = facet_series([("A", line), ("B", scatter)], layout=layout)
    assert_type(faceted, Faceted)
    facet_series([(True, line), (FacetKey.raw(("N", "all")), scatter)], layout=layout)
    facet_series([(FacetCell.single(("N", "all")), line)], layout=FacetLayout.column())
    facet_series([(FacetCell.grid("R", "C"), scatter)], layout=FacetLayout.grid())
    facet_series([(("R", "C"), line)], layout=FacetLayout.grid())
    facet_series([(object(), line)], layout=layout)  # type: ignore[list-item]
    assert_type(faceted.copy(), Faceted)
    assert_type(faceted.size(800, 500), Faceted)
    assert_type(faceted.theme(Theme.publication()).theme(None), Faceted)
    assert_type(faceted.default_theme(Theme.nature()).get_default_theme(), Theme | None)
    assert_type(faceted.get_theme(), Theme | None)
    assert_type(faceted.legend_policy("shared").legend_composition("separate"), Faceted)
    assert_type(faceted.theme_in(Theme.science(), facet="B"), Faceted)
    assert_type(faceted.theme_in(None, target="all"), Faceted)
    selection = faceted.select_panels(row="A", margins=False)
    assert_type(selection, PanelSelection)
    assert_type(faceted.theme_in(Theme.science(), target=selection), Faceted)
    assert_type(faceted.facet_space("by_y_span"), Faceted)
    assert_type(faceted.get_facet_space(), Literal["equal", "by_x_span", "by_y_span", "by_both"])
    assert_type(faceted.facet_empty("keep"), Faceted)
    assert_type(faceted.get_facet_empty(), Literal["drop", "keep"])
    assert_type(faceted.facet_axes("all"), Faceted)
    assert_type(faceted.facet_axes("outer", labels="outer"), Faceted)
    assert_type(faceted.axis_in("x", target=selection, title="x"), Faceted)
    assert_type(faceted.axis_in("right", facet="B", major=[(1.0, "x")]), Faceted)
    assert_type(faceted.facet_scales("free_y"), Faceted)
    assert_type(faceted.facet_order(rows=["B"], columns=["A"]), Faceted)
    assert_type(faceted.text_annotation(TextPosition.axes(0.5, 0.5), "note", target=selection), Faceted)
    assert_type(faceted.guide_vertical(1.0, target=selection), Faceted)
    assert_type(faceted.guide_horizontal(1.0, target="all"), Faceted)
    assert_type(faceted.guide_horizontal(1.0, target=selection), Faceted)
    assert_type(faceted.guide_segment(0.0, 0.0, 1.0, 1.0, target=selection), Faceted)
    assert_type(faceted.guide_line((0.0, 0.0), slope=1.0, target=selection), Faceted)
    assert_type(faceted.guide_x_band(0.0, 1.0, target=selection), Faceted)
    assert_type(faceted.guide_y_band(0.0, 1.0, target=selection), Faceted)
    assert_type(PanelPath.root().facet("A"), PanelPath)
    ref = faceted.element_ref(panel=PanelPath.root().facet("A"))
    assert_type(ref, ElementRef)
    assert_type(faceted.elements(panel=PanelPath.root().facet("A")), tuple[ElementRef, ...])
    assert_type(faceted.element_info(ref), ElementInfo)
    assert_type(faceted.element_properties(ref), ElementProperties)
    assert_type(faceted.read_element(ref), Layer | Element)
    assert_type(faceted.edit_elements(ref, visible=False), Faceted)
    assert_type(faceted.move_elements(ref, to="above"), Faceted)
    assert_type(faceted.remove_elements(ref), Faceted)
    assert_type(faceted.replace_element(ref, Element.rect(0.0, 0.0, 1.0, 1.0)), Faceted)
    assert_type(faceted.data_roles(panel=PanelPath.root().facet("A")), tuple[DataRoleInfo, ...])
    assert_type(faceted.data(DataRole.X), DataValue)
    assert_type(faceted.compose([]), Composite)
    assert_type(compose(faceted, []), Composite)
    assert_type(CompositionPlan(faceted, []), CompositionPlan)
    canvas = Canvas.grid(1, 1).panel(0, 0, faceted)
    assert_type(canvas, Canvas)
    free = Canvas.free().panel(faceted, rect=(0., 0., 0.5, 1.0))
    assert_type(free, Canvas)
    assert_type(free.replace_free_panel("f", faceted), Canvas)
    Placement(faceted, at=(0., 0.))  # type: ignore[arg-type]
    free.panel(faceted, at=(0., 0.))  # type: ignore[call-overload]
    facet_line = line.facet_order(rows=["B", "A"])
    assert_type(facet_line, Line)
    assert_type(facet_line.facet_empty("keep"), Line)
    assert_type(facet_line.get_facet_empty(), Literal["drop", "keep"])
    assert_type(TextPosition.axes(0.5, 0.5), TextPosition)
    assert_type(facet_line.theme_in(Theme.science(), facet="A"), Line)
    assert_type(facet_line.theme_in(None, target="all"), Line)
    line_selection = facet_line.select_panels(row="A")
    assert_type(line_selection, PanelSelection)
    assert_type(facet_line.theme_in(Theme.science(), target=line_selection), Line)
    assert_type(facet_line.axis_in("x", target=line_selection, title="x"), Line)
    assert_type(
        facet_line.component(Element.rect(0.0, 0.0, 12.0, 8.0), side="right", target=line_selection),
        Line,
    )
    assert_type(facet_line.component(GridLines.major(Axis.from_panel(PanelPath.root(), "x")), facet="B"), Line)
    assert_type(facet_line.inset(line, rect=(0.0, 0.0, 0.5, 0.5), facet="A"), Line)
    assert_type(facet_line.inset(line, rect=(0.0, 0.0, 0.5, 0.5), target=line_selection), Line)
    assert_type(facet_line.facet_space("by_x_span"), Line)
    assert_type(facet_line.get_facet_space(), Literal["equal", "by_x_span", "by_y_span", "by_both"])
    assert_type(facet_line.facet_shrink(False), Line)
    assert_type(facet_line.get_facet_shrink(), bool | None)
    assert_type(facet_line.facet_axes("outer", labels="outer"), Line)
    assert_type(facet_line.get_theme_in(PanelPath.root().facet("A")), Theme | None)
    path = PanelPath.root().facet("B")
    panel = faceted.get_panel(path)
    assert_type(panel, Plot)
    assert_type(faceted.replace_panel(path, panel), Faceted)
    assert_type(faceted.get_recipe(), Recipe)
    assert_type(faceted.get_recipe(scope="style"), Recipe)
    assert_type(faceted.apply_style(faceted.recipe("style.toml", scope="style")), Faceted)
    assert_type(faceted.recipe("faceted.toml"), Recipe)
    assert_type(
        faceted.get_recipe().build({}),
        Theme | Plot | Canvas | Faceted | CompositionPlan | Pages | Frames,
    )
    assert_type(faceted.preflight(), None)
    assert_type(faceted.layout_report(), LayoutReport)
    assert_type(faceted.render(), Output)
    assert_type(faceted.render_for_picking(), PickFrame)
    assert_type(faceted.render_with_results(), RenderWithResults)
    assert_type(faceted.save_with("faceted.svg", "svg"), Output)
    assert_type(faceted.encode("svg"), bytes)
    assert_type(faceted.write_to(BytesIO(), "svg"), Output)
    assert_type(faceted.pixels(), PixelBuffer)
    assert_type(faceted.svg("faceted.svg"), Output)
    assert_type(faceted.png("faceted.png"), Output)
    assert_type(faceted.png_preview("faceted.png"), Output)
    assert_type(faceted.pixels_into(bytearray(16), width=2, height=2), None)
    facet_series([("A", line)], layout="row")  # type: ignore[arg-type]
    FacetLayout.wrap(columns="2")  # type: ignore[arg-type]
    faceted.facet_space("bad")  # type: ignore[arg-type]
    faceted.facet_shrink(1)  # type: ignore[arg-type]
    faceted.facet_axes("bad")  # type: ignore[arg-type]
    facet_line.facet_space("bad")  # type: ignore[arg-type]
    facet_line.facet_shrink(1)  # type: ignore[arg-type]
    facet_line.facet_axes("bad")  # type: ignore[arg-type]
    PanelSelection()  # type: ignore[call-arg]


def layout_policy_contract() -> None:
    sequence = PanelTagSequence.lower_alpha(
        prefix="(", suffix=")", start=2,
        direction=ReadingDirection.RIGHT_TO_LEFT,
        nested=TagNesting.RESTART,
    )
    assert_type(sequence, PanelTagSequence)
    assert_type(PanelTagSequence.upper_alpha(), PanelTagSequence)
    assert_type(PanelTagSequence.decimal(), PanelTagSequence)
    assert_type(PanelTagSequence.lower_roman(), PanelTagSequence)
    assert_type(PanelTagSequence.upper_roman(), PanelTagSequence)
    assert_type(sequence.kind, Literal["lower_alpha", "upper_alpha", "decimal", "lower_roman", "upper_roman"])
    assert_type(sequence.start, int)
    assert_type(sequence.prefix, str)
    assert_type(sequence.suffix, str)
    assert_type(sequence.direction, ReadingDirection)
    assert_type(sequence.nested, TagNesting)
    PanelTagSequence.lower_alpha(direction="bad")  # type: ignore[arg-type]
    PanelTagSequence.lower_alpha(nested="bad")  # type: ignore[arg-type]

    page = Canvas.grid(1, 2).size(600, 300)
    assert_type(page.auto_panel_tags(sequence), Canvas)
    assert_type(page.auto_panel_tags(None), Canvas)
    assert_type(page.get_auto_panel_tags(), PanelTagSequence | None)
    assert_type(page.collect_axes("y"), Canvas)
    assert_type(page.collect_axes(CollectAxes.BOTH), Canvas)
    assert_type(page.get_collect_axes(), CollectAxes)
    assert_type(page.collect_axis_titles("x"), Canvas)
    assert_type(page.collect_axis_titles(CollectAxes.BOTH), Canvas)
    assert_type(page.get_collect_axis_titles(), CollectAxes)
    page.auto_panel_tags("bad")  # type: ignore[arg-type]
    page.collect_axes("diagonal")  # type: ignore[arg-type]
    page.collect_axis_titles(2)  # type: ignore[arg-type]

    report = page.layout_report()
    assert_type(report.nodes[0].panel_tag, Text | None)
    assert_type(report.axis_collections, tuple[AxisCollection, ...])
    collection = report.axis_collections[0]
    assert_type(collection.axis, AxisRef)
    assert_type(collection.kind, AxisCollectionKind)
    assert_type(collection.owner, PanelPath)
    assert_type(collection.members, tuple[PanelPath, ...])


def publication_page_contract(output: Output) -> None:
    page = output.publication_page()
    assert_type(page, PublicationPage)
    assert_type(page.items, tuple[PublicationItem, ...])
    for item in page.items:
        if item.kind == "fill":
            assert_type(item.paint.opaque_srgb8, tuple[int, int, int] | None)
            assert_type(item.path.verbs(), tuple[PathVerb, ...])
            item.rule = "evenodd"  # type: ignore[misc]
        elif item.kind == "glyph_run":
            assert_type(item.font.embedding_bytes, bytes | None)
            assert_type(item.glyphs[0].cluster, int)
        elif item.kind == "image":
            assert_type(item.image.decode_srgba8(), tuple[int, int, bytes])

    from lichtung_plot.style import OpaqueColor

    spec = PublicationSpec.nature(1)
    assert_type(spec.dpi, float | None)
    assert_type(spec.raster_width_px, int | None)
    assert_type(spec.matte, OpaqueColor | None)
    assert_type(spec.transparent, bool)
    assert_type(spec.copy_with(dpi=300.5, transparent=True, matte=Color(1, 2, 3)), PublicationSpec)
    assert_type(spec.copy_with(raster_width_px=750, matte=OpaqueColor(1, 2, 3)), PublicationSpec)
    assert_type(spec.copy_with(dpi=None, raster_width_px=None, matte=None), PublicationSpec)
    spec.copy_with(dpi=300, raster_width_px=1051)  # type: ignore[call-overload]
    spec.copy_with(matte="#FFFFFF")  # type: ignore[call-overload]
    assert_type(spec, PublicationSpec)
    assert_type(spec.preset, Literal["nature", "science", "chi", "custom"])
    assert_type(spec.columns, int | None)
    assert_type(spec.width_mm, float)
    assert_type(spec.width_in, float)
    assert_type(spec.max_height_mm, float | None)
    assert_type(PublicationSpec.science(2), PublicationSpec)
    assert_type(PublicationSpec.chi(1), PublicationSpec)
    assert_type(PublicationSpec.custom(100.0), PublicationSpec)
    report = output.publication_report(spec)
    assert_type(report, PublicationReport)
    assert_type(report.spec, PublicationSpec)
    assert_type(report.sample_width_px, int | None)
    assert_type(report.sample_height_px, int | None)
    assert_type(report.non_opaque_pixel_count, int | None)
    assert_type(report.max_pixel_contrast, float | None)
    coverage = report.local_coverage("text_contrast")
    assert_type(coverage, PublicationCoverage | None)
    if coverage:
        assert_type(coverage.measured, int)
        assert_type(coverage.partial, int)
        assert_type(coverage.unknown, int)
        assert_type(coverage.disabled, int)
    assert_type(report.source_width_mm, float)
    assert_type(report.source_height_mm, float)
    assert_type(report.final_height_mm, float)
    assert_type(report.scale, float)
    assert_type(report.min_text_pt, float | None)
    assert_type(report.max_text_pt, float | None)
    assert_type(report.text_run_count, int)
    assert_type(report.ordinary_text_min_pt, float | None)
    assert_type(report.ordinary_text_max_pt, float | None)
    assert_type(report.panel_tag_min_pt, float | None)
    assert_type(report.panel_tag_max_pt, float | None)
    assert_type(report.panel_tag_count, int)
    assert_type(report.math_run_count, int)
    assert_type(report.min_stroke_pt, float | None)
    assert_type(report.max_stroke_pt, float | None)
    assert_type(report.stroke_count, int)
    assert_type(report.min_raster_dpi, float | None)
    assert_type(report.max_raster_dpi, float | None)
    assert_type(report.raster_image_count, int)
    assert_type(report.external_svg_count, int)
    assert_type(report.min_marker_pt, float | None)
    assert_type(report.max_marker_pt, float | None)
    assert_type(report.marker_count, int)
    assert_type(report.font_count, int)
    assert_type(report.embeddable_font_count, int)
    assert_type(report.subsettable_font_count, int)
    assert_type(report.findings, tuple[PublicationFinding, ...])
    assert_type(report.has_warnings, bool)
    assert_type(report.has_limitations, bool)
    if report.findings:
        finding = report.findings[0]
        assert_type(finding.severity, Literal["warning", "advisory", "limitation"])
        assert_type(finding.check, Literal[
            "height", "text_size", "panel_tag", "math_text", "stroke_width", "marker_size",
            "text_contrast", "mark_contrast", "mark_visibility", "color_scale",
            "color_separation", "guide_match", "raster_resolution", "font_embedding",
            "transform", "clipping", "path_classification", "unknown_role", "external_svg",
        ])
        assert_type(finding.measured, float | None)
        assert_type(finding.unit, Literal["mm", "pt", "ppi", "ratio", "oklab"] | None)
        assert_type(finding.message, str)
        assert_type(finding.affected, int | None)
        assert_type(finding.checked, int | None)
        assert_type(finding.reason, str | None)
        site = finding.site
        assert_type(site, PublicationSite | None)
        if site:
            assert_type(site.panel, PanelPath | None)
            assert_type(site.layer, LayerSlot | int | None)
            assert_type(site.placement, int | None)
            assert_type(site.position_css_px, tuple[float, float])
    report.scale = 1.0  # type: ignore[misc]
    spec.width_mm = 90.0  # type: ignore[misc]


def scientific_units_contract(plot: Line, info: DataRoleInfo) -> None:
    from lichtung_plot.units import Converter, Equivalency, Quantity, Unit, UnitRegistry, UnitTarget

    scope = UnitRegistry.standard().define("lab_step", Quantity(0.5, "mm"))
    assert_type(scope.parse("lab_step"), Unit)
    assert_type(Unit("kg").mul("m").div(Unit("s").pow(2)), Unit)
    assert_type(Unit("V").div(Unit("Hz").pow((1, 2))).dimension, dict[str, tuple[int, int]])
    assert_type(Unit("nm").converter_to("Hz", equivalency=Equivalency.spectral()), Converter)
    assert_type(Quantity(3.6, "km/h").to("m/s").value, float)
    pin = PlacePoint.project((Quantity(10, "mm"), Quantity(5, "mm")), panel=PanelPath.root())
    assert_type(pin.projected_units, tuple[Unit | None, Unit | None])
    assert_type(PlacePoint.project((Quantity(10, "mm"), "site")), PlacePoint)
    assert_type(PlacePoint.project((1., Quantity(5, "mm"))), PlacePoint)
    PlacePoint.project((Unit("mm"), 5.))  # type: ignore[arg-type]
    group = Frames([(plot.copy().y_unit("mm").y_target_unit("cm"), 0.2)])
    group.push(plot.copy().y_unit("cm"), 0.35)
    assert_type(group.domains("shared").render(), tuple[TimedOutput, ...])
    assert_type(plot.x_unit("s").y_unit(scope.parse("lab_step")).y_target_unit("mm"), Line)
    assert_type(plot.x_limits(Quantity(0, "s"), Quantity(500, "ms")), Line)
    assert_type(plot.get_y_unit(), Unit | None)
    assert_type(plot.get_y_target_unit(), UnitTarget | None)
    assert_type(plot.get_x_unit_declaration(), str | None)
    assert_type(plot.y_target_unit(UnitTarget.automatic(domain="visible")).y_unit(None), Line)
    assert_type(info.unit, Unit | None)
    assert_type(info.domains[0].components[0].unit, Unit | None)
    column = plot.data(DataRole.Y).numeric()
    assert_type(column.unit, Unit | None)
    assert_type(column.converted("mm"), NumericValues)
    relation = Equivalency.spectral()
    assert_type(column.converted("Hz", equivalency=relation), NumericValues)
    assert_type(plot.x_target_unit("Hz", equivalency=relation), Line)
    assert_type(plot.y_target_unit(Unit("Hz"), equivalency=relation), Line)
    assert_type(plot.get_x_equivalency(), Equivalency | None)
    assert_type(plot.get_y_equivalency(), Equivalency | None)
    plot.x_target_unit("Hz", equivalency="spectral")  # type: ignore[arg-type]
    if column.unit is not None:
        assert_type(column.unit.expression, str)
    panel = plot.render().layout_report().nodes[0]
    assert_type(panel.y_unit, Unit | None)
    assert_type(panel.y_physical_limits, tuple[float, float] | None)
    plot.y_unit(UnitTarget.automatic())  # type: ignore[arg-type]
    UnitTarget.automatic(domain="viewport")  # type: ignore[arg-type]
    Unit("m").pow(0.5)  # type: ignore[arg-type]
    Quantity(2, UnitTarget.fixed("s"))  # type: ignore[arg-type]


def logarithmic_measurement_contract() -> None:
    from lichtung_plot.units import LogKind, Measurement, Quantity, QuantityKind, Unit

    pressure = Unit.log_level("SPL", Quantity(20, "µPa"), kind="rms_sound_pressure")
    assert_type(pressure.log_kind, LogKind | None)
    assert_type(pressure.reference, Quantity | None)
    assert_type(Unit.log_ratio("dB", "amplitude"), Unit)
    assert_type(Unit("strain").kind, QuantityKind)
    metadata = assert_type(Unit("mm").to_arrow_metadata(), str)
    assert_type(Unit.from_arrow_metadata(metadata), Unit)
    assert_type(Unit("kBd").family, str | None)
    assert_type(Unit("inHg_0C").contexts, dict[str, str])
    assert_type(Unit("m_e").symbolic_factors, dict[str, tuple[int, int]])
    record = Unit("m_e").measurements["CODATA-2022:m_e"]
    assert_type(record, Measurement)
    assert_type(record.exponent, tuple[int, int])
    assert_type(record.nominal, str)
    record.nominal = "0"  # type: ignore[misc]
    converter = pressure.converter_to("Pa")
    assert_type(converter.derivative(0.), float)
    assert_type(converter.propagate_uncertainty(0., 0.1), float)
    assert_type(converter.convert_density(0., 0.1), float)
    assert_type(converter.convert_bin_density((-1., 1.), 0.1), float)
    Unit.log_ratio("dB", "voltage")  # type: ignore[arg-type]
    Unit.log_level("SPL", 20., "rms_sound_pressure")  # type: ignore[arg-type]


def elapsed_time_contract(plot: Line, info: DataRoleInfo) -> None:
    from lichtung_plot.data import AxisValueType, CfTimeReference
    from lichtung_plot.units import Quantity, Unit

    elapsed = Duration.from_unit(1, Unit("ms"))
    assert_type(elapsed, Duration)
    assert_type(Duration.from_ratio(1, 3, "s"), Duration)
    assert_type(elapsed.whole_units("ns"), int)
    assert_type(elapsed.to_quantity(Unit("s")), Quantity)
    assert_type(Quantity(1, "ms").to_duration(), Duration)
    ref = CfTimeReference("ns since 2000-01-01", calendar="gregorian")
    assert_type(ref.unit, Unit)
    assert_type(ref.epoch, Timestamp)
    assert_type(ref.encode_integer(ref.decode_integer(2**63)), int)
    assert_type(ref.encode(ref.decode_ratio(3, 2)), float)
    times = TimeValues.from_cf("clock", [0, 1.5, None], ref)
    assert_type(times.cf_reference, CfTimeReference | None)
    assert_type(TimeValues.from_cf("t", [1], units=ref.units, time_scale="unix"), TimeValues)
    assert_type(info.cf_reference, CfTimeReference | None)
    assert_type(info.domains[0].components[0].cf_reference, CfTimeReference | None)
    requirement = plot.get_recipe().bindings()[0].requirements[0]
    assert_type(requirement.temporal_type, AxisValueType | None)
    assert_type(requirement.cf_reference, CfTimeReference | None)
    Duration.from_unit(0.5, "ms")  # type: ignore[arg-type]
    Duration.from_ratio(1, 0.5, "ms")  # type: ignore[arg-type]
    TimeValues.from_cf("clock", [1], ref, calendar="julian")  # type: ignore[call-overload]

def secondary_measurements(plot: Scatter) -> None:
    from lichtung_plot.coordinates import SecondaryAxis, UnitTransform
    from lichtung_plot.units import Equivalency, Quantity, Unit, UnitTarget
    eq = Equivalency.spectral()
    opts = AxisOptions(unit=Unit("nm"), target_unit="Hz", equivalency=eq)
    assert_type(opts.target_unit, UnitTarget | None)
    plot.secondary_axis("right", independent=opts)
    plot.secondary_axis("top", unit="Hz", equivalency=eq)
    plot.secondary_axis("left", factor=1.8, offset=32., result_unit="°F")
    plot.axis_in(AxisRef.secondary("right", 0), target_unit="nm")
    sec = plot.get_secondary_axis(AxisRef.secondary("right", 0))
    assert_type(sec, SecondaryAxis)
    assert_type(sec.independent, AxisOptions | None)
    assert_type(sec.transform, UnitTransform | None)
    assert_type(sec.result_unit, Unit | None)
    assert_type(sec.equivalency, Equivalency | None)
    ruler = Axis.left(window=(Quantity(1., "mm"), Quantity(1., "cm")), target_unit="m", format=".1f")
    assert_type(ruler.get_options().unit, Unit | None)
    # Ergonomic shorthand typing contracts across Tiers 1-3.
    from lichtung_plot.elements import PixelData
    from lichtung_plot.scales import (
        AccentPalette, CategoricalColorMap, ColorStop, ComponentColorScale,
        DivergingGradient, QualitativePalette, SequentialGradient,
    )
    from lichtung_plot.style import OpaqueColor, PaintStop, PathEffect
    from lichtung_plot.theme import (
        OutlineTheme, PointOutlineTheme, SolidStrokeTheme, StrokeTheme, SurfaceTheme,
    )
    from lichtung_plot.layout import RelativeSpacing

    pal = QualitativePalette.named("okabe_ito")
    cmap = CategoricalColorMap([("A", "#1f77b4"), ("B", OpaqueColor(1, 2, 3))])
    grad = SequentialGradient([(0.0, "#112233"), (1.0, "css:white")])
    dgrad = DivergingGradient([(0.0, "#2166ac"), (0.5, "#f7f7f7"), (1.0, "#b2182b")])
    assert_type(plot.categorical_color_scale(pal).categorical_color_scale(cmap), Scatter)
    assert_type(plot.continuous_color_scale(grad), Scatter)
    plot.continuous_color_scale(dgrad)  # type: ignore[arg-type]
    assert_type(PixelData.scalar([[0.0, 1.0]], color_scale=grad, missing_color="#cccccc"), PixelData)
    PixelData.scalar([[0.0, 1.0]], color_scale=dgrad)  # type: ignore[arg-type]
    assert_type(ContinuousColorScale.sequential(gradient=grad, domain=(0.0, 1.0)), ContinuousColorScale)
    assert_type(ContinuousColorScale.diverging(0.0, gradient=dgrad, domain=(-1.0, 1.0)), ContinuousColorScale)
    assert_type(ComponentColorScale.table([["#000000", "#ffffff"]], domains=((0.0, 1.0), None)), ComponentColorScale)
    assert_type(LegendGroup.colorbar(ContinuousColorScale.sequential(), domain=(0.0, 1.0), format=".1f"), LegendGroup)
    assert_type(plot.point_color("#1f77b4").point_color(colors=["#112233", "css:crimson"]), Scatter)
    assert_type(plot.guide_horizontal(1.0, color="#112233").guide_x_band(0.0, 1.0, fill="css:gray", color="#222222"), Scatter)
    assert_type(plot.labels_at(["a"], color="css:navy"), Scatter)
    assert_type(plot.x_tick_format(".1f").y_tick_format(".2f").color_label_format(".1f"), Scatter)
    assert_type(AccentPalette(["#112233", "css:crimson"]), AccentPalette)
    assert_type(ColorStop(0.5, "#112233").copy_with(color="css:gold"), ColorStop)
    assert_type(SequentialGradient.light("css:steelblue"), SequentialGradient)
    assert_type(SequentialGradient.dark("#112233"), SequentialGradient)
    assert_type(SequentialGradient.blend(["#112233", "css:white"]), SequentialGradient)
    assert_type(SurfaceTheme(canvas_root="#ffffff", plot_panel="css:whitesmoke"), SurfaceTheme)
    assert_type(StrokeTheme(color="#112233", width=1.0, pattern="solid"), StrokeTheme)
    assert_type(SolidStrokeTheme(color="css:black", width=1.0), SolidStrokeTheme)
    assert_type(OutlineTheme(color="#112233", width=1.0), OutlineTheme)
    assert_type(PointOutlineTheme(color="#ffffff", width_ratio=RelativeSpacing(0.1)), PointOutlineTheme)
    assert_type(PaintStop(0.5, "css:red"), PaintStop)
    assert_type(Paint.solid("#112233"), Paint)
    assert_type(Stroke("#112233", 1.5), Stroke)
    assert_type(PathEffect.shadow("#00000040"), PathEffect)
    assert_type(Element.rect(0.0, 0.0, 1.0, 1.0).fill("#112233").stroke("css:black").point_outline("#ffffff"), Element)
    assert_type(Table.empty(1, 1).column_position_unit(Unit("s")).table_value_format(0, ".1f"), Table)
    PlacePoint.on(RectRef.viewport(), "top_left")
    PlacePoint.on(RectRef.viewport(), "nowhere")  # type: ignore[arg-type]
