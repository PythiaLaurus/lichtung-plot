<a id="data"></a>
## Native data and scientific ownership

[简体中文](../zh-CN/index.html#data)

The renderer consumes `NumericValues`, `CategoryValues`, `BooleanValues` and
explicit scientific input types, not a dataframe runtime. They own immutable
snapshots. Container conversion belongs at the application boundary; later edits
to a caller's container cannot change a constructed plot.

Numeric values retain original aligned slots and validity separately. Null and
NaN are not interchangeable; the actual family decides which nonfinite or
unavailable values are applicable. `SourceRows` supplies diagnostic identities,
not compacted array indices. Keep row positions, source IDs and raw category keys
distinct. Do not filter one channel without aligning all associated channels.

Categories default to first-observed order. Explicit order must name every
rendered category once; value-derived order needs an unambiguous value per
category. `Labels::humanized()` changes presentation, `Labels::raw()` preserves
spelling, and aliases override display text. None changes scientific identity.
The complete domain is checked for ambiguous displayed names.

### Read measurements from a table

A gauge records millimetres and the report uses centimetres. With PyArrow
22.0.0, put the unit on the field and select it from the table. The second
run has a missing reading, so the third run stays at its original position.

```python
import pyarrow as pa
import lichtung_plot as lp
from lichtung_plot.data import DataRole

field = pa.field("rise", pa.float64(), metadata={"org.lichtung.plot.unit": "v1:mm"})
schema = pa.schema([pa.field("run", pa.int32()), field])
readings = pa.Table.from_arrays([[1, 2, 3], [10., None, 25.]], schema=schema)
plot = lp.scatter(readings, x="run", y="rise").y_target_unit("cm")
y = plot.data(DataRole.Y).numeric()
assert y.unit.expression == "mm"
assert list(y.converted("cm")) == [1., None, 2.5]
plot.save_with("rise.svg", "svg")
```

Keep the Arrow schema when saving Parquet. Passing just `readings["rise"]`
loses the field metadata. For a custom unit, store the UTF-8 bytes of
`unit.to_arrow_metadata()` in the same field key to include its definitions.

You can also supply a Pint or Astropy quantity as `y`, or select a Pint-Pandas
column. For FITS, ECSV or VOTable files, read the file with Astropy first
and pass the resulting `Table` or `QTable`. For example, a flux column
in `mJy` can be displayed with `.y_target_unit("W/m^2/Hz")`. In an Astropy
table, `ct` denotes a count. Use `count` when declaring this unit yourself:
the scientific spelling `ct` means carat. Check the supported producer
versions in `bindings/python/REFERENCE.md`.

### CSV and TSV columns in recipes

For a headerless file with time in the first column and depth in the last,
keep the first row as data and assign names after reading:

```toml
[bindings.data]
path = "readings.csv"
has_header = false
schema = [{ source = { index = 0 }, dtype = "u16" },
          { source = { index = -1 }, dtype = "f64" }]
null_values = [{ source = { index = -1 }, values = ["NA"] }]
column_units = [{ source = { index = -1 }, unit = "mm" }]
key_map = { time = { index = 0 }, depth = { index = -1 } }
```

Use `lichtung-plot check` on `crates/lichtung-plot-cli/examples/headerless/depth.toml`
to try the complete example. Positions start at zero; `-1` selects the last
column at the current width. Use positions for repeated headers. With unique
headers, `schema = { depth = "f64" }` and `null_values = { depth = ["NA"] }`
are shorthand. A record array can mix `source = "0"` (the original header
named `0`) and `source = { index = 0 }` if they identify different columns.
Each option accepts one declaration per physical column. A list of strings
such as `null_values = ["NA"]` applies to all columns.

In Rust, pass `BindingSelector::index(-1)` to `BindingSource::schema` and
`field_null_values`; use `BindingSelector::key("time")` alongside positions.
In Python, `recipe.set_binding_source("data", path, has_header=False,
schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]})` uses plain `str`
and `int` keys. Booleans are rejected. Supplying data in memory bypasses
the file's reading options, units and key map.

### Samples, estimates and supplied geometry

- `BarInput::samples` displays cell means and defaults to deterministic 95%
  percentile-bootstrap intervals. `ErrorBar::confidence_interval().level(...)?`
  can select a level and Student-t or explicit `Bootstrap` seed/resample count.
- `BarInput::estimates` accepts one estimate per cell. With
  `estimates_with_error_bars`, the supplied `Bounds` must enclose it.
- For an independent interval use `BarInput::estimates_with_intervals(mean, lower, upper)`.
  For `[0, 1, 2, 3, 94]` the mean is 20 and the central 50% interval is `[1, 3]`.
  In Python use `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))`.
  The plot shows both positions and preserves all three supplied values. Endpoints
  inherit the estimate unit unless they specify their own compatible units.
- `HistogramInput` and `RaincloudInput` select samples or supplied geometry
  at construction. `HistogramGeometry::bins(lower,upper,height,stat)` retains the
  supplied heights; optional `.kde(...)` and `.rug(...)` own their own columns,
  and no absent component is computed. Raincloud aligns summary, density and
  points independently. Its raw category/hue keys name summary groups, whose
  order controls display, while point alpha follows original point rows.
- A sample histogram can retain its bins/rug while adding a caller-computed KDE
  through `HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y })`, using
  aligned `NumericValues` columns. `HistogramStat::Density` changes the displayed statistic.
- If a sample column carries millimetres, `HistogramBins::Width(10.)` sets
  a 10 mm width. Display the axis in centimetres and each bin spans 1 cm.
  The recipe keeps that width when you replace the column with centimetre
  readings. The new column is still available in centimetres through `data`.

The renderer may compute documented display statistics, but it does not select
hypothesis tests. Supply adjusted p-values as `Significance` display data. The
following complete example constructs explicit pairwise comparisons; it performs
no inferential test:

```rust
{{#include ../../../../crates/lichtung-plot/examples/03_inject_stats.rs:example}}
```

`Significance::between` infers `Pairwise` placement; attached annotations have a
different typed placement. Family capabilities determine which placements exist.
See [family selection](#families) and [text/annotations](#text). Data-dependent
alignment, domain and annotation errors are checked before font work where possible.

Pairwise families can configure local bracket presentation without changing the
supplied results, their original slots, series targets or source bindings:
`SignificanceLayout::inside()` (the default) keeps automatic data-limit expansion,
while `SignificanceLayout::outside()` reserves a measured outer band beyond the
increasing value edge and never expands a fixed data window.
`order(SignificanceOrder::SpanAscending)` packs by actual projected span before
the fallback anchor order; `hide_ns(true)` omits only results displaying as `ns`
while retaining their declaration and layout-record slot. Optional finite
nonnegative `step_px` and `tick_height_px` override the panel theme locally.
Apply the policy with `plot.significance_layout(layout)?`, read the declaration
with `get_significance_layout()`, and clear it with `significance_layout(None)?`
to restore theme geometry and original anchor order. The exact-fit boundary
rejects a policy that cannot fit the assigned panel. The ndarray and Polars
adapters forward the same builder and readback; their
`significance_pairwise`/`significance_pairwise_from_data` producers return
`Significance<Pairwise>` values accepted by `.significance(...)`.

```rust
use lichtung_plot::elements::{SignificanceLayout, SignificanceOrder};

let layout = SignificanceLayout::outside()
    .order(SignificanceOrder::SpanAscending)
    .hide_ns(true)
    .step_px(14.0)?
    .tick_height_px(4.0)?;
let chart = Plot::bar(category, BarInput::estimates(estimate))
    .series(series)
    .significance(results)
    .significance_layout(layout)?;
assert_eq!(chart.get_significance_layout(), Some(layout));
let restored = chart.clone().significance_layout(None)?;
assert_eq!(restored.get_significance_layout(), None);
```

A captured `Layer` snapshot exposes `get_significance_layout()` and
`get_significance()`. In `Output::layout_report()`, each panel
`LayoutNode::significance()` is an ordered slice of `SignificanceComparison`
records carrying `source_index()`, `placement()`, `is_hidden()`, `level()`,
`line()` and `tips()`; hidden entries keep their original slot and placement
with `None` geometry. Full and Style recipes carry `significance_layout`;
applying a Style recipe changes presentation policy without replacing supplied
results.

### Read R² when the response is constant

With a constant response, the total sum of squares is zero and R² is
undefined. `stats::regression::ols` and `ols_with_operation` return
`(intercept, slope, Option<f64>)`. `FitDiagnostics::r_squared()` also
returns `None` in this case. The fitted line and residuals remain available.
A constant predictor still makes the slope undefined and fails the fit.

If an application assigns a finite score of 1 to an exact constant fit,
apply that convention explicitly:

```rust
use lichtung_plot::stats::regression::ols;
let (_, _, r2) = ols(&[0., 1., 2.], &[5., 5., 5.])?;
assert_eq!(r2, None);
let score = r2.unwrap_or(1.0);
# Ok::<(), lichtung_plot::Error>(())
```

```python
from lichtung_plot import regression

fit = regression(x=[0., 1., 2.], y=[5., 5., 5.]).stat_result()
r2 = fit.groups()[0].diagnostics.r_squared
score = 1.0 if r2 is None else r2
```
