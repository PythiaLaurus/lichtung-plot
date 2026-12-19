"""Direct Pages delivery: inspect native artifacts with independent readers."""
import hashlib
import io
import json
import os
from pathlib import Path, PurePosixPath
import struct
from zipfile import ZipFile

import pytest

import lichtung_plot as lp
from lichtung_plot.errors import (
    CancelledError, OperationError, OperationPhase, SequencePartial, StreamPrefix,
)
from lichtung_plot.operation import CancelToken
from lichtung_plot.output import Pages


def sample():
    a = lp.Drawing().size(96, 72).render()
    b = lp.Drawing().size(144, 96).render()
    return Pages([a, b, a]), (a, b, a)


def test_archive_manifest_and_sequence_agree(tmp_path):
    book, pages = sample()
    paths = [tmp_path / "sheet%02d", tmp_path / "two.png", tmp_path / "again"]
    assert book.write_sequence(iter(paths), "png", scale=1) is None
    target = tmp_path / "sheets"
    assert book.archive(target, format="png", scale=1) is None
    raw = book.encode("zip", scale=1)
    assert target.with_suffix(".zip").read_bytes() == raw
    stream = io.BytesIO()
    assert book.write_to(stream, "zip", image="png", scale=1) is None
    assert stream.getvalue() == raw
    with ZipFile(io.BytesIO(raw)) as z:
        assert z.testzip() is None
        manifest = json.loads(z.read("manifest.json"))
        assert manifest["version"] == 1
        items = manifest["items"]
        assert len(items) == 3
        names = [item["name"] for item in items]
        assert len(set(names)) == len(names)
        assert sorted(z.namelist()) == sorted(["manifest.json", *names])
        for item, page, path in zip(items, pages, paths):
            name = item["name"]
            assert not PurePosixPath(name).is_absolute()
            assert ".." not in PurePosixPath(name).parts and "\\" not in name
            data = z.read(name)
            assert data == page.encode("png", scale=1) == path.with_suffix(".png").read_bytes()
            assert data.startswith(b"\x89PNG\r\n\x1a\n")
            assert struct.unpack(">II", data[16:24]) == (item["width"], item["height"])
            assert item["unit"] == "px" and item["mime"] == "image/png"
            assert item["sha256"] == hashlib.sha256(data).hexdigest()
            assert "duration_seconds" not in item
        assert items[0]["sha256"] == items[2]["sha256"] != items[1]["sha256"]


def test_archive_defaults_and_vector_options(tmp_path):
    book, pages = sample()
    path = tmp_path / "plates.ZIP"
    assert book.archive(path) is None
    assert path.read_bytes() == book.encode("zip", image="png")
    expected = book.encode("zip", image="svg", preserve_text=True)
    assert book.save_with(path, "zip", image="svg", preserve_text=True) is None
    assert path.read_bytes() == expected
    book.archive(path, format="svg", preserve_text=True)
    assert path.read_bytes() == expected
    with ZipFile(path) as z:
        for item, page in zip(json.loads(z.read("manifest.json"))["items"], pages):
            assert item["mime"] == "image/svg+xml"
            assert z.read(item["name"]) == page.encode("svg", preserve_text=True)
    with pytest.raises(TypeError):
        book.archive(path, image="svg")
    with pytest.raises(TypeError):
        book.encode("zip", "svg")
    with pytest.raises(TypeError):
        book.encode("pdf", image="svg")
    with pytest.raises(lp.DataError):
        book.encode("zip", image="zip")
    with pytest.raises(lp.DataError):
        book.archive(path, format="png", preserve_text=True)
    with pytest.raises(lp.DataError):
        book.write_sequence([tmp_path / name for name in "abc"], "zip")
    assert path.read_bytes() == expected


def test_preflight_resolves_suffix_parent_and_aliases(tmp_path):
    book, _ = sample()
    nested = tmp_path / "nested"
    nested.mkdir()
    first = tmp_path / "saved.png"
    first.write_bytes(b"old")
    last = tmp_path / "last"
    for paths in ([first, last], [first, last, nested / "x", nested / "y"],
                  [first, nested / ".." / "saved", last], [first, last, last.with_suffix(".png")]):
        with pytest.raises(lp.DataError):
            book.write_sequence(iter(paths), "png")
        assert first.read_bytes() == b"old" and not last.with_suffix(".png").exists()
    with pytest.raises(TypeError):
        book.write_sequence("abc", "png")
    with pytest.raises(TypeError):
        book.write_sequence([first, last, object()], "png")

    def broken():
        yield first
        yield last
        raise RuntimeError("path source failed")

    with pytest.raises(RuntimeError, match="path source failed"):
        book.write_sequence(broken(), "png")
    assert first.read_bytes() == b"old" and not last.with_suffix(".png").exists()
    if os.name == "posix":
        alias = nested / "alias.png"
        os.link(first, alias)
        with pytest.raises(lp.DataError):
            book.write_sequence([first, last, alias], "png")
        assert first.read_bytes() == alias.read_bytes() == b"old"


def assert_sequence_failure(error, installed, failed):
    effect = error.effect
    assert isinstance(effect, SequencePartial)
    assert effect.failed_index == len(installed)
    assert isinstance(effect.installed, tuple)
    assert error.context.path == effect.failed_path
    # Rust may return a verbatim Windows path. Only the parent must exist.
    for actual, expected in zip((*effect.installed, effect.failed_path), (*installed, failed), strict=True):
        assert isinstance(actual, Path)
        assert actual.parent.samefile(expected.parent)
        assert actual.name == expected.name


def test_install_failure_reports_actual_prefix(tmp_path):
    book, pages = sample()
    paths = [tmp_path / name for name in ("z-first", "a-second", "third")]
    a, b, failed = [path.with_suffix(".svg") for path in paths]
    failed.mkdir()
    (failed / "keep").write_bytes(b"old")
    with pytest.raises(OperationError) as caught:
        book.write_sequence(paths, "svg")
    error = caught.value
    assert error.phase is OperationPhase.INSTALL
    assert_sequence_failure(error, (a, b), failed)
    assert error.error is error.__cause__ and isinstance(error.error, OSError)
    assert a.read_bytes() == pages[0].encode("svg")
    assert b.read_bytes() == pages[1].encode("svg")
    assert (failed / "keep").read_bytes() == b"old"


def test_cancel_bookmarks_and_short_zip_stream(tmp_path):
    book, _ = sample()
    path = tmp_path / "old.zip"
    path.write_bytes(b"keep")
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        book.archive(path, cancel=token)
    with pytest.raises(CancelledError):
        book.write_sequence([tmp_path / str(i) for i in range(3)], "png", cancel=token)
    assert not list(tmp_path.glob("*.png"))
    book.bookmark(1, "Title")
    with pytest.raises(lp.DataError):
        book.save_with(path, "zip")
    with pytest.raises(lp.DataError):
        book.write_sequence([tmp_path / str(i) for i in range(3)], "svg")
    assert path.read_bytes() == b"keep" and not list(tmp_path.glob("*.svg"))
    book.clear_bookmarks()
    raw = book.encode("zip")
    cause = OSError("full")
    prefix = bytearray()

    class Sink:
        def write(self, chunk):
            if prefix:
                raise cause
            prefix.extend(chunk[:7])
            return len(prefix)

    with pytest.raises(OperationError) as caught:
        book.write_to(Sink(), "zip")
    effect = caught.value.effect
    assert isinstance(effect, StreamPrefix) and effect.confirmed_bytes == 7
    assert caught.value.error is cause and prefix == raw[:7]


@pytest.mark.parametrize("existing", [False, True])
def test_late_image_failure_keeps_named_zip_and_reports_sequence_progress(tmp_path, existing):
    plain = lp.Drawing().size(96, 72)
    red = lp.Drawing().size(96, 72).add(
        lp.Element.rect(4, 5, 16, 12).transform("figure_px").fill(lp.Color(220, 20, 20)).stroke(False)
    )
    book = Pages([plain, red])
    archive = tmp_path / "plates.zip"
    archive.write_bytes(b"old")
    with pytest.raises(lp.RenderError, match="archive item 2"):
        book.archive(archive, format="pictex", mode="pure")
    assert archive.read_bytes() == b"old"
    first, second = tmp_path / "one.tex", tmp_path / "two.tex"
    if existing:
        second.write_bytes(b"previous")
    with pytest.raises(OperationError) as caught:
        book.write_sequence([tmp_path / "one", tmp_path / "two"], "pictex", mode="pure")
    assert_sequence_failure(caught.value, (first,), second)
    assert isinstance(caught.value.error, lp.RenderError)
    assert first.read_bytes() == plain.encode("pictex", mode="pure")
    if existing:
        assert second.read_bytes() == b"previous"
    else:
        assert not second.exists()
    book.archive(archive, format="pictex", mode="color_package")
    assert archive.read_bytes() == book.encode("zip", image="pictex", mode="color_package")
