"""Actual file, stream and pixel destinations on the installed native package."""

import gc
import io

import lichtung_plot as lp
import pytest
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


def test_pixel_view_retains_readonly_storage_after_owner_release():
    view = badge().pixels().view
    gc.collect()
    assert view[0, 0, 3] == 128
    with pytest.raises(TypeError):
        view[0, 0, 3] = 0


def test_short_flat_view_is_rejected_before_the_first_row_is_written():
    storage = bytearray([99] * 20)
    with pytest.raises(ValueError):
        badge().pixels_into(memoryview(storage)[:-1], width=2, height=2, stride=12)
    assert storage == bytes([99] * 20)


def test_reversed_numpy_subview_writes_only_the_selected_columns():
    np = pytest.importorskip("numpy")
    backing = np.full((2, 3, 4), 99, dtype=np.uint8)
    badge().pixels_into(backing[::-1, 1:, :])
    assert (backing[:, 0, :] == 99).all()
    assert backing[0, 1:].tolist() == [[0, 0, 255, 255]] * 2
    assert backing[1, 1:].tolist() == [[255, 0, 0, 128]] * 2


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
    from struct import unpack_from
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
    assert not calls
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
    # Notebook width is logical; only the encoded grid is scaled.
    data, meta = mime_bundle(out, ["image/png"], png_scale=2)
    assert set(data) == {"image/png"} and meta["image/png"]["width"] == 480
    assert unpack_from(">II", data["image/png"], 16) == (960, 640)
    for frozen in (out, badge()):
        data, _ = frozen._repr_mimebundle_(include=["image/png"])
        assert unpack_from(">II", data["image/png"], 16) == (frozen.width, frozen.height)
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
