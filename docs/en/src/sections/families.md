<a id="families"></a>
## Choosing a plot family

[简体中文](../zh-CN/index.html#families)

Every plot belongs to one exact family with its own constructors and options.
The [Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
lists the available signatures, and options that do not apply to a family are
rejected rather than silently ignored. Choose a family from the data you have
and the comparison you want to show, not just from the shape of a mark.

The table lists all 43 families with links to examples and usage notes:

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
| `ohlc` | Open-high-low-close candlesticks (`candle`) and tick bars (`ticks`) at exact observed times with automatic local-spacing or explicit `px`/`data`/`duration` `bar_width` | [Response over time](#time-response) |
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
| `waffle` | Exact counts or rounded mass allocations | [Integer cells](#waffle) |
| `waterfall` | Ordered positive and negative deltas from an explicit starting total, or multi-series staged measures (`relative`, `absolute`, `total`) | [Ordered processes](#ordered-processes) |

Each family defines which data channels are required; optional hue, group or
color settings cannot stand in for them. A stacked bar, for example, needs both
a category and a component/series label, whereas a beeswarm needs a categorical
row and a numeric position. When you supply geometry such as bin heights or
raincloud summaries, the renderer draws those values directly; it does not
rerun an analysis to compute them.

<a id="waffle"></a>
#### Waffle: reading a rounded composition

Three samples have equal mass. After each receives three cells, one of
the ten remains. The first sample wins the tie by input order.

```python
import lichtung_plot as lp

labels = ["A", "B", "C"]
p = lp.waffle(category=labels, mass=[1., 1., 1.], rows=2, columns=5)
r = p.stat_result()
assert list(r.blocks) == [4, 3, 3]
assert list(r.proportions) == [1 / 3] * 3
```

Report one third for A. Its quota was 10/3 cells and its rounding error
was +2/3 cell. Read `r.cells` for the positions in this allocation.
`order="column_major"`, `start="bottom_right"` and `gap=0.1` change the
placement and spacing. The gap is a fraction of the cell pitch.

For a fixed amount per cell, use `mass=[1., 3., 5.], unit_value=2., rows=2`.
The default rounds the total quota 4.5 to four (ties to even) and allocates
by largest remainder: `[1, 1, 2]`. With `rounding="nearest"` each quota
rounds independently to `[0, 2, 2]`. `floor` and `ceil` also act per
category. Supply positive total mass in one additive unit and combine
duplicate categories before plotting.

For exact counts use `lp.waffle(category=labels, count=[2, 0, 3], rows=2)`.
Five cells occupy a two-by-three grid. A category and its zero-based repeat
number identify an editable cell even after changing traversal order.
With mass, edit the category as a whole. To edit individual cells from a
particular allocation, keep the result and pass `count=list(r.blocks)`
with its original category order to a new plot.

In Rust use `Plot::waffle(WaffleInput::mass(categories, mass)).grid(2, 5)?`
or `Plot::waffle(WaffleInput::counts(categories, counts)).rows(2)?`.
Select columns with `nd::Waffle::mass_from_data(a.view(), 0, 1)?`
or `pl::Waffle::counts_from_data(&df, "category", "count")?`.
For CSV, generate `lichtung-plot template waffle --input-mode mass`,
set the binding path and the `category` and `mass` column names, then run
`lichtung-plot check chart.toml` before publishing.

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

The [Python interface](#python) provides the same 43 families as exact classes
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
