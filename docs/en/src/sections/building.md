<a id="build-docs"></a>
## Running the complete examples

[简体中文](../zh-CN/index.html#build-docs)

Each walkthrough links to its complete source and lists the command that runs
it. The examples do not download data or fonts.

### Rust examples

Run Rust examples from the workspace root. Cache the locked dependencies once:

```sh
cargo fetch --locked
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

Choose the package in the `-p` argument: `lichtung-plot` for the core gallery,
`lichtung-plot-ndarray` for `strided_heatmap`, and `lichtung-plot-polars`
for `grouped_observations`. By default, these gallery examples write their
output files to the current working directory. Append `-- <directory>` to put
them in another directory; that directory is created if missing, and relative
paths are resolved from the working directory.

### Python examples

Install the matching package in your Python environment. The four-input gallery
example also needs NumPy, pandas and Polars (see [installation](#installation)).
From the repository root, run:

```sh
python bindings/python/examples/scientific_composition.py
```

To run `four_inputs.py` instead, replace the script path with
`bindings/python/examples/four_inputs.py`. With no argument, each gallery example writes
its SVG, selectable-text SVG and PNG preview to the working directory; one
optional directory argument redirects them. The directory is created if
missing.

Rust examples draw with installed system fonts, and Python examples use the
same font stack. Install a font that covers your text before rendering; the
renderer never downloads fonts. To check which fonts are available to the
command, run `lichtung-plot fonts list`.
