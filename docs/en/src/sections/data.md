<a id="data"></a>
## Data and tables

[简体中文](../zh-CN/index.html#data)

The renderer takes `NumericValues`, `CategoryValues`, `BooleanValues` and
explicit scientific input types rather than a dataframe runtime. Each value owns
an immutable snapshot, so changing a caller's container after construction does
not change a plot. Convert or project external containers at the application
boundary before plotting.

### Values, missing entries and categories

Numeric values keep their original aligned slots and store validity separately.
Null and NaN are different: the plot family decides whether non-finite or
unavailable values apply. `SourceRows` supplies diagnostic identities, not
compacted array indices. Keep row positions, source IDs and raw category keys
distinct, and filter every associated channel together.

Categories default to first-observed order. An explicit order must list every
rendered category exactly once; value-derived order needs one unambiguous value
per category. `Labels::humanized()` changes display text, `Labels::raw()`
preserves spelling, and aliases override display labels. None of them changes
scientific identity, and the complete domain is checked for ambiguous displayed
names.

### Read measurements from a table

A gauge records millimetres and the report uses centimetres. With PyArrow
22.0.0, put the unit on the field and select it from the table. The second run
has a missing reading, so the third run stays at its original position.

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

Keep the Arrow schema when saving Parquet; passing just `readings["rise"]`
loses the field metadata. For a custom unit, store the UTF-8 bytes of
`unit.to_arrow_metadata()` under the same field key to include its definitions.

You can also pass a Pint or Astropy quantity as `y`, or select a Pint-Pandas
column. For FITS, ECSV or VOTable files, read the file with Astropy first and
pass the resulting `Table` or `QTable`. For example, a flux column in `mJy`
can be displayed with `.y_target_unit("W/m^2/Hz")`. In an Astropy table, `ct`
denotes a count; use `count` when declaring this unit yourself, because the
scientific spelling `ct` means carat. Supported producer versions are listed
in `bindings/python/REFERENCE.md`.

### CSV and TSV columns in recipes

For a headerless file with time in the first column and depth in the last, keep
the first row as data and assign names after reading:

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

Try the complete example with `lichtung-plot check` on
`crates/lichtung-plot-cli/examples/headerless/depth.toml`. Positions start at
zero and `-1` selects the last column at the current width. Use positions for
repeated headers; with unique headers, `schema = { depth = "f64" }` and
`null_values = { depth = ["NA"] }` are shorthand. A record array can mix
`source = "0"` (the original header named `0`) and `source = { index = 0 }`
if they identify different columns. Each option accepts one declaration per
physical column, and a string list such as `null_values = ["NA"]` applies to
every column.

In Rust, pass `BindingSelector::index(-1)` to `BindingSource::schema` and
`field_null_values`, and use `BindingSelector::key("time")` alongside
positions. In Python,
`recipe.set_binding_source("data", path, has_header=False, schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]})`
accepts plain `str` and `int` keys; booleans are rejected. Supplying data in
memory bypasses the file's reading options, units and key map.

### Samples, estimates and supplied geometry

- `BarInput::samples` displays cell means with deterministic 95% percentile
  bootstrap intervals by default. `ErrorBar::confidence_interval().level(...)?`
  selects the level and either Student-t or explicit `Bootstrap` seeds and
  resample counts.
- `BarInput::estimates` accepts one estimate per cell. With
  `estimates_with_error_bars`, the supplied `Bounds` must enclose the estimate.
- Use `BarInput::estimates_with_intervals(mean, lower, upper)` for an
  independent interval. For `[0, 1, 2, 3, 94]`, the mean is 20 and the central
  50% interval is `[1, 3]`. In Python write
  `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))`. The plot shows
  both positions and preserves all three supplied values. Endpoints inherit the
  estimate unit unless they declare their own compatible unit.
- `HistogramInput` and `RaincloudInput` choose samples or supplied geometry at
  construction. `HistogramGeometry::bins(lower, upper, height, stat)` keeps the
  supplied heights; optional `.kde(...)` and `.rug(...)` own independent
  columns, and any omitted component is not computed. A raincloud aligns its
  summary, density and points independently. Its raw category and hue keys
  identify summary groups, whose order controls display, while point alpha
  follows the original point rows.
- A sample histogram can keep its bins and rug while adding a caller-computed
  kernel density through
  `HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y })`, using
  aligned `NumericValues` columns. `HistogramStat::Density` changes the
  displayed statistic.
- When a sample column is measured in millimetres, `HistogramBins::Width(10.)`
  sets a 10 mm width. Display the axis in centimetres and each bin spans 1 cm.
  The recipe keeps that width when you replace the column with centimetre
  readings; `data` still returns the new column in centimetres.

The renderer computes documented display statistics but does not choose
hypothesis tests. Supply adjusted p-values as `Significance` display data. The
complete example below constructs explicit pairwise comparisons without
performing an inferential test:

```rust
{{#include ../../../../crates/lichtung-plot/examples/03_inject_stats.rs:example}}
```

`Significance::between` infers `Pairwise` placement; attached annotations use
a different typed placement. Plot families determine which placements exist;
see [plot families](#families) and [text and annotations](#text). Data-dependent
alignment, domain and annotation errors are checked before font work when
possible.

### Displaying supplied significance comparisons

Pairwise plot families can change local bracket presentation without changing
supplied results, original slots, series targets or source bindings:

- `SignificanceLayout::inside()` (default) keeps automatic data-limit
  expansion. `SignificanceLayout::outside()` reserves a measured outer band
  beyond the increasing value edge and never expands a fixed data window.
- `order(SignificanceOrder::SpanAscending)` packs by actual projected span
  before the fallback anchor order. `hide_ns(true)` omits only results
  displayed as `ns`, while retaining their declaration and layout-record slot.
- Optional finite nonnegative `step_px` and `tick_height_px` override the
  panel theme locally. Apply a policy with
  `plot.significance_layout(layout)?`, read it with
  `get_significance_layout()`, and clear it with
  `significance_layout(None)?` to restore theme geometry and anchor order.
  A panel too small for the policy is rejected during preflight.

The ndarray and Polars adapters expose the same builder and readback; their
`significance_pairwise` and `significance_pairwise_from_data` helpers return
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

A captured `Layer` snapshot also exposes `get_significance_layout()` and
`get_significance()`. In `Output::layout_report()`, each panel's
`LayoutNode::significance()` is an ordered slice of
`SignificanceComparison` records with `source_index()`, `placement()`,
`is_hidden()`, `level()`, `line()` and `tips()`. Hidden entries keep their
original slot and placement with `None` geometry. Full and Style recipes both
carry `significance_layout`; applying a Style recipe changes presentation
without replacing supplied results.

### R² for a constant response

When every response is equal, the total sum of squares is zero and R² is
undefined. `stats::regression::ols` and `ols_with_operation` return
`(intercept, slope, Option<f64>)`, and `FitDiagnostics::r_squared()` also
returns `None` in this case. The fitted line and residuals remain available. A
constant predictor still leaves the slope undefined and fails the fit.

If an application uses the convention that an exact constant fit scores 1,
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
