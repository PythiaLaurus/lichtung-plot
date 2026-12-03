"""Cancellation and resource limits at the actual native operation boundaries."""

import os
import signal
import sys
import threading

import pytest

import lichtung_plot as lp
from lichtung_plot.errors import BudgetResource, CancelledError, DiagnosticKind, OperationPhase
from lichtung_plot.operation import CancelToken


def figure():
    return lp.scatter(x=[1., 2., 3.], y=[2., 1., 3.]).size(800, 600)


def test_current_operation_options_and_frozen_retry(tmp_path):
    plot = figure()
    canvas = lp.Canvas.grid(1, 1).panel(0, 0, plot)
    token = CancelToken()
    assert not token.is_cancelled
    token.cancel()
    assert token.is_cancelled

    for owner in (plot, canvas):
        with pytest.raises(CancelledError):
            owner.preflight(cancel=token)
        with pytest.raises(CancelledError):
            owner.render(cancel=token)
        with pytest.raises(lp.RenderError) as error:
            owner.render(memory_limit_bytes=1)
        assert error.value.diagnostic.kind is DiagnosticKind.BUDGET_EXCEEDED
        assert error.value.diagnostic.details.resource is BudgetResource.MEMORY_BYTES
        assert error.value.diagnostic.details.required > 1
        with pytest.raises(lp.RenderError) as error:
            owner.svg(tmp_path / "too-little", work_limit=0)
        assert error.value.diagnostic.details.resource is BudgetResource.WORK
        assert not (tmp_path / "too-little.svg").exists()

    output = plot.render()
    destination = tmp_path / "out.svg"
    destination.write_bytes(b"previous")
    with pytest.raises(CancelledError):
        output.svg(destination, cancel=token)
    with pytest.raises(lp.RenderError) as error:
        output.svg(destination, memory_limit_bytes=1)
    assert error.value.diagnostic.details.resource is BudgetResource.MEMORY_BYTES
    assert destination.read_bytes() == b"previous"
    output.svg(destination)
    outlined = destination.read_bytes()
    output.svg(destination, memory_limit_bytes=0, work_limit=100)
    assert destination.read_bytes() == outlined

    raw_bytes = 800 * 600 * 4
    png = tmp_path / "out.png"
    png.write_bytes(b"previous")
    with pytest.raises(lp.RenderError) as error:
        output.png_preview(png, memory_limit_bytes=raw_bytes - 1)
    details = error.value.diagnostic.details
    assert details.resource is BudgetResource.MEMORY_BYTES
    assert (details.required, details.limit) == (raw_bytes, raw_bytes - 1)
    assert png.read_bytes() == b"previous"

    output.png_preview(png)
    baseline = png.read_bytes()
    output.png_preview(png, memory_limit_bytes=128 * 1024 * 1024, work_limit=10_000_000)
    assert png.read_bytes() == baseline
    assert not list(tmp_path.glob(".lichtung-tmp-*"))

    for query in (lp.text.font_families, lambda **options: lp.text.check_fonts(all=True, **options)):
        with pytest.raises(CancelledError):
            query(cancel=token)


def test_cancel_running_callback_and_restore_original_application_error(tmp_path):
    plot = figure()
    token = CancelToken()
    entered = threading.Event()
    release = threading.Event()
    calls = []
    errors = []
    destination = tmp_path / "result.svg"
    destination.write_bytes(b"previous")

    def callback(context):
        calls.append(context.index)
        entered.set()
        assert release.wait(10)
        return context.format_builtin()

    plot.x_tick_format(lp.NumericFormat.value_function(callback))

    def render():
        try:
            plot.svg(destination, preserve_text=True, cancel=token)
        except BaseException as error:
            errors.append(error)

    worker = threading.Thread(target=render)
    worker.start()
    try:
        assert entered.wait(10)
        token.cancel()
    finally:
        release.set()
        worker.join(10)
    assert not worker.is_alive()
    assert len(errors) == 1 and isinstance(errors[0], CancelledError)
    assert len(calls) == 1
    assert destination.read_bytes() == b"previous"
    plot.svg(destination, preserve_text=True)
    assert destination.read_bytes().startswith(b"<svg")

    exception = LookupError("original callback failure")
    second = CancelToken()

    def fails(_):
        second.cancel()
        raise exception

    plot.x_tick_format(lp.NumericFormat.value_function(fails))
    with pytest.raises(LookupError) as error:
        plot.render(cancel=second)
    assert error.value is exception


def test_same_owner_recursive_render_fails_but_independent_nested_calls_work():
    plot = figure()
    primary = plot.element_ref(lp.elements.LayerSlot.PRIMARY)
    nested = figure()
    checked = []

    def formatter(context):
        if not checked:
            with pytest.raises(lp.RenderError) as error:
                plot.preflight()
            diagnostic = error.value.diagnostic
            assert diagnostic.kind is DiagnosticKind.REENTRANT_OPERATION
            assert diagnostic.context.element == primary
            assert diagnostic.details.active in (OperationPhase.PREPARE, OperationPhase.LAYOUT)
            assert diagnostic.details.attempted is OperationPhase.PREPARE
            checked.append(True)
            nested.render()
            with pytest.raises(lp.RenderError):
                nested.render(memory_limit_bytes=1)
            # An immutable snapshot may remain active while the author edits
            # the handle for a subsequent independent operation.
            plot.title("Later")
        return context.format_builtin()

    plot.x_tick_format(lp.NumericFormat.value_function(formatter)).render()
    assert checked


@pytest.mark.skipif(os.name != "posix", reason="POSIX thread-directed interrupt")
def test_native_checkpoint_restores_keyboard_interrupt_identity(tmp_path):
    output = figure().render()
    output.svg(tmp_path / "outlined")
    destination = tmp_path / "interrupted.png"
    destination.write_bytes(b"previous")
    interrupt = KeyboardInterrupt("application signal handler")
    main = threading.get_ident()
    ready = threading.Event()
    start = threading.Event()

    def request_interrupt():
        ready.set()
        assert start.wait(10)
        signal.pthread_kill(main, signal.SIGINT)

    def handler(_signum, _frame):
        raise interrupt

    worker = threading.Thread(target=request_interrupt)
    previous_handler = signal.signal(signal.SIGINT, handler)
    interval = sys.getswitchinterval()
    try:
        worker.start()
        assert ready.wait(10)
        # No timed sleep: the waiting thread acquires the interpreter when the
        # current call detaches for native preparation/encoding.
        sys.setswitchinterval(60.0)
        start.set()
        with pytest.raises(KeyboardInterrupt) as error:
            output.png(destination, width=4096)
        assert error.value is interrupt
        assert destination.read_bytes() == b"previous"
    finally:
        sys.setswitchinterval(interval)
        worker.join(10)
        signal.signal(signal.SIGINT, previous_handler)
    assert not worker.is_alive()
    assert not list(tmp_path.glob(".lichtung-tmp-*"))
    output.png_preview(destination)
    assert destination.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
