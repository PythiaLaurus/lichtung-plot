# Lichtung Plot for Python

Turn a list of measurements into a figure for a paper, a slide, or a notebook.
Start with one plot, then arrange several views on a shared page. The same
figure can supply a PDF for print and a PNG for a colleague.

[![Four panels showing two response curves, estimates with intervals, an unavailable estimate and a heatmap](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/scientific-composition.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/scientific_composition.py)

**Four views of an experiment.** The lower-left panel keeps a missing estimate
visible beside the two measured outcomes. Select the figure to open the
[complete Python example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/scientific_composition.py).
Open the [full-size figure](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/scientific-composition.svg) to read the labels. All data in these examples are synthetic.

## Make your first figure

Use standard CPython 3.10 or newer with the GIL enabled. Lists and tuples
work with the base installation.

```sh
python -m pip install lichtung-plot==0.7.0
```

In a uv project, use `uv add lichtung-plot==0.7.0`. Both installations include the
`lichtung-plot` command. Run `uv run lichtung-plot --help` in the project.
For the command alone, use `uv tool install lichtung-plot==0.7.0` in isolation.
If no compatible wheel is available, pip may try a source build.

Source builds require Rust 1.96+, C11 and C++17 compilers, CMake 3.24+,
a build tool such as Make or Ninja, and Perl 5. Video encoding needs no
external FFmpeg executable. MP4 uses OpenH264 built from source.
Before redistribution, see the
[build and distribution notes](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md)
and [Cisco's FAQ](https://www.openh264.org/faq.html).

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
holds PNG bytes ready for a report or attachment.

## Choose a physical reference

A pressure of 20 µPa corresponds to 0 dB relative to 20 µPa, or about
26.02 dB relative to 1 µPa. The [scientific units example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/scientific_units.py)
plots the same readings against three
references. It also shows how to convert spectral power densities and
keep the total power in a wavelength band.

## Leave room for notes

Give the chart and the empty space names when you arrange the page. Later,
you can fill the space without looking up its row and column.

```python
from lichtung_plot import Canvas

page = Canvas.grid(1, 2).panel(0, 0, trend, name="trend")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Peak response", body="74% at 4 hours.")
page.pdf("annotated.pdf")
```

A panel captures its contents when you insert it. To show a revised plot, use
`page.panel("trend", revised, overwrite=True)`. To name a panel you placed
earlier, use `page.name_panel(0, 0, "trend")`.

## Work with your own data

- **Arrays and tables.** See [the same assay plotted four ways](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/four_inputs.py)
  using lists, NumPy, pandas and eager Polars. Install only the providers you
  use. For Polars, use `polars==1.41.2` with `polars-runtime-32==1.41.2`.
- **Measured data.** Pass Pint or Astropy quantities, select Pint-Pandas columns
  or preserve unit metadata on Arrow fields. See [supported versions and examples](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md#bind-measurements-and-arrow-columns).
- **Uncertainty and comparisons.** [Show supplied results](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/supplied_results.py)
  alongside the observations that motivated them. You choose the analysis and
  supply its estimates and intervals.
- **Recurring reports.** [Reuse a page layout](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/examples/reusable_canvas.py)
  or save an editable recipe and bind new measurements next month.

## Find a plotting task

[Python reference](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md) ·
[English guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/python.md) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/python.md) ·
[More figures](https://github.com/PythiaLaurus/lichtung-plot/blob/main/README.md#gallery)

The renderer uses installed fonts. Run `lichtung-plot fonts list` to check
what is available. A matching wheel needs no Rust compiler. See the
[release downloads](https://github.com/PythiaLaurus/lichtung-plot/releases) for Linux x86-64, Windows x64 and
macOS Apple silicon builds, system requirements and checksums.

Licensed under MIT OR Apache-2.0.
