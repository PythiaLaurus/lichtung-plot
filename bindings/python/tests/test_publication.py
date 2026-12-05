"""Actual file, stream and pixel destinations on the installed native package."""

import gc
import io
import struct

import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset
from lichtung_plot.errors import CancelledError, OperationError, OperationPhase, StreamPrefix
from lichtung_plot.operation import CancelToken


def badge():
    return lp.compose(ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">'
        b'<rect width="2" height="1" fill="red" fill-opacity="0.5"/>'
        b'<rect y="1" width="2" height="1" fill="blue"/></svg>'
    ), [])


def png_size(data):
    return struct.unpack(">II", data[16:24])


def test_native_file_stream_and_memory_are_one_encoding(tmp_path):
    calls = 0

    def tick(context):
        nonlocal calls
        calls += 1
        return context.format_builtin()

    p = lp.scatter(x=[0, 1, 2], y=[1, 2, 1]).size(520, 360)
    p.x_tick_format(lp.NumericFormat.value_function(tick))
    out = p.render()
    initial = calls
    assert initial > 0
    for format, options in [("svg", {"preserve_text": True}), ("svg", {}),
                            ("png", {"width": 260, "compression": "fast"})]:
        expected = out.encode(format, **options)
        path = tmp_path / ("plot." + format)
        saved = out.save_with(path, format, **options)
        assert (saved.width, saved.height) == (520, 360)
        assert path.read_bytes() == expected

        class Short:
            def __init__(self):
                self.data = bytearray(b"prefix")

            def write(self, data):
                count = min(3, len(data))
                self.data.extend(data[:count])
                return count

        target = Short()
        out.write_to(target, format, **options)
        assert target.data == b"prefix" + expected
    assert calls == initial
    with pytest.raises(lp.DataError):
        out.encode("png", preserve_text=False)
    with pytest.raises(lp.DataError):
        out.encode("svg", compression="fast")
    with pytest.raises(ValueError):
        out.encode("png", width=200, dpi=96)
    # Direct calls are new native operations, still using the same encoder.
    assert p.encode("svg") == out.encode("svg")
    assert calls > initial
    page = lp.Canvas.grid(1, 1).size(620, 460).panel(0, 0, p)
    assert page.pixels(width=310).width == 310
    stream = io.BytesIO(b"abc")
    stream.seek(3)
    page.write_to(stream, "svg")
    assert stream.getvalue().startswith(b"abc<svg")


def test_stream_failure_keeps_original_exception_and_real_prefix():
    out = badge().output
    expected = out.encode("svg")
    original = OSError(28, "host refused write")

    class Failure:
        def __init__(self):
            self.data = bytearray()

        def write(self, data):
            if len(self.data) >= 7:
                self.data.extend(data[:1])
                raise original
            count = min(3, 7 - len(self.data))
            self.data.extend(data[:count])
            return count

    writer = Failure()
    with pytest.raises(OperationError) as caught:
        out.write_to(writer, "svg")
    failure = caught.value
    assert failure.phase is OperationPhase.WRITE
    assert isinstance(failure.effect, StreamPrefix)
    assert failure.effect.confirmed_bytes == 7
    assert failure.effect.may_have_more
    assert failure.error is original
    assert failure.__cause__ is original
    assert writer.data == expected[:8]
    retry = io.BytesIO()
    out.write_to(retry, "svg")
    assert retry.getvalue() == expected

    class NotReady:
        def write(self, data):
            return None

    with pytest.raises(BlockingIOError):
        out.write_to(NotReady(), "svg")

    token = CancelToken()

    class CancelAfterPrefix:
        def write(self, data):
            token.cancel()
            return min(3, len(data))

    with pytest.raises(OperationError) as caught:
        out.write_to(CancelAfterPrefix(), "svg", cancel=token)
    assert caught.value.effect.confirmed_bytes == 3
    assert not caught.value.effect.may_have_more
    assert isinstance(caught.value.error, CancelledError)


def test_pixel_views_are_owned_readonly_and_color_representation_is_explicit():
    comp = badge()
    px = comp.pixels()
    view = px.view
    assert view.readonly
    assert view.shape == (2, 2, 4)
    assert (px.width, px.height, px.stride) == (2, 2, 8)
    assert px.pixel_format == "rgba8"
    assert px.row_order == "top_down"
    assert px.color_space == "srgb"
    assert px.dpi is None
    assert view.tolist() == [[[255, 0, 0, 128]] * 2, [[0, 0, 255, 255]] * 2]
    with pytest.raises(TypeError):
        view[0, 0, 0] = 7
    premultiplied = comp.pixels(pixel_format="premultiplied_bgra8", row_order="bottom_up")
    assert premultiplied.view.tolist() == [[[255, 0, 0, 255]] * 2, [[0, 0, 128, 128]] * 2]
    with pytest.raises(lp.RenderError, match="matte"):
        comp.pixels(pixel_format="rgb8")
    rgb = comp.pixels(pixel_format="rgb8", matte=lp.Color(255, 255, 255))
    assert rgb.view.tolist() == [[[255, 127, 127]] * 2, [[0, 0, 255]] * 2]
    frozen = ImageAsset.from_pixels(px)
    del comp, px
    gc.collect()
    assert view[0, 0, 3] == 128
    assert lp.compose(frozen, []).pixels().view.tobytes() == view.tobytes()


def test_actual_writable_subviews_and_strides_never_touch_padding():
    comp = badge()
    source = comp.pixels().view.tobytes()
    storage = bytearray([99] * 24)
    comp.pixels_into(memoryview(storage)[2:22], width=2, height=2, stride=12)
    assert storage[:2] == storage[22:] == bytes([99] * 2)
    assert storage[2:10] == source[:8]
    assert storage[10:14] == bytes([99] * 4)
    assert storage[14:22] == source[8:]
    reverse = bytearray([99] * 20)
    comp.pixels_into(reverse, width=2, height=2, stride=-12)
    assert reverse[:8] == source[8:]
    assert reverse[8:12] == bytes([99] * 4)
    assert reverse[12:] == source[:8]

    short = bytearray([99] * 19)
    with pytest.raises(ValueError):
        comp.pixels_into(short, width=2, height=2, stride=12)
    assert short == bytes([99] * 19)
    with pytest.raises(TypeError, match="read-only"):
        comp.pixels_into(comp.pixels().view)
    mismatch = bytearray([99] * 24)
    with pytest.raises(lp.DataError):
        comp.pixels_into(mismatch, width=3, height=2)
    assert mismatch == bytes([99] * 24)


def test_shaped_numpy_views_infer_size_and_keep_actual_row_order():
    np = pytest.importorskip("numpy")
    comp = badge()
    expected = np.asarray(comp.pixels().view)
    assert not expected.flags.writeable
    backing = np.full((2, 3, 4), 99, dtype=np.uint8)
    dst = backing[:, :2, :]
    comp.pixels_into(dst)
    np.testing.assert_array_equal(dst, expected)
    assert np.all(backing[:, 2, :] == 99)
    backing.fill(99)
    comp.pixels_into(dst[::-1])
    np.testing.assert_array_equal(dst, expected[::-1])
    assert np.all(backing[:, 2, :] == 99)
    contiguous = np.empty((2, 2, 4), dtype=np.uint8)
    comp.pixels_into(contiguous)
    np.testing.assert_array_equal(contiguous, expected)
    with pytest.raises(TypeError):
        comp.pixels_into(np.zeros((2, 2, 4), dtype=np.uint16))


def test_sampling_defaults_for_flat_composites_and_real_large_vector_targets(tmp_path):
    asset = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="96" height="192">'
        b'<rect width="96" height="192" fill="green"/></svg>'
    )
    comp = lp.compose(asset, [])
    assert png_size(comp.encode("png")) == (96, 192)
    assert png_size(comp.encode("png", compression="fast")) == (96, 192)
    assert png_size(comp.encode("png", dpi=300)) == (300, 600)
    assert png_size(comp.output.encode("png")) == (300, 600)
    px = comp.pixels()
    assert px.view.shape == (192, 96, 4)
    assert px.view.nbytes == 73728
    density = comp.pixels(dpi=300)
    assert (density.width, density.height, density.dpi) == (300, 600, 300)
    path = tmp_path / "flat"
    comp.png(path)
    assert (tmp_path / "flat.png").read_bytes() == comp.encode("png")

    large = lp.scatter(x=[0, 1, 2], y=[1, 2, 1]).size(12000, 9000).render()
    assert png_size(large.encode("png", width=800)) == (800, 600)
    with pytest.raises(lp.RenderError):
        large.encode("png", scale=1)