<a id="composition"></a>
## Facets and Canvas

[简体中文](../zh-CN/index.html#composition)

Composition has two levels: split one plot into row, column, grid or wrapped
facets, or arrange plots, text, tables and fixed content on a Canvas. Panels
can share axes, align their plot areas, add side components and combine into
reports or LaTeX plates.

### Facets: split one plot

Use `FacetSpec::row`, `column`, `grid` or `wrap` (with a positive column
count) to split one plot into facets. When the plot is placed in a Canvas cell,
`PanelPath::from((0, 1)).facet("B")` addresses the panel for original key `"B"`
in that cell. Panels inherit the plot's effective theme; to style one panel
differently, use
`plot.theme_in(PanelPath::root().facet("B"), Theme::science())?`, and pass
`None` to restore inheritance. The panel theme controls strips and plotting
areas; shared titles and gaps follow the parent plot theme.

Levels appear in first-occurrence order unless you set an order. Put B first
with `FacetSpec::column(stations).column_order(["B", "A"])?`; list every
original key exactly once. `row_order` and `column_order` work independently on
grids, while `column_order` sorts keys before a wrapped layout folds them into
rows. To reorder a plot after editing it, clone its `get_facet()`
specification, change the order and pass it back to `facet`. Edits follow the
original keys, and a new specification replaces the split.

Use `spec.empty(FacetEmpty::Keep)` to keep empty combinations of observed
levels. For example, add
`PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "No sample")?.facet(("S", "a"))`
when S and a occur separately but never together. The empty panel has a theme
and strip, but no scientific axes or data. Broadcast targets and
`select_panels` still visit only panels with observations.

Use `spec.axes(FacetAxes::OuterLabels)` to keep tick marks on every panel while
labeling only the bottom of each column and the left of each row; `Outer` also
hides inner tick marks. For an independent plot root, use
`series.facet_axes(FacetAxes::OuterLabels)`. A short final row still shows
labels on the lowest occupied panel of each column. When free x scales have
different spans, combine
`spec.scales(FacetScales::FreeX).space(FacetSpace::ByXSpan)` to give each
column room proportional to its largest visible span after breaks; `ByYSpan`
does the same for rows and `ByBoth` for both. Label space and minimum panel
sizes are reserved first.

To style or edit ordinary panels in one region, define a reusable selection
such as `let north = PanelSelection::new().row("N").margins(false);`, resolve
it with `let cells = plot.select_panels(&north)?;`, and pass `cells` to
`theme_in` or `axis_in`. The resolved paths stay fixed, so you can reuse
`north` on another plot to select its matching stations. Mounted Matrix and
Marginal regions use explicit paths such as
`PanelPath::root().matrix(x, y)` or `.marginal(MarginalRegion::Right)`,
prefixed with `facet(...)` under a `Faceted` root. `theme_in`, `axis_in` and
`overlay_with` apply to that mounted child; a `ViewTarget::members([...])?`
list applies an edit once per region even when paths repeat. Built-in regions
without a mounted child (such as the default kernel-density, density or
scatter panels) are selected separately; mixing them with mounted regions in
one batch fails before any change. Inset `target` selections follow their own
rule and may combine both. Region paths follow original variable or region
keys through reordering and rebinding, and whole-facet selectors never descend
implicitly into Matrix or Marginal children.

To draw grid lines on panel B at panel A's tick positions, use
`plot.component_with(GridLines::major(&Axis::from_panel(PanelPath::root().facet("A"), AxisRef::X)), ViewTarget::facet("B"))?`.
Grid lines attached without a target apply to every occupied panel. To float a
label over B without reserving layout space, use
`plot.component_with(Placement::at(Text::new("detail"), (12., 8.))?, ViewTarget::facet("B"))?`.
The offset starts at B's plot-area top left; `ViewTarget::Each` gives every
plot area its own origin and projection. To edit a shared component, call
`.declaration()` on the reference from either panel. To add a detail view to
B, use `plot.inset_with(&detail, rect, InsetOptions::default().facet("B"))?`.
Rectangles start at B's plot-area top left; `.target(cells)` accepts a
`select_panels` result, and `.target(ViewTarget::Each)` targets every occupied
panel. Inset paths are numbered from zero across the whole plot: if the first
inset targets only A and the second targets every panel, B's first visible
inset is `PanelPath::root().facet("B").inset(1)`.

Use `canvas.legend_policy(CanvasLegendPolicy::Shared)` to merge compatible
legends from a row-faceted plot and its neighbours. To select an entry
contributed by a particular panel, pass the panel's full path to
`LegendRef::owner`, for example `PanelPath::from((0, 1)).facet("B")`; that
panel must actually contribute the entry, even if another panel uses the same
palette.

#### Facet maps, columns and shared legends

Use `Plot::facet_map(spec, inputs, draw)?` to build each panel from its group's
original rows; the same draw forms work with `Faceted::map_facets` and
`facet_margins_draw`. Passing an existing `Plot` by value or reference creates
an independent draw: every panel gets a snapshot with its own rows, source IDs
and callbacks, stored as `draw.plot`, and later `source_rows` rebinding on the
outer plot does not rewrite it. A recipe-portable projected draw starts with
`PanelDraw::recipe(&pair)` and binds panel inputs, for example
`.bind("x", PanelRole::X)?` and `.bind("y", PanelRole::Y)?`; the recipe stores
it as `draw.recipe`. A plain function builds each child at attachment time in
the current process. Full recipe capture rejects the function at its draw path
(`faceted.map.draw` here) instead of calling it again. With
`.facet_margins(["site"])?`, subtotals use the original rows from all sites
even when site sizes differ.

```rust
use lichtung_plot::{
    data::{DataRole, PanelData, PanelDraw, PanelInputs, PanelRole, SourceRows},
    layout::{FacetSpec, PanelPath},
    CategoryValues, NumericValues as N, Plot, Result,
};

fn facet_draws() -> Result<()> {
    let fit = Plot::line(N::new("x", [0., 4.]), N::new("y", [1., 5.]))
        .source_rows(SourceRows::new([70, 71])?);
    let spec = FacetSpec::column(CategoryValues::new("site", ["A", "B", "A"])?);
    let inputs = PanelInputs::new()
        .numeric(DataRole::X, N::new("x", [1., 2., 3.]))?
        .numeric(DataRole::Y, N::new("y", [3., 4., 5.]))?
        .source_rows(SourceRows::new([10, 11, 12])?)?;
    let page = Plot::facet_map(spec.clone(), inputs.clone(), &fit)?
        .source_rows(SourceRows::new([21, 22, 23])?)?;
    let a = PanelPath::root().facet("A");
    assert_eq!(
        page.get_panel(&a)?.data(DataRole::X)?.source_rows().map(SourceRows::as_slice),
        Some(&[70, 71][..])
    );

    let pair = Plot::scatter(N::new("x", [0.]), N::new("y", [0.])).get_recipe()?;
    let projected = PanelDraw::recipe(&pair)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let _ = Plot::facet_map(spec.clone(), inputs.clone(), projected)?.get_recipe()?;

    let local = PanelDraw::function(|s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)));
    let local_page = Plot::facet_map(spec, inputs, local)?;
    local_page.render()?;
    assert!(local_page.get_recipe().is_err());
    Ok(())
}
```

A Full recipe stores this draw rule under `faceted.map`. Change the measurement
selector in `faceted.map.inputs.fields` and rebuild to update both panels and
subtotals; edits still follow original keys after reordering. A function draw
can render an output, but a Full recipe cannot store the function itself.

For independently authored plots, `Plot::facet_series` returns a `Faceted`
root with the same ordering rules.
`series.legend_policy(CanvasLegendPolicy::Shared)` merges compatible legends
at the level of the independent grid; add
`.legend_composition(LegendComposition::Separate)` for separate sections.
Returning to `PerPlot` restores the child legends.

Rust components target a facet as shown above with
`plot.component_with(item, ViewTarget::facet("B"))` or
`plot.component_with(item, ViewTarget::Each)`. A component attached without a
target covers every occupied panel, except that rails, borrowed axes and
floating placements need an explicit target. In Python, use
`plot.component(item, *, side=..., gap=..., facet=..., target=...)` or the
`Placement`/`at=`/`box=` shorthands. `facet=` keeps one literal original key
(including `"all"` and tuple keys), while `target=` accepts `"all"`, a
`PanelPath`, a path sequence or a `PanelSelection`. `get_components()` returns
views whose `get_target()` reads the target; reattaching a view keeps that
target unless `facet=` or `target=` replaces it.

### Arrange panels on a Canvas

`Canvas::grid` creates a declared row-major grid. `panel` places one item (a
Plot, text, element, nested Canvas or fixed content) in its cell, and
`panel_span` places it over a positive rectangle anchored at its top-left;
covered cells belong to that span rather than creating additional panels.
Strict insertion rejects overlapping `Plot` or `TextPanel` content in either
order.

`set_panel` and `set_panel_span` overwrite a region explicitly. Any
intersecting `Plot` or `TextPanel` is removed as a whole, even if only a
covered cell overlaps; all its old cells become free, including cells outside
the new rectangle. For example, replacing `(1, 1)` in `A A B / A A C` leaves
`. . B / . X C`. Touching edges without shared cells do not overlap. The span,
bounds and replacement item are checked before anything is removed. Existing
headers and range groups are not rewritten for you; they are checked again
against the resulting grid and can reject the edit.

```rust
{{#include ../../../../crates/lichtung-plot/examples/11_canvas_spans.rs:example}}
```

A spanning Plot draws one continuous body with one set of axes, prose and
guides. Row titles cannot cut through its footprint. Shared categorical row
bands require matching vertical spans and complete category/selection policies;
`FirstColumnPerRow` does not guess correspondence between bands of unequal
heights. Parent geometry overrides standalone sizing requests embedded in the
child, while declared tracks still position headers independently of panel
rectangles.

A Canvas takes its theme from an explicit theme, the default in effect when it
was created, or Publication, in that order. Children without an explicit theme
inherit the effective root theme; an explicit child theme replaces it
completely. Canvas appearance styles root prose, headers, TextPanel and
Shared-guide chrome, while scientific child marks and axes use Plot
appearance.

```rust
{{#include ../../../../crates/lichtung-plot/examples/04_canvas_themes.rs:example}}
```

Use `range_group("x", ["overview", "detail"])` in Python, or
`range_group(AxisRef::X, ["overview", "detail"])` in Rust, to share the
automatic continuous horizontal domain of two named plots. Both languages also
accept coordinate pairs for grid anchors and complete `PanelPath` values
through nested Grid, Split and Free mounts; repeated mounts stay independent
unless explicitly grouped. Python `mode="ticks"` (Rust
`range_group_with(AxisRef::X, RangeShare::Ticks, panels)`) also shares major
and minor tick positions and formatting; the default domain mode keeps each
panel's tick generation and formatting. Consistent explicit windows take
priority, and conflicting windows or incompatible tick declarations reject
before callbacks. Python `clear_range_group(axis=None)` (Rust
`clear_range_group` / `clear_range_groups`) removes only groups declared at
that Canvas level; removing or replacing a mount that a group depends on fails
atomically. Shared guides match entries by original raw key and compatible
paint, with Canvas styling; conflicting aliases or styles fail instead of
being merged heuristically. See [themes](#themes).

For a row-faceted plot, select an occupied panel with
`PanelPath.root().panel("study").facet(("N", "dry"))` in Python or
`PanelPath::from("study").facet(("N", "dry"))` in Rust. To share only its
horizontal axis with a peer, first free that direction in the facet grid
(`facet_scales("free_x")` or `FacetScales::FreeX`). Empty intersections and
the whole facet grid are not single axes. Full recipes resolve the key again
after new data is bound.

#### Names, reservations, tracks and alignment

Use `name=` when placing a panel or reserving space with `reserve`. A name
selects the same whole footprint as its numeric anchor;
`name_panel(row, column, name)` names an existing panel, and `slots()` lists
the declared anchors. Replacing occupied space requires explicit
`overwrite=True`. Rust uses `panel_named(name, item)`,
`set_panel_named(name, item)` and `reserve(row, column, (min_width, min_height))`;
pass a native `TextPanel` to `panel` for prose. Scientific lookups use
`PanelPath::panel_named` (Python `PanelPath.root().panel(name)`).

```python
from lichtung_plot import Canvas, line

trend = line(x=[0, 5, 20], y=[1, 2, 3])
page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Retained observations.")
```

`layout.TrackSize` controls how Canvas rows and columns get their size:

- `natural()` follows content without absorbing free space.
- `fixed(css_px)` keeps an exact size.
- `weight(w)` keeps content preferences and divides only the surplus left after
  other needs.
- `minmax(min_px, max_px)` bounds a content-sized track.
- `aspect(opposite_index, width_per_height)` derives a track exactly from one
  opposite-axis track: a column's width is the settled height of the opposite
  row times the ratio, and a row's height is the settled width of the opposite
  column divided by it.

Only that one opposite track participates, excluding gaps and gutters. The
ratio must be finite and positive and the index must fit the Canvas shape.
Aspect tracks are exact like fixed tracks: they do not grow with content or
absorb surplus. Track declarations are immutable; setters and clear methods
return the same Canvas.

```python
from lichtung_plot import Canvas
from lichtung_plot.layout import TrackSize

tracks = (Canvas.grid(2, 2)
    .column_track(0, TrackSize.weight(1))
    .column_track(1, TrackSize.weight(3))
    .row_track(0, TrackSize.fixed(80))
    .row_track(1, TrackSize.minmax(40, 160)))

assert tracks.get_column_track(1) == TrackSize.weight(3)
tracks.clear_row_track(0)  # restore ordinary allocation
```

Rust chains the same `TrackSize` factories on Canvas; recipe capture rejects
track declarations it cannot represent.

Use `Canvas.align("x", ["upper", "lower"], box="plot_area", edges="both")` in
Python, or `Canvas::align(AxisRef::X, ["upper", "lower"])?` in Rust, to align
both edges of direct sibling Plots' actual plot areas at one Canvas level.
Python `edges` also accepts `"start"`, `"end"`, `"center"` and `"baseline"`;
start and end refer to physical CSS left/right or top/bottom and never follow
a reversed axis. Panel selectors accept names, `(row, column)` anchors or
`PanelPath`. `alignments()` returns immutable `layout.AlignmentGroup` values
(`axis`, resolved `panels`, `box`, `edges`) in declaration order;
`clear_alignments()` and `clear_alignment(axis)` return the same Canvas.
Alignment changes only geometry: each member keeps its own domain, ticks,
transform and labels, and `range_group`/`scale_group` still enforce their
scientific checks.

`box="allocated"` targets the boxes given to direct filled grid anchors or
free panels, including text, elements, axes, images and nested Canvases;
`plot_area` requires sibling Plots with one direct scientific area. Invalid
options, selectors, duplicate panels, fewer than two members, cross-level
targets and non-Plot plot-area targets reject without changing the Canvas.
Python `box` accepts `"plot_area"` or `"allocated"`, matching
`AlignmentBox::PlotArea` and `AlignmentBox::Allocated`. Rust uses
`AlignmentOptions::allocated(edges)` or `AlignmentOptions::edges(edges)`;
`group.get_box()` (Python `AlignmentGroup.box`) reports `AlignmentBox::PlotArea` or `AlignmentBox::Allocated`.

```rust
use lichtung_plot::{coordinates::AxisRef, AlignmentEdges, AlignmentOptions, Canvas};

fn align_notes(page: Canvas) -> lichtung_plot::Result<Canvas> {
    page.align_with(
        AxisRef::X,
        ["notes", "chart"],
        AlignmentOptions::allocated(AlignmentEdges::Both),
    )
}
```

The panels use the common horizontal interval inside their original
allocations; text wraps at that width. Start or End moves only the selected
edge, and Center matches midpoints. Choose filled grid anchors or free panels
on the same Canvas, including a nested Canvas treated as one item.
`RectRef::panel` reports the final box; grid cells and authored free rectangles
keep their original bounds. Layout fails if a hard minimum cannot fit. For
sibling Plots, default `Canvas::align` aligns their scientific plot areas,
while `AlignmentOptions::allocated` aligns their outer panel boxes. Python
reads `AlignmentGroup.box`.

To align a formula with a smaller label, align their first text baselines on
Y:

```rust
use lichtung_plot::{coordinates::AxisRef, AlignmentOptions, Canvas, Text};

fn reading() -> lichtung_plot::Result<Canvas> {
    Canvas::grid(1, 2)?
        .size(540, 260)
        .panel(0, 0, Text::new("Reading"))?
        .panel(0, 1, Text::math(r"\frac{8}{3}"))?
        .align_with(AxisRef::Y, [(0, 0), (0, 1)], AlignmentOptions::baseline())
}
```

```python
from lichtung_plot import Canvas, Text

page = (Canvas.grid(1, 2).size(540, 260)
    .panel(0, 0, Text("Reading"))
    .panel(0, 1, Text.math(r"\frac{8}{3}")))
page.align("y", [(0, 0), (0, 1)], box="allocated", edges="baseline")
```

A `TextPanel` uses its first title line, or its first body line if there is no
title. Standalone text elements and responsive text components can join the
same alignment when they have a measured horizontal baseline. Each panel keeps
the lines selected at its assigned width; boxes may start at different heights,
and edge or center constraints can apply together. Layout fails if a baseline
is missing or tilted, or if selected content cannot fit inside the original
boxes. `clear_alignment(&AxisRef::Y)` removes all Y alignments while keeping X
alignments. Python `edges="baseline"` requires `box="allocated"` (it does not
switch boxes for you); X, `"plot_area"`, and members without a real horizontal
baseline reject natively.

#### Panel tags, collected axes and layout reports

`PanelTagSequence` describes automatic panel identifiers with `lower_alpha`,
`upper_alpha`, `decimal`, `lower_roman` and `upper_roman` factories. In Python,
factories accept `prefix`, `suffix`, `start` (default 1; Roman numerals
1–3999), `direction` (`left_to_right` or `right_to_left`) and `nested`
(`flatten` or `restart`). `Canvas.auto_panel_tags(sequence)` attaches the rule,
`get_auto_panel_tags()` reads it back and `None` clears it. Tags visit occupied
plots in grid row order, skipping empty cells, reservations, plain text and
empty facet cells; `right_to_left` reverses columns within each row; nested
groups share one count with `flatten` or restart with `restart`.
`Canvas.collect_axes(policy)` and `Canvas.collect_axis_titles(policy)` accept
`"none"`, `"x"`, `"y"`, `"both"` or a `CollectAxes` member, with matching
getters. `LayoutReport` exposes selected tags through `LayoutNode.panel_tag` and
describes axes that were actually drawn once as `AxisCollection` values with
`axis`, `kind`, `owner` (the surviving display) and `members` (contributing
panels). Full and Layout recipes keep automatic sequences and collection
policies; Style does not replace them.

```python
import lichtung_plot as lp
from lichtung_plot.layout import (
    AxisCollectionKind,
    CollectAxes,
    LayoutRole,
    PanelTagSequence,
)

def chart(y):
    return lp.scatter(x=[0.0, 1.0, 2.0], y=y).y_label("Value")

page = (
    lp.Canvas.mosaic([["left", "right"]]).size(720, 320)
    .panel("left", chart([2.0, 3.0, 4.0]))
    .panel("right", chart([1.0, 4.0, 2.0]))
    .range_group("y", ["left", "right"], mode="ticks")
    .auto_panel_tags(PanelTagSequence.lower_alpha(prefix="(", suffix=")"))
    .collect_axes("y")
    .collect_axis_titles("y")
)
assert page.get_auto_panel_tags() == PanelTagSequence.lower_alpha(prefix="(", suffix=")")
assert page.get_collect_axes() is CollectAxes.Y
assert page.get_collect_axis_titles() is CollectAxes.Y
report = page.layout_report()
tags = []
def collect(nodes):
    for node in nodes:
        if node.role is LayoutRole.PANEL_TAG and node.panel_tag is not None:
            tags.append(node.panel_tag.source)
        collect(node.children)
collect(report.nodes)
assert sorted(tags) == ["(a)", "(b)"]
assert {(group.axis.kind, group.kind) for group in report.axis_collections} == {
    ("y", AxisCollectionKind.TICKS),
    ("y", AxisCollectionKind.TITLE),
}
```

Inspect a rendered figure's actual bounds with `out.layout_report()`:

```python
from lichtung_plot.layout import RectRef

out = page.render()
report = out.layout_report()
area = report.rect(RectRef.plot_area("left"))
right_box = report.rect(RectRef.panel("right"))
```

The report uses CSS pixels from the output's top-left corner. `grid_cells`
lists declared grid cells in row-major order and distinguishes empty, filled,
reserved, vacant and covered cells. `RectRef.slot(row, column, *, owner=None)`
selects the complete footprint of an unfilled reservation or vacant cell,
defaulting to the root grid; pass a `PanelPath`, `(row, column)` anchor or
panel name as `owner` to select a cell in a nested grid (Rust:
`RectRef::slot(row, column).slot_owner(owner)?`). `paint_order` lists closed
drawing batches from back to front; `boundaries` names the stable gaps between
adjacent batches. In Rust, read the same geometry with
`out.layout_report()?.rect(&RectRef::plot_area("left"))?`. Reading an existing
report does not rerun preparation or layout.

#### Free, split and nested canvases

Finish configuring each child before inserting it. Canvas copies are
independent: editing one copy leaves earlier copies unchanged. In Rust,
`place_panel(row, column, row_span, column_span, item, overwrite)` edits a
Canvas in place and leaves it usable after an error. Each export renders the
current configuration again.

`Canvas.split(*, x_cuts=(), y_cuts=())` (Rust `Canvas::split(x_cuts, y_cuts)?`)
creates an ordinary Canvas grid with explicit axis cuts. Cuts are an ordered
sequence of CSS-pixel numbers (booleans are rejected) or
`layout.PositionComponent` values (`fraction(f)`, `percent(v)`, `px(v)` or
`PositionComponent(fraction, offset)`), preserving CSS pixels and explicit
fractions in declaration order. `get_x_cuts()` and `get_y_cuts()` return
`PositionComponent` values whose `get_fraction()` and `get_offset()` read the
declaration. Split canvases follow the same theme, panel, copy, overwrite and
grid-gap rules as `Canvas.grid`; invalid cuts fail instead of being sorted or
ignored. Full and Layout recipes reject split canvases, including placements
and composition plans that carry cuts, while Style capture and `apply_style`
preserve declared cuts.

`Canvas.free()` creates a gridless canvas. Place content with
`canvas.panel(item, *, rect, name=None)` using a fractional
`(left, top, width, height)` tuple, `LayoutRect.fraction(...)` or
`.pixels(...)`, or use `canvas.panel(item, *, at=... | box=..., name=None)`.
`at` accepts a CSS-pixel point or `PlacePoint`; `box` accepts a CSS-pixel
rectangle, `RectRef` or `BoxTarget`. Both accept the usual `Placement` options
(`fit`, `position`, `anchor`, `width`, `height`, `boundary`, `projection_from`,
`x_axis`, `y_axis` and `image_rendering`). Pass a complete `Placement` as
`canvas.panel(placement, name=...)`; `rect`, `at`, `box` and a complete
`Placement` are mutually exclusive, and duplicate targets or conflicting
options reject. `free_panels()` returns declared free items in current paint
order with their canonical `PanelPath`, optional name and declared `LayoutRect`
(`None` for placement free items); `get_rect(path)` reads the declaration and
`set_rect(path, new_rect)` returns the same canvas for `LayoutRect` items. In
Python, `move_free_panels(targets, /, *, before=None, after=None, to=None)`
reorders direct free panels in stable paint order and requires exactly one of
`before`, `after`, or `to="above"|"below"` (top or bottom of the paint order);
`remove_free_panels(targets, /)` removes panels atomically without reusing
their identities, and `replace_free_panel(path, item, /)` replaces content or
a complete `Placement` while keeping the path, name and declaration and
invalidating old element references. Targets accept one `PanelPath` or name,
or an iterable. All three return the same canvas; duplicate, cross-level,
dependency or stale failures commit nothing. Named and unnamed free panels
work alongside grid and split panels; `RectRef.panel(path)` in
`Output.layout_report()` reports the frozen measured `Rect`, not the authored
rectangle.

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
board.remove_free_panels("right")                # removes the right panel
```

`canvas.subgrid(row, column, child, *, row_span=1, column_span=1)` places a
nested Canvas at a grid anchor and returns the same canvas; `canvas.panel`
also accepts a child Canvas in the usual grid, span, named/overwrite and
free-rect forms (image options are rejected). The child's current
configuration is copied on insertion, so later edits to either Canvas do not
affect the other, and failed edits leave it unchanged. Address nested panels
with full prefixed `PanelPath` values so sibling subgrids may reuse local names
in `LayoutReport.rect`, `Output.text_metrics`, `PickFrame.project`/`unproject`
and pick hits. Bind nested reserved or vacant cell anchors with
`RectRef.slot(row, column, *, owner=None)` (default root grid; `owner` may be a
`PanelPath`, `(row, column)` anchor or panel name, including canonical
free-panel paths), and pass them to `LayoutReport.rect`,
`Placement(..., slot=/box=)`, `Canvas.panel(Placement)` and `Output.compose`.
Nested Canvas levels support standalone axes, borrowed axes, Plot `GridLines`,
local `Element` rail components, fixed images and frozen content in the same
way. A single-step borrowed name resolves only within its declaring level and
never falls back to an outer Canvas; use a multi-step `PanelPath` to borrow
from an outer level. Nested fixed images and frozen content keep their own
frame and do not expose internal axes or projections as layers of the
containing Canvas.

### Tables

In a hand-written table, `cell(row, column)` addresses the body from zero. A
header changes what readers see; the column key remains its original index. The
example highlights a count without changing its source value, then replaces a
missing count with a separate observation:

```python
from lichtung_plot import Color, NumericFormat, table
from lichtung_plot.plots import CellStyle

counts = table(rows=[
    ["North", 9007199254740993, 0.125],
    ["South", None, 0.25],
]).column_headers(["Site", "Count", "Rate"])
counts.table_value_format(2, NumericFormat.from_specifier(".1%"))
north = counts.cell(0, 1)
highlight = CellStyle(fill=Color.hex("#e1f0ed"))
counts.set_cell(0, 1, north.copy_with(style=highlight))
assert counts.cell(0, 1).source == north.source
counts.set_cell_value(1, 1, 16)

recipe = counts.get_recipe()
assert {b.name for b in recipe.bindings()} == {"rows", "cell"}
updated = recipe.build({
    "rows": [["North", 11, 0.125], ["South", 14, 0.25]],
    "cell": 19,
})
assert updated.cell(0, 1).value == 11 and updated.cell(0, 1).style == highlight
assert updated.cell(1, 1).value == 19
assert north.value == 9007199254740993
assert b"12.5%" in updated.encode("svg", preserve_text=True)
```

Both bindings are required: `rows` supplies the original positions and `cell`
supplies the replacement at `(1, 1)`. To change only displayed text, use
`old.copy_with(display="pending")` on an existing cell; `display=None`
restores formatting from the current value. `Table.empty(rows, columns)`
leaves empty cells; insert a real cell with `set_cell` before using
`set_cell_value`.

For a named table, select displayed fields with `columns`. Here the ID column
supplies row identity without appearing in the table. When February's rows
arrive in reverse order, the display override follows ID 10 and the original
key `cost`, and the new decimal value keeps its trailing zero:

```python
from decimal import Decimal
import polars as pl
from lichtung_plot import cols, table

jan = pl.DataFrame({"id": [10, 20], "cost": [Decimal("1.00"), None]})
costs = table(jan, columns=cols["cost"]).source_rows("id")
old = costs.cell_by_key(10, "cost")
costs.set_cell(0, 0, old.copy_with(display="reviewed"))

feb = pl.DataFrame({"id": [20, 10], "cost": [None, Decimal("2.50")]})
updated = costs.get_recipe().build({"data": feb})
cell = updated.cell(1, 0)
assert cell.value.as_tuple() == Decimal("2.50").as_tuple()
assert cell.display.source == "reviewed"
assert updated.table_field(0).key == "cost"
assert not updated.cell_by_key(20, "cost").is_valid
```

### Images, frozen panels and composition

Fixed images can sit beside scientific panels. A local image is captured when
placed, including any local drawing dependencies of an SVG file. The following
snippet creates small local SVG files and reuses `trend` from the named-panel
example; no external media is needed:

```python
from pathlib import Path
from lichtung_plot.composition import ImageAsset

Path("sample.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="240">'
    '<rect width="320" height="240" fill="#d9e8f5"/>'
    '<circle cx="160" cy="120" r="72" fill="#3b6fb6"/></svg>'
)
Path("logo.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48">'
    '<rect width="96" height="48" rx="8" fill="#d08042"/></svg>'
)
photo = ImageAsset.from_path("sample.svg")
figure = Canvas.grid(1, 2).panel(0, 0, trend)
figure.panel(0, 1, photo, width=320, height=180,
             fit="cover", position="bottom")
# Existing Output values can also be passed directly to panel.
```

Rust accepts the same sources through `panel`. Describe an image frame with
`PanelImage::new("sample.svg").size(320., 180.).fit(ObjectFit::Cover).position(ObjectPosition::bottom())`
from `composition`. Specify both dimensions to fix the frame, or one dimension
to infer the other from the aspect ratio; omit both to use the allocation. A
PNG's intrinsic size is its pixel size; an SVG `viewBox` supplies only a ratio,
while explicit `width`/`height` give it an intrinsic size. With a 320×240 image
and a 320×180 frame, contain shows the complete 240×180 image centered; cover
with bottom alignment keeps 320×240 and clips its upper 60 pixels. The other
fit modes are fill, none and scale-down. Set
`image_rendering="crisp-edges"` for nearest-neighbour PNG sampling.

A frozen `Output` keeps its viewport and text geometry. Placed as fixed
content, including inside a nested Canvas, it does not expose its internal axes
or projections as new Canvas scientific layers. Nested fixed images and frozen
content use the same frame sizing, clipping and picking rules. Preserve-text
SVG keeps text selectable; PNG and outlined SVG use the same frozen glyphs. For
SVG text, `out.image_font_substitutions()` reports the host's actual font
substitutions. If the requested output cannot faithfully convert
device-specific colour or effects, the call reports it.

Freeze the base once, then place independently prepared content into a reserved
cell or over the frozen page:

```python
from lichtung_plot import compose
from lichtung_plot.composition import Placement
from lichtung_plot.layout import PlacePoint, RectRef

page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=320, min_height=240)
out = page.render()
comp = compose(out, [
    Placement(photo, slot=(0, 1)),
    Placement("logo.svg", at=PlacePoint.on(
        RectRef.plot_area("overview"), "top_right"
    ), anchor="top_right", width=64),
])
comp.svg("plate")
```

To tell apart repeated copies of a point, use the chart itself as the base and
call `render_for_picking()`; `frame.output` saves the same page you queried.
Here observation 904 also appears in the upper-left corner:

```python
from lichtung_plot import scatter
from lichtung_plot.composition import CompositionPlan, Placement

chart = scatter(x=[1., 2., 3.], y=[1., 2., 3.]).source_rows([17, 904, 23])
point = chart.element_ref().row_id(904)
plan = CompositionPlan(chart, [Placement(point, box=(8., 8., 24., 24.))])
frame = plan.render_for_picking()
original = frame.hit_test(*frame.project(2., 2.))[0]
copy = frame.hit_test(20., 20.)[0]
assert original.source_rows == copy.source_rows == (904,)
assert original.placement_index is None and copy.placement_index == 0
```

The base has no placement index. New items are numbered from zero across all
`then` steps in declaration order, even when inserted behind an earlier item.
Hits follow visible paint order. A whole frozen output can cover a point but
does not supply observation identities; to keep a point's identity, place its
reference or captured `DrawnElement`. Rust uses `plan.render_for_picking()?`
and `hit.placement_index()`.

`Text` and `TextPanel` can be placed directly without a wrapper Canvas. `Text`
uses only the body role; `TextPanel` keeps title and body. Standalone prose
keeps the TextPanel body padding and does not add Canvas outer `root_padding`.
Box placement without `fit` relayouts prose to the target constraints; explicit
`fit` lays out the natural viewport first and then scales it.

```python
from lichtung_plot import Text
from lichtung_plot.layout import TextPanel

plate = out.compose([
    Placement(Text("Recheck 2"), at=(24, 16)),
    Placement(TextPanel("Note", "Wrapped body text"), box=(24, 44, 240, 120)),
    Placement(TextPanel("Scaled", "Body"), box=(24, 180, 80, 30), fit="contain"),
])
```

Rust uses `Placement::at(&Text::new("Recheck 2"), point)?` and
`Placement::boxed(&TextPanel::new("Note", "Body")?, frame)?`; `compose` also
accepts text directly as a base.

`Placement(..., projection_from=path)` borrows the named frozen panel on the
composition's first base; pass `projection_from=(src_out, path)` (Rust
`.projection_from((&src_out, path))`) to borrow the actual panel projection
from a separate frozen `Output`. The supplier's plot area, directions, scales,
breaks, categories and temporal mapping are used only to prepare the newly
placed `Element`/`Layer` or `read_element` `Primary` layer; data tables are not
copied, the supplier is not rerendered, and its private scales, titles and
locators are not run. Supplier and target panel paths resolve independently,
including root and child panels with the same name. A flat `ImageAsset` base
can receive such a new declaration with an explicit box or point; target
`PlacePoint.project` and rectangle references still resolve only against the
first base. Authored data-axis bindings are checked before preparation against
the supplier's frozen axis kind (numeric, exact temporal or categorical) and
original category keys: mismatches or unknown present keys fail, missing
observations remain skippable, and one-axis roles validate only the axis they
use. Callbacks required by the selected supplier panel remain usable for the
placement; exporting a frozen output or composite does not rerun them. Fixed
images, text, plots, canvases and frozen fragments reject `projection_from`. In
a recipe, `projection_from = { panel = "survey" }` borrows a panel from the
base; for a separate output use
`projection_from = { frozen = { binding = "calibration" }, panel = "reference" }`
and supply that native `Output` under `calibration` when rebuilding. A PNG
cannot supply a panel projection.

`Placement(..., x_axis=..., y_axis=...)` — and the same options on module
`compose`, receiver `compose` on `Output`, `Composite`, `Plot`, `Canvas` and
`ImageAsset`, direct `Canvas.panel(Placement)`, and `CompositionPlan.then`
placements — selects the frozen content provider's actual horizontal and
vertical scientific axes independently of target `PlacePoint.project`.
`x_axis`/`y_axis` accept `"x"`/`"y"` or an `AxisRef` such as
`AxisRef.secondary("top", 0)`; floating axes, wrong orientations,
non-scientific content and responsive groups reject immediately. External
`projection_from=(out, path)` validates selected provider axes while building
the placement; local path providers validate during composition. Primary,
independent and converted secondary axes reuse the frozen range, scale,
direction, breaks, temporal/category mapping and conversion callbacks for
authored `Element`/`Layer` content and `read_element` `Primary` layers, while
explicit authored axis bindings remain supported. Content is never retrained
or switched per point. Callbacks needed by the effective content axes remain
usable; exports and frozen readback never rerun them, and original Python
callback exceptions keep their identity across retries and re-entrant
composition. The recipe stores content `x_axis` and `y_axis` on the placement,
separate from the target point's axes.

Independent authored `coordinates.Axis` and `Ticks` values can be placed
directly without a wrapper Canvas, including as the base of
`compose(axis, ...)` and in the recipient `compose` forms. They use normal axis
measurement, tick and text layout, and frozen text/metrics readback; exact tick
labels keep structured `Text` (including math and `alt`). `at`, `box` and
reserved `slot` placements support explicit sizing and `fit`. Editing keeps
callbacks available and propagates exceptions unchanged; frozen exports and
readback do not rerun them. Borrowed `Axis.from_panel(...)` primary axes,
`AxisRef.secondary(side, index)` copies and their `Ticks.major`/`Ticks.minor`
bands from a frozen base are also accepted by `compose` and re-measured on the
destination span from frozen ticks, labels, explanations, mappings and scaled
minor positions without replaying supplier callbacks. Same-side axis indices
(including hidden declarations), source visibility, converted/independent
direction and breaks, exact temporal values, natural/minimum widths, `fit`
scaling and label-overlap rejection are preserved; missing or non-projectable
sources report addressed diagnostics. `GridLines`, floating axes and standalone
axis placement recipes remain rejected.

```python
from lichtung_plot.coordinates import Axis, Ticks

axis = Axis.bottom(window=(0, 13), title="duration", major=[(0, "start"), (2, "mid"), (13, "end")])
plate = out.compose([
    Placement(axis, at=(15, 16), width=794),
    Placement(Ticks.major(axis), box=(40, 176, 620, 100)),
])
```

Independent authored `Legend::groups`, `LegendGroup` (including colorbars),
`LegendEntry` and `LegendSymbol` values can be placed directly without a
wrapper Canvas. They use the same legend layout, font measurement and key boxes
as in a plot, on transparent paper with no Canvas padding or invented title.
Direct sources use Publication; an editable Canvas reserved-cell placement
inherits the actual parent theme. Box or slot placement without explicit `fit`
relayouts the legend under the target constraints; explicit `fit` lays out the
natural viewport first and then scales it.

On a frozen native `Output`, Rust composition can also copy a legend from the
existing figure. `Placement::at/boxed/in_slot(Legend::shared() | Legend::from_panel(path), ...)`
freezes the accepted effective legend without rerunning formatter, edit or
build callbacks and leaves the base unchanged. `Legend::shared()` copies only
the root Canvas Shared legend; Shared legends of nested Canvases stay local.
`Legend::from_panel(path)` accepts the full resolved path to a Plot across
nested Canvas grids and free panels, including downward cross-level paths,
repeated mounts, static inset children and actual Marginal regions (which
select their parent Plot's legend), and rejects non-Plot paths, forged
subpaths, and missing or hidden legends. The new placement reflows through
normal legend measurement and `fit`, and fails on hard fit misses.

For a row-faceted Plot, use the Plot path or any occupied facet to move or copy
its entire merged legend. These are aliases: only one editable destination can
take the legend. Heatmap and Beeswarm have a legend per occupied facet, so
specify the exact path, for example
`Legend::from_panel(PanelPath::from("temperatures").facet(("N", "wet")))`. An
empty intersection never supplies a legend. To move a detail view's legend,
append its original inset index to the parent path, as in
`Legend::from_panel(PanelPath::from("stations").facet("B").inset(1))`; the
parent keeps its own legend.

On an editable Canvas, move a whole legend with Rust `panel_at` or
`panel_placement`, or Python `Canvas.panel(Placement(...))` (`at`, `box`,
reserved `slot`) and the `at=`/`box=` shorthands. This releases the automatic
position and keeps the source theme, text roles, callbacks and domains. A Plot
can move its own legend with
`plot.component(Placement::at(Legend::from_panel(PanelPath::root()), (12., 8.))?)?`
or `plot.component(Legend.from_panel(PanelPath.root()), at=(12., 8.))` in
Python. Every effective legend can have only one editable destination.
Replacing a grid Plot at the same path rebinds its PerPlot legend. To remove a
free source that still provides a legend, remove it together with its legend
route; removing or replacing the source alone fails atomically. Shared legends
belong to one Canvas level. Python `free_panels()` reports
`name`, `path` and `rect` (`None` for floating items). On a frozen base, chained
`compose` calls copy the legend each time without rerunning formatters or build
callbacks. Flat `ImageAsset` bases reject automatic legend routes, and recipes
reject manually authored or automatically routed legend placements.

```python
from lichtung_plot import Color
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol

keys = LegendGroup.entries([
    LegendEntry("Control", LegendSymbol.fill(Color.hex("#3B6FB6"))),
    LegendEntry("Treatment", LegendSymbol.line(Color.hex("#D08042"))),
], title="Groups")
plate = out.compose([
    Placement(keys, at=(24, 16)),
    Placement(Legend.groups([keys]), box=(24, 96, 220, 120)),
])
```

`PlacePoint.axes(x, y)` accepts independent axis components: a rectangle
coordinate from `rect.x(f)`/`rect.y(f)`, or a finite CSS-pixel number. Mixed
axes resolve against the same frozen base's layout before one optional signed
CSS-pixel offset is added; two fixed numbers are equivalent to `PlacePoint.xy`.
`PlacePoint.project(point, *, panel=None, x_axis=None, y_axis=None)` (Rust
`PlacePoint::project`) projects a `DataPosition` or typed `(x, y)` pair through
the frozen base's winning scientific panel projection before `.offset(dx, dy)`.
Accepted values include finite numbers, `str` categories, `date`, `Timestamp`
or timezone-aware `datetime` (preserving nanoseconds and `fold`),
`Duration`/`timedelta`, or explicit `DataCoordinate` (`key` for
Boolean/integer/float/tuple raw keys and `key_series`/`category_series` for
positioned series). It also accepts a `TextPosition` mixing
`TextCoordinate.data`, `data_area_fraction` and `figure_fraction`;
`TextPosition.corner` is rejected. `x_axis`/`y_axis` optionally select a
non-default scientific component using `"x"`/`"y"` or an `AxisRef` (for example
`AxisRef.secondary("top", 0)`); omitted axes use the primary axes, explicit
selections must match that component's orientation and be scientific (floating
axes and fractions are rejected), and read-only `.x_axis`/`.y_axis` properties
return the explicit `AxisRef` or `None`. Projection uses the frozen panel's
actual secondary independent, temporal or converted axis mapping. Ambiguous
bare values (Booleans, tuples, naive `datetime`/`LocalTimestamp`,
`timedelta64`) raise `TypeError` instead of being guessed. `projected_target`
returns `(TextPosition | DataPosition, PanelPath | None)` or `None`, and
`get_offset()` returns `(dx, dy)`. `BoxTarget.corners` resolves both corners
the same way, and recipe capture preserves fixed CSS-pixel scalars, pure fixed
`xy` points and typed projected declarations (`project = [x, y]` or
`project = { x = ..., y = ... }`, with non-default `x_axis`/`y_axis` siblings).

```python
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.text import TextCoordinate, TextPosition

mixed = PlacePoint.project(
    TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(10.0)),
        y=TextCoordinate.figure_fraction(0.25),  # fractions: positive y is up
    ),
    panel=PanelPath.root().panel("overview"),
).offset(6.0, -4.0)
target, panel = mixed.projected_target  # TextPosition and same PanelPath
```

Rust uses `out.compose([Placement::in_slot(&photo, 0, 1)?])?` or
`composition::compose(&out, items)?`. A single Python placement may also be
written `out.compose(photo, slot=(0, 1))`. By default the output keeps its
complete original frame. With `expand_canvas=True`, new visible ink can enlarge
it: placing an opaque 20×10 image at (-20, -10) moves the top-left of the new
output to (20, 10). Every subsequent placement still uses the first base's
origin; read `base_origin_in_output` to translate between frames. The original
layout report stays fixed.

Existing `Composite` values can be placed as fixed Canvas panels. To float
content over an editable reservation instead, use
`page.panel(Placement(photo, slot=(0, 1)))` (Rust `panel_placement`); this does
not fill the reserved cell. Editable free items also accept the `Placement`
shorthand `page.panel(item, at=... | box=..., name=...)` or a complete
`page.panel(Placement(...), name=...)`; targets are mutually exclusive and each
placement becomes a free panel with a stable identity. Composing a new
independent Plot does not inherit the frozen base's theme; borrowing an
editable cell uses normal Canvas theme inheritance.

Composite PNG publication defaults to 1× for a flat image base and 300 DPI for
a native base. `comp.output` returns the complete frozen `Output`, whose own
PNG default is 300 DPI.

#### Connectors and editable declarations

`Element.connector(start, end, *, shrink_start_px=0.0, shrink_end_px=0.0, curve=None, arrow=None, stroke=None, name=None)`
declares a connector between two independent `PlacePoint` targets within one
layout or mounted plot. Endpoints can be projected panel points, rectangle
references, mixed axes and offsets. `curve` takes a projected `CurveShape`,
`arrow` takes an `ArrowStyle`, and `stroke` uses the normal local
`Stroke`/`False`/`None` directive. `get_connector()` returns a read-only
`ConnectorSpec` with `start`, `end`, `shrink_start_px`, `shrink_end_px`,
`curve` and `arrow`. `with_endpoints(start, end)`, `with_curve(curve)` and
`shrink_px(start, end)` return independent edited elements preserving other
settings and paint; `.name(...)` or constructor `name=` sets the declaration
name. Non-connector elements return `None` and reject those edits; nonfinite or
negative shrink lengths and non-projected curves fail with native `DataError`.

`Canvas.add_connector(link, *, name=None)` and
`Plot.add_connector(link, *, name=None)` attach the connector to that layout
and return the same Canvas or Plot. Connectors do not occupy a grid cell or
free panel; endpoint paths resolve relative to that layout, including facet and
inset paths, and nested Canvases keep their own scope. Query through `elements()`
or `element_ref()` with `role=ElementRole.CONNECTOR` and the declaring
`PanelPath`, read with `read_element`, replace endpoints with
`replace_element(ref, element.with_endpoints(...))`, edit `stroke`, `arrow` and
`visible` with `edit_elements`, and remove with `remove_elements`. Connectors
have no source rows; picking reports `ElementRole.CONNECTOR` and no
`source_rows`. An extracted `DrawnElement` can still be placed as ordinary
frozen ink.

On a frozen native `Output` or `Composite`,
`out.compose(Placement.connector(link, *, boundary=None))` or a mixed placement
list resolves both endpoints through that base's actual panel projections.
`Placement.get_connector()` returns the connector `Element` (or `None` for
ordinary placements), preserving the authored `PlacePoint` values rather than
the drawn, shortened endpoints. `Placement.connector` is a dedicated
dual-target placement: non-connector elements reject, as do
`Placement(link, at=/box=/slot=...)` with a connector and any additional
transform, size, fit, position, projection or axis options. Unknown panels,
ambiguous or absent projections and exhausted shrink lengths fail explicitly.

```python
from lichtung_plot import Canvas, Color, Element, scatter
from lichtung_plot.composition import Placement
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.style import Stroke

spectrum = scatter(x=[0.0, 1.0, 2.0], y=[1.0, 3.0, 2.0]).size(420, 220)
residuals = scatter(
    x=[0.0, 1.0, 2.0], y=[0.1, -0.2, 0.15]
).size(420, 140)
page = (
    Canvas.grid(2, 1).size(520, 400)
    .panel(0, 0, spectrum, name="spectrum")
    .panel(1, 0, residuals, name="residuals")
)
base = page.render()
root = PanelPath.root()
a = PlacePoint.project((1.0, 3.0), panel=root.panel("spectrum"))
b = PlacePoint.project((1.0, -0.2), panel=root.panel("residuals"))
link = Element.connector(
    a, b, shrink_start_px=4.0, shrink_end_px=4.0,
    stroke=Stroke(Color.hex("#C83344"), 1.2), name="peak_link",
)
page.add_connector(link)
ref = page.element_ref("peak_link", panel=root, role=ElementRole.CONNECTOR)
spec = page.read_element(ref).get_connector()
assert spec is not None
assert (spec.start, spec.end) == (a, b)
assert spec.shrink_start_px == 4.0 and spec.shrink_end_px == 4.0
comp = base.compose(Placement.connector(link))
assert comp.encode("svg")
```

When a `Layer` is placed directly in a Canvas grid cell or free panel, it is a
panel root with child elements; a direct `Element` is its own root, even when it
is a closed `read_element` snapshot with data bindings. A direct `Plot` or
`Drawing` keeps its scientific layers and their `LayerSlot` values (`PRIMARY`
or added layers). Panel roots and Plot rails or floating components report
attachment `ElementAttachment.PANEL` or `ElementAttachment.COMPONENT` and have
no `LayerSlot`: only actual scientific layers on a Plot have one. A `None` layer slot does not make an item
read-only or unaddressable; `element_ref`, `element_info`,
`element_properties`, `read_element` and edit calls work on both kinds of tree.
Select a panel root with `panel=` and walk to children with `parent=`.

```python
from lichtung_plot import Canvas, Element, Layer
from lichtung_plot.elements import ElementAttachment, ElementRole
from lichtung_plot.layout import PanelPath

layer = Layer(
    [Element.point()],
    x=[1., 2., 3.],
    y=[2., 4., 3.],
    source_rows=[101, 202, 303],
)
page = Canvas.grid(1, 1).size(420, 300).panel(0, 0, layer)
path = PanelPath.root().panel(0, 0)
root = page.element_ref(panel=path)
point = page.element_ref(parent=root, role=ElementRole.POINT)
assert root.layer_slot is None and point.layer_slot is None
assert page.element_info(point).attachment == ElementAttachment.PANEL

frozen = page.render()
old_svg = frozen.encode("svg")
row = point.row_id(202)
page.edit_elements(row, point_size=9.0)
assert page.element_properties(row).point_size == 9.0
assert page.element_properties(point.row_id(101)).point_size is None
assert frozen.encode("svg") == old_svg
assert page.render().encode("svg") != old_svg
```

`row_id(202)` selects the original supplied source row, not a `row_slot`
ordinal, so only that row changes. `frozen` keeps its old painting and
fragments, while a later render of the edited page uses the new point size.
Property edits preserve identities, so `root`, `point` and `row` remain valid.
Mounting a closed read-back snapshot again gives every inserted node a fresh
identity. Replacing or removing a declaration or panel invalidates references
into the replaced subtree, while frozen `Output` values still resolve their
original declarations.

```rust
use lichtung_plot::{
    data::SourceRows,
    elements::{Element, ElementEdit, ElementQuery, ElementRole, Layer},
    layout::PanelPath,
    output::Format,
    Canvas, NumericValues,
};

fn main() -> lichtung_plot::Result<()> {
    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [1., 2., 3.]))?
        .y(NumericValues::new("y", [2., 4., 3.]))?
        .source_rows(SourceRows::new([101, 202, 303])?)?;
    let page = Canvas::grid(1, 1)?.size(420, 300).panel(0, 0, layer)?;
    let root = page.element_ref(ElementQuery::root().panel(PanelPath::from((0, 0))))?;
    let point =
        page.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    let row = point.row_id(202);
    let frozen = page.render()?;
    let old_svg = frozen.encode(Format::svg().preserve_text(true))?;
    let page = page.edit_elements([row.clone()], [ElementEdit::point_size(9.)?])?;
    assert_eq!(page.element_properties(&row)?.point_size()?, Some(9.));
    assert_eq!(
        page.element_properties(&point.row_id(101))?.point_size()?,
        None
    );
    assert_eq!(frozen.encode(Format::svg().preserve_text(true))?, old_svg);
    assert_ne!(
        page.render()?.encode(Format::svg().preserve_text(true))?,
        old_svg
    );
    Ok(())
}
```

A scientific image can supply its own axes. In this example the field fills the
plot area and its extent gives the outer edges in data units. Row zero is at
the top by default, so the first pixel spans x = 11 to 14 and y = 2 to 6.
Project its center to locate it on the page:

```python
from lichtung_plot import Canvas, Element
from lichtung_plot.elements import PixelData

field = PixelData.scalar([[1., 2.], [3., 4.]], extent=(11., 17., -2., 6.))
tile = Element.image(field)
page = Canvas.grid(1, 1).size(470, 360).panel(0, 0, tile)
frame = page.render_for_picking()
center = frame.project(12.5, 4.)
```

To overlay just the field, use
`frame.output.compose(tile, box=(10., 10., 32., 16.))`. The field uses its own
extent in the new box; transparent pixels reveal the chart underneath. To use
the chart's projection, select `projection_from`. For a logo with a fixed
viewport, use a file path or an `ImageAsset`. To publish the tile on its own
page, use `Drawing`:

```python
from lichtung_plot import Drawing

small = Drawing().size(32, 16).add(tile).render_for_picking()
assert small.project(12.5, 4.) == (8., 4.)
```

The bare drawing uses all 32 × 16 CSS pixels. If you add a title or side
component, allow room for it in the page size; the field then fills the
remaining plot area. Placing the entire drawing also brings its page
background.

Without placement-level provider selection, a newly bound `Layer` can borrow
one data axis with `x_axis=`/`y_axis=` in Python (Rust
`Layer::x_axis`/`Layer::y_axis`). That axis uses a unique native provider; the
other axis, if independently trainable, scales from the layer's own observed
extents in the frozen plot-area viewport. This differs from
`Placement(..., projection_from=...)` and placement-level `x_axis`/`y_axis`:
those always request provider axes for the placed content, check declared
domain/category compatibility, and do not fall back to independent training.
External `projection_from=(output, path)` uses that frozen panel's actual plot
area and axes. Mapping new values can invoke the selected transform without
rebuilding the supplier or regenerating its ticks.

Layout placement and element edits are separate. Place, replace and remove grid
or free panels through Canvas panel operations; a root panel is not a sibling
inside its own subtree. `move_elements` reorders sibling declarations under one
actual parent while keeping their relative order; `before`/`after` require a
live sibling in the same list, and `below`/`above` mean the start/end of that
list. Member selections are not structural targets. On a Plot, rails can be
reordered only among rails and floating elements only among floats; neither
list uses scientific layers as movement anchors. Moving keeps identities;
replacing preserves the cell, name, position and options while giving the new
subtree fresh identities; removing retires the selected subtrees.

#### Reuse guide declarations and floating layers

The `guide_horizontal`, `guide_vertical`, `guide_segment`, `guide_line`,
`guide_x_band` and `guide_y_band` methods add one single-element layer in an
added layer, with role `REFERENCE_LINE` or `REFERENCE_BAND`. A `facet=` target
stores the original typed facet address, not a row number or display position;
for a single tuple-valued key use `FacetKey.raw(...)` or `FacetCell.single(...)`
so it is not read as a grid coordinate. `target="all"` broadcasts explicitly,
while `target=path` or a non-empty path sequence selects actual panels; a
literal `"all"` key stays distinct from broadcast. Guide declarations create no
observation rows, and picks report no `source_rows` or member key. Invalid
destinations reject before appending and leave the plot unchanged.

In this recovery assay, move the 90–110% acceptance band behind the samples.
Reuse only the 100% target line for a second run with a narrower y range; the
new axes decide where the line falls:

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole, LayerSlot

assay = lp.scatter(x=[1., 2., 3., 4.], y=[91., 98., 104., 111.]).y_limits(85., 115.)
assay.guide_y_band(90., 110., fill=lp.Color(40, 140, 100), alpha=0.18)
assay.guide_horizontal(100., color=lp.Color(180, 60, 50), width=2., pattern="solid")
band, line = assay.element_ref(0), assay.element_ref(1)
assay.move_elements(band, before=assay.element_ref(LayerSlot.PRIMARY))

ref = assay.element_ref(parent=line, role=ElementRole.REFERENCE_LINE)
target = assay.read_element(ref)
repeat = lp.scatter(x=[1., 2.], y=[96., 102.]).y_limits(94., 104.).add(target)
frame = repeat.render_for_picking()
hit = frame.hit_test(*frame.project(1.5, 100.))[0]
assert hit.element.role is ElementRole.REFERENCE_LINE and hit.source_rows is None
```

To carry position, projection choice and edited rows together, take a
component view after editing. Reattaching the view creates new references, and
its `get_placement()` also works on a frozen base. Here `PanelPath.root()`
selects each destination's own axes; the point at source row 202 keeps its new
size after the original overlay is removed.

```python
from lichtung_plot import Element, Layer, scatter
from lichtung_plot.elements import ElementAttachment
from lichtung_plot.layout import PanelPath, RectRef

def axes():
    return scatter(x=[0., 4.], y=[0., 5.]).size(640, 440)

overlay = Layer(
    Element.point(), name="samples", x=[1., 2., 3.], y=[2., 4., 3.],
    source_rows=[101, 202, 303],
)
area = RectRef.plot_area(PanelPath.root())
chart = axes().component(overlay, box=area, projection_from=PanelPath.root())
root = chart.element_ref("samples")
assert chart.element_info(root).attachment == ElementAttachment.COMPONENT
chart.edit_elements(chart.element_ref(parent=root).row_id(202), point_size=9.)
view, = chart.get_components()
chart.remove_elements(root)
assert not chart.get_components()

other = axes().component(view)
point = other.element_ref(parent=other.element_ref("samples"))
assert other.element_properties(point.row_id(202)).point_size == 9.
final = axes().render().compose([view.get_placement()])
assert final.encode("svg")
```

### Recipes, path text and style reuse

The same recipe format is used by Rust, Python and the command-line tool.
Capture the input selections and configuration, then supply new observations
without keeping old rows in TOML:

```python
from lichtung_plot import Canvas, line
from lichtung_plot.recipe import Recipe

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("January")
trend.recipe("trend.toml")
next_month = Recipe.read("trend.toml").build(
    {"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]}
).title("February")
next_month.apply_style(trend.get_recipe(scope="style"))

page = Canvas.grid(1, 1).panel(0, 0, trend, name="trend")
layout = page.get_recipe(scope="layout")
filled = layout.build().panel("trend", next_month)
filled.svg("report")
```

A Full recipe restores the concrete plot family and original input modes; a
Style recipe transfers applicable appearance while keeping the target's data
and prose; a Layout recipe keeps named panels and grid policy so they can be
filled later. Rust equivalents are `get_recipe`, `get_recipe_with_scope`,
`recipe::Bindings` and `build_with`; rebuilding a Full recipe returns the
actual `RecipeFigure` variant. `CompositionPlan` also keeps an ordered sequence
of placements over its native or fixed base.

By default, path labels rotate rigid characters along the path. To bend the
outlines themselves, use `plot.pathtext(route, "North", bend=True)` or
`Element.pathtext(route, "North", bend=True)` in Python, or append `.bend(true)`
to `Element::pathtext(...)` in Rust. In Python, `route` can be a `Path2D` or a
live `ElementRef`; for an independent table use
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`.
Read the setting with `element.get_path_text().bend`. Use outlined SVG or PNG
for continuously bent text.

A Full recipe stores this choice as `guide.bend` (default `false`). It keeps
the original `Path2D` or the independent layer's `x` and `y` selections
(`PathTextCarrier::LayerXY`); use `recipe.bindings()` to find the track inputs
for `build_with`. The next render measures the new path, so a fractional
station follows the new length. For a line already on the plot, use
`Element::pathtext(plot.element_ref("river")?, "North").gap(4.)?`; a Full
recipe reconnects the label to the rebuilt line even if the label draws first.
Query the rebuilt plot for fresh references. Use `repeat_groups(true)` to label
every original connection group and `group(key)` to edit one label.

To reuse lettering, call `target.apply_style(&full.style()?)?` in Rust or
`target.apply_style(full.style())` in Python, or capture Style directly. Path
labels match by position in the named layer and its groups. The target keeps
its words, path, direction, station, bending, gap and per-group edits; the
source path can remain unbound. An ordinary text element cannot stand in for a
path label.

To use a declaration outside a plotting program, create `measurements.csv`
with columns `day,rain` and rows `1,2` and `3,5`, then save this as `trend.toml`
beside it:

```toml
recipe_version = "0.7.0"
[bindings.data]
path = "measurements.csv"
[plot]
kind = "line"
input.xy = {binding="data", x="day", y="rain"}
[output]
action = "image"
image = "trend.svg"
```

```sh
lichtung-plot check trend.toml
lichtung-plot publication-report trend.toml --preset science --columns 1
lichtung-plot run trend.toml
lichtung-plot run trend.toml --action layout -o layout.json
lichtung-plot fonts check "Noto Sans" --json
```

Use `template line --input-mode xy` for a commented starting declaration.
Omitting the layout destination writes the layout report to stdout; an image
or layout destination override applies only to that call. CSV, TSV, JSON, NPY,
NPZ and Parquet are read locally by the core. An explicit in-memory binding
replaces the default file and its reading options. `check` validates the
declaration and required inputs without publishing files. Drawn-object
selectors and text outlines can require rendering source figures; a successful
check does not guarantee layout or encoding will succeed. See the
[recipe and data contract](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/09_DATA_ADAPTERS.md).

#### Use panel text as a path

This Full recipe traces the outline of the letter B in panel notes and uses it
as a path on the source page. Change the body in `notes` and rebuild to update
the path:

```toml
recipe_version = "0.7.0"
[sources.sheet.canvas]
rows = 1
columns = 1
panels = [{row=0, column=0, name="notes", text={title="Key", body="B"}}]

[plot]
kind = "drawing"
input.blank = {}
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{kind="path", transform="figure_px", path={text_outline={source="sheet", panel="notes", target="text_panel_body"}}}]
```

`panel` selects the panel whose text to trace; here `[0,0]` and `"notes"`
select the same cell. Use `target="title"` for a plot title and
`target="text_panel_title"` for a text-panel heading. Targets with arguments use
a table: `target={kind="row_title",row=1}` selects the second row on the Canvas
itself (omit `panel`). On a scientific panel,
`target={kind="tick_label",axis="x",index=1}` selects the original second tick
position, even on a reversed axis.

The path uses the same frozen text and clipping as `text_metrics`. Use
`space="local"` inside `text_outline` to place the first pen at the origin. The
target table also covers facet strips, annotations, legends and channel scales.
To reuse one label from an existing plot, point to the label itself. For
example, if panel `trend` contains a layer named `all` whose first element is a
repeated path label, use:

```toml
path = {text_outline={source="sheet", panel="trend", target={kind="element", selector={name="all", role="path_text", element_path=[0], group=[7]}}}}
```

Keep `panel` on `text_outline`. `element_path` starts at the layer and continues
through nested groups. A layer name alone works if it contains one text
declaration. Select at most one original member: `group=[7]` uses the numeric
key, distinct from `group=["7"]`. For a row label use `row_id=42` or
`row_slot=2`; for a heatmap label use
`member={kind="cell",row="C",column="A"}`. Hidden labels have empty outlines;
missing or ambiguous addresses fail.

#### Reuse the appearance of a formula

To color the exponent in a second title, style the formula in the first one.
The receiving title can have a prefix and an extra subscript:

```python
from lichtung_plot import Color, Text, line
from lichtung_plot.text import TextRun

blue = Color(24, 80, 140)
exponent = TextRun.math("n", color=blue)
model = line(x=[1, 2], y=[2, 4]).title(
    Text.runs([TextRun.scripts("x", superscript=exponent)])
)
target = line(x=[3, 4], y=[9, 16]).title(
    Text.runs(["Fit: ", TextRun.scripts("y", subscript="i",
                                        superscript=TextRun.math("2"))])
)
direct = model.get_recipe(scope="style")
projected = model.get_recipe().style()
target.apply_style(direct)
power = target.get_title().parts[1].superscript
assert power.source == "2" and power.style.color == blue
```

`target.apply_style(projected)` gives the same result. In Rust, ndarray and
Polars, use `model.get_recipe_with_scope(PlotRecipeScope::Style)?` or
`model.get_recipe()?.style()?`, then `let target = target.apply_style(&style)?;`.
The Style recipe records the color under the single key
`"scripts.superscript.math"` in `plot.title.fragments`. It replaces the local
style of the matching formula while keeping the receiver's wording,
description and formula source.

Each requested path must identify one run in each text, counting unstyled runs.
If two exponents match, the whole edit fails and the target keeps its previous
appearance. An actual inline change clears the original block's `markup_source`
and source spans. Applying the same inline style or changing only block layout
keeps them.

#### Style axis text without moving ticks

Here the same underline reaches the target's nonempty tick `v` and the top
title `s`. The empty tick at 2 and the top axis limits stay in place:

```python
from lichtung_plot import Text, scatter
from lichtung_plot.coordinates import AxisRef, SecondaryAxis
from lichtung_plot.text import TextRun

def marked(symbol):
    return Text.runs([TextRun.math(symbol, underline=True)])

model = scatter(x=[0, 1], y=[2, 3]).x_ticks([(0, marked("a")), (1, marked("b"))])
model.secondary_axis(SecondaryAxis.independent("top", limits=(0, 1), label=marked("t")))

plot = scatter(x=[2, 4], y=[1, 5]).x_ticks([(2, ""), (4, Text.math("v"))])
plot.secondary_axis(SecondaryAxis.independent("top", limits=(0, 10), label=Text.math("s")))
plot.apply_style(model.get_recipe(scope="style"))
top = plot.get_secondary_axis(AxisRef.secondary("top", 0))
assert top.label == marked("s") and top.window == (0, 10)
```

On each primary axis, all nonempty exact labels must share one appearance on
the source, and each receiving label must have the requested fragment. The
style keeps the target's positions, order, reversal and major tick policy.
Separate tick lists on floating and local axes take literal strings only;
`SecondaryAxis.ticks` accepts strings or `Text` (Full recipes still reject
non-literal rich secondary ticks), and `SecondaryAxis.independent` accepts
matching numeric or temporal `limits` with typed `.window` readback. Axis
titles accept strings or `Text`; `SecondaryAxis.label` returns `Text` or
`None`.

Match a secondary axis by side, index on that side and mode (independent or
converted), a floating axis by `name`, and an `axis_in` edit by its original
selector. A numeric explanation keeps its wording and literal unit; to style a
fragment, supply authored text with `NumericExplanation.text(...)` on the
receiver. Automatic notes accept block appearance only. These rules also apply
to ndarray and Polars `apply_style` and to `model.get_recipe().style()`.

#### Style a series key and its observation labels

The underline applies to `k`, the key for the whole series. Color and opacity
apply to the group of point labels. The target still reads `term` as math and
leaves the second point unlabeled:

```python
import polars as pl
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.text import TextRun

accent = lp.Text.runs([TextRun.math("x", underline=True)])
model = lp.scatter(x=[0, 1], y=[3, 4]).series_key(accent)
model.labels_at(["A", "B"], color=lp.Color(24, 80, 140), alpha=0.6)

data = pl.DataFrame({"time": [2, 4], "rate": [5, 1], "term": ["v_1", None]})
plot = lp.scatter(data, x="time", y="rate").series_key(lp.Text.math("k"))
plot.labels_at(lp.col["term"], syntax="math")
plot.apply_style(model.get_recipe().style())

assert plot.get_series_key() == lp.Text.runs([TextRun.math("k", underline=True)])
rows = plot.data(DataRole.LABELS)
assert rows.info.selector.key == "term" and list(rows) == ["v_1", None]
```

`labels_at` transfers only group layout, color and opacity. The receiver keeps
its field selector, syntax, row IDs, missing entries, rich text and individual
edits; you can still bind another column from the same table. This also holds
for ndarray and Polars `apply_style`. On a Line, `point_layer(legend_label=...)`
names supplemental points and `labels_at=` binds their rows. Literal `labels=`
cannot receive a `labels_at` style. An overlay's `key=` takes precedence over
its inherited `series_key`. Match the attachment by name (default layer if
unnamed) and kind, and its supplemental points by declaration order. Guide
titles need the matching mapping, such as `point_size` for `point_size_label`.

#### Style a panel note by declaration order

The second note gets the underline. It keeps the receiving formula `k` and its
bottom-left position. Hidden notes still count towards the index:

```python
import lichtung_plot as lp
from lichtung_plot.text import TextPosition, TextRun, TextTarget

chart = lp.scatter(x=[1, 2], y=[4, 3])
corner = TextPosition.corner
accent = lp.Text.runs([TextRun.math("x", underline=True)])
model = chart.copy().text_annotation(corner("top_left"), "Draft")
model.text_annotation(corner("top_right"), accent)

plot = chart.copy().text_annotation(corner("bottom_right"), "Final")
plot.text_annotation(corner("bottom_left"), lp.Text.math("k"))
plot.apply_style(model.get_recipe().style())
note = plot.render().text_metrics(TextTarget.panel_annotation(1))
assert note.visible_bounds is not None
```

Heatmap notes match by the original key of a fully missing row even if declared
in a different order. Waterfall names match by `base` and `terminal`; set both
names on the receiver with `total_labels`, and inline styling of a name stops
before the formatted number.

#### Style a plot-generated note and a whole-label edit

The underline goes to `v` in the named layer and to `k` in the existing display
edit. The note stays at `(1.6, 3.5)`. Clearing the display edit reveals `east`
at the first point; the second keeps its own edit, `peak`:

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.text import TextRun

def chart(rows, label, note, x):
    plot = lp.scatter(x=[1, 2], y=[4, 3]).labels_at(rows)
    plot.add(lp.Element.text(note).at((x, 3.5), transform="data"), name="note")
    root = plot.element_ref(LayerSlot.PRIMARY)
    ref = plot.element_ref(parent=root, role=ElementRole.DATA_LABEL)
    plot.edit_elements(ref, text=label)
    return plot, ref

accent = lp.Text.runs([TextRun.math("x", underline=True)])
model, _ = chart(["A", "B"], accent, accent, 1.2)
plot, ref = chart(["east", "west"], lp.Text.math("k"), lp.Text.math("v"), 1.6)
plot.edit_elements(ref.row_slot(1), text="peak")
plot.apply_style(model.get_recipe(scope="style"))
assert plot.element_properties(ref).text.parts[0].style.underline
plot.edit_elements(ref, text=None)
assert plot.element_properties(ref.row_slot(1)).text == lp.Text("peak")
```

Plot-generated text matches by layer name (default layer if unnamed) and
declaration path, including group indices and a marker's `symbol`. Replacing
required text updates the declaration. You can clear a separate `font_size` to
reveal the block size, but cannot clear the required text itself. A whole-label
style needs a whole-label edit on the receiver; a column or a single edited row
cannot supply one. Full recipes retain data-direction endpoints. Style keeps the
receiver's directions, including a Line point layer's `label_text_layout` when
a new `label_layout` would mask it.

#### Direct authored declarations

Direct 2D authored declarations (`Drawing`, `Layer`, `Element`, `Path2D`,
`Polygon`, `MultiPolygon`, `Geometry2D`, `PixelData`, directed multi-turn arcs
and `CurveShape` connections) and adapter `LayerAdapter` values can be placed
directly into `Plot::add`/`add_with`, `Canvas::panel` and `Output::compose`.
`Plot::overlay` accepts raw-key `facet`, `target="all"` broadcast, `split`
(resolved strictly from the overlaid plot's own table), `axis_in` and
independent secondary axes (`y_axis="right"`). Use `element_ref`,
`read_element`, `element_properties`, `edit_elements` and same-frame
`render_for_picking()` (`PickFrame`) to inspect and atomically edit elements.
Extract frozen clipped fragments with `output.drawn_element(ref)` (including
`row_id`, `row_slot`, `group` and `member` references) or
`select_drawn(selector)` (`DrawnSelector` on `Output` and `Composite`, with
`panel`, `slot`, `name`, `role`, `side`, `axis`, `element_path` and mutually
exclusive `row_id`/`row_slot`/`group`/`member` filters) (`DrawnElement`) without
rerunning callbacks. Composition recipes support acyclic `[sources.<name>]`
graphs, `drawn = { source, selector }` and direct `frozen = { binding }`
fragment bindings, while rejecting non-portable callbacks on export.

For native Rust, ndarray and Polars, use
`plot.series_key(LayerKey::Label(Text::new("Fit")))` on Scatter or ordinary
Line. `get_series_key()` reads the setting back. `host.overlay(model)` inherits
it; `host.overlay_with(model, Overlay::default().key(LayerKey::Auto))` resets
it for that attachment. `LayerKey` and `Overlay` live in `elements`.

For example, place `Element::text(Text::math(r"\frac{11}{23}"))` to lay out a
new fraction at the destination. To reuse the exact fraction you already
rendered, pass its `DrawnElement` to `Element::frozen`. The fragment keeps the
original glyphs and fraction bar even after you edit the source element.

#### Supplied crossbars

`Element::crossbar(x, lower, middle, upper)` draws supplied box bounds
(`BoxBody`) and a middle line (`MiddleLine`) without estimating a median,
whiskers or outliers. Supply values directly or select columns as in this
Python example:

```python
import pandas as pd
from lichtung_plot import Drawing, Element

d = pd.DataFrame({"x": [1, 2], "lo": [2, 4], "mid": [3, 6], "hi": [5, 7]})
area = Drawing(axes=("x", "y"))
area.add([Element.crossbar(x="x", lower="lo", middle="mid", upper="hi")], data=d)
area.render()
```

In ndarray and Polars, select columns with the `x`, `lower`, `middle`,
`upper` and `notches` methods on `LayerAdapter`. A statistical layer can
also supply `after_stat(...)` fields. Add paired notches with `.notches(nlo, nhi)`
and set `notch_width_ratio`. Disabling them with `notches_enabled` leaves
the middle line in place. Recipes preserve the original units and row keys,
`body_width(MarkWidth)`, `Position::dodge()` and horizontal orientation.
If the middle line falls outside the axis window, it is omitted.
