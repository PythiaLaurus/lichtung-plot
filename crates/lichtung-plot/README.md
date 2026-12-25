# lichtung-plot

Draw scientific figures in Rust. Compare measurements over time, show how a
distribution changes, or put a calibration curve and its residuals side by side.
Choose from 40 plot families and arrange plots, tables and annotations on one
canvas. Measurements keep their recorded units while each axis chooses the units
to display.

<p align="center">
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/30_lorenz.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/lorenz.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/31_double_well.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/double_well.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/33_planets.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/planets.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/32_interference.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/interference.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/35_evoked.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/evoked.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/34_phyllotaxis.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/phyllotaxis.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/36_wings.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/wings.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/37_uplift.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/uplift.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/38_photons.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/photons.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/40_generation.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/generation.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/41_dipole.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/dipole.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/39_latency.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/latency.svg" width="320" alt=""></a>
</p>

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

## Run a gallery example

From a checkout, recreate the calibration figure:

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
