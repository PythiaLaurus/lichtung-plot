<a id="installation"></a>
## Installation and first plot

[简体中文](../zh-CN/index.html#installation)

This guide covers the Rust and Python APIs in the local **0.8.0 development checkout**. Use that checkout for the examples, including the new plot families.
Rust builds require Rust 1.96 or newer. The renderer, the [ndarray](#ndarray) adapter, the
[Polars](#polars) adapter and the `lichtung-plot-cli` command are separate
packages; a core-only dependency does not include either adapter or the command.

From a neighbouring Rust project, point the dependency at the workspace member
(adjust the relative path to your checkout):

```toml
[dependencies]
lichtung-plot = { path = "../lichtung-plot/crates/lichtung-plot" }
```

### Python and the command

Use standard CPython 3.10 or newer with the GIL enabled. The extension uses the
`abi3-py310` stable ABI, and a compatible wheel needs no Rust compiler. If no
wheel matches your platform, pip may try a source build. Source builds of the
Rust packages and Python source distributions need Rust 1.96+, C11 and C++17
compilers, CMake 3.24+, a build tool such as Make or Ninja, and Perl 5. Video
encoding does not require an external FFmpeg executable; MP4 uses OpenH264 built
from source.

Python lists and tuples need no extra package. Install NumPy, pandas or eager
Polars separately only when your data uses them. The Polars bridge requires
`polars==1.41.2` and `polars-runtime-32==1.41.2`; it does not require
PyArrow. See the [Python README](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/README.md)
for a first figure and the [Python reference](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md)
for column selection, missing values and supported data providers.

To install the development version in an active Python virtual environment,
run `python -m pip install ./bindings/python` from the repository root.
This builds the extension and installs the `lichtung-plot` command. For the
standalone Rust CLI, run `cargo install --locked --path crates/lichtung-plot-cli`
from the same directory.

### Published packages (0.7.0)

The following commands install **0.7.0**. Examples that use newer APIs require
the local checkout above.

- Rust library: `cargo add lichtung-plot@0.7.0`.
- Python with CLI: `python -m pip install lichtung-plot==0.7.0`.
- In a uv project: `uv add lichtung-plot==0.7.0`, then `uv run lichtung-plot --help`.
- Standalone CLI: `uv tool install lichtung-plot==0.7.0` or
  `cargo install lichtung-plot-cli --version 0.7.0 --locked`.

The [release page](https://github.com/PythiaLaurus/lichtung-plot/releases) lists the
published packages and standalone commands, platform verification and checksums.

No renderer setup step is needed. Install fonts that cover your text before
rendering; the library never downloads fonts. The default ordered font stack is
Noto Sans, Noto Sans CJK SC, DejaVu Sans, Liberation Sans, Arial, sans-serif.
See [output and fonts](#output) for font fallback and failure rules, and
[composition](#composition) for recipes and combining existing files.

<a id="first-plot"></a>
### Walkthrough: from values to a first figure

![Synthetic enzyme responses across substrate concentrations](gallery/first-plot/quick_start.svg)

Each point represents one substrate concentration and the corresponding
reaction rate. Compare the two colors at the same concentration: both groups
rise quickly at first, but the wild type reaches higher rates. The example
generates 72 points per enzyme from a saturation equation with a small,
reproducible variation. These synthetic data illustrate the trend; the
example does not fit a kinetic model.

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-values}}
```

Pass the concentrations and rates to `Plot::scatter` as named `NumericValues`.
The names become axis labels. `hue` assigns a color to each enzyme and adds
a legend. With `base_path` set to `directory.join("quick_start")`, the
last line writes `quick_start.svg`:

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-publication}}
```

The figure is 840 × 560 CSS pixels. Use `.size(...)` to change those
dimensions. To reuse its colors and text sizes in a series of plots, give
each plot the same theme:

```rust
{{#include ../../../../crates/lichtung-plot/examples/support/gallery.rs:gallery-theme}}
```

To run the complete source, fetch the workspace dependencies once and then run
the example from the repository root:

```sh
cargo fetch --locked
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

Examples run without arguments and write their outputs to the working
directory. Append `-- <directory>` to redirect output; the optional directory
is created when missing, and relative paths are resolved from the working
directory. This example writes `quick_start.svg` and prints its dimensions.

SVG uses text outlines by default. The `Output` returned by `.svg(...)`
keeps the layout, so you can also export a PDF, a PNG at a different resolution
or just part of the figure. See [data and tables](#data) for input types and
[output](#output) for export options.

[Complete source](examples/lichtung-plot/01_quick_start.rs) ·
[Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Gallery theme](examples/lichtung-plot/support/gallery.rs) ·
[Synthetic inputs](examples/lichtung-plot/support/synthetic.rs) ·
[Full-size SVG](gallery/first-plot/quick_start.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)
