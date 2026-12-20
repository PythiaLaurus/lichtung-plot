<a id="ndarray"></a>
## ndarray: plot array views directly

[简体中文](../zh-CN/index.html#ndarray)

![A labeled response grid from alternate source columns](gallery/ndarray/strided_heatmap.svg)

`lichtung-plot-ndarray` plots `ndarray` views without first copying them into
a contiguous array. All 25 families offer `new(...)` for direct views and
`from_data(view, ...)` for source-column bindings. The adapter re-exports the
native `Plot`, `Canvas`, policies, `kind`, `stats`, `Error` and `Result`,
and the core renderer does not depend on ndarray.

### Plot a strided matrix with missing values

This synthetic assay interleaves a quality-control column after each response.
A strided view selects the responses; an independently laid-out Boolean grid
marks one missing measurement and a second grid highlights two late responses.
In the validity grid, `true` means present; in the highlight grid, `true`
adds a border. Cell IDs stay exact and unique instead of repeating a source-row
ID across columns:

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-values}}
```

Grid ID and highlight bindings also accept ordered source-column index
collections, provided their selected row and column shape matches the grid.
Cell `(r, c)` maps to x position `c` and y position `r` in logical row-major
order, with row zero at the top. Axis identities stay separate from display
labels: successive x, y and row-label calls preserve each other, while
`.labels(...)` replaces the complete policy.

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-plot}}
```

### Choose an input operation

| Input operation | Meaning |
| --- | --- |
| `Scatter::new(x.view(), y.view())` | Direct one-dimensional variables; numeric primitives and their `Option` forms normalize to `f64`. |
| `Scatter::from_data(table.view(), 0, 2)` | Rows are observations; `usize` selectors address logical columns. Mix selectors and direct views in one call. |
| `Line::from_data(table.view(), 0, [2, 1])` | One actual x and ordered many y; preserve irregular coordinates instead of substituting row positions. Direct y may be a 2D view. |
| `Line::indexed(view2)` and equivalent Scatter methods | Explicit zero-based row-position x. Source-bound variants select indices or `..`. |
| `Boxplot::columns(view2)` and equivalent Violin/Raincloud methods | Column identity is the category and cells are samples. Ordinary category/many-y constructors use positioned series instead. |
| `Heatmap::new(view2)` or `records(x, y, fill)` | Explicit rectangle or categorical cell records; no implicit binning. |
| `Matrix::new(view2)` | Columns are scatter-matrix variables, not heatmap cells; `column_labels` changes display metadata. |

Empty, duplicate and out-of-range selections fail at binding. `..` means all
columns; numeric discovery uses explicit names such as
`indexed_numeric_from_data`. An array has one element type, so a numeric column
does not become categorical hue automatically. Bind a separate string view for
`.hue(...)`, `.group(...)`, `.series(...)` or facets. Strings keep their raw
keys, and Boolean values are not treated as numeric 0/1.

Validity pairs must have the same shape in every dimension, though their strides
may differ. `false` validity and `Option::None` keep null slots; a present NaN
or infinity is not turned into null. Transposes, reversals, Fortran storage and
caller-created broadcasts follow logical order. The adapter adds no sorting,
filtering, imputation, numeric-to-string conversion or inter-channel broadcast;
scientific validation stays native.

### Wide selections and source ownership

After wide expansion, ordinary categorical, facet and observation-alpha
bindings repeat by source row. Methods ending in `_cells` bind expanded slots
explicitly, while `hue_columns`, `group_columns`, `series_columns` and
generated-column facet methods select the generated dimension. Scope is never
guessed from matching lengths. Many-y Line bounds require matching
collections or matrices; one bound pair is not reused.

Each binding snapshots only its inputs. `from_data` keeps a read-only source
borrow for later selectors, while direct views are copied and then released.
Call `.into()` to convert a bound adapter into `Plot<kind::Family>` and release
source lookup before Canvas insertion or source mutation. Frozen `Output`
never reopens the source. Binding errors use `AdapterError`; terminal methods
return native errors, which convert into `AdapterError` for combined `?`
workflows.

### Units on array views

Use `binding::with_unit` to declare a unit on a view, for example
`Histogram::new(with_unit(periods.view(), "s")?)?`. Supplied bin edges,
heights and independent curve columns can be wrapped individually as well. See
[distributions after unit conversion](#distribution-units) for choosing target
units and reading bin widths, densities and converted geometry.

### Supplied distributions and summaries

Histogram `geometry(lower, upper, height, stat)` accepts supplied bins alone.
Use `geometry_from_data(source, lower, upper, height, stat)` for source columns.
Add optional `kde(x, density)` and `rug(x, baseline, top)` from direct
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
domains; summary order controls groups, while point alpha follows original point
rows.

Sample Histogram `composite_precomputed_kde(x, y)` snapshots direct columns;
`composite_precomputed_kde_from_data(source, x, y)` snapshots an independent
table. Neither changes samples, bins, statistic or the main source; select
`Density` explicitly.

### Alpha, significance and adapter layers

`estimate_status_boolean` and `estimate_status_categorical` explicitly choose
availability. Alpha accepts finite non-null numeric coefficients in [0, 1],
explicit `Single` values, fixed coefficients (`0.5_f64`, distinct from the
selector `0usize`), native mappings and keyed or binned units. Numeric and
category `_map` callbacks receive native values prepared by the adapter; row
mappings materialize once before expansion and preserve their declaration.
Generated-column alpha keys are zero-based source indices (or local ordinals for
a direct matrix), not display labels. Independent `_from_data` selector and
result sources are resolved at the call and never joined to the main plot.

`significance_pairwise` and `significance_attached` bind supplied p-values or
typed marks. Category/series target pairs may contain nested
`(values, present)` inputs. Facet and grid forms preserve exact ownership, and
native target or mark scalars broadcast explicitly; other inputs agree on
result count independently of observation count. Reusable root functions return
native annotation collections. No tests or p-value adjustments are computed.
Independent `PointLayerAdapter` and `BarPointLayerAdapter` bind only their own
source and record count. They add `.facet(cell)` or `.target(target)` for a
whole-layer destination, `.split(field)` or `.split_grid(row, column)` for
per-point original keys from that layer's own source or direct values, and
`get_target()` / `get_split()` readback. Hand-authored vector and raster
declarations use `elements::LayerAdapter` and
`elements::pixel_data_components` (`[height, width]` row-major grids), while
`PlotAdapter` binds channel inputs through `point_size`, `line_width`,
`point_color_numeric`, `point_color_categorical` and
`point_color_components`.

### Facets, marginals, matrices and insets

Pass bound adapters directly to `Plot::facet_series(panels, layout)`. For mixed
families, use `[(&str, &dyn layout::FacetPlotSource); 2]` for two stations, for
example. The resulting `Faceted` owns the selected values in logical view order
even after the arrays go out of scope.

`Marginal::new(x, y)` and `Marginal::from_data(source, x, y)` accept
`.joint(draw)?`, `.top(draw)?` and `.right(draw)?` with an adapter or core
`PanelDraw`, a bare function, or a native `Plot` by value or reference. Joint
receives X and Y; Top and Right receive paired x and y as `Value`, and Right is
mounted on physical `(statistic, value)` axes. Projected draws rerun on
`source_rows`, `hue` and `group` edits while an existing `Plot` keeps its own
rows. `panel_draw(region)` reads the effective declaration, and
`get_panel(&PanelPath::root().marginal(MarginalRegion::Right))?` snapshots the
mounted child.

`Matrix` and `MappedMatrix` adapters bind scientific regions too:
`diagonal(mark)?`, `off_diagonal(mark)?`, `lower(mark)?`, `upper(mark)?`
and `pair_mark(x, y, mark)?` use original typed `RawKey` values, while
`MappedMatrix` adds fallible `corner(bool)?`, `clear_pair_mark(x, y)?`,
`panel_draw(&path)` and `get_panel(&path)`. A mark accepts this adapter's
`MatrixMark` (`Blank`, `Pair` or `Draw`), a `PanelDraw`, a bare function, a
native or adapter plot, or a core `MatrixMark`. Adapter `PanelDraw` fields such
as `.numeric(alias, column)` bind once to the Matrix observation domain; only
the parent supplies observation IDs. Projected children regenerate on
`source_rows`, `hue` and `group` edits, independent plots keep their own rows,
and Full capture retains rules, attached fields and original selectors. A
function mark fails capture at its rule path.

`PlotAdapter::inset` and `PlotAdapter::inset_with(child, rect, InsetOptions)`
snapshot owned or borrowed exact-family children while keeping the parent's
family, lookup context and binding metadata. Core `InsetOptions` is
re-exported at the adapter root, and `coordinates::AxisWindow2D` supplies typed
source windows.

### Reading typed SI values

Enable the `uom` feature on `lichtung-plot-ndarray` and add `uom` 0.38.0.
`binding::uom_values` snapshots any of its 117 named SI quantities as stored,
including nullable `f32` and `f64` values. For example, `uom` stores
information in bytes; convert the snapshot or set a plot target to display bits.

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
The example needs no output argument; one optional directory redirects the SVGs
and is created if needed. Both SVG publications reuse the same frozen native
`Output`.

[Selectable-text SVG](gallery/ndarray/strided_heatmap_text.svg) ·
[Complete source](examples/lichtung-plot-ndarray/strided_heatmap.rs) ·
[Plotting API](https://docs.rs/lichtung-plot-ndarray/latest/lichtung_plot_ndarray/index.html) ·
[Back to data and tables](#data)
