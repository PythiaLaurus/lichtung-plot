"""Direct Pages delivery: inspect native artifacts with independent readers."""
import io
import json
import os
from pathlib import Path
from zipfile import ZipFile

import pytest

import lichtung_plot as lp
from lichtung_plot.errors import (
    CancelledError, OperationError, OperationPhase, SequencePartial,
)
from lichtung_plot.operation import CancelToken
from lichtung_plot.output import Pages


def sample():
    a = lp.Drawing().size(96, 72).render()
    b = lp.Drawing().size(144, 96).render()
    return Pages([a, b, a]), (a, b, a)


def test_archive_reuses_content_without_losing_the_last_page():
    book, _ = sample()
    with ZipFile(io.BytesIO(book.encode("zip", scale=1))) as z:
        first, middle, last = json.loads(z.read("manifest.json"))["items"]
        assert first["name"] != last["name"]
        assert z.read(first["name"]) == z.read(last["name"]) != z.read(middle["name"])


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


def test_pre_cancelled_sequence_installs_no_files(tmp_path):
    book, _ = sample()
    token = CancelToken()
    token.cancel()
    paths = [tmp_path / str(i) for i in range(3)]
    with pytest.raises(CancelledError):
        book.write_sequence(paths, "png", cancel=token)
    assert not list(tmp_path.iterdir())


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
