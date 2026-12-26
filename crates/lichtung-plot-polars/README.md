# lichtung-plot-polars

Plot named columns from a Rust Polars `DataFrame`. Use one column for each axis
and a third to distinguish groups. The adapter reads eager frames, `Series` and
`Column` values, including sliced and multi-chunk data.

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

## Compare two groups

Use Polars 0.55 types with this adapter. If you already use the matching Polars
crate, you can keep your existing frame. Use Rust 1.96 or newer. Cargo compiles the
renderer from source and needs its
[native build tools](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md#building-from-source).

```sh
cargo add lichtung-plot-polars@0.8.0 polars-core@0.55
```

```rust
use lichtung_plot_polars::Scatter;
use polars_core::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let samples = df!(
        "Concentration" => [0.2, 0.7, 1.2, 0.2, 0.7, 1.2],
        "Response" => [0.2, 0.8, 1.1, 0.3, 1.2, 1.8],
        "Condition" => ["Baseline", "Baseline", "Baseline",
                        "Stimulated", "Stimulated", "Stimulated"],
    )?;

    Scatter::from_data(&samples, "Concentration", "Response")?
        .hue("Condition")?
        .x_label("Concentration (µM)")
        .svg("response.svg")?;
    Ok(())
}
```

Open `response.svg` to compare the groups. `from_data` keeps the frame available
for `.hue("Condition")`. If you already have two separate columns, use
`Scatter::new(&time, &response)` instead. Convert with `.into()` to release the
frame borrow and arrange the plot on a `Canvas`.

The [full example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-polars/examples/grouped_observations.rs)
keeps sample IDs when a baseline reading is missing at 1.2 µM. Compare
[the two groups](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/grouped_observations.svg)
at the remaining concentrations.

## Try another view

- **How do two signals change over time?** Use
  `Line::from_data(&frame, "time", ["control", "treated"])` to keep the recorded
  times on the x-axis.
- **How do rates from separate tables add up?** Use
  `Stackplot::series_from_data([("A", &a, "day", "rate"), ("B", &b, "t", "flow")])?.alignment(StackAlignment::UnionSupport)`.
  Each pair of fields is read from its own table. With a common grid use
  `Stackplot::matrix(&x, ["A", "B"], [&row_a, &row_b])?`.
- **Which variables move together?** Select columns for a heatmap with
  `Heatmap::from_data(&frame, ["a", "b"])` or compare them in a scatter matrix
  with `Matrix::from_data(&frame, ["b", "a"])?`.
- **What changed in the next batch?** Use
  `plot.get_recipe()?.build_with([("data", &next_frame)])?` to reuse selections
  and styling with new data.

Import `StackAlignment` from `plots`. The `Stackplot::series` constructor takes independent input vectors.

Collect lazy queries before plotting. Nulls stay distinct from NaNs, and
categories use their string labels in first-observed order. The adapter preserves
input slots and order; later edits or rechunking of the source cannot change the
snapshot. Supported numeric columns cover signed and unsigned integer widths and
Float16/32/64 with normal rounding to `f64`. String, Categorical and Enum columns
provide exact category identities; Boolean columns provide heatmap highlights;
`.source_rows("sample_id")` checks integer IDs exactly against `usize`. Temporal,
Decimal, binary, nested, object and unknown columns are not interpreted
implicitly. Selecting all fields with `..` means all fields, not numeric
filtering; use `Matrix::numeric_from_data` or `numeric_columns_from_data` to
discover numeric fields. The full
[Polars guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/polars.md)
documents workarounds for unsupported columns.

## Show a displacement in centimetres

The sensor reports millimetres. Show the same displacement in centimetres by
giving the distance column a unit and selecting a display target. Here limits
are set after the target, so they span 0–2 cm:

```rust
use lichtung_plot_polars::{binding::with_unit, Line};
use polars_core::prelude::df;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let observations = df!("time" => [0., 1.], "distance" => [10., 20.])?;
    let plot = Line::from_data(&observations, "time", with_unit("distance", "mm")?)?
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
directly on the axis. The
[river stations example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-polars/examples/river_stations.rs)
colors points by water temperature in °C and scales their areas by sediment mass
in kilograms while the frame retains readings in °F and grams.

For a wide selection, use exact field names, for example
`projection.with_units([("A", "mm"), ("B", "cm")])?`, then pass `&projection`
as the y input to `Line::from_data`. A mixed-unit y selection exposes original
columns through `DataPayload::Variables`; give it a common target with
`.y_target_unit("cm")?`. Column names and labels never supply units. For a
wavelength axis, `.y_target_unit_with("Hz", Equivalency::spectral())?` selects
the physical relation and `get_y_equivalency()` reads it; use
`.y_limits(Quantity::new(400., "nm")?, Quantity::new(0.8, "µm")?)` for a
window independent of the display target. Both types live in `units`.

A recipe records observed metadata as a requirement on replacement data. Inspect
`observed_unit()` or `observed_column_units()` on each binding requirement.
Supply actual replacement units with
`Bindings::new().bind("data", next)?.column_units("data", [("A", "cm"), ("B", "mm")])?`
and pass the bindings to `recipe.build_with(&bindings)?`. Use binding names from
`recipe.bindings()` and declare units on the new source before key mapping.

## Supplied distributions and layers

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins and
`geometry_from_data(source, lower, upper, height, stat)` binds source columns.
Optional `kde(x, density)` and `rug(x, baseline, top)` take direct variables or
their own `_from_data` sources, which never fall back to the bins source.
Raincloud `geometry` and `geometry_with_hue` bind summary, density and point
domains independently, matching raw keys across domains while summary order
controls groups and point alpha follows original point rows. Sample Histogram
`composite_precomputed_kde` and `composite_precomputed_kde_from_data` add
caller-computed kernel density without changing samples, bins or statistic.

`estimate_status_boolean` and `estimate_status_categorical` declare
availability. Alpha accepts finite non-null coefficients in [0, 1], explicit
`Single` values, native mappings and keyed or binned units; generated-column
maps use raw source names or zero-based local ordinals. Independent
`PointLayerAdapter` and `BarPointLayerAdapter` bind their own sources,
lengths, labels, hue and facets. Use `significance_pairwise_from_data` or
`significance_attached_from_data` to bind supplied results; no test or
p-value adjustment is computed. `Marginal`, `Matrix`, `MappedMatrix`,
`facet_series` and `PlotAdapter::inset` accept bound adapters and preserve
their source lookup and snapshots. See the
[Polars guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/polars.md)
for wide selections, generated columns and regional overrides.

[Polars guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/polars.md) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/polars.md) ·
[API reference](https://docs.rs/lichtung-plot-polars) ·
[Core README](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot/README.md)

Licensed under MIT OR Apache-2.0.
