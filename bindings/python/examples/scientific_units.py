"""Convert RMS pressures and spectral densities, preserving physical references."""

from math import isclose
from pathlib import Path
import sys

from lichtung_plot import line
from lichtung_plot.data import DataRole
from lichtung_plot.units import Equivalency, Quantity, Unit


def sound_levels(directory: Path) -> None:
    # One measured RMS pressure, expressed relative to three different pressures.
    readings = [20., 50., 100., 200., 100.]
    pressure = line(x=[0., 1., 2., 3., 4.], y=readings).x_unit("s").y_unit("µPa")
    levels = (
        Unit("dB_SPL_20uPa"),
        Unit("dB_SPL_1uPa"),
        Unit.log_level("SPL", Quantity(5, "µPa"), kind="rms_sound_pressure"),
    )
    for level in levels:
        reference = level.reference
        assert reference is not None
        plot = pressure.copy().y_target_unit(level).title("RMS sound pressure")
        plot.x_label("Time (s)").y_label(level.format("unicode"))
        plot.svg(directory / f"pressure-re-{reference.value:g}uPa")
        assert list(plot.data(DataRole.Y).numeric()) == readings

    # The reference determines what the zero level measures.
    assert Quantity(0, "dBu_audio").to("mV").value == 775
    assert Quantity(0, "dBu_field").to("µV/m").value == 1
    assert Quantity(0, "dBµW").to("µW").value == 1

    # A factor of ten in power and a factor of ten in amplitude differ in dB.
    ratio = Quantity(10, "1")
    assert ratio.to(Unit.log_ratio("dB", "power")).value == 10
    assert ratio.to(Unit.log_ratio("dB", "amplitude")).value == 20


def spectral_power(directory: Path) -> None:
    # Synthetic spectral power density sampled per nanometre in vacuum.
    wavelengths = [400., 450., 500., 550., 600., 650., 700.]
    watts_per_nm = [0.2, 0.3, 0.7, 0.9, 0.6, 0.4, 0.1]
    frequency = Unit("nm").converter_to("THz", equivalency=Equivalency.spectral())
    # Keep each ordinate with its abscissa as frequency reverses the order.
    samples = [
        (frequency.convert(x), frequency.convert_density(x, y))
        for x, y in zip(wavelengths, watts_per_nm, strict=True)
    ]
    x_thz, watts_per_thz = zip(*reversed(samples))
    plot = line(x=x_thz, y=watts_per_thz).x_unit("THz").y_unit("W/THz")
    plot.title("Spectral power density").x_label("Frequency (THz)").y_label("Power density (W/THz)")
    plot.svg(directory / "spectral-power")

    # A finite bin has an average density. Its integrated power stays fixed.
    band = (475., 525.)
    low, high = frequency.convert_interval(band)
    average = frequency.convert_bin_density(band, density=0.7)
    assert isclose(average * (high - low), 35.)
    sigma = frequency.propagate_uncertainty(at=500., uncertainty=2.)
    print(f"500 nm with 2 nm standard uncertainty: {frequency.convert(500.):.3f} ± {sigma:.3f} THz (first order)")


def main(directory: Path) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    sound_levels(directory)
    spectral_power(directory)


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path.cwd())
