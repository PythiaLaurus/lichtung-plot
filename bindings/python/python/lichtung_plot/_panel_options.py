"""Direct native plot constructor options projected through panel fields."""

from __future__ import annotations

from collections.abc import Callable, Mapping
import inspect
from typing import TYPE_CHECKING, Literal, cast

from ._native import Color, ConfidenceInterval

if TYPE_CHECKING:
    from collections.abc import Sequence
    from ._owners import Plot
    from .data import PanelData

_Kind = Literal["numeric", "category", "axis", "boolean", "id", "baseline"]
_Callback = Callable[["PanelData"], "Plot"]
_Fields = tuple[tuple[str, str, object], ...]

# Only observation-aligned fields belong here. Auxiliary geometry arguments
# go straight to the ordinary constructor, including when supplied as vectors.
_FIELDS: dict[str, dict[str, _Kind]] = {
    "Drawing": {},
    "scatter": {"x": "axis", "y": "axis", "hue": "category"},
    "line": {"x": "axis", "y": "axis", "hue": "category", "group": "category"},
    "step": {"x": "axis", "y": "numeric", "hue": "category", "group": "category"},
    "stairs": {"edges": "axis", "values": "numeric", "baseline": "baseline"},
    "summary_line": {
        "x": "axis", "value": "numeric", "hue": "category", "group": "category",
        "units": "category", "weights": "numeric",
    },
    "stem": {
        "position": "axis", "value": "numeric", "baseline": "baseline",
        "hue": "category", "group": "category",
    },
    "ecdf": {"samples": "numeric", "weights": "numeric", "hue": "category", "group": "category"},
    "dotplot": {"value": "numeric", "weights": "numeric", "hue": "category", "group": "category"},
    "rugplot": {"value": "axis", "hue": "category", "group": "category"},
    "density": {"value": "numeric", "weights": "numeric", "hue": "category", "group": "category"},
    "qq": {"value": "numeric"},
    "point_interval": {
        "category": "category", "estimate": "numeric", "lower": "numeric", "upper": "numeric",
    },
    "errorbar": {"x": "axis", "y": "axis", "hue": "category", "group": "category"},
    "trajectory": {"x": "axis", "y": "numeric", "group": "category", "hue": "category"},
    "partial_dependence": {"grid": "axis", "average": "numeric"},
    "stackplot": {"x": "axis", "value": "numeric", "series": "category"},
    "horizon": {"x": "axis", "value": "numeric", "baseline": "baseline", "group": "category"},
    "area": {
        "x": "axis", "value": "numeric", "baseline": "baseline",
        "hue": "category", "group": "category",
    },
    "ribbon": {
        "x": "axis", "lower": "numeric", "upper": "numeric", "where": "boolean",
        "hue": "category", "group": "category",
    },
    "fill_between": {
        "x": "axis", "first": "numeric", "second": "numeric", "where": "boolean",
        "hue": "category", "group": "category",
    },
    "line_path": {
        "x": "axis", "y": "axis", "group": "category", "hue": "category",
    },
    "interaction": {
        "condition": "category", "estimate": "numeric", "group": "category",
        "lower": "numeric", "upper": "numeric", "hue": "category",
    },
    "coefficient": {
        "term": "category", "estimate": "numeric", "lower": "numeric", "upper": "numeric",
    },
    "forest": {
        "term": "category", "estimate": "numeric", "lower": "numeric", "upper": "numeric",
    },
    "dumbbell": {
        "category": "category", "left": "numeric", "right": "numeric", "group": "category",
    },
    "confusion_matrix": {"true_labels": "category", "predicted_labels": "category", "weights": "numeric"},
    "heatmap": {"x": "category", "y": "category", "fill": "numeric"},
    "bar": {
        "category": "category", "samples": "numeric", "estimate": "numeric",
        "lower": "numeric", "upper": "numeric", "series": "category",
    },
    "horizontal_bar": {
        "category": "category", "samples": "numeric", "estimate": "numeric",
        "lower": "numeric", "upper": "numeric", "series": "category",
    },
    "histogram": {
        "samples": "numeric", "weights": "numeric", "bin_lower": "numeric", "bin_upper": "numeric",
        "bin_height": "numeric", "decade_widths": "numeric",
    },
    "stacked_bar": {"category": "category", "value": "numeric", "series": "category"},
    "stacked_horizontal_bar": {
        "category": "category", "value": "numeric", "series": "category",
    },
    "boxplot": {"category": "category", "value": "numeric", "series": "category"},
    "boxenplot": {"category": "category", "value": "numeric", "series": "category"},
    "violin": {"category": "category", "value": "numeric", "series": "category"},
    "raincloud": {
        "category": "category", "value": "numeric", "series": "category",
        "q1": "numeric", "median": "numeric", "q3": "numeric",
        "hue": "category",
    },
    "covariance_ellipse": {"x": "numeric", "y": "numeric", "group": "category", "weights": "numeric"},
    "data_ellipse": {"x": "numeric", "y": "numeric", "group": "category", "weights": "numeric"},
    "regression": {"x": "numeric", "y": "numeric"},
    "beeswarm": {"category": "category", "value": "numeric", "color": "numeric"},
    "waterfall": {"category": "category", "delta": "numeric"},
    "stage_funnel": {"stage": "category", "value": "numeric", "series": "category"},
}


def _fail(name: str, message: str) -> TypeError:
    return TypeError(f"draw_options for {name}(): {message}")


def _read_field(panel: "PanelData", kind: _Kind, alias: str) -> object:
    if kind == "numeric":
        return panel.numeric(alias)
    if kind == "category":
        return panel.category(alias)
    if kind == "boolean":
        return panel.boolean(alias)
    if kind == "id":
        return panel.id(alias)
    return panel.data[alias]


def constructor_name(draw: object) -> str | None:
    from . import _owners

    return next((key for key in _FIELDS if draw is getattr(_owners, key)), None)


def prepare(
    draw: object, draw_options: object | None,
) -> tuple[_Callback, _Fields] | Plot | None:
    from . import _owners

    name = constructor_name(draw)
    if name is None:
        if draw_options is not None:
            raise TypeError("draw_options requires a direct native constructor")
        return None
    construct = cast("Callable[..., Plot]", draw)
    if draw_options is None:
        options: dict[str, object] = {}
    elif isinstance(draw_options, Mapping):
        options = {}
        for key, value in draw_options.items():
            if not isinstance(key, str):
                raise _fail(name, f"field names must be str, got {type(key).__name__}")
            options[key] = value
    else:
        raise _fail(name, f"expected a mapping or None, got {type(draw_options).__name__}")
    if "data" in options:
        raise _fail(name, "'data' is not accepted; each panel supplies its own projected fields")
    signature = inspect.signature(construct)
    try:
        signature.bind_partial(**options)
    except TypeError as error:
        parameters = ", ".join(signature.parameters)
        raise _fail(name, f"{error}; actual parameters: {parameters}") from None
    if name == "covariance_ellipse" and (
        options.get("center") is not None or options.get("covariance") is not None
    ):
        return construct(**options).default_theme(None)
    if name == "dotplot" and any(options.get(key) is not None for key in (
        "centers", "edges", "counts", "quantile_values", "quantile_probabilities",
    )):
        return construct(**options).default_theme(None)
    if name == "confusion_matrix" and any(
        options.get(key) is not None for key in ("counts", "mass", "proportions")
    ):
        return construct(**options).default_theme(None)
    if name == "Drawing" or (
        name in ("histogram", "raincloud") and options.get("geometry") is not None
    ):
        # No parent observations: keep the independent declaration, but
        # inherit the receiving root's theme like other constructor draws.
        return construct(**options).default_theme(None)
    if name == "heatmap" and "grid" in options:
        if len(options) != 1:
            raise _fail(name, "heatmap requires exactly grid or complete x, y, fill records")

        def grid_draw(panel: "PanelData", collection: object = None) -> "Plot":
            return construct(grid=collection)

        return grid_draw, (("collection", "grid", options["grid"]),)
    pair = {"line_path": ("x_columns", "y_columns"), "scatter": ("x_cells", "y_cells")}.get(name)
    if pair and any(options.get(key) is not None for key in pair):
        x_key, y_key = pair
        allowed = {*pair, "hue"}
        if name == "line_path":
            allowed.add("gaps")
        if options.keys() - allowed or any(options.get(key) is None for key in pair):
            raise _fail(name, f"supply both {x_key} and {y_key} without other coordinate inputs")
        kind_name = "series" if name == "line_path" else "collection"
        paired_fields = [(kind_name, key, options[key]) for key in pair]
        if options.get("hue") is not None:
            paired_fields.append(("category", "hue", options["hue"]))

        def paired_draw(
            panel: PanelData, y_columns: Callable[..., object] | None = None,
            x_columns: Callable[..., object] | None = None,
        ) -> Plot:
            primary_columns = y_columns if y_columns is not None else x_columns
            if primary_columns is None:
                raise _fail(name, "expected at least one rectangle")
            kwargs: dict[str, object] = {
                x_key: x_columns if x_columns is not None else panel.numeric(x_key),
                y_key: y_columns if y_columns is not None else panel.numeric(y_key),
            }
            if options.get("hue") is not None:
                kwargs["hue"] = primary_columns(panel, "hue", False)
            if "gaps" in options:
                kwargs["gaps"] = options["gaps"]
            return construct(**kwargs)

        return paired_draw, tuple(paired_fields)
    if name == "scatter":
        points = options.pop("points", None)
        unpack = options.pop("unpack", None)
        if points is not None or unpack is not None:
            # Unpack once inside the edit transaction. The two captured vectors
            # then use ordinary panel selection, including future subtotals.
            options["x"], options["y"] = _owners._scatter_points(
                cast("Sequence[object] | None", points),
                cast("Callable[[object], tuple[float, float]] | None", unpack),
                has_coordinates="x" in options or "y" in options,
            )
    roles = _FIELDS[name]
    if name in ("bar", "horizontal_bar", "dotplot", "summary_line"):
        roles = roles.copy()
        roles["weights"] = "id" if options.get("weight_kind") == "frequency" else "numeric"
    fields: list[tuple[str, str, object]] = []
    runtime_fields: list[tuple[_Kind, str]] = []
    literals: list[tuple[str, object]] = []
    xy = name in ("line", "scatter")
    primary, first, mode = (("y", "x", "by_row_position") if xy
                            else ("value", "category", "by_column_name"))
    discovery = options.get("numeric_only", False)
    generated = options.get(mode, False)
    if not isinstance(discovery, bool) or not isinstance(generated, bool):
        raise _fail(name, "generated-position and numeric_only options must be bool")
    if discovery and (not generated or primary in options):
        raise _fail(name, f"numeric_only requires {mode}=True and omitted {primary}")
    if generated and first in options:
        raise _fail(name, f"{mode} excludes explicit {first}")
    if generated and not discovery and primary not in options:
        raise _fail(name, f"{mode} requires a column collection")
    accepts_series = xy or name in ("boxplot", "violin", "raincloud")
    if discovery:
        fields.append(("discover", primary, True))
    for key, value in options.items():
        if discovery and key == "numeric_only":
            continue
        kind = roles.get(key)
        literal_color = name == "beeswarm" and key == "color" and isinstance(value, Color)
        if kind is not None and value is not None and not literal_color:
            if accepts_series and key == primary:
                collection_only = generated and name != "line"
                fields.append(("collection" if collection_only else "series", key, value))
            else:
                fields.append((kind, key, value))
            runtime_fields.append((kind, key))
        else:
            literals.append((key, value))
    # Bootstrap units are an existing independent observation column, even
    # when their binding is nested in a confidence-interval policy.
    policy = options.get("error_bar")
    interval = policy if isinstance(policy, ConfidenceInterval) else None
    bootstrap = interval.bootstrap if interval is not None else None
    units = bootstrap._sampling_units if bootstrap is not None else None
    if units is not None:
        fields.append(("category", "error_bar.units", units))

    # Resolve required coordinates and mutually exclusive primary inputs
    # only. Optional styling, grouping and uncertainty use the new draw.
    implicit = {
        key for key in roles if key in ("x", "y", "value")
        or signature.parameters[key].default is inspect.Parameter.empty
    }
    if name == "stackplot":
        # The long-form series column is required even though the shared
        # constructor signature also accepts a thickness matrix.
        implicit.add("series")
    if name == "confusion_matrix":
        implicit.update({"true_labels", "predicted_labels"})
    if name == "heatmap":
        implicit.add("fill")
    if "samples" in roles and not options.keys() & {"samples", "estimate"}:
        implicit.update({"samples", "estimate"} & roles.keys())
    implicit.difference_update(options)
    # Even an incomplete geometry request must reach the constructor
    # without inherited samples masking its missing-component diagnostic.
    if name == "histogram" and (
        options.keys() & {
            "bin_lower", "bin_upper", "bin_height", "decade_widths", "bin_stat", "kde_x", "kde_y",
            "rug_x", "rug_baseline", "rug_top",
        }
        or options.get("value_dimension") is not None
        or options.get("height_dimension") is not None
    ):
        implicit.discard("samples")
    if name == "raincloud" and options.keys() & {
        "q1", "median", "q3", "density_category", "density_y", "normalized_width",
        "point_category", "point_y", "normalized_strip",
    }:
        implicit.discard("value")

    if generated:
        implicit.difference_update((primary, first))

    def projected(
        panel: "PanelData", collection: Callable[..., object] | None = None,
    ) -> "Plot":
        from .data import DataRole

        kwargs = dict(literals)
        if collection is not None:
            kwargs[primary] = collection
        if implicit:
            for role, value in panel.data.items():
                if isinstance(role, DataRole) and role.value in implicit:
                    kwargs[role.value] = (value if collection is None
                                          else collection(panel, role, True))
        if name in ("histogram", "ecdf") and "samples" in implicit and "samples" not in kwargs:
            if DataRole.VALUE in panel.data:
                kwargs["samples"] = panel.value
        if name in ("summary_line", "area", "stem", "horizon"):
            if "position" in implicit and "position" not in kwargs and DataRole.X in panel.data:
                kwargs["position"] = panel.data[DataRole.X]
            if "value" in implicit and "value" not in kwargs and DataRole.Y in panel.data:
                kwargs["value"] = panel.data[DataRole.Y]
        for kind, alias in runtime_fields:
            if kind == "baseline" and alias not in panel.data:
                kwargs[alias] = options[alias]
            elif collection is None:
                kwargs[alias] = _read_field(panel, kind, alias)
            elif alias != primary:
                kwargs[alias] = collection(panel, alias, kind == "axis")
        if units is not None and interval is not None and bootstrap is not None:
            bound = bootstrap.copy_with(units=panel.category("error_bar.units"))
            kwargs["error_bar"] = interval.copy_with(bootstrap=bound)
        return construct(**kwargs)

    return projected, tuple(fields)
