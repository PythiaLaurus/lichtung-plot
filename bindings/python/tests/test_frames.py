"""Occurrence identity, shared layout and exact finite delivery."""
import gc
import io
import json
import struct
import weakref
from fractions import Fraction
from zipfile import ZipFile

import pytest

import lichtung_plot as lp
from lichtung_plot.coordinates import AxisScale
from lichtung_plot.data import Duration
from lichtung_plot.errors import CancelledError, OperationError, StreamPrefix
from lichtung_plot.operation import CancelToken
from lichtung_plot.animation import ConfiguredFrame, Frames, TimedOutput
from lichtung_plot.output import Pages
from lichtung_plot.recipe import LayoutTarget, Recipe


def sheet(color=0):
    rect = lp.Element.rect(4, 12, 24, 28).transform("figure_px")
    return lp.Drawing().size(96, 72).add(rect.fill(lp.Color(color, 0, 0)).stroke(False))


def test_configured_and_frozen_getters_are_detached_and_preserve_nanoseconds(tmp_path):
    original = sheet()
    frames = Frames([(original, Duration(1)), TimedOutput(sheet(255).render(), 0.35)])
    frames.domains("per_frame").layout("per_frame")
    original.size(384, 192)
    a = frames.frame(0)
    b = frames.frame(1)
    assert isinstance(a, ConfiguredFrame) and isinstance(b, TimedOutput)
    assert a.duration_ns == 1 and b.duration_ns == 350_000_000
    editable = a.figure
    editable.size(144, 96)
    assert a.figure.render().width == 96
    assert b.output.width == 96
    pages = Pages([a.figure, b.output])
    again = Frames([]).push(a, name="1").push(b)
    assert again.frame("1").duration_ns == 1
    assert again.replace("1", b).frame(0).duration_ns == 350_000_000
    assert again.replace(1, a).frame(1).duration_ns == 1
    with pytest.raises(TypeError, match="already"):
        again.push(a, 1)
    with pytest.raises(TypeError, match="already"):
        again.replace("1", b, duration=1)
    with pytest.raises(lp.DataError):
        again.push(b, name="1")
    assert len(again) == 2
    assert isinstance(again.replace("1", pages.page(0)).frame("1"), ConfiguredFrame)
    assert isinstance(again.replace(1, pages.page(1)).frame(1), TimedOutput)
    assert Frames([a, b]).domains("per_frame").layout("per_frame").encode("zip", scale=1) == frames.encode("zip", scale=1)
    path = tmp_path / "series.toml"
    recipe = frames.recipe(path)
    assert "0.000000001s" in path.read_text()
    inputs = {info.name: b.output for info in recipe.bindings()}
    rebuilt = Recipe.read(path).build(inputs)
    assert isinstance(rebuilt, Frames)
    assert rebuilt.frame(0).figure.render().width == 96
    assert rebuilt.frame(1).duration_ns == b.duration_ns
    assert frames.replace(0, sheet(120)).frame(0).duration_ns == 1
    assert frames.replace(0, sheet(), duration=0.2) is frames
    assert frames.frame(0).duration_ns == 200_000_000
    assert frames.push(sheet(), 2**53 + 1) is frames
    assert frames.frame(2).duration_ns == (2**53 + 1) * 1_000_000_000
    for invalid in (0, -1, 2**64, float("nan"), float("inf"), 1e-12, Duration(-1)):
        with pytest.raises(lp.DataError):
            frames.replace(0, original, duration=invalid)
    with pytest.raises(TypeError):
        frames.push(sheet(), True)
    with pytest.raises(TypeError):
        LayoutTarget.frame(False)
    assert len(frames) == 3 and frames.frame(0).duration == 0.2


def test_two_occurrences_retain_their_own_projection_callbacks(tmp_path):
    source = tmp_path / "named.toml"
    source.write_text("""
recipe_version = "0.7.0"
[bindings]
model = {}
other = {}
[definitions.chart.canvas]
rows = 1
columns = 1
panels = [{row=0, column=0, frozen={binding="model"}}]
[frames]
items = [
    {name="1", use="chart", duration="0.200s"},
    {name="detail", use="chart", binding_map={model="other"}, duration="0.35s"},
    {use="chart",duration="0.1s"},
]
""")
    calls = []

    def supplier(label):
        def forward(value):
            calls.append(label)
            return 2 * value

        scale = AxisScale.function(forward, lambda value: value / 2)
        return lp.line(x=[1, 2], y=[2, 3]).title(label).x_scale(scale).render(), weakref.ref(forward)

    a, first = supplier("A")
    b, second = supplier("B")
    calls.clear()
    frames = Recipe.read(source).build({"model": a, "other": b})
    del a, b
    gc.collect()
    assert first() is not None and second() is not None
    assert frames.frame("1").duration_ns == 200_000_000
    assert frames.frame(1).name == "detail"
    copy = frames.frame("1").figure
    assert copy.render().encode("svg") == frames.frame(2).figure.render().encode("svg")
    frames.replace("detail", sheet())
    gc.collect()
    assert second() is None and frames.frame(1).name == "detail"
    frames.replace(0, sheet()).replace(2, sheet())
    gc.collect()
    assert first() is not None and not calls
    copy.panel(0, 0, sheet(), overwrite=True)
    gc.collect()
    assert first() is None

    live = lp.line(x=[1, 2], y=[2, 3]).x_scale(AxisScale.function(
        lambda v: calls.append("live") or v * 2, lambda v: v / 2,
    ))
    page = Pages([live]).page(0)
    detached = Frames([(page, 0.2)]).frame(0).figure
    del page, live
    gc.collect()
    detached.render()
    assert "live" in calls


def test_frame_archive_sequence_and_recipe_share_the_same_order(tmp_path):
    frames = Frames([(sheet(32), 0.2), (sheet(196), 0.35)])
    a, b = frames.render()
    assert (a.duration_ns, b.duration_ns) == (200_000_000, 350_000_000)
    targets = [tmp_path / "a.png", tmp_path / "b.png"]
    frames.write_sequence(targets, "png", scale=1)
    frames.archive(tmp_path / "archive", scale=1)
    expected = frames.encode("zip", image="png", scale=1)
    assert (tmp_path / "archive.zip").read_bytes() == expected
    with ZipFile(io.BytesIO(expected)) as archive:
        items = json.loads(archive.read("manifest.json"))["items"]
        assert [item["duration_seconds"] for item in items] == ["1/5", "7/20"]
        for target, item, frame in zip(targets, items, (a, b)):
            assert archive.read(item["name"]) == target.read_bytes() == frame.output.encode("png", scale=1)
    for receiver, action in [(frames, "animation"), (Pages([sheet(32), sheet(196)]), "pages")]:
        path = tmp_path / (action + ".zip")
        recipe = receiver.get_recipe()
        recipe.set_output(action=action, output=path, device="zip", image="svg")
        text = tmp_path / (action + ".toml")
        recipe.write(text)
        assert Recipe.read(text).run() is None
        assert path.read_bytes() == receiver.encode("zip", image="svg")


def test_matte_replays_on_every_webp_frame_and_tiff_page(tmp_path):
    a, b = sheet(32), sheet(196)
    for receiver, action, device in [
        (Frames([(a, 0.2), (b, 0.35)]), "animation", "webp"),
        (Pages([a, b]), "pages", "tiff"),
    ]:
        path = tmp_path / f"paper.{device}"
        options = dict(transparent=True, matte=lp.Color(12, 34, 56))
        recipe = receiver.get_recipe()
        recipe.set_output(action=action, output=path, **options)
        source = path.with_suffix(".toml")
        recipe.write(source)
        Recipe.read(source).run()
        assert path.read_bytes() == receiver.encode(device, **options)
        assert path.read_bytes() != receiver.encode(device, transparent=True)


def test_timed_delivery_validates_before_writing_and_reports_the_actual_prefix(tmp_path):
    frames = Frames([(sheet(255), 0.2), (sheet(), 0.35)])
    data = frames.encode("apng", loop_count=3)
    assert struct.unpack_from(">II", data, data.index(b"acTL") + 4) == (2, 3)
    path = tmp_path / "days.png"
    frames.apng(path, loop_count=3)
    assert path.read_bytes() == data
    stream = io.BytesIO(b"existing")
    with pytest.raises(TypeError, match="loop_count"):
        frames.write_to(stream, "mp4", loop_count=2)
    assert stream.getvalue() == b"existing"
    with pytest.raises(lp.DataError):
        frames.save_with(path, "webp", lossless=True, quality=75)
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        frames.save_with(path, "apng", cancel=token)
    with pytest.raises(lp.DataError):
        Frames([(sheet(), Duration(1))]).apng(path)
    assert path.read_bytes() == data

    class Partial(io.BytesIO):
        def write(self, chunk):
            if self.tell():
                raise OSError("media full")
            return super().write(chunk[:19])

    partial = Partial()
    with pytest.raises(OperationError) as error:
        frames.write_to(partial, "apng", loop_count=3)
    assert isinstance(error.value.effect, StreamPrefix) and error.value.effect.confirmed_bytes == 19
    assert partial.getvalue() == data[:19]


def test_physical_frames_share_targets_and_keep_configured_and_frozen_units(tmp_path):
    from lichtung_plot.data import DataRole
    from lichtung_plot.units import Unit, UnitTarget

    x = [1., 2.]
    first = lp.line(x=x, y=[10., 20.]).y_unit("mm").y_limits(0., 25.)
    second = lp.line(x=x, y=[1., 2.]).y_unit("cm").y_limits(0., 2.5)
    for policy in (UnitTarget.fixed("cm"), UnitTarget.automatic()):
        first.y_target_unit(policy)
        second.y_target_unit(policy)
        series = Frames([(first, 0.2)]).push(second, Duration(350_000_001), name="second")
        first.y_target_unit("m")
        original = series.frame(0).figure
        assert original.get_y_target_unit() == policy
        assert original.data(DataRole.Y).numeric().unit == Unit("mm")
        assert series.frame("second").figure.get_y_unit() == Unit("cm")
        a, b = series.render()
        assert a.output.encode("png", scale=1) == b.output.encode("png", scale=1)
        assert (a.duration_ns, b.duration_ns) == (200_000_000, 350_000_001)
        replay = Frames([a, b]).render()
        assert [f.duration_ns for f in replay] == [a.duration_ns, b.duration_ns]
        assert replay[0].output.encode("png", scale=1) == a.output.encode("png", scale=1)

    path = tmp_path / "physical.toml"
    series.recipe(path)
    rebound = Recipe.read(path).build({
        "frame_0_x": x, "frame_0_y": [10., 20.],
        "second_x": x, "second_y": [1., 2.],
    })
    assert rebound.frame(0).figure.get_y_unit() == Unit("mm")
    assert rebound.frame("second").figure.get_y_target_unit() == UnitTarget.automatic()
    assert rebound.render()[1].output.encode("png", scale=1) == b.output.encode("png", scale=1)


def test_physical_frames_use_the_full_training_extent_and_report_conflicts():
    from lichtung_plot.units import Unit, UnitTarget

    def unit(frame):
        def panels(nodes):
            for node in nodes:
                if node.y_unit is not None:
                    yield node.y_unit
                yield from panels(node.children)
        result, = panels(frame.output.layout_report().nodes)
        return result

    small = lp.line(x=[0., 1.], y=[-2., 2.]).y_unit("mm").y_target_unit(UnitTarget.automatic())
    large = lp.line(x=[0., 1.], y=[0., 300.]).y_unit("cm").y_target_unit(UnitTarget.automatic())
    frames = Frames([(small, 0.1), (large, 0.1)])
    shared = frames.render()
    assert [unit(f) for f in shared] == [Unit("m"), Unit("m")]
    local = frames.domains("per_frame").render()
    assert [unit(f) for f in local] == [Unit("mm"), Unit("m")]
    assert [unit(f) for f in Frames(shared).render()] == [Unit("m"), Unit("m")]
    frames.replace(0, small.y_target_unit("cm")).replace(1, large.y_target_unit("m"))
    assert [unit(f) for f in frames.render()] == [Unit("cm"), Unit("m")]
    with pytest.raises(lp.DataError, match="frame index 1.*y axis"):
        frames.domains("shared").render()
    seconds = lp.line(x=[0., 1.], y=[1., 2.]).y_unit("s")
    with pytest.raises(lp.DataError, match="frame index 1.*y axis"):
        frames.replace(1, seconds).render()


def test_spectral_frames_require_each_source_to_authorize_its_own_conversion():
    from lichtung_plot.layout import PlacePoint
    from lichtung_plot.units import Equivalency, Quantity, Unit

    relation = Equivalency.spectral()
    wavelength = (lp.scatter(x=[500., 600.], y=[0., 1.]).x_unit("nm")
                  .x_limits(400., 800.).x_target_unit("Hz", equivalency=relation))
    frequency = (lp.scatter(x=[599_584_916_000_000., 499_654_096_666_666.7], y=[0., 1.])
                 .x_unit("Hz").x_limits(374_740_572_500_000., 749_481_145_000_000.))
    series = Frames([(wavelength, 0.2), (frequency, 0.35)])
    wavelength.x_target_unit(None)
    captured = series.frame(0).figure
    assert captured.get_x_equivalency() == relation
    assert captured.get_x_unit() == Unit("nm")
    first, second = series.render()
    assert first.output.encode("png", scale=1) == second.output.encode("png", scale=1)
    pin = PlacePoint.project((Quantity(500., "nm"), 0.5))
    frozen, plain = Frames([first, second]).render()
    assert frozen.output.compose(lp.Text("line"), at=pin).encode("svg")
    with pytest.raises(lp.DataError, match="projected x"):
        plain.output.compose(lp.Text("line"), at=pin)
    with pytest.raises(lp.DataError, match="frame index 1.*x axis"):
        series.replace(1, wavelength).render()


def test_fractional_seconds_and_rate_survive_freezing_and_recipe_replay(tmp_path):
    dt = Fraction(1, 30)
    rate = Fraction(30000, 1001)
    frames = Frames([(sheet(), dt)]).push(sheet(240), 1 / rate)
    assert frames.replace(0, sheet(32)).frame(0).duration_fraction == dt
    first, second = frames.render()
    assert first.duration_fraction == dt
    assert second.duration_fraction == 1 / rate
    assert frames.frame(0).duration == float(dt)
    for item in [first, frames.frame(0)]:
        with pytest.raises(lp.DataError, match="nanosecond"):
            _ = item.duration_ns
    frozen = Frames([TimedOutput(first.output, dt), second])
    assert frozen.encode("apng") == frames.encode("apng")
    source = tmp_path / "frozen.toml"
    recipe = frozen.recipe(source)
    inputs = {info.name: first.output for info in recipe.bindings()}
    restored = Recipe.read(source).build(inputs)
    assert [item.duration_fraction for item in restored.render()] == [dt, 1 / rate]
    assert b'data-ends-seconds="1/30 667/10000"' in frozen.encode("html")
    with ZipFile(io.BytesIO(frozen.encode("zip", scale=1))) as archive:
        items = json.loads(archive.read("manifest.json"))["items"]
        assert [item["duration_seconds"] for item in items] == ["1/30", "1001/30000"]
    recipe = frames.get_recipe()
    path = tmp_path / "rate.mp4"
    recipe.set_output(action="animation", output=path, device="mp4", fps=rate)
    source = tmp_path / "rate.toml"
    recipe.write(source)
    assert "30000/1001" in source.read_text() and "1/30s" in source.read_text()
    rebuilt = Recipe.read(source)
    assert rebuilt.build().frame(1).duration_fraction == 1 / rate
    rebuilt.run()
    assert path.read_bytes() == frozen.encode("mp4", fps=rate)


def test_fractional_timing_rejects_inexact_devices_before_publication(tmp_path):
    calls = []
    plot = lp.line(x=[1, 2], y=[2, 3]).x_scale(AxisScale.function(
        lambda v: calls.append(v) or v, lambda v: v,
    ))
    frames = Frames([(plot, Fraction(1, 30))])
    stream = io.BytesIO(b"existing")
    with pytest.raises(lp.DataError, match="centiseconds"):
        frames.write_to(stream, "gif")
    assert stream.getvalue() == b"existing"
    token = CancelToken()
    token.cancel()
    with pytest.raises(CancelledError):
        frames.encode("mp4", fps=Fraction(30000, 1001), cancel=token)
    for device in ("gif", "webp", "mkv", "webm"):
        path = tmp_path / ("existing." + device)
        path.write_bytes(b"old")
        with pytest.raises(lp.DataError):
            frames.save_with(path, device)
        assert path.read_bytes() == b"old"
    assert not calls
    with pytest.raises(lp.DataError):
        Frames([(sheet(), 1 / 30)]).encode("apng")
    for invalid in (Fraction(0), Fraction(-1, 2), Fraction(1, 2**64)):
        with pytest.raises(lp.DataError):
            frames.push(sheet(), invalid)
    for invalid in (Fraction(0), Fraction(-1, 2), Fraction(2001, 2)):
        with pytest.raises(lp.DataError):
            frames.encode("webm", fps=invalid)
    for invalid in (True, "30000/1001", 30000 / 1001):
        with pytest.raises(TypeError):
            frames.encode("mp4", fps=invalid)
    assert len(frames) == 1
