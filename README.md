# lichtung-plot

**[简体中文](README.zh-CN.md)**

Create scientific figures in Rust or Python, arrange them in named panels, and
publish the same rendering as SVG, PNG or PDF. Combine figures in a bookmarked
report or prepare them for a LaTeX paper.

Choose from 25 scientific plot families, drawing panels and tables. Keep
measurements in the units you recorded and choose the units to show on each
axis. Add mathematical labels and reuse the recipe with new observations.

## Gallery

These examples use synthetic data. Select a figure to enlarge it. The
Rust and Python links open the complete examples.

[![Calibration points and fitted line beside a histogram and density curve of errors from the generating model][calibration]][calibration]

**Calibration and residuals.** Compare the fitted response with the spread of
errors around the known generating line. [Rust example][calibration-code]

| Response over time | Completion times |
| --- | --- |
| [![Three response curves with supplied bounds, separating over 24 hours][time-response]][time-response] | [![Rainclouds showing densities, quartiles and individual times for three conditions][distributions]][distributions] |
| Line + band · [Rust][time-response-code] | Raincloud · [Rust][distributions-code] |

| Gene expression | Regional effects |
| --- | --- |
| [![Heatmap of eight response programs over time, with red for increases and blue for decreases][expression-heatmap]][expression-heatmap] | [![Forest plot of seven effect estimates with supplied intervals and a reference line at zero][effect-intervals]][effect-intervals] |
| Heatmap · [Rust][expression-heatmap-code] | Forest plot · [Rust][effect-intervals-code] |

[![Four panels showing two trends, bars with intervals, a missing estimate and a heatmap with two highlighted cells][scientific-composition]][scientific-composition]

**Four views of an experiment.** The lower-left panel keeps the missing
estimate visible alongside two measured outcomes. [Python example][scientific-composition-code]

[calibration]: docs/readme-images/calibration.svg
[calibration-code]: crates/lichtung-plot/examples/17_calibration.rs
[time-response]: docs/readme-images/time-response.svg
[time-response-code]: crates/lichtung-plot/examples/16_time_response.rs
[distributions]: docs/readme-images/distributions.svg
[distributions-code]: crates/lichtung-plot/examples/13_distributions.rs
[expression-heatmap]: docs/readme-images/expression-heatmap.svg
[expression-heatmap-code]: crates/lichtung-plot/examples/14_expression_heatmap.rs
[effect-intervals]: docs/readme-images/effect-intervals.svg
[effect-intervals-code]: crates/lichtung-plot/examples/15_effect_intervals.rs
[scientific-composition]: docs/readme-images/scientific-composition.svg
[scientific-composition-code]: bindings/python/examples/scientific_composition.py

Browse the [English](docs/en/src/sections) or [Chinese](docs/zh-CN/src/sections)
guide; guide build instructions are in [docs/README.md](docs/README.md).

## Install

For the 0.7.0 release, install the matching package from
[crates.io](https://crates.io/crates/lichtung-plot) or
[PyPI](https://pypi.org/project/lichtung-plot/):

```sh
cargo add lichtung-plot@0.7.0
python -m pip install lichtung-plot==0.7.0
```

The renderer and the ndarray and Polars adapters are separate Rust packages; a
core-only dependency needs neither adapter. A pip install also includes the
`lichtung-plot` command. Choose another route for the command:

```sh
uv tool install lichtung-plot==0.7.0
# Import the package and run the command in a uv project:
uv add lichtung-plot==0.7.0
uv run lichtung-plot --help
# Native Rust installation:
cargo install lichtung-plot-cli --version 0.7.0 --locked
```

See [releases](https://github.com/PythiaLaurus/lichtung-plot/releases) for
published archives, platform verification and checksums. To build the command
from this checkout, run `cargo install --locked --path crates/lichtung-plot-cli`.

Rust needs version 1.96 or newer. Use standard CPython 3.10 or newer with the
GIL enabled; compatible wheels use the stable ABI. Python lists and tuples need
no additional packages; install NumPy, pandas or eager Polars separately when
your data uses them. The Polars bridge requires `polars==1.41.2` and
`polars-runtime-32==1.41.2`. Rendering
uses installed system fonts; the renderer never downloads fonts or data.

**Building from source.** Rust packages and Python source distributions need
Rust 1.96+, C11 and C++17 compilers, CMake 3.24+, a build tool such as Make or
Ninja, and Perl 5. Video encoding needs no external FFmpeg executable; MP4 uses
OpenH264 built from source. Prebuilt wheels and standalone commands skip these
steps. Before redistributing a build, read the
[build and distribution notes](docs/codec-distribution.md); no Cisco binary
patent coverage is asserted.

## Make a figure

Rust:

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    Plot::line(
        NumericValues::new("Time (h)", [0., 5., 20.]),
        NumericValues::new("Response", [1., 2., 3.]),
    )
    .title("Response over time")
    .svg("response")?;
    Ok(())
}
```

Python: reserve space for notes and fill it by name later.

```python
from lichtung_plot import Canvas, line
from lichtung_plot.layout import RectRef

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("Response")
page = Canvas.grid(1, 2).panel(0, 0, trend, name="trend")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Three measurement times.")

out = page.render()
area = out.layout_report().rect(RectRef.plot_area("trend"))
out.svg("response")
attachment = out.encode("png", width=1200)
```

Rendering returns a frozen `Output`, whether you call `render()` or export
directly from a plot as in the Rust example. Use that output to publish at
another size, encode to bytes or write to a stream without repeating
statistical preparation, font discovery or layout. Use the layout report to
position fixed SVG or PNG assets in the figure.

## Change the units of a spectrum

A detector records power per nanometre. To compare it with a spectrum in
terahertz, convert both axes: frequency runs in the opposite direction, and each
watt now spans a different interval. A band from 475 to 525 nm averaging
0.7 W/nm still carries 35 W after conversion.

The [Rust](crates/lichtung-plot/examples/spectral_density.rs) and
[Python](bindings/python/examples/scientific_units.py) examples show how to
convert individual samples and whole bands. The
[units guide](docs/en/src/sections/axes.md#measurements) also covers automatic
prefixes, physical limits and sound pressure references; the
[Chinese guide](docs/zh-CN/src/sections/axes.md#measurements) mirrors it.

## Reuse a declaration

Extract an editable TOML recipe without keeping the observations in the file:

```python
recipe = trend.recipe("response.toml")
next_month = recipe.build({"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]})
next_month.svg("next-month")
```

Recipes can be complete figures, style-only transfers or fillable Canvas layouts.
Named bindings accept memory inputs and local CSV, TSV, JSON, NPY, NPZ and
Parquet sources. The command uses the same declaration grammar and native engine:

```sh
lichtung-plot fonts list
lichtung-plot template line --input-mode xy -o trend.toml
# Supply the marked selections and local data source in trend.toml.
lichtung-plot check trend.toml
lichtung-plot run trend.toml --action image -o trend.svg
lichtung-plot run trend.toml --action layout
```

Use `lichtung-plot composite` to place local SVG or PNG files over existing
outputs. See the [CLI README](crates/lichtung-plot-cli/README.md), the
[Python reference](bindings/python/REFERENCE.md), the
[recipe schema](specs/recipe-0.7.0.schema.json) and the
[data and recipe contract](specs/09_DATA_ADAPTERS.md) for supported fields and
formats.

## Documentation

- [Rust API documentation](https://docs.rs/lichtung-plot)
- [English guide](docs/en/src/sections) · [简体中文指南](docs/zh-CN/src/sections)
- [Python reference](bindings/python/REFERENCE.md)
- [Changelog and 0.x migrations](CHANGELOG.md)
- [Guide build instructions](docs/README.md)

Applications decide the scientific analysis and supply inferential results and
annotations. The renderer owns preparation, layout and publication, works
offline, and does not depend on another `lichtung-*` crate.

Licensed under MIT OR Apache-2.0.
