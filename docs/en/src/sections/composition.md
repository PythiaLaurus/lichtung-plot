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

Shared ranges and Shared guides are distinct relationships. Matching ranges need
not imply equal tick-generation or formatting choices. Shared guides retain raw
identity/paint compatibility and use Canvas composition; conflicting aliases or
styles fail rather than being merged heuristically. See [themes](#themes).

Configure exact children before insertion. Canvas clones share immutable placements
until an edit separates them; unchanged native Plot payloads remain shared, without
live child aliases. For borrowed failure-safe edits, use
`place_panel(row,column,row_span,column_span,plot,overwrite)` or strict
`place_text_panel(row,column,panel)`. They retain the Canvas after an error and
avoid copying an unshared growing owner set. The consuming placement builders use
that same mutation path. Exports borrow configuration and render anew on every call.
