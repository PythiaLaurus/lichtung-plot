<a id="polars"></a>
## Polars: direct fields and column variables

[简体中文](../zh-CN/index.html#polars)

![Grouped synthetic observations converted from a nullable Polars frame](gallery/polars/grouped_observations.svg)

`lichtung-plot-polars` accepts a DataFrame with literal field names, or borrowed
Series/Column variables directly. `Scatter::from_data(frame, "x", "y")` retains
that frame for later `.hue("condition")` lookup; `Scatter::new(&x, &y)` binds
variables without an implicit table. Both return an exact-family `PlotAdapter`.
All native renderer items are re-exported unchanged through the adapter. It depends
on polars-core 0.55.2; a matching facade reexports the same Polars types. The core
renderer does not depend on either framework.

This synthetic example appends two response chunks and leaves one response null.
Sample IDs identify original observations independently of their current slots:

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:chunked-values}}
```

Bindings preserve all input slots. Native scatter preparation decides which
observations are scientifically usable; the adapter does not filter or renumber
the source. Selected values are owned, but source-bound chaining keeps a frame
borrow. The example explicitly converts into native Plot to release that context,
drops the frame before publication and reuses the frozen Output for the second SVG:

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:observation-plot}}
```

| Input role / dtype | Meaning |
| --- | --- |
| Numeric coordinates, samples, estimates or bounds | Signed/unsigned 8/16/32/64/128-bit integers and Float16/32/64; normal f64 rounding without an exactness gate. |
| Categorical roles such as `.hue("condition")` | String/Categorical/Enum; decode exact string identities, not dictionary codes. Native order is first-observed, not Enum schema order. |
| Boolean heatmap highlights | Boolean true/false/null; no numeric/string coercion. |
| Untyped Null | The selected numeric/category/Boolean role produces an all-null snapshot of the same length; ambiguous trajectory x needs an explicit axis constructor. |
| `.source_rows("sample_id")` | Integer IDs checked exactly against usize, then native uniqueness; null, negative, out-of-range and noninteger IDs fail. |
| Heatmap/Matrix column selection | Ordered literal fields; `..` means all fields, not automatic numeric filtering. `Matrix::numeric_from_data` explicitly discovers supported numeric fields. |
| Temporal, Decimal, binary, nested, object and unknown dtypes | Unsupported implicit interpretation, including empty columns. Choose units or project explicitly upstream. |

All chunks and sliced validity offsets are honored. Repeated ScalarColumns use
their logical length, not the one-element backing Series; full materialization
may allocate and populate a Polars cache. Typed empty and all-null supported
columns remain empty/all-null. Present NaN, infinity and signed zero are not null.
Later source edits/rechunking cannot edit the returned snapshot.

Names and raw keys are not trimmed or humanized. Unobserved dictionary levels do
not become extra rows; use native `CategoryOrder::explicit` when you want an exact
order of rendered categories. Conversion never sorts, drops, fills, aggregates,
parses strings or executes LazyFrame/IO. Error sources retain Polars/native errors;
invalid ID diagnostics name logical slots, not guessed original IDs.

All 25 families support direct/source bindings, supplied intervals, distinct bar
sample/estimate modes and flat supplied geometry. Independent `PointLayerAdapter`
and `BarPointLayerAdapter` use their own sources and counts: a fitted line/band
never inherits observation-layer labels, hue or facets. They add `.facet(cell)` /
`.target(target)` whole-layer routing, `.split(field)` or `.split_grid(row, column)`
per-observation original keys from the point layer's own source or direct values,
and `get_target()` / `get_split()` readback, checking their own lengths and
preserving field and source identity.

Use `binding::with_unit` to declare a unit on a selected column, for example
`Histogram::from_data(&frame, with_unit("period", "s")?)?`. You can also wrap supplied bin edges,
heights and independent curve columns individually. See [distribution units](#distribution-units)
for target selection, bin widths and density readback.

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins alone.
Use `geometry_from_data(source, lower, upper, height, stat)` for source columns.
Add optional `kde(x, density)` and `rug(x, baseline, top)` with direct variables,
or `kde_from_data` and `rug_from_data` with their own source as the first argument.
Auxiliary sources never fall back to the bins source. `value_dimension` and
`height_dimension` override inferred scientific names independently.

Raincloud `geometry` binds summary (category/q1/median/q3), density
(category/y/width) and points (category/y/strip), then category/value dimensions;
`geometry_with_hue` adds hue after each category and a final hue dimension.
The corresponding Raincloud source forms prefix the summary source and two
optional auxiliary sources. Each domain aligns independently, and only the
main source remains for later lookup. Scientific dimensions and display titles
are distinct. Raw keys match across independent domains; summary order controls
groups while point alpha follows original point rows.

Sample Histogram `composite_precomputed_kde(x, y)` binds direct KDE columns;
`composite_precomputed_kde_from_data(frame, x, y)` uses an independent frame and
releases it after snapshotting. Samples, bins, stat and main lookup are unchanged;
select Density explicitly.

| Explicit operation | Meaning |
| --- | --- |
| `Line::from_data(&frame, "time", ["b", "a"])`; equivalent Scatter/sample-distribution forms | Preserve actual x/category and selected variable order; column identity supplies native group/hue or positioned series. Direct many-y accepts ordered borrowed Series/Column collections. |
| `Line::indexed_from_data(&frame, ["a", "b"])`; equivalent Scatter methods | Explicit row-position x. `indexed_numeric_from_data` discovers supported numeric columns in schema order. |
| `Boxplot::columns_from_data(&frame, ["a", "b"])`; equivalent Violin/Raincloud methods | Column identity is category, cells are samples. `numeric_columns_from_data` explicitly discovers numeric columns. |
| `Heatmap::from_data(&frame, ["a", "b"])?.row_labels("sample")?` | Rectangle with separate row display metadata; `records_from_data` instead binds categorical cell records. |
| `Matrix::from_data(&frame, ["b", "a"])?.column_labels(["B", "A"])?` | Ordered scatter-matrix variables with independent display labels, not heatmap inference. |

Empty/duplicate/missing selections fail; selecting all does not silently exclude
metadata. Numeric discovery excludes untyped Null columns, while an explicit
numeric selection resolves Null as numeric. Actual source names remain identities.
Direct collection entries use local ordinals with supplied names as display
metadata; duplicate display names retain native collision validation, not silent
merging or renaming.

Wide/grid expansion follows logical row-major order. Ordinary hue/group/series,
facets and observation-alpha bindings repeat source-row values. `_cells` methods
explicitly bind expanded slots, even when lengths coincide. Generated-column role
and facet methods select the column dimension without magic reserved field names.
Unique per-cell IDs are never made by repeating row IDs. Grid highlights/ID
rectangles must match both dimensions; `highlight_cells` and
`source_rows_cells` also accept explicit flattened vectors. True highlights add
borders independently of null validity. Many-y Line bounds require matching column
collections. Display label calls preserve one another; `.labels(...)` replaces the
complete native policy without resurrecting old aliases later.

Status methods explicitly map Boolean or categorical availability; missing estimates
never infer it. Alpha uses finite non-null numeric coefficients in [0,1], explicit Single values,
native numeric/category mappings and actual keyed/bin units, not arbitrary
observation reduction. `_map` callbacks receive native values prepared by the
adapter, materialize once and preserve their declaration when row-expanded.
Generated-column alpha uses raw source names as keys, or zero-based local ordinals
for direct column collections. Independent keyed/bin `_from_data` tables resolve
at the call, do not replace the main source and are not retained.

`significance_pairwise_from_data` / `significance_attached_from_data` bind an
independent result table. Targets are category bindings, category/series pairs or
typed native targets; marks are supplied p-values, native marks or explicitly
mapped categories. Native scalars explicitly broadcast; non-scalars agree on result
count, not observation count. Single/grid-facet variants preserve exact ownership.
Root preparation functions return reusable native annotations; ordinary
`.significance(...)` appends them unchanged. No hypothesis tests or p-value
adjustments are performed. Authored layers and multi-component pixel grids use
`elements::LayerAdapter` and `elements::pixel_data_components` (`[height, width]`
row-major grids); `PlotAdapter` binds DataFrame columns across `point_size`,
`line_width`, `point_color_numeric`, `point_color_categorical`, and
`point_color_components`.

`Plot::facet_series([("A", &a), ("B", &b)], layout)` snapshots two
same-family plots. Use `&dyn layout::FacetPlotSource` to mix families.
The resulting `Faceted` keeps the selected fields of each plot independently;
`replace_panel` accepts another bound adapter at the same key.

Polars `Marginal` values accept `.joint(draw)?`, `.top(draw)?` and
`.right(draw)?` with an adapter or core `PanelDraw`, a bare function, or a
native `Plot` by value or reference. Joint receives X and Y; Top and Right
receive paired x and y as `Value`, and Right is mounted on physical
`(statistic, value)` axes. Projected draws rerun on `source_rows`/`hue`/`group`
edits while an existing `Plot` keeps its own rows. `panel_draw(region)` reads
the declaration and `get_panel` snapshots the mounted child.

Polars `Matrix` and `MappedMatrix` adapters likewise support scientific regional
dispatch: `diagonal(mark)?`, `off_diagonal(mark)?`, `lower(mark)?`, `upper(mark)?`
and `pair_mark(x, y, mark)?` address original typed keys, and `MappedMatrix` adds
fallible `corner(bool)?`, `clear_pair_mark(x, y)?`, `panel_draw(&path)` and
`get_panel(&path)`. A mark accepts this adapter's `MatrixMark` (`Blank`, `Pair` or
`Draw`), a `PanelDraw`, bare function, native or adapter plot, or core `MatrixMark`.
Adapter `PanelDraw` fields such as `.numeric(alias, "field")` bind once on the Matrix
observation domain; only the parent supplies observation IDs. `source_rows`/`hue`/`group`
regenerate projected children while independent plots keep their rows; Full capture
retains rules, attached fields and selectors, and a function mark fails at its rule
path.

Native Canvas composition uses explicit standard conversion into an exact native
Plot. With one compatible resolved core, native types from this adapter and the
ndarray adapter are identical; neither adapter depends on the other. Binding
failures use `AdapterError`; output keeps native `Error`/`Result`, with lossless
conversion for a combined `?` workflow. No public conversion-function catalog or
adapter result alias is required. `PlotAdapter::inset` and
`PlotAdapter::inset_with(child, rect, InsetOptions)` snapshot owned or borrowed
exact-family children while retaining the parent's family, DataFrame lookup and
binding metadata; core `InsetOptions` is re-exported at the adapter root and
`coordinates::AxisWindow2D` supplies typed source windows.

Run `cargo run --locked --offline -p lichtung-plot-polars --example grouped_observations`.
No output argument is required; one optional directory redirects the SVGs and is
created if needed. The adapter requests no facade IO/lazy features, but upstream
polars-core still includes Tokio/async dependencies; it is not a runtime-free graph.
[Selectable-text SVG](gallery/polars/grouped_observations_text.svg) ·
[Complete source](examples/lichtung-plot-polars/grouped_observations.rs) ·
[Plotting API](https://docs.rs/lichtung-plot-polars/latest/lichtung_plot_polars/index.html) ·
[Back to native data](#data)
