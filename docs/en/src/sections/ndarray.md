<a id="ndarray"></a>
## ndarray: plot array views directly

[简体中文](../zh-CN/index.html#ndarray)

![A labeled response grid from alternate source columns](gallery/ndarray/strided_heatmap.svg)

`lichtung-plot-ndarray` plots `ndarray` views without first copying them into a
contiguous array. Use it when your data already live in Rust arrays and you want
to select strided, reversed or transposed views directly. The adapter covers
all 54 plot families. For example, use `Scatter::new(x, y)` for two views or
`Scatter::from_data(view, 0, 1)` for two columns of a matrix. Other constructors
name the input explicitly, such as `Waffle::counts` and `Waffle::mass`.
The adapter re-exports the native `Plot`, `Canvas`, policies,
`kind`, `stats`, `Error` and `Result`; the core renderer does not depend on
ndarray.

For print, set `Theme::nature().for_reading(theme::ReadingContext::Paper)?`
and choose dimensions with `size_with_unit`. On the `Output` returned by
`render()?`, call `publication_report(output::PublicationSpec::nature(1)?)?`
to [check the figure](#output) at a single-column width of 89 mm.

### Plot a strided matrix with missing values

This synthetic assay stores a quality-control column after each response column.
A strided view selects only the response columns, without making a contiguous
copy. Colors show log2 fold change from a diverging scale centered at zero. One
measurement is missing, and two late responses are outlined as manually selected
highlights, not as statistical calls.

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-values}}
```

The `present` grid uses `true` for a present measurement, leaving one Cell
cycle response at 2 h missing. The separate `highlights` grid marks cells with
an added border; `true` in the highlight grid does not affect validity. Each
cell also receives an exact, unique ID from 101 to 116, so a source row's ID is
not reused across columns. For grid IDs or highlights, you can also pass an
ordered collection of source-column indices whose selected row and column shape
matches the grid.

Cell `(r, c)` maps to x position `c` and y position `r` in logical
row-major order, with row zero at the top. Axis keys stay separate from
display labels: successive `x_labels`, `y_labels` and `row_labels` calls keep
one another, while `.labels(...)` replaces the complete label policy.

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-plot}}
```

### Choose an input operation

| Input operation | When to use it |
| --- | --- |
| `Scatter::new(x.view(), y.view())` | Direct one-dimensional variables; numeric primitives and their `Option` forms convert to `f64`. |
| `Scatter::from_data(table.view(), 0, 2)` | Rows are observations; `usize` selectors index logical columns. One call may mix selectors and direct views. |
| `Line::from_data(table.view(), 0, [2, 1])` | One real x column and ordered many-y columns; keep irregular x coordinates instead of substituting row positions. Direct many-y input may be a 2D view. |
| `LinePath::columns(x, y)` / `Scatter::cells(x, y)` | Pair coordinates by column for paths or by cell for points. Add `_from_data` to select columns from a table. |
| `Histogram::sample_sets(s)` / `Boxplot::sample_sets(s)` / `Violin::sample_sets(s)` | Each `(key, values)` vector keeps its own length. Use `sample_sets_from_data` for a separate source per key. |
| `LinePath::series(paths)` / `LinePath::series_from_data([("A", a.view(), 0, 1)])` | Each keyed path keeps its own coordinates and row order. |
| `Line::function((0., 2.), f)` / `Line::function_nodes_from_data(a.view(), 0, f)` / `LinePath::function((0., TAU), g)` | Evaluate univariate or 2D parametric curves on intervals or ndarray evaluation nodes with `.sampling(...)` and `.sample_result()`. Only `LinePath` accepts `.periodic(...)`. |
| `Line::indexed(v.view())` with a vector, or `Line::indexed_from_data(a.view(), 1)` | Pair each sample with its row position. Selecting `[1]` keeps the column identity as group and hue. |
| `Line::indexed(view2)` and equivalent Scatter methods | Use zero-based row positions as x; source-bound forms select indices or `..`. |
| `Stairs::new(edges.view(), values.view())` / `Stairs::indexed(values.view())` | Bind `n + 1` monotonic edges and `n` heights (or explicit `0..=n` indexed edges); `from_data` / `indexed_from_data` retain a source table for `.baseline(...)`. |
| `Area::new(x, v)` / `Ribbon::new(x, lo, hi)` / `FillBetween::new(x, a, b)` | Bind sibling filled-region families directly or via `from_data`, forwarding `.baseline(...)`, `.where_true(...)`, `.condition(...)`, `.interpolate(...)`, and `.orientation(...)` (with `get_*`/`clear_*` readback). |
| `Rugplot::new(values.view())` / `Rugplot::from_data(view, 0usize)` | Bind one observation per marginal tick (`side`, `length`, `baseline` with readback); supports numeric, temporal, and categorical axes. |
| `Eventplot::new(times.view())` / `Eventplot::from_data(view, 0usize)?.lane(1usize)?` / `Eventplot::sets(sets)?.line_offsets(o.view())?.line_lengths(l.view())?` | Bind flat single- or multi-lane event times or ragged keyed sets (preserving empty lanes and original keys), with independent per-lane `line_offsets`/`line_lengths`, `orientation`, and style `length`. |
| `Dotplot::new(values.view())` / `Dotplot::bins(c.view(), n.view())` / `Dotplot::bin_edges(e.view(), n.view())` / `Dotplot::quantile_dots(p.view(), q.view())` | Bind sample dotplots (`dotdensity`/`histodot`, `bin_scope`, `.quantiles(k)?`), supplied integer-count bins, or supplied equal-probability quantile dots with `stack`/`weave`/`swarm`, `stack_direction`, `dot_size`, `stack_ratio`, and `orientation`. |
| `Timeline::new(s.view(), e.view())` / `Timeline::durations_from_data(a.view(), 0, 1)?.lane_extent(2, 3)?` | Bind horizontal interval spans from `start`+`end` or `start`+`duration`, with optional categorical `.lane(...)` / `.overlap(...)` or mutually exclusive paired `.lane_extent(lo, ht)?`. |
| `Euler::indicators(["A", "B"], flags.view())?.boundaries(g)?` | Use the same indicator, `counts` or `mass` inputs as UpSet. Supply keyed `Geometry2D` to measure known boundaries, or call `.mode(EulerMode::Venn)` for a schematic. Read actual areas and diagnostics with `.stat_result()?`. |
| `Upset::indicators(keys, flags.view())` / `Upset::indicators_from_data(view, [0, 1])` / `Upset::counts(...)` / `Upset::mass(...)` | Nullable Boolean indicators support `.missing(...)`, `.weights(...)` and `.attribute_panel(...)` projected from individual rows. Supplied `counts` or `mass` accept only an independent `Plot` as an attribute panel and reject observation weights. Use `.intersection_mode(...)`, `.sort_by(...)`, `.min_intersection(...)` and `.max_intersections(...)` to control the display. |
| `Ohlc::new(t.view(), o.view(), h.view(), l.view(), c.view())` / `Ohlc::from_data(a.view(), 0, 1, 2, 3, 4)?.style(OhlcStyle::Ticks).bar_width((WidthUnit::Data, 5))?` | Bind OHLC candlesticks or tick bars on continuous/temporal time with raw-unit price validation and scalar or column `bar_width` (`px`, `data`, `duration`). |
| `StageFunnel::new(stages.view(), values.view())` / `StageFunnel::from_data(a.view(), 0, 1)?.series(s.view())?.encoding(StageFunnelEncoding::Area)` | Bind ordered stage funnels using discrete raw keys on `stage` and optional `.series(...)`, forwarding `.encoding(...)`, `.connectors(...)`, `.show_values(...)`, `.percent_labels(...)`, `.value_format(...)`, `.percent_format(...)`, and `.stat_result()`. |
| `Boxplot::columns(view2)` and equivalent Violin/Raincloud methods | Column names are the categories and cells are samples; ordinary category/many-y constructors use positioned series instead. |
| `Bar::heights_from_data(view, 0usize, 1usize)?.baseline(2usize)?.bar_width((WidthUnit::Data, 3usize))?` | Bind signed height/span records, baselines and width/gap controls by logical column. Also `heights_from_data`, `spans_from_data`, error/offset variants, and `heights_matrix`/`estimates_matrix`. |
| `Heatmap::new(view2)` or `records(x, y, fill)` | Explicit rectangle or categorical cell records; no implicit binning. |
| `CalendarHeatmap::new(dates, values.view())` / `CalendarHeatmap::from_data(a.view(), dates, 0usize)` | Bind exact civil `DateValues` or `TimeValues` with numeric `values`, forwarding `.week_start(...)`, `.month_borders(...)`, `.aggregate(...)`, `.timezone(...)`, `.locale(...)`, and `.show_values(...)`. |
| `Matrix::new(view2)` | Columns are scatter-matrix variables, not heatmap cells; `column_labels` changes display metadata only. |

`Line::connection` and `LinePath::connection` forward the shared
`plots::ConnectionTemplate` used by the core, for example
`Line::from_data(a.view(), 0, 1)?.connection(ConnectionTemplate::smoothstep())?`
or an explicit `ConnectionTemplate::new([[0.25, 0.75]])?`. `Step::new` and
`Step::from_data` bind ordered observation step series with `.step_where(...)`
and `.get_step_where()` (`Pre`, `Post`, or `Mid`, default `Post`). The adapter does
not reorder, filter, or add rows; sorting and source-order contracts stay in
the native renderer.

Empty, duplicate and out-of-range selections fail at binding. `..` means all
columns; when a homogeneous source needs numeric discovery, use the named
methods such as `indexed_numeric_from_data`. An ndarray has one element type,
so a numeric column does not become a categorical hue automatically. Bind a
separate string view for `.hue(...)`, `.group(...)`, `.series(...)` or facets.
Strings keep their exact raw keys, and Boolean values are not treated as numeric
0/1.

Validity pairs must match the data shape in every dimension, though their
strides may differ. A `false` validity entry and `Option::None` both leave the
position missing; a present NaN or infinity is not turned into a missing value.
Transposes, reversals, Fortran-order storage and caller-created broadcasts follow
logical index order. The adapter adds no sorting, filtering, imputation,
numeric-to-string conversion or inter-channel broadcast; scientific validation
stays in the native renderer.

### Wide selections and source data

When a wide selection expands columns, ordinary categorical, facet and
observation-alpha bindings repeat by source row. Methods ending in `_cells` bind
the expanded cells explicitly, while `hue_columns`, `group_columns`,
`series_columns` and generated-column facet methods select the generated column
dimension. The adapter never guesses whether a vector applies to rows or columns
from matching lengths alone. Many-y `Line` bounds must be matching column
collections or matrices; one bound pair is not reused.

Each binding copies only the inputs it uses into its snapshot. With
`from_data`, later selectors can still look up columns in the borrowed,
read-only source; direct views are copied at binding and need not outlive the
call. Call `.into()` to convert to a `Plot<kind::Family>` that no longer borrows
the source; you can then mutate the source array or place the plot in a Canvas. A
frozen `Output` never reads the source again. Binding errors use
`AdapterError`; terminal methods return native errors, which convert into
`AdapterError` for a combined `?` workflow.

### Unevenly spaced groups

Use the measured dose to position each box. The dose and response columns
share the same observation rows.

```rust
use lichtung_plot_ndarray::Boxplot;

let boxes = Boxplot::from_data(a.view(), 0usize, 1usize)?
    .native_scale(true)
    .x_unit("mg")?;
```

### Units on array views

Use `binding::with_unit` to declare a unit on a direct view or a selected
column, for example `Histogram::new(with_unit(periods.view(), "s")?)?`. Supplied
bin edges, heights and independent curve columns can be wrapped individually as
well. See [distributions after unit conversion](#distribution-units) for choosing
target units and reading bin widths, densities and converted geometry.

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

Use `.grid(nodes.view())?` for direct evaluation points, or `.grid_from_data(g.view(), 0usize)?`
for a column in a separate table. The points stay fixed across sample panels.

For a row facet by site, `.grid_scope(DistributionScope::by([GroupDimension::FacetRow])?)`
shares coordinates within sites. `.normalization(DistributionNormalization::WithinPanel)`
keeps the denominator local to each panel.

Use `.weights(mass.view())?` to bind nonnegative probability masses aligned
with the samples, `.get_weights()` to inspect them, and `.clear_weights()`
to restore equal mass.

### Supplied distributions and summaries

For a sample histogram, pass `HistogramBins::width_function` or
`HistogramBins::edges_function` to `.bins(...)`. The `SampleView` preserves
the original slots and any row IDs and weights for each `bin_scope`.
`get_bins()` borrows the rule without running it.

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins with no
samples. Use `geometry_from_data(source, lower, upper, height, stat)` for source
columns. Add optional `kde(x, density)` and `rug(x, baseline, top)` from direct
variables, or `kde_from_data` and `rug_from_data` with their own source as the
first argument. Auxiliary inputs never fall back to the bins source.
`value_dimension` and `height_dimension` override inferred scientific dimension
names independently.

Raincloud `geometry` reads summary (`category`, `q1`, `median`, `q3`),
density (`category`, `y`, `width`) and points (`category`, `y`, `strip`)
components, followed by the category and value dimension names.
`geometry_with_hue` adds a hue column after each category role and a final hue
dimension. In the `_from_data` forms, pass the summary source first, followed by
up to two optional sources for density and points. Each component aligns on its
own; raw keys match across components, summary order controls drawn group order,
and point alpha follows the original point rows. Only the main source remains
available for later lookup.

Sample Histogram `composite_precomputed_kde(x, y)` snapshots direct
kernel-density columns; `composite_precomputed_kde_from_data(source, x, y)`
snapshots an independent source without retaining its borrow. Neither changes
the samples, bins, statistic or main source; select `Density` explicitly.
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

`estimate_status_boolean` and `estimate_status_categorical` explicitly declare
which estimates are available. Alpha accepts finite, non-null numeric
coefficients in [0, 1], explicit `Single` values, fixed coefficients
(`0.5_f64`, distinct from the selector `0usize`), native mappings and keyed or
binned units. Numeric and category `_map` callbacks receive native values
prepared by the adapter; row mappings run once before expansion and keep their
declaration. Generated-column alpha keys are zero-based source indices (or local
ordinals for a direct matrix), not display labels. Independent `_from_data`
selector and result sources are resolved at the call and never joined to the
main plot.

`elements::significance_pairwise` and `elements::significance_attached` (also the
`_in_facet` and `_in_grid` forms, each with a `_from_data` variant) bind
supplied p-values or typed marks. Category/series target pairs may contain
nested `(values, present)` inputs. Facet and grid forms keep each result
attached to its actual panel or cell; native target or mark scalars broadcast
explicitly, while other inputs agree on result count independently of
observation count. These helper functions return reusable native annotations.
No tests or p-value adjustments are computed.

Independent `PointLayerAdapter` and `BarPointLayerAdapter` bind only their own
source and record count. Use `.facet(cell)` or `.target(target)` to route a
whole layer, `.split(field)` or `.split_grid(row, column)` to give each point
original keys from that layer's own source or direct values, and `get_target()`
or `get_split()` to read the routing back. Hand-authored vector and raster
declarations use `elements::LayerAdapter` and `elements::pixel_data_components`
(`[height, width]` row-major grids), while `PlotAdapter` binds channel inputs
through `point_size`, `line_width`, `point_color_numeric`,
`point_color_categorical` and `point_color_components`.

For a custom statistic, select the input columns with
`LayerAdapter::from_data(a.view(), layer)?.x(0usize)?.y(1usize)?.stat(stat)?`.
The elements of `layer` select the output fields with `after_stat`. Use
`get_stat()` to inspect the declaration, `stat_result()` for a standalone
calculation, or `drawing.add(bound)?.render_with_results()` to read the
values used for the marks.

For coincident points, bind `.weights(2usize)?.stat(Stat::count_points())?`.
To keep the first record for each distinct combination of coordinates and
quality flag, use `.compare_key((qc.view(), present.view()))?.stat(Stat::unique_rows())?`.
The representative slots follow the logical row order. Numeric `.weights(...)`
remains case mass; for exact frequency counts use
`.frequency_weights(2usize)?`, which selects the integer column before any
floating-point conversion. Bind independent resampling keys with
`.sampling_units(3usize)?`; `get_weights()`, `get_weight_kind()` and
`get_sampling_units()` inspect the original binding. A custom `Stat::function`
receives exact frequencies through `group.integer(DataRole::Weights)` and keys
through `group.axis(DataRole::SamplingUnits)`.

`Stat::percentiles([0., 50., 100.])?` and `Stat::percentiles_count(5)?` use the same
binding: bind the observation column with `.y(1usize)`, optional numeric
mass with `.weights(2usize)` or exact counts with `.frequency_weights(2usize)`,
and optional `.hue(...)` / `.group(...)`; no `x` binding is required.
Select `PercentileField::Percentile` / `PercentileField::Y` with `after_stat`.
Percentiles reject `sampling_units` and `compare_key`.

### Facets, marginals, matrices and insets

Pass bound adapters directly to `Plot::facet_series(panels, layout)`. To mix
families, use `[(&str, &dyn layout::FacetPlotSource); 2]`, for example for two
stations. The resulting `Faceted` snapshots the selected values in logical view
order, so the source arrays may go out of scope.

`Marginal::new(x, y)` and `Marginal::from_data(source, x, y)` accept
`.joint(draw)?`, `.top(draw)?` and `.right(draw)?` with an adapter or core
`PanelDraw`, a plain function, or a native `Plot` by value or reference. Joint
receives X and Y; Top receives paired x as `Value`; Right receives paired y as
`Value` and is drawn with the statistic on physical X and the measurement on
physical Y. Changing `source_rows`, `hue` or `group` regenerates projected
drawings, while an existing `Plot` keeps its own rows. `panel_draw(region)`
reads the effective declaration, and
`get_panel(&PanelPath::root().marginal(MarginalRegion::Right))?` snapshots the
mounted child.

`Matrix` and `MappedMatrix` adapters can also bind scientific regions:
`diagonal(mark)?`, `off_diagonal(mark)?`, `lower(mark)?`, `upper(mark)?` and
`pair_mark(x, y, mark)?` use original typed `RawKey` values, while
`MappedMatrix` adds fallible `corner(bool)?`, `clear_pair_mark(x, y)?`,
`panel_draw(&path)` and `get_panel(&path)`. A mark accepts this adapter's
`MatrixMark` (`Blank`, `Pair` or `Draw`), a `PanelDraw`, a plain function, a
native or adapter plot, or a core `MatrixMark`. Adapter `PanelDraw` fields such
as `.numeric(alias, column)` bind once to the Matrix observation domain; only
the parent supplies observation IDs. `source_rows`, `hue` and `group` edits
regenerate projected children, while independent plots keep their separate
rows. Full capture records the rules, attached fields and original selectors; a
function mark fails capture at its rule path.

`PlotAdapter::inset` and `PlotAdapter::inset_with(child, rect, InsetOptions)`
snapshot exact-family children passed by value or reference while keeping the
parent's family, lookup context and binding metadata. Core `InsetOptions` is re-exported
at the adapter root, and `coordinates::AxisWindow2D` supplies typed source
windows.

### Reading typed SI values

Enable the `uom` feature on `lichtung-plot-ndarray` and use `uom` 0.38.0 in
your application. `binding::uom_values` snapshots any of uom's 117 named SI
quantities, including `f32`/`f64`, strided views and nullable entries, in its
stored unit. For example, uom stores information in bytes; convert the snapshot
or set a plot target to display bits.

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

Run `cargo run --locked --offline -p lichtung-plot-ndarray --example strided_heatmap`.
No output argument is required; one optional directory redirects both SVGs and is
created if needed. Both SVG files are written from the same frozen native
`Output`.

[Selectable-text SVG](gallery/ndarray/strided_heatmap_text.svg) ·
[Complete source](examples/lichtung-plot-ndarray/strided_heatmap.rs) ·
[Plotting API](https://docs.rs/lichtung-plot-ndarray/latest/lichtung_plot_ndarray/index.html) ·
[Back to data and tables](#data)
