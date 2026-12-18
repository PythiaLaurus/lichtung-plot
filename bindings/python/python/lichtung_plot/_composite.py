"""Resolve composite panel options before any facet is acquired."""

from __future__ import annotations

import inspect
from collections.abc import Callable, Mapping
from typing import TYPE_CHECKING, Literal, Protocol, TypeAlias, cast

from ._native import _PanelRecipe
from ._panel_options import constructor_name
from .data import DataSelector, PanelData, PanelDraw

if TYPE_CHECKING:
    from ._owners import Matrix, Plot, _Draw, _MatrixDiagonal

_Fields: TypeAlias = tuple[tuple[str, str, object], ...]
_Mode: TypeAlias = Literal["composite"]


class _Builder(Protocol):
    def __call__(self, panel: PanelData, corner: bool) -> Matrix: ...
    def field(self, name: str) -> int | None: ...
    def recipe(self, panel: PanelData, name: str) -> _PanelRecipe: ...


_Factory: TypeAlias = Callable[[_Builder, bool], Callable[[PanelData], "Plot"]]
_Bind: TypeAlias = tuple[_Factory, tuple[tuple[str, "Plot"], ...], str | None]


def _field(builder: _Builder, panel: PanelData, name: str) -> DataSelector:
    slot = builder.field(name)
    return name if slot is None else panel.data_roles()[slot].reference


def prepare(
    constructor: Callable[..., Plot], options: Mapping[str, object] | None,
) -> tuple[_Bind, _Fields, _Mode]:
    from . import _owners

    matrix = constructor is _owners.matrix
    if options is not None and not isinstance(options, Mapping):
        raise TypeError("draw_options requires a mapping or None")
    kwargs = {} if options is None else dict(options.items())
    if "data" in kwargs:
        raise TypeError("draw_options cannot supply a second primary data source")
    inspect.signature(constructor).bind_partial(**kwargs)
    fields: list[tuple[str, str, object]] = []
    if matrix:
        if not isinstance(kwargs.get("numeric_only", False), bool):
            raise TypeError("matrix numeric_only must be bool")
        axes = [key for key in ("variables", "x_vars", "y_vars") if key in kwargs]
        if kwargs.get("numeric_only", False):
            if axes:
                raise TypeError("matrix numeric_only requires omitted variables and axes")
            fields.append(("discover", "variables", True))
        elif axes in (["variables"], ["x_vars", "y_vars"]):
            fields.extend(("variables", key, kwargs[key]) for key in axes)
        else:
            raise TypeError("matrix requires variables, numeric_only or both x_vars and y_vars")
    else:
        fields.extend(("numeric", key, kwargs[key]) for key in ("x", "y") if key in kwargs)
    fields.extend(("category", key, kwargs[key]) for key in ("hue", "group")
                  if kwargs.get(key) is not None)
    corner = kwargs.get("corner", False)
    if not isinstance(corner, bool):
        raise TypeError("matrix corner must be bool")
    names = ("diagonal", "lower", "upper", "off_diagonal") if matrix else ("joint", "top", "right")
    plots = {name: child.copy() for name in names
             if isinstance(child := kwargs.get(name), _owners.Plot)}
    regions = {name: _region(name, kwargs[name], fields) for name in names
               if kwargs.get(name) is not None and name not in plots}
    roles = {key for _, key, _ in fields}

    def bind(build: _Builder, live: bool) -> Callable[[PanelData], Plot]:
        def projected(panel: PanelData) -> Plot:
            hue = panel.category(_field(build, panel, "hue")) if "hue" in roles else None
            group = panel.category(_field(build, panel, "group")) if "group" in roles else None
            draws = {name: resolve(build, panel) for name, resolve in regions.items()}
            if live:
                draws.update(plots)
            if matrix:
                plot = build(panel, corner)
                if hue is not None:
                    plot.hue(hue)
                if group is not None:
                    plot.group(group)
                if draws:
                    plot._owner.matrix_draws(tuple(
                        (name, _owners._matrix_request(cast("_MatrixDiagonal", mark), None))
                        for name, mark in draws.items()
                    ))
                return plot
            return _owners.marginal(
                x=panel.numeric(_field(build, panel, "x")) if "x" in roles else panel.x,
                y=panel.numeric(_field(build, panel, "y")) if "y" in roles else panel.y,
                hue=hue, group=group, joint=cast("_Draw | None", draws.get("joint")),
                top=cast("_Draw | None", draws.get("top")),
                right=cast("_Draw | None", draws.get("right")),
            )
        return projected

    opaque = next((name for name in regions if _needs_factory(kwargs[name])), None)
    return (bind, tuple(plots.items()), opaque), tuple(fields), "composite"


def _needs_factory(draw: object) -> bool:
    if isinstance(draw, PanelDraw):
        return not isinstance(draw._draw, _PanelRecipe)
    return not isinstance(draw, str) and constructor_name(draw) is None


def _region(
    name: str, draw: object, fields: list[tuple[str, str, object]],
) -> Callable[[_Builder, PanelData], object]:
    from . import _owners

    if draw is _owners.matrix or draw is _owners.marginal:
        raise TypeError(f"{name} requires a single scientific region")
    if isinstance(draw, PanelDraw) and isinstance(draw._draw, _PanelRecipe):
        fields.append(("recipe", name, draw._draw))
        return lambda builder, panel: PanelDraw(builder.recipe(panel, name), ())
    if not isinstance(draw, PanelDraw) or not draw._fields:
        return lambda _, __: draw
    # Capture selected side inputs on the outer observation domain. The
    # regional declaration then projects the facet's original slots again.
    aliases = tuple((kind, key, f"{name}.{key}") for kind, key, _ in draw._fields)
    fields.extend((kind, f"{name}.{key}", value) for kind, key, value in draw._fields)
    factory = draw._draw

    def selected(builder: _Builder, panel: PanelData) -> PanelDraw:
        def read(kind: str, alias: str) -> object:
            field = _field(builder, panel, alias)
            if kind == "numeric":
                return panel.numeric(field)
            if kind == "category":
                return panel.category(field)
            if kind == "boolean":
                return panel.boolean(field)
            if kind == "text_values":
                return panel.text_values(field)
            if kind == "estimate_status":
                return panel.estimate_status(field)
            return panel.id(field)

        return PanelDraw(factory, tuple(
            (kind, key, read(kind, alias)) for kind, key, alias in aliases
        ))

    return selected
