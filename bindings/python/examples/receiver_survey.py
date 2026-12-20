"""Map a receiver survey with a dBm color scale and measured sample sizes."""

from pathlib import Path
import sys

import lichtung_plot as lp
from lichtung_plot.data import NumericValues
from lichtung_plot.scales import ContinuousColorScale, ScaleChannel, SizeScale


def main(directory: Path) -> None:
    directory.mkdir(parents=True, exist_ok=True)
    # Synthetic readings. A longer integration makes a larger marker.
    exposure = NumericValues.measured([500., 750., 1000., 1250., 1500., 2000.], "ms", name="Exposure")
    power = [.001, .01, .02, .1, .25, 1.]
    plot = lp.scatter(x=[0., 10., 20., 0., 10., 20.], y=[0., 0., 0., 10., 10., 10.])
    plot.x_label("East (m)").y_label("North (m)").size(1080, 560)
    plot.point_color(numeric=power, name="Received power", unit="mW")
    plot.scale_target_unit(ScaleChannel.POINT_COLOR, "dBm")
    # The fixed color target is already dBm when these thresholds are attached.
    plot.continuous_color_scale(ContinuousColorScale.binned([-30., -20., -10., 0.]))
    plot.point_size(exposure, SizeScale.area(3., 12.)).scale_target_unit(ScaleChannel.SIZE, "s")
    plot.svg(directory / "receiver-survey.svg")


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path.cwd())
