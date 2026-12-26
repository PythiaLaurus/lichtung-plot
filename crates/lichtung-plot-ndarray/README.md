# lichtung-plot-ndarray

Plot a slice of an `ndarray` directly in Rust. Take every other column, reverse
an axis, or transpose a matrix without first copying it into a contiguous array.

<p align="center">
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/30_lorenz.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/lorenz.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/31_double_well.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/double_well.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/33_planets.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/planets.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/32_interference.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/interference.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/35_evoked.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/evoked.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/34_phyllotaxis.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/phyllotaxis.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/36_wings.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/wings.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/37_uplift.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/uplift.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/38_photons.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/photons.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/40_generation.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/generation.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/41_dipole.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/dipole.svg" width="320" alt=""></a>
<a href="https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/examples/39_latency.rs"><img src="https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/latency.svg" width="320" alt=""></a>
</p>

## Plot every other column

Use Rust 1.96 or newer. Cargo compiles the renderer from source and needs its
[native build tools](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md#building-from-source).

```sh
cargo add lichtung-plot-ndarray@0.8.0 ndarray@0.17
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
as the selected view; `true` means present. A second Boolean grid highlights
cells independently. Row zero appears at the top, and logical cell `(r, c)`
maps to x position `c` and y position `r`.

The [full example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-ndarray/examples/strided_heatmap.rs)
skips the quality control columns in a larger matrix. The resulting
[heatmap](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/strided_heatmap.svg)
marks a missing value with a cross and highlights two late responses.

## Choose the right operation

| What you have | Where to start |
| --- | --- |
| Two vectors of paired measurements | `Scatter::new(x.view(), y.view())` |
| Time in column 0 and two responses | `Line::from_data(table.view(), 0, [1, 2])` |
| Independent rate measurements | `Stackplot::series([("A", xa.view(), ya.view()), ("B", xb.view(), yb.view())])?.alignment(StackAlignment::UnionSupport)` |
| One thickness row per series on a common x grid | `Stackplot::matrix(x.view(), ["A", "B"], thickness.view())` |
| One value per row and column | `Heatmap::new(grid.view())` |
| Several variables to compare pairwise | `Matrix::new(table.view())` |
| One column per category, cells are samples | `Boxplot::columns(table.view())` |

Import `StackAlignment` from `plots`. The `Stackplot::series` constructor takes independent input vectors.

Every family has `new(...)` for direct views and `from_data(view, ...)` for
source-column bindings. `new` snapshots the supplied values; `from_data` keeps
the view available for later column selectors. Convert with `.into()` to keep
the owned `Plot` and release the source borrow before putting it in a
`Canvas` or mutating the array. Empty, duplicate and out-of-range selections
fail at binding. Numeric columns do not become categorical hue automatically;
bind a separate string view for categories. Validity arrays must have the same
shape but may have different strides, and logical order is preserved for views,
reversals, transposes and Fortran storage. NaN or infinity stays present unless
the validity entry is `false`.

`Canvas`, `Theme` and output methods are the same as in
[lichtung-plot](https://docs.rs/lichtung-plot). For wide selections, declare
units by original logical column index on the source, for example
`projection.with_units([(3, "mm"), (2, "cm")])?`, then select `[3, 2]` in
`Line::from_data`. A mixed-unit y selection exposes its original columns
through `DataPayload::Variables`; give it a common target with
`.y_target_unit("cm")?`. Column names and labels never supply units.

## Show a displacement in centimetres

The sensor reports millimetres. Show the same displacement in centimetres by
giving the distance column a unit and selecting a display target. Here limits
are set after the target, so they span 0–2 cm:

```rust
use lichtung_plot_ndarray::{binding::with_unit, Line};
use ndarray::array;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let time = array![0., 1.];
    let distance = array![10., 20.];
    let plot = Line::new(time.view(), with_unit(distance.view(), "mm")?)?
        .x_unit("s")?
        .y_target_unit("cm")?
        .y_limits(0., 2.);
    assert_eq!(plot.get_y_unit_declaration(), Some("mm"));
    plot.svg("displacement.svg")?;
    Ok(())
}
```

Set `.y_limits(0., 20.)` before `.y_target_unit("cm")?` for the same window in
the original millimetres. For bare numbers, `.y_unit("mm")?` declares the source
directly on the axis. For measurements encoded by color, the
[receiver survey](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-ndarray/examples/receiver_power.rs)
uses a strided column of milliwatts and draws thresholds in dBm.

For a wavelength axis, `.y_target_unit_with("Hz", Equivalency::spectral())?`
selects the physical relation; read it with `get_y_equivalency()`. Use
`.y_limits(Quantity::new(400., "nm")?, Quantity::new(0.8, "µm")?)` to specify a
window independently of the display target. Both types live in `units`.

A recipe records observed metadata as a requirement on replacement data. Inspect
`observed_unit()` or `observed_column_units()` on each binding requirement.
Supply actual replacement units with
`Bindings::new().bind("data", next)?.column_units("data", [(BindingSelector::index(3), "cm"), (BindingSelector::index(2), "mm")])?`
and pass the bindings to `recipe.build_with(&bindings)?`. Use binding names
from `recipe.bindings()` and declare units on the new source before key mapping.

## Supplied distributions and layers

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins;
`geometry_from_data(source, lower, upper, height, stat)` binds source columns.
Optional `kde(x, density)` and `rug(x, baseline, top)` accept direct variables,
while `kde_from_data` and `rug_from_data` take their own source as first
argument and never fall back to the bins source. `value_dimension` and
`height_dimension` override inferred scientific names.

Raincloud `geometry` binds summary, density and point domains independently;
`geometry_with_hue` adds hue after each category. The source forms take the
summary source and two optional auxiliary sources. Raw keys match across
domains; summary order controls groups while point alpha follows original point
rows. Sample Histogram `composite_precomputed_kde(x, y)` and its
`_from_data` form add caller-computed kernel density without changing samples,
bins or statistic; select `Density` explicitly.

`estimate_status_boolean` and `estimate_status_categorical` choose
availability. Alpha accepts finite non-null numeric coefficients in [0, 1],
explicit `Single` values, fixed coefficients (`0.5_f64`, distinct from
selector `0usize`), native mappings and keyed or binned units.
`significance_pairwise` and `significance_attached` bind supplied p-values or
typed marks; no test or correction is computed. Adapter layers follow the same
mechanics as the core. `Marginal::from_data`, `Matrix`, `MappedMatrix`,
`facet_series` and `PlotAdapter::inset` accept adapters directly and keep their
source lookup and callback snapshots as described in the
[array guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/ndarray.md).

## Typed SI quantities

The default installation does not depend on `uom`. To import typed quantities,
enable the adapter's `uom` feature and use the same version in your application:

```toml
[dependencies]
lichtung-plot-ndarray = { version = "0.8.0", features = ["uom"] }
uom = { version = "=0.38.0", default-features = false, features = ["si", "f32", "f64", "std"] }
```

Call `binding::uom_values("distance", &lengths)?` to snapshot the data. It accepts
homogeneous iterators, including strided ndarray views and nullable entries, for
all 117 quantities in `uom::si::f32` and `uom::si::f64` in 0.38.0. The result is
an owned `NumericValues` usable in either Rust adapter. Lengths retain their
stored metres even when originally constructed with millimetres. Temperature
points and intervals use separate source units. Finite `f32` magnitudes widen
exactly to `f64`, including subnormals; this preserves the stored value, since
any rounding during construction has already occurred.

The adapter keeps angles in radians, solid angles in steradians and counts in
number densities. It distinguishes torque from energy and activity from
frequency. Quantities sharing a native unit may share it: both electric
displacement and charge per area use `C/m²`. For a custom base system, pass its
magnitudes and declare the source unit explicitly.

For example, `uom` stores information in bytes. A 12-bit payload occupies
1.5 bytes in the snapshot; convert the column to display bits:

```rust
use lichtung_plot_ndarray::{binding::uom_values, Result};
use uom::si::{f32::Information, information::bit};

fn main() -> Result<()> {
    let sizes = [Information::new::<bit>(12.), Information::new::<bit>(24.)];
    let bytes = uom_values("payload", &sizes)?;
    assert_eq!(bytes.get(0), Some(Some(1.5)));
    assert_eq!(bytes.converted("bit")?.get(0), Some(Some(12.)));
    Ok(())
}
```

[Array guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/ndarray.md) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/ndarray.md) ·
[API reference](https://docs.rs/lichtung-plot-ndarray) ·
[Core README](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/README.md)

Licensed under MIT OR Apache-2.0.
