# lichtung-plot

Draw scientific figures in Rust. Compare measurements over time, show how a
distribution changes, or put a calibration curve and its residuals side by side.
Choose from 25 plot families and arrange plots, tables and annotations on one
canvas. Measurements keep their recorded units while each axis chooses the units
to display.

[![A calibration plot alongside the distribution of its residuals](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/calibration.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/17_calibration.rs)

**How well does the calibration hold?** Read the relationship on the left and
the spread of errors on the right. Select a figure to open its runnable Rust
example. The examples use synthetic data.

## Install

Add the renderer with Rust 1.96 or newer:

```sh
cargo add lichtung-plot@0.7.0
```

Cargo builds the renderer from source, including when you use crates.io.
You need Rust 1.96+, C11 and C++17 compilers, CMake 3.24+, a build tool
such as Make or Ninja, and Perl 5; video encoding uses source-built OpenH264
without an external FFmpeg executable. Before redistribution, see the
[build and distribution notes](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md)
and [Cisco's FAQ](https://www.openh264.org/faq.html).

## From measurements to a file

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let response = Plot::line(
        NumericValues::new("Time (h)", [0., 1., 2., 4., 8., 12.]),
        NumericValues::new("Response (%)", [0., 24., 51., 74., 54., 31.]),
    )
    .title("Response after a single dose");

    let figure = response.svg("response.svg")?;
    figure.pdf("response.pdf")?;
    figure.png_preview("response.png")?;
    Ok(())
}
```

Open `response.svg` in a browser. The first export returns an `Output` that
keeps the finished layout, so the PDF and preview use the same positions and
lettering. Use `encode` for bytes or `write_to` for a writer. SVG outlines text
by default; use `svg_preserve_text` when readers have the fonts and need
selectable labels.

## Work with measured units

The [spectral density example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/spectral_density.rs)
plots a spectrum in W/nm and W/THz. Select `Equivalency::spectral()` for vacuum
wavelengths. For a sample, use `convert_density` at its wavelength; for a finite
band, use `convert_bin_density` to keep the total power in that band.

The [units and axes guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/axes.md#measurements)
covers display targets, automatic prefixes, physical windows, distribution units
and sound pressure references.

## Choose a view

| How fast does the response change? | What does an average hide? |
| --- | --- |
| [![Three time courses with shaded envelopes](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/time-response.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/16_time_response.rs) | [![Raincloud plot with a density, summary and individual points for each group](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/distributions.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/13_distributions.rs) |
| Compare curves and the bounds you supply. | Read the shape and individual samples together. |

Open the [response curves](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/time-response.svg)
or [distributions](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/distributions.svg)
at full size to read the labels.

Run an example from a checkout:

```sh
cargo run --locked --offline -p lichtung-plot --example 17_calibration
```

Examples write to the current directory by default; append `-- figures` to put
the results in another directory.

## Choose inputs and outputs

- **Array views or tables:** use the
  [ndarray](https://crates.io/crates/lichtung-plot-ndarray) or
  [Polars](https://crates.io/crates/lichtung-plot-polars) adapter to select
  columns directly. The core works independently of both.
- **Repeated analyses:** save the plot configuration with `recipe(path)` and
  rebuild it with fresh observations in memory or from CSV, TSV, JSON, NPY, NPZ
  or Parquet files. The [command-line tool](https://crates.io/crates/lichtung-plot-cli)
  runs the same recipe.
- **Print size:** the [reading sizes example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/reading_sizes.rs)
  compares a fresh single-column layout with a reduced double-column figure.
  Use `Output::publication_report` to check lettering and strokes at the target width.
- **Labels and fonts:** install fonts that cover your text on the rendering
  machine. The renderer never downloads fonts or data. Default SVG outlines text;
  `svg_preserve_text` keeps selectable labels when readers have the fonts.

[API reference](https://docs.rs/lichtung-plot) ·
[Examples](https://github.com/PythiaLaurus/lichtung-plot/tree/main/crates/lichtung-plot/examples) ·
[English guide](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs/en/src/sections) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs/zh-CN/src/sections) ·
[Python binding](https://github.com/PythiaLaurus/lichtung-plot/tree/main/bindings/python)

Licensed under MIT OR Apache-2.0.
