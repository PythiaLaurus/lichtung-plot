# lichtung-plot-cli

The command-line interface to the native `lichtung-plot` scientific renderer.
It uses the same Recipe reader, font discovery, scientific preparation, composition
and publication APIs as the Rust library and Python bindings.

Use the matching published package or install this checkout with
`cargo install --locked --path crates/lichtung-plot-cli`. Independently
distributed platform archives contain the executable, licenses and notices;
extract the archive and run the executable directly.

```sh
cargo install lichtung-plot-cli
lichtung-plot fonts list
lichtung-plot template line --input-mode xy -o trend.toml
# Fill in the local input file and the marked selections.
lichtung-plot check trend.toml
lichtung-plot run trend.toml --action image -o trend.svg
lichtung-plot run trend.toml --action layout
```

Compose existing local SVG and PNG files without a plotting recipe:

```sh
lichtung-plot composite trend.svg \
  --overlay photo.png --box 40 20 180 120 --fit cover \
  --overlay label.svg --at 48 28 -o assembled.png
```

Coordinates and overlay sizes are in CSS pixels. The default PNG sampling for
a flat-file composite is 1×; specify `--dpi`, `--scale`, `--output-width` or
`--output-height` to change it. `lichtung-plot --help` and each command's help
describe the current options. `template --help` lists actual tasks and modes.

The ordinary Python package also installs the same command. See the shared
[repository documentation](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs)
and [specifications](https://github.com/PythiaLaurus/lichtung-plot/tree/main/specs)
for native declaration, layout, output and font contracts.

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
for sizing and supported inputs. To exercise the integration with your local
tools from the workspace root, run
`cargo test --locked --offline -p lichtung-plot-cli --test local_latex -- --ignored`.

Licensed under MIT OR Apache-2.0.
