"""Cancellation and concrete device limits at native operation boundaries."""

import _thread
import os
import signal
import sys
import threading

import pytest

import lichtung_plot as lp
from lichtung_plot.errors import CancelledError, DiagnosticKind, OperationPhase
from lichtung_plot.operation import CancelToken


def figure():
    return lp.scatter(x=[1., 2., 3.], y=[2., 1., 3.]).size(800, 600)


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
