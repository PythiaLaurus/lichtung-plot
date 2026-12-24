"""Actual file, stream and pixel destinations on the installed native package."""

import gc
import io

import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset
from lichtung_plot.errors import OperationError, OperationPhase, StreamPrefix


def badge():
    return lp.compose(ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">'
        b'<rect width="2" height="1" fill="red" fill-opacity="0.5"/>'
        b'<rect y="1" width="2" height="1" fill="blue"/></svg>'
    ), [])


def test_successful_short_writes_resume_at_the_first_unwritten_byte():
    class Short:
        def __init__(self):
            self.data = bytearray(b"prefix")

        def write(self, data):
            self.data.extend(data[:3])
            return min(3, len(data))

    out = badge().output
    sink = Short()
    out.write_to(sink, "rgba", scale=1)
    assert sink.data == b"prefix" + bytes(out.pixels(scale=1).view)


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


def test_compressed_svg_keeps_distinct_ids_for_reused_named_layers():
    import gzip
    from xml.etree import ElementTree

    name = 'A "B" <δ> & 水'
    tile = lp.Drawing().size(80, 48).add(
        lp.Element.rect(5., 6., 12., 14.).transform("figure_px"), name=name
    )
    panel = lp.Canvas.grid(1, 2).panel(0, 0, tile).panel(0, 1, tile)
    packed = panel.encode("svgz", emit_element_ids=True)
    doc = ElementTree.fromstring(gzip.decompress(packed))
    anchors = [node for node in doc.iter() if node.get("data-lichtung-name") == name]
    assert len(anchors) == len({node.attrib["id"] for node in anchors}) == 2


def test_jpeg_refuses_to_drop_partial_alpha_before_writing():
    stream = io.BytesIO()
    with pytest.raises(lp.RenderError, match="matte"):
        badge().write_to(stream, "jpeg")
    assert not stream.getvalue()


def test_notebook_filters_before_layout_and_uses_one_frozen_figure():
    from lichtung_plot.output import mime_bundle

    calls = []

    def tick(context):
        calls.append(context.index)
        return context.format_builtin()

    plot = lp.line(x=[1, 2, 3], y=[4, 3, 7]).size(480, 320)
    plot.alt_text("Rain at both stations").x_tick_format(lp.NumericFormat.value_function(tick))
    plain, meta = plot._repr_mimebundle_(include=["text/plain", "image/png"], exclude=["image/png"])
    assert set(plain) == {"text/plain"} and not meta and not calls
    assert plot._repr_mimebundle_(include=["text/html"]) == ({}, {})
    out = plot.render()
    expected = calls.copy()
    assert expected
    calls.clear()
    data, meta = plot._repr_mimebundle_()
    assert calls == expected
    assert set(data) == {"image/svg+xml", "text/plain"}
    assert data["image/svg+xml"] == out.encode("svg").decode("utf-8")
    assert meta["image/svg+xml"]["width"] == 480
    assert data["text/plain"] == meta["image/svg+xml"]["alt"] == "Rain at both stations"
    for frozen in (out, badge()):
        data, meta = mime_bundle(frozen, ["image/png"], png_scale=2)
        assert data == {"image/png": frozen.encode("png", scale=2)}
        assert meta["image/png"]["width"] == frozen.width
        assert frozen._repr_mimebundle_(include=["image/png"])[0] == {
            "image/png": frozen.encode("png", scale=1)
        }
    assert calls == expected


def test_gif_does_not_threshold_partial_alpha_without_permission():
    stream = io.BytesIO()
    with pytest.raises(lp.DataError, match="alpha"):
        badge().write_to(stream, "gif", scale=1)
    assert not stream.getvalue()


def test_alt_text_cannot_close_the_html_title():
    from html import escape

    label = "</title><script>1</script>"
    document = lp.Drawing().alt_text(label).encode("html").decode()
    assert f"<title>{escape(label)}</title>" in document
    assert "<script>" not in document


def test_plain_pgf_rejects_a_required_bitmap_before_writing():
    png = badge().encode("png", width=2)
    plot = lp.compose(ImageAsset.from_png_bytes(png), [])
    stream = io.BytesIO()
    with pytest.raises(lp.RenderError, match="pgf_bundle"):
        plot.write_to(stream, "pgf")
    assert not stream.getvalue()
