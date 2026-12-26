<a id="families"></a>
## Choosing a plot family

[简体中文](../zh-CN/index.html#families)

Every plot belongs to one exact family with its own constructors and options.
The [Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
lists the available signatures, and options that do not apply to a family are
rejected rather than silently ignored. Choose a family from the data you have
and the comparison you want to show, not just from the shape of a mark.

The table lists all 42 families with links to examples and usage notes:

| Constructor | Use and required input | Figure and code walkthrough |
| --- | --- | --- |
| `scatter` | Paired numeric observations at x and y | [Enzyme response](#first-plot) |
| `histogram` | Raw samples or caller-supplied bin heights | [Calibration residuals](#calibration) |
| `density` | Smoothed sample distribution | [Distribution diagnostics](#distribution-diagnostics) |
| `ecdf` | Empirical cumulative distribution with optional weights and tails | [Distribution diagnostics](#distribution-diagnostics) |
| `rugplot` | A tick at each observation on one axis | [Marginal ticks](#python) |
| `eventplot` | Event raster tick marks at observed times across one or more lanes, including ragged and empty lanes | [Response over time](#time-response) |
| `dotplot` | Stacked observation/count dotplots (`dotdensity`/`histodot`, supplied bins) and equal-probability quantile dotplots (`quantiles(k)`, `stack`/`weave`/`swarm`) | [Distribution diagnostics](#distribution-diagnostics) |
| `timeline` | Horizontal interval spans from `start`/`end` or `start`/`duration` across categorical lanes (`overlay`/`pack`) or per-entity `lane_lower`/`lane_height` bar extents | [Response over time](#time-response) |
| `qq` | Sample quantiles against a normal reference | [Distribution diagnostics](#distribution-diagnostics) |
| `point_interval` | Estimates with interval bounds | [Estimate comparisons](#estimate-comparisons) |
| `errorbar` | Two-dimensional Cartesian centers with horizontal, vertical, or dual-axis `ErrorArms` (symmetric, asymmetric offsets, or endpoints), optional limit arrows, and per-axis interval selection | [Python](#python) |
| `line` | Numeric line series, optionally with a band | [Response over time](#time-response) |
| `area` | Filled region between a series and a constant or per-row baseline (`linear`, `step_pre`, `step_post`, `step_mid`) | [Python](#python) |
| `ribbon` | Ordered filled envelope (`lower <= upper`) with no center and optional boolean `where` mask | [Python](#python) |
| `fill_between` | Filled region between two potentially crossing curves with optional `above`, `below`, or `where` mask condition | [Python](#python) |
| `step` | Ordered observation step series (`pre`, `post`, or `mid`) | [Response over time](#time-response) |
| `stairs` | Constant-height intervals over `n + 1` monotonic edges with optional baseline and fill | [Response over time](#time-response) |
| `summary_line` | Repeated-observation summary series with optional single- or multi-level intervals | [Python](#python) |
| `trajectory` | Repeated trajectories kept separate by an explicit group | [Ordered processes](#ordered-processes) |
| `stackplot` | Contributions on a shared or independently sampled x axis | [Stacked areas](#stackplot) |
| `line_path` | Numeric paths connected in input order | [Ordered processes](#ordered-processes) |
| `stem` | Two-dimensional stems from a true baseline to each value, with optional circle heads and vertical or horizontal orientation | [Ordered processes](#ordered-processes) |
| `strip` | Individual observations on a categorical or native-scale axis with default identity, stable jitter, within-group dodge, and vertical or horizontal orientation | [Distribution diagnostics](#distribution-diagnostics) |
| `interaction` | Profiles across categorical conditions, with grouped estimates and bounds | [Ordered processes](#ordered-processes) |
| `coefficient` | Named additive contrasts or estimates, with optional availability status, detail and value labels | [Estimate comparisons](#estimate-comparisons) |
| `forest` | Estimates and intervals around a reference, optionally on a Log10 display | [Effects and intervals](#effect-intervals) |
| `dumbbell` | Paired positions joined by connectors | [Estimate comparisons](#estimate-comparisons) |
| `heatmap` | Categorical rows and columns filled by a continuous value | [Response heatmap](#expression-heatmap) |
| `bar` | Vertical samples or supplied estimates | [Estimate comparisons](#estimate-comparisons) |
| `horizontal_bar` | Horizontal samples or supplied estimates | [Estimate comparisons](#estimate-comparisons) |
| `stacked_bar` | Vertical stacks with explicit category and series/component labels | [Composition profiles](#composition-profiles) |
| `stacked_horizontal_bar` | Horizontal stacks with explicit category and series/component labels | [Composition profiles](#composition-profiles) |
| `boxplot` | Quartiles and whiskers from samples or supplied summaries | [Distribution diagnostics](#distribution-diagnostics) |
| `boxenplot` | Nested quantile intervals from samples or supplied letter values | [Letter values](#data) |
| `violin` | Grouped mirrored, single-sided, or split sample-density or supplied-curve violins with real inner marks | [Distribution diagnostics](#distribution-diagnostics) |
| `ridgeline` | Horizontal density profiles stacked along vertical category baselines from samples or supplied `DensityProfiles`, with configurable `overlap`, `area`/`width`/`count` normalization, and `profile_scope`/`grid_scope` | [Distribution diagnostics](#distribution-diagnostics) |
| `raincloud` | Grouped samples with density, summary and points, or complete supplied geometry | [Beyond the average](#distributions) |
| `regression` | Numeric relationship with a fitted display regression line | [Calibration](#calibration) |
| `marginal` | Two numeric variables shown jointly with marginal distributions | [Joint measurements](#joint-measurements) |
| `matrix` | Scatter matrix of named numeric variables, not arbitrary cells | [Multivariate assay](#multivariate-assay) |
| `beeswarm` | Packed points on categorical rows, optionally colored by a fixed color or numeric variable | [Composition profiles](#composition-profiles) |
| `waterfall` | Ordered positive and negative deltas from an explicit starting total, or multi-series staged measures (`relative`, `absolute`, `total`) | [Ordered processes](#ordered-processes) |

Each family defines which data channels are required; optional hue, group or
color settings cannot stand in for them. A stacked bar, for example, needs both
a category and a component/series label, whereas a beeswarm needs a categorical
row and a numeric position. When you supply geometry such as bin heights or
raincloud summaries, the renderer draws those values directly; it does not
rerun an analysis to compute them.

#### What each dot represents

`Plot::dotplot(values).binning(DotplotBinning::dotdensity_width(1.0)?)`
starts a new bin when a value reaches the first value in the current bin
plus one. For `0.2, 0.9, 1.1`, all three observations stack at `0.65`, the
midpoint of the extremes. With `DotplotBinning::histodot_edges([0.0, 1.0, 2.0])?`,
the same observations give two dots in the first bin and one in the second.
Use `Plot::dotplot_bin_edges(edges, counts)` for precomputed counts. A table
of `n` counts needs a separate source for the `n + 1` edges.

For a fixed number of dots per group, `Plot::dotplot(values).quantiles(4)?`
places one dot at each of the 12.5th, 37.5th, 62.5th and 87.5th percentiles.
Each represents one quarter of the probability mass. Read the probabilities
and values together from `ScientificResult::QuantileDots` in `render_with_results()`.

#### Staged and multi-series waterfalls

Use `Plot::waterfall_stages(category, value, measures)` (or Python
`waterfall(category=..., value=..., measure=..., series=..., base=...)`,
`nd::Waterfall::stages(c, v, m)`, `pl::Waterfall::stages_from_data(&df, "stage", "v", "measure")`)
when stages combine `relative` deltas, `absolute` balance resets, and `total`
subtotals, optionally across independent `.series(...)` groups with scalar
`.base(...)` or per-row `.base_values(...)` baselines:

```rust
use lichtung_plot::{plots::WaterfallMeasure as M, CategoryValues, NumericValues, Plot};

let plot = Plot::waterfall_stages(
    CategoryValues::new("stage", ["Start", "Sub", "Reset", "Adjust", "Final"])?,
    NumericValues::nullable("v", [Some(3.0), None, Some(10.0), Some(-2.0), None]),
    vec![M::Relative, M::Total, M::Absolute, M::Relative, M::Total],
)
.base(5.0)
.connectors(true)
.terminal_total(false);
```

```python
import lichtung_plot as lp

plot = lp.waterfall(
    category=["Start", "Sub", "Reset", "Adjust", "Final"],
    value=[3.0, None, 10.0, -2.0, None],
    measure=["relative", "total", "absolute", "relative", "total"],
    base=5.0,
).connectors(True).terminal_total(False)
```

### Mixing families and arranging plots

`Plot::erase()` converts an exact plot into `Plot<kind::Any>` so it can be
stored beside plots from other families. It keeps common configuration,
preflight and publication, but family-specific setters are no longer available
afterward. Configure the exact plot before erasing it or placing it in a Canvas.
`Matrix` and `Marginal` keep their internal regions when nested in a Canvas or
used as whole plots in `facet_series`; `facet_map` builds a composite from a
table grouped by rows. See [facets and Canvas](#composition).

The [Python interface](#python) provides the same 42 families as exact classes
with their own options. Browse the [gallery](#gallery) by scientific question
to find complete figures and source.

<a id="stackplot"></a>
### Stacked areas on different sampling grids

Two instruments report rates on alternate days. To retain the full time span of
both records, supply each series separately and request `union_support`:

```python
import lichtung_plot as lp

p = lp.stackplot(
    series=[("A", [1, 3, 5], [2, 5, 1]), ("B", [2, 4, 6], [3, 6, 7])],
    alignment="union_support",
)
run = p.render_with_results()
result = run.results[0].value
```

At day 5, B's thickness is 6.5. The bottom of B drops from 1 to 0 as A
ends. The last two spans show both limits. A missing value breaks support;
a repeated x records a jump in input order. `interpolate` restricts the plot
to continuous shared support. The default `exact` connects adjacent sampled
columns without filling missing cells.

For a single table use `lp.stackplot(d, x="day", value="rate", series="arm")`.
Use `.group(segment_ids)` to separate runs within a series. Supply one
segment key per observation. Each run is sorted independently by x, and
two runs of the same series cannot cover the same open interval.
For a shared grid pass `x`, `series_keys` and `thickness` with one row per
series. Rust provides `Plot::stackplot`, `Plot::stackplot_series` and
`Plot::stackplot_matrix`. The ndarray and Polars adapters expose `Stackplot::new`,
`from_data`, `series`, `series_from_data` and `matrix`.

The default zero baseline stacks positive and negative contributions separately.
`normalization="sign"` scales each populated side to unit magnitude.
`"total"` requires nonnegative values and a positive sum. For nonnegative
data try `baseline="sym"`, `"wiggle"` or `"weighted_wiggle"`.

Use additive contributions even for percentages. For instance, supply
temperature changes in `Δ°C` or `Δ°F`. A reading of 20 °C is a temperature
point. If the role is unknown, explicitly declare a difference on the same
scale. Convert independent power levels in dBm to mW before stacking and
keep the raw thickness axis in linear power units.

With either normalization, `.y_unit("kg").y_target_unit("%")` declares
kilograms for the input and displays shares as percentages. Contributions
of 1 kg and 3 kg give thicknesses of 25 and 75. The result keeps `value`
in kilograms. Interpolation and zero crossings use the original x coordinate,
so converting wavelength to frequency preserves the source endpoint order.

<a id="bar-counts"></a>
### Explicit cell counts and weighted mass on ordinary bars

`Bar` and `HorizontalBar` accept explicit count input (`BarInput::counts()` in
Rust, `count=True` in Python) to count rows per category (and optional series
or facet cell) without supplying synthetic value observations. Adding
`.weights(...)` (or `weights=...`) sums non-negative additive weights in their
declared physical unit and supports target unit conversion while retaining
exact observation counts (`SummaryField::N`) and member provenance.

```rust
use lichtung_plot::{
    plots::BarInput,
    CategoryValues, NumericValues, Plot,
};

let counts = Plot::bar(
    CategoryValues::new("group", ["A", "A", "B"])?,
    BarInput::counts().weights(
        NumericValues::new("mass", [250.0, 500.0, 125.0]).unit("g")?,
    ),
)
.y_target_unit("kg")?;
```

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues

p = lp.bar(
    category=["A", "A", "B"],
    count=True,
    weights=NumericValues.measured([250.0, 500.0, 125.0], "g"),
).y_target_unit("kg")
```

<a id="stacked-bar-shares"></a>
### Shares within a stacked bar

Each section combines the rows for one series in a category. Use
`.normalization("total")` to show each section as a fraction of that
category's total. This requires nonnegative section sums and a positive
total. For gains and losses, `"sign"` scales gains to 1 and losses to −1
separately. The default `"none"` keeps the sums in their original units.
Each panel computes its own fractions.

The first section below totals 3 kg and occupies 75% of the bar. With
a horizontal stack, set `x_target_unit("%")` instead. In Rust, both
orientations use `.normalization(StackNorm::Total)` or `StackNorm::Sign`
from `lichtung_plot::plots`.

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues

p = lp.stacked_bar(
    category=["A", "A", "A"],
    series=["solid", "solid", "liquid"],
    value=NumericValues.measured([1.0, 2.0, 1.0], "kg"),
).normalization("total").y_target_unit("%")
```

<a id="bar-labels"></a>
### Bar labels across ordinary, horizontal, and stacked bars

`Bar`, `HorizontalBar`, `StackedBar`, and `StackedHorizontalBar` accept
attached `.bar_labels(...)` declarations emitting real `DataLabel` primitives.
Displayed values and geometric anchors are configured independently on the
prepared bars: for a bar with baseline `10`, height `3`, endpoint `13`, and
outer error end `15`, `value="segment"` displays `3` while `value="endpoint"`
displays `13`, and `anchor` places the label at `11.5` (`center`), `13`
(`edge`), or `15` (`error_end`). Omitting arguments defaults to `endpoint`
anchored at `edge`.

When `anchor="error_end"` is requested on a bar without a drawn error bar
(such as a stacked segment, an estimate without bounds, or a hidden interval),
placement falls back to `edge`. Negative bars and reversed value axes preserve
both the scientific value and outward placement. Explicit axis windows clip
out-of-range anchors without altering the displayed value, while automatic axes
expand to protect default panel margins. Numeric labels use `.bar_label_format(...)`
(or `NumericTarget::BAR_LABEL` / `"bar_label"`), and `segment` labels apply
difference unit conversions without adding affine offsets.

Authored text (`BarLabels::text` / `text=...`) and per-entity CSS pixel padding
(`padding_values` / `padding=...`) bind to prepared bar entities by entity slot
or keyed `CellValues` (`(facet..., position[, series])`), never requiring the
pre-aggregation observation count.

```rust
use lichtung_plot::{
    plots::{BarInput, BarLabelAnchor, BarLabels, Baseline},
    CategoryValues, NumericFormat, NumericValues, Plot,
};

let plot = Plot::bar(
    CategoryValues::new("group", ["A", "B"])?,
    BarInput::heights_with_offsets(
        NumericValues::new("delta", [3.0, -2.0]),
        NumericValues::new("lo", [1.0, 1.5]),
        NumericValues::new("hi", [2.0, 1.0]),
    ),
)
.baseline(Baseline::constant(10.0))
.bar_labels(BarLabels::segment().anchor(BarLabelAnchor::ErrorEnd))
.bar_label_format(NumericFormat::from_specifier("+.1f")?);
```

```python
import lichtung_plot as lp

p = (
    lp.bar(category=["A", "B"], height=[3.0, -2.0], minus=[1.0, 1.5], plus=[2.0, 1.0])
    .baseline(10.0)
    .bar_labels(value="segment", anchor="error_end", padding=5.0)
    .bar_label_format("+.1f")
)
```
