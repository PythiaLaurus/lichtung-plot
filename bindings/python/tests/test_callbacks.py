"""Real native callbacks, scoped views, and operation-owned Python exceptions."""

import gc
from pathlib import Path
import threading

import pytest

from lichtung_plot import NumericFormat, RenderError, Text, scatter
from lichtung_plot.coordinates import TickGeneration
from lichtung_plot.formatting import NumericLabels


def figure():
    return (
        scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 1.0])
        .size(1000, 700)
        .x_limits(0.0, 2.0)
        .y_ticks([(1.0, "low"), (2.0, "high")])
        .x_tick_generation(TickGeneration.exact_count(3))
    )


def test_callback_reentry_replaces_itself_without_changing_current_snapshot() -> None:
    plot = figure().title("Before callback")
    replaced = False
    later = NumericFormat.set_function(
        lambda context: [f"NEW{index}" for index, _ in enumerate(context.values)]
    )

    def original(context):
        nonlocal replaced
        if not replaced:
            replaced = True
            assert plot.x_tick_format(later).title("After callback") is plot
            gc.collect()
        return NumericLabels(
            [f"OLD{index}" for index, _ in enumerate(context.values)],
            explanation=Text("Materialized explanation"),
        )

    plot.x_tick_format(NumericFormat.set_function(original))
    first = plot.render()
    assert replaced
    current = first.encode("svg", preserve_text=True).decode()
    assert ">Before callback</text>" in current and ">OLD0</text>" in current
    assert ">After callback</text>" not in current and ">NEW0</text>" not in current
    following = plot.encode("svg", preserve_text=True).decode()
    assert ">After callback</text>" in following and ">NEW0</text>" in following
    assert ">OLD0</text>" not in following
    assert first.encode("svg", preserve_text=True).decode() == current


def test_original_exception_identity_traceback_and_chains_survive(
    tmp_path: Path,
) -> None:
    class ApplicationFailure(Exception):
        pass

    failure = ApplicationFailure("authored failure")
    cause = ValueError("authored cause")
    context = LookupError("authored context")
    failure.__cause__ = cause
    failure.__context__ = context
    original_tracebacks = []
    escaped = []

    def application_callback(view):
        escaped.append(view.format_builtin)
        try:
            raise failure
        except ApplicationFailure:
            original_tracebacks.append(failure.__traceback__)
            raise

    plot = figure().x_tick_format(NumericFormat.value_function(application_callback))
    with pytest.raises(ApplicationFailure) as caught:
        plot.svg(tmp_path / "refused", preserve_text=True)
    assert caught.value is failure
    assert failure.__cause__ is cause
    assert failure.__context__ is context
    chain = []
    traceback = failure.__traceback__
    while traceback is not None:
        chain.append(traceback)
        traceback = traceback.tb_next
    assert original_tracebacks[0] in chain
    assert not (tmp_path / "refused.svg").exists()
    with pytest.raises(RuntimeError, match="no longer active"):
        escaped[0]()

    plot.x_tick_format(NumericFormat())
    assert plot.preflight() is None


def test_result_extraction_preserves_its_python_exception() -> None:
    failure = ArithmeticError("conversion refused")

    class Position:
        def __float__(self):
            raise failure

    plot = figure().x_tick_generation(TickGeneration.function(lambda _: [Position()]))
    with pytest.raises(ArithmeticError) as caught:
        plot.preflight()
    assert caught.value is failure

    length_failure = LookupError("result length refused")

    class Result:
        def __len__(self):
            raise length_failure

        def __getitem__(self, index):
            raise IndexError(index)

    plot.x_tick_generation(TickGeneration.exact_count(3))
    plot.x_tick_format(NumericFormat.set_function(lambda _: Result()))
    with pytest.raises(LookupError) as caught_length:
        plot.preflight()
    assert caught_length.value is length_failure

    # A wrong final string is a boundary extraction error, not RenderError.
    plot.x_tick_generation(TickGeneration.exact_count(3))
    plot.x_tick_format(NumericFormat.value_function(lambda _: object()))
    with pytest.raises(TypeError) as caught_type:
        plot.preflight()
    assert not isinstance(caught_type.value, RenderError)
    plot.x_tick_format(NumericFormat())
    assert plot.preflight() is None


@pytest.mark.parametrize("role", ["set", "tick"], ids=["set-result", "tick-result"])
def test_context_stays_active_through_deferred_result_extraction(role) -> None:
    """Two module-integration contracts: set and tick result extraction scopes."""
    results = []
    bound_reads = []

    class Position:
        def __init__(self, result, index):
            self.result = result
            self.index = index

        def __float__(self):
            lower, upper = self.result.context.domain.scale_limits
            assert lower <= self.index <= upper
            self.result.phases.add("float")
            return float(self.index)

    class Result:
        def __init__(self, context):
            self.context = context
            self.phases = set()

        def __len__(self):
            if role == "set":
                values = self.context.values
                assert self.context.owner.plot_kind == "scatter"
                count = len(values)
            else:
                assert self.context.axis == "x"
                lower, upper = self.context.domain.scale_limits
                assert lower <= 0.0 <= 2.0 <= upper
                count = 3
            self.phases.add("len")
            return count

        def __getitem__(self, index):
            if role == "set":
                values = self.context.values
                if index >= len(values):
                    raise IndexError(index)
                assert values[index].identity.kind in ("tick", "probe")
                self.phases.add("getitem")
                return f"label{index}"
            assert self.context.axis == "x"
            lower, upper = self.context.domain.scale_limits
            assert lower <= 0.0 <= 2.0 <= upper
            if index >= 3:
                raise IndexError(index)
            self.phases.add("getitem")
            position = Position(self, index)
            bound_reads.append((position.__float__, ()))
            return position

    def deferred(context):
        # No context reads or result extraction here: return the custom sequence
        # for the binding to consume only after this callback body has returned.
        result = Result(context)
        results.append(result)
        bound_reads.extend([(result.__len__, ()), (result.__getitem__, (0,))])
        return result

    plot = figure()
    if role == "set":
        plot.x_tick_format(NumericFormat.set_function(deferred))
    else:
        plot.x_tick_generation(TickGeneration.function(deferred))
    assert plot.preflight() is None
    assert results
    required_phases = {"len", "getitem", "float"} if role == "tick" else {"len", "getitem"}
    for result in results:
        assert required_phases <= result.phases
    # Keep and check every reached context and every saved element method, not
    # merely the final context or a newly manufactured post-render wrapper.
    for method, arguments in bound_reads:
        with pytest.raises(RuntimeError, match="no longer active"):
            method(*arguments)


def test_nested_failure_does_not_poison_outer_and_outer_context_stays_active() -> None:
    failure = LookupError("inner operation")
    inner = figure()
    entered = False
    outer_views = []

    def inner_callback(view):
        # The outer token is still active although it is not the stack top.
        assert outer_views[-1].index >= 0
        assert isinstance(outer_views[-1].format_builtin(), str)
        assert view.set.owner.plot_kind == "scatter"
        raise failure

    inner.x_tick_format(NumericFormat.value_function(inner_callback))

    def outer_callback(view):
        nonlocal entered
        outer_views.append(view)
        before = view.format_builtin()
        if not entered:
            entered = True
            with pytest.raises(LookupError) as caught:
                inner.preflight()
            assert caught.value is failure
            assert view.format_builtin() == before
        return before

    outer = figure().x_tick_format(NumericFormat.value_function(outer_callback))
    assert outer.preflight() is None
    assert entered
    with pytest.raises(RuntimeError, match="no longer active"):
        outer_views[0].format_builtin()
    assert outer.preflight() is None


def test_scoped_nested_views_bound_methods_threads_and_nonreused_keys() -> None:
    saved = []
    methods = []
    thread_errors = []
    old_checked_in_new_scope = False

    def inspect(view):
        nonlocal old_checked_in_new_scope
        if saved:
            # An old key must not become valid when a later context occupies the
            # same stack depth/address, including within the same operation.
            with pytest.raises(RuntimeError, match="no longer active"):
                getattr(saved[0][0], saved[0][1])
            old_checked_in_new_scope = True
        enclosing = view.set
        if not saved:
            saved.extend(
                [
                    (view, "index"),
                    (enclosing, "purpose"),
                    (enclosing.owner, "plot_kind"),
                    (view.value, "operand"),
                    (view.value.operand, "binary64"),
                    (view.value.identity, "kind"),
                    (view.factors, "rate"),
                    (view.factors.divisor, "kind"),
                    (enclosing.locale, "decimal"),
                    (enclosing.locale.grouping, "sizes"),
                    (enclosing.locale.symbols, "positive"),
                    (enclosing.locale.currency, "prefix"),
                ]
            )
            if enclosing.domain is not None:
                saved.append((enclosing.domain, "scale_limits"))
            methods.extend([view.format_builtin, enclosing.format_builtin])

            def other_thread():
                try:
                    methods[0]()
                except BaseException as error:
                    thread_errors.append(error)

            worker = threading.Thread(target=other_thread)
            worker.start()
            worker.join(10)
            assert not worker.is_alive()
            assert len(thread_errors) == 1
            assert isinstance(thread_errors[0], RuntimeError)
        return view.format_builtin()

    plot = figure().x_tick_format(NumericFormat.value_function(inspect))
    plot.preflight()
    for value, attribute in saved:
        with pytest.raises(RuntimeError, match="no longer active"):
            getattr(value, attribute)
    for method in methods:
        with pytest.raises(RuntimeError, match="no longer active"):
            method()
    plot.preflight()
    assert old_checked_in_new_scope


def test_component_layout_scoped_context_native_plan_miss_and_exceptions(
    tmp_path: Path,
) -> None:
    import itertools
    from lichtung_plot import Canvas, Color, Element, Theme
    from lichtung_plot.elements import Path2D
    from lichtung_plot.errors import AddressRole, DiagnosticKind, FitKind
    from lichtung_plot.layout import (
        ComponentFitMiss,
        ComponentPlan,
        Constraints,
        GridGap,
        Insets,
        Requirements,
    )

    base = Theme.publication()
    theme = base.copy_with(
        composition=base.composition.copy_with(
            root_padding=Insets.all(0.0),
            canvas_grid_gap=GridGap.all(0.0),
        )
    )
    icon = Element.path(Path2D.rect(0.0, 0.0, 12.0, 8.0)).fill(Color.hex("#FF0000")).stroke(False)
    label = Element.path(Path2D.rect(0.0, 0.0, 28.0, 8.0)).fill(Color.hex("#0000FF")).stroke(False)

    saved_intrinsic = []
    saved_measure = []
    saved_plans = []
    saved_misses = []
    saved_placements = []
    thread_errors = []

    class CustomBadge:
        def intrinsic(self, ctx):
            saved_intrinsic.append(ctx)
            a, b = ctx.child(0), ctx.child(1)
            return Requirements(
                (max(a.hard[0], b.hard[0]), max(a.hard[1], b.hard[1])),
                (a.preferred[0] + 4.0 + b.preferred[0], max(a.preferred[1], b.preferred[1])),
                True,
            )

        def measure(self, ctx, constraints):
            with pytest.raises(RuntimeError, match="no longer active"):
                saved_intrinsic[-1].child(0)
            if saved_measure:
                with pytest.raises(RuntimeError, match="no longer active"):
                    saved_measure[-1].child(0)
            saved_measure.append(ctx)

            def other_thread():
                try:
                    ctx.child(0)
                except BaseException as exc:
                    thread_errors.append(exc)

            worker = threading.Thread(target=other_thread)
            worker.start()
            worker.join(10)
            assert not worker.is_alive()

            max_w = float("inf") if constraints.max_width is None else constraints.max_width
            child_c = Constraints(0.0, constraints.max_width, 0.0, constraints.max_height)
            p0 = ctx.measure_child(0, child_c)
            if isinstance(p0, ComponentFitMiss):
                return p0
            p1 = ctx.measure_child(1, child_c)
            if isinstance(p1, ComponentFitMiss):
                saved_misses.append(p1)
                return p1
            x1, y1 = (0.0, p0.size[1] + 4.0) if p0.size[0] + 4.0 + p1.size[0] > max_w else (p0.size[0] + 4.0, 0.0)
            width = max(p0.size[0], x1 + p1.size[0], constraints.min_width)
            height = max(p0.size[1], y1 + p1.size[1], constraints.min_height)
            coords = [(0.0, 0.0), (x1, y1)]
            outcome = ctx.finish((width, height), (ctx.place(i, coords[i]) for i in range(len(ctx))))
            if isinstance(outcome, ComponentPlan):
                saved_plans.append(outcome)
                saved_placements.append(ctx.place(0, (0.0, 0.0)))
            return outcome

    group = Element.group([icon, label]).layout(CustomBadge())
    canvas = Canvas.grid(1, 1).theme(theme).panel(0, 0, group)
    assert canvas.copy().width(28).layout_report().viewport.height == pytest.approx(20.0)
    with pytest.raises(RenderError) as miss_err:
        canvas.copy().size(27, 20).render()
    assert miss_err.value.diagnostic is not None
    assert miss_err.value.diagnostic.kind == DiagnosticKind.LAYOUT_CONFLICT
    assert miss_err.value.diagnostic.details.kind == FitKind.CONSTRAINT
    assert miss_err.value.diagnostic.details.address[-1].role == AddressRole.COMPONENT_CHILD
    assert miss_err.value.diagnostic.details.address[-1].slot_index == 1
    assert saved_misses and saved_misses[0].address[-1].role == AddressRole.COMPONENT_CHILD
    assert thread_errors and all(isinstance(err, RuntimeError) for err in thread_errors)
    with pytest.raises(RuntimeError, match="no longer active"):
        saved_measure[-1].place(0, (0.0, 0.0))

    # Reject stale plan, stale miss, foreign placement, and infinite placement iterator.
    def run_bad(measure_fn):
        class BadLayout:
            def intrinsic(self, ctx):
                return ctx.child(0)

            def measure(self, ctx, constraints):
                return measure_fn(ctx, constraints)

        Canvas.grid(1, 1).theme(theme).panel(0, 0, Element.group([icon]).layout(BadLayout())).render()

    with pytest.raises(RenderError, match="another host or constraints"):
        run_bad(lambda _ctx, _c: saved_plans[0])
    with pytest.raises(RenderError, match="another host or constraints"):
        run_bad(lambda _ctx, _c: saved_misses[0])
    with pytest.raises(RenderError, match="another measurement context"):
        run_bad(lambda ctx, c: (ctx.measure_child(0, c), ctx.finish((12.0, 8.0), [saved_placements[0]]))[1])
    with pytest.raises(RenderError, match="capacity"):
        run_bad(lambda ctx, c: (ctx.measure_child(0, c), ctx.finish((12.0, 8.0), itertools.repeat(ctx.place(0, (0.0, 0.0)))))[1])

    # Preserve original Python exception identity and chains without side effects.
    failure = LookupError("component layout failure")
    cause = ValueError("underlying layout cause")
    failure.__cause__ = cause

    class FailingLayout:
        def intrinsic(self, ctx):
            raise failure

        def measure(self, ctx, constraints):
            return ctx.miss(FitKind.CONSTRAINT, "unused")

    refused = tmp_path / "component_refused.svg"
    with pytest.raises(LookupError) as caught:
        Canvas.grid(1, 1).theme(theme).panel(0, 0, Element.group([icon]).layout(FailingLayout())).svg(refused)
    assert caught.value is failure
    assert caught.value.__cause__ is cause
    assert not refused.exists()
