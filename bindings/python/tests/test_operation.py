"""Cancellation and concrete device limits at native operation boundaries."""

import _thread
import os
import signal
import sys
import threading
from functools import partial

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
        with pytest.raises(CancelledError):
            owner.render_with_results(cancel=token)
        with pytest.raises(CancelledError):
            owner.svg(tmp_path / "cancelled", cancel=token)
        assert not (tmp_path / "cancelled.svg").exists()

    output = plot.copy().point_alpha(fixed=1.).render()
    destination = tmp_path / "out.svg"
    destination.write_bytes(b"previous")
    with pytest.raises(CancelledError):
        output.svg(destination, cancel=token)
    assert destination.read_bytes() == b"previous"
    output.svg(destination)
    outlined = destination.read_bytes()
    output.svg(destination, cancel=CancelToken())
    assert destination.read_bytes() == outlined

    png = tmp_path / "out.png"
    png.write_bytes(b"previous")
    with pytest.raises(CancelledError):
        output.png_preview(png, cancel=token)
    with pytest.raises(lp.RenderError) as error:
        output.png(png, width=32_769)
    diagnostic = error.value.diagnostic
    assert diagnostic.kind is DiagnosticKind.BUDGET_EXCEEDED
    assert diagnostic.context.operation is OperationPhase.WRITE
    details = diagnostic.details
    assert details.resource is BudgetResource.RASTER_DIMENSION
    assert (details.required, details.limit) == (32_769, 32_768)
    assert png.read_bytes() == b"previous"

    output.png_preview(png)
    baseline = png.read_bytes()
    output.png_preview(png, cancel=CancelToken())
    assert png.read_bytes() == baseline
    assert not list(tmp_path.glob(".lichtung-tmp-*"))

    for query in (lp.text.font_families, lambda **options: lp.text.check_fonts(all=True, **options)):
        with pytest.raises(CancelledError):
            query(cancel=token)


@pytest.mark.parametrize("keyword", ["memory_limit_bytes", "work_limit"])
def test_retired_operation_keywords_are_rejected(tmp_path, keyword):
    plot = figure()
    canvas = lp.Canvas.grid(1, 1).panel(0, 0, plot)
    output = plot.render()
    path = tmp_path / "removed"
    operations = [
        lp.histogram(samples=[0., 1.]).stat_result,
        lp.text.font_families,
        partial(lp.text.check_fonts, all=True),
    ]
    for owner in (plot, canvas):
        operations.extend((owner.preflight, owner.render, owner.render_with_results))
    for owner in (plot, canvas, output):
        operations.extend(
            (partial(owner.svg, path), partial(owner.png, path), partial(owner.png_preview, path))
        )
    for operation in operations:
        with pytest.raises(TypeError, match=keyword):
            operation(**{keyword: 0})
    assert not list(tmp_path.iterdir())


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
            cancelled = CancelToken()
            cancelled.cancel()
            with pytest.raises(CancelledError):
                nested.render(cancel=cancelled)
            nested.render()
            # An immutable snapshot may remain active while the author edits
            # the handle for a subsequent independent operation.
            plot.title("Later")
        return context.format_builtin()

    plot.x_tick_format(lp.NumericFormat.value_function(formatter)).render()
    assert checked


def test_native_checkpoint_restores_keyboard_interrupt_identity(tmp_path):
    plot = figure()
    destination = tmp_path / "interrupted.png"
    destination.write_bytes(b"previous")
    interrupt = KeyboardInterrupt("application signal handler")
    main = threading.get_ident()
    ready = threading.Event()
    request = threading.Event()
    finished = threading.Event()
    entered = threading.Event()
    observed = []

    def formatter(context):
        result = context.format_builtin()
        if not entered.is_set():
            # Release the sender only after this actual native operation has
            # entered native formatting and finished the callback's work.
            entered.set()
            request.set()
        return result

    plot.x_tick_format(lp.NumericFormat.value_function(formatter))

    def request_interrupt():
        ready.set()
        while request.wait(10):
            request.clear()
            if finished.is_set():
                return
            if os.name == "posix":
                signal.pthread_kill(main, signal.SIGINT)
            else:
                # Schedule CPython's actual SIGINT handler on Windows.
                _thread.interrupt_main(signal.SIGINT)

    def handler(_signum, _frame):
        if finished.is_set() or observed:
            return
        # Observe the actual active native phase. A signal delivered during
        # layout or before native entry cannot satisfy this write checkpoint.
        try:
            plot.preflight()
        except lp.RenderError as error:
            diagnostic = error.diagnostic
            assert diagnostic.kind is DiagnosticKind.REENTRANT_OPERATION
            if diagnostic.details.active is OperationPhase.WRITE:
                observed.append(diagnostic.details.active)
                raise interrupt
            request.set()

    worker = threading.Thread(target=request_interrupt)
    previous_handler = signal.signal(signal.SIGINT, handler)
    interval = sys.getswitchinterval()
    try:
        worker.start()
        assert ready.wait(10)
        # Let the sender acquire the interpreter on actual native detach,
        # with a handshake through earlier phases until the write checkpoint.
        sys.setswitchinterval(60.0)
        with pytest.raises(KeyboardInterrupt) as error:
            plot.png(destination, width=4096)
        assert error.value is interrupt
        assert entered.is_set()
        assert observed == [OperationPhase.WRITE]
        assert destination.read_bytes() == b"previous"
    finally:
        # Keep the harmless finished handler installed until the sender exits.
        finished.set()
        request.set()
        worker.join()
        signal.signal(signal.SIGINT, previous_handler)
        sys.setswitchinterval(interval)
    assert not worker.is_alive()
    assert not list(tmp_path.glob(".lichtung-tmp-*"))
    plot.render().png_preview(destination)
    assert destination.read_bytes().startswith(b"\x89PNG\r\n\x1a\n")
