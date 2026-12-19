"""Actual file, stream and pixel destinations on the installed native package."""

import gc
import io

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

    expected = out.encode("svg", preserve_text=True)
    path = tmp_path / "plot.svg"
    saved = out.save_with(path, "svg", preserve_text=True)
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
    out.write_to(target, "svg", preserve_text=True)
    assert target.data == b"prefix" + expected
    png = out.encode("png", width=260, compression="fast")
    assert png.startswith(b"\x89PNG") and int.from_bytes(png[16:20], "big") == 260
    assert calls == initial
    with pytest.raises(lp.DataError):
        out.encode("png", preserve_text=False)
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


def test_raster_files_and_streams_share_the_selected_device(tmp_path):
    chart = lp.Drawing().size(3, 2)
    target = tmp_path / "paper"
    out = chart.save_with(target, "bmp", bit_depth=32)
    bitmap = target.with_suffix(".bmp").read_bytes()
    assert bitmap == out.encode("bmp", bit_depth=32)
    assert bitmap[:2] == b"BM" and int.from_bytes(bitmap[14:18], "little") == 124

    stream = io.BytesIO()
    out.write_to(stream, "ppm", scale=1, encoding="p3", maxval=1023, transfer="srgb")
    assert stream.getvalue().split() == [b"P3", b"3", b"2", b"1023"] + [b"1023"] * 18
    assert out.encode("ppm", scale=1, maxval=1023) == b"P6\n3 2\n1023\n" + b"\x03\xff" * 18
    assert out.encode("sgi", compression="rle")[:4] == b"\x01\xda\x01\x01"
    assert out.encode("sgi", compression="none")[:4] == b"\x01\xda\x00\x01"

    with pytest.raises(lp.DataError, match="bit_depth"):
        out.save_with(target, "bmp", bit_depth=16)
    assert target.with_suffix(".bmp").read_bytes() == bitmap
    before = stream.getvalue()
    with pytest.raises(lp.DataError, match="maxval"):
        out.write_to(stream, "ppm", maxval=65536)
    with pytest.raises(lp.DataError, match="encoding"):
        out.write_to(stream, "png", encoding="p3")
    assert stream.getvalue() == before


def test_gzip_wraps_the_same_named_groups_and_raw_rows_as_the_frozen_figure(tmp_path):
    import gzip
    from xml.etree import ElementTree

    name = 'A "B" <δ> & 水'
    tile = lp.Drawing().size(80, 48).add(
        lp.Element.rect(5., 6., 12., 14.).transform("figure_px"), name=name
    )
    panel = lp.Canvas.grid(1, 2).panel(0, 0, tile).panel(0, 1, tile)
    path = tmp_path / "chart.SVG.GZ"
    out = panel.svgz(path, emit_element_ids=True, compression_level=9)
    packed = path.read_bytes()
    assert packed == out.encode("svgz", emit_element_ids=True, compression_level=9)
    plain = gzip.decompress(packed)
    assert plain == out.encode("svg", emit_element_ids=True)
    doc = ElementTree.fromstring(plain)
    anchors = [node for node in doc.iter() if node.get("data-lichtung-name") == name]
    assert len(anchors) == len({node.attrib["id"] for node in anchors}) == 2
    assert all(len(node) for node in anchors)
    assert b"data-lichtung-name" not in out.encode("svg")

    raw = tmp_path / "scan.raw"
    chart = badge()
    chart.save_with(raw, "rgba")
    assert raw.read_bytes() == bytes(chart.pixels().view)
    sink = io.BytesIO()
    with pytest.raises(lp.DataError, match="compression_level"):
        out.write_to(sink, "svgz", compression_level=10)
    with pytest.raises(lp.DataError, match="DPI"):
        out.write_to(sink, "rgba", dpi=72)
    assert not sink.getvalue()


def test_photographic_devices_validate_alpha_and_document_capabilities(tmp_path):
    from lichtung_plot.output import Pages

    a = badge()
    b = lp.Drawing().size(6, 4).render()
    stream = io.BytesIO()
    with pytest.raises(lp.RenderError, match="matte"):
        a.write_to(stream, "jpeg")
    with pytest.raises(lp.DataError, match="quality"):
        a.write_to(stream, "webp", lossless=True, quality=80)
    with pytest.raises(lp.DataError, match="quality"):
        a.write_to(stream, "jpeg", quality=101)
    with pytest.raises(lp.DataError, match="lossless"):
        a.write_to(stream, "jpeg", lossless=False)
    book = Pages([a, b, a]).bookmark(2, "Repeat")
    path = tmp_path / "layers.TIF"
    path.write_bytes(b"old")
    with pytest.raises(lp.DataError, match="bookmarks"):
        book.tiff(path)
    assert path.read_bytes() == b"old"
    with pytest.raises(lp.DataError, match="bookmarks"):
        book.write_to(stream, "tiff")
    assert stream.getvalue() == b""

    book.clear_bookmarks().tiff(path, compression="lzw")
    book.write_to(stream, "tiff", compression="lzw")
    assert path.read_bytes() == stream.getvalue() == book.encode("tiff", compression="lzw")
    jpg = tmp_path / "stamp.JPG"
    white = lp.Color(255, 255, 255)
    out = a.jpeg(jpg, quality=92, matte=white)
    # The flat Composite defaults to its source size; a returned Output
    # follows the native print default unless given an explicit scale.
    assert jpg.read_bytes() == a.encode("jpeg", quality=92, matte=white)
    assert jpg.read_bytes() == out.encode("jpeg", quality=92, matte=white, scale=1)
    out.webp(tmp_path / "stamp", lossless=True, scale=1)
    assert (tmp_path / "stamp.webp").read_bytes() == a.encode("webp", lossless=True)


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


def test_static_gif_requires_an_explicit_decision_for_partial_alpha(tmp_path):
    mixed = badge()
    stream = io.BytesIO()
    with pytest.raises(lp.DataError, match="alpha"):
        mixed.write_to(stream, "gif", scale=1)
    assert not stream.getvalue()
    colors = [lp.Color(255, 0, 0), lp.Color(0, 0, 255)]
    settings = dict(scale=1, threshold=0.75, palette=colors, comment="Test α")
    out = mixed.gif(tmp_path / "tiny", **settings)
    out.write_to(stream, "gif", **settings)
    raw = stream.getvalue()
    assert raw == (tmp_path / "tiny.gif").read_bytes() == mixed.encode("gif", **settings)
    assert raw.startswith(b"GIF89a") and "Test α".encode() in raw
    assert b"NETSCAPE" not in raw
    with pytest.raises(lp.DataError, match="matte"):
        out.encode("gif", matte=lp.Color(0, 0, 0), **settings)
    with pytest.raises(lp.DataError):
        out.encode("gif", dpi=96)


def test_postscript_distinguishes_documents_and_encapsulated_figures(tmp_path):
    from lichtung_plot.output import Pages

    a = lp.Drawing().size(96, 144).title("A")
    b = lp.Drawing().size(144, 96).title("B")
    out = a.eps(tmp_path / "plate", text="embedded")
    eps = (tmp_path / "plate.eps").read_bytes()
    assert eps == out.encode("eps", text="embedded")
    assert b"EPSF" in eps.splitlines()[0]
    assert b"%%BoundingBox: 0 0 72 108" in eps
    book = Pages([out, b, out])
    stream = io.BytesIO()
    book.write_to(stream, "ps", graphics="vector_only")
    book.ps(tmp_path / "papers.ps", graphics="vector_only")
    raw = stream.getvalue()
    assert raw == (tmp_path / "papers.ps").read_bytes()
    assert raw.count(b"%%Page: ") == 3
    with pytest.raises(lp.DataError):
        book.save_with(tmp_path / "invalid", "eps")
    assert not (tmp_path / "invalid.eps").exists()


def test_static_html_preserves_the_frozen_svg_and_escapes_its_title(tmp_path):
    from html.parser import HTMLParser

    class Page(HTMLParser):
        def __init__(self):
            super().__init__()
            self.elements = []

        def handle_starttag(self, tag, attrs):
            self.elements.append(tag)

    label = "Rate α </title><script>1</script> & β"
    output = lp.Drawing().alt_text(label).render()
    stream = io.BytesIO()
    output.html(tmp_path / "rate").write_to(stream, "html")
    raw = (tmp_path / "rate.html").read_bytes()
    assert output.encode("svg") in raw
    assert raw == stream.getvalue() == output.encode("html")
    page = Page()
    page.feed(raw.decode("utf-8"))
    assert page.elements.count("svg") == 1 and "script" not in page.elements
    with pytest.raises(TypeError):
        output.html(tmp_path / "interactive", actions=("select",))


def test_avif_collection_preserves_occurrences_without_video_timing(tmp_path):
    from lichtung_plot.output import Pages
    from lichtung_plot.recipe import Recipe

    a = lp.Drawing().size(96, 120)
    b = lp.Drawing().size(120, 96)
    book = Pages([a, b, a])
    settings = dict(primary=1, lossless=True, speed=10)
    raw = book.encode("avif", **settings)
    assert b"slid" in raw and b"moov" not in raw
    source = tmp_path / "plates.toml"
    recipe = book.get_recipe()
    recipe.set_output(action="pages", output=tmp_path / "plates.avif", **settings)
    recipe.write(source)
    Recipe.read(source).run()
    assert raw == (tmp_path / "plates.avif").read_bytes()
    stream = io.BytesIO()
    with pytest.raises(lp.DataError, match="primary"):
        book.write_to(stream, "avif", primary=3)
    with pytest.raises(lp.DataError, match="Pages"):
        a.write_to(stream, "avif", **settings)
    with pytest.raises(lp.DataError):
        a.write_to(stream, "jp2", ratio=1)
    assert not stream.getvalue()


def test_photoshop_layers_are_an_explicit_publication_choice(tmp_path):
    with pytest.raises(lp.DataError, match="flat image"):
        badge().encode("psd", layers="native")
    drawing = lp.Drawing().size(96, 64).add(
        lp.Element.rect(10, 10, 40, 40).transform("figure_px").fill(lp.Color(255, 0, 0))
    )
    options = dict(layers="native", compression="none", dpi=144)
    raw = drawing.encode("psd", **options)
    target = tmp_path / "art.psd"
    out = drawing.save_with(target, "psd", **options)
    stream = io.BytesIO()
    out.write_to(stream, "psd", **options)
    assert raw.startswith(b"8BPS") and raw == target.read_bytes() == stream.getvalue()
    assert out.encode("psd") == out.encode("psd", layers="merged", compression="rle")
    with pytest.raises(lp.DataError, match="layers"):
        out.encode("psd", layers="text")
    with pytest.raises(lp.DataError):
        out.encode("tiff", layers="native")


def test_windows_metafiles_use_physical_units_and_outlined_vectors(tmp_path):
    line = lp.Drawing().size(96, 192).add(
        lp.Element.rect(2, 3, 24, 32).transform("figure_px").fill(lp.Color(255, 0, 0))
    )
    emf = line.encode("emf", graphics="vector_only", text="outline")
    assert emf[40:44] == b" EMF" and int.from_bytes(emf[32:36], "little") == 2540
    target = tmp_path / "plate.wmf"
    out = line.save_with(target, "wmf", units_per_inch=480)
    raw = target.read_bytes()
    assert int.from_bytes(raw[14:16], "little") == 480
    stream = io.BytesIO()
    out.write_to(stream, "wmf", units_per_inch=480, graphics="vector_only")
    assert stream.getvalue() == raw
    with pytest.raises(lp.DataError):
        out.encode("emf", units_per_inch=72)
    with pytest.raises(lp.DataError):
        out.encode("wmf", units_per_inch=0)

def test_pictex_single_and_pages_share_physical_rules_and_literal_labels(tmp_path):
    from lichtung_plot.elements import Path2D
    from lichtung_plot.output import Pages
    from lichtung_plot.style import Stroke
    from lichtung_plot.theme import TextTheme

    ink = lp.Color(0, 0, 0)
    a = lp.Drawing().size(96, 72)
    for y, width in [(16, 1), (32, 3)]:
        path = Path2D([(8, y), (88, y)])
        a.add(lp.Element.path(path).transform("figure_px").fill(False).stroke(Stroke(ink, width)))
    style = TextTheme(family="sans-serif", color=ink, font_size=12, weight="normal", line_height=1.2)
    a.add(lp.Element.text(lp.Text("9%_#", style=style)).at((36, 54), transform="figure_px"))
    out = a.save_with(tmp_path / "plate", "pictex", text="document")
    first = (tmp_path / "plate.tex").read_bytes()
    assert first == out.encode("pictex", mode="pure")
    assert b"height 0.750000bp" in first and b"height 2.250000bp" in first
    assert br"9\%\_\#" in first and br"\color" not in first
    second = lp.Drawing().size(192, 72)
    book = Pages([out, second, out])
    stream = io.BytesIO()
    assert book.write_to(stream, "pictex", mode="pure") is None
    raw = book.encode("pictex")
    assert raw == stream.getvalue() == first + second.encode("pictex") + first
    assert raw.count(br"\beginpicture") == raw.count(br"\endpicture") == 3
    assert raw.count(b"to 72.000000bp,") == 2 and raw.count(b"to 144.000000bp,") == 1
    assert book.save_with(tmp_path / "plates.tex", "pictex") is None
    assert (tmp_path / "plates.tex").read_bytes() == raw


def test_pictex_color_retry_and_recipe_inference(tmp_path):
    from lichtung_plot.output import Pages
    from lichtung_plot.recipe import Recipe

    a = lp.Drawing().size(96, 72)
    red = lp.Drawing().size(192, 72).add(
        lp.Element.rect(4, 5, 16, 12).transform("figure_px").fill(lp.Color(220, 20, 20)).stroke(False)
    )
    book = Pages([a, red])
    stream = io.BytesIO()
    with pytest.raises(lp.RenderError, match=r"PiCTeX page 2: item .*color_package"):
        book.write_to(stream, "pictex")
    assert not stream.getvalue()
    book.write_to(stream, "pictex", mode="color_package")
    assert br"\put {{\color[RGB]{220,20,20}\vrule" in stream.getvalue()
    for owner, action, device in [(book, "pages", None), (red, "image", "pictex")]:
        path = tmp_path / f"{action}.tex"
        recipe = owner.get_recipe()
        recipe.set_output(action=action, output=path, device=device, mode="color_package", text="document")
        source = tmp_path / f"{action}.toml"
        recipe.write(source)
        assert '"pictex"' in source.read_text(encoding="utf-8")
        Recipe.read(source).run()
        assert path.read_bytes() == owner.encode("pictex", mode="color_package")
    with pytest.raises(lp.DataError):
        red.encode("png", mode="pure")
    with pytest.raises(lp.DataError):
        red.encode("pictex", scale=2)
    with pytest.raises(lp.DataError):
        red.encode("pictex", text="outline")
    with pytest.raises(lp.DataError):
        book.encode("pictex", mode="rgb")

def test_pgf_source_and_recipe_keep_the_text_policy_and_physical_frame(tmp_path):
    from zipfile import ZipFile
    from lichtung_plot.recipe import Recipe

    drawing = lp.Drawing().size(192, 96).title("A%_#")
    out = drawing.pgf(tmp_path / "paper", graphics="vector_only")
    outlines = (tmp_path / "paper.pgf").read_bytes()
    assert outlines == out.encode("pgf")
    assert br"\pgfqpoint{144bp}{72bp}" in outlines and br"\pgftext" not in outlines
    source = out.encode("pgf", text="document")
    assert br"\pgftext" in source and br"\%\_\#" in source
    stream = io.BytesIO()
    out.write_to(stream, "pgf", text="document")
    assert stream.getvalue() == source
    target = tmp_path / "submission.ZIP"
    recipe = drawing.get_recipe()
    recipe.set_output(action="image", output=target, text="document", raster_dpi=192)
    config = tmp_path / "paper.toml"
    recipe.write(config)
    assert "pgf_bundle" in config.read_text(encoding="utf-8")
    Recipe.read(config).run()
    with ZipFile(target) as package:
        assert package.namelist() == ["figure.pgf"]
        assert package.read("figure.pgf") == source
    assert target.read_bytes() == out.encode("pgf_bundle", text="document", raster_dpi=192)
    recipe.set_output(action="image", device="pgf", output=tmp_path / "explicit.pgf")
    recipe.run()
    assert (tmp_path / "explicit.pgf").read_bytes() == outlines


def test_pgf_bundle_keeps_one_portable_copy_and_preflights_destinations(tmp_path):
    from zipfile import ZipFile
    from lichtung_plot.composition import Placement
    from lichtung_plot.output import Pages

    png = badge().encode("png", width=8)
    asset = ImageAsset.from_png_bytes(png)
    base = lp.Drawing().size(192, 96).title("Response").render()
    comp = base.compose([Placement(asset, at=(20, 32)), Placement(asset, at=(80, 48))])
    stream = io.BytesIO()
    with pytest.raises(lp.RenderError, match="pgf_bundle"):
        comp.write_to(stream, "pgf")
    target = tmp_path / "figure.zip"
    target.write_bytes(b"old")
    with pytest.raises(lp.RenderError, match="image/png"):
        comp.pgf_bundle(target, graphics="vector_only")
    assert target.read_bytes() == b"old" and not stream.getvalue()
    saved = comp.pgf_bundle(tmp_path / "figure", raster_dpi=192)
    saved.write_to(stream, "pgf_bundle", graphics="mixed", raster_dpi=192)
    assert target.read_bytes() == stream.getvalue() == comp.encode("pgf_bundle", raster_dpi=192)
    with ZipFile(stream) as package:
        assert len(package.namelist()) == 2
        resource, = [name for name in package.namelist() if name != "figure.pgf"]
        assert resource.startswith("resources/") and ".." not in resource and "\\" not in resource
        assert package.read(resource) == png
        assert package.read("figure.pgf").count(resource.encode()) == 2
    for bad in (dict(text="embedded"), dict(tagged=True), dict(width=96), dict(mode="pure"),
                dict(graphics="vector_only", raster_dpi=192)):
        with pytest.raises(lp.DataError):
            saved.save_with(target, "pgf_bundle", **bad)
    with pytest.raises(lp.DataError):
        Pages([base]).encode("pgf")
    with pytest.raises(lp.DataError):
        lp.Drawing().get_recipe().set_output(action="image", output=target, device="pgf_bundle", text="embedded")
    assert target.read_bytes() == stream.getvalue()
    assert list(tmp_path.iterdir()) == [target]
