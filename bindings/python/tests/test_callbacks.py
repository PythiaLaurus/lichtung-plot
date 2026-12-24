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


def test_tick_conversion_preserves_the_python_exception() -> None:
    failure = ArithmeticError("conversion refused")

    class Position:
        def __float__(self):
            raise failure

    plot = figure().x_tick_generation(TickGeneration.function(lambda _: [Position()]))
    with pytest.raises(ArithmeticError) as caught:
        plot.preflight()
    assert caught.value is failure


def test_tick_context_expires_after_the_last_position_is_converted() -> None:
    captured = []

    def ticks(context):
        class Limit:
            def __float__(self):
                return context.domain.scale_limits[1]

        value = Limit()
        captured.append(value)
        return [0.0, value]

    figure().x_tick_generation(TickGeneration.function(ticks)).preflight()
    with pytest.raises(RuntimeError, match="no longer active"):
        float(captured[-1])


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


def test_a_later_tick_cannot_reactivate_an_escaped_formatter() -> None:
    previous = []

    def label(view):
        if previous:
            with pytest.raises(RuntimeError, match="no longer active"):
                previous[-1]()
        previous.append(view.format_builtin)
        return view.format_builtin()

    figure().x_tick_format(NumericFormat.value_function(label)).preflight()
    assert len(previous) > 1


def test_component_layout_context_thread_and_expiry() -> None:
    from lichtung_plot import Canvas, Element
    from lichtung_plot.layout import BadgeLayout

    saved, thread_errors = [], []
    sentinel = TypeError("original iter exception")

    class Trouble:
        def __iter__(self):
            raise sentinel

    class DelegatingBadge:
        def intrinsic(self, ctx): return BadgeLayout().intrinsic(ctx)

        def measure(self, ctx, constraints):
            if not saved:
                saved.append(ctx)
                def other_thread():
                    try: ctx.child(0)
                    except BaseException as exc: thread_errors.append(exc)
                worker = threading.Thread(target=other_thread)
                worker.start()
                worker.join(10)
                assert not worker.is_alive()
                with pytest.raises(TypeError) as iter_err:
                    ctx.finish((28.0, 8.0), Trouble())
                assert iter_err.value is sentinel
                ctx.measure_child(0, constraints)
                def dup():
                    yield ctx.place(0, (0.0, 0.0))
                    yield ctx.place(0, (0.0, 0.0))
                    raise AssertionError("advanced past duplicate")
                with pytest.raises(RenderError, match="repeats"):
                    ctx.finish((28.0, 8.0), dup())
            return BadgeLayout().measure(ctx, constraints)

    box = Element.rect(0.0, 0.0, 12.0, 8.0)
    Canvas.grid(1, 1).panel(0, 0, Element.group([box, box]).layout(DelegatingBadge())).preflight()
    assert len(thread_errors) == 1 and isinstance(thread_errors[0], RuntimeError) and "another thread" in str(thread_errors[0])
    with pytest.raises(RuntimeError, match="no longer active"):
        saved[0].child(0)
