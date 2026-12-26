<a id="polars"></a>
## Polars: plot columns and Series

[简体中文](../zh-CN/index.html#polars)

![Grouped synthetic observations converted from a nullable Polars frame](gallery/polars/grouped_observations.svg)

`lichtung-plot-polars` plots columns from an eager Polars `DataFrame`, or
borrowed `Series`/`Column` values directly. `Scatter::from_data(frame, "x", "y")`
retains the frame for later lookups such as `.hue("condition")`, while
`Scatter::new(&x, &y)` binds variables without an implicit table. Both return
an exact-family `PlotAdapter` and re-export the native renderer items. The
adapter uses `polars-core` 0.55.2; a matching `polars` facade shares the same
types. The core renderer does not depend on Polars.

For print, set `Theme::nature().for_reading(theme::ReadingContext::Paper)?`
and choose dimensions with `size_with_unit`. On the `Output` returned by
`render()?`, call `publication_report(output::PublicationSpec::nature(1)?)?`
to [check the figure](#output) at a single-column width of 89 mm.

### Plot nullable observations

This synthetic example appends two response chunks into a 12-row frame: six
Baseline samples and six Stimulated samples at concentrations from 0.2 to
3.2 µM. One Baseline response is missing. Sample IDs identify the original
observations independently of their current positions:

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:chunked-values}}
```

The scatter plot compares response by condition, with color showing the
condition. At every concentration the Stimulated response is higher than the
Baseline response; the missing Baseline reading leaves a gap rather than moving
the later points. Binding keeps every input row, and the native scatter
preparation decides which observations are drawable. The adapter does not filter
or renumber the source.

Binding copies the selected column values, while source-bound chaining keeps
borrowing the frame. The example converts to a `Plot<kind::Scatter>` with
`.into()` so it no longer borrows the frame, drops the frame before publication,
and writes both SVG files from the same frozen `Output`:

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:observation-plot}}
```

### Supported columns and values

| Channel or dtype | Behavior |
| --- | --- |
| Numeric coordinates, samples, estimates or bounds | Signed and unsigned 8/16/32/64/128-bit integers and Float16/32/64 convert to `f64` with ordinary rounding; no exactness gate is imposed. |
| Categorical roles such as `.hue("condition")` | String, Categorical or Enum columns use their exact string labels, not dictionary codes. Native order is first observed, not Enum schema order. |
| Boolean heatmap highlights | Boolean true, false or null; no numeric or string coercion. |
| Untyped Null | Selecting it as numeric, category or Boolean gives an all-null snapshot of the frame's length; an ambiguous trajectory x needs an explicit axis constructor. |
| `.source_rows("sample_id")` | Integer IDs are checked exactly against `usize`, then checked for uniqueness; null, negative, out-of-range or non-integer IDs fail. |
| Heatmap/Matrix column selection | Ordered literal fields; `..` means all fields, not automatic numeric filtering. `Matrix::numeric_from_data` explicitly discovers supported numeric fields. |
| Temporal, Decimal, binary, nested, object and unknown dtypes | Not interpreted implicitly, including empty columns. Convert them explicitly or supply units upstream. |

Conversion reads every chunk and honors validity offsets from sliced columns. A
repeated scalar column uses the logical row count, not the length of its
single-element backing Series; materializing a column may allocate memory and
fill Polars' cache. Supported empty and all-null columns remain empty or
all-null. Present NaN, infinity and signed zero are values, not null. Later
edits to or rechunking of the source cannot change a returned snapshot.

Names and raw keys are not trimmed or humanized. Unobserved dictionary levels do
not become extra rows; use `CategoryOrder::explicit` when you need an exact
order of rendered categories. Conversion never sorts, drops rows, fills,
aggregates, parses strings or runs a lazy query or input/output operation.
Errors keep their Polars or native source; invalid sample-ID diagnostics name
current row positions rather than guessing original IDs.

### Select columns and variables

| Explicit operation | Meaning |
| --- | --- |
| `Line::from_data(&frame, "time", ["b", "a"])`, with equivalent Scatter and sample-distribution forms | Keep the real x or category and the selected variable order; column labels supply the native group, hue or positioned series. Direct many-y calls accept ordered borrowed Series/Column collections. |
| `LinePath::columns(x, y)` / `Scatter::cells(x, y)` | Pair coordinates by column for paths or by cell for points. Add `_from_data` to select columns from a table. |
| `Histogram::sample_sets(s)` / `Boxplot::sample_sets(s)` / `Violin::sample_sets(s)` | Each `(key, values)` vector keeps its own length. Use `sample_sets_from_data` for a separate source per key. |
| `LinePath::series(paths)` / `LinePath::series_from_data([("A", &a, "time", "value")])` | Each keyed path keeps its own coordinates and row order. |
| `Line::function((0., 2.), f)` / `Line::function_nodes_from_data(&frame, "t", f)` / `LinePath::function((0., TAU), g)` | Evaluate univariate or 2D parametric curves on intervals or Polars Series/DataFrame evaluation nodes with `.sampling(...)` and `.sample_result()`. Only `LinePath` accepts `.periodic(...)`. |
| `Line::indexed(&series)` or `Line::indexed_from_data(&frame, "a")` | Use zero-based row positions for one response. Selecting `["a"]` keeps the column identity as group and hue. |
| `Line::indexed_from_data(&frame, ["a", "b"])`, with equivalent Scatter methods | Use row positions as x. `indexed_numeric_from_data` discovers supported numeric columns in schema order. |
| `Stairs::from_data(&frame, &edges, "h")?.baseline("b")?.fill(true)` / `Stairs::indexed_from_data(&frame, "h")` | Bind `n + 1` monotonic edges (or explicit `0..=n` indexed edges) and `n` DataFrame heights with optional shared `.baseline(...)`. |
| `Area::from_data(&frame, "x", "v")` / `Ribbon::from_data(&frame, "x", "lo", "hi")` / `FillBetween::from_data(&frame, "x", "a", "b")` | Bind sibling filled-region families from a DataFrame (or directly via `new`), forwarding `.baseline(...)`, `.where_true(...)`, `.condition(...)`, `.interpolate(...)`, and `.orientation(...)`. |
| `Rugplot::from_data(&frame, "value")?.side(AxisSide::Bottom)` | Bind one observation per marginal tick from a DataFrame column, supporting numeric, temporal, and categorical axes with `.side(...)`, `.length(...)`, and `.baseline(...)`. |
| `Eventplot::from_data(&frame, "time")?.lane("lane")?` / `Eventplot::sets(sets)?.line_offsets(&o)?.line_lengths(&l)?` | Bind flat or ragged keyed event lanes (preserving empty lanes and original keys), with independent per-lane `line_offsets`/`line_lengths`, `orientation`, and style `length`. |
| `Dotplot::from_data(&frame, "value")` / `Dotplot::bins_from_data(&frame, "c", "n")` / `Dotplot::bin_edges(&e, &n)` / `Dotplot::quantiles_from_data(&frame, "p", "q")` | Bind sample dotplots (`dotdensity`/`histodot`, `bin_scope`, `.quantiles(k)?`), supplied integer-count bins, or supplied equal-probability quantile dots with `stack`/`weave`/`swarm`, `stack_direction`, `dot_size`, `stack_ratio`, and `orientation`. |
| `Timeline::from_data(&frame, "s", "e")?.lane("lane")?` / `Timeline::durations_from_data(&frame, "s", "dt")?.lane_extent("lo", "ht")?` | Bind horizontal interval spans from `start`+`end` or `start`+`duration` DataFrame fields, with categorical `.lane(...)`/`.overlap(...)` or mutually exclusive paired `.lane_extent("lo", "ht")?`. |
| `Euler::indicators_from_data(&frame, ["A", "B"])?.weights("w")?` | Use the same indicator, `counts` or `mass` inputs as UpSet. Supply keyed `Geometry2D` to measure known boundaries, or call `.mode(EulerMode::Venn)` for a schematic. Read actual areas and diagnostics with `.stat_result()?`. |
| `Upset::indicators_from_data(&frame, ["A", "B"])?.weights("w")?.attribute_panel(...)` | Nullable Boolean columns in the DataFrame support observation weights and attribute panels projected from individual rows. Supplied `counts` or `mass` accept only an independent `Plot` as an attribute panel and reject observation weights. |
| `Ohlc::from_data(&frame, "t", "o", "h", "l", "c")?.style(OhlcStyle::Ticks).bar_width((WidthUnit::Duration, "w"))?` | Bind OHLC candlesticks or tick bars from DataFrame time and price fields with raw-unit price validation and scalar or column `bar_width` (`px`, `data`, `duration`). |
| `StageFunnel::from_data(&frame, "stage", "value")?.series("channel")?.encoding(StageFunnelEncoding::Area)` | Bind ordered stage funnels from DataFrame fields using discrete raw keys on `stage` and optional `.series(...)`, forwarding `.encoding(...)`, `.connectors(...)`, `.show_values(...)`, `.percent_labels(...)`, `.value_format(...)`, `.percent_format(...)`, and `.stat_result()`. |
| `Boxplot::columns_from_data(&frame, ["a", "b"])`, with equivalent Violin/Raincloud methods | Column label is the category and cells are samples. `numeric_columns_from_data` explicitly discovers numeric columns. |
| `Bar::heights_from_data(&frame, "x", "h")?.baseline("b")?.bar_width((WidthUnit::Data, "w"))?` | Bind signed heights/spans, baselines and width/gap controls by DataFrame field; `heights_matrix_from_data(&frame, "cat", ["u", "v"])` and `estimates_matrix_from_data` bind ordered matrix columns. |
| `Heatmap::from_data(&frame, ["a", "b"])?.row_labels("sample")?` | Rectangle with separate row display labels; `records_from_data` binds categorical cell records instead. |
| `CalendarHeatmap::from_data(&frame, "date", "value")?.week_start(WeekStart::Monday)` | Bind Polars `Date` or timezone-aware `Datetime` and numeric `value` columns into a Gregorian calendar heatmap, forwarding `.week_start(...)`, `.month_borders(...)`, `.aggregate(...)`, `.timezone(...)`, `.locale(...)`, and `.show_values(...)`. |
| `Matrix::from_data(&frame, ["b", "a"])?.column_labels(["B", "A"])?` | Ordered scatter-matrix variables with independent display labels, not heatmap inference. |

`Line::connection` and `LinePath::connection` forward the shared
`plots::ConnectionTemplate`; for example
`Line::from_data(&frame, "year", "rank")?.group("team")?.hue("team")?.connection(ConnectionTemplate::smoothstep())?`
connects adjacent observations after sorting each team's records by year.
For an explicit two-column template, use `ConnectionTemplate::new`.
`Step::new` and `Step::from_data` bind ordered observation step series with
`.step_where(...)` and `.get_step_where()` (`Pre`, `Post`, or `Mid`, default
`Post`). The adapter never reorders, drops or adds rows; sorting and source-order
rules remain native.

Empty, duplicate and missing selections fail at binding; selecting every column
with `..` does not silently exclude metadata. Numeric discovery skips untyped
Null columns, while an explicit numeric selection resolves them as all-null
values. Source field names stay the keys used to match data. Direct collection
entries are distinguished by local position, with supplied names as display labels;
duplicate display names still follow native collision validation rather than
being merged or renamed silently.

Wide and grid expansion follows logical row-major order. Ordinary hue, group,
series, facet and observation-alpha bindings repeat source-row values. Methods
ending in `_cells` explicitly bind the expanded cells even when lengths happen
to match. Generated-column role and facet methods select the column dimension
without a magic reserved field name. Unique per-cell IDs are never produced by
repeating row IDs. Grid highlight and ID inputs must match both dimensions;
for an already flattened grid, pass native `BooleanValues` or `SourceRows`
directly. A true highlight adds a border independently of null validity. Many-y
Line bounds require matching column collections. Setting x, y and row labels
independently keeps earlier settings, while `.labels(...)` replaces the full
native label policy without reviving old aliases.

### Unevenly spaced groups

Use the measured dose to position each box. The dose and response columns
share the same observation rows.

```rust
use lichtung_plot_polars::Boxplot;

let boxes = Boxplot::from_data(&df, "dose", "response")?
    .native_scale(true)
    .x_unit("mg")?;
```

### Units and supplied distributions

Use `binding::with_unit` to declare a unit on a selected column, for example
`Histogram::from_data(&frame, with_unit("period", "s")?)?`. Supplied bin edges,
heights and independent curve columns can be wrapped individually as well. See
[distributions after unit conversion](#distribution-units) for target units,
bin widths, densities and converted geometry.

Sample `Density` forwards `.kernel(Kernel)`, `.bandwidth(Bandwidth)` and
`.adjust(f64)`, with `get_kernel()`, `get_bandwidth()` and `get_adjust()`
readback. Built-in kernels are Gaussian, Epanechnikov, Triangular and Uniform;
bandwidth policies are Scott, Silverman and `Absolute(h)` in source units.

The same `.kernel(...)`, `.bandwidth(...)` and `.adjust(...)` methods
configure sample Violin and Raincloud, internal Histogram KDE and native
Matrix and Marginal densities. The bandwidth function sees each variable
in its original unit. Automatic grids keep nominal nodes when they leave at
least four intervals per fitted bandwidth; otherwise they add nodes near the
samples for each bandwidth, preserve exact endpoints, and skip a gap only when
the kernel has fallen to zero at both ends. If the grid cannot provide that
resolution within 2,048 nodes, or the support cannot be represented,
preparation fails.

Use `.kernel(Kernel::function(|u| Ok(1. - u.abs())).support((-1., 1.)))`
to supply a triangular shape. `get_kernel()` borrows the declaration.

Pass `.bandwidth(Bandwidth::function(|_| Ok(2.0)))` to supply a rule
in input units. The callback receives the same `SampleView` as in the core.

Set `.support(lo, hi)`, `.boundary(DensityBoundary::Reflect)`,
`.support_norm(SupportNorm::WithinSupport)` and `.cumulative(true)` on
the adapter. Use `get_support()`, `get_boundary()`, `get_support_norm()`
and `get_cumulative()` to inspect the configuration before fitting.

Use `.grid(&nodes)?` for direct evaluation points, or `.grid_from_data(&g, "position")?`
for a column in a separate table. The points stay fixed across sample panels.

For a row facet by site, `.grid_scope(DistributionScope::by(["site"])?)`
shares coordinates within sites. `.normalization(DistributionNormalization::WithinPanel)`
keeps the denominator local to each panel.

Use `.weights("mass")?` to bind nonnegative probability masses aligned
with the samples, `.get_weights()` to inspect them, and `.clear_weights()`
to restore equal mass.

For a sample histogram, pass `HistogramBins::width_function` or
`HistogramBins::edges_function` to `.bins(...)`. The `SampleView` preserves
the original slots and any row IDs and weights for each `bin_scope`.
`get_bins()` borrows the rule without running it.

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins;
`geometry_from_data(source, lower, upper, height, stat)` selects source
columns. Add optional `kde(x, density)` and `rug(x, baseline, top)` from direct
variables, or `kde_from_data` and `rug_from_data` with their own source as the
first argument. Auxiliary sources never fall back to the bins source.
`value_dimension` and `height_dimension` override inferred scientific dimension
names independently.

Raincloud `geometry` reads summary (`category`, `q1`, `median`, `q3`),
density (`category`, `y`, `width`) and points (`category`, `y`, `strip`)
columns, followed by category and value dimension names. `geometry_with_hue`
adds a hue column after each category role and a final hue dimension. In the
`_from_data` forms, pass the summary source first, then up to two optional
sources for density and points. Each component aligns on its own; raw keys match
across components, summary order controls drawn group order, and point alpha
follows the original point rows. Only the summary source remains available for
later lookups. Scientific dimension names and display titles are separate.

Sample Histogram `composite_precomputed_kde(x, y)` binds direct kernel-density
columns, while `composite_precomputed_kde_from_data(frame, x, y)` snapshots an
independent frame and releases it. Samples, bins, statistic and the main lookup
stay unchanged; select `Density` explicitly.
`Histogram::kde_overlay(KdeOverlay::MatchArea)` and
`Histogram::kde_overlay(KdeOverlay::ExpectedBinMass)` scale sample or supplied
KDE overlays to the displayed histogram units without re-estimating supplied
curves. `get_kde_overlay()` and `clear_kde_overlay()` inspect or restore the
legacy density composite behavior. Sample overlays without a composite fit the
internal KDE without a rug; supplied geometry keeps its own optional rug. A
result geometry carrying an overlay is display readback and is rejected as raw
density input; rebuild supplied geometry from its bins and `kde_raw` columns.
`Histogram::element(HistogramElement)` and `get_element()` switch between
`Bars` (default), `Step`, and `FrequencyPolygon` without changing statistics,
bin membership, or overlays.

### Alpha, significance and layered content

Status methods explicitly map Boolean or categorical availability; missing
estimates never infer it. Alpha accepts finite, non-null numeric coefficients in
[0, 1], explicit `Single` values, native numeric or category mappings and actual
keyed or bin units. `_map` callbacks receive native values prepared by the
adapter, run once, and keep their declaration when row-expanded. Generated-column
alpha uses raw source names as keys, or zero-based local ordinals for direct
column collections. Independent keyed or bin `_from_data` tables resolve at the
call, do not replace the main source, and nothing keeps borrowing the result
table.

`elements::significance_pairwise_from_data` and
`elements::significance_attached_from_data` bind an independent result table.
Targets are category bindings, category/series pairs or typed native targets;
marks are supplied p-values, native marks or explicitly mapped categories.
Native scalars broadcast explicitly; non-scalars agree on result count, not
observation count. Facet and grid-facet variants keep each result attached to
the corresponding panel or cell. Top-level helper functions return reusable
native annotations; `.significance(...)` appends them unchanged. No hypothesis tests
or p-value adjustments are performed. Authored layers and multi-component pixel
grids use `elements::LayerAdapter` and `elements::pixel_data_components`
(`[height, width]` row-major grids); `PlotAdapter` binds DataFrame columns
across `point_size`, `line_width`, `point_color_numeric`,
`point_color_categorical` and `point_color_components`.

Independent `PointLayerAdapter` and `BarPointLayerAdapter` use their own
sources and counts, so supplemental point layers never inherit the main
observation layer's labels, hue or facets. They provide `.facet(cell)` or
`.target(target)` for whole-layer routing, `.split(field)` or
`.split_grid(row, column)` for per-observation original keys from that layer's
own source or direct values, and `get_target()` / `get_split()` readback. The
adapter checks lengths against its own records and keeps the original field and
source binding.

For a custom statistic, select the input columns with
`LayerAdapter::from_data(&df, layer)?.x("day")?.y("reading")?.stat(stat)?`.
The elements of `layer` select the output fields with `after_stat`. Use
`get_stat()` to inspect the declaration, `stat_result()` for a standalone
calculation, or `drawing.add(bound)?.render_with_results()` to read the
values used for the marks.

For coincident points, bind `.weights("mass")?.stat(Stat::count_points())?`.
To keep the first record for each distinct combination of coordinates and
quality flag, use `.compare_key("qc")?.stat(Stat::unique_rows())?`.
The representative slots follow the logical row order. Numeric `.weights(...)`
remains case mass; for exact frequency counts use
`.frequency_weights("w")?`, which selects the integer column before any
floating-point conversion. Bind independent resampling keys with
`.sampling_units("unit")?`; `get_weights()`, `get_weight_kind()` and
`get_sampling_units()` inspect the original binding. A custom `Stat::function`
receives exact frequencies through `group.integer(DataRole::Weights)` and keys
through `group.axis(DataRole::SamplingUnits)`.

`Stat::percentiles([0., 50., 100.])?` and `Stat::percentiles_count(5)?` use the same
binding: bind the observation column with `.y("v")`, optional numeric mass
with `.weights("mass")` or exact counts with `.frequency_weights("n")`, and
optional `.hue("g")` / `.group(...)`; no `x` binding is required.
Select `PercentileField::Percentile` / `PercentileField::Y` with `after_stat`.
Percentiles reject `sampling_units` and `compare_key`.

### Facets, marginals and matrices

`Plot::facet_series([("A", &a), ("B", &b)], layout)` snapshots two same-family
plots. To mix families, use `&dyn layout::FacetPlotSource`. The resulting
`Faceted` keeps the selected fields of each plot independently;
`replace_panel` accepts another bound adapter at the same key.

Polars `Marginal` plots accept `.joint(draw)?`, `.top(draw)?` and
`.right(draw)?` with an adapter or core `PanelDraw`, a plain function, or a
native `Plot` by value or reference. Joint receives X and Y; Top receives paired
x as `Value`; Right receives paired y as `Value` and is drawn with the statistic
on physical X and the measurement on physical Y. Changing `source_rows`, `hue`
or `group` regenerates projected drawings, while an existing `Plot` keeps its
own rows. `panel_draw(region)` reads the declaration and `get_panel` snapshots
the mounted child.

Polars `Matrix` and `MappedMatrix` adapters support regional dispatch too:
`diagonal(mark)?`, `off_diagonal(mark)?`, `lower(mark)?`, `upper(mark)?` and
`pair_mark(x, y, mark)?` address original typed keys, and `MappedMatrix` adds
fallible `corner(bool)?`, `clear_pair_mark(x, y)?`, `panel_draw(&path)` and
`get_panel(&path)`. A mark accepts this adapter's `MatrixMark` (`Blank`,
`Pair` or `Draw`), a `PanelDraw`, a plain function, a native or adapter plot,
or a core `MatrixMark`. Adapter `PanelDraw` fields such as
`.numeric(alias, "field")` bind once on the Matrix observation domain; only the
parent supplies observation IDs. `source_rows`, `hue` and `group` edits
regenerate projected children while independent plots keep their separate
rows; Full capture records rules, attached fields and selectors, and a function
mark fails at its rule path.

To compose with a native Canvas or other native plots, call `.into()` to obtain
the `Plot<kind::Family>` that no longer borrows the DataFrame. If this
adapter and the ndarray adapter resolve to the same compatible `lichtung-plot`
core, their re-exported native types are identical; neither adapter depends on
the other. Binding failures use `AdapterError`, while output keeps native
`Error` and `Result`, with conversion so one `?` workflow can handle both.
`PlotAdapter::inset` and `PlotAdapter::inset_with(child, rect, InsetOptions)`
snapshot exact-family children passed by value or reference while keeping the
parent's family, DataFrame lookup and binding metadata. Core `InsetOptions` is re-exported
at the adapter root, and `coordinates::AxisWindow2D` supplies typed source
windows.

Run `cargo run --locked --offline -p lichtung-plot-polars --example grouped_observations`.
No output argument is required; one optional directory redirects both SVGs and is
created if needed.

[Selectable-text SVG](gallery/polars/grouped_observations_text.svg) ·
[Complete source](examples/lichtung-plot-polars/grouped_observations.rs) ·
[Plotting API](https://docs.rs/lichtung-plot-polars/latest/lichtung_plot_polars/index.html) ·
[Back to data and tables](#data)
