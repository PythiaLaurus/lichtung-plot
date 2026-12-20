# lichtung-plot

Draw scientific figures in Rust. Compare measurements over time, show how a
distribution changes, or put a calibration curve and its residuals side by
side. Choose from 25 plot families and arrange plots, tables and annotations
on one canvas.

[![A calibration plot alongside the distribution of its residuals](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/calibration.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/17_calibration.rs)

**How well does the calibration hold?** Read the relationship on the left
and the spread of errors on the right. Select any figure on this page to open
its runnable Rust example. The examples use synthetic data.

## From measurements to a file

With Rust 1.96 or later, add the renderer to your project:

```sh
cargo add lichtung-plot@0.6.0
```

Source builds require Rust 1.96+, C11 and C++17 compilers, CMake 3.24+,
a build tool such as Make or Ninja, and Perl 5. Video encoding needs no
external FFmpeg executable. MP4 uses OpenH264 built from source.
Before redistribution, see the
[build and distribution notes](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md)
and [Cisco's FAQ](https://www.openh264.org/faq.html).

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
lettering. Use `encode` for bytes or `write_to` for a writer.

## From wavelength to frequency

The [spectral density example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/spectral_density.rs)
in the 0.7 development sources plots a spectrum in W/nm and W/THz. Use
`Equivalency::spectral()` for vacuum wavelengths. For a sample, use
`convert_density` at its wavelength. For a finite bin, use `convert_bin_density`
to keep the total power in that band.

## Which view tells the story?

| How fast does the response change? | What does an average hide? |
| --- | --- |
| [![Three time courses with shaded envelopes](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/time-response.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/16_time_response.rs) | [![Raincloud plot with a density, summary and individual points for each group](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/distributions.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/13_distributions.rs) |
| Compare curves and the bounds you supply. | Read the shape and the individual samples together. |

For the axis labels at full size, open the [response curves](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/time-response.svg) or the [distributions](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/distributions.svg).

Run the calibration example from a checkout with
`cargo run -p lichtung-plot --example 17_calibration`. It writes to the current
directory. Append `-- figures` to put the results in a separate directory.

## Choose your inputs and output

- **Array views or tables:** use the [ndarray](https://crates.io/crates/lichtung-plot-ndarray)
  or [Polars](https://crates.io/crates/lichtung-plot-polars) adapter to select
  columns directly. The core works independently of both.
- **Repeated analyses:** save the plot configuration with `recipe(path)`.
  Rebuild it with fresh observations in memory or from CSV, TSV, JSON, NPY,
  NPZ or Parquet files. The [command-line tool](https://crates.io/crates/lichtung-plot-cli)
  can run the same recipe.
- **Labels and fonts:** install fonts that cover your text on the rendering
  machine. Default SVG uses outlines. Choose `svg_preserve_text` for selectable
  labels when readers have the fonts. The renderer never downloads fonts or data.

[API reference](https://docs.rs/lichtung-plot) ·
[Examples](https://github.com/PythiaLaurus/lichtung-plot/tree/main/crates/lichtung-plot/examples) ·
[English guide](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs/en/src/sections) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs/zh-CN/src/sections)

Licensed under MIT OR Apache-2.0.
