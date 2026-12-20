<a id="python"></a>
## Python: ordinary inputs, exact families and reusable output

[简体中文](../zh-CN/index.html#python)

Start with a list of measurements, a NumPy array or a table. Choose a plot
from the [25 families](#families), add labels and export it. The same code
works for a quick preview and a figure you want to keep. See
[installation](#installation) for CPython 3.10 or newer.

For examples of naming panels, formatting axes and moving legends, see
`bindings/python/REFERENCE.md`. Your editor can show the options available
for each plot type as you work.

Start with three observations. Save this as `trend.py`, run `python trend.py`
in the environment where you installed the package, then open `trend.svg`
in the working directory with a browser.

```python
from lichtung_plot import line

trend = line(x=[0, 5, 20], y=[1, 2, 3]).title("Response over time")
out = trend.svg("trend.svg")
out.pdf("trend.pdf")
```

In a uv project, run `uv run python trend.py`. The PDF reuses the figure
returned by the SVG export. See [output](#output) for more formats and animation.

### Select variables

Use native Python lists or tuples, NumPy arrays (including MaskedArray),
pandas or eager Polars DataFrames and Series. For Pint, Astropy, Pint-Pandas
and PyArrow, see [measurements from tables](#data). Each provider is optional.
Polars works without PyArrow. In constructors and
independent source-plus-variable calls, `data` is the only positional argument;
scientific fields are keywords. Direct variables and source selectors may be mixed.

Use `col[key]` for one variable and `cols[...]` for a nonempty ordered collection,
even when that collection contains one column. Bare lists/tuples always mean data,
not a collection of selectors. NumPy source integers are positions; pandas keys
are exact complete original labels, including legal non-string keys. A pandas
integer key is not reinterpreted as a position. Signed-step slices select logical
column positions and refuse out-of-range bounds rather than clipping them.
Display labels and aliases never replace lookup identity or scientific membership.

Supported primitive numeric data retain null slots; bool is not a numeric
observation. A true NumPy MaskedArray mask means missing. pandas object columns are
admitted only as string/null categories, not a general object conversion route.
Dates, timezone-aware datetimes and durations bind as exact temporal coordinates;
naive datetimes, including NumPy `datetime64`, are rejected rather than assigned a
zone. Decimal or nested values need an explicit upstream projection.
Fields that are not bound are not imported just because a table contains them.

Each binding snapshots its bound slots. Retained main `data` supports explicitly
requested fresh lookup for later edits such as `.hue("condition")`; it does not
refresh old coordinates. A direct Series is not an implicit parent table.
Independent `data=None` is direct-only, never fallback to the main source.

### Owners, values and render operations

Plot and Canvas configuration methods mutate and return the same owner.
Use `.copy()` for independent configuration, not to refresh observations.
Canvas insertion captures the Plot's current native configuration and callback
roots without keeping the external Python Plot alive. Later edits of that Plot
do not change the inserted panel.

`Canvas.split(*, x_cuts=(), y_cuts=())` creates an ordinary `Canvas` grid with
explicit axis cuts: an ordered `Sequence` of CSS-pixel numbers (excluding bool) or
`layout.PositionComponent` values (`fraction(f)`, `percent(v)`, `px(v)` or
`PositionComponent(fraction, offset)`), retaining CSS-pixel values and explicit
fractions in declaration order. `get_x_cuts()` and `get_y_cuts()` return
`PositionComponent` values whose `get_fraction()` and `get_offset()` read the
declaration. Split canvases follow the same default-theme, panel, copy,
overwrite and grid-gap rules as `Canvas.grid`; invalid cuts fail rather than
being sorted or ignored. Unlike an ordinary grid, `Full` and `Layout` recipe
capture reject split canvases (including placements and composition plans
carrying cuts), while `Style` capture and `apply_style` preserve the declared
cuts.

`Canvas.free()` creates a gridless canvas; place panels with
`canvas.panel(item, *, rect, name=None)` using a bare fractional
`(left, top, width, height)` tuple or `layout.LayoutRect.fraction(...)` /
`.pixels(...)`, or use the native `Placement` shorthand
`canvas.panel(item, *, at=… | box=…, name=None)`. `at` accepts a bare CSS-pixel
point or `PlacePoint`; `box` accepts a CSS-pixel `(left, top, width, height)`
rectangle, `RectRef` or `BoxTarget`. Both shorthands reuse `Placement`'s real
placement options (`fit`, `position`, `anchor`, `width`, `height`, `boundary`,
`projection_from`, `x_axis`, `y_axis` and `image_rendering`). Send a complete
`Placement` with `canvas.panel(placement, name=...)`; `rect`, `at`, `box` and
a complete `Placement` are mutually exclusive, and duplicate targets or
conflicting options reject even when explicitly given a default value.
`free_panels()` returns declared free items in current paint order with their
canonical `PanelPath`, optional name and optional declared `LayoutRect` (`None`
for placement free items); `get_rect(path)` reads a declaration and
`set_rect(path, new_rect)` returns the same canvas for LayoutRect declarations.
`move_free_panels(targets, /, *, before=None, after=None, to=None)` reorders direct
free panels in stable paint order, `remove_free_panels(targets, /)` removes them
atomically without reusing canonical identities, and `replace_free_panel(path, item, /)`
replaces one panel's content or complete `Placement` declaration while preserving
its canonical path, name and declaration and invalidating old element references.
Targets accept one `PanelPath`/name or an iterable of them; `before`/`after` name
a free panel and `to` is `"above"` or `"below"`. All three return the same canvas;
duplicate, cross-level, dependency or stale failures commit nothing, and callback
roots follow canonical owner paths so affected roots retire immediately while
untouched siblings and retained snapshots stay alive. Named and unnamed free
panels work alongside grid/split panels; `RectRef.panel(path)` in
`Output.layout_report()` reports the frozen measured `Rect`, not the authored
rectangle. Existing grid panel calls, named templates and image options remain,
while mixed or invalid forms fail explicitly.

```python
from lichtung_plot import Canvas, Text, line
from lichtung_plot.composition import Placement
from lichtung_plot.layout import LayoutRect, PlacePoint, RectRef

left = line(x=[1, 2, 3], y=[2, 4, 3])
right = line(x=[1, 2, 3], y=[3, 5, 4])
updated_plot = left.copy().title("Spring")
badge = Text("A")
board = (Canvas.free().size(1280, 720)
    .panel(left, rect=LayoutRect.fraction(0.0, 0.0, 0.55, 1.0), name="left")
    .panel(right, rect=LayoutRect.fraction(0.55, 0.0, 0.45, 1.0), name="right")
    .panel(badge, at=PlacePoint.on(RectRef.viewport(), "top_left"), anchor="top_left", name="mark"))
assert board.move_free_panels("right", before="left") is board
board.replace_free_panel("left", updated_plot)  # keeps path, name and rect
board.replace_free_panel("mark", Placement(badge, at=(20, 20)))
board.remove_free_panels("right")                # retires right's callback roots
```

`canvas.subgrid(row, column, child, *, row_span=1, column_span=1)` places a
nested `Canvas` at a grid anchor and returns the same canvas; `canvas.panel`
also accepts a child `Canvas` in the same grid, spanning, named/overwrite and
free-`rect` forms as `Plot` (rejecting image options). Insertion captures a
snapshot of the child's current declarations, callback roots and projection
roots without a live alias; copies, overwrites and failed or re-entrant edits
stay independent and atomic, and frozen outputs keep only effective custom
projection roots. Address nested panels with full prefixed `PanelPath` values
(so sibling subgrids may reuse local names) in `LayoutReport.rect`,
`Output.text_metrics`, `PickFrame.project`/`unproject` and pick hits. Bind
nested reserved or vacant slot anchors with
`RectRef.slot(row, column, *, owner=None)` (defaulting to the root grid, or
accepting `PanelPath`, `(row, column)` or panel name, including canonical
free-panel paths) and pass them directly to `LayoutReport.rect`,
`Placement(..., slot=/box=)`, `Canvas.panel(Placement)` and `Output.compose`.
Nested Canvas levels support standalone axes, borrowed axes, Plot `GridLines`
and local `Element` rail components, fixed images and frozen content through the
same native pipeline. A single-step
borrowed name resolves only within its declaring level and never falls back to
an outer Canvas; use a multi-step `PanelPath` to borrow downward. Nested fixed
images and frozen content keep their own frame and do not expose the frozen
image's internal axes or projections as layers of the enclosing Canvas. See
`specs/05_LAYOUT_SYSTEM.md` for the shared nested Canvas contract and remaining
unsupported boundaries.

`plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)` snapshots a child `Plot` into this plot's final scientific plotting area and returns the same parent `Plot`. A bare `(left, top, width, height)` tuple is a fraction of the parent's final plotting area; pass `layout.LayoutRect.pixels(...)` for fixed CSS pixels (or `LayoutRect.fraction(...)`). A faceted parent requires `facet` (one literal raw or crossed facet key; `facet="all"` addresses a literal key named `"all"`, never broadcast) or `target` (`"all"` broadcast, one `PanelPath`, a `PanelSelection`, or a sequence of `PanelPath` values); the two keywords are mutually exclusive, explicit targets must name occupied panels, and recipe export rejects insets. Matrix and Marginal can be inset children. To put an inset *inside* a composite, pass one or more explicit region paths as `target`, for example `PanelPath.root().marginal(MarginalRegion.RIGHT)`. Each region uses its own final plotting area and the same original inset slot. `connectors=True` joins the source frame to the inset; without `source_window`, the native foundation infers the parent frame from the child's actual final window only when both axes correspond. Pass `coordinates.AxisWindow2D(x=(lo, hi), y=(lo, hi))` as `source_window` to mark an explicit parent-data region without changing the child window; its typed numeric, date, instant and duration bounds, read-only `x`/`y` getters and validation reuse native axis-value parsing (preserving nanoseconds, timezone metadata and fold). Each selected child lives at `PanelPath.root().facet(key).inset(index)` (or `PanelPath.root().inset(index)` on a single-panel parent) with nested `.inset(...)` steps in declaration order; a broadcast mounts independent occurrences at every occupied panel, and `PanelPath.inset(index)` accepts `SupportsIndex` using the same nonnegative protocol as other logical indices. Child text metrics/outlines, elements and edits, projections, picking, nested insets and repeated Canvas mounts resolve through each actual `PanelPath`. Attachment snapshots the receiver before arbitrary rect/target conversions and `PanelSelection` resolution (which may re-enter and edit it) and snapshots the child configuration and callback/projection roots without keeping the child Plot alive; per-panel edits and GC retire only their own occurrence roots, fresh split replacement recreates roots from the retained base child while display reordering keeps existing edits, nested Canvas mounts and repeated mounts clone independent prefixed roots, stale commits fail atomically, original Python exceptions propagate, and frozen outputs keep only effective custom projection roots.

Facet addresses use the shared levels-only model in `layout`: `FacetKey.raw(key)` keeps a complete raw key (including a tuple) as one level, `FacetKey.nested(*levels)` combines at least two raw or total levels, and `FacetMargin.total()` selects an aggregate total distinct from literal `"all"`. `FacetCell.single(level)` and `FacetCell.grid(row, column)` build addresses; `.single_level` and `.grid_levels` read `FacetKey` values, and the callback `FacetCellView` returns the same key shape. Equality and hashing preserve `True`, `1`, `1.0`, `-0.0` and `0.0` distinctly. `PanelPath.facet` accepts a single key, a `FacetKey` or `FacetCell`, explicit row and column arguments (positional or `row=`/`column=` keywords), or a runtime one-level/two-level address tuple; a two-tuple is a grid, so tuple-valued single keys use `FacetCell.single(...)` or `FacetKey.raw(...)`. Overlay, `source_view`, guides, significance and paths share this address validation, while literal `"all"` remains a raw key and `target="all"` broadcasts. The old `FacetCell.get_single()`/`get_grid()` readers are removed.

Use `p.facet_grid("site", "season").facet_empty("keep")` to show missing
combinations of observed levels. Place an explanation with
`p.text_annotation(TextPosition.axes(0.5, 0.5), "No sample", facet=("S", "dry"))`.
Fractions start at the lower left. A retained empty panel accepts a theme
and explicit relative text but has no data axes. `"drop"` is the default;
`get_facet_empty()` reads that policy on both `Plot` and `Faceted`, and
independent roots use `Faceted.facet_empty("drop" | "keep")` to return the same
receiver.

### Draw from panel observations

`facet_map` builds a `Faceted` from a table or array. Declare the columns a
function reads by mapping its local names to source selectors. For example,
to plot mass against time for each site and add regional summaries:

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
only declared fields (`numeric`, `category`, `boolean`, `id`); `s.slots`
gives parent observation positions, while `s.source_rows` gives their bound
identities. Pass the native columns directly to keep that relationship.
Rebinding IDs reruns the affected draws. Rendering and reordering do not.

`page.map_facets(draw, target=selection, mode="overlay")` adds layers;
`"replace"` replaces children. A failed batch leaves the previous children
in place. `facet_margins(over=..., mode="independent", draw=...)` pools
only the named fields; the default `"nested"` also pools their inner fields.
`facet_shrink(False)` includes corresponding raw measurements in position
training. Function draws stay in the current process.

If a plot already has a row split, `plot.map_facets(lp.scatter)` builds
a new root from its captured X and Y roles. To use an additional column,
pass `draw_options={"y": "mass"}`. Only the new selection reads the table.
A function can read the original roles as `s.x` and `s.y`. The source
plot and its existing layers stay independent of the new root.

For a native constructor, put its arguments in `draw_options`. For example,
`lp.facet_map(table, row="site", draw=lp.scatter, draw_options={"x": "time", "y": "mass"})`
selects just the two point coordinates for each group. The same syntax
works for `map_facets` and `facet_margins`. The constructor gets the panel
fields automatically; omit `data`. These draws can be saved in a Full
recipe. A Python function instead declares its fields in `PanelDraw.function`.

To reuse a Full Plot recipe, pass it to `PanelDraw.recipe`.
For example, if `pair.toml` selects `time` and `mass` from a binding called
`data`, use `draw=PanelDraw.recipe(Recipe.read("pair.toml"),
bind={"data": PanelRole.DATA})`. Import `Recipe` from `lichtung_plot.recipe`
and `PanelRole` from `lichtung_plot.data`. The draw snapshots the declaration
and takes just those two fields from the supplied table. It never reads the
child recipe's default file. `PanelRole.X`, `Y` and `VALUE` require actual
parent roles; a column named `"x"` does not create one.

An existing `Plot` can be passed directly as `draw=` to `facet_map`,
`map_facets` or `facet_margins`. Each target receives an independent snapshot
with its own rows, IDs, axes and callback roots, so parent `source_rows`/`hue`/
`group` edits do not rewrite it and later edits to the source Plot do not touch
mounted copies. Full capture stores it as `draw.plot`. A projected
`PanelDraw.recipe` is captured as `draw.recipe`; a function is process-local and
Full capture reports its actual draw path (`faceted.map.draw` here) without
rerunning it.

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

### Matrix and Marginal regional drawings

`lp.marginal(data, x=..., y=..., joint=..., top=..., right=...)` mounts regional
drawings at `PanelPath.root().marginal(region)`. Choose `MarginalRegion.JOINT`,
`MarginalRegion.TOP` or `MarginalRegion.RIGHT`.
Joint receives paired X/Y; Top receives paired x as `Value` and Right receives
paired y as `Value`. Functions read that projection through `s.x`/`s.y` or
`s.value`; an existing `Plot` keeps its own rows. On Right, physical X is the
statistic, so `axis_in("x", target=right, ...)` edits the theoretical normal
quantiles for `right=lp.qq`. Observations run vertically on Right and
horizontally on Top and in univariate Matrix cells. `get_panel(path)` returns
a detached snapshot with physical axes. Its Full recipe records
`axis_order = "transposed"` when needed (e.g. a Right histogram or a Top Q-Q plot).
Remounting on the same side preserves axes and layers. A detached projected `xy`/`samples`
recipe keeps non-contiguous `row_slots` and original column slots/IDs (`row_slots` still
expects original-length columns); declarations that are not portable, such as callback
formatters, fail capture with their actual reason. Export the parent when new data must
recompute paired membership. `theme_in(None, target=path)` clears an explicit slot.

`lp.matrix(data, x_vars=cols[...], y_vars=cols[...], corner=True)` selects an
ordered raw-key rectangle. `PanelPath.root().matrix(x, y)` and `pair_mark(x, y, ...)`
address original keys, while `corner` masks positions (columns right of the row
diagonal) before keys are matched, so a masked pair rejects `pair_mark`.
`pair_mark` overrides one occupied pair and `clear_pair_mark` resumes
`diagonal`/`off_diagonal`/`lower`/`upper`; clearing the last pair with no other rule
restores a native Matrix recipe. `theme_in`/`axis_in` take explicit region paths or
`target=[...]` lists for mounted drawings; unmounted native default regions (the
built-in KDE/density/scatter without a mounted child) are selected separately, so a
control batch mixing native default and mounted regions fails atomically. Inset
`target` batches differ and may select both. Row-faceted plots also accept `facet=`.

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

### Show a peak beside its full signal

`Canvas.facet_zoom` mounts two editable snapshots named `context` and `zoom`.
Give `x_limits`, `y_limits`, or both. The detail uses the same observations
and inherits each omitted axis from the current overview, including automatic
ranges. Here the first rendering shares y. The second gives the peak its own
y window and marks a slightly wider interval on the overview.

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

`source_window` changes only the marker. Without it, the band and the two
links follow the actual detail window. Toggle them independently with
`show_region` and `connectors`. `side` places the detail on the `left`,
`right` (default), `top` or `bottom`; `zoom_ratio` sets its relative track weight.

`get_panel` returns an independent Plot. To edit the mounted plot, use
`page.axis_in("zoom", "y", window="auto")` for the detail's own automatic
range. To follow the overview again, call
`page.set_zoom_region(ZoomRegion("context", "zoom", inherit_axes=("y",)))`.
`page.remove_zoom_region("context", "zoom")` keeps both panels.

### Independent heterogeneous faceted roots

`facet_series(panels, *, layout=...)` accepts an ordered iterable of
`(original key, Plot)` pairs and returns an independent `Faceted`, not a `Plot`
or `Canvas`. `layout.FacetLayout.row()`, `.column()`, `.grid()` and
`.wrap(columns=...)` select placement: single keys for row/column/wrap and
crossed cells for grid. Use `FacetCell.single(...)` for one tuple-valued key;
`True` and `1` remain distinct original keys. Each item is snapshotted when
iterated, retaining its bound selections, explicit and default theme slots and
callback roots without retaining the Python Plot or source table. Duplicate,
wrong-dimension, empty and non-Plot inputs reject early, stopping iteration,
and conversion exceptions propagate unchanged.

`Faceted` supports `copy`, `size`, `theme`/`default_theme` with paired getters,
`theme_in(theme, facet=... | target=...)`, `facet_scales("fixed" | "free_x" |
"free_y" | "free")`, `facet_order(*, rows=None, columns=None)`, `preflight`,
`layout_report`, `render`, `render_for_picking`, `render_with_results`, the
standard file/bytes/stream/pixel publication methods, `compose`, and Full
`get_recipe`/`recipe`. `facet_order` takes complete permutations of original
keys for each axis, applies both sides atomically, and leaves the receiver
unchanged on invalid keys or reentrant edits; scale changes preserve order and
panel themes. `get_panel(PanelPath)` returns the latest independent exact-family
Plot with its own callbacks and dual themes; `replace_panel(path, plot)` replaces
only that original key, returns the same `Faceted`, and keeps old snapshots and
callback roots isolated. Full recipes keep acquisition order and `Recipe.build`
returns a `Faceted` through the native `RecipeFigure::Faceted` route. Shared
scale conflicts are checked at preparation; choosing `free_y` before retrying
shares only the compatible axes.

Use `series.legend_policy("shared").legend_composition("separate")` to
show compatible keys from independent panels in one legend with separate
sections. `"hidden"` hides the legends; `"per_plot"` restores each plot's
own settings. Retrieve a panel with `get_panel` to reuse its local legend.

`Canvas.grid` and `Canvas.free` accept a `Faceted` as a native panel,
including nested Canvas mounts and repeated mounts of the same root. Mounts own
snapshots of each panel's callback and GC roots without retaining the source
Plot or table. `CompositionPlan(faceted, ...)`, `compose(faceted, ...)` and
`faceted.compose(...)` use the Faceted root as the native base, retain its
callback roots, and round-trip through the native composition recipe with
`Recipe.build`/`Recipe.composition`. Faceted is not a typed `Placement` asset;
embedded mounted or placement recipes that are unsupported report the core
embedded-recipe error.

On a row-partitioned Plot, `theme_in(theme, facet=... | target=...)`,
`axis_in(...)` and `get_theme_in(path)` address native local slots and axis
overrides. Only explicit theme slots are stored: the root's own theme/default
and inherited effective theme do not become panel slots, and `target="all"`
writes explicit slots for every occupied cell. `theme_in(None, ...)` clears a
slot; `axis_in` accepts the same options and local secondary axes as a Plot,
retains its callbacks and GC roots, and validates atomically against a pinned
receiver baseline. Both Plot and `Faceted` provide
`select_panels(*, row=None, column=None, margins=True)`, which validates the
original-key rule immediately on the receiver and returns a reusable
`layout.PanelSelection` without retaining the owner. Passing that rule as
`target=` re-resolves it on the current receiver snapshot for each
`theme_in`/`axis_in` call; explicit `PanelPath`/path sequences and
`target="all"` keep their existing meanings. `Plot.component(...)` uses the
same `facet=`/`target=` parsing, including `PanelSelection`, for rails,
GridLines, borrowed axes and floating placements; untargeted GridLines still
broadcast, while every other faceted component requires an occupied-panel
target. `Faceted` also provides `theme_in` target rules and `axis_in`; parent
overrides and callbacks survive `replace_panel`, while `get_panel` returns only
the child's own overrides and callbacks.

`Plot`/`Faceted` `facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")`,
`get_facet_space()` and `facet_axes(mode, labels=None)` select and read back
native track sizing and primary tick display. `facet_space` updates the existing
`FacetSpec`, keeps order, scales, themes, axes and other local controls, and
returns the same receiver; its getter returns the current mode string.
`Plot.facet_shrink(bool)` selects output/geometry or raw-sample position
training using strict Python `bool` values only (integers, `None`, strings and
arbitrary truthy objects reject with `TypeError` and leave state unchanged);
`get_facet_shrink()` returns `None` until declared, then `True` or `False`.
`facet_axes` maps `mode` and `labels` (`None` follows `mode`) to `All`,
`OuterLabels` or `Outer`, and rejects `mode="outer", labels="all"`. `Faceted` also provides whole-root
`elements`/`element_ref`/`element_info`/`element_properties`/`read_element`,
the supported `edit_elements`/`replace_element`/`move_elements`/
`remove_elements`, `data_roles` and `data`, using the same query/edit arguments,
real references, errors and GC roots as Plot/Canvas; `replace_panel` retains
only unaffected state. Parent `text_annotation` and all six `guide_*` methods
validate each target early, apply atomically, survive `replace_panel` and stay
out of `get_panel`; omitted targets reject. Both Plot and `Faceted` accept
`layout.PanelSelection` in `target=` for these methods, re-resolving rules on
the current receiver snapshot; independent `elements.PlotTextAnnotation`
stores no receiver and resolves when applied. `facet=`/`target=` stay
exclusive, literal `facet="all"` is not broadcast, and receiver baselines are
pinned before Python conversion so reentrant edits fail stale while original
exceptions propagate unchanged.

`Element.group(children).layout(layout)` attaches a responsive component layout
to a standalone local `Canvas` group (in a grid, split or free panel) or to a
root `Element.group` attached as a Plot component rail. Pass the built-in
`layout.BadgeLayout()` or any user object satisfying the
`layout.ComponentLayout` typing `Protocol` (`intrinsic(ctx)` returning
`layout.Requirements(hard, preferred, width_dependent)` and
`measure(ctx, constraints)` returning a native `layout.ComponentPlan` or
`layout.ComponentFitMiss` via `ctx.child(i)`, `measure_child(i, constraints)`,
`place(i, (x, y))`, `finish(size, placements)`, `miss` or `miss_child`, with
`layout.Constraints(min_width=0.0, max_width=None, min_height=0.0, max_height=None)`).
`ctx.check_size(size)` checks constraints before consuming placements.
Measured plans keep real native `size`, `baseline`, `ink` and `clips`, and fit
misses keep their actual `errors.AddressSegment` path. Contexts are valid only
during that synchronous call on the originating thread; stale contexts and
cross-host or cross-round plans/placements reject explicitly, original Python
exceptions propagate unchanged, copies and overwrites manage callback roots
independently, and frozen `Output` or `PickFrame` neither retain nor re-run the
layout. A responsive group can directly contain other responsive groups.
Place a text child directly in the layout to let it wrap. To keep an icon
and its labels together, put them in an ordinary group: the layout moves
that drawing as a unit, using its viewport or its visible ink bounds.
For a label on a curve, use `Element.pathtext(path, "North", transform="local")`
with a `Path2D`. The layout moves the curve and its glyphs together, even
when the label moves to the next row. You can also place it on a Plot rail.
An ordinary group cannot contain a responsive group.
Plot layers/overlays, `LegendSymbol.build` and recipes do not support
responsive layouts.

`coordinates.Ticks.major(axis)` and `Ticks.minor(axis)` capture standalone
major/minor tick bands (with `show_labels(bool)`) for Canvas panels.
`coordinates.Axis.from_panel(path, axis)` borrows a placed Plot's primary
numeric, categorical or temporal axis or a numeric or temporal secondary axis
(`AxisRef.secondary(side, index)`) using an anchor name, `(row, column)` or
`PanelPath` and an `AxisRef` or `"x"`/`"y"` (temporal axes have no minor bands
or minor gridlines); `get_source()` reads back that exact pair (`None` for
standalone axes), while Canvas resolves it on every layout so supplier
callbacks stay at their original anchor and frozen outputs remain unchanged.
`coordinates.SecondaryAxis.independent(side, limits=...)` accepts matching
numeric or `date`/`Timestamp`/aware `datetime`/`Duration`/`timedelta` limits
with original-type `.window` readback, and `SecondaryAxis.ticks(...)` accepts
`(position, str | Text)` pairs with numeric or exact temporal positions (Full
recipes still explicitly reject non-literal rich secondary ticks; floating axes
are unchanged).
Standalone `Axis` and `Ticks` values also enter `compose(base, ...)`, recipient
`compose(...)` and `Placement` directly, including `at`, `box` and reserved
`slot` targets. They retain structured exact labels, snapshot and pin callback
roots during work, propagate original exceptions unchanged, and release
locator/formatter roots after freezing so readback and exports do not rerun
callbacks. Borrowed `Axis.from_panel(...)` primary and
`AxisRef.secondary(side, index)` copies and their `Ticks.major` / `Ticks.minor`
bands also enter `compose` and re-measure against the first frozen base output
without replaying supplier callbacks, preserving same-side slots, visibility,
rich labels, explanations, direction, breaks, temporal nanoseconds, fit and
scale reflow; `GridLines` and standalone axis placement recipes remain
explicitly rejected in composition (see `specs/05_LAYOUT_SYSTEM.md`).
`coordinates.GridLines.major(axis)` and `GridLines.minor(axis)` capture plot
gridlines from independent or borrowed axes (`get_axis()` returns the original
declaration with the same generic type and `is_minor` is read-only). Attach one
with `plot.component(component)`, which returns the same plot, and read the live
declarations in order through `plot.get_grid_lines()`. Major gridlines accept
numeric, time and category axes. For example,
`plot.component(GridLines.major(Axis.bottom(values=dates)))` uses the dates'
own range without changing the plot's x limits. A category axis draws a line
at every band center, even when only some labels are shown. Minor gridlines
require a numeric axis with minor ticks enabled. They use the native
gridline path, so unsupported targets and types report native errors, callbacks
stay with real plot/Canvas/readback roots, and tick formatters are never called.
On a row-faceted plot, `GridLines.major(Axis.from_panel(PanelPath.root(), "x"))`
uses each occupied panel's own x ticks, including after mounting the plot in a
Canvas. Use a root path for self-borrowed grids; pass `facet=` or `target=` to
restrict a declaration to selected occupied panels. To copy one panel's frozen
axis in `compose`, specify its full `PanelPath`, including the original facet key.

To line up a notes column with a waterfall chart, borrow the stage centers
and align the two plot areas vertically. Borrowing alone maps the centers
onto the height of the receiving plot.

```python
from lichtung_plot import Canvas, Drawing, waterfall
from lichtung_plot.coordinates import Axis, GridLines

stages = waterfall(category=["A", "B", "A"], delta=[3., -1., 2.], base=4.)
rows = Axis.from_panel("stages", "y")
notes = Drawing().component(GridLines.major(rows))
page = (Canvas.grid(1, 2).size(1200, 500)
        .panel(0, 0, stages).name_panel(0, 0, "stages")
        .panel(0, 1, notes).align("y", ["stages", (0, 1)]))
out = page.render()
```

The notes column gets three lines: each contribution has its own row,
including both occurrences of A. The starting and ending totals take no
rows. A beeswarm groups both A observations in one band instead. A heatmap
supplies its measured cell centers even when cells differ in size.
A blank `Drawing` can receive a grid like this. To lend its own primary
axis, declare it with e.g. `.axes(["y"])` and supply limits or data.

`plot.component(item, *, side=None, gap=None, facet=None, target=None)` also
attaches supported local `Element`, `Text` and `TextPanel` rails (static
geometry, local text or a root responsive group) and returns the same plot.
`facet=` selects one literal original key or typed crossed address (including
literal `"all"` and tuple addresses; use `FacetCell.single(("N", "all"))` or
`FacetKey.raw(...)` for one tuple-valued key), while `target=` accepts `"all"`
to broadcast, a `PanelPath`, a sequence of paths or a reusable `PanelSelection`
resolved against the receiver snapshot. On a faceted Plot every rail, borrowed
axis, GridLines declaration or floating placement other than an untargeted
GridLines requires an explicit occupied-panel target; untargeted GridLines
still cover every occupied panel. Invalid targets and stale receiver edits
leave existing components and roots unchanged. It accepts `elements.Path2D`,
`Polygon`, `MultiPolygon` and `Geometry2D` through the geometry snapshot
conversion to the same real `Element` rail declaration; conversion errors
propagate unchanged, `get_element()` still returns `Element`, and no separate
geometry component type is introduced. Independent authored `guides.Legend`
(`Legend.groups`), `LegendGroup`, `LegendEntry` and `LegendSymbol` declarations,
including colorbar, alpha and `LegendSymbol.build`, follow the same native rail
validation and side/gap options. Fixed `composition.ImageAsset`, frozen
`Output`, `composition.Composite` and `elements.DrawnElement` declarations use
the same side/gap options and native fixed rail pipeline without re-rendering or
copying payloads; readback exposes the exact selected source through
`get_image_asset()`, `get_output()`, `get_composite()` or `get_drawn_element()`
(only the matching getter is `Some`) and reattaching it preserves the source
type, side and gap. Local image paths (`str` or `os.PathLike[str]`, with bare
strings always denoting files) attach through the same rail options, are read
once through the existing `ImageAsset` path reader and read back as
`ImageAsset` without rereading; `__fspath__` conversion runs once after the
receiver snapshot, preserving original exceptions and inner reentrant edits
while rejecting stale outer attachments. Independent `coordinates.Axis` and
`Ticks.major`/`Ticks.minor` rails use their declared physical side with zero
gap by default; a `gap` alone keeps that same side, same-side rails coexist,
and a conflicting explicit `side` rejects including when reattaching a view.
Borrowed `Axis.from_panel` axes and their tick bands attach through the same
path and native borrowed-rail contract: root self-borrow, same-level,
nested/inset and repeated mounts resolve during preparation, missing or
ineligible suppliers fail then rather than at attachment, and either parallel
edge is accepted while perpendicular edges reject. On a faceted Plot a
borrowed axis or tick band may supply only `facet=`/`target=` and keep its
declared side. Readback keeps `get_axis()`
as the original declaration (including `get_source()` and declared `side`)
separate from the effective attached `view.side`/`view.gap`. Bare non-axis
rails require an explicit `side` of `"bottom"`, `"left"`, `"top"` or
`"right"` and accept an exact finite nonnegative CSS-pixel `gap` (default
zero); explicit options follow native `ComponentOptions` semantics, GridLines
reject `side` or `gap`, and unsupported elements, targets, routed legend rails or
fixed media validation report native errors. Python also floats placement
components through `plot.component(item, *, at=... | box=..., anchor=...,
width=..., height=..., fit=..., position=..., projection_from=..., x_axis=...,
y_axis=..., image_rendering=..., facet=None, target=None)` or
`plot.component(Placement(...), facet=None, target=None)`. The `at`/`box` form
constructs one real `composition.Placement` and calls the native placement
path; `at`/`box` are mutually exclusive with each other and with `side`/`gap`,
and a complete `Placement` accepts no extra placement options besides
`facet=`/`target=`. Native validation rejects reserved-slot targets, non-empty
boundaries, `ElementRef` shorthand, faceted hosts without an explicit
target, Matrix or Marginal hosts and unsupported declarations with its existing
errors.
Placement declaration, content-projection and effective external projection
supplier roots are retained separately across owners, copies, readback views,
`get_placement()` snapshots and reattachment, while GC traverses and clears
them and failed attachment stays atomic. Attachment snapshots declarations and
real callback roots through native `Plot::component` / `component_with`,
including custom `layout.ComponentLayout`, authored guide callbacks and fixed
Output/Composite projection callbacks, without a Python shadow layout; a failed
attachment leaves existing components and roots unchanged.
`plot.get_components()` reads ordered `layout.PlotComponent` snapshot views
with read-only `side` and `gap`, `get_target()` returning `None`, `"all"`, a
`FacetCell` or a tuple of `PanelPath`s, plus `get_axis()`, `get_ticks()`,
`get_element()`, `get_placement()`, `get_image_asset()`, `get_output()`,
`get_composite()`, `get_drawn_element()`, `get_text()`, `get_text_panel()`,
`get_legend()`, `get_legend_group()`, `get_legend_entry()`,
`get_legend_symbol()`, `get_table()` and `get_grid_lines()`; `get_axis()` and `get_ticks()`
return only the matching selected declaration snapshot, and `get_placement()`
returns the isolated floating `Placement` snapshot or `None`. Passing a
view back to `plot.component(view)` reattaches it with its rail side/gap,
target, GridLines breaks and floating placement declaration preserved;
explicit `facet=` or `target=` replaces only the carried target, overriding
only `side` or `gap` keeps the other carried rail option, and giving both
overrides both; slots, callback roots and projection roots stay with their
original attachment. `plot.get_grid_lines()` still returns only gridline
declarations in order. Fixed Output/Composite readback keeps only the selected declaration's
projection roots and remains reusable after the source is released, including
its actual projection callbacks, while host-rendered frozen outputs retain only
their own effective projection roots. Rendered text/guide rails report
`LayoutRole.COMPONENT_RAIL` and their own `PanelPath`, which resolves their
exact `TextTarget` slots in the same operation. Callback roots stay alive
through Plot/Canvas owners, copies, readback views and snapshots, selected views
retain only their own roots, release with GC, and preserve native re-entrancy
and original Python exception behavior. Portable recipe capture rejects
floating components.

```python
from lichtung_plot import Element, scatter
from lichtung_plot.layout import BadgeLayout

rail = Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(BadgeLayout())
plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(rail, side="right", gap=4.0)
view = plot.get_components()[0]
assert view.side == "right" and view.gap == 4.0
copy = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(view)
```

Native `Table` declarations and detached `Cell` values attach through the same
`plot.component(..., side=..., gap=..., facet=...)` rail path; a detached cell
uses the native standalone one-cell table with weight tracks. Mounted tables
keep their exact cell values, sources, display overrides, spans, headers,
tracks, numeric formats and explicit or construction-default themes.
`plot.get_components()[i].get_table()` returns an isolated `Table` snapshot
(or `None` for other kinds), and reattaching the component view keeps its
side, gap, target and theme without replacing the source table. Table callback
roots stay alive through owners, copies, readback snapshots and
reattachment, and release on GC.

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
table_rail, cell_rail = host.get_components()
assert (table_rail.side, table_rail.gap) == ("bottom", 6.0)
readback = table_rail.get_table()
assert isinstance(readback, Table) and readback.table_shape() == (2, 2)
assert readback.column_header(0).value == "site"
assert readback.cell(0, 1).value == 3
assert readback.cell(0, 1).source == table.cell(0, 1).source
assert cell_rail.get_table().cell(0, 0).display == Text("All sites")
copy = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).component(table_rail)
assert copy.get_components()[0].get_table().cell(0, 1).value == 3
out = host.render()
assert "All sites" in out.encode("svg", preserve_text=True).decode()
```

`guides.Legend.groups([...])` stacks independent `LegendGroup` sections in one
panel. `plot.legend_content(prepend=..., append=..., edit=...)` and
`canvas.legend_content(...)` add ordered `LegendGroup` sections around the
automatic legend and apply ordered incremental `LegendEdit` operations against
the unedited baseline (one value or an ordered sequence per keyword), while
`replace=` replaces it with a nonempty group/reference or sequence and is
mutually exclusive with explicit incremental keywords; no arguments restore
automatic generation. Canvas content applies to the `Shared` legend and stays
dormant under `per_plot`/`hidden`. `get_legend_content()` returns a read-only
`guides.LegendContent` with `is_auto`, `is_replace`, `prepend_groups`,
`append_groups`, `edits` and `replace_groups` (`None` unless replacement);
returned groups, edits and edit items retain only their own callbacks, and
direct `LegendRef` items remain actual `LegendRef` values.
`guides.LegendRef.group(kind, *, field=None, fields=None, channel=None, target=None, unit=None, domain=None, owner=None)`
addresses native legend groups or members in `replace=` and `edit=` plans.
`kind` is one of `"entries"`, `"swatches"`, `"colorbar"` or `"alpha"`; raw
`field` and ordered `fields` are mutually exclusive; `channel` is a
`scales.ScaleChannel`; alpha `target` is `"point"`, `"line"` or `"fill"` and
`unit` is `"observation"`, `"series"`, `"aggregate"`, `"bin"` or `"single"`;
`domain` is a finite ordered `(min, max)` 2-tuple (honoring Python's numeric
protocol while rejecting non-tuples and bare Booleans) on `"colorbar"`
(`min <= max`) or continuous `"alpha"` (`min < max`, disallowed with
`.alpha_interval`), for example
`LegendRef.group("alpha", field="score", target="fill", unit="bin", domain=(0.0, 10.0))`
or `LegendRef.group("colorbar", field="temp", domain=(1.0, 9.0))`. `owner`
uses the same panel selector as `Legend.from_panel`—a panel name,
`(row, column)` pair or native `PanelPath` (preserving canonical free-panel
and facet paths; `None` adds no limiter)—for example
`LegendRef.group("entries", field="group", owner="left")`. Chain
`.entry(value)`, `.entry_pair(pairs)`, `.alpha_sample(raw)` or
`.alpha_interval(lo, hi)` to select a member. Read-only `kind`, `field_key`,
`fields_keys`, `channel_value`, `target_value`, `unit_value`, `domain_bounds`,
`owner_path`, `entry_value`, `entry_pairs`, `alpha_sample_value` and
`alpha_interval_bounds` mirror the native declaration, preserving raw
Boolean/integer/string/tuple keys and ordered field/key pairs. `replace=` accepts `LegendRef` mixed with
`LegendGroup`, and `LegendGroup.entries(...)` accepts `LegendEntry` mixed with
entry `LegendRef`. `guides.LegendAnchor.before(reference)` and
`.after(reference)` (read-only `reference`, `is_before`, `is_after`) with
`guides.LegendEdit.insert(anchor, items)`, `.remove(target)`,
`.move_to(target, anchor)`, `.update(target, *, label=None, symbol=None)` and
`.replace(target, item)` declare incremental edits on the same native rules,
exposing read-only `kind`, `target`, `anchor`, `items`, `item`, `label`
(preserving structured `Text`) and `symbol`. References require the owner's
automatic baseline: independent groups, panels, `Legend.groups` and incremental
`prepend=`/`append=` reject them, while hidden or dormant owners keep
structural validation without target lookup. `Canvas.panel` also accepts a standalone
`guides.LegendEntry` or bare `guides.LegendSymbol` directly through the native
entry/symbol guide path, without a synthetic group or implicit label, and
rejects image options. `composition.Placement` and `compose` accept
`Legend`, `LegendGroup` (including colorbars), `LegendEntry` and
`LegendSymbol` values directly, including Canvas reserved-slot placements for
authored groups. Automatic routes (`Legend.shared()` and
`Legend.from_panel(path)`) on an editable Canvas move the live whole effective
guide through `Canvas.panel(Placement(...))` (including `at`, `box` and
reserved `slot`) and the `at=`/`box=` shorthands, releasing the source's
automatic position and keeping its real theme, text roles, domains and
callbacks; duplicate claims fail before scientific preparation. For a PerPlot
`Legend.from_panel(path)` route, replacing a grid provider at the same
still-resolving anchor (`panel(name, replacement, overwrite=True)`) rebinds the
route to the replacement and renders its new guide once; replacing or removing
a Free provider through `replace_free_panel`/`remove_free_panels` rejects
atomically while the route depends on it, and removing route and provider
together is atomic. `Legend.shared()` is a Canvas-level route, not tied to one
provider, so replacing a contributing grid panel recomputes the Shared guide.
Replacing or removing the destination restores automatic placement.
`Legend.source` returns that Legend declaration's own original selector
(including names, not necessarily canonical); `free_panels()` exposes only
`FreePanel(name, path, rect)`, with `rect=None` for floating placements, and
does not read back the route or `Placement` declaration. Frozen-base
`Placement`, `compose`, `Output.compose` and `Composite.compose` copy the
base's effective legend following the same native canonical-owner, root-Shared,
Marginal/inset, reflow and callback-release rules; chained copies accumulate
effective occurrences (for example 2→3→4) without rerunning callbacks. Flat
`ImageAsset` bases still reject automatic routes; recipes reject authored or
routed guide placements.
`guides.LegendSymbol.image(asset, *, fit="contain", position="center", key_size="native")` wraps a `composition.ImageAsset` directly without creating
an intermediate image or reading a path. `fit` and `position` follow the fixed
image `ObjectFit` and `PositionInput` rules; `key_size` accepts "native",
"intrinsic" (requiring complete intrinsic CSS dimensions) or a positive
finite CSS-pixel (width, height) pair, rejecting bool, non-finite, wrong-shape
and string-as-sequence values. Visible image ink reports a `GuideHit` with
kind == "image", real `section`, `index` and `part`, and `None` for color,
outline and other inapplicable fields.
`guides.LegendSymbol.build(callback, *, fit="contain", position="center",
key_size="native")` builds one local key from a no-argument callback returning
an `Element`; each effective operation invokes the callback once per declaration
identity, preserves original Python exceptions and permits retry, and visible
ink reports `kind == "custom"` with real `section`, `index` and `part` and
`None` color/outline.
`guides.LegendGroup.colorbar(scale, *, domain=None, title=None,
format=None, orientation="vertical")` can supply `domain=ColorDomain(...)` for
an automatic scale without data; the original scale stays unchanged. An
existing domain accepts omission or exact equality without rerunning
normalization callbacks, and a conflict raises `DataError` immediately; only
a domainless scale runs native domain validation inside a callback-preserving
operation frame. `scales.AlphaMapping.linear/log10/categorical/threshold` and
`continuous(domain, evaluated_or_mapper, *, samples=())` build validated
standalone alpha declarations: the table form does not interpolate, while the
callable form eagerly evaluates sorted distinct domain/sample coordinates once
without retaining the mapper. `guides.LegendGroup.alpha(mapping, symbol, *,
component=None, title=None, examples=None, format=None)` explains that mapping
with an explicit multi-part `component` when needed; formatter callbacks are
retained and run only during preparation.

Theme, Text, numeric policies and other configuration values are immutable;
derive them with keyword-only `.copy_with(...)`, then replace the complete parent
value rather than mutating a nested handle. Omission retains a field. `None` clears
only where that API admits clearing: it is not a universal reset. For text-taking
owner methods, omitted `style`/`layout` preserve instructions; explicit `None`
clears the corresponding local instruction and allows owner/Theme defaults again.

Each Plot/Canvas terminal starts a fresh render operation and does not consume its
configuration on success or failure. An `Output` instead shares one immutable
frozen scene: publishing it again does not repeat callbacks, statistics or layout.
The examples below publish outlined SVG first, then preserve-text SVG and PNG
preview from that same Output. Existing [font, error and publication rules](#output)
still apply; neither the binding nor the gallery downloads fonts.

Foreign lookup and Python callbacks run outside owner borrows. A pending original
Python exception is not replaced by a later native or stale-candidate error.
Successful preparation still cannot overwrite an edit made by reentrant Python.
These lifecycle rules are not a promise of free-threaded interpreter support.

### Numeric policies and callback slots

Use complete `NumericFormat`, `NumericPrecision`, unit/locale/factor policies and
`TickGeneration` locators rather than converting coordinates to formatted strings.
`NumericFormat.from_specifier(...)` compiles a display policy, not a data transform.
Theme and Text use the same native appearance and instruction ownership described
under [themes](#themes) and [text](#text).

Persistent callbacks attach to independent slots. `numeric_format(format,
target=...)` addresses x/y major and minor ticks, secondary and floating axis
ticks, Matrix variable ticks, color, size, width and alpha guide labels, Heatmap
values, Coefficient estimate labels and Waterfall totals; the specialized setters
use the same slots. Tick generation callbacks attach to x/y axes, and
`TimeTicks` callbacks to temporal axes. Callback contexts and nested views are valid only
during that invocation. Copies retain unedited callback identity; a new terminal
may invoke callbacks again, while frozen Output publication does not.

### Alpha, independent observations and supplied results

Alpha is a finite opacity coefficient in `[0,1]`. Native list/tuple members and
foreign numeric variables use that same range, rejecting booleans and missing values.
Use `point_alpha(fixed=0.5)` for one fixed paint, `point_alpha(values)` for
observations, `single=` to broadcast one actual bound value and `point_alpha(None)`
to reset. Line and fill scopes use their corresponding setters.
Use `Wide.cells(values)` for expanded cells, `Wide.columns()` for generated
category/series/facet identities, and `Alpha.keyed/columns/bins` for independent
alpha bindings. Supply exactly one of `linear`, `log10`, `threshold`,
`continuous` or `categories` for a map. Keys use raw identities rather than
display aliases.
Alpha mappers run at binding time after foreign loans end; they are not stored as
a persistent callback. Alpha does not filter observations, alter values or
change scientific membership. See the [coverage example](#python-alpha).

Name a whole Scatter or ordinary Line with `series_key`. For example,
`model.series_key("Fit")` adds a legend entry alongside the model's mapped
keys. `model.get_series_key()` returns `Text("Fit")`. A native `Text` keeps
its full tree. `False` hides the series entry; `None` restores the automatic
policy. Readback returns `False` and `None` respectively.

`host.overlay(model)` inherits the request. `host.overlay(model, key=None)`
clears the name for this attachment only. Use `key=False` to suppress the
attached primary's automatic keys or `key="Prediction"` to replace its
discrete entries. The same rule applies to `host.add(layer)` for a layer
read from a plot. Independent point-layer entries keep their own labels.

Use `plot.labels_at(col["equation"], syntax="math")` on a Scatter to import a
string column as formulas. Omit `syntax` for literal strings. A list such as
`[Text.math("x_1"), "control", None]` keeps the formula, the literal and a
point without a label. Supply one entry per original observation. Read
`plot.data(DataRole.LABELS).value` for the captured column: strings stay
strings, while a mixed list yields `TextValues` with nullable Text entries.

On a Line, `line.point_layer(samples, x="t", y="v", labels_at=col["eq"],
label_syntax="math", label_alpha=0.8)` uses only the rows and fields of
`samples`. `label_layout`, `label_color` and `label_alpha` override label
appearance independently of marker paint. Use `labels=` alone for the
original literal category binding. `line.read_element(line.element_ref(0))`
reads the first added layer; call `values(DataRole.LABELS)` for its input
and `get_point_labels()` for its explicit options.

A Full recipe saves the label request and selector. Supply the replacement
values in the same order as the new coordinates and row IDs, including
missing slots. For example, to move row 904 to the front and reuse the
rebuilt text column:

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

Check `recipe.bindings()` for names and each requirement’s `value_type`.
A `category` binding takes original strings, parsed only under the saved
`syntax`. For a selected table field, supply the new table with the same
field key. A `text_values` binding takes `TextValues` or a list or tuple
containing at least one `Text`. Strings in this replacement become literal
`Text`; use `Text.from_markup` for explicit imports. The recipe never
reparses a native tree or converts it to a category. For direct Line point
layers, supply `points_labels_at` alongside `points_x` and `points_y`.

Line `point_layer(data=None, *, x, y, ...)` binds independent points, with optional
labels, Color, radius, opacity coefficients and complete-layer legend Text instructions.
Optional `None` is absent, except explicit legend style/layout `None` clears that
instruction; an instruction without a legend label is incomplete.
Bar/HorizontalBar instead require category/value, with optional complete Color,
positive radius and positioned series: no point labels, legend, layout or independent
alpha parameter. A layer's count and source do not inherit the primary plot's.
Their omitted point paint/radius follow the effective theme. Numeric reference
guides also allow independent optional color, width and pattern overrides;
off-window finite geometry is clipped without changing the data window.

On a faceted host, `point_layer` accepts the same mutually exclusive routing
keywords as overlays: `facet=` selects one original panel or typed crossed
address (with `FacetKey.raw(...)` / `FacetCell.single(...)` for one tuple key),
`target="all"` broadcasts, and `target=path` or a non-empty path sequence
selects actual panels. `split="site"` binds each point from this point layer's
own source column, `split=["A", "B", "A"]` supplies direct keys, and
`split_row=` with `split_column=` (both required) does the crossed form; split
never reads the host plot's fields. `facet`/`target`, `split`, and paired
`split_row`/`split_column` are mutually exclusive. Binding validates the
route against the live host before appending, so wrong keys, dimensions,
lengths, nulls or empty intersections leave the plot unchanged. Read the
route through `layer.get_point_target()` (`None`, `"all"`, a `FacetCell` or a
tuple of `PanelPath`s) and `layer.get_point_split()` (`FacetBinding.get_wrap()`
or `get_grid()`); `DataRole.SPLIT`/`FACET_COLUMN` expose the same sources, and
Full recipes rebind the point layer's own target/split fields.

On a faceted Plot or `Faceted` root,
`text_annotation(position, text, *, facet=None, target=None, ...)` and all six
numeric `guide_*` methods use the same routing keywords: `facet=` selects one
original key (including a literal `"all"`), `target="all"` explicitly
broadcasts, `target=path` or a non-empty path sequence selects actual panels,
and `target=layout.PanelSelection` re-resolves the rule on the current receiver
snapshot. `PlotTextAnnotation(position, text, facet=..., target=...)` (or
`.facet(...)` / `.target(...)`) declares a reusable note destination; an
independent declaration with a `PanelSelection` stores no owner and resolves
when applied. `get_target()` and
`layer.get_annotation_target()` read it back as `None`, `"all"`, a `FacetCell`,
a tuple of `PanelPath`s, or a `PanelSelection`. Supplying `facet` or `target`
together with a predeclared `PlotTextAnnotation` is rejected instead of
changing its target. Each append validates the destination with the native
annotation or guide check before committing, so wrong keys or dimensions,
non-panel paths and an omitted faceted destination report an error and leave
the plot unchanged; `Faceted` validates every target before installing the
whole batch, keeps parent annotations through `replace_panel`, and excludes
them from `get_panel`. Reentrant Python conversions during numeric or path
iteration preserve inner plot edits, propagate the original exception, and do
not commit the rejected outer edit.

See [distribution units](#distribution-units) to declare the unit of samples or bin
edges with `x_unit` and read `stat_result()` in the target unit. You can pass
existing `NumericValues` as `samples`, `value` or numeric columns of supplied
geometry. They retain their units.

For supplied histograms use `histogram(data, bin_lower=..., bin_upper=...,
bin_height=..., bin_stat="density")`. Optional KDE and rug columns have their
own `kde_data` and `rug_data` source arguments; without a source they take
direct values. `get_geometry()` reads the original bin values, statistic,
scientific dimension names and any actual auxiliary components.

Attached results belong to Bar, HorizontalBar and Coefficient. Pairwise results
belong to Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Violin and
Raincloud. Use `significance_attached` or `significance_pairwise` with optional
`data` (positional or keyword): omission uses the main source, a supplied table
uses its own columns, and explicit `None` accepts direct values only.
Targets are ordinary categorical variables, optional category/series pairs, or
explicit `target_value`/`left_value`/`right_value` literals. Only explicit literal
branches set scalar flags; an ordinary length-one target is still a vector.
`facet` selects a literal raw level or grid pair; `split` binds a per-result
facet variable, or `split_row` and `split_column` bind both grid dimensions.
Only one of these scope forms may be supplied.

Marks are numeric `marks` with mapping omitted, categorical `marks` with explicit
`mapping`, or literal `mark` with both omitted. Literal marks are p-values or
`ns`/one through four stars. `mapping=None` is invalid; ordered duplicate mapping
pairs remain available for native consumed-key validation. Target/facet values are
raw levels, not semantic-field lookup keys or display aliases. Results have their
own count; native producers retain binding, broadcasting and preflight validation
stages. The caller supplies tests and adjustments: the renderer computes neither.

`elements.SignificanceLayout` is an immutable local policy for supplied pairwise
comparisons, constructed with keyword-only `placement` (`"inside"` default or
`"outside"`), `order` (`"anchor"` default or `"span_ascending"`), `hide_ns=False`
and optional finite nonnegative CSS-pixel `step_px`/`tick_height_px`
(`None` inherits the panel theme). `copy_with(...)` derives another value and
`get_placement()/get_order()/get_hide_ns()/get_step_px()/get_tick_height_px()`
read the declared overrides without evaluating shelves. Pairwise families
(Bar, HorizontalBar, StackedBar, StackedHorizontalBar, Boxplot, Violin and
Raincloud) accept `plot.significance_layout(layout)` and copy the value into
their owning primary layer; `None` clears the local policy and restores the
theme and original anchor order. Other families reject this edit in the exact
class declarations and at the native capability boundary.
`plot.get_significance_layout()` reads the declaration or `None`, while a
`Layer` snapshot from `read_element(...)` exposes `get_significance_layout()`
and its original `get_significance()`. `"outside"` reserves a measured outer
band beyond the increasing value edge without expanding a fixed data window;
`"inside"` keeps automatic data-limit expansion. `order="span_ascending"` packs
by actual projected span before the fallback order, and `hide_ns=True` omits
only supplied results displaying as `ns` without removing their declaration,
batch, slot or facet identity. Caller-supplied result values, series targets and
source bindings stay unchanged.

`Output.layout_report()` exposes each `LayoutNode.significance` as a tuple of
immutable `SignificanceComparison` records in original annotation order:
`source_index` is the original slot including hidden entries, `placement` is
`"inside"` or `"outside"`, `is_hidden` reports suppression, `level` is the
zero-based shelf nearest the data, and `line`/`tips` give the two canonical
top-down CSS-pixel endpoints or `None` when hidden. Full and Style recipes
retain `significance_layout`; applying a Style recipe replaces the local
presentation policy without replacing supplied results or source bindings.

```python
from lichtung_plot.elements import SignificanceLayout

p.significance_pairwise(pairs, left="a", right="b", left_series="sa",
                        right_series="sb", marks="p_adj").significance_layout(
    SignificanceLayout(placement="outside", order="span_ascending",
                       hide_ns=True, step_px=14, tick_height_px=4)
)
p.significance_layout(None)  # restore theme geometry and anchor order
```

### Complete Python reference programs

These examples use the four supported input routes with one native renderer,
not an additional plotting backend.
With the installed interpreter selected as in [building](#build-docs), run, for
example, `"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py`
from the workspace root. No argument writes into the working directory; one
optional directory redirects output. The complete sources below include input
construction, composition and all three publications.

<a id="python-inputs"></a>
### One assay through four input routes

[简体中文](../zh-CN/index.html#python-inputs)

![The same synthetic assay through native Python, NumPy, pandas and eager Polars](gallery/python-inputs/four_inputs.svg)

All four panels bind the same time, response and cohort values. The NumPy route
selects positional columns; pandas and Polars select named fields. The unbound
pandas Decimal and Polars Struct columns demonstrate that binding selected
variables does not convert an entire table. This is one input-transport comparison,
not a family-by-provider matrix. Each panel labels the same units.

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
supplied illustrative bounds, not a sample-derived confidence calculation. Forest
marks an unavailable estimate with an explicit status, rather than inferring it
from nulls. Heatmap highlights are independent Boolean data, not a filter on cells.
All four panels use synthetic values and label their quantities.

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

The Scatter mapper converts supplied coverage classes into opacity coefficients; the Heatmap
uses a native linear map of supplied coverage fractions. Signal values and color
remain separate from coverage. Neither representation claims statistical
confidence, removes an observation or changes its value.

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
illustrative: the renderer does not fit the trend, calculate a test or adjust p-values.

```python
{{#include ../../../../bindings/python/examples/supplied_results.py:example}}
```

[Complete source](examples/lichtung-plot-python/supplied_results.py) ·
[Full-size SVG](gallery/python-results/supplied-results.svg) ·
[Selectable-text SVG](gallery/python-results/supplied-results-text.svg) ·
[PNG preview](gallery/python-results/supplied-results-preview.png) ·
[Python interface](#python) · [Back to gallery](#gallery)
