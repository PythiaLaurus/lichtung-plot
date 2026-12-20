# lichtung-plot-polars

Plot named columns from a Rust Polars `DataFrame`. Use one column for each
axis and a third to distinguish groups. The adapter reads eager frames,
`Series` and `Column` values, including sliced and multi-chunk data.

[![Scatter plot comparing baseline and stimulated responses across concentrations](https://raw.githubusercontent.com/PythiaLaurus/lichtung-plot/main/docs/readme-images/grouped_observations.svg)](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-polars/examples/grouped_observations.rs)

**Does stimulation change the response?** The orange points sit above the blue
points at matched concentrations. One baseline reading is missing. The
[complete example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-polars/examples/grouped_observations.rs)
shows how to keep the original sample IDs with these synthetic observations.

## Compare two groups

Use Polars 0.55 types with this adapter. If you already use the matching
Polars crate, you can keep your existing frame.

Use Rust 1.96+ and the renderer’s [native build tools](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/codec-distribution.md#building-from-source).

```sh
cargo add lichtung-plot-polars@0.6.0 polars-core@0.55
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

Open `response.svg` to compare the groups. `from_data` keeps the frame
available for `.hue("Condition")`. If you already have two separate columns,
use `Scatter::new(&time, &response)` instead.

## Try a different question

- **How do two signals change over time?** Use
  `Line::from_data(&frame, "time", ["control", "treated"])` to preserve the
  recorded times on the x-axis.
- **Which variables move together?** Select columns for a heatmap with
  `Heatmap::from_data(&frame, ["a", "b"])` or compare them in a scatter matrix
  with `Matrix`.
- **What changed in the next batch?** Use
  `plot.get_recipe()?.build_with([("data", &next_frame)])?` to reuse the
  selections and styling with new data.

Collect lazy queries before plotting. Nulls stay distinct from NaNs, and
categories use their string labels. The adapter preserves input order.
Convert the plot with `.into()` to release the frame borrow and arrange it
on a [Canvas](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Canvas.html).

## Physical units (0.7 development API)

The sensor reports millimetres. Show the same displacement in centimetres
by giving the distance column a unit and selecting a display target. Here
the limits are set after the target, so they span 0–2 cm.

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

Set `.y_limits(0., 20.)` before `.y_target_unit("cm")?` for the same
window in the original millimetres. For bare numbers, `.y_unit("mm")?`
declares the source directly on the axis.

The [river stations example](https://github.com/PythiaLaurus/lichtung-plot/blob/main/crates/lichtung-plot-polars/examples/river_stations.rs)
colors points by water temperature in °C and scales their areas by sediment
mass in kilograms. The frame retains the readings in °F and grams.

### Several columns on one axis

For a wide selection, use exact field names, e.g.
`projection.with_units([("A", "mm"), ("B", "cm")])?`, then pass `&projection`
as the y input to `Line::from_data`.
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
`Bindings::new().bind("data", next)?.column_units("data", [("A", "cm"), ("B", "mm")])?`
and pass the bindings to `recipe.build_with(&bindings)?`. Use the binding names
from `recipe.bindings()` and declare units on the new source before key mapping.

[Polars guide](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/en/src/sections/polars.md) ·
[中文指南](https://github.com/PythiaLaurus/lichtung-plot/blob/main/docs/zh-CN/src/sections/polars.md) ·
[API reference](https://docs.rs/lichtung-plot-polars) ·
[More figures](https://github.com/PythiaLaurus/lichtung-plot/blob/main/README.md#gallery)

Licensed under MIT OR Apache-2.0.
