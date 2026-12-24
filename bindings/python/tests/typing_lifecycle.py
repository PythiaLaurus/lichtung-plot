"""Static contracts for the installed lifecycle package; these functions do not run."""

from typing import Literal
from typing_extensions import assert_type
from datetime import datetime
from collections.abc import Mapping

from lichtung_plot import Canvas, Color, Element, Faceted, Output, Text, Theme
from lichtung_plot.composition import ImageAsset
from lichtung_plot.coordinates import (
    Axis, AxisOptions, AxisRef, CategoryLabelSelection, DataPosition, TickGeneration, Ticks, TimeTicks,
)
from lichtung_plot.data import BooleanValues, CategoryValues, DataRole, DataRoleInfo, DataValue, Duration, EstimateStatusBinding, IntegerValues, NativeDataValue, NumericValues, PanelData, RawKey, RawKeyValues, TextValues, TimeValues, Timestamp
from lichtung_plot.errors import Diagnostic, DiagnosticKind, Parse, TextSpan
from lichtung_plot.elements import BracketSpec, ElementRef, Path2D, PathText
from lichtung_plot.guides import (
    LegendEdit, LegendRef, LegendSymbol,
)
from lichtung_plot.animation import Frames, TimedOutput
from lichtung_plot.output import (
    PathVerb, PixelBuffer,
)
from lichtung_plot.plots import Line, Scatter
from lichtung_plot.style import Paint
from lichtung_plot.text import (
    FormulaBox, LocalLatex, MathBreaks, MathDirection, TextBounds, TextFrame, TextLayout, TextMetrics, PathFraction, PathTextMetrics, PathTextUnit, TextRun, TextRunKind, TextSyntax, TextTarget,
)
from lichtung_plot.layout import PanelTagSequence, ReadingDirection
from lichtung_plot.layout import PanelPath, PlacePoint, Rect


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
    assert_type(text.measure(bounds=TextBounds(max_width=120)), TextMetrics)
    assert_type(out.text_metrics(TextTarget.element(ref.row_id(42))), TextMetrics)
    out.text_metrics("title")  # type: ignore[arg-type]
    text.measure(bounds=TextLayout())  # type: ignore[arg-type]


def text_frame_contract(theme: Theme, frame: TextFrame) -> None:
    assert_type(frame.fill, Paint | Literal[False] | None)
    assert_type(theme.annotations.text_frame.fill, Paint | None)
    assert_type(frame.copy_with(fill=False, stroke=None), TextFrame)


def text_owner_contract(sc: Scatter, line: Line, text: Text) -> None:
    assert_type(line.line_width_label(text), Line)
    assert_type(sc.point_size_label(text), Scatter)
    sc.get_line_width_label()  # type: ignore[attr-defined]
    line.get_color_label()  # type: ignore[attr-defined]


def axis_panel_contract(times: TimeTicks, start: datetime, end: Timestamp) -> None:
    axis = Axis.right(window=(start, end), major=times)
    assert_type(axis.get_options().generation, TimeTicks)
    assert_type(Ticks.major(Axis.from_panel("hero", "x")), Ticks[None, float, TickGeneration])
    Axis.right(window=(0, 1), major=times)  # type: ignore[arg-type]
    Axis.from_panel("hero", "z")  # type: ignore[arg-type]


def category_axis_contract() -> None:
    groups = RawKeyValues("group", [True, 1, "1"])
    bands = Axis.left(
        values=groups, category_order=("1", True, 1),
        category_label=[(True, "flag"), (1, Text.math("x"))],
        category_labels=CategoryLabelSelection(every=2),
    )
    assert_type(bands.get_category_label(1), Text | None)
    Axis.top(values=groups, category_label={1: "one"})  # type: ignore[call-overload]


def guide_panel_contract(reference: LegendRef, symbol: LegendSymbol) -> None:
    assert_type(LegendEdit.update(reference, symbol=symbol), LegendEdit)
    LegendEdit.update(reference)  # type: ignore[call-overload]
    LegendEdit.update(reference, label=None, symbol=None)  # type: ignore[call-overload]


def point_label_contract(sc: Scatter, line: Line, terms: list[str | Text | None]) -> None:
    assert_type(sc.labels_at(terms), Scatter)
    assert_type(line.point_layer(x=[0], y=[1], labels_at=terms), Line)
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
    from lichtung_plot.data import PanelDraw, PanelRole

    recipe = line.get_recipe()
    draw = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    assert_type(scatter.facet_row(["a"]).map_facets(draw), Faceted)
    PanelDraw.recipe(recipe, bind={"data": "data"})  # type: ignore[dict-item]


def layout_policy_contract(page: Canvas) -> None:
    sequence = PanelTagSequence.lower_alpha(direction=ReadingDirection.RIGHT_TO_LEFT)
    assert_type(page.auto_panel_tags(sequence), Canvas)
    PanelTagSequence.lower_alpha(direction="bad")  # type: ignore[arg-type]


def publication_page_contract(output: Output) -> None:
    for item in output.publication_page().items:
        if item.kind == "fill":
            assert_type(item.path.verbs(), tuple[PathVerb, ...])
            item.rule = "evenodd"  # type: ignore[misc]
        elif item.kind == "glyph_run":
            assert_type(item.font.embedding_bytes, bytes | None)
        elif item.kind == "image":
            assert_type(item.image.decode_srgba8(), tuple[int, int, bytes])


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
    from lichtung_plot.coordinates import UnitTransform
    from lichtung_plot.units import Equivalency

    plot.secondary_axis("top", unit="Hz", equivalency=Equivalency.spectral())
    sec = plot.get_secondary_axis(AxisRef.secondary("top", 0))
    assert_type(sec.transform, UnitTransform | None)
    assert_type(sec.independent, AxisOptions | None)
