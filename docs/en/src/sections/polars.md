<a id="polars"></a>
## Polars: plot columns and Series

[简体中文](../zh-CN/index.html#polars)

![Grouped synthetic observations converted from a nullable Polars frame](gallery/polars/grouped_observations.svg)

`lichtung-plot-polars` accepts a `DataFrame` with literal field names, or
borrowed `Series`/`Column` values directly. `Scatter::from_data(frame, "x", "y")`
retains the frame for later lookups such as `.hue("condition")`, while
`Scatter::new(&x, &y)` binds variables without an implicit table. Both return
an exact-family `PlotAdapter` and re-export the native renderer items. The
adapter uses `polars-core` 0.55.2; a matching `polars` facade shares the same
types. The core renderer does not depend on Polars.

### Plot nullable observations

This synthetic example appends two response chunks and leaves one response null.
Sample IDs identify the original observations independently of their current
positions:

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:chunked-values}}
```

Bindings preserve all input slots. Native scatter preparation decides which
observations are usable; the adapter does not filter or renumber the source.
The selected values are owned, but source-bound chaining keeps a frame borrow.
The example converts to a native `Plot` to release that context, drops the
frame before publication, and reuses the frozen `Output` for the second SVG:

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:observation-plot}}
```

### Supported columns and values

| Input role or dtype | Meaning |
| --- | --- |
| Numeric coordinates, samples, estimates or bounds | Signed and unsigned 8/16/32/64/128-bit integers and Float16/32/64; normal rounding to `f64`, with no exactness gate. |
| Categorical roles such as `.hue("condition")` | String, Categorical or Enum; decode exact string identities, not dictionary codes. Native order is first-observed, not Enum schema order. |
| Boolean heatmap highlights | Boolean true/false/null; no numeric or string coercion. |
| Untyped Null | The selected numeric, category or Boolean role produces an all-null snapshot of the same length; an ambiguous trajectory x needs an explicit axis constructor. |
| `.source_rows("sample_id")` | Integer IDs checked exactly against `usize`, then checked for native uniqueness; null, negative, out-of-range and non-integer IDs fail. |
| Heatmap/Matrix column selection | Ordered literal fields; `..` means all fields, not automatic numeric filtering. `Matrix::numeric_from_data` explicitly discovers supported numeric fields. |
| Temporal, Decimal, binary, nested, object and unknown dtypes | Unsupported implicit interpretation, including empty columns. Choose units or project explicitly upstream. |

All chunks and sliced validity offsets are honored. Repeated scalar columns use
their logical length, not the one-element backing Series; full materialization
may allocate and populate a Polars cache. Typed empty and all-null supported
columns remain empty or all-null. Present NaN, infinity and signed zero are not
null. Later source edits or rechunking cannot change the returned snapshot.

Names and raw keys are not trimmed or humanized. Unobserved dictionary levels do
not become extra rows; use `CategoryOrder::explicit` when you want an exact
order of rendered categories. Conversion never sorts, drops, fills, aggregates,
parses strings or runs a lazy query or input/output operation. Errors retain
Polars or native sources; invalid ID diagnostics name logical slots rather than
guessing original IDs.

### Select columns and variables

| Explicit operation | Meaning |
| --- | --- |
| `Line::from_data(&frame, "time", ["b", "a"])`, with equivalent Scatter and sample-distribution forms | Preserve the actual x or category and the selected variable order; column identity supplies the native group, hue or positioned series. A direct many-y call accepts ordered borrowed Series/Column collections. |
| `Line::indexed_from_data(&frame, ["a", "b"])`, with equivalent Scatter methods | Explicit row-position x. `indexed_numeric_from_data` discovers supported numeric columns in schema order. |
| `Boxplot::columns_from_data(&frame, ["a", "b"])`, with equivalent Violin/Raincloud methods | Column identity is the category and cells are samples. `numeric_columns_from_data` explicitly discovers numeric columns. |
| `Heatmap::from_data(&frame, ["a", "b"])?.row_labels("sample")?` | Rectangle with separate row display metadata; `records_from_data` binds categorical cell records instead. |
| `Matrix::from_data(&frame, ["b", "a"])?.column_labels(["B", "A"])?` | Ordered scatter-matrix variables with independent display labels, not heatmap inference. |

Empty, duplicate and missing selections fail at binding; selecting all columns
does not silently exclude metadata. Numeric discovery excludes untyped Null
columns, while an explicit numeric selection resolves Null as numeric. Actual
source names remain identities. Direct collection entries use local ordinals
with supplied names as display metadata; duplicate display names retain native
collision validation rather than merging or renaming silently.

Wide and grid expansion follows logical row-major order. Ordinary hue, group,
series, facet and observation-alpha bindings repeat source-row values. Methods
ending in `_cells` explicitly bind expanded slots even when lengths happen to
match. Generated-column role and facet methods select the column dimension
without reserved field names. Unique per-cell IDs are never made by repeating
row IDs. Grid highlight and ID rectangles must match both dimensions;
`highlight_cells` and `source_rows_cells` also accept explicit flattened
vectors. True highlights add borders independently of null validity. Many-y
Line bounds require matching column collections. Display-label calls preserve
one another, while `.labels(...)` replaces the complete native policy without
reviving old aliases.

### Units and supplied distributions

Use `binding::with_unit` to declare a unit on a selected column, for example
`Histogram::from_data(&frame, with_unit("period", "s")?)?`. Supplied bin edges,
heights and independent curve columns can be wrapped individually. See
[distributions after unit conversion](#distribution-units) for target units,
bin widths, densities and converted geometry.

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins alone.
Use `geometry_from_data(source, lower, upper, height, stat)` for source columns,
then optionally add `kde(x, density)` and `rug(x, baseline, top)` with direct
variables, or `kde_from_data` and `rug_from_data` with their own source as the
first argument. Auxiliary sources never fall back to the bins source.
`value_dimension` and `height_dimension` override inferred scientific names
independently.

Raincloud `geometry` binds summary (`category`, `q1`, `median`, `q3`),
density (`category`, `y`, `width`) and points (`category`, `y`, `strip`),
then category and value dimensions; `geometry_with_hue` adds hue after each
category and a final hue dimension. The source forms prefix the summary source
and two optional auxiliary sources. Each domain aligns independently, and only
the main source remains for later lookup. Raw keys match across independent
domains; summary order controls groups while point alpha follows original point
rows. Scientific dimensions and display titles are distinct.

Sample Histogram `composite_precomputed_kde(x, y)` binds direct kernel-density
columns; `composite_precomputed_kde_from_data(frame, x, y)` snapshots an
independent frame and releases it. Samples, bins, statistic and main lookup stay
unchanged; select `Density` explicitly.

### Alpha, significance and layered content

Status methods explicitly map Boolean or categorical availability; missing
estimates never infer it. Alpha accepts finite non-null numeric coefficients in
[0, 1], explicit `Single` values, native numeric or category mappings and
actual keyed or bin units. `_map` callbacks receive native values prepared by
the adapter, materialize once, and preserve their declaration when row-expanded.
Generated-column alpha uses raw source names as keys, or zero-based local
ordinals for direct column collections. Independent keyed or bin
`_from_data` tables resolve at the call, do not replace the main source and are
not retained.

`significance_pairwise_from_data` and `significance_attached_from_data` bind
an independent result table. Targets are category bindings, category/series
pairs or typed native targets; marks are supplied p-values, native marks or
explicitly mapped categories. Native scalars broadcast explicitly; non-scalars
agree on result count, not observation count. Single and grid-facet variants
preserve exact ownership. Root preparation functions return reusable native
annotations; `.significance(...)` appends them unchanged. No hypothesis tests
or p-value adjustments are performed. Authored layers and multi-component pixel
grids use `elements::LayerAdapter` and `elements::pixel_data_components`
(`[height, width]` row-major grids); `PlotAdapter` binds DataFrame columns
across `point_size`, `line_width`, `point_color_numeric`,
`point_color_categorical` and `point_color_components`.

Independent `PointLayerAdapter` and `BarPointLayerAdapter` use their own
sources and counts, so fitted lines and bands never inherit observation-layer
labels, hue or facets. They add `.facet(cell)` or `.target(target)` whole-layer
routing, `.split(field)` or `.split_grid(row, column)` per-observation
original keys from the point layer's own source or direct values, and
`get_target()` / `get_split()` readback, checking their own lengths and
preserving field and source identity.

### Facets, marginals and matrices

`Plot::facet_series([("A", &a), ("B", &b)], layout)` snapshots two
same-family plots. Use `&dyn layout::FacetPlotSource` to mix families. The
resulting `Faceted` keeps the selected fields of each plot independently;
`replace_panel` accepts another bound adapter at the same key.

Polars `Marginal` values accept `.joint(draw)?`, `.top(draw)?` and
`.right(draw)?` with an adapter or core `PanelDraw`, a bare function, or a
native `Plot` by value or reference. Joint receives X and Y; Top and Right
receive paired x and y as `Value`, and Right is mounted on physical
`(statistic, value)` axes. Projected draws rerun on `source_rows`, `hue` and
`group` edits while an existing `Plot` keeps its own rows.
`panel_draw(region)` reads the declaration and `get_panel` snapshots the
mounted child.

Polars `Matrix` and `MappedMatrix` adapters support regional dispatch too:
`diagonal(mark)?`, `off_diagonal(mark)?`, `lower(mark)?`, `upper(mark)?`
and `pair_mark(x, y, mark)?` address original typed keys, and `MappedMatrix`
adds fallible `corner(bool)?`, `clear_pair_mark(x, y)?`, `panel_draw(&path)`
and `get_panel(&path)`. A mark accepts this adapter's `MatrixMark` (`Blank`,
`Pair` or `Draw`), a `PanelDraw`, bare function, native or adapter plot, or
core `MatrixMark`. Adapter `PanelDraw` fields such as
`.numeric(alias, "field")` bind once on the Matrix observation domain; only
the parent supplies observation IDs. `source_rows`, `hue` and `group` edits
regenerate projected children while independent plots keep their rows; Full
capture retains rules, attached fields and selectors, and a function mark fails
at its rule path.

Native Canvas composition uses explicit conversion into an exact native
`Plot`. With one compatible resolved core, native types from this adapter and
the ndarray adapter are identical; neither adapter depends on the other.
Binding failures use `AdapterError`; output keeps native `Error` and
`Result`, with lossless conversion for a combined `?` workflow.
`PlotAdapter::inset` and `PlotAdapter::inset_with(child, rect, InsetOptions)`
snapshot owned or borrowed exact-family children while retaining the parent's
family, DataFrame lookup and binding metadata; core `InsetOptions` is
re-exported at the adapter root and `coordinates::AxisWindow2D` supplies typed
source windows.

Run `cargo run --locked --offline -p lichtung-plot-polars --example grouped_observations`.
No output argument is required; one optional directory redirects the SVGs and is
created if needed.

[Selectable-text SVG](gallery/polars/grouped_observations_text.svg) ·
[Complete source](examples/lichtung-plot-polars/grouped_observations.rs) ·
[Plotting API](https://docs.rs/lichtung-plot-polars/latest/lichtung_plot_polars/index.html) ·
[Back to data and tables](#data)
