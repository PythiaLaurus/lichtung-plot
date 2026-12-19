# Lichtung Plot for Python

This package provides all 25 plot families from native Python, NumPy, pandas and
eager Polars inputs, with exact-family configuration and the reusable
Plot/Canvas/Output lifecycle, complete native alpha scopes, independent point
layers and caller-supplied significance results.

```python
from lichtung_plot import Canvas, Text, Theme, scatter

plot = scatter(x=[0.0, 1.0, 2.0], y=[1.0, 3.0, 2.0])
plot.title(Text("Synthetic observations")).theme(Theme.publication())
canvas = Canvas.grid(1, 1).panel(0, 0, plot)
output = canvas.svg("observations")
output.png_preview("observations-preview")
plot.title("A later independent edit")
```

The root holds the construction functions and common values. Import
specialized configuration and return types from their functional modules:

```python
from lichtung_plot.plots import Scatter
from lichtung_plot.scales import CategoricalColorScale
from lichtung_plot.text import TextLayout
from lichtung_plot.theme import TextTheme
from lichtung_plot.formatting import NumericSetContext
```

## Inputs

`data` is the only positional argument. Variables are keyword-only and may mix
direct lists/tuples, arrays and Series with source selectors:

```python
from lichtung_plot import col, cols, scatter

plot = scatter(frame, x=col["Time"], y=cols["Control", "Treated"])
plot.x_label("Time (hours)")
```

`frame` can be a pandas or eager Polars DataFrame; a two-dimensional NumPy source
uses positional columns, for example `col[0]` and `cols[1, 2]`. `col[...]` selects
one variable; `cols[...]` selects a nonempty ordered collection, even with one
column. Positional selectors admit negative indices and signed-step slices, but
never clip out-of-range bounds. pandas keys are exact complete hashable labels,
not expressions or stringified identities. Bare lists/tuples always mean data.

Scatter preserves actual `x` for multiple y variables. Use
`scatter(frame, y=cols["Control", "Treated"], by_row_position=True)` to request row x,
or `scatter(frame, by_row_position=True, numeric_only=True)` for explicit numeric
discovery. These modes do not infer x or source IDs from a DataFrame index.

`line_path(x=..., y=...)` connects a single path in input order, retaining
repeated x coordinates. For independent paths supply the actual `group=`
variable. Ordinary `line` keeps its increasing-x and unique-x-per-series
rules. Use `show_markers(False)` to hide the existing path or line markers.

Numeric coordinates admit supported primitive numeric data and nulls, not bools.
Categorical `hue` accepts strings/nulls at construction or through `.hue(...)`.
NumPy strided/reversed views and MaskedArray inputs retain logical order and
validity; a true NumPy mask means missing. pandas nullable columns retain their
available null/NaN distinction. Dates, timezone-aware datetimes and durations
bind as exact temporal coordinates from native Python values and NumPy, pandas or
Polars data; naive datetimes, including NumPy `datetime64`, are rejected rather
than assigned a zone. Decimal/nested observations and NumPy object arrays require
an explicit upstream projection. pandas object columns are admitted only as
string/null categories. Unbound columns are not materialized
merely because they belong to a source.

Each binding snapshots its observations. A retained main `data` source supplies
fresh lookup for later `.hue(...)` or `.source_rows(...)`, without refreshing old
x/y. Direct Series and independent DataFrames do not install an implicit parent
source. Copies retain their own real source/key references; Canvas captures only
native configuration and callback roots. The binding cannot make cycles hidden
inside foreign non-GC-traversed storage collectable.

Input providers are optional and imported only when used. The current eager
Polars bridge requires `polars==1.41.2` with `polars-runtime-32==1.41.2`, using its
public Arrow C stream without PyArrow. Other provider/platform combinations
require their own compatibility verification.
`examples/four_inputs.py` demonstrates all four routes.

Constructor overloads cover supplied estimates, Histogram/Raincloud
geometry, wide/grid inputs and explicit discovery; see the shipped declarations
listed below. Applicable families expose data-channel and facet edits without
refreshing earlier snapshots. Display labels do not change
scientific keys. Matrix and generic faceted plots require standalone publication;
they cannot be nested inside Canvas.

For `facet_series` and portable `facet_map` owners, use
`target.apply_style(source.get_recipe(scope="style"))` or
`target.apply_style(Recipe.read(path).style())`. The latter projects a Full
recipe without supplying its data. Mapped styles follow the receiving draw
through `source_rows` and subsequent `facet_margins` calls. Function draws
raise a declaration-path error without running the callback. See “Faceted
Full Recipes” in `specs/09_DATA_ADAPTERS.md` for role and key matching.

Faceted controls are live on both `Plot` and `Faceted`:
`facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")` updates track
sizing and returns the same receiver, while `get_facet_space()` reads the
current mode back. `facet_empty("drop" | "keep")` retains or omits unobserved
grid crossings and returns the same receiver; `get_facet_empty()` reads the
current `"drop"` or `"keep"` mode back. `Plot.facet_shrink(bool)` selects
output/geometry or
raw-sample position training using strict Python `bool` values only (ints,
`None`, strings and arbitrary truthy objects raise `TypeError` without changing
state); `get_facet_shrink()` returns `None` until declared, then `True` or
`False`.

For already computed histograms, supply `bin_lower`, `bin_upper`,
`bin_height` and `bin_stat` (count, probability or density). KDE and rug
are independent optional components: use `kde_x/kde_y` and
`rug_x/rug_baseline/rug_top` with their own `kde_data` and `rug_data`
if selecting fields. Without an auxiliary source, those components require
direct values. `get_geometry()` reads owned original components; use
`value_dimension` and `height_dimension` to override scientific names
independently of display labels.

For rectangular heatmaps, `y_labels` accepts literal labels or a bound
categorical column. `highlight_cells` accepts a flat cell-aligned Boolean
variable or a matching rectangle; true adds a highlight outline and keeps the
underlying value visible.

Configuration methods mutate and return the same owner. Use `.copy()` for an
independent configuration. Canvas captures the Plot's native configuration at
insertion, without keeping the external Python Plot alive. `panel` takes
keyword-only `row_span`, `column_span` and `overwrite`; overwrite removes entire
intersecting owners, not just the covered cells.

`Canvas.split(*, x_cuts=(), y_cuts=())` returns an ordinary `Canvas` grid cut at
an ordered `Sequence` of CSS-pixel numbers (excluding bool) or
`layout.PositionComponent` values (`fraction(f)`, `percent(v)`, `px(v)` or
`PositionComponent(fraction, offset)`), retaining CSS-pixel values and explicit
fractions in declaration order. `get_x_cuts()` and `get_y_cuts()` return
`PositionComponent` tuples whose `get_fraction()` and `get_offset()` read the
declaration. Split canvases follow the same default-theme, panel, copy,
overwrite and grid-gap rules as `Canvas.grid`; out-of-bounds, coincident or
inverted cuts fail rather than being sorted or ignored. Unlike an ordinary
grid, `Full` and `Layout` recipe capture reject split canvases (including
placements and composition plans carrying cuts), while `Style` capture and
`apply_style` preserve the declared cuts.

`Canvas.column_track(index, size)` and `row_track` assign immutable native
`layout.TrackSize` declarations (`natural()`, `fixed(css_px)`, `weight(w)`,
`minmax(min_px, max_px)` or `aspect(opposite_index, width_per_height)`).
`aspect` sizes the track exactly from one opposite-axis track at
`opposite_index` (column width from settled row height times the ratio; row
height from settled column width divided by the ratio; gaps and gutters are
excluded; the ratio must be finite and positive). `get_column_track` /
`get_row_track` return the declaration or `None`, and `clear_column_track` /
`clear_row_track` restore ordinary allocation. Track setters and clears return
the same Canvas, remain isolated across `.copy()` and nested snapshots, and
reject invalid values, indices, booleans and split cut conflicts through the
native error protocol.

`Canvas.align(axis, panels, *, box="plot_area", edges="both")` aligns the
selected physical edges, centers, or Y text baselines of direct sibling panels
on that Canvas level and returns the same Canvas; `panels` accepts an iterable
of names, `(row, column)` anchors or canonical `PanelPath` selectors.
`box="plot_area"` targets the actual scientific plot areas of direct sibling
Plots; `box="allocated"` targets the boxes assigned to direct filled grid
anchors or free panels, including text, elements, axes, images and nested
Canvases, before child measurement. `edges` accepts `"both"`, `"start"`, `"end"`,
`"center"` or `"baseline"` using physical CSS directions (`start` is left/top,
`end` is right/bottom, independent of reversed axes). `"baseline"` aligns actual
first horizontal text baselines and is accepted only with primary `"y"` and
`box="allocated"`; X, `"plot_area"` and members without a real horizontal
baseline reject natively, without implicitly changing `box`. `alignments()`
returns immutable `layout.AlignmentGroup(axis, panels, box, edges)` NamedTuple
values in declaration order, with canonical `PanelPath` tuples, `"x"`/`"y"`
axis, the native `"plot_area"` or `"allocated"` box and the native edges option
(including `"baseline"`). `clear_alignments()` / `clear_alignment(axis)` return
the same Canvas. Invalid options, selectors, duplicate addresses, fewer than
two members and cross-level targets reject without changing the configuration,
as do non-Plot `"plot_area"` targets; layout fails if an allocated target cannot
satisfy its hard minimum or a selected baseline is missing or cannot fit.
Alignment changes geometry only, leaving domains, ticks and labels independent;
Python performs argument conversion before borrowing the owner so re-entrant
edits are retained and failed batches commit nothing.

`Canvas.range_group(axis, panels, *, mode="domain")` shares a scientific axis
across plots and returns the same Canvas. `axis` accepts `"x"`, `"y"` or an
`AxisRef` for a primary or compatible secondary axis, and `panels` accepts an
iterable of direct names, `(row, column)` anchors or canonical `PanelPath`
selectors. A complete `PanelPath` may descend through nested Grid, Split and
Free mounts to a Plot; repeated mounts and nested levels stay independent unless
explicitly grouped, and aliases to one occurrence reject. Direct anchors may
precede placement, but final members must be configured Plots. `mode="domain"`
shares one raw scientific window while each member keeps its own transform,
direction and ticks, with consistent explicit windows taking priority.
`mode="ticks"` additionally requires compatible scales, breaks, direction, units
and temporal display zones and shares major/minor tick positions and formatting
from one plan at the tightest actual plot-area span; explicit tick declarations
combine or conflict before callbacks. `clear_range_group(axis=None)` returns the
same Canvas and removes only groups declared by that receiver, keeping other
axes and nested Canvas declarations intact. Removing or replacing a mount or
Plot required by a tree group rejects atomically. Invalid range-group
declarations (axes, modes, selectors, duplicate members, overlapping groups,
covered cells and container endpoints) reject without changing the Canvas;
Python converts the selector batch before borrowing the owner, so original
exceptions propagate and failed calls commit nothing.

`Canvas.free()` creates a gridless canvas; place panels with
`panel(item, *, rect, name=None)` using a bare fractional
`(left, top, width, height)` tuple or `layout.LayoutRect.fraction(...)` /
`.pixels(...)`, or use the native `Placement` shorthand
`panel(item, *, at=… | box=…, name=None)`. `at` accepts a bare CSS-pixel point
or `PlacePoint`; `box` accepts a CSS-pixel rectangle, `RectRef` or
`BoxTarget`. Both shorthands reuse `Placement`'s real placement options, and
`panel(placement, name=...)` registers a complete `Placement`. `rect`, `at`,
`box` and a complete `Placement` are mutually exclusive; duplicate targets or
conflicting options reject even with explicit default values. `free_panels()`
returns `layout.FreePanel` values in current paint order with their canonical
`PanelPath`, optional name and optional declared `LayoutRect` (`None` for
placement free items); `get_rect(path)` reads a declaration and
`set_rect(path, new_rect)` returns the same Canvas for LayoutRect declarations.
`move_free_panels(targets, /, *, before=None, after=None, to=None)` reorders
direct free panels in stable paint order; `targets` accepts one
`PanelPath`/name or an iterable of them, and exactly one of `before=`/`after=`
(a free-panel path or name) or `to="above"|"below"` is required. Invalid,
cross-level, duplicate or in-batch anchors fail atomically. `remove_free_panels(targets, /)`
removes direct free panels atomically without reusing canonical identities, and
`replace_free_panel(path, item, /)` replaces one panel's content or complete
`Placement` declaration while preserving its canonical path, name and
declaration and invalidating old element references. All three return the same
Canvas; replacement accepts the same content forms as free placement, and all
three synchronize callback roots by canonical owner path: affected roots retire
immediately while untouched siblings, copies and previously frozen outputs keep
their independent roots. Free panels coexist with grid/split panels; use
`RectRef.panel(path)` with `layout_report()` for the frozen measured `Rect`,
distinct from the authored rectangle. Existing grid panel forms, named templates
and image options remain; mixed keywords and invalid rects, names, shapes,
booleans, non-finite/non-positive values and unknown set paths fail explicitly.

`canvas.subgrid(row, column, child, *, row_span=1, column_span=1)` nests a
child `Canvas` at a grid anchor and returns the same Canvas; `canvas.panel`
accepts a child `Canvas` in the same grid, spanning, named/overwrite and
free-`rect` forms as `Plot` while rejecting image options. Insertion snapshots
the child's current declarations, callback roots and projection roots without
a live alias; copies, overwrites, GC, re-entrant edits and failures stay
independent and atomic, and frozen outputs retain only effective custom
projection roots. Use complete prefixed `PanelPath` values for nested
`layout_report`, `text_metrics`, picking and `project`/`unproject`, and
`RectRef.slot(row, column, *, owner=None)` (`PanelPath | tuple[int, int] | str`,
defaulting to root) to bind nested reserved/vacant slot anchors across
`layout_report().rect(...)`, `Placement(..., slot=/box=)`,
`Canvas.panel(Placement)` and `Output.compose`. Nested Canvas levels support
standalone axes, borrowed axes, Plot `GridLines` and local `Element` rail
components, fixed images and frozen content through the same native pipeline.
Single-step borrowed names resolve only within their declaring level (use a multi-step `PanelPath` to borrow
downward), and nested fixed images or frozen content keep their own frame
without exposing the old image's internal axes or projections. See
`specs/05_LAYOUT_SYSTEM.md` for the shared nested-Canvas contract and remaining
explicit restrictions.

`plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)` snapshots
another exact-family `Plot` into this plot's final scientific plotting area and
returns the same parent `Plot`. A bare `(left, top, width, height)` tuple is a
fraction of the parent's final plotting area; `layout.LayoutRect.pixels(...)` is
explicit CSS pixels (and `LayoutRect.fraction(...)` is explicit fractions). A
faceted parent requires `facet` (one literal raw or crossed facet key;
`facet="all"` addresses a literal key named `"all"`, never broadcast) or
`target` (`"all"` broadcast, one `PanelPath`, a `PanelSelection`, or a sequence
of `PanelPath` values); the keywords are mutually exclusive, explicit targets
must name occupied panels, and Matrix/Marginal parents or children and recipe
export reject insets. `connectors=True` joins the source frame to the inset;
without `source_window`, the native foundation infers the parent frame from the
child's actual final window only when both axes correspond. Pass
`coordinates.AxisWindow2D(x=(lo, hi), y=(lo, hi))` as `source_window` to mark
an explicit parent-data region without changing the child window; its typed
numeric, date, instant and duration bounds, read-only `x`/`y` getters and
validation reuse native axis-value parsing (preserving nanoseconds, timezone
metadata and fold). Each selected child lives at
`PanelPath.root().facet(key).inset(index)` (or `PanelPath.root().inset(index)` on
a single-panel parent) with recursively nested `.inset(...)` steps in
declaration order; a broadcast mounts independent occurrences at every occupied
panel, and `PanelPath.inset(index)` accepts `SupportsIndex` under the existing
nonnegative logical-index protocol. Child text metrics/outlines, elements and
edits, projections, picking, nested insets and repeated Canvas mounts resolve
through each actual `PanelPath`. Attachment snapshots the receiver before
arbitrary rect/target conversions and `PanelSelection` resolution (which may
re-enter and edit it) and snapshots child configuration and callback/projection
roots without keeping the external child Plot alive; per-panel edits and GC
retire only their own occurrence roots, fresh split replacement recreates roots
from the retained base child while display reordering keeps existing edits,
nested Canvas mounts and repeated mounts clone independent prefixed roots, stale
commits fail atomically, original Python exceptions propagate, and frozen
outputs retain only effective custom projection roots.

`Element.group(children).layout(layout)` attaches a responsive layout to a
standalone local `Canvas` group (grid, split or free panel) or a root `Element`
group attached as a Plot component rail using built-in
`layout.BadgeLayout()` or any user object implementing the
`layout.ComponentLayout` protocol (`intrinsic(ctx) -> Requirements`,
`measure(ctx, constraints) -> ComponentPlan | ComponentFitMiss`). Contexts are
valid only for that synchronous invocation on the originating thread, produce
real native plans and addressed fit misses without Python re-simulation,
preserve original Python exceptions, release on replacement/overwrite and are
never retained or re-invoked by frozen `Output` or `PickFrame`. A responsive
group can directly contain another responsive group. Put a label directly in
the layout to let it wrap, or group it with an icon in an ordinary group to
keep their positions fixed. An ordinary group cannot host a responsive layout
on a descendant. A path label on its own `Path2D` with `transform="local"`
moves as a fixed drawing in a responsive group or on a Plot rail.
Plot layers/overlays, `LegendSymbol.build`
and recipes do not support responsive layouts.

`with Theme.context(theme): ...` sets the default for new figures in that
Python context. Each new figure captures it before calling user input converters.
A new asyncio task inherits the context at task creation. `asyncio.to_thread`
propagates the context when its coroutine runs. For a thread pool, use
`copy_context().run` from `contextvars` when you need explicit propagation.
Plot, Canvas and Faceted expose separate `theme` and `default_theme` slots
with matching getters; either can be cleared using `None`. A child without an
explicit theme inherits its parent's effective theme before considering its
own default. Copying and publishing use the already captured configuration.

Plot/Canvas `preflight()` validates without publishing; `render()` freezes a scene
without writing a file. Each direct SVG or PNG terminal creates a new render
operation. Publish an existing `Output` to reuse its frozen scene instead.
Use `svg(path, preserve_text=True)` to retain text and
`png(path, dpi=300)`, `png(path, width=960)`, `png(path, height=480)` or
`png(path, scale=1)` to choose one sizing policy. The default PNG is 300 DPI;
`png_preview(path)` uses source sizing without density metadata. All PNG calls
accept the compression preset through `png(..., compression=...)`, except the
source-sized preview shortcut, which uses balanced compression.
Publication failures preserve
the configuration and earlier outputs. Only installed fonts are used; installation
does not download or provision fonts.

Native scientific/rendering semantics and Rust adapter behavior are defined at
the workspace root in `specs/02_RENDERING_CONTRACT.md` and
`specs/09_DATA_ADAPTERS.md`. Exact Python constructor overloads, value fields and
capability-gated methods are declared in `python/lichtung_plot/__init__.py`,
`python/lichtung_plot/_owners.py` and `python/lichtung_plot/_native.pyi`.
These declarations also ship in the installed package.

## Immutable configuration

Theme exposes all eight native components and their nested paint, geometry,
spacing, typography and palette values. TextLayout exposes all thirteen authored
instructions. Appearance and text values are immutable;
Labels and numeric policies are separate. Complete owning numeric policies,
locators, five statistical policies, six family appearance policies and two
opaque text-position values are available.

| Value | Read-only fields |
| --- | --- |
| `Theme` | `typography`, `surfaces`, `axes`, `legend`, `composition`, `marks`, `annotations`, `color_scales`. |
| `TextTheme` | `family` (ordered list), `color`, `font_size`, `weight`, `line_height`. |
| `Text` | `source`, `parts`, `markup_source`, `alt`, `style`, `layout`, `math_style`, `display`, `macros`. |
| `TextRun` | `kind`, `source`, `syntax`, `children`, `alt`, `style`, `math_style`, `display`, `macros`, base and named scripts. |
| `TextLayout` | Optional `alignment`, `fit_priority`, `direction`, `rotation_mode`, `offset`, `bounds`, `wrapping`, `overlap`, `fit`, `orientation`, `anchor`, `overflow`, `visibility`. |
| `TextOffset` / `TextBounds` | `dx`, `dy`, `frame` / optional `max_width`, `max_height`, `max_lines`. |
| `TextMetrics` | `lines`, `line_count`, `is_hidden`, `logical_bounds`, `ink_bounds`, `width`, `height`, `first_baseline`, `last_baseline`, `font_size`, `page_logical_bounds`, `page_ink_bounds`, `visible_bounds`. |
| `TextLineMetrics` | `advance`, `logical_bounds`, `ink_bounds`, `baseline`, `page_baseline`. |
| `NumericFormat` | `notation`, `precision`, `decimal_scale`, `prefix`, `suffix`, `negative_zero`, `trailing_zeros`. |
| `TickGeneration` | `is_automatic`, `is_function`, `target_count`, `maximum_count`, `additive_step`, `decade_step`, `interval_parameters`, `multiplicative_parameters`. |
| `NumericLabels` / `TickPositions` | `labels`, optional `explanation` / `kind`, `positions`. |
| `Labels` | `mode` (`humanized`/`raw`), optional ordered string-pair `aliases`. |
| `Output` | Frozen CSS `width`, `height` (float), optional original `physical_size`. |

Nested values expose typed read-only fields; see the shipped stubs for exact
constructors and closed factories. Derive a leaf, then replace its complete parent:

```python
base = Theme.publication()
primary = base.marks.points.primary.copy_with(shape="triangle_up", outline=None)
theme = base.copy_with(
    marks=base.marks.copy_with(points=base.marks.points.copy_with(primary=primary))
)
```

The four built-in themes now omit normal legend frames and heatmap cell and
merged-missing-row outlines. Restore the 0.1.0 appearance explicitly:

```python
from lichtung_plot import Color, Theme
from lichtung_plot.layout import RelativeSpacing
from lichtung_plot.theme import LegendFrameTheme, OutlineTheme

base = Theme.publication()
frame = LegendFrameTheme(
    fill=Color(255, 255, 255, alpha=0.8),
    outline=OutlineTheme(color=Color(200, 200, 200), width=1.0),
    radius=RelativeSpacing.ratio(2, 11),
)
outline = OutlineTheme(color=Color(255, 255, 255), width=0.5)
cells = base.marks.cells.copy_with(cell_outline=outline, missing_row_outline=outline)
theme = base.copy_with(
    legend=base.legend.copy_with(frame=frame),
    marks=base.marks.copy_with(cells=cells),
)
```

Values derive through keyword-only `copy_with`, without mutable nested handles.
Omission retains a field; `None` clears only fields that admit it. An optional
branch reader, such as `DataOutlineTheme.fixed_stroke`, does not make that branch's
required payload nullable. Palette/gradient sequences are snapshotted in order;
domain-dependent capacity and text-owner eligibility remain native use-time checks.
`examples/complete_appearance.py` demonstrates nested Theme edits, complete
Text instructions and publication from one frozen Output.

Plain strings, including dollar signs, are literal. Use `Text.math(source)`
for one formula body or explicitly import `mathtext`, `math`, `mathml`,
`markdown` or `html` with `Text.from_markup(source, syntax=...)`.
These rich declarations support inspection, semantic reading and editing.
Rich rendering and recipe serialization are separate capabilities.

```python
from lichtung_plot import Text
from lichtung_plot.text import TextRun

rate = Text.from_markup("Rate $a$", syntax="mathtext", alt="old rate")
updated = rate.replace_run([1], TextRun.math("b", alt="new variable"))
assert updated.source == "Rate b" and updated.alt is None
assert rate.markup_source == ("mathtext", "Rate $a$")
water = Text.runs(["H", TextRun.subscript("2"), "O"])
```

Paths index declaration children from zero. `get_markup_span(path)` and
`get_character_span(path, byte)` locate original UTF-8 byte ranges; a changed
run invalidates the enclosing markup and its positions. A local paint edit
preserves descriptions, while a change in meaning clears dependent descriptions.
Use `run.copy_with(font_size=12)` for fixed CSS pixels or `relative_size=1.2`
for a multiple of the parent size. `run.style` exposes only explicit overrides.

Use `Text.measure(*, style=None, bounds=None, cancel=None)` to measure standalone
text, including mixed prose and formulas. The base `TextTheme` defaults to
`Theme.publication().typography.composition.body`
(the TextPanel body), even with explicit bounds. The text's own style replaces
the base. Each supplied maximum intersects the corresponding `TextLayout`
limit. Without a width limit only mandatory breaks start new lines.

```python
from lichtung_plot import Text
from lichtung_plot.text import TextBounds, TextRun

note = Text.runs(["Peak: ", TextRun.plain("42", relative_size=1.2), "\nControl"])
metrics = note.measure(bounds=TextBounds(max_lines=2))
assert metrics.line_count == 2
assert metrics.first_baseline == metrics.lines[0].baseline
```

For a label with a fraction under a radical, select an installed math family
on the formula run. This example uses DejaVu Math TeX Gyre. The fraction adds
height to the label while the surrounding words stay on one baseline.

```python
from lichtung_plot import Text
from lichtung_plot.text import TextRun

rms = TextRun.math(r"\sqrt{\frac{a^2+b^2}{2}}", math_family="DejaVu Math TeX Gyre")
label = Text.runs(["RMS: ", rms])
line, = label.measure().lines
print(line.advance, line.baseline, line.ink_bounds.height)
```

`math_family` defaults to the surrounding font stack. A font can cover
ordinary letters yet lack the parts needed for a tall radical. If measurement
reports a missing construction, choose a suitable installed math font and
measure the revised label.

For a long formula, `Text.math(r"a+\allowbreak b+c")` offers a break after
the first plus. To allow breaks after either plus, use
`Text.math("a+b+c", math_breaks="binary")`. Both `Text.math` and `TextRun.math`
accept `"explicit"` (the default), `"relations"`, `"binary"` and
`"relations_and_binary"`. The last three add outer operator boundaries to
the explicit ones. Use `copy_with(math_breaks="relations")` to change the
policy without rewriting the formula. A width limit lets the paragraph
choose among these breaks; `wrapping="no_soft_wrap"` disables them.

`TextLayout(direction="right_to_left")` sets the paragraph direction.
Formulas default to `"left_to_right"` even in that paragraph. Set
`Text.math("12<345", math_direction="right_to_left")` to display `345>12`
in left-to-right visual order while keeping `12<345` as the logical reading.
`TextRun.math` takes the same option. A right-to-left radical requires an
installed math font with that directional glyph.

`text.TextMetrics` and its tuple of `text.TextLineMetrics` are immutable.
Their local fields describe the selected lines after wrapping, fitting and
abbreviation, before placement, rotation or clipping. Local coordinates are
CSS pixels from the aligned block's top left, right and down. `font_size` is the selected block
size before run overrides. `width` is the widest ink span; a line's `advance`
includes whitespace. `height` includes interline spacing. Bounds are `layout.Rect`
values; `ink_bounds` is `None` without ink. Hidden text has no lines and both
baselines are `None`; an empty string still has one line. Group fitting,
automatic tick angles and data directions require their owning layout.

For the rendered title, use `out.text_metrics(text.TextTarget.title())`.
`subtitle()` and `caption()` select the other headings. These targets default
to the root; pass `panel=PanelPath.root().panel("data")` or a coordinate path
to select a child Plot. Use `text_panel_title()` and `text_panel_body()` at a
TextPanel anchor. `column_header(start_column)`, `row_header(start_row)` and
`row_title(row)` use the same zero-based anchors as the Canvas getters.
A gap or covered track has no matching header.

Use `TextTarget.facet_strip(index)` at the original facet’s `PanelPath`.
A single or combined strip has index 0; split grid strips have row 0 and
column 1. `TextTarget.panel_annotation(index)` follows declaration order,
including hidden notes. `TextTarget.value_explanation()` selects the local
explanation for cell values, estimates or totals, separate from a guide.

For axis text, pass a `coordinates.AxisRef` to `text.TextTarget.axis_title`,
`tick_label`, `minor_tick_label`, `axis_explanation`, `minor_tick_explanation`
or `time_context`. The two label factories also take a zero-based `index`.
Exact ticks keep their input positions even when a label is empty. Generated
major and minor sets each have their own indices before label thinning.

For legends, `text.TextTarget.guide_entry(section, entry)` counts from zero
after merging keys. Query a shared Canvas legend at the root. For a panel
channel guide, use `scale_number(scale, index)` with the emitting layer’s
`scales.ScaleRef`. Its panel must agree with any explicit `panel=`. Pass
`scale.component(i)` for a component label and the whole scale for
`scale_combination(scale)`. See `specs/08_GUIDE_SYSTEM.md` for guide order.

The returned metrics include page coordinates in CSS pixels from the
output’s top left. Each line's
`page_baseline` is a pair of `(x, y)` tuples. `page_logical_bounds` and
`page_ink_bounds` precede clipping; `visible_bounds` encloses surviving ink.
Standalone `Text.measure()` leaves all four fields `None`. See “Placed Text
Metrics” in `specs/05_LAYOUT_SYSTEM.md` at the workspace root.

For an element, `out.text_metrics(ref)` and
`out.text_metrics(text.TextTarget.element(ref))` use the same `ElementRef`.
Select a label with `ref.row_id(id)` or `ref.row_slot(index)` and pass
`panel=path` to restrict the query to an exact `layout.PanelPath`.
See the element identity rules in `specs/02_RENDERING_CONTRACT.md`.

Prose and axis title setters accept
`style` and `layout`: omission preserves incoming/retained instructions, explicit
`None` clears the corresponding local instruction.
Read authored Plot and Canvas prose with `get_title()`, `get_subtitle()` and
`get_caption()`. They return a frozen `Text` or `None` for an absent slot.
Plot axis and applicable guide labels have matching getters. Canvas header
getters use the starting row or column. Reusable `layout.TextPanel`,
`elements.PlotTextAnnotation`, `plots.HeatmapNullRowAnnotation` and
`plots.WaterfallLabels` retain the native declarations and can be passed
directly to `panel`, `text_annotation`, `heatmap_null_row_annotation` and
`total_labels`, respectively.

Use `label=` with a string or `Text` for `SecondaryAxis.independent`,
`SecondaryAxis.converted` and `plot.floating_axis`. Read `axis.label` as
`Text | None` on a secondary axis. `SecondaryAxis.independent(side, limits=...)`
accepts matching `date`, `Timestamp`/aware `datetime` or `Duration`/`timedelta`
limits in addition to finite numeric pairs, with `axis.window` returning the
original typed endpoints (`float`, `date`, `Timestamp`, `Duration`) or `None`.
`SecondaryAxis.ticks(...)` accepts `(position, str | Text)` pairs (math, `alt`,
empty gaps, local style/layout) with numeric or temporal positions; Full
recipes still explicitly reject non-literal rich secondary ticks, and
`plot.floating_axis` / `axis_in` tick lists still take literal strings. See
“Axis text roles” in `specs/09_DATA_ADAPTERS.md` for Style matching.

`Plot.labels(...)` and `Canvas.labels(...)` replace the native presentation policy.
`Labels.copy_with(aliases=None)` clears aliases; aliases require a sequence of
pairs, not a mapping.
Aliases address native raw identities, not pandas lookup keys; use explicit axis
labels when authoring a display title for a pandas-bound variable.

Applicable families accept `NumericFormat.value_function(...)` and
`NumericFormat.set_function(...)` through `numeric_format(format, target=...)`.
Each target is an independent slot: x/y major and minor ticks, secondary and
floating axis ticks, Matrix variable ticks, color, size, width and alpha guide
labels, Heatmap cell values, Coefficient estimate labels and Waterfall totals.
The specialized setters use the same slots. `TickGeneration.function(...)`
supplies x/y tick generation and `TimeTicks` supplies temporal ticks.
`get_x_tick_generation()` and `get_y_tick_generation()` return the primary
`TickGeneration` or `TimeTicks` even when exact ticks take precedence.
The returned policy keeps its callback and can be passed to another plot.

Heatmap `annotations(False)` hides only cell values, retaining their format
override and the color labels. Callback contexts and nested views are valid only during that
callback. New terminal operations may invoke it again; frozen Output publication
does not.

`TimeFormat.concise()` shares common date and zone information in an axis
note. Set `show_context=False` to keep the necessary fields on the ticks.
The default is invariant; a supported BCP 47 locale selects bundled ICU data.

```python
from datetime import date
from lichtung_plot import line
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.formatting import TimeFormat

days = [date(2024, 2, 28), date(2024, 2, 29), date(2024, 3, 1)]
fmt = TimeFormat.concise(locale="fr", context_formats={"day": "Année %Y"})
plot = line(x=days, y=[2., 3., 1.]).x_tick_generation(TimeTicks.calendar("day", format=fmt))
output = plot.render()
```

`formats`, `zero_formats` and `context_formats` override ordinary ticks,
boundary ticks and the note respectively. Each accepts a mapping from
`TimeGranularity` (`year`, `month`, `day`, `hour`, `minute`, `second` or
`subsecond`) to strftime patterns and reads back as an immutable mapping.
Quarter and week steps use month and day formatting. `TimeTicks.elapsed`
and `TimeTicks.function` accept the same format. A plain pattern string is
shorthand for `TimeFormat.pattern(...)`; explicit tick labels are verbatim.

`NumericFormat` accepts the native notation/precision, rounding, scaling, locale,
grouping, sign, field, prefix, unit and explanation policies, including
`from_specifier(...)`. Use `NumericPrecision` and `NumericField` for precision and
field requests. Copies retain unedited native policy and callback identity; only
an explicit callback replacement installs a new callback. A callback key set to
None selects the built-in formatter on that copy.

Twelve immutable policy values cover precision, opaque fields, locale tokens,
SI/compact/exact-factor selections, units and generated/authored explanations.
Opaque values use complete construction or replacement rather than fabricated
field readers. A unit's text is literal, not an instruction to convert observations.
`NumericLabels` can replace a callback result's explanation; None removes that
replacement, not an enclosing configured/generated explanation.

Generated ticks include additive and log-decade requests, explicit intervals,
multiplicative lattices, target/maximum counts and exact counts with singleton
selection. Native domain/scale validation still applies, and exact authored ticks
take precedence. `examples/complete_numeric.py` demonstrates native display
policies without changing the bound observations.

Family configuration includes native category order, scales, bins, guides, statuses,
color policies and complete Text attachments. Canvas also supports headers,
single-cell text panels, panel-title alignment and native range groups,
including nested `PanelPath` members and shared ticks.
`examples/scientific_composition.py` combines wide Line data, supplied Bar intervals,
explicitly unavailable Forest estimates and annotated/highlighted Heatmap cells.
Its synthetic values and supplied bounds are illustrative, not inferential results.

## Independent axes

Place a ruler in a Canvas without a data plot. Choose `Axis.bottom`, `top`,
`left` or `right`. Use `values=` for category bands or automatic limits.

### Category bands

Pass a string column directly, including a nullable list or tuple, a NumPy
string vector or a supported pandas or Polars Series. `CategoryValues` holds
literal strings. Use `RawKeyValues` for typed keys, including numbers that
should form bands rather than a continuous scale.

```python
from lichtung_plot import Canvas, Text
from lichtung_plot.coordinates import Axis, CategoryLabelSelection
from lichtung_plot.data import RawKeyValues
from lichtung_plot.formatting import Labels

groups = RawKeyValues("group", [1, None, True, "1", 1])
axis = Axis.left(
    values=groups, category_order=("1", True, 1),
    category_label=[(True, "Flag"), (1, Text.math("x^2"))],
    category_labels=CategoryLabelSelection(every=2),
    labels=Labels(aliases=[("1", "Control")]),
)
out = Canvas.grid(1, 1).panel(0, 0, axis).render()
```

`category_label` takes ordered pairs so Python never merges `True` and `1`
as dictionary keys. `get_category_label(key)` returns just the authored
override. It wins over `Canvas.labels()`, which supersedes the axis's
`labels`. Distinct keys need distinct display text, even for skipped labels.

`get_values()` keeps the source rows, including repeats and nulls.
`get_category_keys()` returns the distinct keys in first-seen order or
the complete `category_order` you supplied. Reversal and label selection
leave these tick indices intact. Selection accepts the same `every`, `offset`
and `endpoints` options as `plot.x_category_labels()`.

### Numeric and temporal rulers

Pass `values=` for automatic limits, `window=` for an
increasing pair of endpoints, or both to override the limits while keeping
the observations.

```python
from lichtung_plot.coordinates import Axis
from lichtung_plot.data import Timestamp, TimeValues

start = 1_800_000_000_000_000_000
times = TimeValues.unix_ns("arrival", [start, None, start + 1, start + 11])
clock = Axis.top(values=times)
assert clock.get_options().window is None

first_ns = (Timestamp.from_unix_ns(start), Timestamp.from_unix_ns(start + 1))
detail = Axis.bottom(values=times, window=first_ns)
original = detail.get_values()
assert isinstance(original, TimeValues) and tuple(original) == tuple(times)
```

`values` accepts one quantitative column: a native vector, a list or tuple,
a one-dimensional NumPy array or a pandas or Polars Series. Nulls stay in the
snapshot but do not set limits. `get_values()` returns the original
`NumericValues`, `DateValues`, `TimeValues` or `DurationValues`, or `None`
for a window alone. Even two observations use automatic limits when passed
as `values`.

For a numeric window with exact labels:

```python
from lichtung_plot import Canvas, Text
from lichtung_plot.coordinates import Axis, AxisRef
from lichtung_plot.layout import PanelPath, RectRef
from lichtung_plot.text import TextTarget

ruler = Axis.bottom(
    window=(0, 10), major=[(0, "0"), (2, Text.math("2")), (10, "10")],
    title="Time (s)",
)
options = ruler.get_options()
out = Canvas.grid(1, 2).panel(0, 0, ruler, column_span=2).name_panel(0, 0, "time").render()
anchor = PanelPath.root().panel("time")
frame = out.layout_report().rect(RectRef.panel(anchor))
second = out.text_metrics(TextTarget.tick_label(AxisRef.x(), 1), panel=anchor)
```

`get_options()` reads the immutable declaration. `exact_ticks` retains the
original positions and `Text` labels; it is `None` when using `generation`.
Omit `major` for automatic ticks. For numbers, pass a `TickGeneration` and use the
`axis_in` keywords for `scale`, `reversed`, `breaks`, `format`, `minor`,
`minor_format`, `title`, `visible` and `result_unit`. The effective minor
formatter is available through `options.minor_ticks.get_format()`.

Use `datetime.date` for dates, an aware `datetime` or `Timestamp` for
instants, and `timedelta` or `Duration` for elapsed time. The `window` and
`exact_ticks` properties return `date`, `Timestamp` or `Duration`, respectively.
Use `major=TimeTicks(...)` for time ticks, or pair typed positions with
`str` or `Text` labels. Numeric scales, breaks, formatters, minor ticks
and result units do not apply.

```python
from datetime import date
from lichtung_plot import Canvas
from lichtung_plot.coordinates import Axis, TimeTicks
from lichtung_plot.formatting import TimeFormat

days = (date(2024, 2, 28), date(2024, 3, 2))
daily = TimeTicks.calendar("day", format=TimeFormat.concise())
ruler = Axis.top(window=days, major=daily, title="Sampling dates")
out = Canvas.grid(1, 1).panel(0, 0, ruler).render()
```

`options.generation` returns the declared `TimeTicks` or `TickGeneration`
(automatic by default). A `TimeTicks.function` locator receives the exact
domain and the placement's `canvas_cell` and `span_pixels`. Instants use
the common zone of the observations (or the endpoints for a window alone),
falling back to UTC unless you override it with `zone=`.

Control the ruler presentation without changing its declaration. Each method
returns a new `Axis`; the original stays unchanged:

```python
from lichtung_plot import Canvas
from lichtung_plot.coordinates import Axis, Ticks

bare = Axis.bottom(window=(0, 10), title="Time")
marks = bare.show_labels(False).show_ticks(True).show_title(False)
assert bare.labels_visible and marks.ticks_visible and not marks.labels_visible

# Standalone major/minor bands keep their own label visibility and the original axis.
band = Ticks.major(bare).show_labels(False)
assert not band.labels_visible and not band.is_minor
assert band.get_axis().get_options().window == bare.get_options().window
page = Canvas.grid(1, 2).panel(0, 0, marks).panel(0, 1, band)
```

`Ticks.major(axis)` accepts every axis kind; `Ticks.minor(axis)` requires a
numeric axis with enabled minor ticks. Both can be placed by grid coordinates
or named replacement through `Canvas.panel`, keeping axis callbacks pinned at
the anchor and retiring them when replaced. Marks and bands, including hidden
label variants, expose the same `axis_tick` hits through
`Canvas.render_for_picking()`.

Standalone `Axis` and `Ticks` values also enter `compose(base, ...)`, recipient
`compose(...)` and `Placement` directly, including `at`, `box` and reserved
`slot` targets. They keep structured exact labels, snapshot and pin callback
roots during work, preserve original exceptions, and release locator/formatter
roots after freezing so readback and exports do not rerun callbacks. Borrowed
`Axis.from_panel(...)` primary and `AxisRef.secondary(side, index)` copies and
their `Ticks.major` / `Ticks.minor` bands also enter `compose` and re-measure
against the first frozen base output without replaying supplier callbacks,
preserving same-side slots, visibility, rich labels, explanations, direction,
breaks, temporal nanoseconds, fit and scale reflow; `GridLines` and standalone
axis placement recipes remain rejected in composition.

`Axis.from_panel(path, axis)` borrows one placed Plot's primary numeric,
categorical or temporal axis (`"x"`, `"y"`, `AxisRef.x()`, `AxisRef.y()`) or a
numeric or temporal secondary axis (`AxisRef.secondary(side, index)`) using a
panel name, `(row, column)` or `PanelPath`. Temporal axes have no minor bands
or minor gridlines. It binds no supplier arrays or callbacks; `get_source()`
returns the exact `(PanelPath, AxisRef)` pair, or `None` for a standalone axis.
Canvas resolves the source on each layout, keeping supplier callbacks alive
only at the original Plot anchor and leaving previously rendered outputs frozen.

`coordinates.GridLines.major(axis)` and `GridLines.minor(axis)` capture native
plot gridline components from independent or borrowed axes; `get_axis()` returns
the original axis declaration with the same generic type and `is_minor` is
read-only. Attach one with `plot.component(component)` (or `facet=`/`target=` on
a faceted Plot), which returns the same plot, and read the live declarations in
declaration order as a tuple through `plot.get_grid_lines()`. Major lines follow
numeric, time or category axes, including every category band when labels are
sparse. Minor lines require a numeric axis with enabled minor ticks.
Unsupported types, sources, families and non-Cartesian plots report explicit
errors; callbacks follow the real plot, copy, Canvas placement and readback
roots, and gridlines never call tick formatters. On a row-faceted Plot an
untargeted declaration covers every occupied panel, while `facet=`/`target=`
selects explicit occupied panels and reads back through the component view's
`get_target()`.

`plot.component(item, *, side=None, gap=None, facet=None, target=None)` attaches
supported local `Element`, `Text` and `TextPanel` rails (static geometry, text
or a root responsive group with real `layout.ComponentLayout` callbacks) and
returns the same plot. `facet=` selects one literal original key or typed
crossed address (including literal `"all"` and tuple addresses; use
`FacetCell.single(("N", "all"))` or `FacetKey.raw(...)` for one tuple-valued
key), and `target=` accepts `"all"` to broadcast, a `PanelPath`, a path sequence
or a reusable `PanelSelection` resolved against the receiver snapshot. On a
faceted Plot every rail, borrowed axis, GridLines declaration or floating
placement other than an untargeted GridLines requires an explicit occupied-panel
target; untargeted GridLines still cover every occupied panel. Invalid targets
and stale receiver edits leave existing components and roots unchanged. Direct `elements.Path2D`, `Polygon`, `MultiPolygon` and `Geometry2D`
values attach through the geometry snapshot conversion to the same real
`Element` rail declaration, preserving original conversion exceptions and
`Element` readback without a separate geometry component type. Independent
authored `guides.Legend` (`Legend.groups`), `LegendGroup`, `LegendEntry` and
`LegendSymbol` declarations, including colorbar, alpha and
`LegendSymbol.build`, use the same native rail validation and side/gap options.
Fixed `composition.ImageAsset`, frozen `Output`, `composition.Composite` and
`elements.DrawnElement` declarations use the same side/gap options and native
fixed rail pipeline without re-rendering or copying payloads; readback exposes
the exact selected source through `get_image_asset()`, `get_output()`,
`get_composite()` or `get_drawn_element()` (only the matching getter is
non-`None`) and reattaching preserves its source type, side and gap. Local
image paths (`str` or `os.PathLike[str]`; bare strings always name files)
use the same rail options, read once through the existing `ImageAsset` path
reader and read back as `ImageAsset`; `__fspath__` converts once after the
receiver snapshot, preserving original exceptions and inner reentrant edits
while rejecting stale outer attachments. Independent
`coordinates.Axis` and `Ticks.major`/`Ticks.minor` rails use their declared
physical side with zero gap by default; a `gap` alone keeps that same side,
same-side rails coexist, and a conflicting explicit `side` rejects including
when reattaching a view. Borrowed `Axis.from_panel` axes and their tick bands
attach through the same native borrowed-rail path: root self-borrow, same-level,
nested/inset and repeated mounts resolve during preparation, missing or
ineligible suppliers fail then rather than at attachment, and either parallel
explicit edge is accepted while perpendicular edges reject. On a faceted Plot a
borrowed axis or tick band may supply only `facet=`/`target=` and keep its
declared side. Readback keeps
`get_axis()` as the original declaration (including `get_source()` and
declared `side`) separate from the effective attached `view.side`/`view.gap`.
A bare non-axis rail requires `side="bottom"|"left"|"top"|"right"` and accepts
finite nonnegative CSS-pixel `gap` (default 0); explicit options follow native
`ComponentOptions` semantics, GridLines reject `side`/`gap`, and native errors
cover unsupported kinds, targets and fixed media validation. Python also floats
placement components through `plot.component(item, *, at=... | box=...,
anchor=..., width=..., height=..., fit=..., position=..., projection_from=...,
x_axis=..., y_axis=..., image_rendering=..., facet=None, target=None)` or
`plot.component(Placement(...), facet=None, target=None)`. The `at`/`box` form
constructs one real `composition.Placement` and calls the native placement
path; `at`/`box` are mutually exclusive with each other and with `side`/`gap`,
and a complete `Placement` accepts no extra placement options besides
`facet=`/`target=`. Native validation rejects reserved-slot targets, non-empty
boundaries, `ElementRef` shorthand, faceted hosts without an explicit target,
Matrix or Marginal hosts and unsupported declarations with its existing errors.
Placement declaration, content-projection and effective external projection
supplier roots are retained separately across owners, copies, readback views,
`get_placement()` snapshots and reattachment, while GC traverses and clears
them and failed attachment stays atomic. Attachment snapshots declarations and
callback roots before committing without a Python layout implementation, so
failed or stale edits leave existing components and roots unchanged and active
operations keep native snapshot isolation.
`plot.get_components()` returns ordered `layout.PlotComponent` snapshot views
with read-only `side`/`gap`, `get_target()` returning `None`, `"all"`, a
`FacetCell` or a tuple of `PanelPath`s, and `get_axis()`, `get_ticks()`,
`get_element()`, `get_placement()`, `get_image_asset()`, `get_output()`,
`get_composite()`, `get_drawn_element()`, `get_text()`, `get_text_panel()`,
`get_legend()`, `get_legend_group()`, `get_legend_entry()`, `get_legend_symbol()`,
`get_table()` and `get_grid_lines()`; `get_axis()` and `get_ticks()` return only the matching
selected declaration snapshot, and `get_placement()` returns the isolated
floating `Placement` snapshot or `None`. Reattaching a view preserves rail
side/gap, target, GridLines breaks and floating placement declarations; explicit
`facet=`/`target=` replaces only the carried target, overriding only `side` or
`gap` keeps the other carried rail option, while giving both overrides both;
slots, callback roots and projection roots stay with their original attachment.
`plot.get_grid_lines()` continues to return only gridline declarations in order. Fixed Output/Composite readback keeps only the selected
declaration's projection roots and remains reusable after the source is
released, including its actual projection callbacks, while host-rendered frozen
outputs retain only their own effective projection roots. Text and guide rails
report `LayoutRole.COMPONENT_RAIL` with their exact `PanelPath` for
same-operation text targets. Callback roots follow Plot/Canvas owners, copies,
selected views, `get_placement()` snapshots and owner snapshots, preserve
native re-entrancy and original exceptions, and release with GC. Native `Table`
values and detached `Cell` values attach through the same rail path; a detached
cell uses the native standalone one-cell table with weight tracks. Mounted
tables keep exact cell values, sources, display overrides, spans, headers,
tracks, formats and explicit or construction-default themes, and `get_table()`
returns an isolated `Table` snapshot (or `None` for other kinds) without
overwriting the source table's theme or callback roots. Portable recipe capture
rejects floating components.

The frozen report exposes `LayoutRole.AXIS_PANEL` and, for visible axes,
`LayoutRole.AXIS_SPINE`. Use `AxisRef.x()` for horizontal text targets
and `AxisRef.y()` for vertical ones. In `Canvas.render_for_picking()`, visible
independent axis tick marks and labels return `hit.guide` with
`kind == "axis_tick"`, `section is None`, `index`, `axis`, `is_minor`,
`value`, detached `numeric_operand` and `category_key`. See
`specs/05_LAYOUT_SYSTEM.md`.

## Move a legend into the grid

Use `Legend.from_panel` to move a Plot's whole legend to another panel.
The Plot keeps its theme, data and number formatting.

```python
from lichtung_plot import Canvas, heatmap
from lichtung_plot.guides import Legend

page = Canvas.grid(1, 2).size(800, 400).panel(0, 0, heatmap(grid=[[10, 17]]))
page.name_panel(0, 0, "profile").panel(0, 1, Legend.from_panel("profile"))
page.name_panel(0, 1, "key")
local = page.render()

page.legend_policy("shared").panel("key", Legend.shared(), overwrite=True)
shared = page.render()
```

A zero-based `(row, column)` or `PanelPath` also selects the source.
The default `"per_plot"` policy uses `from_panel`; `"shared"` uses only
`shared()`. Other requests stay dormant, including both under `"hidden"`.
Place each legend once. Replacing a source updates the next render;
replacing a route restores the usual placement. Previously rendered
outputs keep their original legends.

On an editable Canvas, the same routes are live placements too:
`page.panel(Legend.from_panel("profile"), at=..., name=...)`,
`page.panel(Legend.shared(), box=..., name=...)` and
`page.panel(Placement(Legend.shared(), slot=RectRef.slot(...)), name=...)`
move the whole effective guide to that free target instead of leaving or
copying it. `at` keeps natural or configured dimensions and anchor; `box` and
reserved `slot` reflow the guide unless `fit` is explicit. The source keeps
its theme, text roles, callbacks and domains, while its original automatic or
grid position is released. Duplicate claims fail before scientific preparation.
For PerPlot `from_panel` routes, replacing a grid provider at the same
still-resolving anchor with `panel(name, replacement, overwrite=True)` rebinds
the route to the replacement and paints its new guide once; replacing or
removing a Free provider through `replace_free_panel` / `remove_free_panels`
rejects atomically while a route depends on it, and removing route and provider
together is atomic. `shared()` belongs to the Canvas-level Shared legend, not
one provider, so replacing a contributing grid panel recomputes that guide.
Replacing or removing the destination restores automatic placement.
`Legend.source` returns that Legend declaration's own original selector
(including names, not necessarily canonical); `free_panels()` exposes only
`FreePanel(name, path, rect)` values with `rect=None` for floating placements
and does not read back the route or `Placement` declaration.

On a frozen native `Output`, `Placement(Legend.from_panel(...), ...)` /
`Placement(Legend.shared(), ...)`, `compose`, `output.compose` and
`composite.compose` copy the effective legend into the new output without
rerunning callbacks; chained copies accumulate occurrences (for example
2→3→4). Flat `ImageAsset` bases still reject automatic routes; on an editable
Canvas, placement moves the live guide instead of copying it. Portable recipes
reject authored or routed guide placements.

## Independent legend panels

Use a `LegendGroup` for a colorbar or literal keys in a Canvas grid. It needs
no data plot and stays independent of any shared legend.

For a colorbar, give the scale its own domain or pass `domain=` to
`LegendGroup.colorbar`; an automatic scale without data validates and applies
the supplied domain without changing the original scale. An existing scale
domain may be omitted or passed equal (checked without re-running callbacks),
while a conflicting domain raises `DataError` directly. Values increase upwards
by default (`"vertical"`) or to the right (`"horizontal"`).

```python
from lichtung_plot import Canvas, NumericFormat, Text
from lichtung_plot.guides import LegendGroup
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ColorDomain, ContinuousColorScale
from lichtung_plot.text import TextTarget

scale = ContinuousColorScale.diverging(0, domain=ColorDomain(-2, 6))
bar = LegendGroup.colorbar(
    scale, title=Text("Temperature change"), orientation="horizontal",
    format=NumericFormat(suffix=" °C"),
)
out = Canvas.grid(1, 1).panel(0, 0, bar).name_panel(0, 0, "change").render()
anchor = PanelPath.root().panel("change")
center = out.text_metrics(TextTarget.guide_number(0, 1), panel=anchor)
```

`format=None` uses the native numeric defaults. A set formatter sees the
complete tick set for each placement, with `context.owner.canvas_cell`
identifying its anchor. Query an optional explanation with
`TextTarget.guide_explanation(0)`. Frozen output queries do not call the
formatter again.

For a strip of adjacent colors, pass a `QualitativePalette` or an ordered
sequence of colors. Omit `labels` for a plain strip, or supply one string
or `Text` per color. The optional `title` accepts `str` or `Text`.
`cell_size` fixes the square side in CSS pixels.

```python
from lichtung_plot import Canvas, Color, Text
from lichtung_plot.guides import LegendGroup
from lichtung_plot.scales import QualitativePalette

preview = LegendGroup.swatches(QualitativePalette.hls(5))
strip = LegendGroup.swatches(
    ["#3B6FB6", Color(208, 128, 66, alpha=0.8)],
    labels=["A", Text.math("B_2")], title="Palette", orientation="vertical",
    cell_size=32,
)
frame = Canvas.grid(1, 2).panel(0, 0, preview).panel(0, 1, strip).render_for_picking()
```

The default order runs left to right; vertical strips run top to bottom.
For a visible tile, `hit.guide.index` is its original zero-based position
and `hit.guide.color` is the supplied RGBA. Transparent tiles keep their
positions but yield no hit.

For custom keys, supply entries in display order. `LegendSymbol.combine`
overlays parts from back to front, so the marker below sits on the line.
`LegendSymbol.build(callback, *, fit="contain", position="center",
key_size="native")` builds one local key from a no-argument callback returning
an `Element`; Python holds the callback only while a declaration or owner keeps
it alive, and visible ink reports `kind == "custom"` with real section, index
and part and no fabricated color.

```python
from lichtung_plot import Canvas, Color, Text
from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import PanelPath
from lichtung_plot.style import LinePattern, PointShape
from lichtung_plot.text import TextTarget

orange = Color(208, 128, 66, alpha=0.8)
treatment_key = LegendSymbol.combine([
    LegendSymbol.line(orange, width=2, pattern=LinePattern.short_dash()),
    LegendSymbol.point(orange, shape=PointShape.triangle_up(), radius=4, outline=None),
])
keys = LegendGroup.entries([
    LegendEntry("Control", LegendSymbol.fill(Color.hex("#3B6FB6"))),
    LegendEntry(Text("Treatment"), treatment_key),
], title="Sample")
page = Canvas.grid(2, 1).panel(0, 0, keys, row_span=2).name_panel(0, 0, "key")
out = page.render()
anchor = PanelPath.root().panel("key")
treatment = out.text_metrics(TextTarget.guide_entry(0, 1), panel=anchor)
```

Omit the first color or pass `None` to use the Canvas theme. A point
inherits its marker outline; `fill()` inherits the bar outline, while
`fill(color)` alone is a plain swatch. Set `outline=None` to disable a
stroke, or supply `lichtung_plot.theme.PointOutlineTheme` for a point and
`lichtung_plot.theme.OutlineTheme` for a fill. Point radius is a positive
integer in CSS pixels. Lines accept native dash patterns without gap paint.

`Canvas.panel` also accepts a single `LegendEntry` or a bare `LegendSymbol`
directly (positionally, as `plot=`, in named, spanned, split or replacement
slots). It uses the native one-entry or unlabelled-symbol panel path without a
synthetic group or implicit text, rejects image options, and follows the same
capture, copying, overwrite and picking rules. A bare symbol has no text target
or implicit font census.

The group captures a nonempty sequence in order, including duplicates. Labels
and the optional title accept `str` or `Text`. Omit `title` or pass `None`
for no title. Place the group itself, without image options. Replacing it with
`page.panel("key", other_group, overwrite=True)` preserves the span; `out`
still describes the original group. See `specs/08_GUIDE_SYSTEM.md` for the
native guide contract.

### Combine legend groups

Use `Legend.groups([...])` to stack independent `LegendGroup` sections in
one panel in declaration order. Each section keeps its own orientation,
title, labels and callbacks; shared callback objects and equal colorbar
domains are still prepared separately for each section.

```python
from lichtung_plot import Canvas, Color, Text
from lichtung_plot.guides import Legend, LegendGroup
from lichtung_plot.scales import ColorDomain, ContinuousColorScale

colors = LegendGroup.swatches(
    ["#3B6FB6", Color(208, 128, 66, alpha=0.8)],
    labels=["A", "B"], title=Text("Palette"),
)
scale = ContinuousColorScale.diverging(0, domain=ColorDomain(-2, 6))
bar = LegendGroup.colorbar(scale, title="Change", orientation="horizontal")
page = Canvas.grid(1, 1).panel(0, 0, Legend.groups([colors, bar]))
out = page.render()
```

The read-only `legend.source` property returns `"shared"` for
`Legend.shared()`, its `PanelPath` for `Legend.from_panel(path)`, or a
tuple of `LegendGroup` values in declaration order, including duplicates,
for `Legend.groups(...)`. Each returned group keeps its own callbacks alive
independently of the `Legend` and `Canvas`.

### Add, edit or replace automatic legend content

Use `plot.legend_content(prepend=..., append=..., edit=...)` or
`canvas.legend_content(...)` to add ordered `LegendGroup` sections before or
after the automatic legend and declare ordered incremental `LegendEdit`
operations over the unedited baseline. Each incremental keyword accepts one
value or an ordered indexable sequence. `replace=` takes a nonempty
group/reference or sequence, suppresses automatic sections, and is mutually
exclusive with explicit `prepend=`, `append=` or `edit=`. No arguments restore
automatic generation; every call replaces the previous plan and returns the
owner. Canvas content applies to the `shared` legend and stays stored, without
preparing, resolving references or formatting, while the policy is `per_plot` or
`hidden`.

`plot.get_legend_content()` and `canvas.get_legend_content()` return an
immutable `guides.LegendContent` with read-only `is_auto`, `is_replace`,
`prepend_groups`, `append_groups`, `edits` and `replace_groups` (`None` unless
the plan replaces the legend). Returned groups, edits and edit items are real
values that keep only their own callback roots alive independently of the owner
or sibling entries; direct native references return actual `LegendRef` values.
Sequence inputs reject strings, bytes, mappings and iterator-only inputs such as
generators and sets, and preserve errors raised by sequence protocols verbatim.

`guides.LegendRef.group(kind, *, field=None, fields=None, channel=None, target=None, unit=None, domain=None)`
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
or `LegendRef.group("colorbar", field="temp", domain=(1.0, 9.0))`. Chain
`.entry(value)`, `.entry_pair(pairs)`, `.alpha_sample(raw)` or
`.alpha_interval(lo, hi)` to select a member. Read-only `kind`, `field_key`,
`fields_keys`, `channel_value`, `target_value`, `unit_value`, `domain_bounds`,
`entry_value`, `entry_pairs`, `alpha_sample_value` and `alpha_interval_bounds`
mirror the native declaration, preserving raw Boolean/integer/string/tuple keys
and ordered field/key pairs. `replace=` accepts `LegendRef` mixed with
`LegendGroup`, and `LegendGroup.entries(...)` accepts `LegendEntry` mixed with
entry `LegendRef`.

`guides.LegendAnchor.before(reference)` and `.after(reference)` name an
original-baseline gap (with read-only `reference`, `is_before` and `is_after`).
`guides.LegendEdit` exposes `.insert(anchor, items)`, `.remove(target)`,
`.move_to(target, anchor)`, `.update(target, *, label=None, symbol=None)` and
`.replace(target, item)` using the same native declaration and validation rules.
Read-only `kind`, `target`, `anchor`, `items`, `item`, `label` (preserving
structured `Text`) and `symbol` read back the actual declared values.
References require the owner's automatic baseline: independent groups, panels,
`Legend.groups` and incremental `prepend=`/`append=` reject them, while hidden
or dormant owners keep structural validation without target lookup. The
deferred `owner` limiter is not exposed yet.

### Read guide hits

For each hit from `frame.hit_test(x, y)`, read `guide = hit.guide`. It is
`None` for an element hit. Otherwise `hit.panel` identifies the destination
panel, including for a moved legend. The read-only `guide.section` and
`guide.index` are zero-based positions in the complete guide and its section.
Use `guide.kind` to select the applicable fields:

| `guide.kind` | Fields |
| --- | --- |
| `"swatch"` | `color` is the original RGBA `Color`. |
| `"symbol"` | `part` is the zero-based position in the flattened key, including transparent parts. `color` is the fill or line RGBA and `outline` is the outline RGBA or `None`. |
| `"custom"` | `part` is the zero-based position in the flattened key; `color` and `outline` are `None`. |
| `"colorbar_tick"` | `value` is the original float, before scaling or label formatting. |
| `"colorbar_bin"` | `lower` and `upper` are the original boundaries, `closed` identifies the included endpoints, and `color` is the bin's RGBA `Color` before compositing. |

Other fields return `None`. As with `IntervalKey.closed`, `"left"` includes
the lower endpoint, `"right"` the upper, `"both"` both and `"neither"` neither.

## Alpha

Use the same finite [0,1] coefficient for Color, theme roles and scientific
alpha. For example, `plot.point_alpha(fixed=0.5)`, `plot.point_alpha(values)`,
`plot.point_alpha(single=col["quality"])`, or `plot.point_alpha(None)` to reset.
A length-one variable does not automatically broadcast. Booleans, missing and
nonfinite values and out-of-range coefficients reject.

`lichtung_plot.data.Wide.cells(values)` explicitly binds expanded cells;
`Wide.columns()` uses actual generated column identities for hue, group, series
and facets. Ordinary data still bind rows. For alpha use
`lichtung_plot.scales.Alpha.keyed/columns/bins` to supply independent exact keys.
Omitted `data` looks up the retained main table, while explicit `data=None`
admits direct values only. Optional mapping keywords `linear`, `log10`,
`threshold`, `continuous` or `categories` choose one materialization.
All mappers run after source loans end; frozen drawing never repeats them.
Read a prepared binding with `get_point_alpha()` (or the line/fill getter)
and reuse that native Alpha value. Fixed inputs have no AlphaValues.
Mapped AlphaValues retain the original numerical or categorical values and
the full materialized AlphaMapping, including custom evaluations and threshold
assignments. `get_keyed()` and `get_bins()` return the actual ordered key
columns and supplied bounds with their coefficients. Raw keys in these owned
values preserve arbitrary-precision integers, tuples and admitted exact
calendar/time identities independently of display labels.

For a standalone alpha legend, construct a validated `AlphaMapping` with
`linear(domain, range)`, `log10(domain, range)`, `categorical(entries)`,
`threshold(boundaries, alphas)` or `continuous(domain, evaluated_or_mapper, *,
samples=())`. The continuous table form uses exact evaluated pairs without
interpolation; the callable form eagerly evaluates each sorted distinct domain
or sample coordinate once and retains no mapper. Pass the mapping to
`LegendGroup.alpha(mapping, symbol, *, component=None, title=None, examples=None,
format=None)`; multi-part symbols require a zero-based flattened `component`,
and numeric formatting requires continuous samples or nonempty threshold
boundaries. Ordered sequence inputs reject strings, unordered containers and
iterators, and preserve raw category keys such as `True`, `1` and `"1"`.

Semantic key fields use plain raw strings or `col[original_key]` for an already
bound pandas identity, never display labels.

`examples/alpha_mappings.py` combines categorical point alpha and numeric cell
alpha using supplied synthetic coverage, explicitly not statistical confidence.
See the shipped declarations listed above for exact call forms.

## Independent observations and supplied results

Scatter `labels_at(values, *, layout=None, color=None, alpha=None, syntax=None,
repel=None)` accepts a column selector or a list/tuple of strings, Text and
missing entries. Only an explicit syntax parses strings. On Line, use
`point_layer(..., labels_at=col["equation"], label_syntax="math")` or the
original `labels=` for literal categories. Read `DataRole.LABELS` on the owning
layer; mixed sequences return `lichtung_plot.data.TextValues`.

Pass a `text.LabelRepel` as `Scatter.labels_at(..., repel=...)` or Line
`point_layer(..., labels_at=..., label_repel=...)` for display-space collision
avoidance; `get_point_labels().repel` reads it back and rebinding with
`repel=None` clears it. Options cover direction, box/point padding,
`max_iterations`, `seed`, optional `max_overlaps`, failure mode and leader
stroke/arrow; `leader=None` inherits `theme.annotations.label_leader`.
`out.layout_report().label_repels` returns `LabelRepelReport` records with the
original `reference`, panel, row slot/ID, anchor, box, offset, leader path,
hidden state/reason (`layout.LabelHideReason`) and `LabelConflict` entries with
opposing reference, obstacle rect and overlap. Recipes reject repel and custom
label-leader declarations until portable encoding is available.

For Full recipes, inspect `recipe.bindings()` before replacing labels.
Direct vectors normally use `labels_at` for Scatter or `points_labels_at`
for a Line’s supplemental points. Supply a `category` requirement with
strings or the selected table field. A `text_values` requirement accepts
the original `TextValues` or a list or tuple containing `Text`, with `None`
for missing slots. Other strings in that typed vector are literal. See
`specs/09_DATA_ADAPTERS.md` for selector and row identity rules.

Line `point_layer(...)` accepts independent x/y, optional labels and native paint,
radius, alpha and legend Text instructions. Bar/HorizontalBar layers accept
category/value, optional positioned series, Color and positive radius;
they create no legend and have no separate alpha parameter. Each call appends one
owned layer. Its `data=None` is direct-only, never parent lookup.
Omitted bar-layer paint and radius follow the plot's effective theme. Numeric
`guide_horizontal`, `guide_vertical` and `guide_segment` similarly take optional
independent color, width and pattern overrides and do not enlarge the data range.

Applicable families expose `significance_attached` and `significance_pairwise`.
They consume caller-supplied p-values,
literal marks or explicitly mapped categories; the renderer performs no tests or
p-value adjustments. Omit `data` to use the retained main source, give an
independent result table positionally or with `data=`, or use `data=None` for
direct values only. Use `facet="site A"` or `facet=(row, column)` for one actual
panel, `split=...` for per-result facet keys, or `split_row=..., split_column=...`
for per-result grid keys. These scope forms are mutually exclusive.
Explicit `target_value`/`left_value`/`right_value`, `mark` and `facet`
select native scalar broadcasting;
ordinary length-one variables stay vectors. Targets and facets use raw levels,
not display aliases.

Pairwise families accept `plot.significance_layout(layout)` with an immutable
`elements.SignificanceLayout`, or `None` to clear it; `get_significance_layout()`
reads the declaration. Construct it with keyword-only `placement="inside"|"outside"`,
`order="anchor"|"span_ascending"`, `hide_ns=False`, and optional finite nonnegative
`step_px`/`tick_height_px` CSS pixels (`None` inherits the panel theme);
`copy_with(...)` derives another value and the same-named `get_*` methods read the
declared overrides. `outside` keeps a fixed data window and reserves a measured outer
band on the increasing value edge; `hide_ns=True` suppresses only supplied `ns`
results while retaining their original declaration, batch, slot and facet identity.
`Layer` snapshots expose `get_significance_layout()` and `get_significance()`;
each `LayoutNode.significance` tuple reports immutable `SignificanceComparison`
records in original annotation order with `source_index`, `placement`,
`is_hidden`, `level`, `line` and `tips`. Full and Style recipes retain the local
layout, and `apply_style` keeps supplied results and bindings.

`examples/supplied_results.py` combines independent observations, supplied trends/
intervals and illustrative display p-values. Exact capability-gated call forms
are declared in `python/lichtung_plot/_owners.py` and
`python/lichtung_plot/_native.pyi`.

## Recipes and publication

Extract a portable native declaration and supply a replacement dataset:

```python
from lichtung_plot import Canvas, line
from lichtung_plot.recipe import Recipe

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("Response")
recipe = trend.recipe("trend.toml")
later = Recipe.read("trend.toml").build(
    {"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]}
)
later.svg("later")
later.apply_style(trend.get_recipe(scope="style"))
page = Canvas.grid(1, 1).panel(0, 0, later).name_panel(0, 0, "trend")
layout = page.get_recipe(scope="layout")
filled = layout.build().panel("trend", later)
out = filled.render()
data = out.encode("png", width=960)
```

Recipes retain original selections, native configuration and named input
requirements without serializing observation rows. `Recipe.read`,
`Recipe.template`, `check` and `run` use the native grammar. Local CSV/TSV,
JSON, NPY/NPZ and Parquet readers require no optional provider. Explicit memory
inputs replace the corresponding default file source.

Named Canvas slots also accept local images, frozen Output values, and
prose. `composition.Placement` can add these resources to an existing frozen
picture using its actual `layout_report()`. `Placement(..., projection_from=path)`
borrows a panel on the composition's first base; `projection_from=(output, path)`
uses another frozen `Output`'s captured panel projection independently, including
its real plot area, scales, breaks, categories and temporal mapping, without
re-rendering that output. Only the selected supplier's needed projection
callbacks stay pinned while the placement or its holder lives, and repeated
selections reuse a lazy identity index over the frozen output's retained roots
without extra Python ownership while cloning only the selected roots; outputs
without projection roots do not build that index, and frozen outputs/composites
release unused external roots; fixed images, text, plots,
canvases and frozen fragments reject `projection_from`. In a placement recipe,
`projection_from = { frozen = { binding = "calibration" }, panel = "reference" }`
requires a native `Output` bound to `calibration`. Omit `frozen` to use the base. `Placement(..., x_axis=None,
y_axis=None)`, the same options on module and receiver `compose`, direct
`Canvas.panel(Placement)` and `CompositionPlan.then` placements select the
frozen content provider's actual scientific axes (`"x"`/`"y"` or `AxisRef`,
including secondary axes), independently of target `PlacePoint.project`.
Floating, wrong-orientation, non-scientific and responsive sources reject;
external suppliers validate eagerly while local providers validate at compose.
Primary, converted and independent selections reuse the provider's frozen
projection, retain only callback roots required by effective component axes and
present data (including explicit authored bindings that take effect), release
overridden defaults and unselected supplier branches, keep Python callback
exception identity across retries and reentrant composition, and run no
callbacks during frozen export. Recipe capture keeps explicit provider
axes on the placement, independent of the target point. `PlacePoint.axes(x, y)` accepts
independent actual rectangle coordinates (`rect.x(f)`/`rect.y(f)`) or finite
CSS-pixel numbers; mixed axes resolve on one base report before one offset and
pure fixed points normalize to `xy`. `PlacePoint.project(point, *, panel=None,
x_axis=None, y_axis=None)` accepts a `DataPosition`, a `TextPosition` mixing
`TextCoordinate.data`, `data_area_fraction`, and `figure_fraction` (with
`TextPosition.corner` rejected), or a typed `(x, y)` 2-tuple on both axes
(`DataCoordinate`, finite numeric scalars, `str` categories, `datetime.date`,
`Timestamp`/timezone-aware `datetime` preserving nanoseconds and `fold`, or
`Duration`/`timedelta`), resolves through the frozen base's actual scientific
panel projection, and supports `BoxTarget.corners`, `.offset(dx, dy)`, and
recipe round-trips. `x_axis`/`y_axis` optionally choose a non-default
scientific axis with `"x"`/`"y"` or an `AxisRef` such as
`AxisRef.secondary("top", 0)`; read-only `.x_axis`/`.y_axis` return the explicit
`AxisRef` or `None`, and the frozen output retains only the transform callbacks
needed for its actual panel projections. Bare Booleans, bare tuples, naive
`datetime`/`LocalTimestamp`, and `numpy.timedelta64` raise `TypeError` rather
than being guessed; use `DataCoordinate.key(...)` for Boolean, integer, float,
or tuple raw keys and `DataCoordinate.key_series(...)`/`category_series(...)`
for positioned series. `projected_target` reads back `(TextPosition |
DataPosition, PanelPath | None)` (`None` for non-projected points) and
`get_offset()` reads `(dx, dy)`. `save_with`, `encode`, `write_to`,
`pixels` and `pixels_into` use one publication contract. See the shared
[specifications](https://github.com/PythiaLaurus/lichtung-plot/tree/main/specs)
and the [English](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs/en/src)
and [Chinese](https://github.com/PythiaLaurus/lichtung-plot/tree/main/docs/zh-CN/src)
guides for the exact composition, appearance and recipe policies.

## Local development

Use CPython 3.10 or newer, Rust 1.96 and already-installed maturin 1.16.0. From the
workspace root, `just python-build` builds a wheel and `just python-sdist` assembles
a source archive through the same package-local backend as PEP 517. Set
`LICHTUNG_PYTHON` and `LICHTUNG_MATURIN` to select installed executables.
Use `just python-sdist /absolute/path/to/fresh-output` to keep candidate archives
separate; the default output is `target/python-sdist`.
After installing the wheel into an isolated environment,
`just python-test` runs that installation's tests. These recipes never install
tools or download dependencies.

To exercise the optional offline LaTeX tests with Tectonic 0.15.0, cached
`amsmath` and Ghostscript 10 on your machine, run
`LICHTUNG_TEST_LOCAL_LATEX=1 just python-test -k local_latex`.

The sdist backend keeps maturin's source closure and normalizes only its staged
`Cargo.lock` with offline Cargo metadata. It rejects new/changed package pins and
retargeted dependency edges, preserves every other archive member, and leaves the
single maintained workspace lock untouched. Existing output archives are not
overwritten. Use `just python-sdist` or a PEP 517 frontend, not bare
`maturin sdist`, which omits this projected-lock step. Wheel, editable and metadata
hooks remain maturin's own hooks. The sdist writer rejects nonempty config
settings rather than pretend maturin 1.16 forwards build arguments there; supply
locked/offline build arguments to the subsequent wheel operation.

Build requirements are maturin 1.16.0 and, on Python 3.10, tomli 2.5.0; neither is
a runtime dependency of `lichtung_plot`. Installed-wheel runtime regression and
independent source-backend acceptance are separate activities; the public runtime
test entry does not perform source builds.

The extension starts with `abi3-py310` for ordinary CPython. This is not a
certification of other platforms, PyPy or free-threaded interpreters.

Building a wheel from an independently unpacked sdist remains a required separate
distribution check; an in-checkout build alone does not certify source completeness
or platform support.

## Installation and distributions

Install [lichtung-plot from PyPI](https://pypi.org/project/lichtung-plot/):

```sh
python -m pip install lichtung-plot
```

Use a version matching these APIs. From 0.3.0 an ordinary Python installation
provides the native `lichtung-plot` command:

```sh
lichtung-plot fonts list
lichtung-plot template line --input-mode xy -o trend.toml
uv tool install lichtung-plot
# Inside a uv project:
uv add lichtung-plot
uv run lichtung-plot --help
```

The wheel targets are Linux x86-64 (glibc 2.28 or newer), Windows x86-64
(Windows Server 2022), and macOS arm64 (macOS 15.0 deployment target). Native
wheels use the CPython 3.10 stable ABI. See the
[release notes](https://github.com/PythiaLaurus/lichtung-plot/releases)
for release-specific platform verification and download checksums.

A matching wheel does not need a Rust compiler; building from source requires
Rust 1.96 or newer. For an offline install of a matching wheel, use
`python -m pip install --no-index --no-deps /absolute/path/to/package.whl`.
Install optional data providers separately when you use them.

The product version is inherited from the workspace Cargo metadata; maturin
supplies the Python version dynamically. The included `LICENSE-MIT` and
`LICENSE-APACHE` are exact copies of the workspace license texts, declared through
`project.license-files` for source and wheel distributions.

Distributions also carry `licenses/THIRD-PARTY-NOTICES.txt` and
`licenses/RUST-LIBRARY-LICENSE.html`. These retain upstream dependency copyrights,
license terms and Rust standard-library notices; they do not relicense those
components under the project's own license. They are static distribution inputs,
not an installation-time downloader or another runtime dependency.

The manually triggered `.github/workflows/artifact-acceptance.yml` verifies four
Rust archives, builds one shared sdist and verifies wheels and standalone
commands on fixed manylinux, native Windows x86_64 and native macOS arm64
runners. It also exercises provider-free wheel, uv project and uv tool commands.
It only retains candidate artifacts and evidence;
it neither publishes packages nor certifies a platform before its checks pass.
`just python-artifact <archive> [platform] [output]` inspects actual archive
metadata, license texts, typing payload and wheel RECORD hashes without importing
the extension. A wheel requires its explicit expected platform tag.
