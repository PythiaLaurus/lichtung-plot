# lichtung-plot

**[简体中文](README.zh-CN.md)**

Create scientific figures in Rust or Python, arrange them in named panels,
and publish the same rendering as SVG, PNG or PDF. Combine figures in a
bookmarked report or prepare them for a LaTeX paper. See the
[Python examples](bindings/python/REFERENCE.md) for export settings and file formats.

Version 0.6.0 combines 25 scientific plot families with drawing
and table panels. Arrange them in nested layouts, add labels with native math,
and reuse the same plotting recipe with new observations.

## Gallery

These figures use synthetic data. Select a figure to open its complete
runnable Rust example.

| Response curves and supplied envelopes | Distribution, summary and observations |
| --- | --- |
| [![Three time-response curves with supplied envelopes](docs/readme-images/time-response.svg)](crates/lichtung-plot/examples/16_time_response.rs) | [![Raincloud plot showing distributions and individual observations](docs/readme-images/distributions.svg)](crates/lichtung-plot/examples/13_distributions.rs) |

[![Calibration relationship beside its residual distribution](docs/readme-images/calibration.svg)](crates/lichtung-plot/examples/17_calibration.rs)

**Canvas · Calibration and residuals.** Arrange distinct scientific views in one figure.

Full-size figures: [response curves](docs/readme-images/time-response.svg) ·
[distributions](docs/readme-images/distributions.svg) ·
[calibration](docs/readme-images/calibration.svg).

Browse the [English](docs/en/src/sections) or [Chinese](docs/zh-CN/src/sections)
guide source. [Build the guides locally](docs/README.md) to see the
full gallery with its code walkthroughs.

## Install

These instructions target [0.6.0](https://github.com/PythiaLaurus/lichtung-plot/releases/tag/v0.6.0).
Install the matching version from [crates.io](https://crates.io/crates/lichtung-plot/0.6.0)
or [PyPI](https://pypi.org/project/lichtung-plot/0.6.0/).
The renderer and two adapters are separate Rust packages; a core-only
dependency needs neither adapter nor the command package.

```sh
cargo add lichtung-plot@0.6.0
python -m pip install lichtung-plot==0.6.0
```

The pip install already includes the `lichtung-plot` command. Alternatively,
choose one route below. Use `uv tool install` for the command alone or
`uv add` to import the package and run the command in your project.

```sh
uv tool install lichtung-plot==0.6.0
# Inside a uv project:
uv add lichtung-plot==0.6.0
uv run lichtung-plot --help
# Native Rust installation:
cargo install lichtung-plot-cli --version 0.6.0 --locked
```

See [releases](https://github.com/PythiaLaurus/lichtung-plot/releases) for exact
version availability, independently runnable command distributions, platform
verification and checksums. To build directly from this checkout, run
`cargo install --locked --path crates/lichtung-plot-cli`.

Rust uses 1.96; compatible Python wheels use CPython's stable ABI starting at
3.10. Lists and tuples need no additional Python packages. Generation
uses installed system fonts; the renderer does not download fonts or data.

**Building from source.** Rust packages and Python source distributions need
Rust 1.96+, C11 and C++17 compilers, CMake 3.24+, a build tool such as Make
or Ninja, and Perl 5. Video encoding needs no external FFmpeg executable.
NASM is optional for x86-64 OpenH264. Prebuilt
wheels and standalone commands do not run these build steps. MP4 uses
source-built OpenH264. Review the [build and distribution notes](docs/codec-distribution.md)
before redistributing a build; no Cisco binary patent coverage is asserted.

## Make a figure

Rust:

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    Plot::line(
        NumericValues::new("Time (h)", [0., 5., 20.]),
        NumericValues::new("Response", [1., 2., 3.]),
    )
    .title("Response over time")
    .svg("response")?;
    Ok(())
}
```

Python: reserve space for notes and fill it by name.

```python
from lichtung_plot import Canvas, line
from lichtung_plot.layout import RectRef

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("Response")
page = Canvas.grid(1, 2).panel(0, 0, trend, name="trend")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Three measurement times.")

out = page.render()
area = out.layout_report().rect(RectRef.plot_area("trend"))
out.svg("response")
attachment = out.encode("png", width=1200)
```

Publish the same frozen result at another size, write it to a binary stream, or
place fixed SVG/PNG content using its actual layout. No statistical preparation,
font discovery or layout is repeated when reusing an Output.

## Change the units of a spectrum

A detector records power per nanometre. To compare it with a spectrum in
terahertz, convert both axes: frequency runs in the opposite direction,
and each watt now spans a different interval. A band from 475 to 525 nm
averaging 0.7 W/nm still carries 35 W after conversion.

The [Rust](crates/lichtung-plot/examples/spectral_density.rs) and
[Python](bindings/python/examples/scientific_units.py) examples on this
development branch show how to convert individual samples and whole bands.
The [units guide](docs/en/src/sections/axes.md#measurements) also covers
automatic prefixes, physical limits and sound pressure references.

## Reuse a declaration

Extract an editable TOML recipe without keeping the observations in the file:

```python
recipe = trend.recipe("response.toml")
next_month = recipe.build({"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]})
next_month.svg("next-month")
```

Use complete recipes, style transfer, or fillable Canvas layouts. Named bindings
accept memory inputs and local CSV, TSV, JSON, NPY, NPZ and Parquet sources.
The command reads the same declaration grammar and uses the same native engine:

```sh
lichtung-plot fonts list
lichtung-plot template line --input-mode xy -o trend.toml
# Supply the marked selections and local data source in trend.toml.
lichtung-plot check trend.toml
lichtung-plot run trend.toml --action image -o trend.svg
lichtung-plot run trend.toml --action layout
```

For existing files, use `lichtung-plot composite` to place local SVG/PNG
overlays. The [recipe schema](specs/recipe-0.7.0.schema.json), shared
[adapter and recipe contract](specs/09_DATA_ADAPTERS.md), and command help
describe the actual supported fields and modes.

## Documentation and development

- [Rust API documentation](https://docs.rs/lichtung-plot)
- [English guide](docs/en/src/sections) · [简体中文指南](docs/zh-CN/src/sections)
- [Book and gallery build instructions](docs/README.md)
- [Changelog and 0.x migrations](CHANGELOG.md)

The workspace contains the independent renderer `crates/lichtung-plot`,
the ndarray and Polars adapters, `crates/lichtung-plot-cli`, and the Python
bindings in `bindings/python`. The architectural source of truth is `specs/`.
The nonpublished `docs/book-helper` executes the existing examples.

From the workspace root, run `cargo fetch --locked` once to cache dependencies
for the offline commands below:

```sh
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
just book-check
just lint
```

`just book` generates fresh gallery outputs and the two language guides using
installed mdBook 0.5.4 and a selected Python environment containing the matching
wheel, NumPy, pandas and the [supported Polars packages](docs/README.md).
See `Justfile` for package and focused verification commands. Before 1.0,
incompatible changes are documented in the corresponding minor-version
changelog with migration guidance.

The renderer owns preparation, layout and publication. Applications own
inferential decisions and supply their results and annotations. The core has
no network access or dependency on another `lichtung-*` crate.

Licensed under MIT OR Apache-2.0.
