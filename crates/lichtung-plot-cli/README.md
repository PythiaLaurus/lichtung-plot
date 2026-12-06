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

Licensed under MIT OR Apache-2.0.
