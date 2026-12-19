"""Exercise the borrowed writer, device session and native page snapshots."""
import io
import weakref
import gc

import pytest

import lichtung_plot as lp
from lichtung_plot.elements import Path2D
from lichtung_plot.errors import DevicePartial, OperationError, OperationPhase, StreamPrefix
from lichtung_plot.output import DeviceCapabilities, Pages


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
    assert failure.value.error.__traceback__ is not None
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
