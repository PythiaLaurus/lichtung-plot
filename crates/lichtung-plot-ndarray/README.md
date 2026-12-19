# lichtung-plot-ndarray

Plot a slice of an `ndarray` directly in Rust. Take every other column,
reverse an axis, or transpose a matrix without first copying it into a
contiguous array.

[![Heatmap of four response programs at four times, with one missing cell and two highlighted values](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/strided_heatmap.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-ndarray/examples/strided_heatmap.rs)

**Which responses rise, and which fall?** This synthetic assay stores a quality
control column after each measurement. The [full example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-ndarray/examples/strided_heatmap.rs)
skips those columns, marks a missing value with a cross and highlights two
late responses.

## Plot every other column

Use Rust 1.96+ and the renderer’s [native build tools](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md#building-from-source).

```sh
cargo add lichtung-plot-ndarray@0.6.0 ndarray@0.17
```

```rust
use lichtung_plot_ndarray::Heatmap;
use ndarray::{array, s};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let readings = array![
        [0.2, 99.,  0.8, 99.,  1.4, 99.],
        [0.1, 99.,  0.6, 99.,  1.1, 99.],
        [0.0, 99., -0.5, 99., -0.9, 99.],
    ];
    let values = readings.slice(s![.., ..;2]);
    Heatmap::new(values)?
        .x_labels(["0 h", "2 h", "6 h"])?
        .y_labels(["Inflammation", "Stress response", "Cell cycle"])?
        .svg("responses.svg")?;
    Ok(())
}
```

The step of two selects columns 0, 2 and 4. Open `responses.svg` to see the
three time points. For missing measurements, pass
`Heatmap::new((values, present.view()))` with a Boolean array the same shape
as the **selected view**. Here `true` means present.

## Choose the right shape

| What you have | Where to start |
| --- | --- |
| Two vectors of paired measurements | `Scatter::new(x.view(), y.view())` |
| Time in column 0 and two responses | `Line::from_data(table.view(), 0, [1, 2])` |
| One value per row and column | `Heatmap::new(grid.view())` |
| Several variables to compare pairwise | `Matrix::new(table.view())` |

`new` captures the supplied values. `from_data` also keeps the view available
for later column selections. Convert the result with `.into()` to keep the
owned plot and release the borrow. You can use the same `Canvas`, `Theme` and
output methods as in [lichtung-plot](https://docs.rs/lichtung-plot).

[Array guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/ndarray.md) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/ndarray.md) ·
[API reference](https://docs.rs/lichtung-plot-ndarray) ·
[More figures](https://github.com/PythiaLaurus/lichtung-plot/blob/main/README.md#gallery)

Licensed under MIT OR Apache-2.0.
