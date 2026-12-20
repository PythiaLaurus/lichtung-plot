<a id="python"></a>
## Python: inputs, plots and reusable output

[简体中文](../zh-CN/index.html#python)

Start with a list of measurements, a NumPy array or a table. Choose a plot from
the [25 families](#families), add labels and export it. The same plot can serve
as a quick preview or a final figure. See [installation](#installation) for
CPython 3.10 or newer and optional data providers.

The examples in `bindings/python/REFERENCE.md` cover sorting out named panels,
axis formatting and legend placement. Your editor also shows the available
options for each exact plot class through the shipped type hints.

### Make a first figure

Save this as `trend.py`, run `python trend.py` in the environment where you
installed the package, then open `trend.svg` with a browser:

```python
from lichtung_plot import line

trend = line(x=[0, 5, 20], y=[1, 2, 3]).title("Response over time")
out = trend.svg("trend.svg")
out.pdf("trend.pdf")
```

In a uv project, run `uv run python trend.py`. The PDF reuses the frozen
`Output` returned by the SVG export, so statistics, layout and callbacks are not
repeated. See [output files](#output) for more formats, sizes and animation.

### Select data and variables

Accept native Python lists and tuples, NumPy arrays (including
`MaskedArray`), pandas and eager Polars DataFrames and Series. Pint, Astropy,
Pint-Pandas and PyArrow are described under [reading measurements from a
table](#data); each provider is optional. Polars works without PyArrow. In
constructors and source-plus-variable calls, `data` is the only positional
argument and scientific fields are keywords. Direct variables and source
selectors may be mixed.

Use `col[key]` for one variable and `cols[...]` for a nonempty ordered
collection, even when it has only one column. Bare lists and tuples always mean
data, not a selector collection. NumPy source integers are positions; pandas
keys are exact complete original labels, including legal non-string keys, so a
pandas integer key is not reinterpreted as a position. Signed-step slices select
logical column positions and reject out-of-range bounds rather than clipping
them. Display labels and aliases never replace lookup identity or scientific
membership.

Numeric inputs retain null slots; `bool` is not a numeric observation. A true
NumPy `MaskedArray` mask means missing. pandas object columns are admitted only
as string/null categories, not as a general object conversion route. Dates,
timezone-aware datetimes and durations bind as exact temporal coordinates; naive
datetimes, including NumPy `datetime64`, are rejected rather than assigned a
zone. Decimal and nested values need explicit projection upstream. Fields that
are not bound are not imported merely because a table contains them.

Each binding snapshots its bound slots. A retained main `data` supports
explicit fresh lookup for later edits such as `.hue("condition")`, but does not
refresh old coordinates. A direct Series is not an implicit parent table.
Independent `data=None` is direct-only and never falls back to the main source.

### Plot and Canvas objects

Plot and Canvas configuration methods mutate and return the same owner. Call
`.copy()` to make an independent configuration; it does not reload
observations. Inserting a Plot into a Canvas captures its current
configuration, callbacks and projection roots, so later edits to the external
Plot do not change the inserted panel.

Immutable configuration values such as `Theme`, `Text` and numeric policies
derive new values with keyword-only `.copy_with(...)`. Omitted fields stay
unchanged; `None` clears a field only where the API allows clearing. For
text-taking methods, omitted `style` and `layout` preserve existing
instructions, while explicit `None` clears the local instruction so the owner
or theme default applies again.

Each terminal call on a Plot or Canvas starts a fresh render and leaves the
configuration usable after success or failure. An `Output` shares one immutable
frozen scene: publishing it again does not repeat callbacks, statistics or
layout. Python callbacks run during preparation and rendering; frozen
publication never re-runs them. A Python exception raised during preparation is
propagated unchanged rather than replaced by a later native error.

### Labels, units and supplied results

Scatter and Line point layers accept `labels_at`. Pass strings for literal
labels, or `Text` values for formulas and rich text. On a Scatter,
`plot.labels_at(col["equation"], syntax="math")` parses a selected string
column as formulas; omit `syntax` to keep strings literal. A list such as
`[Text.math("x_1"), "control", None]` keeps a formula, a literal and an
unlabeled point, with one entry per original observation. Read
`plot.data(DataRole.LABELS).value` to inspect the captured values.

On a Line,
`line.point_layer(samples, x="t", y="v", labels_at=col["eq"], label_syntax="math", label_alpha=0.8)`
uses only the rows and fields of `samples`. `label_layout`, `label_color` and
`label_alpha` override label appearance independently of marker paint. Use
`labels=` alone for the original literal category binding. Read the first added
layer with `line.read_element(line.element_ref(0))`; its `values(DataRole.LABELS)`
returns the input and `get_point_labels()` returns explicit options. Full
recipes keep the label request and selector; supply replacement labels in the
same order as new coordinates and row IDs, including missing slots:

```python
from lichtung_plot import Text, scatter
from lichtung_plot.data import DataRole

plot = scatter(x=[0, 1], y=[2, 3]).source_rows([19, 904])
plot.labels_at([Text.math("x_1"), None])
recipe = plot.get_recipe()
rows = {"x": [1, 0], "y": [3, 2], "source_rows": [904, 19]}
updated = recipe.build({**rows, "labels_at": [None, Text.math("x_2")]})
trees = updated.data(DataRole.LABELS).value
again = recipe.build({**rows, "labels_at": trees})
```

Check `recipe.bindings()` for the binding names and `value_type` of each
requirement. A `category` binding takes original strings, parsed only under the
saved `syntax`. A selected table field expects replacement data with the same
field key. A `text_values` binding takes `TextValues` or a list or tuple
containing at least one `Text`; strings in that replacement become literal
`Text` (use `Text.from_markup` for explicit markup import). Direct Line point
layers bind `points_labels_at` alongside `points_x` and `points_y`.

Line `point_layer(data=None, *, x, y, ...)` binds independent points with
optional labels, `Color`, radius, opacity and complete-layer legend `Text`
instructions. Optional `None` means absent, except explicit legend style or
layout `None` clears that instruction; an instruction without a legend label is
incomplete. Bar and HorizontalBar instead require category/value, with optional
complete `Color`, positive radius and positioned series; they do not accept
point labels, legend layout or independent alpha parameters. A layer has its own
count and source. Numeric reference guides also accept independent optional
color, width and pattern overrides; off-window finite geometry is clipped without
changing the data window.

On a faceted host, `point_layer` accepts the same mutually exclusive routing
keywords as overlays: `facet=` selects one original panel or typed crossed
address (use `FacetKey.raw(...)` or `FacetCell.single(...)` for one tuple
key), `target="all"` broadcasts, and `target=path` or a non-empty path
sequence selects actual panels. `split="site"` binds each point from this
layer's own source column, `split=["A", "B", "A"]` supplies direct keys, and
`split_row=` together with `split_column=` uses the crossed form. Split never
reads the host plot's fields. `facet`/`target`, `split`, and the paired
`split_row`/`split_column` are mutually exclusive. Binding validates the route
before appending, so wrong keys, dimensions, lengths, nulls or empty
intersections leave the plot unchanged. Read the route with
`layer.get_point_target()` (`None`, `"all"`, a `FacetCell` or a tuple of
`PanelPath` values) and `layer.get_point_split()` (`FacetBinding.get_wrap()`
or `get_grid()`); `DataRole.SPLIT` and `FACET_COLUMN` expose the same
sources, and Full recipes rebind the point layer's own target and split fields.

Use `x_unit`, `y_unit` and target-unit methods to work with measured values;
[distributions after unit conversion](#distribution-units) shows units on
samples and bin edges and `stat_result()` readback. Existing `NumericValues`
can be passed as `samples`, `value` or numeric columns of supplied geometry,
and keep their units.

For supplied histograms use
`histogram(data, bin_lower=..., bin_upper=..., bin_height=..., bin_stat="density")`.
Optional kernel-density and rug columns take their own `kde_data` and
`rug_data` sources; without a source they take direct values.
`get_geometry()` reads original bin values, statistic, scientific dimension
names and any supplied auxiliary components.

Attached results belong to Bar, HorizontalBar and Coefficient. Pairwise results
belong to Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Violin
and Raincloud. Use `significance_attached` or `significance_pairwise` with an
optional `data` argument (positional or keyword): omit it to use the main
source, pass a table to use its columns, or pass explicit `None` to accept only
direct values. Targets are ordinary categorical variables, optional
category/series pairs, or explicit `target_value`/`left_value`/`right_value`
literals. Only explicit literal branches set scalar flags; an ordinary length-one
target is still a vector. `facet` selects a literal raw level or grid pair;
`split` binds a per-result facet variable; `split_row` and `split_column`
bind both grid dimensions. Only one scope form may be supplied.

Marks are numeric `marks` with mapping omitted, categorical `marks` with
explicit `mapping`, or a literal `mark` with both omitted. Literal marks are
p-values or `ns` through four stars. `mapping=None` is invalid; ordered duplicate
mapping pairs remain available for native consumed-key validation. Target and
facet values are raw levels, not semantic-field keys or display aliases. The
caller supplies tests and adjustments; the renderer computes neither.

`elements.SignificanceLayout` is an immutable local policy for supplied
pairwise comparisons. Construct it with keyword-only `placement` (`"inside"`
default or `"outside"`), `order` (`"anchor"` default or
`"span_ascending"`), `hide_ns=False`, and optional finite nonnegative
CSS-pixel `step_px`/`tick_height_px` (`None` inherits the panel theme).
`copy_with(...)` derives another value and the matching getters read declared
overrides without evaluating shelves. Pairwise families accept
`plot.significance_layout(layout)` and copy the value into their primary
layer; `None` clears the local policy and restores theme geometry and anchor
order. Other families reject this edit. `plot.get_significance_layout()`
reads the declaration or `None`, while a `Layer` snapshot read with
`read_element(...)` exposes both `get_significance_layout()` and
`get_significance()`. `"outside"` reserves a measured outer band beyond the
increasing value edge without expanding a fixed data window; `"inside"` keeps
automatic data-limit expansion. `order="span_ascending"` packs by actual
projected span before the fallback order, and `hide_ns=True` omits only supplied
results displaying as `ns` without removing their declaration, batch, slot or
facet identity. Caller-supplied values, series targets and source bindings stay
unchanged.

`Output.layout_report()` exposes each `LayoutNode.significance` as a tuple
of immutable `SignificanceComparison` records in original annotation order:
`source_index` is the original slot including hidden entries, `placement` is
`"inside"` or `"outside"`, `is_hidden` reports suppression, `level` is
the zero-based shelf nearest the data, and `line`/`tips` give the two
canonical top-down CSS-pixel endpoints or `None` when hidden. Full and Style
recipes retain `significance_layout`; applying a Style recipe replaces the
local presentation policy without replacing supplied results or bindings.

```python
from lichtung_plot.elements import SignificanceLayout

p.significance_pairwise(pairs, left="a", right="b", left_series="sa",
                        right_series="sb", marks="p_adj").significance_layout(
    SignificanceLayout(placement="outside", order="span_ascending",
                       hide_ns=True, step_px=14, tick_height_px=4)
)
p.significance_layout(None)  # restore theme geometry and anchor order
```

### Alpha, series keys and numeric policies

Alpha is a finite opacity coefficient in [0, 1]. Native list/tuple members and
foreign numeric variables use the same range, rejecting booleans and missing
values. Use `point_alpha(fixed=0.5)` for one fixed paint,
`point_alpha(values)` for observations, `single=` to broadcast one bound
value, and `point_alpha(None)` to reset. Line and fill scopes use their matching
setters. Use `Wide.cells(values)` for expanded cells, `Wide.columns()` for
generated category/series/facet identities, and `Alpha.keyed`/`columns`/`bins`
for independent alpha bindings. Supply exactly one of `linear`, `log10`,
`threshold`, `continuous` or `categories` for a mapping. Keys use raw
identities, not display aliases. Mappers run at binding time and are not stored
as persistent callbacks. Alpha never filters observations, changes values or
changes scientific membership. See the [alpha mapping example](#python-alpha).

Name a whole Scatter or ordinary Line with `series_key`. For example,
`model.series_key("Fit")` adds a legend entry alongside the model's mapped keys.
`model.get_series_key()` returns `Text("Fit")`, and a native `Text` keeps
its full tree. `False` hides the series entry; `None` restores the automatic
policy, and readback returns those values. `host.overlay(model)` inherits the
request; `host.overlay(model, key=None)` clears the name for that attachment
only. Use `key=False` to suppress the attached primary's automatic keys or
`key="Prediction"` to replace its discrete entries. The same rule applies to
`host.add(layer)` for a layer read from a plot. Independent point-layer entries
keep their own labels.

Complete `NumericFormat`, `NumericPrecision`, unit/locale/factor policies and
`TickGeneration` locators express display rules without turning coordinates
into formatted strings. `NumericFormat.from_specifier(...)` compiles a display
policy, not a data transform. Theme and Text follow [themes](#themes) and
[text and annotations](#text). Persistent callbacks attach to independent slots.
`numeric_format(format, target=...)` addresses x/y major and minor ticks,
secondary and floating axis ticks, Matrix variable ticks, color, size, width and
alpha guide labels, Heatmap values, Coefficient estimate labels and Waterfall
totals; specialized setters use the same slots. Tick generation callbacks attach
to x/y axes, and `TimeTicks` callbacks to temporal axes. Callback contexts and
nested views are valid only during that invocation. Copies retain unedited
callback identity; a new terminal call may invoke callbacks again, while frozen
`Output` publication does not.

### Arrange panels with Canvas

Create a grid with `Canvas.grid(rows, columns)` or a mosaic with
`Canvas.mosaic(...)`. Place items with
`page.panel(row, column, item, name=...)`, and reserve deliberate blank space
with `page.reserve(row, column, min_width=..., min_height=..., name=...)`.
Reservations take part in grid sizing; a named placement fills its whole
reserved footprint. Use `name_panel(row, column, name)` to name an existing
panel, `slots()` to inspect the grid, and `overwrite=True` to replace filled
content. Spans use `column_span=`/`row_span=` or the Rust-style span helpers
where available.

`Canvas.free()` creates a gridless canvas. Place items by a fractional
`(left, top, width, height)` tuple or `LayoutRect.fraction(...)`/
`LayoutRect.pixels(...)` with `rect=`, or by `at=`/`box=` using CSS
pixels, `PlacePoint`, `RectRef` or `BoxTarget`, or pass a complete
`Placement`. `rect`, `at`, `box` and a complete `Placement` are mutually
exclusive. `free_panels()` returns declared free items in current paint order;
`get_rect(path)`, `set_rect(path, rect)`, `move_free_panels(...)`,
`remove_free_panels(...)` and `replace_free_panel(path, item)` manage them
without reusing canonical paths. Failed moves, removals or replacements commit
nothing; replacing invalidates old element references while keeping the panel's
path, name and declaration. A delivered `Output` contains the frozen measured
rectangle through `layout_report().rect(RectRef.panel(path))`, not the authored
rectangle.

`Canvas.split(*, x_cuts=(), y_cuts=())` creates an ordinary Canvas grid with
explicit CSS-pixel or fractional cuts; invalid cuts fail rather than being
sorted or ignored. Full and Layout recipes reject split canvases, while Style
capture and `apply_style` preserve cuts. `canvas.subgrid(row, column, child, ...)`
places a nested Canvas; `canvas.panel` also accepts a child Canvas using the
same grid, span, named override and free-rect forms as a Plot. Address nested
panels with full prefixed `PanelPath` values, and bind a nested reserved or
vacant slot with `RectRef.slot(row, column, *, owner=...)`. Nested fixed images
and frozen content keep their own frames and do not expose internal axes as
layers of the enclosing Canvas.

Declare track sizing with `layout.TrackSize`: `natural()`, `fixed(px)`,
`weight(w)`, `minmax(min_px, max_px)` and
`aspect(opposite_index, width_per_height)`. Aspect tracks use only the single
opposite track (excluding gaps and gutters), require a finite positive ratio and
in-range opposite index, and do not grow with content. Use
`Canvas.align(axis, panels, box=..., edges=...)` to align sibling plot areas
or allocated panel boxes; `box="plot_area"` requires sibling Plots with one
direct scientific area, while `"allocated"` can align text, elements, axes,
images and nested canvases as whole panels. Invalid selectors, fewer than two
members, cross-level targets or non-Plot plot-area targets fail without changing
the canvas. Alignment changes geometry only; each member keeps its own domain,
ticks and labels. `range_group`/`scale_group` (with the explicit rules shown in
[facets and Canvas](#composition)) share scientific axes without changing
geometry; conflicting windows or tick policies fail before callbacks.

`plot.component(item, *, side=None, gap=None, facet=None, target=None)` attaches
local `Element`, `Text`, `TextPanel` rails, `GridLines`, borrowed `Axis`
and `Ticks`, authored legends, tables and fixed media. On a faceted Plot every
rail, borrowed axis, GridLines declaration or floating placement other than an
untargeted GridLines needs an explicit occupied-panel target; an untargeted
GridLines covers all occupied panels. `facet=` selects one literal original key
or typed crossed address, while `target=` accepts `"all"`, a `PanelPath`, a
path sequence or a reusable `PanelSelection`. Invalid targets leave existing
components unchanged. `get_components()` returns ordered `PlotComponent`
snapshots with `side`, `gap`, `get_target()` and the matching source getters;
reattaching a view preserves its side, gap, target, grid breaks and placement
unless overridden. Floating placements use
`plot.component(item, at=..., box=..., ...)` or
`plot.component(Placement(...))`; full recipes reject floating components.
Use `GridLines.major(axis)`/`GridLines.minor(axis)` and
`Axis.from_panel(path, axis)` to borrow tick positions, and
`Axis.from_panel(...)`/standalone `Axis` and `Ticks` in `compose` and
`Placement`; `GridLines` and floating axes in placement recipes remain
rejected.

`Element.group(children).layout(BadgeLayout())` or a custom
`layout.ComponentLayout` adds responsive layout to a standalone group or a
Plot component rail. A layout protocol receives `intrinsic(ctx)` and
`measure(ctx, constraints)`, returns a `ComponentPlan` or
`ComponentFitMiss`, and keeps real size, baseline, ink and clip measurements.
Contexts are valid only during that synchronous call on the originating thread;
stale contexts, cross-host plans and placements reject, original Python
exceptions propagate, and frozen outputs do not re-run layouts. A responsive
group may contain other responsive groups; an ordinary group can keep an icon
and its labels together as one unit. Plot layers, overlays, `LegendSymbol.build`
and recipes do not support responsive layouts. A label on a curve uses
`Element.pathtext(path, "North", transform="local")` with a `Path2D`.

`guides.Legend` declarations, `Legend.groups([...])`, `LegendGroup`,
`LegendEntry` and `LegendSymbol` can be attached or placed directly.
`plot.legend_content(prepend=..., append=..., edit=..., replace=...)` and its
Canvas counterpart edit the automatic legend around an unedited baseline;
`replace=` is mutually exclusive with incremental keywords, and no arguments
restore automatic generation. `get_legend_content()` returns a read-only
`LegendContent` snapshot. `LegendRef.group(...)`, `LegendEdit` and
`LegendAnchor` address native groups and members for replacement or incremental
insertion, removal, moving and updating; references require the owner's automatic
baseline. `Legend.shared()` and `Legend.from_panel(path)` can move a live
effective legend through `Canvas.panel(Placement(...))` or
`plot.component(...)`; only one editable destination may claim each guide.
Recipes reject authored or routed guide placements. `LegendSymbol.image(asset,
...)` wraps an `ImageAsset` without re-reading a path, and
`LegendSymbol.build(callback, ...)` builds a key from a callback once per
effective operation, propagating exceptions and allowing retry.
`LegendGroup.colorbar(scale, ..., domain=...)` and
`AlphaMapping` construct standalone colorbar or alpha declarations; conflicting
domains fail immediately, and domainless scales validate when prepared.

### Facets: split one plot and share axes

Use a row or column split of one plot with `facet_grid`, `facet_column` or
`facet_wrap` (the Rust `FacetSpec` equivalents are described under [facets
and Canvas](#composition)). A plot in a Canvas keeps one panel path per facet,
for example `PanelPath.root().panel(name).facet(("N", "dry"))` or
`PanelPath.from((0, 1)).facet("B")` in Rust. Facet addresses use the shared
levels-only model in `layout`: `FacetKey.raw(key)` keeps a tuple or other raw
key as one level, `FacetKey.nested(*levels)` combines at least two levels, and
`FacetMargin.total()` selects a total distinct from literal `"all"`.
`FacetCell.single(level)` and `FacetCell.grid(row, column)` build addresses;
`FacetCell.single(...)` is required for a tuple-valued single key, while a
two-tuple address is a grid. Equality and hashing preserve Python distinctions
such as `True`, `1`, `1.0`, `-0.0` and `0.0`. Literal `"all"` remains a
raw key; `target="all"` broadcasts.

Use `p.facet_empty("keep")` to show missing combinations of observed levels.
Place an explanation with `p.text_annotation(TextPosition.axes(0.5, 0.5),
"No sample", facet=("S", "dry"))`. Fractions start at the lower left; an empty
panel accepts a theme and explicit relative text but has no data axes.
`"drop"` is the default; `get_facet_empty()` reads the policy on both `Plot`
and `Faceted`, and `Faceted.facet_empty(...)` sets it on an independent root.

`theme_in(theme, facet=... | target=...)`, `axis_in(...)` and
`get_theme_in(path)` address local slots and axis overrides. Only explicit
theme slots are stored: the root's theme/default and inherited effective theme
do not become panel slots, and `target="all"` writes explicit slots for every
occupied cell. `theme_in(None, ...)` clears a slot. `axis_in` accepts the same
options and local secondary axes as a Plot, and validates atomically against a
pinned receiver baseline. Both Plot and `Faceted` provide
`select_panels(*, row=None, column=None, margins=True)`, which validates the
original-key rule immediately and returns a reusable `layout.PanelSelection`
without retaining the owner. Passing that selection as `target=` re-resolves it
on the current receiver snapshot. `Plot.component(...)` uses the same
`facet=`/`target=` parsing, including `PanelSelection`, for rails,
GridLines, borrowed axes and floating placements.

`facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")` and
`get_facet_space()` select and read track sizing; `facet_axes(mode, labels=None)`
selects primary tick display and rejects `mode="outer", labels="all"`.
`facet_shrink(bool)` chooses output/geometry or raw-sample position training
using strict Python `bool` values only; `get_facet_shrink()` returns `None`
until declared. `facet_scales("fixed" | "free_x" | "free_y" | "free")` and
`facet_order(*, rows=None, columns=None)` update a facet root atomically,
leaving order, themes and scales intact when invalid. `get_panel(PanelPath)`
returns an independent exact-family Plot with its own callbacks and dual themes;
`replace_panel(path, plot)` replaces one original key and keeps old snapshots
isolated. Full recipes keep acquisition order and rebuild through
`RecipeFigure::Faceted`; shared-scale conflicts are checked during preparation,
so retry with `free_y` or another compatible choice.

Independent plots form a `Faceted` root through
`facet_series(panels, *, layout=...)`, where `panels` is an ordered iterable of
`(original key, Plot)` pairs and `layout.FacetLayout` chooses row, column, grid
or wrapped placement. Each item is snapshotted when iterated without retaining
the Python Plot or source table; duplicate keys, wrong dimensions, empty input
and non-Plot items fail early. `Faceted` supports `copy`, `size`, themes and
paired getters, `theme_in`, `facet_scales`, `facet_order`, `facet_axes`,
`preflight`, `layout_report`, rendering and picking, standard publication,
`compose`, and Full `get_recipe`/`recipe`; it also provides
`elements`/`element_ref`/`element_info`/`element_properties`/`read_element`
and the supported element edit methods, `data_roles` and `data`, with the same
query arguments, references and errors as Plot/Canvas. Use
`series.legend_policy("shared").legend_composition("separate")` to combine
compatible keys from independent panels in one legend with separate sections;
`"hidden"` hides legends and `"per_plot"` restores each plot's own settings.
Shared scale conflicts are checked during preparation; `get_panel` still
returns each panel's local legend.

### Map observations into facets

`facet_map` builds a `Faceted` from a table or array. Declare the columns a
function reads by mapping local names to source selectors. For example, plot
mass against time per site and add regional summaries:

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import PanelDraw
from lichtung_plot.layout import FacetVars

table = pd.DataFrame({"region": ["N", "N", "N"], "site": ["A", "B", "A"],
                      "time": [1., 2., 3.], "mass": [3., 4., 5.], "id": [10, 11, 12]})
points = PanelDraw.function(
    lambda s: lp.scatter(x=s.numeric("t"), y=s.numeric("m")),
    numeric={"t": "time", "m": "mass"},
)
page = lp.facet_map(table, row=FacetVars.nested("region", "site"), draw=points)
page.source_rows("id").facet_margins(over=["site"])
```

Each occupied panel receives a read-only `data.PanelData`. `s.data` exposes
only declared fields (`numeric`, `category`, `boolean`, `id`);
`s.slots` gives parent observation positions and `s.source_rows` gives their
bound identities. Pass native columns directly to keep that relationship.
Rebinding IDs reruns affected draws; rendering and reordering do not.

`page.map_facets(draw, target=selection, mode="overlay")` adds layers and
`"replace"` replaces children; a failed batch leaves previous children in
place. `facet_margins(over=..., mode="independent", draw=...)` pools only the
named fields; the default `"nested"` also pools inner fields.
`facet_shrink(False)` includes corresponding raw measurements in position
training. Function draws remain process-local.

If a plot already has a row split, `plot.map_facets(lp.scatter)` builds a new
root from its captured X and Y roles. Pass `draw_options={"y": "mass"}` to use
an additional column; only the new selection reads the table. A function can
read original roles as `s.x` and `s.y`. The source plot and its layers stay
independent of the new root. For a native constructor, put its arguments in
`draw_options`, for example
`lp.facet_map(table, row="site", draw=lp.scatter, draw_options={"x": "time", "y": "mass"})`;
the same syntax works for `map_facets` and `facet_margins`, the constructor
receives panel fields automatically and you omit `data`. These draws can be
saved in a Full recipe.

A Full Plot recipe can also be reused through `PanelDraw.recipe`, for example
`draw=PanelDraw.recipe(Recipe.read("pair.toml"), bind={"data": PanelRole.DATA})`.
Import `Recipe` from `lichtung_plot.recipe` and `PanelRole` from
`lichtung_plot.data`. The draw snapshots the declaration and takes only those
fields from the supplied table; it never reads the child recipe's default file.
`PanelRole.X`, `Y` and `VALUE` require actual parent roles; a column named
`"x"` does not create one.

An existing `Plot` passed as `draw=` to `facet_map`, `map_facets` or
`facet_margins` receives independent snapshots with their own rows, IDs, axes
and callbacks. Parent `source_rows`/`hue`/`group` edits do not rewrite it,
and later edits to the source Plot do not touch mounted copies. Full capture
stores it as `draw.plot`; a projected `PanelDraw.recipe` is stored as
`draw.recipe`; a function is process-local and Full capture reports its actual
draw path (`faceted.map.draw` here) without rerunning it.

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelDraw, PanelRole
from lichtung_plot.layout import PanelPath

table = pd.DataFrame({"group": ["A", "B", "A"], "x": [1., 2., 3.], "y": [4., 5., 6.]})
fit = lp.line(x=[0., 4.], y=[1., 5.]).source_rows([70, 71])
page = lp.facet_map(table, row="group", draw=fit).source_rows([20, 21, 22])
assert page.get_panel(PanelPath.root().facet("A")).data(DataRole.X).source_rows == (70, 71)

inner = lp.scatter(pd.DataFrame({"x": [0.], "y": [0.]}), x="x", y="y").get_recipe()
projected = PanelDraw.recipe(inner, bind={"data": PanelRole.DATA})
assert lp.facet_map(table, row="group", draw=projected).get_recipe().bindings()

local = PanelDraw.function(
    lambda s: lp.scatter(x=s.numeric("x"), y=s.numeric("y")),
    numeric={"x": "x", "y": "y"},
)
local_page = lp.facet_map(table, row="group", draw=local)
local_page.encode("svg")
try:
    local_page.get_recipe()
except lp.DataError as error:
    assert "faceted.map.draw" in str(error)
```

### Marginals, matrices, insets and zoom

`lp.marginal(data, x=..., y=..., joint=..., top=..., right=...)` mounts regional
drawings at `PanelPath.root().marginal(region)`. `MarginalRegion.JOINT`,
`MarginalRegion.TOP` and `MarginalRegion.RIGHT` select the region. Joint
receives paired X/Y; Top receives paired x as `Value` and Right receives paired
y as `Value`. Functions read the projection through `s.x`/`s.y` or
`s.value`; an existing `Plot` keeps its own rows. On Right, physical X is the
statistic axis, so `axis_in("x", target=right, ...)` edits the theoretical
normal quantiles for `right=lp.qq`. Observations run vertically on Right and
horizontally on Top and in univariate Matrix cells. `get_panel(path)` returns a
detached snapshot with physical axes. Its Full recipe records
`axis_order = "transposed"` when needed, such as a Right histogram or a Top Q-Q
plot; remounting on the same side preserves axes and layers. A detached
projected `xy`/`samples` recipe keeps non-contiguous `row_slots` and original
column slots and IDs (`row_slots` still expects original-length columns);
declarations that cannot be portable, such as callback formatters, fail capture
with their actual reason. Export the parent when new data should recompute paired
membership. `theme_in(None, target=path)` clears an explicit slot.

`lp.matrix(data, x_vars=cols[...], y_vars=cols[...], corner=True)` selects an
ordered raw-key rectangle. `PanelPath.root().matrix(x, y)` and
`pair_mark(x, y, ...)` address original keys, while `corner` masks positions
(columns to the right of the row diagonal) before keys are matched, so a masked
pair rejects `pair_mark`. `pair_mark` overrides one occupied pair and
`clear_pair_mark` resumes `diagonal`/`off_diagonal`/`lower`/`upper`;
clearing the last pair with no other rule restores a native Matrix recipe.
`theme_in`/`axis_in` accept explicit region paths or `target=[...]` lists
for mounted drawings; unmounted native default regions (built-in kernel density,
density or scatter without a mounted child) must be selected separately, so a
control batch mixing native default and mounted regions fails atomically. Inset
`target` batches differ and may select both. Row-faceted plots also accept
`facet=`.

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelData
from lichtung_plot.layout import MarginalRegion, PanelPath

right = PanelPath.root().marginal(MarginalRegion.RIGHT)
top = PanelPath.root().marginal(MarginalRegion.TOP)
def counts(s: PanelData):
    return lp.histogram(samples=s.value).bins(count=5)
chart = (lp.marginal(x=[1., 3., 0., 2.], y=[1., 4., 2., 3.], top=counts, right=counts)
         .source_rows([10, 11, 12, 13])
         .theme_in(lp.Theme.science(), target=[top, right])
         .axis_in("x", target=right, title="count"))
assert chart.get_panel(right).data(DataRole.SAMPLES).source_rows == (10, 11, 12, 13)
chart.theme_in(None, target=right)

frame = pd.DataFrame({"t": [0., 2., 1.], "v": [2., 1., 4.], "w": [1., 3., 2.]})
fit = lp.line(x=[0., 4.], y=[1., 5.]).source_rows([70, 71])
grid = lp.matrix(frame, x_vars=lp.cols["t", "v"], y_vars=lp.cols["v", "w"],
                 corner=True, lower=fit).source_rows([10, 11, 12])
cell = PanelPath.root().matrix("t", "w")
assert grid.get_panel(cell).data(DataRole.X).source_rows == (70, 71)
grid.pair_mark("t", "w", "blank").clear_pair_mark("t", "w")
grid.encode("svg")
```

`plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)`
snapshots a child Plot into the parent's final scientific plotting area and
returns the same parent. A bare `(left, top, width, height)` tuple is a fraction
of the parent's final plotting area; pass `LayoutRect.pixels(...)` for fixed
CSS pixels or `LayoutRect.fraction(...)`. A faceted parent requires `facet`
(one literal raw or crossed facet key; `facet="all"` addresses a literal key
named `"all"`, never broadcast) or `target` (`"all"` broadcast, one
`PanelPath`, a `PanelSelection` or a sequence of paths); the keywords are
mutually exclusive and explicit targets must name occupied panels. Matrix and
Marginal can be inset children. To place an inset inside a composite, pass one
or more explicit region paths as `target`, such as
`PanelPath.root().marginal(MarginalRegion.RIGHT)`; each region uses its own
final plotting area and the same original inset slot.

`connectors=True` joins the source frame to the inset. Without
`source_window`, both axes must correspond for the native foundation to infer
the parent frame from the child's actual final window. Pass
`AxisWindow2D(x=(lo, hi), y=(lo, hi))` as `source_window` to mark an explicit
parent-data region without changing the child window; its typed numeric, date,
instant and duration bounds and validation preserve nanoseconds, timezone
metadata and fold readback. Each selected child lives at
`PanelPath.root().facet(key).inset(index)` or `PanelPath.root().inset(index)`
on a single-panel parent, with nested `.inset(...)` steps in declaration order.
A broadcast mounts independent occurrences at each occupied panel.
`PanelPath.inset(index)` accepts `SupportsIndex` using the nonnegative index
protocol. Child text metrics, outlines, elements, edits, projections, picking,
nested insets and repeated Canvas mounts resolve through each actual
`PanelPath`. Attachment snapshots the receiver before rect/target conversions
and `PanelSelection` resolution, and snapshots the child configuration and
callbacks without keeping the child Plot alive; stale commits fail atomically,
original Python exceptions propagate, and recipe export rejects insets.

`Canvas.facet_zoom` mounts two editable snapshots named `context` and
`zoom`. Give `x_limits`, `y_limits` or both; the detail uses the same
observations and inherits each omitted axis from the overview, including
automatic ranges. The first rendering shares y when only x limits are given. The
second gives the peak its own y window and marks a slightly wider interval on the
overview:

```python
from lichtung_plot import Canvas, line
from lichtung_plot.coordinates import AxisWindow2D
from lichtung_plot.layout import ZoomRegion

signal = line(x=[0., 12., 13., 14.5, 30.], y=[0., 2., 8., 3., 1.]).x_limits(0., 30.)
page = Canvas.facet_zoom(signal, x_limits=(12., 14.5), zoom_ratio=1.5).size(960, 400)
overview = page.render()
page.axis_in("zoom", "y", window=(1., 9.))
marker = AxisWindow2D(x=(11., 15.), y=(0., 9.))
page.set_zoom_region(ZoomRegion("context", "zoom", source_window=marker))
assert page.get_zoom_regions()[0].source_window == marker
detail = page.get_panel("zoom").title("Peak")
assert page.render().encode("svg") and detail.render().encode("svg")
```

`source_window` changes only the overview marker. Without it, the band and two
links follow the detail's actual window. Toggle them with `show_region` and
`connectors`. `side` places the detail on `left`, `right` (default), `top`
or `bottom`; `zoom_ratio` sets its relative track weight. `get_panel` returns
an independent Plot. Edit the mounted detail with
`page.axis_in("zoom", "y", window="auto")` or follow the overview again with
`page.set_zoom_region(ZoomRegion("context", "zoom", inherit_axes=("y",)))`.
`page.remove_zoom_region("context", "zoom")` keeps both panels.

### Tables and reusable recipes

`Table` declarations and detached `Cell` values attach through the same
`plot.component(..., side=..., gap=..., facet=...)` rail path. Mounted tables
keep cell values, sources, display overrides, spans, headers, tracks, numeric
formats and explicit or construction-default themes; `get_components()[i].get_table()`
returns an isolated `Table` snapshot (or `None` for other kinds), and
reattaching the view preserves side, gap, target and theme without replacing
the source table.

```python
from lichtung_plot import NumericFormat, Text, scatter
from lichtung_plot.plots import Cell, Table

table = (
    Table.empty(2, 2)
    .set_cell(0, 0, "A")
    .set_cell(0, 1, 3)
    .set_cell(1, 0, "B")
    .set_cell(1, 1, 5)
    .column_headers(["site", "n"])
    .table_value_format(1, NumericFormat.from_specifier(".1f"))
)
cell = Cell("total", display=Text("All sites"), column_span=2)
host = (
    scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    .size(640, 420)
    .component(table, side="bottom", gap=6.0)
    .component(cell, side="right", gap=4.0)
)
host.encode("svg")
```

Recipes capture actual input selections and configuration so new observations can
be supplied without storing old rows in TOML. Use `get_recipe()`/`recipe(path)`
for full recipes, `get_recipe(scope="style")` and `apply_style(...)` to
transfer applicable appearance while keeping target data and prose, and
`scope="layout"` to keep named Canvas slots and grid policy for later filling.
Rebuild a Full recipe with new observations using `recipe.build(...)`; inspect
`recipe.bindings()` for binding names and requirement types. A Full recipe
returns the concrete plot or figure family. Functions, process-local callbacks
and non-portable declarations fail capture with their actual reason rather than
being silently replaced. `CompositionPlan` retains an ordered sequence of
actual placements over its own native or fixed base. The Rust equivalents are
`get_recipe`, `get_recipe_with_scope`, `recipe::Bindings` and `build_with`;
rebuilding a Full recipe returns the actual `RecipeFigure` variant.

To curve path text outlines, use `plot.pathtext(route, "North", bend=True)`
or `Element.pathtext(route, "North", bend=True)`, with a `Path2D` or live
`ElementRef` as `route`; an independent table can use
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`.
Read the setting with `element.get_path_text().bend`. Continuously bent text
requires outlined SVG or PNG. Full recipes store `guide.bend` and the original
`Path2D` or independent layer's `x`/`y` selections; query the rebuilt plot
for fresh references. Use `repeat_groups(true)` to label each original
connection group and `group(key)` to edit one label. Style recipes match path
labels by the same position in the named layer and its groups, keeping the
target's words, path, direction, station, bending, gap and group edits; an
ordinary text element cannot stand in for a path label.

### Complete Python reference programs

These four examples use the supported input routes and the same native renderer.
After selecting a Python environment as described under [running the complete
examples](#build-docs), run one from the repository root, for example:

```sh
"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py
```

With no argument an example writes into the working directory; one optional
directory argument redirects output. Each complete source includes input
construction, composition and all three publications.

<a id="python-inputs"></a>
### One assay through four input routes

[简体中文](../zh-CN/index.html#python-inputs)

![The same synthetic assay through native Python, NumPy, pandas and eager Polars](gallery/python-inputs/four_inputs.svg)

All four panels bind the same time, response and cohort values. NumPy selects
positional columns; pandas and Polars select named fields. The unbound pandas
Decimal and Polars Struct columns show that binding selected variables does not
convert an entire table. This is one assay carried through four input routes,
and every panel labels the same units.

```python
{{#include ../../../../bindings/python/examples/four_inputs.py:example}}
```

[Complete source](examples/lichtung-plot-python/four_inputs.py) ·
[Full-size SVG](gallery/python-inputs/four_inputs.svg) ·
[Selectable-text SVG](gallery/python-inputs/four_inputs_text.svg) ·
[PNG preview](gallery/python-inputs/four_inputs.png) · [Python interface](#python)

<a id="python-figures"></a>
### Scientific composition: four distinct input contracts

[简体中文](../zh-CN/index.html#python-figures)

![Python Line, Bar intervals, unavailable Forest estimate and annotated Heatmap](gallery/python-figures/scientific-composition.svg)

The wide Line retains actual time coordinates and separate series. The Bar uses
supplied illustrative bounds, not a sample-derived confidence calculation.
Forest marks an unavailable estimate with an explicit status rather than
inferring it from nulls. Heatmap highlights are independent Boolean data, not a
filter on cells. All four panels use synthetic values and label their
quantities.

```python
{{#include ../../../../bindings/python/examples/scientific_composition.py:example}}
```

[Complete source](examples/lichtung-plot-python/scientific_composition.py) ·
[Full-size SVG](gallery/python-figures/scientific-composition.svg) ·
[Selectable-text SVG](gallery/python-figures/scientific-composition-text.svg) ·
[PNG preview](gallery/python-figures/scientific-composition-preview.png) · [Python interface](#python)

<a id="python-alpha"></a>
### Alpha mappings: supplied coverage is not confidence

[简体中文](../zh-CN/index.html#python-alpha)

![Python categorical observation alpha and numeric Heatmap cell alpha](gallery/python-alpha/alpha-mappings.svg)

The Scatter mapper converts supplied coverage classes into opacity coefficients;
the Heatmap uses a native linear map of supplied coverage fractions. Signal
values and color remain separate from coverage. Neither representation claims
statistical confidence, removes an observation or changes its value.

```python
{{#include ../../../../bindings/python/examples/alpha_mappings.py:example}}
```

[Complete source](examples/lichtung-plot-python/alpha_mappings.py) ·
[Full-size SVG](gallery/python-alpha/alpha-mappings.svg) ·
[Selectable-text SVG](gallery/python-alpha/alpha-mappings-text.svg) ·
[PNG preview](gallery/python-alpha/alpha-mappings-preview.png) · [Python interface](#python)

<a id="python-results"></a>
### Independent observations and supplied display comparisons

[简体中文](../zh-CN/index.html#python-results)

![Python supplied trend and band beside Bar intervals, observations and comparison brackets](gallery/python-results/supplied-results.svg)

Four supplied trend positions and their band coexist with six independent
observations and one whole-layer legend identity. The Bar has three supplied
intervals, six independent points and two supplied comparisons. Literal
`left_value="Control"` explicitly broadcasts across the two right-hand results;
it is not a guessed one-element variable. Bounds and display p-values are
illustrative: the renderer does not fit the trend, calculate a test or adjust
p-values.

```python
{{#include ../../../../bindings/python/examples/supplied_results.py:example}}
```

[Complete source](examples/lichtung-plot-python/supplied_results.py) ·
[Full-size SVG](gallery/python-results/supplied-results.svg) ·
[Selectable-text SVG](gallery/python-results/supplied-results-text.svg) ·
[PNG preview](gallery/python-results/supplied-results-preview.png) ·
[Python interface](#python) · [Back to gallery](#gallery)
