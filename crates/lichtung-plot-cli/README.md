# lichtung-plot-cli

Turn a CSV file into a scientific figure from the command line. Save the
column choices, labels and output settings in a short TOML recipe. When the
next batch arrives, replace the data and run the same command.

[![A response curve rising to 74 percent at four hours and then falling](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/response.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-cli/examples/response/response.toml)

**When does the response peak?** Recreate this figure from ten synthetic
measurements with the [recipe and CSV](https://github.com/PythiaLaurus/lichtung-plot/tree/main/crates/lichtung-plot-cli/examples/response)
below.

## Install the command

Pick one route:

- Download a [standalone archive](https://github.com/PythiaLaurus/lichtung-plot/releases)
  for your platform, extract it and run `lichtung-plot`. On x86-64 Linux,
  use glibc 2.28 or newer with the system `libstdc++.so.6` runtime.
- Build with Rust: `cargo install lichtung-plot-cli --version 0.6.0 --locked`.
- Install an isolated command with `uv tool install lichtung-plot==0.6.0`. For the
  Python API and command together, use `python -m pip install lichtung-plot==0.6.0`
  or `uv add lichtung-plot==0.6.0`. In a uv project, use `uv run lichtung-plot --help`.

Source builds require Rust 1.96+, C11 and C++17 compilers, CMake 3.24+,
a build tool such as Make or Ninja, and Perl 5. Video encoding needs no
external FFmpeg executable. MP4 uses OpenH264 built from source.
Before redistribution, see the
[build and distribution notes](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md)
and [Cisco's FAQ](https://www.openh264.org/faq.html).

## Recreate the figure

Save these two files in the same directory. The column names in the recipe
match the CSV header, including the units. The example below runs with the
0.6.0 release. For a build from this development branch, use the checked-in
`examples/response/response.toml` with its matching recipe version.

**`response.csv`**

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

**`response.toml`**

```toml
recipe_version = "0.6.0"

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

Open `response.svg` in your browser. For a print version, change `image` in
the recipe to `"response.pdf"` and run it again.

## Read a file without a header (0.7.0)

Run the checked-in example from the CLI package directory:

```sh
lichtung-plot check examples/headerless/depth.toml
lichtung-plot run examples/headerless/depth.toml
```

In `examples/headerless/readings.csv`, the first column is time, the middle
column is a station code and the last column is depth. The first row is data.
The recipe uses the physical positions before assigning names with `key_map`:

```toml
has_header = false
schema = [{ source = { index = 0 }, dtype = "u16" },
          { source = { index = -1 }, dtype = "f64" }]
null_values = [{ source = { index = -1 }, values = ["NA"] }]
key_map = { time = { index = 0 }, depth = { index = -1 } }
```

Positions start at zero and negative positions count from the end. Use a
position for a repeated header. For unique headers, `schema = { depth = "f64" }`
and `null_values = { depth = ["NA"] }` remain valid. In a record array,
`source = "0"` selects the original header `0`. Each option may address a
physical column only once. Use `null_values = ["NA"]` for all columns.
`check` reads the selected fields and reports invalid values and overlaps.
Try replacing a depth with `NA`: the reader marks it missing and the line
plot reports the affected row because it requires finite coordinates.

## Go further

- **Start another chart:** `lichtung-plot template line --input-mode xy -o trend.toml`
  creates an editable starting point. Run `lichtung-plot template --help` to
  see the other plot types.
- **Check a label:** `lichtung-plot fonts list` shows installed fonts.
- **Inspect the layout:** `lichtung-plot run response.toml --action layout`
  prints a JSON report with the positions of the chart elements.
- **Combine existing files:** place an image on the chart using CSS pixels:

```sh
lichtung-plot composite response.svg \
  --overlay photo.png --box 40 20 180 120 --fit cover -o assembled.png
```

For a larger composite PNG, add `--output-width 1600`. Use
`lichtung-plot composite --help` for sizing and placement options.

## Inline LaTeX from Rust

Add `lichtung-plot-cli` alongside `lichtung-plot` to prepare an inline graphic
from a trusted LaTeX math body. Provide Tectonic 0.15.0 with a populated local
cache, including the required packages and fonts, and Ghostscript 10. The
defaults look for `tectonic` and `gs` on `PATH`; use `.tectonic(path)` and
`.ghostscript(path)` to select specific executables.

```rust
use lichtung_plot::{Text, TextRun};
use lichtung_plot_cli::{LocalLatex, LocalLatexError};

fn caption() -> Result<Text, LocalLatexError> {
    let tex = LocalLatex::default().preamble(r"\usepackage{amsmath}");
    let equation = tex.math(r"x_i=\frac{\alpha}{\sqrt{1+t^2}}", 16.0)?;
    Ok(Text::runs(vec![TextRun::formula(equation)
        .alt_text("x sub i equals alpha over the square root of one plus t squared")]))
}
```

`math` runs offline and returns a reusable `FormulaBox`. The nominal 10 TeX pt
em scales to 16 CSS pixels here. The transparent graphic, baseline and advance
travel together, so rendering and replay need no tools. See the
[producer contract](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/05_LAYOUT_SYSTEM.md#local-latex-producer)
for sizing and supported inputs.

Licensed under MIT OR Apache-2.0.
