<a id="installation"></a>
## Installation and first plot

[简体中文](../zh-CN/index.html#installation)

This guide covers the Rust and Python APIs in development for 0.7.0. Rust uses 1.96.0.
The renderer, [ndarray](#ndarray) adapter, [Polars](#polars) adapter and
`lichtung-plot-cli` command are separate Rust packages. Install the latest release
with `cargo add lichtung-plot@0.6.0` or `python -m pip install lichtung-plot==0.6.0`.
For a local checkout, a neighboring Rust project can use the member path:

```toml
[dependencies]
lichtung-plot = { path = "../lichtung-plot/crates/lichtung-plot" }
```

For Python, use ordinary CPython 3.10 or newer and an already-built wheel matching
your operating system and architecture. The extension uses `abi3-py310`; that is not
a claim of support for PyPy or free-threaded Python. For example, replace this path
with the compatible wheel you have built or received:

```sh
python -m pip install --no-index --no-deps /absolute/path/to/lichtung_plot-0.7.0-cp310-abi3-linux_x86_64.whl
```

The filename above illustrates a local Linux build, not a portable manylinux
release or a promise of platform support. A compatible wheel needs no Rust
compiler. If no wheel matches, pip may try a source build. Rust packages and
Python source distributions need Rust 1.96+, C11 and C++17 compilers,
CMake 3.24+, a build tool such as Make or Ninja, and Perl 5. Video encoding
needs no external FFmpeg executable.

Python lists and tuples need no data provider. Install NumPy, pandas or eager Polars
separately in that environment when using them. The Polars bridge requires
`polars==1.41.2` and `polars-runtime-32==1.41.2`, not PyArrow. See `bindings/python/README.md` for a first figure and
`bindings/python/REFERENCE.md` for selecting columns and handling missing values.

A pip install includes the `lichtung-plot` command. For the command alone,
`uv tool install lichtung-plot==0.6.0` installs it in isolation. For imports and
the command in a uv project, use `uv add lichtung-plot==0.6.0` and `uv run lichtung-plot --help`.
The Rust package installs it with `cargo install lichtung-plot-cli --version 0.6.0 --locked`.
For this checkout use `cargo install --locked --path crates/lichtung-plot-cli`.
The [release page](https://github.com/PythiaLaurus/lichtung-plot/releases)
lists actual matching packages and independent executables, platform
verification and artifact checksums. See [composition](#composition) for
the shared recipe and flat-file composition commands.

No renderer initialization is needed. Install suitable system fonts before
rendering; the library never downloads them. The default ordered stack is Noto
Sans, Noto Sans CJK SC, DejaVu Sans, Liberation Sans, Arial, sans-serif. Visible
text needs real coverage in the selected stack; see [output and fonts](#output).

<a id="first-plot"></a>
### Walkthrough: from values to a first figure

![Synthetic enzyme responses across substrate concentrations](gallery/first-plot/quick_start.svg)

Start with aligned substrate concentrations, reaction rates and enzyme identities.
The two response regimes use explicit illustrative saturation equations with fixed
positive multiplicative variation. They are not experimental measurements or fitted kinetics.
The complete example generates them in memory without downloading a dataset:

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-values}}
```

Wrap the two numerical series in named `NumericValues` and pass them to
`Plot::scatter`; `hue` keeps enzyme identity separate from the coordinates. The
shared gallery theme changes appearance, not scientific values. `base_path` is the
working directory joined with `quick_start`; `.svg` appends the SVG suffix and
returns the frozen Output rather than a mutable backend:

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-publication}}
```

The example requests 840 × 560 CSS pixels so its complete labels remain readable
in the gallery. This is an example-specific publication choice, not a renderer
default. The shared theme is ordinary public-API configuration:

```rust
{{#include ../../../../crates/lichtung-plot/examples/support/gallery.rs:gallery-theme}}
```

To try the exact source rather than reconstructing a snippet, run it with no arguments.
From the workspace root, cache dependencies once with `cargo fetch --locked`.
Then run:

```sh
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

Every example runs without arguments. This example writes `quick_start.svg` to
the working directory and reports its frozen dimensions. If needed, append
`-- <directory>` to redirect output; that optional directory is created if absent
and relative paths are resolved from the working directory. Gallery builds choose
their isolated directories automatically.

`.svg` publishes outlined SVG. A terminal render returns an opaque `Output` that
can publish more formats without rendering again. [Native data](#data) explains
what the constructor receives.

[Complete source](examples/lichtung-plot/01_quick_start.rs) · [Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Gallery theme](examples/lichtung-plot/support/gallery.rs) · [Synthetic inputs](examples/lichtung-plot/support/synthetic.rs) ·
[Full-size SVG](gallery/first-plot/quick_start.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)
