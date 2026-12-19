"""Exercise the borrowed writer, device session and native page snapshots."""
import io
import traceback
import weakref
import gc

import pytest

import lichtung_plot as lp
from lichtung_plot.elements import Path2D
from lichtung_plot.errors import DevicePartial, OperationError, OperationPhase, StreamPrefix
from lichtung_plot.output import DeviceCapabilities, DocumentMetadata, Pages
from lichtung_plot.data import Timestamp


def drawing(width):
    path = Path2D.rect(10, 20, 40, 50).extend_path(Path2D.rect(20, 30, 10, 20))
    shape = lp.Element.path(path.fill_rule("evenodd")).transform("figure_px")
    return lp.Drawing().size(width, 96).add(shape.fill(lp.Color(0, 0, 0)).stroke(False))


class Printer:
    def __init__(self):
        self.events = []
        self.error = None
        self.cleanup_error = None
        self.writer = None
        self.native = False

    def capabilities(self):
        caps = (DeviceCapabilities.native_pages() if self.native else
                DeviceCapabilities.byte_pages(".mask", "application/x-mask"))
        return caps.polygon_fills([(0, 0, 0), (255, 255, 255)])

    def check(self, job):
        self.events.append(tuple(p.size_css_px for p in job.pages))
        if any(p.size_css_px[0] > 192 for p in job.pages):
            raise ValueError("wide")

    def begin(self, target, job):
        self.events.append(("begin", job.page_count))
        self.writer = target.writer
        if self.writer is not None:
            self.writer.write_all(b"start\n")
        return self

    def begin_page(self, page):
        self.events.append(("page", page.index, page.size_css_px))
        self.index = page.index

    def draw_items(self, items):
        for item in items:
            assert item.kind == "fill"
            if item.paint.opaque_srgb8 == (0, 0, 0):
                assert item.rule == "evenodd"
                assert item.path.verbs().count(("Z",)) == 2
                if self.index == 1 and self.error is not None:
                    raise self.error
                if self.writer is not None:
                    self.writer.write_all(b"ring\n")

    def end_page(self):
        self.events.append("end")

    def finish(self):
        self.events.append("finish")
        if self.writer is not None:
            self.writer.write_all(b"done\n")

    def abort(self):
        self.events.append("abort")
        if self.cleanup_error is not None:
            raise self.cleanup_error


def test_device_book_captures_at_addition_and_invalidates_borrowed_stream(tmp_path):
    p = drawing(96)
    frozen = drawing(192).render()
    original = weakref.ref(p)
    book = Pages(iter([p, frozen, p]))
    p.size(193, 96)
    del p
    gc.collect()
    assert original() is None
    printer = Printer()
    expected = b"start\nring\nring\nring\ndone\n"
    assert book.encode(printer) == expected
    assert printer.events == [
        ((96, 96), (192, 96), (96, 96)), ("begin", 3),
        ("page", 0, (96, 96)), "end", ("page", 1, (192, 96)), "end",
        ("page", 2, (96, 96)), "end", "finish",
    ]
    old_writer = printer.writer
    with pytest.raises(RuntimeError):
        old_writer.write_all(b"expired")
    assert book.save_with(tmp_path / "pair", printer) is None
    assert (tmp_path / "pair.mask").read_bytes() == expected
    sink = io.BytesIO()
    assert book.write_to(sink, printer) is None
    assert sink.getvalue() == expected
    single = frozen.save_with(tmp_path / "single", printer)
    assert single.encode(printer) == (tmp_path / "single.mask").read_bytes() == b"start\nring\ndone\n"
    assert drawing(96).encode(printer) == single.encode(printer)
    printer.native = True
    assert isinstance(drawing(96).draw_to(printer), lp.Output)
    assert isinstance(frozen.draw_to(printer), lp.Output)
    assert book.draw_to(printer) is None


def test_device_second_page_errors_keep_cause_phase_and_progress(tmp_path):
    p = drawing(96)
    printer = Printer()
    target = tmp_path / "old.mask"
    target.write_bytes(b"old")
    with pytest.raises(ValueError, match="wide"):
        Pages([p, drawing(193)]).save_with(target, printer)
    assert printer.events == [((96, 96), (193, 96))]
    printer.error = RuntimeError("draw")
    printer.cleanup_error = ValueError("abort")
    pages = Pages([p, p])
    with pytest.raises(OperationError) as failure:
        pages.save_with(target, printer)
    assert failure.value.error is printer.error
    assert failure.value.cleanup_error is printer.cleanup_error
    assert target.read_bytes() == b"old"
    printer.native = True
    with pytest.raises(OperationError) as failure:
        pages.draw_to(printer)
    assert failure.value.phase is OperationPhase.WRITE
    assert failure.value.__cause__ is printer.error
    for error, method in [(printer.error, Printer.draw_items), (printer.cleanup_error, Printer.abort)]:
        assert any(frame.f_code is method.__code__ for frame, _ in traceback.walk_tb(error.__traceback__))
    assert isinstance(failure.value.effect, DevicePartial)
    assert failure.value.effect.completed_pages == 1
    assert failure.value.effect.active_page == 1
    assert printer.events[-1] == "abort"
    assert printer.events.count("abort") == 2
    assert "finish" not in printer.events


def test_short_writer_reentry_and_unknown_host_prefix():
    printer = Printer()
    error = OSError("host")
    data = bytearray()

    class Sink:
        def write(self, chunk):
            with pytest.raises(RuntimeError, match="borrowed"):
                printer.writer.write_all(b"nested")
            if len(data) >= 8:
                data.extend(chunk[:1])
                raise error
            data.extend(chunk[:2])
            return min(2, len(chunk))

    with pytest.raises(OperationError) as failure:
        drawing(96).write_to(Sink(), printer)
    assert failure.value.__cause__ is error
    assert failure.value.phase is OperationPhase.WRITE
    assert isinstance(failure.value.effect, StreamPrefix)
    assert failure.value.effect.confirmed_bytes == 8
    assert failure.value.effect.may_have_more
    assert data == b"start\nrin"
    assert printer.events[-1] == "abort"
    with pytest.raises(RuntimeError):
        printer.writer.write_all(b"expired")


def test_recording_distinguishes_preparation_from_irreversible_host_access():
    error = OSError("recording")

    class Recorder(Printer):
        touch = False

        def begin(self, target, job):
            self.contact = target.defer()
            self.target = target
            return super().begin(target, job)

        def end_page(self):
            with pytest.raises(RuntimeError):
                self.target.defer()
            if self.touch:
                self.contact()
                with pytest.raises(RuntimeError):
                    self.contact()
            raise error

    p = drawing(96).render()
    recorder = Recorder()
    recorder.native = True
    with pytest.raises(OSError) as preparation:
        p.draw_to(recorder)
    assert preparation.value is error
    stale = recorder.contact
    with pytest.raises(RuntimeError):
        stale()
    recorder.touch = True
    with pytest.raises(OperationError) as after:
        p.draw_to(recorder)
    assert after.value.error is error
    assert after.value.phase is OperationPhase.END_PAGE
    assert isinstance(after.value.effect, DevicePartial)
    assert after.value.effect.active_page == 0
    assert recorder.events.count("abort") == 2
    with pytest.raises(RuntimeError):
        recorder.contact()


def test_pages_keep_snapshot_callbacks_until_the_book_is_released():
    seen = []

    class Labels:
        def __call__(self, context):
            seen.append(tuple(context.values))
            return [f"frozen {i}" for i in range(len(context.values))]

    class Inspect(Printer):
        def capabilities(self):
            return DeviceCapabilities.native_pages()

        def check(self, job):
            assert len(job.pages) == 1

        def draw_items(self, items):
            pass

    callback = Labels()
    ref = weakref.ref(callback)
    plot = lp.scatter(x=[0, 1], y=[2, 3]).x_tick_format(lp.NumericFormat.set_function(callback))
    book = Pages([plot])
    assert not seen
    plot.x_tick_format(lp.NumericFormat())
    del callback, plot
    gc.collect()
    assert ref() is not None
    book.draw_to(Inspect())
    assert seen
    snapshot = book.page(0)
    book.replace(0, drawing(180))
    del book
    gc.collect()
    assert ref() is not None
    snapshot.render()
    book = Pages([snapshot])
    del snapshot
    # Cyclic ownership via a callback must also be visible to Python's GC.
    ref().book = book
    book_ref = weakref.ref(book)
    del book
    gc.collect()
    assert book_ref() is None and ref() is None


def test_point_frame_is_shared_by_pdf_and_application_devices(tmp_path):
    class PrintSheet(Printer):
        def capabilities(self):
            return DeviceCapabilities.native_pages()

        def check(self, job):
            self.sheets = [p.point_frame() for p in job.page_info]

        def begin_page(self, page):
            super().begin_page(page)
            sheet = page.point_frame()
            assert sheet.page_box == self.sheets[page.index].page_box
            assert sheet.css_to_pt == self.sheets[page.index].css_to_pt
            assert sheet.clip_css_px.width == page.size_css_px[0]

        def draw_items(self, items):
            pass

    a = drawing(96)
    b = lp.Drawing().size(210, 297, unit="mm").render()
    book = Pages([a, b, a])
    device = PrintSheet()
    book.draw_to(device)
    assert device.sheets[1].page_box == (0, 0, 75600 / 127, 106920 / 127)
    assert device.sheets[1].css_to_pt == (0.75, 0, 0, -0.75, 0, 106920 / 127)
    assert device.sheets[0].page_box == device.sheets[2].page_box == (0, 0, 72, 72)

    data = book.encode("pdf")
    assert data == book.encode("pdf", graphics="vector_only")
    with pytest.raises(lp.DataError):
        book.encode("pdf", graphics="vector_only", raster_dpi=192)
    first_svg = a.svg(tmp_path / "mark", graphics="mixed", raster_dpi=192)
    assert first_svg.encode("svg", raster_dpi=192) == (tmp_path / "mark.svg").read_bytes()
    assert data.startswith(b"%PDF-")
    sink = io.BytesIO()
    book.write_to(sink, "pdf")
    assert book.pdf(tmp_path / "book") is None
    assert data == sink.getvalue() == (tmp_path / "book.pdf").read_bytes()
    assert b"595.2755905511812" in data
    first = a.pdf(tmp_path / "figure")
    assert first.encode("pdf") == (tmp_path / "figure.pdf").read_bytes()
    first.pdf(tmp_path / "framed", pad=4)
    assert (tmp_path / "framed.pdf").read_bytes() == first.encode("pdf", pad=4)
    with pytest.raises(lp.DataError):
        book.write_to(sink, "png")
    assert sink.getvalue() == data


def test_document_properties_are_call_local_and_preserve_keyword_boundaries(tmp_path):
    page = lp.Drawing().size(96, 96)
    words = ["soil, water", "air & light"]
    time = Timestamp.from_unix(-1)
    meta = DocumentMetadata(title="温度 🌡", keywords=words, creation_time=time)
    words.clear()
    assert meta.keywords == ("soil, water", "air & light")
    assert meta.creation_time == time
    out = page.pdf(tmp_path / "paper", metadata=meta)
    pdf = (tmp_path / "paper.pdf").read_bytes()
    assert out.encode("pdf", text="outline", metadata=meta) == pdf
    with pytest.raises(lp.DataError, match="text"):
        out.encode("png", text="outline")
    assert pdf == out.encode("pdf", metadata=meta)
    assert b"/CreationDate (D:19691231235959Z)" in pdf
    assert b"<rdf:li>soil, water</rdf:li><rdf:li>air &amp; light</rdf:li>" in pdf
    assert b"/CreationDate" not in out.encode("pdf")
    sink = io.BytesIO()
    book = Pages([out, page])
    fine = DocumentMetadata(creation_time=Timestamp.from_unix(0, 1))
    with pytest.raises(lp.DataError, match="creation_time"):
        book.write_to(sink, "pdf", metadata=fine)
    with pytest.raises(lp.DataError, match="metadata"):
        page.write_to(sink, "png", metadata=meta)
    assert not sink.getvalue()
    book.write_to(sink, "pdf", metadata=meta)
    assert sink.getvalue() == book.encode("pdf", metadata=meta)


def test_bookmarks_are_ordered_immutable_and_required_by_devices(tmp_path):
    from lichtung_plot.output import PdfBookmark

    a = drawing(96)
    book = Pages([a, drawing(192), a])
    title = lp.Text.from_markup("结果：<b>甲🧪</b>", syntax="html")
    assert book.bookmark(2, title).bookmark(0, lp.Text.math(r"\frac{a}{b}")) is book
    assert book.bookmark(2, lp.Text.math(r"\frac{a}{b}", alt="a 除以 b")) is book
    marks = book.bookmarks()
    assert isinstance(marks, tuple) and isinstance(marks[0], PdfBookmark)
    assert marks[0].title == title
    with pytest.raises(AttributeError):
        marks[0].page = 0
    with pytest.raises(lp.DataError, match="bookmark"):
        book.bookmark(3, "outside")
    with pytest.raises(lp.DataError, match="bookmark"):
        book.bookmark(0, lp.Text.math(r"\frac{a}", alt="invalid"))
    with pytest.raises(TypeError):
        book.bookmark(True, "wrong type")

    def entries(items):
        return [(m.page, m.logical_title) for m in items]

    expected = [(2, "结果：甲🧪"), (0, "(a)/(b)"), (2, "a 除以 b")]
    assert entries(book.bookmarks()) == expected
    sink = io.BytesIO()
    printer = Printer()
    assert not printer.capabilities().supports_bookmarks
    path = tmp_path / "old.mask"
    path.write_bytes(b"old")
    with pytest.raises(lp.DataError, match="bookmarks"):
        book.write_to(sink, printer)
    with pytest.raises(lp.DataError, match="bookmarks"):
        book.save_with(path, printer)
    assert path.read_bytes() == b"old" and sink.getvalue() == b""
    printer.native = True
    with pytest.raises(lp.DataError, match="bookmarks"):
        book.draw_to(printer)
    assert printer.events == []

    class Indexed(Printer):
        def capabilities(self):
            return super().capabilities().bookmarks(True)

        def check(self, job):
            assert entries(job.bookmarks) == expected
            assert job.bookmarks[0].title == title
            super().check(job)

        def begin(self, target, job):
            assert entries(job.bookmarks) == expected
            for mark in job.bookmarks:
                target.writer.write_all(f"{mark.page}:{mark.logical_title}\n".encode())
            return super().begin(target, job)

    assert book.encode(Indexed()) == (
        "2:结果：甲🧪\n0:(a)/(b)\n2:a 除以 b\nstart\nring\nring\nring\ndone\n".encode()
    )
    assert book.clear_bookmarks() is book
    assert book.bookmarks() == () and entries(marks) == expected
    book.draw_to(printer)


def test_pages_recipe_captures_the_added_figures_and_publishes_all_occurrences(tmp_path):
    from lichtung_plot.recipe import LayoutTarget, Recipe

    sheet = drawing(180)
    frozen = drawing(220).render()
    book = Pages([sheet, frozen, sheet]).bookmark(2, "Return")
    sheet.size(300, 192)
    source = tmp_path / "book.toml"
    recipe = book.recipe(source)
    assert isinstance(recipe, Recipe)
    report = recipe.run(action="layout", layout_target=LayoutTarget.page(2))
    assert report.viewport.width == 180
    with pytest.raises(lp.DataError):
        recipe.run(action="layout", layout_target=LayoutTarget.page(1))
    with pytest.raises(TypeError):
        LayoutTarget.page(False)
    bindings = {info.name: frozen for info in recipe.bindings()}
    rebuilt = Recipe.read(source).build(bindings)
    assert isinstance(rebuilt, Pages)
    assert rebuilt.bookmarks()[0].page == 2
    assert rebuilt.encode("pdf") == book.encode("pdf")
    first = rebuilt.page(0)
    rebuilt.replace(0, rebuilt.page(1))
    assert first.render().width == rebuilt.page(2).render().width == 180
    assert rebuilt.page(0).render().width == 220
    assert rebuilt.bookmarks()[0].page == 2
    assert Pages([first]).encode("pdf") == Pages([drawing(180)]).encode("pdf")
    target = tmp_path / "document"
    recipe.set_output(action="pages", output=target, device="pdf")
    assert recipe.run(bindings=bindings) is None
    assert (tmp_path / "document.pdf").read_bytes() == book.encode("pdf")
    path = tmp_path / "book.tif"
    recipe.set_output(action="pages", output=path, compression="lzw")
    with pytest.raises(lp.DataError, match="bookmarks"):
        recipe.run(bindings=bindings)
    assert not path.exists()


def test_reused_page_definition_releases_callbacks_after_its_last_occurrence(tmp_path):
    from lichtung_plot.coordinates import AxisScale
    from lichtung_plot.recipe import Recipe

    source = tmp_path / "named.toml"
    source.write_text("""
recipe_version = "0.6.0"
[bindings]
model = {}
second = {}
[definitions.chart.canvas]
rows = 1
columns = 1
panels = [{row=0, column=0, frozen={binding="model"}}]
[pages]
items = [
    {name="1", use="chart"},
    {name="detail", use="chart", binding_map={model="second"}},
    {use="chart"},
]
""")
    calls = []

    def supplier(label):
        def forward(value):
            calls.append(label)
            return 2 * value

        scale = AxisScale.function(forward, lambda value: value / 2)
        plot = lp.line(x=[1, 2, 3], y=[2, 3, 2]).title(label).x_scale(scale)
        return plot.render(), weakref.ref(forward)

    a, ref_a = supplier("A")
    b, ref_b = supplier("B")
    calls.clear()
    book = Recipe.read(source).build({"model": a, "second": b})
    del a, b
    gc.collect()
    assert not calls and ref_a() is not None and ref_b() is not None
    first = book.page("1").render().encode("svg")
    assert first != book.page(1).render().encode("svg")
    assert first == book.page(2).render().encode("svg")
    assert not calls  # Frozen projections are retained but never re-trained.
    book.replace("1", drawing(240)).replace("detail", drawing(300))
    gc.collect()
    assert book.page(0).name == "1"
    assert ref_b() is None and ref_a() is not None
    book.page(2).render()
    book.replace(2, drawing(180))
    gc.collect()
    assert ref_a() is None
