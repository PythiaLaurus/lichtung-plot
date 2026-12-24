"""Static checks for calls whose overloads distinguish incompatible inputs."""

from datetime import datetime

from lichtung_plot import Element, Faceted, Output, Text
from lichtung_plot.composition import ImageAsset
from lichtung_plot.coordinates import Axis, TimeTicks
from lichtung_plot.data import (
    CfTimeReference,
    DataRole,
    DataRoleInfo,
    PanelData,
    PanelDraw,
    PanelRole,
    RawKeyValues,
    Timestamp,
    TimeValues,
)
from lichtung_plot.elements import ElementRef
from lichtung_plot.layout import (
    ComponentIntrinsicContext,
    ComponentLayout,
    ComponentMeasureContext,
    Constraints,
    Requirements,
)
from lichtung_plot.output import PathVerb
from lichtung_plot.plots import Line, Scatter
from lichtung_plot.text import FormulaBox
from lichtung_plot.units import Quantity, Unit, UnitTarget
from typing_extensions import assert_type


def panel_roles_require_typed_filters(data: PanelData) -> None:
    assert_type(data.data_roles(role=DataRole.X), tuple[DataRoleInfo, ...])
    data.data_roles(role="x")  # type: ignore[arg-type]


def formula_asset_preserves_aspect_ratio(asset: ImageAsset) -> None:
    assert_type(FormulaBox.from_asset(asset, baseline=8, width=20), FormulaBox)
    FormulaBox.from_asset(asset, baseline=8, width=20, height=10)  # type: ignore[call-overload]


def path_text_has_one_route(plot: Line, route: ElementRef, text: Text) -> None:
    track = {"x": [1, 2], "y": [3, 4]}
    assert_type(plot.pathtext(text=text, data=track, x="x", y="y"), Line)
    plot.pathtext(route, text, data=track, x="x", y="y")  # type: ignore[call-overload]


def time_ticks_require_a_temporal_window(
    times: TimeTicks, start: datetime, end: Timestamp
) -> None:
    axis = Axis.right(window=(start, end), major=times)
    assert_type(axis.get_options().generation, TimeTicks)
    Axis.right(window=(0, 1), major=times)  # type: ignore[arg-type]


def category_labels_cannot_collapse_boolean_and_integer_keys() -> None:
    groups = RawKeyValues("group", [True, 1])
    labels = Axis.top(values=groups, category_label=[(True, "flag"), (1, "one")])
    assert_type(labels.get_category_label(1), Text | None)
    Axis.top(values=groups, category_label={1: "one"})  # type: ignore[call-overload]


def component_measure_requires_a_plan_or_fit_miss(
    group: Element, layout: ComponentLayout
) -> None:
    class MissingPlan:
        def intrinsic(self, c: ComponentIntrinsicContext) -> Requirements:
            return c.child(0)

        def measure(self, c: ComponentMeasureContext, b: Constraints) -> None:
            return None

    assert_type(group.layout(layout), Element)
    group.layout(MissingPlan())  # type: ignore[arg-type]


def facet_recipe_bindings_require_panel_roles(line: Line, scatter: Scatter) -> None:
    recipe = line.get_recipe()
    draw = PanelDraw.recipe(recipe, bind={"data": PanelRole.DATA})
    assert_type(scatter.facet_row(["a"]).map_facets(draw), Faceted)
    PanelDraw.recipe(recipe, bind={"data": "data"})  # type: ignore[dict-item]


def publication_items_narrow_by_kind(output: Output) -> None:
    for item in output.publication_page().items:
        if item.kind == "fill":
            assert_type(item.path.verbs(), tuple[PathVerb, ...])
        elif item.kind == "glyph_run":
            assert_type(item.font.embedding_bytes, bytes | None)


def automatic_unit_selection_is_target_only(plot: Line) -> None:
    target = UnitTarget.automatic()
    assert_type(plot.y_unit("mm").y_target_unit(target), Line)
    plot.y_unit(target)  # type: ignore[arg-type]


def sound_pressure_level_requires_a_measured_reference() -> None:
    reference = Quantity(20, "µPa")
    assert_type(Unit.log_level("SPL", reference, kind="rms_sound_pressure"), Unit)
    Unit.log_level("SPL", 20.0, kind="rms_sound_pressure")  # type: ignore[arg-type]


def cf_time_reference_owns_its_calendar(ref: CfTimeReference) -> None:
    assert_type(TimeValues.from_cf("clock", [1], ref), TimeValues)
    TimeValues.from_cf("clock", [1], ref, calendar="julian")  # type: ignore[call-overload]
