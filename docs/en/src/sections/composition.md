<a id="composition"></a>
## Facets and Canvas

[简体中文](../zh-CN/index.html#composition)

Composition has two levels: split one plot into row, column, grid or wrapped
facets, and arrange plots, text, tables and fixed content on a Canvas. Panels
can share axes, align their plotting areas, carry component rails and combine
into reports or LaTeX plates.

### Facets: split one plot

Use `FacetSpec::row`, `column`, `grid` or `wrap` (with a positive column
count) to split the rows of one plot. A plot can occupy one Canvas anchor;
`PanelPath::from((0, 1)).facet("B")` selects panel `"B"` there. Panels inherit
the plot's effective theme; override one with
`plot.theme_in(PanelPath::root().facet("B"), Theme::science())?`, and pass
`None` to restore inheritance. Strips and plotting areas use the panel theme,
while shared titles and gaps use the parent plot theme.

Each dimension follows first occurrence by default. Put B first with
`FacetSpec::column(stations).column_order(["B", "A"])?`; list every original
key exactly once. `row_order` and `column_order` act independently on grids;
`column_order` sorts wrapped keys before folding them into rows. To reorder an
edited plot, clone its `get_facet()` specification, set the order and pass it
back to `facet`; edits follow keys, and a new specification replaces the split.

Use `spec.empty(FacetEmpty::Keep)` to show missing combinations of observed
levels. For example, add
`PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "No sample")?.facet(("S", "a"))`
when S and a occur separately but never together. Its panel and strip have a
theme but no scientific axes. Broadcast targets and `select_panels` visit only
panels with observations.

Use `spec.axes(FacetAxes::OuterLabels)` to keep tick marks on every panel and
label only the bottom of each column and the left of each row; `Outer` also hides
inner tick marks. Independent plot roots use
`series.facet_axes(FacetAxes::OuterLabels)`. A short final row still gets labels
on the lowest occupied panel of each column. For wider panels, combine
`spec.scales(FacetScales::FreeX).space(FacetSpace::ByXSpan)`: each column uses
its largest visible post-scale span excluding breaks; `ByYSpan` does the same
for rows and `ByBoth` applies both. Layout reserves label space and minimum panel
sizes first.

To edit ordinary panels for one region, define a reusable selection such as
`let north = PanelSelection::new().row("N").margins(false);`, call
`let cells = plot.select_panels(&north)?;`, and pass `cells` to `theme_in` or
`axis_in`. The paths stay fixed; reuse `north` on another plot to select its
matching stations. Mounted Matrix and Marginal regions use explicit paths such
as `PanelPath::root().matrix(x, y)` or `.marginal(MarginalRegion::Right)`,
with a `facet(...)` prefix on a `Faceted` root. `theme_in`, `axis_in` and
`overlay_with` apply to that physical child; an explicit
`ViewTarget::members([...])?` list edits each selected mounted region once even
with duplicates. Unmounted native default regions (built-in kernel density,
density or scatter cells with no mounted child) are selected separately; a batch
mixing native default and mounted regions fails before changing anything. Inset
`target` batches follow a different rule and may combine both. Region paths
follow original variable or region keys across reorder and rebind; whole-facet
selectors never descend implicitly into Matrix or Marginal children.

To draw gridlines on one panel at another panel's tick positions, use
`plot.component_with(GridLines::major(&Axis::from_panel(PanelPath::root().facet("A"), AxisRef::X)), ViewTarget::facet("B"))?`;
untargeted grid lines apply to every occupied panel. To float a label over B
without reserving space, use
`plot.component_with(Placement::at(Text::new("detail"), (12., 8.))?, ViewTarget::facet("B"))?`;
the offset starts at B's plotting area top left, while `ViewTarget::Each` gives
every plot area its own origin and projection. To edit a shared component, call
`.declaration()` on the reference from either panel. To add a detail view on B,
use
`plot.inset_with(&detail, rect, InsetOptions::default().facet("B"))?`.
Rectangles start at B's plotting area top left; `.target(cells)` takes a
`select_panels` result, and `.target(ViewTarget::Each)` targets all occupied
panels. Count inset declarations from zero across the whole plot: if the first
inset targets only A and the second targets every panel, B's first visible inset
is `PanelPath::root().facet("B").inset(1)`.

Use `canvas.legend_policy(CanvasLegendPolicy::Shared)` to combine compatible
legends from a row-faceted plot and its neighbours. Select a panel's entry by
passing its full path to `LegendRef::owner`, for example
`PanelPath::from((0, 1)).facet("B")`; the panel must contribute that entry even
when another panel uses the same palette.

#### Facet maps, columns and shared legends

Use `Plot::facet_map(spec, inputs, draw)?` to build panels from each group's
original rows. The same draw forms apply to `Faceted::map_facets` and
`facet_margins_draw`. An existing `Plot` passed by value or reference is an
independent draw: each target gets a snapshot with its own rows, IDs and
callbacks, stored as `draw.plot`, and parent `source_rows` rebinds do not
rewrite it. A portable projected draw starts with `PanelDraw::recipe(&pair)`
and binds panel inputs, for example `.bind("x", PanelRole::X)?` and
`.bind("y", PanelRole::Y)?`; it is stored as `draw.recipe`. A plain function
builds the child at attachment and is process-local; Full capture fails at its
actual draw path (`faceted.map.draw` here) without calling it again. With
`.facet_margins(["site"])?`, a subtotal uses the original rows across sites even
when group sizes differ.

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

A Full recipe stores this rule in `faceted.map`. Change the measurement selector in
`faceted.map.inputs.fields` and rebuild to recompute both panels and subtotals.
Edits follow original keys through reordering. A function draw can render an
output, but a Full recipe cannot store the function.

For independently authored plots, `Plot::facet_series` returns a `Faceted` root
with the same ordering rules. `series.legend_policy(CanvasLegendPolicy::Shared)`
combines compatible legends at the independent grid's level; add
`.legend_composition(LegendComposition::Separate)` for separate sections. Child
legends remain available when switching back to `PerPlot`.

Rust components can be attached to a specific facet as shown above with
`plot.component_with(item, ViewTarget::facet("B"))` or
`plot.component_with(item, ViewTarget::Each)`. A component attached without a
target covers every occupied panel, except that rails, borrowed axes and
floating placements need an explicit target. Python uses
`plot.component(item, *, side=..., gap=..., facet=..., target=...)` and its
`Placement`/`at=`/`box=` shortcuts: `facet=` keeps one literal original key
(including `"all"` and tuple addresses), while `target=` accepts `"all"`, a
`PanelPath`, a path sequence or `PanelSelection`. `get_components()` exposes
`get_target()` and preserves it on reattachment unless `facet=`/`target=`
replaces it.

### Arrange panels on a Canvas

`Canvas::grid` creates a declared row-major topology. `panel` consumes an exact
Plot and stores it without a heterogeneous family marker; `panel_span` owns one
positive rectangle anchored at its top-left. Covered slots are occupied, not
additional producers. Strict insertion rejects Plot/TextPanel overlap in either
order.

`set_panel` and `set_panel_span` explicitly overwrite a region. Every
intersecting Plot or TextPanel is removed as a whole, even if only a covered
non-anchor cell overlaps; all old cells become free, including those outside the
new rectangle. For example, replacing `(1, 1)` in `A A B / A A C` leaves
`. . B / . X C`. Touching edges without shared cells do not overlap. Spans,
bounds and replacement resources are validated before removal. The grid, headers
and range-group requests are not silently rewritten; normal preflight checks
apply to the resulting topology.

```rust
{{#include ../../../../crates/lichtung-plot/examples/11_canvas_spans.rs:example}}
```

A spanning Plot has one continuous body and one set of axes, prose and guides.
Row titles cannot cut through its footprint. Shared categorical row bands require
matching vertical footprints and complete category/selection policies;
`FirstColumnPerRow` does not guess correspondence between unequal bands. Parent
geometry overrides embedded standalone sizing requests, while declared tracks
still position headers independently of owner rectangles.

A Canvas root selects its explicit theme, captured local default or Publication.
Children without an explicit theme inherit the effective root; an explicit child
theme replaces it completely. Root prose, headers, TextPanel and Shared-guide
chrome use Canvas appearance, while scientific child marks and axes use Plot
appearance.

```rust
{{#include ../../../../crates/lichtung-plot/examples/04_canvas_themes.rs:example}}
```

Use `range_group("x", ["overview", "detail"])` in Python, or
`range_group(AxisRef::X, ["overview", "detail"])` in Rust, to share the
automatic continuous horizontal domain of two named plots. Coordinate pairs also
select the declaring level's grid anchors, and a complete `PanelPath` can
descend through nested Grid, Split and Free mounts to a Plot in both languages;
repeated mounts stay independent unless explicitly grouped. Python
`mode="ticks"` (Rust `range_group_with(AxisRef::X, RangeShare::Ticks, panels)`)
also shares major and minor tick positions and formatting; the default domain
share keeps each panel's tick generation and formatting. Consistent explicit
windows take priority, and conflicting windows or incompatible tick declarations
reject before callbacks. Python `clear_range_group(axis=None)` (Rust
`clear_range_group` / `clear_range_groups`) affects only groups declared by that
Canvas level; removing or replacing a dependent mount fails atomically. Shared
guides retain raw identity and paint compatibility and use Canvas composition;
conflicting aliases or styles fail rather than being merged heuristically. See
[themes](#themes).

For a row-faceted plot, select an occupied panel, for example
`PanelPath.root().panel("study").facet(("N", "dry"))` in Python or
`PanelPath::from("study").facet(("N", "dry"))` in Rust. To share only its
horizontal axis with a peer, first free that direction in the facet grid
(`facet_scales("free_x")` or `FacetScales::FreeX`). Empty intersections and the
whole grid are not individual axes. Full recipes resolve the key again after
binding new data.

#### Names, reservations, tracks and alignment

Pass `name=` when placing a panel or reserving space with `reserve`. A name
selects the same whole footprint as its numeric anchor; `name_panel(row, column,
name)` names an existing panel, and `slots()` inspects the grid. A filled slot
requires explicit `overwrite=True` to replace it. Rust uses `panel_named(name,
item)`, `set_panel_named(name, item)` and `reserve(row, column, (min_width,
min_height))`; pass a native `TextPanel` to `panel` for prose. Scientific
references select a named anchor with `PanelPath::panel_named` (Python
`PanelPath.root().panel(name)`).

```python
from lichtung_plot import Canvas, line

trend = line(x=[0, 5, 20], y=[1, 2, 3])
page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Retained observations.")
```

Declare Canvas track policies with `layout.TrackSize`: `natural()` follows content
without absorbing surplus, `fixed(css_px)` keeps an exact size, `weight(w)`
keeps content preferences and shares only surplus after other burdens,
`minmax(min_px, max_px)` bounds a content-sized track, and
`aspect(opposite_index, width_per_height)` sizes a track exactly from a single
opposite-axis track (column width is the settled height of the opposite row times
the ratio; row height is the settled width of the opposite column divided by the
ratio). Only that single opposite track participates, excluding gaps and gutters;
the ratio must be finite and positive, and the opposite index must fit the Canvas
shape. Aspect tracks are exact like fixed tracks and do not grow with content or
absorb surplus. Declarations are immutable native values; setters and clears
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

Rust uses the same `TrackSize` factories and consuming Canvas methods; recipe
capture rejects declarations it cannot represent.

Use `Canvas.align("x", ["upper", "lower"], box="plot_area", edges="both")` in
Python, or `Canvas::align(AxisRef::X, ["upper", "lower"])?` in Rust, to align
both edges of direct sibling Plots' actual plot areas on one Canvas level. Python
`edges` also accepts `"start"`, `"end"`, `"center"` and `"baseline"`;
start and end use physical CSS left/right or top/bottom and never follow a
reversed scientific axis. Panel selectors accept names, `(row, column)` anchors
or `PanelPath`. `alignments()` reads immutable `layout.AlignmentGroup` values
(`axis`, canonical `panels`, `box`, `edges`) in declaration order;
`clear_alignments()` and `clear_alignment(axis)` return the same Canvas.
Alignment changes geometry only, so each member keeps its own scientific domain,
ticks, transform and labels, and `range_group`/`scale_group` retain their
scientific checks. Python `box` accepts `"plot_area"` or `"allocated"`,
matching `AlignmentBox::PlotArea` and `AlignmentBox::Allocated`; allocated
targets the boxes given to direct filled grid anchors or free panels, including
text, elements, axes, images and nested Canvases, while plot_area requires
sibling Plots with one direct scientific area. Invalid options, selectors,
duplicate addresses, fewer than two members, cross-level targets and non-Plot
plot-area targets reject without changing the Canvas.

Rust uses `AlignmentOptions::allocated` to align the boxes given to panels. For
example, match the left and right edges of a text panel and a chart on one Canvas:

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

The two panels use the common horizontal interval inside their original
allocations; text wraps at that width. Start or End moves only the selected edge;
Center matches midpoints. Select filled grid anchors or free panels on the same
Canvas, including a nested Canvas as a whole. `RectRef::panel` reports the
result; grid cells and authored free rectangles keep original bounds. Layout fails
if a hard minimum cannot fit. For sibling Plots, `Canvas::align` aligns their
scientific areas inside the resulting panels. `group.get_box()` reports whether
a declaration targets `AlignmentBox::Allocated` or the default
`AlignmentBox::PlotArea`, and Python reads it through `AlignmentGroup.box`.

To line up a formula with a smaller label, align their first text baselines on Y:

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

A `TextPanel` uses its first title line when present, otherwise its first body
line. Local text elements and responsive groups with a measured horizontal text
baseline can join the same alignment. Each panel keeps the lines selected at its
assigned width; boxes may start at different heights, and edge or center
constraints still apply. Layout fails if a baseline is missing or tilted, or the
selected content cannot fit inside the original boxes. `clear_alignment(&AxisRef::Y)`
removes all Y alignments while keeping X alignments. Python `edges="baseline"`
uses the same native mode and never implies an allocated box: X, `"plot_area"`
and members without a real horizontal baseline reject natively.

#### Panel tags, collected axes and layout reports

`PanelTagSequence` describes automatic panel identifiers with
`lower_alpha`, `upper_alpha`, `decimal`, `lower_roman` and
`upper_roman` factories. Prefix, suffix, one-based start, reading direction and
nesting are stored as immutable Python values. `Canvas.auto_panel_tags(sequence)`
attaches the rule and `get_auto_panel_tags()` reads it back; `None` clears it.
`Canvas.collect_axes(policy)` and `Canvas.collect_axis_titles(policy)` accept
`"none"`, `"x"`, `"y"`, `"both"` or a `CollectAxes` member, with matching
getters. `LayoutReport` exposes each selected tag through
`LayoutNode.panel_tag` and actual connected omissions as `AxisCollection` values
with `axis`, `kind`, `owner` and `members`. Full and Layout recipes retain
the automatic sequence and collection policies; Style never replaces them.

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

Read a panel's actual bounds from a rendered figure with `out.layout_report()`:

```python
from lichtung_plot.layout import RectRef

out = page.render()
report = out.layout_report()
area = report.rect(RectRef.plot_area("overview"))
notes_box = report.rect(RectRef.panel("notes"))
```

The report uses CSS pixels from the top-left of the output. `grid_cells`
distinguishes ordinary empty cells, reservations, vacant template slots, content
anchors and covered cells. `RectRef.slot(row, column, *, owner=None)` selects
the complete footprint of an unfilled reservation or vacant slot, defaulting to
the root grid or bound to a nested owner through `PanelPath`, `(row, column)` or
a panel name. Rust uses `RectRef::slot(row, column).slot_owner(owner)?`.
`paint_order` and `boundaries` describe real closed native drawing batches and
their stable adjacent gaps. Rust exposes the same through
`out.layout_report()?.rect(&RectRef::plot_area("overview"))?`. Reading an
existing report requires no new scientific or layout preparation.

#### Free, split and nested canvases

Configure exact children before insertion. Canvas clones share immutable
placements until an edit separates them; unchanged payloads remain shared without
live child aliases. For borrowed, failure-safe edits use
`place_panel(row, column, row_span, column_span, item, overwrite)`, which keeps
the Canvas usable after an error and avoids copying an unshared growing owner set.
Exports borrow configuration and render anew on every call.

`Canvas.split(*, x_cuts=(), y_cuts=())` creates an ordinary Canvas grid with
explicit axis cuts: an ordered `Sequence` of CSS-pixel numbers (excluding bool)
or `layout.PositionComponent` values (`fraction(f)`, `percent(v)`, `px(v)` or
`PositionComponent(fraction, offset)`), keeping CSS pixels and explicit fractions
in declaration order. `get_x_cuts()` and `get_y_cuts()` return
`PositionComponent` values whose `get_fraction()` and `get_offset()` read the
declaration. Split canvases follow the same theme, panel, copy, overwrite and
grid-gap rules as `Canvas.grid`; invalid cuts fail rather than being sorted or
ignored. Full and Layout recipes reject split canvases, including placements and
composition plans carrying cuts, while Style capture and `apply_style` preserve
declared cuts.

`Canvas.free()` creates a gridless canvas. Place panels with
`canvas.panel(item, *, rect, name=None)` using a bare fractional
`(left, top, width, height)` tuple, `LayoutRect.fraction(...)` or
`.pixels(...)`, or use `canvas.panel(item, *, at=... | box=..., name=None)`.
`at` accepts a CSS-pixel point or `PlacePoint`; `box` accepts a CSS-pixel
rectangle, `RectRef` or `BoxTarget`. Both reuse `Placement` options (`fit`,
`position`, `anchor`, `width`, `height`, `boundary`, `projection_from`,
`x_axis`, `y_axis` and `image_rendering`). Pass a complete `Placement` with
`canvas.panel(placement, name=...)`; `rect`, `at`, `box` and a complete
`Placement` are mutually exclusive, and duplicate targets or conflicting options
reject. `free_panels()` returns declared free items in current paint order with
canonical `PanelPath`, optional name and optional declared `LayoutRect` (`None`
for placement free items); `get_rect(path)` reads the declaration and
`set_rect(path, new_rect)` returns the same canvas for LayoutRect declarations.
`move_free_panels(targets, /, *, before=None, after=None, to=None)` reorders
direct free panels in stable paint order, `remove_free_panels(targets, /)`
removes them atomically without reusing canonical identities, and
`replace_free_panel(path, item, /)` replaces content or a complete `Placement`
while preserving the canonical path, name and declaration and invalidating old
element references. Targets accept one `PanelPath` or name, or an iterable;
`before`/`after` name a free panel and `to` is `"above"` or `"below"`. All
three return the same canvas; duplicate, cross-level, dependency or stale
failures commit nothing. Named and unnamed free panels work alongside grid and
split panels; `RectRef.panel(path)` in `Output.layout_report()` reports the
frozen measured `Rect`, not the authored rectangle.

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
nested Canvas at a grid anchor and returns the same canvas; `canvas.panel` also
accepts a child Canvas in the same grid, spanning, named/overwrite and free-rect
forms as a Plot (rejecting image options). Insertion captures a snapshot of the
child's declarations, callbacks and projection roots without a live alias; copies,
overwrites and failed or re-entrant edits stay independent and atomic, and frozen
outputs keep only effective custom projection roots. Address nested panels with
full prefixed `PanelPath` values so sibling subgrids may reuse local names in
`LayoutReport.rect`, `Output.text_metrics`, `PickFrame.project`/`unproject`
and pick hits. Bind nested reserved or vacant slot anchors with
`RectRef.slot(row, column, *, owner=None)` (defaulting to the root grid, or
accepting `PanelPath`, `(row, column)` or a panel name, including canonical
free-panel paths) and pass them to `LayoutReport.rect`,
`Placement(..., slot=/box=)`, `Canvas.panel(Placement)` and `Output.compose`.
Nested Canvas levels support standalone axes, borrowed axes, Plot `GridLines`
and local `Element` rail components, fixed images and frozen content through the
same native pipeline. A single-step borrowed name resolves only within its
declaring level and never falls back to an outer Canvas; use a multi-step
`PanelPath` to borrow downward. Nested fixed images and frozen content keep their
own frame and do not expose internal axes or projections as layers of the
enclosing Canvas.

### Tables

In a hand-written table, `cell(row, column)` addresses the body from zero. A
header changes what readers see; the column key remains its original index. The
example highlights a count without changing its source, then replaces a missing
count with a separate observation:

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
`old.copy_with(display="pending")` on an existing cell; `display=None` restores
formatting from the current value. `Table.empty(rows, columns)` leaves holes;
insert a real cell with `set_cell` before using `set_cell_value`.

For a named table, select displayed fields with `columns`. Here the ID column
supplies row identity without appearing in the table. When February's rows arrive
in the opposite order, the display override follows ID 10 and the original key
`cost`, and the new decimal value keeps its trailing zero:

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

Use fixed image content alongside scientific panels. A local source is captured
when placed, including an SVG file's local drawing dependencies. Reuse `trend`
from the named panel example, put `sample.png` in the working directory and add
`logo.png` for the final composition example:

```python
from lichtung_plot.composition import ImageAsset

photo = ImageAsset.from_path("sample.png")
figure = Canvas.grid(1, 2).panel(0, 0, trend)
figure.panel(0, 1, photo, width=320, height=180,
             fit="cover", position="bottom")
# Existing Output values can also be passed directly to panel.
```

Rust takes the same sources through `panel`. Describe an image frame with
`PanelImage::new("sample.png").size(320., 180.).fit(ObjectFit::Cover).position(ObjectPosition::bottom())`
from `composition`. Specify both dimensions to fix the frame, or one dimension
to infer the other from the aspect ratio. Omit both to use the allocation. A PNG's
intrinsic size is its pixel size; an SVG `viewBox` supplies only a ratio. With a
320×240 image and a 320×180 frame, contain shows the complete 240×180 image
centered; cover with bottom alignment keeps 320×240 and clips its upper 60
pixels. Other fit modes are fill, none and scale-down. Set
`image_rendering="crisp-edges"` for nearest-neighbour PNG sampling.

A frozen `Output` retains its viewport and text geometry. Placing it as fixed
content, including inside a nested Canvas, does not expose its original internal
axes or projections as new Canvas scientific layers. Fixed images and frozen
content inside nested Canvases use the same frame sizing, clipping and picking
contract. SVG can preserve text; PNG and outlined SVG use the same frozen glyphs.
For external SVG text, read actual host substitutions with
`out.image_font_substitutions()`. Unsupported device-specific color or effect
conversion is reported when that output is requested.

Freeze the base once and put independently prepared content into a reserved frame
or onto a closed drawing boundary:

```python
from lichtung_plot import compose
from lichtung_plot.composition import Placement
from lichtung_plot.layout import PlacePoint, RectRef

page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=320, min_height=240)
out = page.render()
comp = compose(out, [
    Placement(photo, slot=(0, 1)),
    Placement("logo.png", at=PlacePoint.on(
        RectRef.plot_area("overview"), "top_right"
    ), anchor="top_right", width=64),
])
comp.svg("plate")
```

To find which copy of a point was clicked, pass the chart itself as the base and
call `render_for_picking()`. Use `frame.output` to save the same page you
queried. Here observation 904 also appears in the upper-left corner:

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
Hits follow visible paint order. A whole frozen output can cover a point but does
not supply observation identities; to retain a point, place its reference or its
captured `DrawnElement`. Rust uses `plan.render_for_picking()?` and
`hit.placement_index()`.

`Text` and `TextPanel` can be placed directly without a wrapper Canvas. `Text`
supplies only the body role, while `TextPanel` keeps title and body. Standalone
prose keeps the TextPanel body padding and does not add Canvas outer
`root_padding`. Box placement without `fit` relayouts prose under target
constraints; explicit `fit` lays out the natural viewport first and then scales
it.

```python
from lichtung_plot import Text
from lichtung_plot.layout import TextPanel

plate = out.compose([
    Placement(Text("Recheck 2"), at=(24, 16)),
    Placement(TextPanel("Note", "Wrapped body text"), box=(24, 44, 160, 72)),
    Placement(TextPanel("Scaled", "Body"), box=(24, 132, 80, 30), fit="contain"),
])
```

Rust uses `Placement::at(&Text::new("Recheck 2"), point)?` and
`Placement::boxed(&TextPanel::new("Note", "Body")?, frame)?`; `compose` bases
accept text directly as well.

`Placement(..., projection_from=path)` borrows the named frozen panel on the
composition's first base; pass `projection_from=(src_out, path)` (Rust
`.projection_from((&src_out, path))`) to use another frozen `Output`'s actual
panel projection independently. The supplier's real plot area, directions,
scales, breaks, categories and temporal mapping prepare only the new authored
`Element`/`Layer` or `read_element` `Primary` layer, without copying old
tables, re-rendering the supplier, or running that declaration's private scales,
titles or locators. Supplier and target panel paths resolve independently,
including root and child panels with the same name. A flat `ImageAsset` base can
accept such a new declaration with an explicit box or point; target
`PlacePoint.project` and rectangle references still resolve only against the
first base. Authored data-axis bindings are prevalidated against the supplier's
frozen numeric, exact temporal or categorical kind and original category keys:
mismatches and unknown present keys fail before preparation, missing observations
stay skippable, and one-axis roles validate only their used axis. Callbacks needed
by the selected supplier panel remain alive for the placement or its holder;
frozen outputs and composites release unused external roots. Fixed images, text,
plots, canvases and frozen fragments reject `projection_from`. In a recipe,
`projection_from = { panel = "survey" }` borrows a panel from the base; to borrow
from a separate output use
`projection_from = { frozen = { binding = "calibration" }, panel = "reference" }`
and supply that native `Output` under `calibration` when rebuilding. A PNG
cannot supply a panel projection.

`Placement(..., x_axis=..., y_axis=...)` — and the same options on module
`compose`, receiver `compose` on `Output`, `Composite`, `Plot`, `Canvas`
and `ImageAsset`, direct `Canvas.panel(Placement)`, and
`CompositionPlan.then` placements — selects the frozen content provider's actual
horizontal and vertical scientific axes independently of target
`PlacePoint.project`. `x_axis`/`y_axis` accept `"x"`/`"y"` or an
`AxisRef` such as `AxisRef.secondary("top", 0)`; floating axes, wrong
orientations, non-scientific content and responsive groups reject statically.
External `projection_from=(out, path)` validates selected provider axes while
building the placement; local path providers validate during composition.
Primary, independent and converted secondary axes reuse the frozen range, scale,
direction, breaks, temporal/category mapping and conversion callbacks for authored
`Element`/`Layer` content and `read_element` `Primary` layers, while
explicit authored axis bindings remain supported. Only callback roots needed by
effective content component axes and actually present data stay pinned until
frozen; overridden defaults and unselected supplier secondary branches are
released, original Python callback exceptions keep identity across retries and
re-entrant composition, and frozen outputs do not rerun callbacks during export.
The recipe keeps content `x_axis` and `y_axis` on the placement, separate from
the target point's axes.

Independent authored `coordinates.Axis` and `Ticks` values can be placed
directly without a wrapper Canvas, including as the base of `compose(axis, ...)`
and in recipient `compose` forms. They reuse native axis measurement, tick and
text planning, independent layout feedback and frozen text/metrics readback; exact
tick labels retain structured `Text` (including math and `alt`). `at`, `box`
and reserved `slot` placements support explicit sizing and `fit`. Capture
snapshots the declaration and its callbacks: callbacks stay pinned during working
operations, original exceptions propagate unchanged, and frozen compositions
release locator/formatter roots and replay exports and readback without rerunning
callbacks. Borrowed `Axis.from_panel(...)` primary and
`AxisRef.secondary(side, index)` copies and their `Ticks.major`/`Ticks.minor`
bands from a frozen base are also accepted by `compose` and re-measure on the
destination span from frozen ticks, labels, explanations, mappings and scaled minor
coordinates without replaying supplier callbacks. Same-side slots (including
hidden declarations), source visibility, converted/independent direction and
breaks, exact temporal values, natural/minimum widths, fit scaling and
label-overlap rejection are preserved; missing or non-projectable sources report
addressed diagnostics. `GridLines`, floating axes and standalone axis placement
recipes remain rejected.

```python
from lichtung_plot.coordinates import Axis, Ticks

axis = Axis.bottom(window=(0, 13), title="duration", major=[(0, "start"), (2, "mid"), (13, "end")])
plate = out.compose([
    Placement(axis, at=(15, 16), width=794),
    Placement(Ticks.major(axis), box=(40, 176, 620, 100)),
])
```

Independent authored `Legend::groups`, `LegendGroup` (including colorbars),
`LegendEntry` and `LegendSymbol` values can be placed directly without a wrapper
Canvas. They reuse native guide preparation, `GuidePanel` measurement, the guide
font census, key boxes and transparent standalone paper with no Canvas outer
padding or fabricated title. Direct sources use Publication; an editable Canvas
reserved-slot placement inherits its actual parent theme. Box or slot placement
without explicit `fit` relayouts the guide under target constraints; explicit
`fit` lays out the natural viewport first and then scales it. On a frozen native
`Output` base, Rust final composition also copies owner-dependent guides:
`Placement::at/boxed/in_slot(Legend::shared() | Legend::from_panel(path), ...)`
freezes the accepted effective legend without retaining or rerunning formatter,
edit or build callbacks and leaves the base unchanged. `Legend::shared()` copies
only the root Canvas Shared legend; nested-Canvas Shared legends stay local.
`Legend::from_panel(path)` resolves the full canonical Plot owner path across
nested Canvas grids and free panels, including downward cross-level route sources,
repeated mounts, static inset children and actual Marginal regions selecting
their owning Plot's legend, and rejects non-Plot owners, forged subpaths and absent
or hidden legends. The new placement reflows through native guide measurement
and fit and fails on hard fit misses.

For a row-faceted Plot, use the Plot path or any occupied facet to move or copy its
entire merged legend. These are aliases: two moves would claim the same legend.
Heatmap and Beeswarm have a separate legend per occupied facet, so specify the
exact path, for example
`Legend::from_panel(PanelPath::from("temperatures").facet(("N", "wet")))`. An
empty intersection never supplies a legend. To move a detail view's legend,
append its original inset slot to the parent path, as in
`Legend::from_panel(PanelPath::from("stations").facet("B").inset(1))`. The
parent keeps its own legend.

On an editable Canvas, move the whole guide with Rust `panel_at` or
`panel_placement`, or Python `Canvas.panel(Placement(...))` (`at`, `box`,
reserved `slot`) and the `at=`/`box=` shorthands. This releases the automatic
position and keeps source theme, text roles, callbacks and domains. A Plot can
move its own guide with
`plot.component(Placement::at(Legend::from_panel(PanelPath::root()), (12., 8.))?)?`
or `plot.component(Legend.from_panel(PanelPath.root()), at=(12., 8.))` in
Python. Only one editable destination can claim each effective guide. Replacing a
grid Plot at the same path rebinds its PerPlot route. Remove a Free source together
with its route; replacing or removing the source alone fails atomically. Shared
routes belong to one Canvas level. Python `free_panels()` exposes `name`,
`path` and `rect` (`None` for floating items). On a frozen base, chained
`compose` calls copy the guide each time without rerunning formatters or build
callbacks. Flat `ImageAsset` bases reject automatic routes; recipes reject
authored and routed guide placements.

```python
from lichtung_plot import Color
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol

keys = LegendGroup.entries([
    LegendEntry("Control", LegendSymbol.fill(Color.hex("#3B6FB6"))),
    LegendEntry("Treatment", LegendSymbol.line(Color.hex("#D08042"))),
], title="Groups")
plate = out.compose([
    Placement(keys, at=(24, 16)),
    Placement(Legend.groups([keys]), box=(24, 96, 160, 80)),
])
```

`PlacePoint.axes(x, y)` accepts independent axis components: a rectangle
coordinate from `rect.x(f)`/`rect.y(f)`, or a finite CSS-pixel number. Mixed
axes resolve against the same frozen base report before one optional signed
CSS-pixel offset; two fixed numbers are equivalent to `PlacePoint.xy`.
`PlacePoint.project(point, *, panel=None, x_axis=None, y_axis=None)` (Rust
`PlacePoint::project`) projects a `DataPosition` or typed `(x, y)` pair on
both axes — finite numbers, `str` categories, `date`, `Timestamp` or
timezone-aware `datetime` (preserving nanoseconds and `fold`),
`Duration`/`timedelta`, or explicit `DataCoordinate` (`key` for
Boolean/integer/float/tuple raw keys and `key_series`/`category_series` for
positioned series) — through the frozen base's winning scientific panel projection
before `.offset(dx, dy)`. It also accepts a `TextPosition` mixing
`TextCoordinate.data`, `data_area_fraction` and `figure_fraction`, forwarded
to native projection; `TextPosition.corner` is rejected. `x_axis`/`y_axis`
optionally select a non-default scientific component using `"x"`/`"y"` or an
`AxisRef` (for example `AxisRef.secondary("top", 0)`); omitted axes use the
primary axes, explicit selections must match that component's orientation and be
scientific (floating axes and fractions are rejected), and read-only
`.x_axis`/`.y_axis` properties return the explicit `AxisRef` or `None`.
Projection uses the frozen panel's actual secondary independent, temporal or
converted axis mapping and keeps only needed frozen transform callbacks alive
while the output lives. Ambiguous bare values (Booleans, tuples, naive
`datetime`/`LocalTimestamp`, `timedelta64`) raise `TypeError` instead of
being guessed. `projected_target` returns `(TextPosition | DataPosition,
PanelPath | None)` or `None`, and `get_offset()` reads `(dx, dy)`.
`BoxTarget.corners` uses the same resolution for both corners, and recipe capture
preserves fixed CSS-pixel scalars, pure fixed `xy` points and typed projected
declarations (`project = [x, y]` or `project = { x = ..., y = ... }`, with
non-default `x_axis`/`y_axis` siblings).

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
written `out.compose(photo, slot=(0, 1))`. By default the output retains its
complete original frame. With `expand_canvas=True`, new visible ink can enlarge
it. For example, placing an opaque 20×10 image at (-20, -10) expands the base's
top-left to (20, 10) in the new output. Every subsequent placement still uses the
first base's origin; read `base_origin_in_output` to translate between frames.
The original layout report stays fixed.

Existing `Composite` values are accepted as fixed Canvas panels. To float content
over a still-editable reservation instead, use
`page.panel(Placement(photo, slot=(0, 1)))` (Rust `panel_placement`); it does
not fill the reserved slot. Editable free items also accept the native Placement
shorthand `page.panel(item, at=... | box=..., name=...)`, or a complete
`page.panel(Placement(...), name=...)`; targets are mutually exclusive and each
placement registers with its canonical free-panel identity and callbacks.
Composing a new independent native Plot does not inherit the frozen base's theme;
borrowing an editable slot follows normal Canvas theme inheritance.

Composite PNG publication defaults to 1× for a flat image base and 300 DPI for a
native base. `comp.output` exposes the complete frozen Output, whose own PNG
default is 300 DPI.

#### Connectors and editable declarations

`Element.connector(start, end, *, shrink_start_px=0.0, shrink_end_px=0.0, curve=None, arrow=None, stroke=None, name=None)`
declares a connection between two independent `PlacePoint` targets in one
layout or inside one mounted plot. Each endpoint is an authored `PlacePoint`,
including projected panel points, rectangle references, mixed axes and offsets.
`curve` is a projected `CurveShape`, `arrow` is an `ArrowStyle`, and
`stroke` uses the ordinary local `Stroke`/`False`/`None` directive.
`get_connector()` returns a `ConnectorSpec` with read-only `start`, `end`,
`shrink_start_px`, `shrink_end_px`, `curve` and `arrow` properties.
`with_endpoints(start, end)`, `with_curve(curve)` and
`shrink_px(start, end)` return independent edited elements preserving other
parameters and paint; `.name(...)` or constructor `name=` sets the declaration
name. Non-connector elements return `None` and reject those edits; nonfinite or
negative shrink lengths and non-projected curves fail with native `DataError`.

`Canvas.add_connector(link, *, name=None)` and
`Plot.add_connector(link, *, name=None)` attach the declaration to the declaring
layout and return the same owner. They do not occupy a grid cell or free panel,
and endpoint paths resolve relative to that owner, including facet and inset
paths; nested Canvases keep their own scope. Query through `elements()` or
`element_ref()` with `role=ElementRole.CONNECTOR` and the declaring
`PanelPath`, read with `read_element`, replace endpoints with
`replace_element(ref, element.with_endpoints(...))`, edit `stroke`, `arrow`
and `visible` through `edit_elements`, and remove with `remove_elements`. The
declaration has no source rows; picking reports `ElementRole.CONNECTOR` and no
`source_rows`. An extracted `DrawnElement` can still be placed as ordinary
frozen ink.

On a frozen native `Output` or `Composite`,
`out.compose(Placement.connector(link, *, boundary=None))` or a mixed placement
list resolves both endpoints through that base's actual panel projections.
`Placement.get_connector()` returns the owned `Element` (or `None` for
ordinary placements), preserving authored `PlacePoint` values rather than the
drawn, shrunk endpoints. `Placement.connector` is a dedicated dual-target
placement: non-connector elements reject, ordinary
`Placement(link, at=/box=/slot=...)` with a connector rejects, and additional
transform, size, fit, position, projection or axis options are incompatible.
Unknown panels, ambiguous or absent projections and exhausted shrink lengths fail
explicitly.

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

A direct `Layer` placed in a Canvas grid cell or free panel is the mounted root
and owns its children. A direct `Element` is its own root, even when it is a
closed `read_element` snapshot carrying data bindings. A direct `Plot` or
`Drawing` keeps its scientific layers and their `LayerSlot` values
(`PRIMARY` or added slots). Canvas panel roots and declarations attached to a
Plot as rails or floating components use `ElementAttachment.PANEL` or
`ElementAttachment.COMPONENT` and have no `LayerSlot`: a scientific slot exists
only on a real Plot scientific layer. A `None` layer slot does not make a
declaration read-only or unaddressable; `element_ref`, `element_info`,
`element_properties`, `read_element` and edit entries address both kinds of
tree. Select a panel root by `panel=` and walk to its children with `parent=`.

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
ordinal, so only that row changes. `frozen` keeps its old painting and fragments,
while a later render of the edited page uses the new point size. Property edits
preserve identities, so `root`, `point` and `row` remain valid. Mounting a
closed read-back snapshot again gives every inserted node fresh identity.
Replacing or removing a declaration or panel invalidates references into the
replaced subtree, while frozen `Output` values still resolve their original
declarations.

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

Scientific images can supply both axes themselves. In this example the field
fills the plot area; its extent gives outer edges in data units. Row zero is at
the top by default, so the first pixel spans x = 11 to 14 and y = 2 to 6. Project
its center to locate it on the page:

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
remaining plot area. Placing the entire drawing also brings its page background.

With no placement-level provider selection, a new bound `Layer` may select one
data axis with `x_axis=`/`y_axis=` (Rust `Layer::x_axis`/`Layer::y_axis`):
that axis borrows a unique native supplier while the other independently trainable
axis uses the layer's own observed domain. This single-axis selection differs
from `Placement(..., projection_from=...)` and placement-level
`x_axis`/`y_axis`; those select axes from the provider's full projection for
the placed content, check declared domain/category compatibility, and do not fall
back to independent training. External `projection_from=(output, path)` uses
that frozen panel's actual plot area and axes. Mapping new values can invoke the
selected transform but does not rebuild the supplier or regenerate its ticks.

Layout mounting and element edits remain separate. Grid or free-panel placement,
replacement and removal use Canvas panel/free-panel operations; a root panel is
not a sibling inside its own group. `move_elements` reorders sibling
declarations under one actual parent while keeping their existing relative order;
`before`/`after` require a live sibling in the same list, and
`below`/`above` mean its beginning/end. Member selections are not structural
targets. On a Plot, reorder rail roots among rails and floating roots among
floats; neither list shares movement anchors with scientific layers. Moving keeps
identities; replacing preserves the slot, name, position and options while giving
the new subtree fresh identities, and removal retires the selected subtrees.

#### Reuse guide declarations and floating layers

The existing `guide_horizontal`, `guide_vertical`, `guide_segment`,
`guide_line`, `guide_x_band` and `guide_y_band` methods append Added
single-element layers whose leaf roles are `REFERENCE_LINE` or
`REFERENCE_BAND`. A `facet=` target stores the original typed facet address,
not a row number or display position; explicit tuple-valued single keys use
`FacetKey.raw(...)` or `FacetCell.single(...)` so they are not read as grids.
`target="all"` broadcasts explicitly, while `target=path` or a non-empty path
sequence selects actual panels; literal `"all"` as a key stays distinct from
broadcast. Guide declarations create no observation rows, and their picks report
no `source_rows` or member key. Invalid destinations reject before appending and
leave the plot unchanged.

In this recovery assay, move the 90–110% acceptance band behind the samples.
Reuse only the 100% target line for a second run with a narrower y range; the new
axes determine where the line falls.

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

To carry the position, projection choice and edited rows together, take a
component view after the edit. Reattaching the view creates new references. Its
`get_placement()` also works on a finalized base. Here `PanelPath.root()`
selects each destination's own axes; the point at source row 202 keeps its new
size after the original float is removed.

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

The same native recipe grammar serves Rust, Python and the command. Capture
actual input selections and configuration, then supply new observations without
keeping old rows in TOML:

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

Full recipes restore the concrete family and original input modes; Style recipes
transfer applicable appearance while retaining target data and prose; Layout
recipes preserve the real named slots and grid policy for later filling. Rust
equivalents are `get_recipe`, `get_recipe_with_scope`, `recipe::Bindings` and
`build_with`; rebuilding a Full recipe returns the actual `RecipeFigure`
variant. `CompositionPlan` also retains an ordered sequence of actual placements
over its own native or fixed base.

By default, path labels rotate rigid units along the path. To curve the outlines
themselves, use `plot.pathtext(route, "North", bend=True)` or
`Element.pathtext(route, "North", bend=True)` in Python, or append `.bend(true)`
to `Element::pathtext(...)` in Rust. In Python `route` can be a `Path2D` or
a live `ElementRef`; for an independent table use
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`. Read
the setting on the label with `element.get_path_text().bend`. Use outlined SVG or
PNG for continuously bent text.

A Full recipe stores this choice as `guide.bend` (default `false`). It keeps
the original `Path2D` or the independent layer's `x` and `y` selections
(`PathTextCarrier::LayerXY`); use `recipe.bindings()` to find track inputs for
`build_with`. The next render measures the new path, so a fractional station
follows the new length. For a line already on the plot, use
`Element::pathtext(plot.element_ref("river")?, "North").gap(4.)?`; a Full
recipe reconnects the label to the rebuilt line even if the label draws first.
Query the rebuilt plot for fresh references. Use `repeat_groups(true)` to label
each original connection group and `group(key)` to edit one label.

To reuse lettering, call `target.apply_style(&full.style()?)?` in Rust or
`target.apply_style(full.style())` in Python, or capture Style directly. Match a
path label at the same position in the named layer and its groups. The target
keeps its words, path, direction, station, bending, gap and per-group edits; the
source path can remain unbound. An ordinary text element cannot stand in for a
path label.

To make a declaration usable without a plotting program, create
`measurements.csv` containing `day,rain` with rows `1,2` and `3,5`, then
save this as `trend.toml` beside it:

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
lichtung-plot run trend.toml
lichtung-plot run trend.toml --action layout -o layout.json
lichtung-plot fonts check "Noto Sans" --json
```

Use `template line --input-mode xy` for a commented starting declaration.
Omitting the layout destination writes the native report to stdout. An image or
layout destination override applies only to this call. CSV, TSV, JSON, NPY, NPZ
and Parquet are read locally by the native core. An explicit replacement memory
binding skips its default file and reading options. `check` validates actual
scientific inputs without drawing. The shared recipe grammar is specified in the
repository's `specs/09_DATA_ADAPTERS.md`.

#### Use panel text as a path

This Full recipe draws the outline of the letter B at its position on the source
page. Change the body in `notes` and rebuild to update the path:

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

`panel` selects the owner on the source page. Here `[0,0]` and `"notes"`
select the same cell. Use `target="title"` for a plot title and
`target="text_panel_title"` for a text-panel heading. For targets with
arguments, use a table: `target={kind="row_title",row=1}` selects the second
row on the Canvas itself (omit `panel`). On a scientific panel,
`target={kind="tick_label",axis="x",index=1}` selects the original second tick
slot, even on a reversed axis.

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
through nested groups. A layer name alone works if it owns one text declaration.
Select at most one original member: `group=[7]` uses the numeric key, distinct
from `group=["7"]`. For a row label use `row_id=42` or `row_slot=2`; for a
heatmap label use `member={kind="cell",row="C",column="A"}`. Hidden labels have
empty outlines; missing or ambiguous addresses fail.

#### Reuse the appearance of a formula

To color the exponent in a second title, style the formula in the first one. The
receiving title can have a prefix and an extra subscript:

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
style of the matching formula and keeps the receiver's wording, description and
formula source.

Each requested path must identify one run in each text, counting unstyled runs.
If two exponents match, the whole edit fails and the target keeps its previous
appearance. An actual inline change clears the original block's `markup_source`
and source spans. Applying the same inline style or changing only block layout
keeps them.

#### Style axis text without moving ticks

Here the same underline reaches the target's nonempty tick `v` and the top title
`s`. The empty tick at 2 and the top axis limits stay in place:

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

On each primary axis, all nonempty exact labels must share one appearance on the
source, and each receiving label must have the requested fragment. The style
keeps the target's positions, order, reversal and major tick policy. Separate tick
lists on floating and local axes take literal strings only;
`SecondaryAxis.ticks` accepts strings or `Text` (Full recipes still reject
non-literal rich secondary ticks), and `SecondaryAxis.independent` accepts
matching numeric or temporal `limits` with typed `.window` readback. Axis
titles accept strings or `Text`; `SecondaryAxis.label` returns `Text` or
`None`.

Match a secondary axis by side, index on that side and mode (independent or
converted), a floating axis by `name`, and an `axis_in` edit by its original
selector. A numeric explanation keeps its wording and literal unit; to style a
fragment, supply authored text with `NumericExplanation.text(...)` on the
receiver. Automatic notes accept block appearance only. These rules also apply to
ndarray and Polars `apply_style` and to `model.get_recipe().style()`.

#### Style a series key and its observation labels

The underline goes to `k`, the key for the whole series. Color and opacity apply
to the group of point labels. The target still reads `term` as math and leaves
the second point unlabeled:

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
edits; you can still bind another column from the same table. This also holds for
ndarray and Polars `apply_style`. On a Line, `point_layer(legend_label=...)`
names supplemental points and `labels_at=` binds their rows. Literal `labels=`
cannot receive a `labels_at` style. An overlay's `key=` takes precedence over
its inherited `series_key`. Match the attachment by name (native slot if unnamed)
and kind, and its supplemental points by declaration order. Guide titles need the
matching mapping, such as `point_size` for `point_size_label`.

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

#### Style a native note and a whole-label edit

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

Native text matches by layer name (slot if unnamed) and declaration path,
including group indices and a marker's `symbol`. Replacing required text updates
the declaration. You can clear a separate `font_size` to reveal the block size,
but cannot clear the required text itself. A whole-label style needs a whole-label
edit on the receiver; a column or a single edited row cannot supply one. Full
recipes retain data-direction endpoints. Style keeps the receiver's directions,
including a Line point layer's `label_text_layout` when a new `label_layout`
would mask it.

#### Direct authored declarations

Direct 2D authored declarations (`Drawing`, `Layer`, `Element`, `Path2D`,
`Polygon`, `MultiPolygon`, `Geometry2D`, `PixelData`, directed multi-turn arcs
and `CurveShape` connections) and adapter `LayerAdapter` values can be placed
directly into `Plot::add`/`add_with`, `Canvas::panel` and `Output::compose`.
Use `Plot::overlay` with raw-key `facet`, `target="all"` broadcast, `split`
(resolved strictly from the overlaid plot's own table), `axis_in` and
independent secondary axes (`y_axis="right"`). Inspect and atomically edit
declared elements via `element_ref`, `read_element`, `element_properties`,
`edit_elements` and same-frame `render_for_picking()` (`PickFrame`). Extract
frozen clipped fragments via `output.drawn_element(ref)` (including
`row_id`, `row_slot`, `group` and `member` references) or
`select_drawn(selector)` (`DrawnSelector` on `Output` and `Composite`, with
`panel`, `slot`, `name`, `role`, `side`, `axis`, `element_path` and
mutually exclusive `row_id`/`row_slot`/`group`/`member` filters)
(`DrawnElement`) without rerunning callbacks; composition recipes support acyclic
`[sources.<name>]` graphs, `drawn = { source, selector }` and direct
`frozen = { binding }` fragment bindings while rejecting non-portable callbacks
on export.

For native Rust, ndarray and Polars, use
`plot.series_key(LayerKey::Label(Text::new("Fit")))` on Scatter or ordinary
Line. `get_series_key()` borrows the request. `host.overlay(model)` inherits
it; `host.overlay_with(model, Overlay::default().key(LayerKey::Auto))` resets it
for that attachment. `LayerKey` and `Overlay` live in `elements`.

For example, place `Element::text(Text::math(r"\frac{11}{23}"))` to lay out a
new fraction at the destination. To reuse the exact fraction you already
rendered, pass its `DrawnElement` to `Element::frozen`. The fragment keeps the
original glyphs and fraction bar even after you edit the source element.
