"""Finite palette observations and same-output pixel checks."""

import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset
from lichtung_plot.scales import (
    ColorStop, CvdSpec, DivergingGradient, QualitativePalette, SequentialGradient, contrast_ratio,
)
from lichtung_plot.style import OpaqueColor

RED = OpaqueColor(255, 0, 0)
BLUE = OpaqueColor(0, 0, 255)
WHITE = OpaqueColor(255, 255, 255)


def test_observer_validation_and_linear_rgb():
    palette = QualitativePalette.fixed([RED])
    spec = CvdSpec.deutan()
    assert (spec.mode, spec.severity) == ("deutan", 1.0)
    assert CvdSpec.grayscale().severity is None
    with pytest.raises(AttributeError):
        spec.severity = 0.1
    assert palette.simulate_cvd(spec).colors == (OpaqueColor(163, 144, 0),)
    assert palette.simulate_cvd("protan", severity=0.37).colors == (OpaqueColor(198, 79, 0),)
    assert palette.simulate_cvd("tritan", severity=0) == palette
    assert palette.simulate_cvd("grayscale").colors == (OpaqueColor(127, 127, 127),)
    for severity in (-0.1, 1.01, float("inf"), float("nan")):
        with pytest.raises(ValueError, match="severity"):
            CvdSpec.protan(severity)
        with pytest.raises(ValueError, match="severity"):
            palette.simulate_cvd("tritan", severity=severity)
    for mode in ("grayscale", spec):
        with pytest.raises(TypeError, match="severity"):
            palette.simulate_cvd(mode, severity=1.0)
    with pytest.raises(ValueError, match="mode"):
        palette.min_perceptual_distance(cvd="unknown")
    assert palette.min_perceptual_distance() is None


def test_observe_fixed_samples_only():
    palette = QualitativePalette.extendable([RED, BLUE])
    with pytest.raises(ValueError, match="sample"):
        palette.simulate_cvd("deutan")
    with pytest.raises(ValueError, match="sample"):
        palette.min_perceptual_distance()
    gradient = SequentialGradient.blend([RED, BLUE])
    diverging = DivergingGradient([ColorStop(0, RED), ColorStop(0.5, WHITE), ColorStop(1, BLUE)])
    spec = CvdSpec.deutan(0.5)
    for sample in (palette.sample(5), gradient.sample(3), diverging.sample(5)):
        preview = sample.simulate_cvd(spec)
        assert preview.capacity == "fixed"
        assert preview.colors == tuple(
            QualitativePalette.fixed([color]).simulate_cvd(spec).colors[0]
            for color in sample.colors
        )
        assert preview.min_perceptual_distance() == sample.min_perceptual_distance(cvd=spec)
        with pytest.raises(ValueError):
            preview.sample(len(sample.colors) + 1)
    repeated = QualitativePalette.fixed([RED, BLUE, BLUE, RED])
    assert repeated.min_perceptual_distance(cvd="tritan") == (0, 0, 3)


def test_visible_contrast():
    black = lp.Color(0, 0, 0)
    half = black.copy_with(alpha=0.5)
    assert contrast_ratio(black, WHITE) == pytest.approx(21)
    assert contrast_ratio(half, WHITE) == pytest.approx(1.05 / 0.55)
    with pytest.raises(ValueError, match="backdrop"):
        contrast_ratio(black, half)
    with pytest.raises(ValueError, match="opaque"):
        contrast_ratio(black, half, backdrop=half)
    assert contrast_ratio(half, half, backdrop=WHITE) == pytest.approx(0.55 / 0.30)


def test_observe_straight_channels_of_frozen_output():
    asset = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">'
        b'<rect width="2" height="1" fill="red" fill-opacity="0.5"/></svg>'
    )
    out = lp.compose(asset, []).output
    before = out.pixels().view.tobytes()
    spec = CvdSpec.deutan()
    assert out.simulate_cvd(spec).view.tolist() == [
        [[163, 144, 0, 128]] * 2, [[0, 0, 0, 0]] * 2,
    ]
    for matte in (BLUE, WHITE):
        source = out.pixels(matte=matte).view.tolist()[0][0]
        seen = QualitativePalette.fixed([OpaqueColor(*source[:3])]).simulate_cvd(spec).colors[0]
        px = out.simulate_cvd("deutan", matte=matte, pixel_format="rgb8", row_order="bottom_up")
        assert px.view.tolist()[1][0] == [seen.red, seen.green, seen.blue]
    assert out.simulate_cvd("grayscale", scale=2).width == 4
    with pytest.raises(TypeError, match="severity"):
        out.simulate_cvd(spec, severity=None)
    assert out.pixels().view.tobytes() == before

def test_observation_does_not_run_formatters_again():
    calls = 0

    def tick(context):
        nonlocal calls
        calls += 1
        return context.format_builtin()

    plot = lp.scatter(x=[0, 1, 2], y=[0, 2, 1]).size(520, 360)
    plot.x_tick_format(lp.NumericFormat.value_function(tick))
    out = plot.render()
    rendered = calls
    assert rendered > 0
    out.simulate_cvd("tritan", severity=0.37, matte=WHITE)
    assert calls == rendered
