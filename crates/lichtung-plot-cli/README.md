# lichtung-plot-cli

Turn a CSV file into a scientific figure from the command line. Save the column
choices, labels and output settings in a TOML recipe. When the next batch
arrives, replace the data and run the same command.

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

Choose a route:

- Download a [standalone archive](https://github.com/PythiaLaurus/lichtung-plot/releases)
  for your platform, extract it and run `lichtung-plot`. On x86-64 Linux, use
  glibc 2.28 or newer with the system `libstdc++.so.6` runtime.
- Build with Rust: `cargo install lichtung-plot-cli --version 0.7.0 --locked`.
- Install an isolated command with `uv tool install lichtung-plot==0.7.0`. For
  the Python package and command together, use
  `python -m pip install lichtung-plot==0.7.0` or
  `uv add lichtung-plot==0.7.0`; inside a uv project, run
  `uv run lichtung-plot --help`.

Source builds need Rust 1.96+, C11 and C++17 compilers, CMake 3.24+, a build tool
such as Make or Ninja, and Perl 5; video encoding uses source-built OpenH264
without an external FFmpeg executable. Prebuilt archives do not need these tools.
Before redistribution, see the
[build and distribution notes](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md).

## Plot the response to a single dose

The [response curve](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/response.svg)
peaks at four hours. Download the [recipe and CSV](https://github.com/PythiaLaurus/lichtung-plot/tree/main/crates/lichtung-plot-cli/examples/response)
or copy the ten synthetic measurements and recipe below.

Save these two files in one directory. The column names in the recipe match the
CSV header. Here `(h)` and `(%)` are part of the names; to convert measured
values, declare the source units separately in `column_units`.

**response.csv**

```csv
Time (h),Response (%)
0,0
1,24
2,51
3,68
4,74
6,69
8,54
12,31
18,14
24,6
```

**response.toml**

```toml
recipe_version = "0.7.0"

[bindings.data]
path = "response.csv"

[plot]
kind = "line"
title = "Response after a single dose"
input.xy = { binding = "data", x = "Time (h)", y = "Response (%)" }

[output]
action = "image"
image = "response.svg"
```

From that directory, run:

```sh
lichtung-plot check response.toml
lichtung-plot run response.toml
```

Open `response.svg` in a browser. For a print version, change `image` in the
recipe to `"response.pdf"` and run it again.

## Inspect a figure before export

Run these commands from `crates/lichtung-plot-cli/examples/response` or the
directory containing `response.toml` and `response.csv`. The installed Python
command uses the same native implementation. Each line inspects the complete
figure without writing `response.svg`.

```sh
lichtung-plot publication-report response.toml --preset nature --columns 1
lichtung-plot publication-report response.toml --preset nature --columns 1 --dpi 300
lichtung-plot publication-report response.toml --width-mm 89 --no-sampling
lichtung-plot publication-report response.toml --width-mm 89 --raster-width-px 750
lichtung-plot publication-report response.toml --width-mm 89 --json > report.json
```

The first two commands check a Nature main figure at the same 89 mm width,
first at the preset's 450 DPI and then at 300 DPI. `--width-mm 89` selects
custom sizing without publisher-specific thresholds and defaults to 300 DPI.
A fixed 750-pixel grid can model a 375 CSS pixel image on a 2× display. Add
`--transparent --matte '#FFFFFF'` to remove native paper and sample against
white. This leaves authored fills and the contents of flat assets unchanged.
Choose at most one of `--dpi`, `--raster-width-px` and `--no-sampling`.
`--no-sampling` skips the grid and retains static measurements, including
provable clipping and opaque overpaint.

The shell redirects JSON to `report.json`. Read `spec.dpi`, `sample_width_px`
and `sample_height_px` for the selected grid. `min_raster_dpi` measures
embedded bitmaps at final size. Check `findings` and `coverage` even on exit
0. Black axes on white can give a whole-page upper bound of 21:1 while the
points are nearly invisible. Check the counts in `coverage.local_checks`.
Local findings have `scope="local"` and a `site`, separate from the
whole-page upper bound. `color_scale`, `color_separation` and `guide_match`
are static scope checks that also run with `--no-sampling`: `color_scale`
checks periodic source color seams and exact equality between adjacent bin
colors; `color_separation` checks OKLab separation across normal, CVD and
grayscale views for discrete, binned, diverging and component color scopes;
`guide_match` checks mark-to-guide composited OKLab consistency for visible
bound guides. These findings use `scope="static"` and include `scale_scope`
when the source owner is known. Per-row `source_values` remain `not_performed`.
For pages or frames, inspect each entry of `reports` in order. Each includes
an `occurrence` with a zero-based index, optional name and, for frames, exact
duration. Text output numbers pages and frames from one.

## Read a file without a header

The checked-in example `crates/lichtung-plot-cli/examples/headerless/depth.toml`
is complete. From the repository root:

```sh
lichtung-plot check crates/lichtung-plot-cli/examples/headerless/depth.toml
lichtung-plot run crates/lichtung-plot-cli/examples/headerless/depth.toml
```

In `readings.csv`, the first column is time, the middle column is a station code
and the last column is depth; the first row is data. The recipe uses physical
positions before assigning names with `key_map`:

```toml
has_header = false
schema = [{ source = { index = 0 }, dtype = "u16" },
          { source = { index = -1 }, dtype = "f64" }]
null_values = [{ source = { index = -1 }, values = ["NA"] }]
key_map = { time = { index = 0 }, depth = { index = -1 } }
```

Positions start at zero and negative positions count from the end. Use a
position for repeated headers. For unique headers, `schema = { depth = "f64" }`
and `null_values = { depth = ["NA"] }` remain valid. In a record array,
`source = "0"` selects the original header `0`. Each option may address a
physical column only once. Use `null_values = ["NA"]` for all columns.
`check` reads the selected fields and reports invalid values and overlaps. Try
replacing a depth with `NA`: the reader marks it missing and the line plot
reports the affected row because it requires finite coordinates.

## Common tasks

- **Start another chart:** `lichtung-plot template line --input-mode xy -o trend.toml`
  writes an editable starting point. Run `lichtung-plot template --help` to see
  other plot types.
- **Check a font:** `lichtung-plot fonts list` shows installed fonts, and
  `lichtung-plot fonts check "Noto Sans" --json` reports discovery and support
  for a named family. A report can exit successfully even if the family is
  missing.
- **Inspect layout:** `lichtung-plot run response.toml --action layout` prints a
  JSON report with chart element positions; add `-o layout.json` to write it.
- **Combine existing files:** place an image over the chart using CSS pixels:

```sh
lichtung-plot composite response.svg \
  --overlay photo.png --box 40 20 180 120 --fit cover -o assembled.png
```

`check` validates the recipe and required input without publishing files.
Drawn-object selectors and text outlines can require rendering source
figures; a successful check does not guarantee layout or encoding will
succeed. `run` uses the same native renderer as the Rust and Python APIs. Recipes
support complete figures, style transfer and fillable Canvas layouts; see the
[recipe schema](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/recipe-0.7.0.schema.json)
and the [English guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/composition.md)
or [中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/composition.md)
for recipe keys, file formats and binding units.

Licensed under MIT OR Apache-2.0.
