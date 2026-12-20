<a id="installation"></a>
## Installation and first plot

[简体中文](../zh-CN/index.html#installation)

This guide covers the Rust and Python interfaces for 0.7.0. Rust builds need
Rust 1.96 or newer. The renderer, the [ndarray](#ndarray) adapter, the
[Polars](#polars) adapter and the `lichtung-plot-cli` command are separate
packages; a core-only dependency does not include either adapter or the command.

For Rust, run `cargo add lichtung-plot@0.7.0` in your project.
For Python, run `python -m pip install lichtung-plot==0.7.0` in the environment
where you run your code.

To use a local checkout from a neighbouring Rust project, point the dependency
at the workspace member:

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
PyArrow. See `bindings/python/README.md` for a first figure and
`bindings/python/REFERENCE.md` for column selection, missing values and
supported data providers.

A pip install already includes the `lichtung-plot` command. To install the
command by itself, use `uv tool install lichtung-plot==0.7.0`. In a uv project
that also imports the package, use `uv add lichtung-plot==0.7.0` and run
`uv run lichtung-plot --help`. The native equivalent is
`cargo install lichtung-plot-cli --version 0.7.0 --locked`; from this checkout
use `cargo install --locked --path crates/lichtung-plot-cli`. The
[release page](https://github.com/PythiaLaurus/lichtung-plot/releases) lists the
published packages and standalone commands, platform verification and checksums.

No renderer setup step is needed. Install fonts that cover your text before
rendering; the library never downloads fonts. The default ordered font stack is
Noto Sans, Noto Sans CJK SC, DejaVu Sans, Liberation Sans, Arial, sans-serif.
See [output and fonts](#output) for font fallback and failure rules, and
[composition](#composition) for recipes and combining existing files.

<a id="first-plot"></a>
### Walkthrough: from values to a first figure

![Synthetic enzyme responses across substrate concentrations](gallery/first-plot/quick_start.svg)

Start with aligned substrate concentrations, reaction rates and enzyme
identities. The two curves in this example follow illustrative saturation
equations with fixed positive multiplicative variation; they are synthetic
demonstrations, not experimental measurements or fitted kinetics. The complete
example builds the values in memory without downloading a dataset:

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-values}}
```

Wrap each numeric series in a named `NumericValues` and pass them to
`Plot::scatter`. The `hue` channel keeps enzyme identity separate from the
coordinates. `base_path` joins the working directory with `quick_start`;
`.svg` appends the SVG suffix and returns the frozen `Output` that later
publications can reuse:

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-publication}}
```

The example requests 840 × 560 CSS pixels so its labels stay readable in the
gallery. That is a choice of this example, not a renderer default. The reusable
theme is ordinary public configuration:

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
directory. This example writes `quick_start.svg` and prints its frozen
dimensions.

`.svg` publishes outlined text. The render operation returns an opaque
`Output` that can publish other formats, sizes or regions without rendering
again. See [data and tables](#data) for the data types accepted by plot
constructors and [output](#output) for publication options.

[Complete source](examples/lichtung-plot/01_quick_start.rs) ·
[Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Gallery theme](examples/lichtung-plot/support/gallery.rs) ·
[Synthetic inputs](examples/lichtung-plot/support/synthetic.rs) ·
[Full-size SVG](gallery/first-plot/quick_start.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)
