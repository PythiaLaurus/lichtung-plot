# Lichtung Plot for Python

Turn a list of measurements into a figure for a paper, a slide, or a notebook.
Start with one plot, then arrange several views on a shared page. The same
figure can supply a PDF for print and a PNG for a colleague.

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

[calibration]: https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/calibration.svg
[calibration-code]: https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/17_calibration.rs
[time-response]: https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/time-response.svg
[time-response-code]: https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/16_time_response.rs
[distributions]: https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/distributions.svg
[distributions-code]: https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/13_distributions.rs
[expression-heatmap]: https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/expression-heatmap.svg
[expression-heatmap-code]: https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/14_expression_heatmap.rs
[effect-intervals]: https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/effect-intervals.svg
[effect-intervals-code]: https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/15_effect_intervals.rs
[scientific-composition]: https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/scientific-composition.svg
[scientific-composition-code]: https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/scientific_composition.py

## Install

Use standard CPython 3.10 or newer with the GIL enabled. Lists and tuples work
with the base installation.

```sh
python -m pip install lichtung-plot==0.7.0
```

In a uv project, use `uv add lichtung-plot==0.7.0`. Both installations include
the `lichtung-plot` command; run `uv run lichtung-plot --help` in the project.
For the command alone, use `uv tool install lichtung-plot==0.7.0` in isolation.
A compatible wheel needs no Rust compiler; if no wheel matches your platform,
pip may try a source build. Source builds need Rust 1.96+, C11 and C++17
compilers, CMake 3.24+, a build tool such as Make or Ninja, and Perl 5. Video
encoding uses source-built OpenH264 without an external FFmpeg executable.
Before redistribution, see the
[build and distribution notes](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md)
and [Cisco's FAQ](https://www.openh264.org/faq.html).

Install optional data providers only when you use them: NumPy, pandas, eager
Polars, Pint, Astropy, Pint-Pandas or PyArrow. The Polars bridge requires
`polars==1.41.2` and `polars-runtime-32==1.41.2` and does not require
PyArrow. Supported versions and column features are listed in the
[Python reference](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md).

## Make your first figure

```python
from lichtung_plot import line

trend = (
    line(x=[0, 1, 2, 4, 8, 12], y=[0, 24, 51, 74, 54, 31])
    .title("Response after a single dose")
    .x_label("Time (h)")
    .y_label("Response (%)")
)
figure = trend.svg("response.svg")
figure.pdf("response.pdf")
preview = figure.encode("png", width=1200)
```

Open `response.svg` in a browser. `figure` keeps the layout and lettering you
just saw, so you can export it again without recalculating the plot. `preview`
holds PNG bytes ready for a report or attachment; `figure.write_to(stream, ...)`
writes the same frozen output to a stream. See the
[English guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/output.md)
for PDF text, regions and animation.

## Leave room for notes

Give the chart and the empty space names when you arrange the page. Later, you
can fill the space without looking up its row and column.

```python
from lichtung_plot import Canvas

page = Canvas.grid(1, 2).panel(0, 0, trend, name="trend")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Peak response", body="74% at 4 hours.")
page.pdf("annotated.pdf")
```

A panel captures its contents when you insert it. To show a revised plot, use
`page.panel("trend", revised, overwrite=True)`. To name a panel you placed
earlier, use `page.name_panel(0, 0, "trend")`. Use `Canvas.free()` for
fractional or pixel placement, and `Canvas.facet_zoom(...)` for an overview
with a detail view.

## Work with your own data

- **Arrays and tables:** see
  [the same assay plotted four ways](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/four_inputs.py)
  using lists, NumPy, pandas and eager Polars. Install only the providers you
  use. The Polars route uses `polars==1.41.2` with `polars-runtime-32==1.41.2`.
- **Measured data:** pass Pint or Astropy quantities, select Pint-Pandas columns
  or preserve unit metadata on Arrow fields. See
  [supported versions and examples](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md#bind-measurements-and-arrow-columns).
- **Uncertainty and comparisons:**
  [show supplied results](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/supplied_results.py)
  alongside the observations that motivated them. You choose the analysis and
  supply its estimates and intervals.
- **Recurring reports:** [reuse a page layout](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/reusable_canvas.py)
  or save an editable TOML recipe and bind new measurements next month.

## Choose a physical reference

A pressure of 20 µPa corresponds to 0 dB relative to 20 µPa, or about
26.02 dB relative to 1 µPa. The
[scientific units example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/scientific_units.py)
plots the same readings against three references. It also shows how to convert
spectral power densities and keep the total power in a wavelength band. The
[units guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/axes.md#measurements)
covers display targets, automatic prefixes, distribution units and sound
pressure references.

## Explore more examples

Compare the same measurements in a journal column, on a slide and on a poster
with [reading_sizes.py](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/reading_sizes.py).
It writes SVG and PDF files and shows how to check the smallest lettering
at the intended print width with `output.publication_report(spec)`.

Run any complete example with the interpreter where you installed the package,
for example:

```sh
python bindings/python/examples/scientific_composition.py
```

With no argument, an example writes its outputs into the current working
directory; an optional directory argument redirects them. Browse:
[Python reference](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md) ·
[English guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/python.md) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/python.md) ·
[Python examples](https://github.com/PythiaLaurus/lichtung-plot/tree/main/bindings/python/examples)

The renderer uses installed system fonts. Run `lichtung-plot fonts list` to
check what is available; the package never downloads fonts or data. See the
[release downloads](https://github.com/PythiaLaurus/lichtung-plot/releases) for
Linux x86-64, Windows x64 and macOS Apple silicon builds, system requirements
and checksums.

Licensed under MIT OR Apache-2.0.
