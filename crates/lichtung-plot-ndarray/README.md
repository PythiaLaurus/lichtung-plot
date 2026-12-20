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

## Physical units (0.7 development API)

The sensor reports millimetres. Show the same displacement in centimetres
by giving the distance column a unit and selecting a display target. Here
the limits are set after the target, so they span 0–2 cm.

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

Set `.y_limits(0., 20.)` before `.y_target_unit("cm")?` for the same
window in the original millimetres. For bare numbers, `.y_unit("mm")?`
declares the source directly on the axis.

For measurements encoded by color, the [receiver survey](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-ndarray/examples/receiver_power.rs)
uses a strided column of milliwatts and draws thresholds in dBm.

### Several columns on one axis

For a wide selection, declare units by original logical column index on the source, e.g.
`projection.with_units([(3, "mm"), (2, "cm")])?`, then select `[3, 2]`
in `Line::from_data`.
The order of the declarations is irrelevant. A mixed-unit y selection exposes
its original columns through `DataPayload::Variables`. Give it a common target
such as `.y_target_unit("cm")?`. Column names and labels never supply units.

For a wavelength axis, `.y_target_unit_with("Hz", Equivalency::spectral())?`
selects the physical relation. Read it with `get_y_equivalency()`. Use
`.y_limits(Quantity::new(400., "nm")?, Quantity::new(0.8, "µm")?)`
to specify a window independently of the display target. Both types live
in `units`.

A recipe records observed metadata as a requirement on replacement data.
Inspect `observed_unit()` or `observed_column_units()` on each binding
requirement. Supply actual replacement units with
`Bindings::new().bind("data", next)?.column_units("data", [(BindingSelector::index(3), "cm"), (BindingSelector::index(2), "mm")])?`
and pass the bindings to `recipe.build_with(&bindings)?`. Use the binding names
from `recipe.bindings()` and declare units on the new source before key mapping.

### Typed SI quantities

The default installation does not depend on uom. To import typed quantities,
enable the adapter's `uom` feature and use the same version in your application:

```toml
[dependencies]
lichtung-plot-ndarray = { version = "0.7.0", features = ["uom"] }
uom = { version = "=0.38.0", default-features = false, features = ["si", "f32", "f64", "std"] }
```

Call `binding::uom_values("distance", &lengths)?` to snapshot the data.
It accepts homogeneous iterators, including strided ndarray views and nullable
entries, for all 117 quantities in `uom::si::f32` and `uom::si::f64` in 0.38.0.
The result is owned `NumericValues`, usable in either Rust adapter. Lengths retain their
stored metres even when originally constructed with millimetres. Temperature
points and intervals use separate source units. Finite `f32` magnitudes widen
exactly to `f64`, including subnormals. This preserves the stored value; any
rounding during construction has already occurred.

The adapter keeps angles in radians, solid angles in steradians, and counts
in number densities. It distinguishes torque from energy and activity from
frequency. Quantities with the same native unit can share it: both electric
displacement and charge per area use `C/m²`. For a custom base system,
pass its magnitudes and declare the source unit explicitly.

For example, `uom` stores information in bytes. A 12-bit payload occupies
1.5 bytes in the snapshot. Convert the column to display bits:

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
[More figures](https://github.com/PythiaLaurus/lichtung-plot/blob/main/README.md#gallery)

Licensed under MIT OR Apache-2.0.
