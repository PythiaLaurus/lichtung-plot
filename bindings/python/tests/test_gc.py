"""GC edges follow physical Python references, including native captures."""

import ctypes
import gc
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


def test_cycle_sharing_copy_capture_and_overwrite_retained_branch() -> None:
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
    frozen = branch.render()
    del branch

    canvas.panel("capture", title="Replacement", body="Text", overwrite=True)
    gc.collect()
    assert plot_ref() is not None and callback_ref() is not None
    retained_canvas.render()
    del retained_canvas
    gc.collect()
    assert plot_ref() is None and callback_ref() is None
    assert frozen.encode("svg", preserve_text=True).startswith(b"<svg")
    assert canvas.encode("svg", preserve_text=True).startswith(b"<svg")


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


def test_operation_releases_last_pin_before_returning_original_extraction_error() -> None:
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
                self.target.render()
                events.append("fresh operation succeeded")
            except BaseException as error:
                events.append(error)

    plot.x_tick_format(NumericFormat.value_function(ReplaceThenFinalize(plot)))
    with pytest.raises(TypeError):
        plot.render()
    assert events == ["fresh operation succeeded"]
    plot.render()


def test_component_layout_replace_and_frozen_cycle_release() -> None:
    from lichtung_plot import Element
    from lichtung_plot.layout import BadgeLayout

    class CyclicBadge:
        def __init__(self, owner=None): self.owner = owner
        def intrinsic(self, ctx): return BadgeLayout().intrinsic(ctx)
        def measure(self, ctx, constraints): return BadgeLayout().measure(ctx, constraints)

    def build_replaced():
        old = CyclicBadge()
        first = Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(old).name("badge")
        old.owner = first
        return first.layout(BadgeLayout()), weakref.ref(old)

    def build_frozen():
        canvas = Canvas.grid(1, 1)
        layout = CyclicBadge(canvas)
        canvas.panel(0, 0, Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(layout))
        return canvas.render(), weakref.ref(canvas), weakref.ref(layout)

    replaced, old_ref = build_replaced()
    gc.collect()
    assert old_ref() is None
    del replaced
    output, canvas_ref, layout_ref = build_frozen()
    gc.collect()
    assert canvas_ref() is None and layout_ref() is None
    assert output.encode("svg", preserve_text=True).startswith(b"<svg")


def test_element_readback_owns_only_selected_layouts_across_replacement() -> None:
    from lichtung_plot import Element
    from lichtung_plot.layout import BadgeLayout, PanelPath

    calls = []

    class Layout:
        def __init__(self, label):
            self.label = label

        def intrinsic(self, ctx):
            calls.append(self.label)
            return BadgeLayout().intrinsic(ctx)

        def measure(self, ctx, constraints):
            calls.append(self.label)
            return BadgeLayout().measure(ctx, constraints)

    def select():
        outer, old, inner, sibling = map(Layout, ("outer", "old", "inner", "sibling"))
        leaf = Element.group([Element.rect(0., 0., 8., 8.)]).layout(inner)
        branch = Element.group([leaf]).layout(old).name("branch")
        other = Element.group([Element.text("other")]).layout(sibling)
        tree = Element.group([branch, other]).layout(outer)
        panel = Canvas.grid(1, 1).panel(0, 0, tree)
        copy = Canvas.grid(1, 1).panel(0, 0, panel).copy()
        path = PanelPath.root().panel(0, 0).panel(0, 0)
        root = copy.read_element(copy.element_ref(panel=path))
        selected = root.get_elements()[0]
        old.owner = selected
        return selected, tuple(map(weakref.ref, (outer, old, inner, sibling)))

    selected, refs = select()
    gc.collect()
    assert [ref() is not None for ref in refs] == [False, True, True, False]
    canvas = Canvas.free().panel(selected, name="badge", box=(20., 20., 80., 60.))
    page = Canvas.grid(1, 1).size(916, 720).panel(0, 0, canvas)
    del canvas
    page.replace_element(page.element_ref(name="branch"), selected.layout(BadgeLayout()))
    del selected
    gc.collect()
    assert [ref() is not None for ref in refs] == [False, False, True, False]
    assert not calls
    output = page.render()
    assert set(calls) == {"inner"}
    del page
    gc.collect()
    assert all(ref() is None for ref in refs)
    assert output.encode("svg")
