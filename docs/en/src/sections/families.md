<a id="families"></a>
## Choosing a plot family

[简体中文](../zh-CN/index.html#families)

Every plot belongs to one exact family with its own constructors and options.
The [Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
lists signatures for the published release. For the development checkout,
run `cargo doc -p lichtung-plot --no-deps` locally. Choose a family based on
your data and the comparison you want to show. Each family rejects unsupported options.

The table lists all 54 families with links to examples and usage notes:

| Constructor | Use and required input | Examples and usage |
| --- | --- | --- |
| `scatter` | Paired observations on numeric, temporal or categorical axes | [Enzyme response](#first-plot) |
| `histogram` | Raw samples or caller-supplied bin heights | [Calibration residuals](#calibration) |
| `density` | Smoothed sample distribution | [Distribution diagnostics](#distribution-diagnostics) |
| `ecdf` | Empirical cumulative distribution with optional weights and tails | [Distribution diagnostics](#distribution-diagnostics) |
| `rugplot` | A tick at each observation on one axis | [Python](#py-rugplot) |
| `eventplot` | Event raster tick marks at observed times across one or more lanes, including ragged and empty lanes | [Python](#py-eventplot) |
| `dotplot` | Stacked observation/count dotplots (`dotdensity`/`histodot`, supplied bins) and equal-probability quantile dotplots (`quantiles(k)`, `stack`/`weave`/`swarm`) | [What each dot represents](#dot-meaning) |
| `timeline` | Horizontal interval spans from `start`/`end` or `start`/`duration` across categorical lanes (`overlay`/`pack`) or per-entity `lane_lower`/`lane_height` bar extents | [Python](#py-timeline) |
| `ohlc` | Open-high-low-close candlesticks (`candle`) and tick bars (`ticks`) at exact observed times with automatic local-spacing or explicit `px`/`data`/`duration` `bar_width` | [Python](#py-ohlc) |
| `qq` | Sample quantiles against a normal reference | [Distribution diagnostics](#distribution-diagnostics) |
| `point_interval` | Estimates with interval bounds | [Estimate comparisons](#estimate-comparisons) |
| `errorbar` | Two-dimensional Cartesian centers with horizontal, vertical, or dual-axis `ErrorArms` (symmetric, asymmetric offsets, or endpoints), optional limit arrows, and per-axis interval selection | [Python](#py-errorbar) |
| `line` | Ordered observations with numeric, temporal or categorical x, optionally with a band | [Response over time](#time-response) |
| `horizon` | Signed deviations folded into bands, one strip per group | [Reading a horizon plot](#horizon) |
| `area` | Filled region between a series and a constant or per-row baseline (`linear`, `step_pre`, `step_post`, `step_mid`) | [Filled regions](#py-filled-regions) |
| `ribbon` | Ordered filled envelope (`lower <= upper`) with no center and optional boolean `where` mask | [Filled regions](#py-filled-regions) |
| `fill_between` | Filled region between two potentially crossing curves with optional `above`, `below`, or `where` mask condition | [Filled regions](#py-filled-regions) |
| `step` | Ordered observation step series (`pre`, `post`, or `mid`) | [Steps and intervals](#step-and-stairs) |
| `stairs` | Constant-height intervals over `n + 1` monotonic edges with optional baseline and fill | [Steps and intervals](#step-and-stairs) |
| `summary_line` | Repeated-observation summary series with optional single- or multi-level intervals | [Python](#py-summary-line) |
| `trajectory` | Repeated trajectories kept separate by an explicit group | [Ordered processes](#ordered-processes) |
| `partial_dependence` | Supplied ICE rows and a supplied or computed population curve | [Partial dependence](#partial-dependence) |
| `stackplot` | Contributions on a shared or independently sampled x axis | [Stacked areas](#stackplot) |
| `line_path` | Numeric paths connected in input order, with optional metric-space normal error bands | [Ordered processes](#ordered-processes) |
| `stem` | Two-dimensional stems from a true baseline to each value, with optional circle heads and vertical or horizontal orientation | [Python](#py-stem) |
| `strip` | Individual observations on a categorical or native-scale axis with default identity, stable jitter, within-group dodge, and vertical or horizontal orientation | [Python](#py-strip) |
| `interaction` | Profiles across categorical conditions, with grouped estimates and bounds | [Ordered processes](#ordered-processes) |
| `coefficient` | Named additive contrasts or estimates, with optional availability status, detail and value labels | [Estimate comparisons](#estimate-comparisons) |
| `forest` | Estimates and intervals around a reference, optionally on a Log10 display | [Effects and intervals](#effect-intervals) |
| `dumbbell` | Paired positions joined by connectors | [Estimate comparisons](#estimate-comparisons) |
| `confusion_matrix` | Paired class labels or a labeled square summary | [Classification errors](#confusion-matrix) |
| `heatmap` | Categorical rows and columns filled by a continuous value | [Response heatmap](#expression-heatmap) |
| `calendar_heatmap` | Proleptic Gregorian year-by-week calendar heatmap from civil dates or instants and numeric values with daily aggregation, stepped month borders, and shared color scale | [Python](#py-calendar-heatmap) |
| `bar` | Vertical bars for samples, supplied estimates, counts or weighted totals | [Estimate comparisons](#estimate-comparisons) |
| `horizontal_bar` | Horizontal bars for samples, supplied estimates, counts or weighted totals | [Estimate comparisons](#estimate-comparisons) |
| `stacked_bar` | Vertical stacks of values or shares by category and series | [Composition profiles](#composition-profiles) |
| `stacked_horizontal_bar` | Horizontal stacks of values or shares by category and series | [Composition profiles](#composition-profiles) |
| `boxplot` | Quartiles and whiskers from samples or supplied summaries | [Distribution diagnostics](#distribution-diagnostics) |
| `boxenplot` | Nested quantile intervals from samples or supplied letter values | [Letter values](#nested-quantiles) |
| `violin` | Grouped mirrored, single-sided, or split sample-density or supplied-curve violins with real inner marks | [Distribution diagnostics](#distribution-diagnostics) |
| `ridgeline` | Horizontal density profiles stacked along vertical category baselines from samples or supplied `DensityProfiles`, with configurable `overlap`, `area`/`width`/`count` normalization, and `profile_scope`/`grid_scope` | [Python](#py-ridgeline) |
| `raincloud` | Grouped samples with density, summary and points, or complete supplied geometry | [Beyond the average](#distributions) |
| `data_ellipse` | Weighted t or normal ellipse; circle at a data distance | [Data ellipse](#data-ellipse) |
| `covariance_ellipse` | Paired scatter with sample or supplied covariance | [Covariance](#covariance-ellipse) |
| `regression` | Numeric relationship with a fitted display regression line | [Calibration](#calibration) |
| `marginal` | Two numeric variables shown jointly with marginal distributions | [Joint measurements](#joint-measurements) |
| `matrix` | Scatter matrix of named numeric variables, not arbitrary cells | [Multivariate assay](#multivariate-assay) |
| `beeswarm` | Packed points on categorical rows, optionally colored by a fixed color or numeric variable | [Composition profiles](#composition-profiles) |
| `indicator` | One number, an absolute or relative change, or a supplied change | [Single indicators](#indicator) |
| `waffle` | Exact counts or rounded mass allocations | [Integer cells](#waffle) |
| `waterfall` | Ordered positive and negative deltas from an explicit starting total, or multi-series staged measures (`relative`, `absolute`, `total`) | [Ordered processes](#ordered-processes) |
| `euler` | Areas fitted to exclusive set sizes, supplied boundaries or a schematic Venn diagram | [Set diagrams](#set-diagrams) |
| `upset` | Exact set-membership intersection bars, marginal set bars, dot/connector matrix, and aligned attribute sub-panels from indicator matrices/tables, exact integer counts, or weighted mass | [Python](#py-upset) |
| `stage_funnel` | Ordered stage quantities with exact `width` or 2D `area` encoding, optional discrete series stacking, adjacent connectors, and per-series value/percentage labels | [Stage funnels](#stage-encoding) |

For points, segments, rectangles, paths or polygon faces you have already
specified, use [`geometry` on a Drawing](#supplied-geometry).

Each family defines which data channels are required; optional hue, group or
color settings cannot stand in for them. A stacked bar, for example, needs both
a category and a component/series label, whereas a beeswarm needs a categorical
row and a numeric position. When you supply geometry such as bin heights or
raincloud summaries, the renderer draws those values directly; it does not
rerun an analysis to compute them.

#### Normal error bands along paths

A data-backed `line_path` accepts `.normal_band(error, metric)` and optional
explicit `.normals(N)` (`[n, 2]`) to offset a symmetric error band along the
path normal in source coordinates before display-unit conversion, axis reversal,
or nonlinear projection. The default `NormalMetric::isotropic()` operates in
bare coordinates or commensurable physical difference units (such as `m` and
`cm`, or `°C` and `°F` with `Δ°C`/`Δ°F` error); `NormalMetric::scaled(x, y)`
declares explicit positive finite coordinate scales per unit normal distance.
Tangents use one-sided differences at run endpoints and central differences at
interior points, splitting cleanly at gaps and groups without inventing
connectors. Supplied normals are normalized in the declared metric directly,
allowing coincident path vertices. A missing distance follows the path's gap
policy: `break` splits both the line and band, and `connect` joins their retained
neighbors. Both edges use the path's connection template, or join projected
endpoints directly by default. Each picked segment includes the supplied
normal components at both endpoints.

<a id="indicator"></a>
#### Single indicators

Use `indicator(value=120, reference=100, delta="relative")` in Python or
`Plot::indicator(120).delta(100, Delta::Relative)` in Rust. The change is
0.2 and the default label is 20%. For the signed difference 20, choose
`"absolute"`. With no delta request only the value appears. With a delta
request and no reference the comparison uses this same reading, even
after earlier renders. A zero reference leaves the relative change
unavailable and keeps the reading visible.

For a measured difference use `indicator(value=1.2, unit="m", reference=100,
reference_unit="cm", delta="absolute")`. Temperature points subtract to
intervals; use a scale with a physical zero for relative comparisons.
If the only measurement is a decrease of three metres, use
`indicator(delta_value=-3, delta_kind="absolute", unit="m")` or
`Plot::indicator_delta(-3, Delta::Absolute).unit("m")?`.

Select a reading explicitly with `indicator(data, value="reading",
reduction="last_valid")`. Use `"mean"`, `"median"`, `"sum"` or a quantile
probability for an estimate. Read `stat_result().value_members` to trace
the contributing slots. The number and change have separate
`number_format` and `delta_format` controls and editable roles
`INDICATOR_NUMBER` and `INDICATOR_DELTA`. Start a CSV recipe with
`lichtung-plot template indicator --input-mode records`, then supply the
file path and select the reading column.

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

<a id="dot-meaning"></a>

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

<a id="stage-encoding"></a>

#### Stage funnels (`stage_funnel`)

Use `Plot::stage_funnel(stage, value)` (or Python
`stage_funnel(data=None, *, stage=..., value=..., series=..., encoding="width")`,
`nd::StageFunnel::new`, `pl::StageFunnel::from_data`) to compare ordered, nonnegative stage
quantities with width-proportional (`StageFunnelEncoding::Width`, default) or
true 2D frustum polygon-area (`StageFunnelEncoding::Area`) geometry. Rebounds
and zero stages are preserved without inventing missing stages or merging
distinct raw keys by display text. Enable adjacent connectors, quantity labels,
and per-series percentage denominators (`Initial`, `Previous`, `Total`) on
demand. `Previous` is undefined at the first stage and after a zero stage.
Keep the measurement axis linear and unbroken. A nonlinear scale or a gap
would distort the encoded widths or areas and is rejected.
In Python, `stat_result()` returns the ratios and geometry in a `StageFunnelResult`.
For the rendered plot, read the corresponding entry’s `value` in `render_with_results().results`.

```rust
use lichtung_plot::{
    plots::{StageFunnelDenominator as D, StageFunnelEncoding},
    CategoryValues, NumericValues, Plot,
};

let plot = Plot::stage_funnel(
    CategoryValues::new("stage", ["Visit", "Signup", "Paid"])?,
    NumericValues::new("users", [100.0, 60.0, 30.0]),
)
.encoding(StageFunnelEncoding::Area)
.connectors(true)
.show_values(true)
.percent_labels([D::Initial, D::Previous, D::Total]);
```

```python
import lichtung_plot as lp

plot = lp.stage_funnel(
    stage=["Visit", "Signup", "Paid"],
    value=[100.0, 60.0, 30.0],
    encoding="area",
    connectors=True,
    show_values=True,
    percent_labels=["initial", "previous", "total"],
)
```

### Mixing families and arranging plots

`Plot::erase()` converts an exact plot into `Plot<kind::Any>` so it can be
stored beside plots from other families. It keeps common configuration,
preflight and publication, but family-specific setters are no longer available
afterward. Configure the exact plot before erasing it or placing it in a Canvas.
`Matrix` and `Marginal` keep their internal regions when nested in a Canvas or
used as whole plots in `facet_series`; `facet_map` builds a composite from a
table grouped by rows. See [facets and Canvas](#composition).

The [Python interface](#python) provides the same 54 families as exact classes
with their own options. Browse the [gallery](#gallery) by scientific question
to find complete figures and source.

<a id="horizon"></a>
### Reading a horizon plot

The two stations reach opposite extremes at the same time. Use a common baseline
of 10 and a width of 2 to compare their departures on two aligned strips.

```python
import lichtung_plot as lp

p = lp.horizon(
    x=[0, 1, 2, 0, 1, 2],
    value=[10, 15, 10, 10, 5, 10],
    group=["A", "A", "A", "B", "B", "B"],
    baseline=10, bands=3, band_width=2, negative="below",
)
r = p.stat_result()
assert r.observations[1].thickness == (2.0, 2.0, 1.0)
assert r.observations[4].deviation == -5.0
```

At time 1, color depth indicates two full bands. Multiply their number by
the band width and add the remaining height: `2 × 2 + 1 = 5`. Direction
and color give the sign. `negative="below"` puts deficits below zero; the
default `"mirror"` folds both signs upward. A row-aligned `baseline` can
follow a changing reference.

Omit `band_width` to divide the largest absolute departure across all groups
by `bands` (default 4). Zooming preserves that width. A missing response breaks
the strip. With a fixed width, an observation outside the available bands
raises an error. Set `saturate=True` to mark it with a chevron and inspect its
full deviation in `stat_result()`.

<a id="partial-dependence"></a>
### Comparing individual responses with a population curve

Suppose two individuals have predictions at three temperatures. Each row
of the individual conditional expectation (ICE) matrix follows one person
across the grid. The column means are 2, 3 and 4. A separate study reports
a partial dependence curve of 10, 11 and 12. Supply it as `average` to
compare that population with these individuals:

```python
import lichtung_plot as lp

p = lp.partial_dependence(
    grid=[0, 1, 2], individual=[[1, 2, 3], [3, 4, 5]],
    individual_ids=["B", "A"], average=[10, 11, 12],
    rug_values=[0.2, 0.4, 0.5, 1.7], average_name="Study population",
).line_alpha(fixed=0.35)
r = p.centered(True).stat_result()
assert list(r.average) == [10, 11, 12]
assert list(r.display_average) == [0, 1, 2]
assert r.counts is None
```

All three curves now coincide: each increases by two units from its own
first prediction. Use `centered(False)` to see their levels. A `reference`
index starts at zero and refers to the original grid even after zooming.
For responses in °C, a change of 1 °C displays as 1.8 Δ°F when you set
`y_target_unit("Δ°F")` after centering.

Omit `average` to compute means from the supplied ICE rows. The result
reports `counts`, `weight_sums` and `members` for each column. With
`missing="omit_null"` those members can vary along the curve. A column
with zero mass leaves a gap. `rug_quantiles([0.1, 0.5, 0.9])` replaces
individual ticks with quantiles of the observed feature sample.

In Rust, use `Plot::partial_dependence(DependenceInput::individual(grid, ice, ids)?)`
with a two-dimensional `NdArray`, or pass `DependenceInput::average(grid, pdp)?`
for a population alone. In a Python table call, use `individual=lp.cols["cold",
"mild", "warm"]` in grid order and `individual_ids="id"`. Select fields from
other tables with `grid_data`, `average_data` and `rug_data`. Generate the
corresponding TOML with `lichtung-plot template partial_dependence --input-mode individual`.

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

<a id="covariance-ellipse"></a>
### Reading a covariance ellipse

`covariance_ellipse(x=[1, 2, 3], y=[2, 1, 3], n_std=2)` uses complete
pairs and the sample denominator n−1. Pass `group` to separate populations
and `weights` for reliability. In `render_with_results().results`, each
entry records one center, covariance and pair of semi-axes. A multiplier
of two describes scatter and makes no confidence claim about the mean.

For a known matrix, use `covariance_ellipse(center=[0, 0], covariance=[[4, 0], [0, 1]], n_std=2)`.
The radii are 4 and 2. A singular matrix can give a segment or point.

Both covariance and data ellipses are fitted in the original units. An affine
change of display units preserves the fit. To fit frequencies from periods,
convert the observations to frequencies first. A logarithmic axis changes how
the fitted contour is drawn.

<a id="data-ellipse"></a>
### Choosing the scale of a data ellipse

`data_ellipse(table, x="x", y="y", weights="w", method="t", level=.75)`
iteratively downweights distant points. The defaults are ν=5, tolerance
0.01 and 25 iterations. To tighten the fit, set `tolerance=1e-10` and
`max_iterations=500`. Choose `method="norm"` for the reliability-weighted
sample covariance. Both use the F quantile with degrees of freedom (2, n−1).
Zero-weight pairs count toward n but contribute no mass. Each group needs
four complete pairs and positive mass spanning two dimensions.

For a distance circle, use `method="euclid", radius=3` with an optional
`center=[0, 0]`. A measured radius defaults to the horizontal difference
unit; use `radius_unit="cm"` for an explicit unit compatible with both axes.
A wide panel may stretch the drawing. The data distance stays fixed.

<a id="supplied-geometry"></a>
### Drawing supplied geometry

[简体中文](../zh-CN/index.html#supplied-geometry)

Suppose a survey records two tracks with a gap between them. Start a separate
`Path2D` for each track. The final point of the first track and the first
point of the second then remain unconnected. Add survey stations as a second
layer so they can be edited independently.

```python
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, Geometry2D, Path2D

west = Path2D([(0., 1.), (1., 2.)])
east = Path2D([(3., 1.), (5., 2.)])
p = lp.geometry(Geometry2D.paths([west, east]))
p.add(Geometry2D.points([0., 5.], [1., 2.]))
tracks = p.element_ref(parent=p.element_ref(0), role=ElementRole.PATH)
original = p.read_element(tracks).values(DataRole.GEOMETRY).value
assert isinstance(original, Geometry2D)
assert original.get_paths() == [west, east]
p.edit_elements(tracks.row_slot(1), line_width=2.0)
p.render()
```

In Rust, `Plot::geometry(shapes)?` returns a `Plot<kind::Drawing>` with
two visible axes. The first layer is `LayerSlot::Added(0)`; the drawing has
no primary observations. Use `add` for another shape or `overlay` for the
layers of a complete drawing.

```rust
use lichtung_plot::{elements::Geometry2D, NumericValues, Plot, Result};

fn survey() -> Result<()> {
    let shapes = Geometry2D::segments(
        NumericValues::new("east_start", [0., 3.]),
        NumericValues::new("north_start", [1., 1.]),
        NumericValues::new("east_end", [1., 5.]),
        NumericValues::new("north_end", [2., 2.]),
    )?;
    Plot::geometry(shapes)?.render()?;
    Ok(())
}
```

- `points(x, y)` takes pairs, `segments(x0, y0, x1, y1)` takes two endpoints
  and `rects(x0, x1, y0, y1)` takes absolute edges. Keep each column in its
  own unit. An x distance and a y time can use different display units.
  In Python, `Geometry2D.points("east", "north", data=table)` selects columns.
  In the ndarray and Polars crates use `Geometry::points_from_data` with
  column indices and column names respectively.
- `paths` keeps each move, curve, directed arc and close command. Open tracks
  start with a stroke; closed paths start with a fill. `polygons(mp)` draws
  the faces of a `MultiPolygon` separately in input order. Give each
  `Polygon` its exterior and holes. The collection's fill rule applies to
  each face. Use `Geometry2D.multi_polygon(mp)` for one compound region.
- `lp.Layer.geometry(shapes, source_rows=[91, 12])` assigns explicit IDs
  to two records. `row_id(12)` addresses the second record even when the
  first is hidden. A hole or an extra curve command never consumes a row.
  Use `DataClip.path` with a single region; columns and multiple independent
  paths cannot be converted to one clip.

For CSV input, run `lichtung-plot template geometry --input-mode rects -o boxes.toml`.
Set `path = "data.csv"` under `[bindings.data]` and supply columns
`x0,x1,y0,y1`. Run `lichtung-plot check boxes.toml` followed by
`lichtung-plot run boxes.toml --action image -o boxes.svg`. The `points`
and `segments` templates also select columns. `paths` and `polygons`
provide editable inline coordinates.
