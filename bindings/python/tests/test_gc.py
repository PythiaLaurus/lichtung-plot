"""GC edges follow physical Python references, including native captures."""

import ctypes
import gc
from pathlib import Path
import weakref

import pytest

from lichtung_plot import Canvas, NumericFormat, scatter


def clear_gc_object(value) -> None:
    """Invoke the actual CPython tp_clear, retaining the GIL throughout.

    PEP 442 normally calls Python finalizers *before* cycle clearing. Invoking
    this stable-ABI slot explicitly exercises DECREF finalizer reentry during
    tp_clear rather than relying on incidental collector finalizer order.
    """
    get_slot = ctypes.pythonapi.PyType_GetSlot
    get_slot.argtypes = (ctypes.py_object, ctypes.c_int)
    get_slot.restype = ctypes.c_void_p
    pointer = get_slot(type(value), 51)  # Stable-ABI Py_tp_clear.
    assert pointer
    clear = ctypes.PYFUNCTYPE(ctypes.c_int, ctypes.py_object)(pointer)
    assert clear(value) == 0


def figure():
    return scatter(x=[0.0, 1.0, 2.0], y=[1.0, 2.0, 1.0]).size(1000, 700)


def test_alpha_guide_formatter_roots_survive_hiding_and_retire_independently():
    from lichtung_plot import line

    plot = line(x=[0., 1., 2.], y=[1., 2., 1.])
    point = Formatter(plot)
    stroke = Formatter(plot)
    point_ref, stroke_ref = weakref.ref(point), weakref.ref(stroke)
    plot.point_alpha_label_format(NumericFormat.value_function(point))
    plot.line_alpha_label_format(NumericFormat.value_function(stroke))
    del point, stroke
    plot.legend("hidden")
    readback = plot.get_numeric_format(target="point_alpha_label")
    plot.numeric_format(None, target="point_alpha_label")
    gc.collect()
    assert point_ref() is not None and stroke_ref() is not None
    del readback
    gc.collect()
    assert point_ref() is None and stroke_ref() is not None
    plot.line_alpha_label_format(None)
    gc.collect()
    assert stroke_ref() is None


def test_matrix_formatter_roots_are_independent_original_variables():
    import lichtung_plot as lp
    np = pytest.importorskip("numpy")

    plot = lp.matrix(np.array([[1., 2.], [2., 5.], [3., 4.]]), variables=lp.cols[0, 1])
    keys = [v.key for v in plot.data(lp.data.DataRole.VARIABLES).value.variables]
    first, second = Formatter(plot), Formatter(plot)
    first_ref, second_ref = weakref.ref(first), weakref.ref(second)
    plot.matrix_tick_format(keys[0], NumericFormat.value_function(first))
    plot.matrix_tick_format(keys[1], NumericFormat.value_function(second))
    del first, second
    retained = plot.copy()
    readback = plot.get_numeric_format(target="matrix_tick", variable=keys[0])
    plot.matrix_tick_format(keys[0], None)
    del retained
    gc.collect()
    assert first_ref() is not None and second_ref() is not None
    del readback
    gc.collect()
    assert first_ref() is None and second_ref() is not None
    plot.matrix_tick_format(keys[1], None)
    gc.collect()
    assert second_ref() is None


class Formatter:
    def __init__(self, plot):
        self.plot = plot

    def __call__(self, context):
        return context.format_builtin()


@pytest.mark.parametrize("replacement", ["text", "image"])
def test_cycle_sharing_copy_capture_and_overwrite_retained_branch(
    tmp_path: Path, replacement: str,
) -> None:
    plot = figure()
    callback = Formatter(plot)
    format = NumericFormat.value_function(callback)
    same_emitter = format.copy_with()
    plot.x_tick_format(format)
    branch = plot.copy()
    canvas = (Canvas.grid(1, 1).size(1000, 700)
              .reserve(0, 0, min_width=100., min_height=100.)
              .name_panel(0, 0, "capture").panel("capture", plot))
    retained_canvas = canvas.copy()
    plot_ref, callback_ref = weakref.ref(plot), weakref.ref(callback)
    format_ref = weakref.ref(format)

    # Each value has one real Py<holder>, both pointing to the unique holder.
    first_holders = [
        value
        for value in gc.get_referents(format)
        if type(value).__name__ == "_CallbackHolder"
    ]
    second_holders = [
        value
        for value in gc.get_referents(same_emitter)
        if type(value).__name__ == "_CallbackHolder"
    ]
    assert len(first_holders) == len(second_holders) == 1
    assert first_holders[0] is second_holders[0]
    # A holder visits the callable exactly once, independent of native Arc clones.
    assert sum(value is callback for value in gc.get_referents(first_holders[0])) == 1
    del first_holders, second_holders
    del plot, callback, format, same_emitter
    gc.collect()
    assert format_ref() is None
    assert plot_ref() is not None and callback_ref() is not None
    frozen = branch.svg(tmp_path / "copy-keeps-callback", preserve_text=True)
    del branch

    if replacement == "text":
        canvas.panel("capture", title="Replacement", body="Text", overwrite=True)
    else:
        from lichtung_plot.composition import ImageAsset
        asset = ImageAsset.from_svg_bytes(
            b'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20">'
            b'<rect width="20" height="20" fill="red"/></svg>'
        )
        canvas.panel("capture", asset, overwrite=True)
    gc.collect()
    assert plot_ref() is not None and callback_ref() is not None
    retained_canvas.svg(tmp_path / "retained-capture", preserve_text=True)
    del retained_canvas
    gc.collect()
    assert plot_ref() is None and callback_ref() is None
    frozen.svg(tmp_path / "output-without-callback-roots", preserve_text=True)
    canvas.svg(tmp_path / "overwritten-capture", preserve_text=True)


def test_holder_clear_releases_mutex_and_pyborrow_before_callable_finalizer() -> None:
    events = []

    class Finalizer:
        target = None

        def __call__(self, _):
            return "label"

        def __del__(self):
            try:
                clear_gc_object(self.target)
                events.append("holder reentered")
            except BaseException as error:
                events.append(error)

    callback = Finalizer()
    format = NumericFormat.value_function(callback)
    holder = next(
        value
        for value in gc.get_referents(format)
        if type(value).__name__ == "_CallbackHolder"
    )
    callback.target = holder
    callback_ref = weakref.ref(callback)
    del callback
    clear_gc_object(holder)
    assert events == ["holder reentered"]
    assert callback_ref() is None
    clear_gc_object(holder)
    with pytest.raises(RuntimeError, match="cleared"):
        format.copy_with()


def test_owner_clear_finalizers_reenter_after_native_and_roots_are_taken() -> None:
    events = []

    class Finalizer:
        def __init__(self, target):
            self.target = target

        def __call__(self, _):
            return "label"

        def __del__(self):
            try:
                self.target.title("must not replace a cleared owner")
            except BaseException as error:
                events.append(error)
            clear_gc_object(self.target._owner)

    plot = figure()
    plot.x_tick_format(NumericFormat.value_function(Finalizer(plot)))
    clear_gc_object(plot._owner)
    assert len(events) == 1
    assert isinstance(events[0], RuntimeError) and "cleared" in str(events[0])
    with pytest.raises(RuntimeError, match="cleared"):
        plot.copy()
    with pytest.raises(TypeError):
        plot.hue([True])
    with pytest.raises(RuntimeError, match="cleared"):
        plot.hue(["a", "a", "b"])

    canvas = Canvas.grid(1, 1)
    temporary = figure().x_tick_format(NumericFormat.value_function(Finalizer(canvas)))
    canvas.panel(0, 0, temporary)
    del temporary
    clear_gc_object(canvas._owner)
    assert len(events) == 2
    assert isinstance(events[1], RuntimeError) and "cleared" in str(events[1])
    with pytest.raises(RuntimeError, match="cleared"):
        canvas.copy()


def test_operation_releases_last_pin_before_returning_original_extraction_error(
    tmp_path: Path,
) -> None:
    events = []
    plot = figure()

    class ReplaceThenFinalize:
        def __init__(self, target):
            self.target = target

        def __call__(self, context):
            self.target.x_tick_format(NumericFormat())
            gc.collect()
            # Failure is in binding result extraction, so its traceback does
            # not retain this Python __call__ frame/self and postpone __del__.
            return object()

        def __del__(self):
            try:
                self.target.svg(tmp_path / "pin-finalizer-render", preserve_text=True)
                events.append("fresh operation succeeded")
            except BaseException as error:
                events.append(error)

    plot.x_tick_format(NumericFormat.value_function(ReplaceThenFinalize(plot)))
    with pytest.raises(TypeError):
        plot.svg(tmp_path / "extraction-refused", preserve_text=True)
    assert events == ["fresh operation succeeded"]
    assert (tmp_path / "pin-finalizer-render.svg").is_file()
    assert not (tmp_path / "extraction-refused.svg").exists()
    plot.svg(tmp_path / "after-pin-finalizer", preserve_text=True)
