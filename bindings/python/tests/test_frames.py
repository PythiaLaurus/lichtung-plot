"""Frame ownership and exact timing at the Python boundary."""

import gc
import io
import weakref
from fractions import Fraction

import lichtung_plot as lp
import pytest
from lichtung_plot.animation import Frames
from lichtung_plot.coordinates import AxisScale


def test_detached_frame_keeps_its_scale_callback_after_replacement():
    evaluated = []

    def forward(x):
        evaluated.append(x)
        return x * 2

    ref = weakref.ref(forward)
    source = lp.line(x=[1, 2], y=[2, 3]).x_scale(
        AxisScale.function(forward, lambda x: x / 2)
    )
    frames = Frames([(source, 1)])
    copy = frames.frame(0).figure
    del source, forward
    frames.replace(0, lp.Drawing())
    gc.collect()
    assert ref() is not None
    evaluated.clear()
    copy.render()
    assert evaluated
    del copy
    gc.collect()
    assert ref() is None


def test_fractional_frame_duration_cannot_silently_round_to_nanoseconds():
    dt = Fraction(1, 30)
    frame = Frames([(lp.Drawing(), dt)]).frame(0)
    assert frame.duration_fraction == dt
    with pytest.raises(lp.DataError, match="nanosecond"):
        _ = frame.duration_ns


def test_fractional_timing_rejects_inexact_gif_before_publication():
    calls = []
    scale = AxisScale.function(lambda v: calls.append(v) or v, lambda v: v)
    plot = lp.line(x=[1, 2], y=[2, 3]).x_scale(scale)
    frames = Frames([(plot, Fraction(1, 30))])
    stream = io.BytesIO(b"existing")
    with pytest.raises(lp.DataError, match="centiseconds"):
        frames.write_to(stream, "gif")
    assert stream.getvalue() == b"existing"
    assert not calls
