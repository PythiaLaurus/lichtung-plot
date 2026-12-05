<a id="composition"></a>
## Facets and Canvas

[简体中文](../zh-CN/index.html#composition)

Facets split one scientific plot; Canvas owns separately authored Plot/TextPanel
owners. FacetSpec::row/column/grid/wrap attaches a complete layout; wrap requires
positive column count. Facets retain the owning Plot's theme and do not introduce
a new scope. Generic faceted plots cannot be embedded in Canvas. Matrix owns a
native variable grid; Marginal has its own nongeneric marginal layout.

Canvas::grid creates declared row-major topology. `panel` consumes an exact Plot
and erases its marker at heterogeneous storage, without weakening validation.
`panel_span(row,column,row_span,column_span,plot)` owns one positive rectangle,
anchored at its top-left. Covered slots are occupied, not additional producers.
Strict insertion rejects Plot/TextPanel overlap in either order; range groups name anchors.

`set_panel(row,column,plot)` and `set_panel_span(...)` explicitly overwrite a
region. Every intersecting Plot/TextPanel is removed as a whole, even if only a
covered nonanchor cell overlaps; all of its old cells become free, including those
outside the new rectangle. For example, replacing cell `(1,1)` in `A A B / A A C`
leaves `. . B / . X C`. Touching edges without shared cells do not overlap.
Spans/bounds and replacement resources are validated before removal. The grid,
headers and range-group requests are not silently rewritten; normal preflight
checks apply to the resulting topology. Later export renders the whole composition.

```rust
{{#include ../../../../crates/lichtung-plot/examples/11_canvas_spans.rs:example}}
```

A spanning Plot has one continuous body and one set of axes/prose/guides.
Row titles cannot cut through its footprint. Shared categorical row bands require
matching vertical footprints and complete category/selection policies;
FirstColumnPerRow does not guess correspondence between unequal bands. Parent
geometry overrides embedded standalone sizing requests; declared tracks still
position headers independently of owner rectangles.

Canvas root selects its explicit theme, captured local default or Publication.
Children without an explicit theme inherit the effective root; an explicit
child theme replaces it completely. Root prose, headers, TextPanel and Shared-guide
chrome use Canvas appearance, while scientific child marks/axes use Plot appearance.

```rust
{{#include ../../../../crates/lichtung-plot/examples/04_canvas_themes.rs:example}}
```

Use `range_group("x", ["overview", "detail"])` in Python, or
`range_group(AxisRef::X, ["overview", "detail"])` in Rust, to share the automatic
continuous horizontal domain of two named plots. Coordinate pairs also select
the declared grid anchors. Shared ranges retain individual tick-generation and
formatting choices. Shared guides retain raw
identity/paint compatibility and use Canvas composition; conflicting aliases or
styles fail rather than being merged heuristically. See [themes](#themes).

Configure exact children before insertion. Canvas clones share immutable placements
until an edit separates them; unchanged native Plot payloads remain shared, without
live child aliases. For borrowed failure-safe edits, use
`place_panel(row,column,row_span,column_span,item,overwrite)`. It retains the
Canvas after an error and avoids copying an unshared growing owner set. The
consuming placement builders use that same mutation path. Exports borrow
configuration and render anew on every call.

Name existing grid anchors with `name_panel(row, column, name)` and read them
with `slots()`. A name selects the same whole footprint as its numeric anchor.
Reserve deliberate blank space with `reserve`; its minimum size participates in
the normal grid allocation. For example, given a Plot `trend` in Python:

```python
page = Canvas.grid(1, 2).panel(0, 0, trend).name_panel(0, 0, "overview")
page.reserve(0, 1, min_width=160, min_height=96).name_panel(0, 1, "notes")
page.panel("notes", title="Observations", body="Retained observations.")
```

The named placement fills the complete reserved footprint. A filled slot
requires explicit `overwrite=True` to replace it. Rust uses
`panel_named(name, item)`, `set_panel_named(name, item)`, and
`reserve(row, column, (min_width, min_height))`; pass a native `TextPanel` to
`panel` for prose. Scientific references can select a named anchor through
`PanelPath::panel_named` (Python `PanelPath.root().panel(name)`).

Read the actual accepted allocation from a frozen output. In Python:

```python
from lichtung_plot.layout import RectRef

out = page.render()
report = out.layout_report()
area = report.rect(RectRef.plot_area("overview"))
notes_box = report.rect(RectRef.panel("notes"))
```

The report uses CSS pixels from the top-left of the output. `grid_cells`
distinguishes ordinary empty cells, reservations, content anchors and covered
cells. `RectRef.slot(row, column)` selects an actual unfilled reservation's
complete footprint. `paint_order` and `boundaries` describe the real closed
native drawing batches and their stable adjacent gaps. Rust exposes the same
values through `out.layout_report()?.rect(&RectRef::plot_area("overview"))?`.
Reading an existing report requires no new scientific or layout preparation.

### Images and frozen panels

Use fixed image content alongside scientific panels. A local source is captured
when placed, including an SVG file's local drawing dependencies.

```python
from lichtung_plot.composition import ImageAsset

photo = ImageAsset.from_path("sample.png")
figure = Canvas.grid(1, 2).panel(0, 0, trend)
figure.panel(0, 1, photo, width=320, height=180,
             fit="cover", position="bottom")
# Existing Output values can also be passed directly to panel.
```

Rust takes the same sources through `panel`. Describe a particular image frame
with `PanelImage::new("sample.png").size(320., 180.)
.fit(ObjectFit::Cover).position(ObjectPosition::bottom())` from the
`composition` module.

Specify both dimensions to fix the frame, or one dimension to infer the other
from the original aspect ratio. Omit both to use the actual allocation.
A PNG's intrinsic size is its pixel size; an SVG viewBox supplies only a ratio.
With a 320×240 image and a 320×180 frame, contain shows the complete
240×180 image centered in the frame. Cover with bottom alignment keeps the
320×240 object and clips its upper 60 pixels. The remaining fit modes are
fill, none and scale-down. Set `image_rendering="crisp-edges"` for nearest
neighbor PNG sampling.

A frozen Output retains its existing viewport and text geometry. Placing it
does not expose its original internal axes as new Canvas scientific layers.
SVG can preserve its text; PNG and outlined SVG use the same frozen glyphs.
For external SVG text, read actual host substitutions from
`out.image_font_substitutions()`. Unsupported device-specific color or effect
conversion is reported when that output is requested.
