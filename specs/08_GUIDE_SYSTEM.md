# Guide System

Position functions are axis-only scientific locators, separate from guide numeric
formatting. Their operation-local results and complete formatted presentations are
resolved before final font sealing/capture. Guide candidate probes preserve actual
fit misses rather than retrying application locators or changing fixed sources;
repeated identical actual-view contexts reuse required materialization independently
of optional child layout reuse.

Continuous numeric presentation retains its selected factors, unit, precision and
optional common explanation alongside labels. Shared guides resolve these once
from the merged final domain under equal complete NumericFormat policies. The
common explanation is a measured internal section operand using the existing
legend-label role unless its Text supplies a local style/layout. It participates
in intrinsic width, assigned section height, ink containment, source census and
frozen replay; it is neither a separate unit legend nor post-render text.
Function policies compare shared immutable handle identity plus all normalized
options before invocation. Replaced local guide functions are suppressed. Only
the merged final-domain semantic owner invokes the function, retaining its one
ordered result/explanation independently of optional layout caches. Returned text
is validated/admitted/measured unchanged, with no locale or rounding postprocess.

## One Explanatory Owner

A guide is one typed PreparedGuide containing ordered sections whose bodies are
Symbols, Symbol, Swatches, ContinuousColor, Alpha or AuthoredAlpha. It has one
frame/chrome envelope, one font census traversal, one placement/collision owner,
one measurement/cache path and one frozen LegendDrawPlan. Combined/Separate is
not a second renderer. Native color-plus-alpha is admitted within this envelope;
categorical-RGB and continuous-color Shared contributors remain incompatible.
Independent groups, multi-group authored legends, standalone `LegendEntry` and
bare `LegendSymbol` panels use the same prepared guide, measurement, drawing
and picking path.

Source owners are `crates/lichtung-plot/src/decorations/legend/discrete.rs`,
`crates/lichtung-plot/src/decorations/legend/discrete/composition.rs`,
`crates/lichtung-plot/src/decorations/legend/discrete/projection.rs`,
`crates/lichtung-plot/src/decorations/legend/descriptor.rs`,
`crates/lichtung-plot/src/decorations/legend/alpha.rs`,
`crates/lichtung-plot/src/decorations/legend/measurement.rs` and
`crates/lichtung-plot/src/decorations/legend/continuous.rs`.
Appearance/local metrics belong to [Theme](03_THEME_SYSTEM.md), scientific alpha
to [property ownership](04_VISUAL_PROPERTY_OWNERSHIP.md), source/precision to
[numbers](06_NUMERIC_PRESENTATION.md), containing placement/feedback to
[layout](05_LAYOUT_SYSTEM.md).

## Public Policy And Scope

LegendPolicy is automatic, Hidden or explicitly visible at one typed position.
LegendComposition is closed Combined(default)/Separate, attached by consuming
Plot::legend_composition on exact `kind::Legend` families or Canvas for Shared.
LegendContent is attached with the same ownership and exact `kind::Legend`
family scope (including ndarray and polars adapters) via `Plot::legend_content`
and `Canvas::legend_content`, with `get_legend_content` readback.
Both store concrete complete choices. Any has no Legend configuration. Repeated
setters replace their own input, independently of Theme, Labels, visibility,
placement, sizing or setter order.

Inside positions retain both geometric anchor and data-clearance edge.
InsideTopRight and InsideRightTop share a corner but request Top versus Right
clearance respectively; analogous edge-qualified corners remain distinct even
when their current boxes coincide. Explicit anchors do not move to another edge
as fit recovery.

| Owner | Composition / chrome / prepared glyphs |
| --- | --- |
| Standalone Plot | Plot selection/Theme/source keys |
| Merged row-facet legend | Partition selection and theme, parent-ordered symbol union |
| Separate Heatmap or Beeswarm facet legend | Occupied child's effective theme, including an explicit panel override |
| Canvas PerPlot | Each Plot selection and complete resolved Theme |
| Canvas Shared | Canvas selection/chrome/text, each source Plot's complete glyphs/neutral RGB |
| Canvas Hidden / Hidden Plot contribution | No scientific explanatory sections/projections/aliases/font work |
| Independent Canvas legend group / entry | Canvas guide roles and chrome, literal keys, swatches, an explicit color scale or an explicit alpha mapping |
| Independent Canvas bare `LegendSymbol` | Canvas theme key box and resolved mark styles only, with no `LegendFrame`, chrome, text target or font census |

Shared ignores stored child composition without mutation or conflict; switching
back to PerPlot restores its meaning. Explicit child legend position rejects under
Shared because it cannot be honored. Hidden still validates scientific bindings,
styles, exact color coverage and domains, and visible marks still coordinate raw
color identities. An unsupported Separate explanation may be suppressed by Hidden;
invalid scientific input may not.

Heatmap/Beeswarm own measured native right guide tracks; Matrix its native trailing
grid track. Transporting their descriptor for identity, census or Shared union
must not create another outer panel guide. Hidden suppresses native placement.
A Matrix mounted in Canvas uses its native track only for local placement;
Shared consumes its contribution once per mount.

## Python legend placement

Python `lichtung_plot.guides.Legend.from_panel(path)` and `Legend.shared()`
use the native PerPlot and Shared rules below. Pass a `PanelPath`, a name
or a zero-based `(row, column)` tuple for `path`. The immutable request
captures only the selector. The source retains its callbacks through the
ordinary Canvas placement and operation snapshot, including during
reentrant edits. Replacing a destination does not retire the source.

Editable Python Canvas placements also move these live guides: pass the route
to `Canvas.panel(Placement(...))` (including `at`, `box` and reserved `slot`
targets), or use the `Canvas.panel(route, at=... | box=..., name=...)`
shorthand. The declaration has one destination; `at` uses the natural or
configured dimensions and anchor, while `box` and borrowed slots reflow the
guide unless `fit` is explicit. The source's automatic slot is released before
sizing, one effective guide is measured and painted using the source's theme,
text roles and domains, and the source keeps its callbacks. Duplicate claims
fail before scientific preparation. For PerPlot `Legend.from_panel(path)`
routes, replacing a grid provider at the same still-resolving anchor (for
example `panel(name, replacement, overwrite=True)`) rebinds the route to the
replacement and renders its new guide once; replacing or removing a dependent
Free provider through `replace_free_panel`/`remove_free_panels` rejects
atomically while a route depends on it, and removing route and provider together
succeeds atomically. `Legend.shared()` is a Canvas-level route, not tied to one
provider, so replacing a contributing grid panel recomputes the Shared guide.
Replacing or removing the destination restores automatic placement.
`Legend.source` returns that Legend declaration's own original selector
(including names, not necessarily canonical); `free_panels()` exposes only
`FreePanel` fields `name`, `path` and `rect` (`None` for floating
placements) and cannot read back the route or `Placement` declaration.

`Legend.groups(groups)` accepts a nonempty ordered sequence of
`LegendGroup` values and uses the native multi-group rules below. The
read-only `Legend.source` property mirrors `Legend::source` without
preparation: `"shared"`, a `PanelPath` preserving names and complete
paths, or an ordered `tuple[LegendGroup, ...]` preserving duplicates.
Each returned group retains its own callbacks independently of the
`Legend` and `Canvas`.

`plot.legend_content(*, prepend=..., append=..., edit=...)` and
`canvas.legend_content(...)` mirror the native `LegendContent` plan. Each
incremental keyword accepts one value (`LegendGroup` for `prepend=`/`append=`,
`LegendEdit` for `edit=`) or an ordered indexable sequence; `replace=` requires
a nonempty group/reference or sequence and is mutually exclusive with explicit
incremental keywords; no arguments restore automatic generation. Every call
replaces the previous plan and returns the owner. Declared groups and edits are
not formatted or resolved before the plan becomes active. `get_legend_content()`
returns an immutable `guides.LegendContent` with read-only `is_auto`,
`is_replace`, `prepend_groups`, `append_groups`, `edits` and `replace_groups`
(`None` unless replacement). Returned groups, edits and edit items keep only
their own callbacks alive independently, while copies, Canvas panel snapshots
and named/span replacements retain and release the owning slot's callback roots.

## Placing a PerPlot legend

Rust `guides::Legend::from_panel(path)` moves one Plot's **whole effective
legend** under `CanvasLegendPolicy::PerPlot` (the default). A destination
may precede its source:

```rust
let page = Canvas::grid(1, 2)?
    .panel(0, 0, Legend::from_panel("profile"))?
    .name_panel(0, 0, "key")?
    .panel(0, 1, profile)?
    .name_panel(0, 1, "profile")?;
```

Editable Rust `Canvas::panel_at` (including `PlacePoint` and `BoxTarget`)
and `Canvas::panel_placement` (`at`, `boxed` or `in_slot`) claim the same
live slot as grid and `LayoutRect` panels and
[Plot floating placements](05_LAYOUT_SYSTEM.md#plot-floating-placement-components-rust).
A Plot pin may move its own PerPlot guide using `PanelPath::root()` or the
whole Shared guide of its directly containing Canvas using `Legend::shared()`.
Claims use mounted paths, so two mounts of one declaration remain independent.
A point uses the natural or requested dimensions and anchor. A box or borrowed
reservation reflows the guide unless `fit` is explicit, in which case its natural viewport is fitted
and clipped. Release the source's automatic position before sizing. Resolve
the target against the accepted layout and projections in placement dependency
order. Use the same prepared guide, source theme and operation's symbol builds
for responsive text planning and font sealing at that assignment. The native
batch retains the destination's paint order, clips, guide hits and
text geometry, including under nonuniform fit. Query the same text by source
or destination. These rules also apply to a level's `Legend::shared()`.
Independent authored keys and groups do not claim an owner.

On a row-faceted Plot, `component_with(placement, target)` puts a live
legend on the selected occupied panel. Use the original facet keys. A
`Members` selection names each destination once even if its path repeats.
Each occurrence retains its full mounted host path and the original floating
declaration index, including when earlier placements skip that host.

`Legend::from_panel(PanelPath::root())` selects the receiving panel's own
effective legend. A local `facet(key)` refers to a sibling in the same Plot
mount, and `facet(key).inset(slot)` to that sibling's actual inset. Other
mounted source paths start in the containing Canvas. These rules also
allow self, sibling and inset sources without a Canvas. A kept empty
intersection is neither a source nor a floating destination.

Selection expands destinations, not copies of a live guide. For example,
`Each` can move every Heatmap or Beeswarm panel's own guide, but two
destinations for an ordinary merged legend or the same Canvas Shared
legend conflict. Check these claims together with Canvas destinations
before scientific callbacks. A moved merged guide keeps the partition and
all occupied children as text and frozen-copy aliases. An incoming guide
does not replace a host's own guide address. Its floating frame, paint,
clipping and hits belong to the destination panel.

Resolve the current mounts on each operation. `"profile"`, `(0, 1)` and
`PanelPath::root().panel(0, 1)` select the same Plot occurrence here.
An actual Marginal Joint, Top or Right path selects its owning Plot's one
legend. Reject missing or covered anchors, non-Plots (including other
routes), the Canvas root and invalid descendants. For a row-faceted Plot,
its anchor and each occupied child are aliases of one merged legend. Move
it as a whole with the partition theme. Heatmap and Beeswarm instead have
separate native legends: require a terminal occupied facet and move only
its own guide, using that child's theme. Empty intersections never supply
a legend. A mounted inset has its own independent guide. Append the original
`inset(slot)` to the parent path (including the occupied facet when present)
and repeat for nested insets. Claiming the child leaves the parent's automatic
position and guide aliases available. Matrix remains standalone.
Claiming one effective legend by two paths fails before scientific preparation and
identifies the source and both destinations by coordinates and any names.
Two placements of identical Plot data are distinct sources.

The Plot keeps its resolved Theme, text layouts, composition, visibility,
edited glyphs, domains and complete numeric presentations. Formatters run
at the original scientific owner. Census the prepared sections there, then
route the same slot before sizing. Include native Heatmap/Beeswarm color,
missing keys and alpha sections. Separate `ScaleRef` channel blocks stay
with their axes and consume no legend ordinals.

An editable Plot pin requires an effective legend; a missing, hidden or
incompatible source is an error. Canvas panels instead retain their declared
space: a valid Plot with no effective legend leaves the destination empty.
Under Canvas Hidden or Shared, a `from_panel` Canvas panel is dormant:
do not resolve its path or claim a contribution. Shared still enforces its
own compatibility and placement rules; only `Legend::shared()` can move it.
Switching back to PerPlot resolves current paths again. Replacing a grid
source (for example grid-panel replacement) rebinds its route if the path still
resolves, and the next operation prepares the replacement's effective guide
once. Replacing or removing a Free source through `replace_free_panel` /
`remove_free_panels` rejects atomically while a route depends on it; removing
the route and Free source together succeeds atomically. Replacing the
destination releases the source to its own placement. Failed operations can be
retried after repairing the grid; previously frozen outputs retain their own
routes.
Inside nested Canvas levels, a single-step path is strictly level-local: names,
cells and canonical Free paths address only that level's direct panels.
A multi-step `PanelPath` drills downward through nested Canvas owners to a
direct descendant Plot, resolving each step in that level's own namespace while
keeping same-name siblings and repeated mounts as distinct source and
destination occurrences. The whole effective PerPlot legend moves once to the
declaring level's destination, using the source Plot's resolved theme and final
edits; the source level releases its local guide slot and keeps the source
scientific contribution, while full source and destination text and picking
paths remain addressable and each formatter runs once without retraining
domains. Missing, covered, non-Plot or invalid descendant steps reject before
callbacks. A descendant Plot under Shared cannot surrender any part: its
`from_panel` route stays dormant and leaves the Shared guide intact. A source
claimed by both an ancestor and a descendant destination fails before callbacks
and reports both destination addresses. Cross-level Shared combination remains
unsupported and explicitly rejected.

Frozen `Output` retains the accepted guide of a row-faceted Plot at the
partition's path (root for a standalone Plot) and at each occupied child
as an alias. A copy is always the entire merged legend, including authored
edits, even when a child contributes only a subset. Heatmap and Beeswarm
instead have individual native guides: address each one with the exact
occupied path. An empty intersection supplies neither kind. Aliases share
a detached descriptor and copying does not rerun formatters or symbol builds.

## Placing the Shared legend

Rust `guides::Legend::shared()` moves the **whole effective Shared guide**
to one grid panel, free panel or floating placement on a direct Plot of its
Canvas level. For example, given two compatible Plots:

```rust
let page = Canvas::grid(2, 2)?
    .legend_policy(CanvasLegendPolicy::Shared)
    .panel(0, 0, first)?
    .panel(1, 0, second)?
    .panel_span(0, 1, 2, 1, Legend::shared())?
    .name_panel(0, 1, "key")?;
```

The source remains `CanvasSharedLegend`. Resolve the same scientific
contributions, composition, final domains and formatter callbacks once,
in source order, before layout. The destination contributes no data or
keys. Source edits affect their actual glyphs; Canvas still supplies the
frame, typography and guide layout. The destination consumes the one
prepared slot after font census, before natural sizing. It replaces the
automatic outside track, including its gap and placement trials. An
independent `LegendGroup` may occupy a different panel on the same page.

Under Shared, two claims fail before scientific preparation, identifying
both anchors and their names if present. Replace either claim and retry.
Replacing the sole destination restores automatic Shared placement. Replacing
a contributing grid Plot recomputes the Shared guide of its Canvas level.
A Canvas panel destination remains empty if there is no effective guide.
Switching to PerPlot or Hidden leaves the panel dormant, without guide size
demand, text or paint. PerPlot uses each Plot's own settings again; Hidden suppresses
the scientific guide. Switching back to Shared resolves the current sources
and destination anew. See [Canvas placement](05_LAYOUT_SYSTEM.md) for
the physical owners and frozen queries.

Inside nested Canvas levels, Shared is local to that Canvas level. Only its
direct participating (non-Hidden) plots contribute; parent/child levels,
same-name sibling levels and repeated mounts of one subtree retain independent
contributions, domains, formatters, automatic outside placement and explicit
`Legend::shared()` destinations. Each level's Shared text belongs to that level
path (or its routed destination), never aliasing root or outside paths.
Cross-level Shared combination remains explicitly rejected; downward multi-step
`Legend::from_panel` routes only move descendant PerPlot legends under the
PerPlot rules above and never detach a Shared guide.

## Independent legend groups

Rust `guides::LegendGroup::entries` accepts a nonempty ordered sequence of
`LegendEntry::new(label, symbol)`. Each label and the optional `.title(text)`
accept `Text`, including rich runs and math.

Rust `LegendSymbol` resolves missing components against the owning Canvas
theme during preparation. `point`, `line` and `fill` take a literal `Color`
(including its exact alpha) or `None` for the first mark accent with the
role's fill or stroke alpha.

- `point(color)` uses the primary point appearance and scatter radius.
  `.shape(PointShape)`, `.radius(u32)` and `.point_outline(PointOutlineTheme)`
  set a native circle, square, diamond, upward triangle or downward triangle,
  positive CSS-pixel radius and independent radius-relative outline.
- `line(color)` uses the series stroke. `.width(f32)` takes positive finite
  CSS pixels; `.pattern(LinePattern)` uses native dashes, units and phase.
- `fill(color)` remains a literal swatch with no outline. `fill(None)` uses
  the bar body, including its outline. `.fill_outline(OutlineTheme)` sets
  an independent solid stroke. Both outline setters accept `StyleOverride`
  for explicit disabling or inheritance.

Reject edits on the wrong kind of part, unsupported path markers and separate
dash gap paints. `LegendSymbol::combine(parts)` overlays a nonempty sequence
at one center. Flatten nested parts back to front without sorting or merging.
Count each primitive once, including repeated and transparent paints. Their
full structural extents reserve space; actual ink and picking follow the
selected native commands, including stroke overhang, holes and clipping.
Scientific keys retain their own role order.

`LegendSymbol::image(asset)` accepts an admitted `ImageAsset` as one literal
part. Its target key box defaults to the theme's native key box
(`KeySize::Native`); it may instead be an explicit positive finite CSS-pixel
width and height (`KeySize::explicit(width, height)`, `.key_size((width,
height))`) or the image's complete intrinsic CSS width and height
(`KeySize::Intrinsic`, rejected with an explicit error when the asset has no
absolute intrinsic dimensions). `.fit(ObjectFit)` and
`.position(ObjectPosition)` reuse the fixed-image CSS semantics, defaulting to
`contain` and centered; the object is sized before positioning and clipped to
the key box. Larger explicit or intrinsic boxes enlarge measured key and
legend allocation before placement, while ordinary native keys keep their
default appearance. Image keys retain the admitted source's inline
vector/raster publication, SVG preserve-text and outline handling, and
transparent structural occupancy rather than flattening to a pre-rasterized
bitmap. Visible image ink returns `GuideHit::Image { section, index, part }`
without fabricating RGBA. An image part cannot be the coefficient target of
`LegendGroup::alpha` or `.component`, which return an explicit error without
changing other parts of a combined key. Full recipes preserve the image's
local path or typed asset binding together with its fit, position and key size.
Style applies those box settings to the receiver's image.

`LegendSymbol::build(callback)` accepts `Fn() -> Result<Element> + Send + Sync + 'static`
and adds one callback-built local key without executing the callback at declaration,
cloning, equality, inspection or recipe capture. The callback returns a standalone
local Element and never receives a backend, mutable scene or Output handle. When
the key is effective, the callback runs once per clone-stable native declaration
identity (`InstanceId`, not a pointer address) in the current operation before
measurement. Only the validated returned local Element is cached operation-locally;
each effective theme prepares its own local DrawOps from that frozen return, so a
shared declaration never reuses another theme's prepared operations. Clones,
repeated key references, layout feedback, preflight retries, picking and later
exports reuse the same return and frozen geometry without invoking the callback
again. Hidden, suppressed or replaced declarations are not invoked. In replacement
content all native `LegendRef` targets are validated before authored entries are
prepared, so an unresolved or ambiguous reference prevents even earlier build
callbacks from executing. Callback errors are returned unchanged and remain
retryable; no internal lock is held while invoking the callback. One outer
composition or Canvas render operation shares only this operation-local
validated callback-result cache across its independent source preparations, so
one declaration runs once even across base and placed sources; each source keeps
its own font sealing, numeric presentation, coordinate and picking context,
reentrant independent operations use a separate cache, and frozen outputs or
picking frames do not retain callback roots.

Returned local geometry may contain paths (including holes and fill rules),
polygons, rectangles, inline points/lines/segments/arcs/curves/ribbons, image
assets and nested groups with local transforms, relative group placement,
offsets, clips, opacity/compositing and local path effects. Host/read-element
environments, data-bound templates or markers, non-local data/panel/figure
coordinate spaces, text/path text, PixelImage, pre-rendered frozen fragments,
nested Element::custom callbacks (recursive callbacks), and responsive
Element::layout component groups at any nested depth are rejected explicitly;
callback keys do not yet implement the responsive component protocol.
The callback key shares the image key box rules: `KeySize::Native`,
positive finite explicit CSS dimensions, or `KeySize::Intrinsic` from an
explicit local viewport or the measured clipped local ink (requiring visible ink
or a viewport); `.fit(ObjectFit)` and `.position(ObjectPosition)` use the
same sizing-before-positioning and clipping semantics without pre-rasterizing.
Framing feeds the actual fit affine through native local-element projection rather
than scaling serialized operands by one scalar. Geometry, clips, negative origins,
holes and inline images transform by that same affine; screen-space stroke width,
caps, joins and dash cycle remain true final CSS-space stroke (a 3:1 Fill keeps a
2px butt stroke rather than tripling it), coordinate gradients, hatches and tiles
carry composed affine matrices, and picking replays the same projected operations.
Uniform local-space strokes scale exactly; a non-uniformly scaled
`StrokeSpace::Local` stroke is rejected explicitly instead of being approximated
or silently rasterized. Explicit or intrinsic larger boxes reserve real key and
legend space before placement; viewport or frame clipping, transparent regions and
vector publication remain exact. Visible callback-built ink returns
`GuideHit::Custom { section, index, part }` with the real flattened part
ordinal and no fabricated RGBA; transparent regions pass through to underlying
keys. Callback parts are invalid alpha coefficient targets (explicit error),
while selecting another component of a combined key preserves the callback part.
Full and Style capture reject callback keys at their symbol part without
executing them. Canvas Layout omits panel content.

In a Rust `PickFrame`, a point, line, outlined fill or part of an overlay
returns `GuideHit::Symbol { section, index, part, color, outline }` with the
original body or line RGBA and optional outline RGBA. A callback key or image
key returns `GuideHit::Custom { section, index, part }` or
`GuideHit::Image { section, index, part }` without fabricating a color. Hits
report the source section, key ordinal and flattened part ordinal (zero-based).
Body and outline are one pick owner. Only visible parts contribute hits, front
to back. The panel is the actual Canvas anchor. A lone outline-free fill
retains the swatch contract below.

In Python, import `LegendGroup`, `LegendEntry` and `LegendSymbol` from
`lichtung_plot.guides`. Pass an ordered sequence of `LegendEntry(label, symbol)`
to `LegendGroup.entries(entries, *, title=None)`. Labels and titles accept
`str` or `Text`; `None` omits the title. The factories mirror the native
rules above. Omit `color` or pass `None` for the theme; pass `Color` for
literal RGBA.

- `LegendSymbol.point(color=None, *, shape=None, radius=None, outline=...)`
  takes a `PointShape` or its built-in name, a positive integer radius and
  a `PointOutlineTheme`.
- `LegendSymbol.line(color=None, *, width=None, pattern=None)` takes a
  positive CSS width and a `LinePattern` or its built-in name.
- `LegendSymbol.fill(color=None, *, outline=...)` takes an `OutlineTheme`.
  Omitting `outline` preserves the factory default: inherit for points
  and themed fills, no stroke for literal fills. Explicit `outline=None`
  disables the stroke.
- `LegendSymbol.combine(parts)` captures a nonempty ordered sequence of
  `LegendSymbol` values. A `"symbol"` hit exposes `section`, `index`,
  `part`, `color` and optional `outline` on `hit.guide`. `"image"` and
  `"custom"` hits also expose `part`, without fabricated color or outline.
- `LegendSymbol.image(asset, *, fit="contain", position="center",
  key_size="native")` takes a `composition.ImageAsset` directly, with no
  intermediate image or implicit path read. `fit` follows `ObjectFit` and
  `position` follows `PositionInput` including their strict validation.
  `key_size` accepts "native", "intrinsic" (requiring complete intrinsic
  CSS dimensions), or a positive finite CSS-pixel (width, height) pair;
  bool, non-finite, string-as-sequence and wrong-shape inputs are rejected.
  A visible "image" hit exposes the real zero-based `section`, `index` and
  `part`, with `color`, `outline`, `value` and other inapplicable fields
  `None`. Image parts remain invalid alpha coefficient targets.
- `LegendSymbol.build(callback, *, fit="contain", position="center",
  key_size="native")` takes a no-argument Python callable returning an `Element`
  and follows the same option validation and native callback-key rules above.
  The callback runs once per declaration identity in the active operation while
  its Python roots are pinned, retains its original exception type and traceback,
  and can be retried after failure. Python symbol, entry, group, legend content,
  Canvas/Plot copies and readback keep the callback alive independently; replacing
  a declaration releases its roots and frozen output/picking frames do not retain
  non-projection callback roots. Python `Placement` and `compose` also accept
  `Legend`, `LegendGroup`, `LegendEntry` and `LegendSymbol` values directly
  (including Canvas reserved-slot placements) while preserving the same callback
  roots, exceptions, retry and collection. A visible custom key reports
  `kind == "custom"`, real `section`, `index` and `part`, with `color`, `outline`
  and other inapplicable fields `None`. Responsive `Element::layout` results,
  nested custom callbacks and host/data-bound elements are rejected explicitly.

Use the [Canvas grid anchor](05_LAYOUT_SYSTEM.md) as the owner.

The group prepares one authored Symbols section. Each entry's identity is its
zero-based declaration ordinal within that section, independent of its display
text and color. Preserve duplicates and original run trees. There are no
source occurrences, domains, aliases or scientific mappings to merge. The
group neither contributes to nor consumes a Shared guide. PerPlot, Shared
and Hidden govern Plot explanations only.

The group uses the Canvas guide typography, text layout defaults and frame.
An omitted title has no font requirement, row, gap or frozen text slot.
An explicit title follows ordinary guide-title rules, including visibility.
Query section zero at the panel path with `TextTarget::guide_title(0)` and
`TextTarget::guide_entry(0, i)`. In a Rust `PickFrame`, visible swatch ink
returns the canonical Canvas anchor from `Hit::panel()` and
`guides::GuideHit::Swatch { section: 0, index: i, color }` from `Hit::guide()`.
In Python, `hit.panel` gives the same anchor and the read-only `hit.guide`
returns a `lichtung_plot.guides.GuideHit` with `kind == "swatch"`, `section`,
`index` and `color` (`Color`). For element hits, `hit.guide` is `None`.
The color is the original RGBA, before compositing. A transparent entry
retains its ordinal but contributes no visible ink. Ordinary clipping and
occlusion apply to the painted polygon, not to the label or allocation.
This explanation has no element, layer slot, source rows or data position
and does not appear in `PickFrame::elements()`.

Rust `Canvas` also accepts an owned or borrowed `LegendEntry` or bare
`LegendSymbol` directly in grid, split, span, named and replacement slots.
Placing a single `LegendEntry` prepares one section with one authored entry,
preserving rich or math text, `TextTarget::guide_entry(0, 0)` and Canvas guide
chrome. Placing a bare `LegendSymbol` prepares a single `Symbol` body without
`LegendFrame`, padding, title, label placeholder, key-label gap, text target or
implicit font census: it resolves missing parts against the Canvas theme,
measures the theme key box unioned with every part's full structural extent
(including strokes, widths, overhangs and transparent parts), aligns from the
upper left of the cell, and retains the exact `GuideHit::Symbol` / lone
outline-free `GuideHit::Swatch` picking contract (`section: 0`, `index: 0`).
Both remain independent of `Shared`, `PerPlot` and `Hidden`. Their recipe
declarations follow the same group and symbol rules as multi-group panels.

Rust `CompositionSource`, `Placement::at/boxed/in_slot` and `compose` also
accept owned or borrowed `Legend::groups`, `LegendGroup` (including colorbars),
`LegendEntry` and bare `LegendSymbol` directly without a wrapper Canvas. They
reuse the same native guide preparation, `GuidePanel` measurement, font census,
key boxes, paint batch/text ownership, freezing and transparent independent base
with no Canvas outer padding or fabricated title. Standalone sources use
Publication, an editable Canvas reserved-slot placement inherits its actual
parent theme, and frozen composition never supplies the base's theme. Box or slot
placement without explicit `fit` relayouts the guide under target constraints;
explicit `fit` lays out the natural guide viewport first and scales it.
`projection_from` rejects guide sources. On a frozen native `Output` base,
Rust final composition copies `Legend::shared()` (root Canvas Shared only) and
`Legend::from_panel(path)` (canonical PerPlot owner paths across nested Canvas
levels, including downward cross-level route sources, repeated mounts, inset
child paths and actual Marginal subregions) as callback-free frozen legends
with normal native guide measurement and fit reflow; original outputs remain
unchanged and callbacks do not rerun. Non-Plot owners, forged or missing
subregions, absent or hidden legends and missing root Shared guides fail
explicitly. Editable Rust and Python Canvas placements move the live guide
instead of copying it, including Python `at`, `box` and reserved `slot`
targets; PerPlot grid-provider replacement rebinds to the still-resolving
provider, while dependent Free-provider replacement/removal rejects atomically,
and Shared routes belong to the Canvas-level Shared legend rather than one
provider. Composition recipes retain authored guides and routing requests;
automatic routes resolve against the actual base at composition. Python final
composition mirrors this copy through `Placement`, `compose`,
`Output.compose` and `Composite.compose`, including chained effective copies
without callback reruns; flat image bases still reject automatic routes.

Python `Canvas.panel` accepts the same `guides.LegendEntry` and bare
`guides.LegendSymbol` values directly in positional, `plot=`, named, spanned,
split and replacement slots. It captures their real native declaration without
synthesizing a `LegendGroup` or empty label text; a bare symbol has no text
target or implicit font census. Image options are rejected, and capture,
callback-root/anchor handling, errors and picking follow the neighboring guide
content.

### Swatch strips

Python `LegendGroup.swatches(palette, *, labels=None, title=None,
orientation="horizontal", cell_size=None)` captures a
`QualitativePalette` or an ordered sequence of `Color`, `OpaqueColor`
or explicit color literals (`#RRGGBB`, `#RRGGBBAA` or namespaced names).
A single string is not a sequence of colors or labels. `labels` accepts
one `str` or `Text` per cell; the optional `title` accepts `str` or
`Text`. Use `"vertical"` for top-to-bottom order. The native strip owns
the captured values; `hit.guide` exposes the original index and RGBA as
for literal keys.

Rust `LegendGroup::swatches(&palette)?` displays the supplied colors of a
`QualitativePalette` (including extendable seeds), or a nonempty slice of
`OpaqueColor` or `Color`. Use `gradient.sample(n)?` for a discrete preview.
This independent Canvas section has no scale, tick format or inferred text.
It uses the same `GuideHit::Swatch` and panel ownership as literal keys.
Keep declaration order, including duplicates and fully transparent cells;
paint adjacent hard-edged tiles at the original RGBA without strokes or a
checkerboard. A transparent cell occupies space but gives no hit.

Read left to right, or top to bottom with `.orientation(Orientation::Vertical)`.
`.labels(labels)?` takes one string or rich `Text` per cell in that order.
Only supplied labels have `TextTarget::guide_entry(0, i)` slots. Place them
below a row or to the right of a column. The guide key width supplies the
default thickness. Lengthen all cells equally to accommodate measured labels.
`.cell_size(side)?` fixes square cells in CSS pixels (positive and finite
after rounding to layout quanta). Honor text fit and visibility in that
space; never wrap the strip or drop colors to fit.

### Independent colorbars

Rust `LegendGroup::colorbar(scale)?` takes a `ContinuousColorScale` with its
own exact domain. For an automatic scale, supply limits first using
`scale.domain(Some(ColorDomain::exact(low, high)?))?`. There is no data source
to train. Binned domains must span the declared boundaries. Resolve an omitted
gradient against the Canvas theme. Explicit under/over colors use the native
end caps. There is no missing-observation row.

Python `lichtung_plot.guides.LegendGroup.colorbar(scale, *, domain=None,
title=None, format=None, orientation="vertical")` captures a
`ContinuousColorScale` without mutating it. `domain` is a `ColorDomain` or
`None`: it supplies the exact domain for an automatic scale. When the scale
has no domain, the supplied domain is applied through the native
`ContinuousColorScale::domain(Some(...))` validation and existing colorbar
construction with captured callbacks kept live, preserving native color
normalization and binned-boundary checks. When the scale already has a domain,
the argument is only checked for exact equality and reused without invoking
normalization callbacks; a conflicting domain raises `DataError` immediately
before colorbar construction. The optional title accepts `str` or `Text`;
orientation is `"vertical"` or
`"horizontal"`. Pass a `NumericFormat` or leave the native default. Each
Canvas anchor retains both normalization and formatting callbacks for its
own placement.

Authored and scientific bars retain the scale's RGBA paint. Evaluate
`alpha_range` at the original normalized sample, including when only part
of the gradient is displayed. A constant repeats its mapped color. One bin
samples 0.5; with `n > 1` bins the zero-based bin `i` samples `i / (n - 1)`.
Boundary positions determine block widths independently of those samples.
Freeze either the gradient stops or the exact discrete blocks before layout.
Keep each discrete block as a separate vector rectangle with its exact
shared edges. Use hard-edge sampling for these tiles: a pixel at an internal
boundary receives one bin's paint, never two partial coverages.
SVG and PNG composite that paint over the actual surface. The bar contributes
its local opacity to picking occlusion without creating an observation hit.

The authored section uses ContinuousColor, with no producer field, fallback
title or shared contribution. Its vertical direction increases upwards;
`.orientation(coordinates::Orientation::Horizontal)` increases to the right.
`.title(text)` follows the same optional-title rules as literal keys.
`.format(format)` applies the [numeric policy](06_NUMERIC_PRESENTATION.md)
to the complete set before font census. The panel path owns
`TextTarget::guide_number(s, i)` and `TextTarget::guide_explanation(s)` for
its zero-based section `s`.
The group remains visible under Hidden and independent of Shared. Literal
entries reject numeric formatting and horizontal layout at construction of
`Legend::groups` or placement of a single `LegendGroup`.

### Independent alpha legends

Rust `LegendGroup::alpha(mapping, symbol)?` explains an explicit
`scales::AlphaMapping` (`Linear`, `Log10`, pre-evaluated `Continuous`,
`Categorical` or `Threshold`) using a native `LegendSymbol`, without training
data or fabricating a scientific Plot source. Reject `AlphaMapping::Undeclared`,
empty declarations, invalid domains, boundaries, keys or coefficients anywhere
in the complete mapping, even when explicit examples only list a subset.
`AlphaMapping::validate_authored()` exposes the same standalone declaration
validation; `AlphaMapping::continuous(domain, samples, f)` collects finite
in-domain samples (which may be empty), unions them with the native domain
representatives and evaluates each distinct coordinate once in ascending order.
Each coefficient is validated immediately and the first error stops evaluation;
the callback is not retained, and the exact original domain and evaluated table
are preserved.

Python `scales.AlphaMapping.linear(domain, range)`, `log10(domain, range)`,
`categorical(entries)`, `threshold(boundaries, alphas)` and
`continuous(domain, evaluated_or_mapper, *, samples=())` construct validated
standalone declarations using the same native validation. The continuous table
form takes ordered evaluated pairs without interpolation and rejects `samples`;
the callable form eagerly invokes the mapper once for each sorted distinct
coordinate in the union of domain representatives and explicit in-domain samples
(duplicates removed; the mapper is not retained and its original exception
propagates). Ordered sequence inputs use the public `Sequence` contract
(excluding strings, bytes, mappings, sets and iterators), validate lengths and
items with checked capacity, reject booleans as numeric values, and preserve
raw category keys such as True, 1 and `"1"` independently.

Python `guides.LegendGroup.alpha(mapping, symbol, *, component=None, title=None,
examples=None, format=None)` maps to the native group constructor. A single-part
symbol defaults to flattened component 0; a multi-part symbol must supply an
explicit nonnegative zero-based `component` (booleans rejected). Numeric
`format` applies only to continuous mappings or thresholds with nonempty
boundaries; captured formatter callbacks survive `Legend.groups`, source
readback, copy, replacement and failure paths, and run only during real
preparation.

A single-part `LegendSymbol` defaults to flattened component `0`. A combined
multi-part symbol requires `.component(zero_based_part)?`, validated against
the flattened symbol length; omitting `.component` on a multi-part symbol is
rejected when validating `Legend::groups` or placing the group on a Canvas.
For each entry, the selected part replaces only its own point fill, line stroke
or polygon fill alpha once with the unquantized binary64 coefficient, preserving
its original RGB, any independent outline and all other overlay parts.

Continuous mappings (`Linear`, `Log10` and `Continuous`) default to the same
original-domain representatives as scientific alpha, or accept `.examples(samples)?`
with a nonempty ordered sequence of finite in-domain original values; `Continuous`
requires every sample to exist in its evaluated table without interpolation or
function re-execution. `Threshold` and `Categorical` retain every declared
interval or category in declaration order, including equal and zero coefficients.
`Categorical` preserves complete `RawKey` identities and resolves labels and
display-collision checks through the owning Canvas `Labels` policy (defaulting
to `Labels::humanized()`).

`.title(text)` follows the optional guide-title contract. `.format(format)`
applies the [numeric policy](06_NUMERIC_PRESENTATION.md) to continuous original
samples or all nonempty threshold boundaries under an independent section-scoped
Canvas owner (with no `PlotKind`, facet, observed data limits or sharing) and
`NumericRole::{Point,Line,Fill}AlphaLabels` matching the selected part, retaining
its measured common explanation at `TextTarget::guide_explanation(s)`.
Categorical mappings and boundary-free (`all values`) thresholds reject numeric
formatting; alpha legend groups reject horizontal orientation.

The prepared section retains its complete original declaration and typed
`AlphaExampleKey` member identities alongside `TextTarget::guide_title(s)`,
`TextTarget::guide_entry(s, i)` and `TextTarget::guide_explanation(s)`. Picking
uses the same `GuideHit::Symbol { section, index, part, color, outline }` and
lone outline-free `GuideHit::Swatch { section, index, color }` contracts as
literal keys; transparent parts keep structural occupancy and ordinals without
emitting hits.

### Multi-group authored legends

Rust `guides::Legend::groups([LegendGroup, ...])?` accepts a nonempty ordered
sequence of `LegendGroup` values (entries, swatch strips, colorbars and alpha
groups), validating each group in declaration order before returning. `Legend`
retains a single representation distinguishing `Legend::shared()`,
`Legend::from_panel(path)` and `Legend::groups(...)`. Read it back without
copying via `Legend::source() -> guides::LegendSource<'_>`, whose
`LegendSource::Panel(&PanelPath)` preserves names and complete paths losslessly
and whose `LegendSource::Groups(&[LegendGroup])` returns the ordered groups.

Placing a single `LegendGroup` in a Canvas panel converts through the same
one-group `Legend` path as `Legend::groups([group])?`, with no auxiliary Plot,
nested Canvas or exported image. Multi-group panels prepare one `PreparedGuide`
with zero-based `LegendSection(s)` addresses in declaration order, stack
sections top to bottom with exact section gaps, and keep each section's own
declared `Orientation` without forcing one orientation across the whole panel.
Each colorbar and numeric alpha section carries its own section-scoped numeric
owner so distinct domains and formatter callbacks never collide across sections
or panels. `TextTarget::guide_*(s, ...)`, `GuideHit::Symbol` and
`GuideHit::Swatch` report each section's real zero-based ordinal; colorbars
still emit no swatch or observation hit. Authored legends remain independent of
`Shared`, `PerPlot` and `Hidden`, neither contributing to nor splitting
scientific guides.

### Guide declarations in recipes

Grid panels and ordinary composition sources use one `guide` field. A guide
declares exactly one of `shared = true`, `from_panel = <PanelPath>`, ordered
`groups`, or a bare `symbol`. Single groups and entries use their native
one-group and one-entry forms. Each independent group declares `entries`,
`swatches`, `colorbar` or `alpha`. References to automatic members require
an automatic baseline and are invalid in independent groups. Full capture
preserves original text trees, scale declarations, formats, examples and
the ordered point, line, fill and image parts of each symbol. Omitted
overrides remain inherited; `outline = false` disables an outline explicitly.

Canvas Style matches routes by kind and authored content by group, entry
and part role in order. It transfers local appearance, explicit visual
scales and compatible formats while retaining receiver routing paths,
labels, units, examples and image inputs. Incompatible roles fail the
application. Layout retains the fillable grid footprint without guide
content or its bindings.

### Native legend content

Rust `guides::LegendContent` augments or replaces an owning Plot or Canvas
Shared legend within the same native `PreparedGuide` preparation, font census,
measurement, layout, drawing, routing and picking pipeline:

- `LegendContent::default()` restores pure automatic generation.
- `LegendContent::prepend(group)?`, `LegendContent::append(group)?` and
  `LegendContent::extend(prepend, append)?` declare ordered authored
  `LegendGroup` sections (entries, swatches, colorbars and alpha groups) before
  and/or after the automatic baseline. Empty sequences on both sides normalize
  to `Default`.
- `LegendContent::edit(edits)?` declares ordered incremental
  `LegendEdit` operations over the unedited automatic baseline;
  `LegendContent::extend_with_edits(prepend, append, edits)?` places the same
  edits in one plan with incremental authored prepend/append groups. All
  incremental fields coexist and normalize to `Default` when empty.
- `LegendContent::replace(groups)?` requires a nonempty ordered sequence of
  authored `LegendGroup` sections and native `LegendRef` groups or members
  (accepted through `Into<LegendGroup>`) and is mutually exclusive with all
  incremental additions and edits.
- `is_auto()`, `is_replace()`, `prepend_groups()`, `append_groups()`,
  `edits()` and `replace_groups()` read the exact declared plan without
  copying; native replacements remain visible through `LegendGroup::native_ref`
  and `LegendEntry::native_ref`, and `LegendEdit`/`LegendAnchor`/`LegendEditItem`
  expose their actual inserted, removed, moved, updated or replaced
  declarations. Calling `legend_content(...)` again replaces the owner's
  previous plan.

Rust `guides::LegendEdit` factories are `insert(LegendAnchor::before/after(ref),
items)`, `remove(ref)`, `move_to(ref, anchor)`, `update(ref).label(...)` /
`.symbol(...)`, and `replace(ref, item)`. `LegendAnchor` names an original
baseline gap: adjacent `after(a)` and `before(b)` are the same gap, and
multiple insertions or moves at one gap retain declaration order in a single
batched pass, never hash iteration or per-edit vector shifting. Group anchors
accept `LegendGroup` items; discrete entry anchors accept `LegendEntry` items.
Every edit, anchor and inserted/replaced native reference resolves against the
same unedited baseline before any selected formatter runs; no edit observes
another edit's mutation. A moved target may also receive independent label or
symbol updates, and separate updates writing different fields are compatible.
Duplicate writes of one field, remove/replace combined with target edits,
deleted/replaced groups combined with child entry edits or anchors, and anchors
that refer to moved, removed or replaced objects are explicit conflicts.
Unmodified automatic sections and entries continue to materialize their actual
current data categories and mappings; colorbars have no discrete ticks.

Rust `guides::LegendRef` addresses semantic targets in the final owner's actual
automatic baseline before suppression. `LegendRef::group(LegendGroupKind::*)`
uses the finite kinds `Entries`, `Swatches`, `Colorbar` and `Alpha`.
`.field(key)` or ordered `.fields(keys)?` restrict raw source fields and are
mutually exclusive; `.channel(ScaleChannel)` restricts the actual aesthetic
channel (with `ScaleChannel::Color` matching a unique color-family channel);
`.target(scales::AlphaTarget)` and `.unit(scales::AlphaUnitKind)` restrict an
automatic `Alpha` group to its native paint target (`Point`/`Line`/`Fill`) and
scientific unit granularity (`Observation`/`Series`/`Aggregate`/`Bin`/`Single`)
reusing the `scales` enums directly; and `.domain(min, max)?` restricts a
native `Colorbar` to its exact final semantic domain (finite `min <= max`,
including native constant single-value domains on Heatmap/Beeswarm) or a
continuous `Alpha` group (`Linear`/`Log10`/`Continuous`) to its exact declared
domain (finite `min < max`); and `.owner(panel)` (`impl Into<PanelPath>`)
restricts a group or member to an actual scientific contributing panel using the
current operation's canonical paths, current-scope names, grid cells, free
panels and addressable facets (standalone unfaceted root, `PerPlot` self,
`Shared` participating panels and observed `FacetCell` panels — never display
titles, ordinals, Canvas root, Hidden plots or routed legend destination panels).
Zero is canonicalized (`-0.0 == 0.0`) and domain matching uses exact binary64
equality with no tolerance. When a direct child splits rows, supply the anchor followed by its original
facet key, e.g. `PanelPath::from("stations").facet("S")`. Neither a bare
partition anchor nor an empty intersection identifies a contributor.
Under `Shared`, `owner` filters the final merged
unedited baseline rather than rebuilding a child's local subset: selecting a
merged group via `owner(A)` keeps the complete merged group, selecting an entry
or categorical/threshold alpha member requires that `owner` to have contributed
that member, and referencing the same shared member through different
contributing owners resolves to one identity so conflicting edits (such as dual
removal) error. Combining `owner` with `channel` or other source limiters
requires one actual contribution from that owner to satisfy all qualifiers
together (never piecing together `owner` from one source and `channel` from
another); discrete/combined sources, merged colorbars and alpha sections retain
real contributor provenance without polluting merge equality. Limiters are never
inferred from display titles, display ticks, data samples, threshold
boundaries, category keys or output alpha bytes; omitting a limiter leaves that
dimension unconstrained, and an absent dimension never matches an explicit
limiter. Panel-side `ScaleRef` channel blocks (such as `Scatter::point_color`
with `ColorChannel::Numeric`) remain outside `PreparedGuide` and are never
matched by `LegendRef::group(LegendGroupKind::Colorbar)`. Read-only
`field_key`, `fields_keys`, `channel_value`, `target_value`, `unit_value`,
`domain_bounds`, `owner_path`, `entry_value`, `entry_pairs`,
`alpha_sample_value` and `alpha_interval_bounds` mirror the declaration. `.entry(raw)` selects a
categorical member by original key; `.entry_pair(pairs)?` selects a paired
member by its exact ordered raw field/value pairs; `.alpha_sample(raw)` selects
an alpha sample or categorical member; and `.alpha_interval(lower, upper)`
selects a threshold interval by original boundaries (open ends use `None` or
the corresponding infinity). Continuous colorbars and swatch strips are whole
groups; their ticks/cells are never selectable members. `LegendGroup::entries`
accepts authored `LegendEntry` and entry `LegendRef` values through
`Into<LegendEntry>`.

References are valid in `LegendContent::replace` and in `LegendEdit` targets,
anchors and inserted/replaced items. Authored incremental
`prepend`/`append`/`extend` groups themselves still reject native references
without a baseline, as do independent `Legend::groups` and Canvas panel
legends; Shared child Plot replacement and child local edits remain rejected.
Static validation checks reference and edit structure without looking up
targets, so Hidden and dormant owners do not resolve references or run
formatters/font census. It recursively rejects non-finite or `Unavailable` raw
keys in `field`, ordered `fields`, `owner` facet/matrix steps, `entry`,
`entry_pair` and `alpha_sample`, rejects empty `owner` panel names, requires
`entry_pair` to contain exactly two ordered field/key pairs, requires `target`
and `unit` to use `LegendGroupKind::Alpha`, requires `domain` to use finite
ordered endpoints on `Colorbar` (`min <= max`) or `Alpha` (`min < max`) without
`alpha_interval`, and validates these rules before any lookup. Active
replacement and edits resolve every reference against one baseline: for
standalone/PerPlot that Plot's automatic guide, and under Shared the merged
Canvas automatic guide (never a child's local filtered guide). Every target,
anchor, ambiguity and conflict is validated before any selected alpha or
continuous colorbar formatter or `LegendSymbol::build` callback runs; missing
or ambiguous references report the owning legend and requested raw kind,
fields, channel, target, unit, domain, owner or member, listing candidate
fields, channels, targets, units, domains and contributing owners for
disambiguation.

Python `guides.LegendRef.group(kind, *, field=None, fields=None, channel=None, target=None, unit=None, domain=None, owner=None)`
exposes the same four lowercase `kind` literals (`"entries"`, `"swatches"`,
`"colorbar"`, `"alpha"`), mutually exclusive raw `field` or ordered `fields`,
the existing `scales.ScaleChannel`, alpha `target` (`"point"`, `"line"`,
`"fill"`) and `unit` (`"observation"`, `"series"`, `"aggregate"`, `"bin"`,
`"single"`) literals, and a finite ordered `(min, max)` 2-tuple `domain`
(honoring Python's numeric protocol and original exceptions while rejecting
non-tuples, wrong arity and bare `bool`/`numpy.bool_`, delegated to native
`LegendRef::domain` and structural validation). `.entry(value)`,
`.entry_pair(pairs)`, `.alpha_sample(raw)` and `.alpha_interval(lo, hi)` select
members with the same structural validation and native errors. Raw keys use the
existing Python `RawKey` protocol, preserving Boolean/integer/string/tuple
identities and ordered field/key pairs. Read-only `kind`, `field_key`,
`fields_keys`, `channel_value`, `target_value`, `unit_value`, `domain_bounds`,
`entry_value`, `entry_pairs`, `alpha_sample_value`, `owner_path` and
`alpha_interval_bounds` mirror the native declaration (with
`target_value`/`unit_value` returning the native lowercase `as_str`
spellings and `domain_bounds` returning canonical `(float, float)` or
`None`). Python
`Plot`/`Canvas.legend_content(replace=...)` accepts `LegendRef` mixed with
`LegendGroup`, and `LegendGroup.entries(...)` accepts `LegendEntry` mixed with
entry `LegendRef`; readback returns actual `LegendRef` or `LegendGroup` values.
Python `guides.LegendAnchor.before(reference)` / `.after(reference)` (with
read-only `reference`, `is_before` and `is_after`) and
`guides.LegendEdit.insert(anchor, items)`, `.remove(target)`,
`.move_to(target, anchor)`, `.update(target, *, label=None, symbol=None)` and
`.replace(target, item)` bind the same native incremental edit declarations and
structural validation. `insert` requires an ordered indexable sequence of
`LegendGroup`, `LegendEntry` or `LegendRef` values (preserving sequence protocol
errors verbatim); `replace` accepts one such item; `update` preserves structured
`Text` labels and callback-backed `LegendSymbol` values. Read-only `kind`
(`"insert"`, `"remove"`, `"move_to"`, `"update"`, `"replace"`), `target`,
`anchor`, `items`, `item`, `label` and `symbol` mirror the native declaration
with real `LegendRef`, `LegendGroup`, `LegendEntry`, `LegendAnchor`, `Text` and
`LegendSymbol` values. `Plot`/`Canvas.legend_content(edit=...)` accepts one
`LegendEdit` or an ordered indexable sequence, coexists with `prepend=`/`append=`,
remains mutually exclusive with `replace=`, preserves reentrancy atomicity and
GC collection, and exposes ordered declarations through
`get_legend_content().edits` where every extracted edit and item retains only
its own callback roots. Independent groups, panel placement, `Legend.groups`
and incremental `prepend`/`append` continue to reject native references without
an automatic baseline. `owner` accepts the same panel selector as
`Legend.from_panel`: a name, `(row, column)` pair or native `PanelPath`
(preserving canonical free-panel and facet paths; `None` adds no limiter),
using the existing integer protocol while rejecting Boolean values, wrong
tuples and non-integer grids; `owner_path` reads it back, for example
`LegendRef.group("entries", field="group", owner="left")`.

Reusing a native group preserves its complete prepared section, title, glyph
paints, sources, projection mask, numeric format scope and hit semantics;
reusing a member preserves its prepared label, glyph/key, sources, projection
and final section/entry order. Duplicate references and equal display names are
retained, never deduplicated or rematched by display text. Selected members are
placed in authored entry groups or as replacement entries with final-owner hit
addresses; each selected alpha or continuous colorbar section materializes its
numeric presentation once with its retained original `NumericBinding` and owner
(local scope for a local owner, shared scope for a shared pending baseline),
duplicates reuse that single materialization, and unselected or unreferenced
automatic alpha/colorbar formatting remains suppressed by replacement and by
incremental removal/replacement. Incremental edits retain untouched automatic
entries, owners, binding scopes, duplicate/same-name items and existing
projection identities; only selected retained or newly inserted native content
materializes its formatter once after validation. Reference resolution never
retrains scales, marks, domains or Shared compatibility rules. Native Rust
exposes raw field, ordered fields, actual channel, alpha `target` and `unit`,
continuous `domain`, raw entry keys/pairs, alpha sample/category/interval
identity and contributing-panel `owner`; Python additionally exposes
`target`/`unit`/`domain`/`owner`; categorical domains and recipe capture
remain separate.

When no automatic mappings exist, active `LegendContent` still produces a real
native legend in the owner's guide track or routed `Legend::from_panel` /
`Legend::shared()` slot. Authored groups are never deduplicated against each
other or against automatic sections, never train data domains, and never alter
scientific marks, scale domains, or `Shared` compatibility checks.

- **Standalone Plot and Canvas `PerPlot`**: The Plot's `LegendContent` extends
  or replaces only its own native legend (including native Heatmap/Beeswarm
  right tracks and generic faceted Plot guides), resolving omitted symbol
  parts and categorical labels against the Plot's resolved Theme and Labels.
  `LegendContent::replace` suppresses unreferenced local automatic explanation
  formatting without altering mark domain training; a referenced automatic
  group retains its original local numeric scope.
- **Canvas `Shared`**: Participating (non-Hidden) child Plots may contribute
  explicit whole-legend `prepend`/`append` groups only; a participating child
  Plot with `LegendContent::replace` or local anchor `LegendContent::edit` is
  rejected even when anchored at a local end or when the Canvas also edits.
  Canvas edits resolve only against the merged automatic baseline, never a
  child's local filtered order. Without Canvas replacement, final section order
  is: Canvas prepend, participating Plot prepend in canonical Canvas panel order
  (row-major grid slots, then free panels in declaration order), merged automatic
  baseline edited by Canvas `LegendContent::edit` (with group insertions at the
  specified original gaps), participating Plot append in the same canonical
  Canvas panel order, and Canvas append. Plot-contributed authored symbols and
  categorical alpha labels resolve against their own Plot's resolved Theme and
  Labels, while guide chrome, layout and typography belong to Canvas. Canvas
  `LegendContent::replace` suppresses unreferenced child additions and
  automatic explanations (including automatic colorbar/alpha formatters) while
  still enforcing `Shared` scientific compatibility and installing merged
  domains on marks; selected native groups reuse the merged automatic baseline
  and materialize selected numeric explanations at the shared scope. PerPlot
  restores each Plot's local edits and never applies dormant Canvas edits to
  children.
- **Free-panel ownership**: Free-panel Plots and standalone authored legend
  panels prepare and report authored guide sections at their real free-panel
  owner (`PanelStep::Free`), never at a grid cell synthesized from declaration
  order. Free panels retain declaration order after row-major grid slots in
  Canvas `Shared` participant order; Canvas `Shared` authored content retains
  the shared legend owner rather than a destination cell.
- **Dormancy and suppression**: Canvas `legend_content` stays stored but
  dormant under `PerPlot` and `Hidden`, never propagating to children and
  reactivating when switched back to `Shared`. Hidden Plots, `CanvasLegendPolicy::Hidden`,
  dormant Canvas content, and child additions masked by Canvas `replace` are
  validated structurally without running authored formatters or font census.
- **Preparation and recipes**: Every active authored group and edited section
  is prepared at its final owner and zero-based section index with checked
  running counts (including preceding sections) before formatter invocation,
  honoring operation cancellation and emitting `TextTarget::guide_*`,
  explanations, and routed `GuideHit::*` consistently with independent
  authored legends. Edit resolution and ordered-gap planning are skipped on the
  unreferenced automatic/extend-only paths; when edits are present, references
  resolve once, original gaps batch into one ordered assembly pass with exact
  checked reservations and no full entry scan per edit.
  Full recipes retain the owner's complete declarative plan, including
  dormant requests. Style matches existing visual roles without replacing
  the receiver's structural operations. Canvas Layout omits the plan.
  See `09_DATA_ADAPTERS.md`, “Legend content plans”.

### Colorbar picking in Canvas panels

Rust `Canvas::render_for_picking()` binds guide owners to the selected paint
commands of an independent colorbar, `Legend::from_panel` or `Legend::shared()`.
`Hit::panel()` identifies the destination's canonical panel anchor (grid cell
or free panel), even when text queries also accept a source path. `Hit::guide()`
reports:

- `GuideHit::ColorbarTick { section, index, value }` for visible numeric
  glyph ink. Read the original binary64 member of the complete source set,
  before display scaling, rounding or a formatter callback. A constant has
  one member. Hiding labels never renumbers the rest.
- `GuideHit::ColorbarBin { section, index, lower, upper, closed, color }`
  for a binned tile. Endpoints are consecutive original boundaries, and
  `data::IntervalClosed` includes both outer limits in their adjacent bins.
  Right-closed bins include the first lower limit; left-closed bins include
  the last upper limit. Reversing a gradient or alpha ramp changes paint,
  not the interval sequence. Report the actual pre-composite RGBA.

Both indices are zero-based within the prepared guide and section respectively.
A routed source supplies its own prepared scale and ticks; a Shared route
uses the merged set. Picking never re-runs a formatter or inverts a pixel.
Interval closure describes the scientific scale. At a shared screen edge
use the same polygon coverage as other ink. Clipping, transparent holes,
occlusion and radius queries follow frozen paint order. No guide owner is
assigned to a gradient interior, end cap, missing key, title or explanation.
These hits have no element, layer, data position or observation rows.
Ordinary rendering builds no pick index. Unrouted Plot and automatic Shared
colorbars participate only in occlusion.

Python `hit.guide` returns the same read-only `GuideHit` as for swatches.
`kind` and `index` identify every guide hit, and `section` is the zero-based
`int` section for legend hits (`None` for independent `"axis_tick"` hits; see
[independent axis picking](05_LAYOUT_SYSTEM.md#axis-panel-layout)). A
`"colorbar_tick"` exposes the unformatted `value` as a Python `float`. A
`"colorbar_bin"` exposes `lower`, `upper`, `closed` (using `IntervalKey.closed`
spellings) and `color`. Both bins and `"swatch"` hits retain the original RGBA
`Color`. A `"symbol"` hit preserves `part`, `color` and optional `outline`; an
`"image"` or `"custom"` hit preserves the real `section`, `index` and `part` and
has no fabricated paint, so `color` and `outline` are `None`. Fields that do not apply
to the current kind—including `axis`, `is_minor`, `numeric_operand` and
`category_key` on legend hits—return `None`.

## Typed Identities And Provenance

Raw field/category identities retain the complete original RawKey independently
of a projected renderer token and display alias. Authored literal-layer labels
retain their original bytes. Section identity owns title compatibility; entry
identity owns deduplication. Symbols retain typed category(field,value), observed
pair(group-field/value,hue-field/value), Bar sign, Dumbbell endpoint, Regression
observation/fit or supplemental-layer-label identity. Never encode a pair/domain
by joining strings. Alpha member identity is the original sample coordinate,
original category, or original half-open interval with optional endpoints.
Declaration ordinal only orders members; neither mapped opacity nor displayed
label identifies one.

Section identities distinguish Combined(primary title), GroupStyle(field),
Joint(field), HueColor(field), Literal(domain), SupplementalSeries,
ContinuousColor(field) and Alpha(field,semantics,target,unit). Primary titles are
Field, ordered Pair, Series or BarSign. Literal domains remain BarSign,
DumbbellEndpoints and RegressionReference. Distinct domain types cannot alias
because their current title happens to be series.

Each scientific symbol entry retains resolved label, complete key and all actual
source occurrence records: producer, structural contributor address, actual
layer slot, source ordinal, mapping, projection and selected neutral RGB.
Scientific observed-pair domains may remain for marks, but no parallel flat semantic guide is retained. Authoritative
prepared None is absence, not permission to probe a body or reconstruct late keys.

The closed key grammar has at most one fill handle, one line and one point,
painted in that order. It does not draw error bars/raw clouds/references/mini-plots
merely because marks have those components. Retain complete point shape/radius/
paint/outline, line width/pattern/paint and fill/outline with structural absence.
All actual painted extents come from this same materializer in measure and draw.

Source bindings distinguish mapped raw RGB from role RGB and exact-element RGB,
and mapped Interaction group shape/pattern from constant role geometry. Each
paint independently retains Role/ExactElement/Data alpha binding. Explanation
masks record Constant/Explained/Neutralized responsibilities for RGB, style and
alpha. Equal channel values do not infer a binding. Exact projected-key equality
includes masks and all geometry/paints; provenance is retained for source/cache
validation but not a hidden family discriminator for otherwise compatible keys.

All cardinalities/ordinals are checked integers, never floating estimates or
saturating counters. Entry/key-component counts differ from scientific mark
counts and actual retained source occurrences. Projection/deduplication does not
fabricate group-by-hue products or erase occurrence identity. Real lengths,
capacity conversions and fallible storage apply; counts are not resource prices.

## Symbol Production And Composition

Combined retains one primary **symbol** section with complete observed keys,
same-field collapse and compatible primary title; continuous/alpha sections may
follow. Separate explains actual independent mappings in class order:
GroupStyle,Joint,HueColor,Literal,SupplementalSeries. Within each class use first
contribution/source-domain order, not field sort, title sort or hash order.

| Family / actual contribution | Complete symbol key | Separate behavior |
| --- | --- | --- |
| Scatter with observed finite hue | Primary point/scatter radius/actual outline | HueColor |
| Line with hue, plus labeled PointLayers | Series line, optional visible markers, configured complete band iff every retained group point has bounds | HueColor, same-field Joint, or unsupported different group/hue |
| Trajectory row hue | Mandatory hue point only; neutral connector absent from key | HueColor, no fabricated group channel |
| Neutral LinePath row hue with visible markers | Hue point only | HueColor; hidden markers contribute no primary key |
| Hue LinePath | Path line plus visible point, no band | HueColor/Joint or unsupported independent pair |
| Density hue | Density line+area, independent outline | HueColor/Joint or unsupported independent pair |
| Bar/HorizontalBar positioned series | Actual bar fill/outline, no uncertainty/point | HueColor; HorizontalBar sign mode uses observed literal signs |
| StackedBar/StackedHorizontalBar | Actual series bar fill/outline | HueColor |
| Boxplot series | Summary line+box fill, no raw/flier point | HueColor |
| Violin series | Violin body only, no optional raw/inner-summary component | HueColor |
| Raincloud sampled/supplied hue | Mandatory-strip point+violin fill, actual outline policy | HueColor |
| Interaction hue or explicitly configured styles | Visible point+connector with actual group shape/pattern; interval is not extra key line | Independent mapped style+hue -> GroupStyle+HueColor; group-only/same-field -> Joint; unsupported pair rejects |
| Dumbbell endpoint metadata | Two exact endpoint points, left/right order, no connector | Literal endpoints |
| Regression explicit Visible only | Observation point then fit line+configured band | Literal observation/fit |
| Marginal hue | Central point+marginal density fill/outline | HueColor/Joint or unsupported pair |
| Matrix hue | Off-diagonal point+diagonal density fill/outline | Same semantics under native Plot-local owner |

Histogram,Qq,PointInterval,Coefficient,Forest,Waterfall have no category/reference
RGB key merely from their marks; Heatmap/Beeswarm instead have continuous color.
Declared alpha is independent of those symbol contribution conditions and can
explain every exact family through its admitted actual components.

Ordinary discrete point keys inherit their mark role's fill alpha, including
mandatory strips and supplemental point layers. Native categorical `point_color`
swatches follow the same rule. Authored Color alpha and fixed alpha take precedence;
data-bound target alpha is neutralized to 1 in the symbol/context key and retains
its actual ordered, numeric and zero-value members in the alpha sections.

Only an **explicitly configured** InteractionStyle table is a mapped group-style
channel, even when configured styles repeat default Circle/Solid. A Theme common
shape/pattern or plain graphical group is not one. Group-only unstyled Interaction,
Line,Density,Marginal,Matrix create no group keys. Interaction connector key
presence follows configured trace grammar, not local segment count; a sparse
one-cell trace does not remove a configured connector explanation or invent a
mark segment. A zero-width scientific Line band with complete bounds still
retains its configured band component. A singleton with complete bounds
also keeps this component, so its symbol agrees with the same series in
other facets. Only runs of two or more observations can paint a band or
expand the range for it. Optional Boxplot/Violin observations never
create point keys; Raincloud uses mandatory-strip appearance once, not primary
point or one symbol per row.

### Whole-Series Keys

Scatter and ordinary Line accept `series_key(LayerKey)`. The default `Auto`
uses automatic explanations only. `Label(Text)` adds one whole-series entry,
including when no mapping exists. `Hidden` removes that entry. Replacing
the request with `Auto` restores the default. None of these operations
renames or suppresses a mapped key, point annotation or independent
`PointLayer::legend_label`. A hidden or absent primary contributes no
whole-series symbol. Plot and Canvas guide visibility still govern the
complete explanation.

The source owns one key request. Attaching a scientific plot without
`Overlay::key` inherits it; an explicit directive replaces it for the new
instance. In particular explicit `Auto` clears a supplied name. The existing
attachment policy still applies: `Hidden` suppresses the attached primary's
automatic keys and `Label` substitutes one symbol for its automatic discrete
symbols. Independent point layers keep their own entries. Empty splits and
non-target facets do not contribute. Use the registered source appearance,
including inherited accent rotation, and bind alpha on the source before
merging it into the host.

The symbol uses the primary Scatter point or Line stroke with visible
markers and a configured complete band. Keep fixed paint, geometry and
outline requests within the native symbol grammar. For variable channels
use source legend-label RGB for mapped color, role geometry for mapped size
or width, and the usual context alpha rules. Never choose a representative
row or create a category, scale or palette slot for the name.

Use literal-series text, the existing layer-label source-tree identity and
full displayed Text and symbol compatibility. Combined places layer keys
after mapped keys; Separate uses SupplementalSeries. Facets and Shared
union actual contributions before font admission and freeze the resulting
entries in the same guide as automatic explanations. Full recipes retain
the effective key at its declaring owner, including the difference between
an inherited source request and an explicit attachment policy. See
[Full Text Declarations](09_DATA_ADAPTERS.md#full-text-declarations).

### Truthful Factorization

GroupStyle projection changes only hue-mapped RGB to the source Plot's complete
legend-label role RGB, ignoring text alpha, and neutralizes `HueAuxiliary`
style slots back to `Circle`/`Solid`/unhatched so hue-owned auxiliary cues
never leak into the group legend. Preserve `InteractionGroup` styles,
role/exact alpha,
fixed paint, presence, outline and geometry. Data-bound context alpha is
independently set to 1 first. A mapped outline receives neutral RGB with its
own alpha; a fixed outline does not change even if it equals mapped RGB. Do not
use Mark neutral roles, axis/annotation foreground or Canvas text RGB as this
authority.

HueColor keeps RGB, `HueAuxiliary` styles bound to the hue key, and constant
geometry. Only mapped InteractionGroup slots neutralize shape/pattern to
Circle/Solid. Theme/fixed shapes, radius, widths, independent outlines and
role/exact alpha remain actual. `InteractionGroup` always retains ownership of
its style slots over `HueAuxiliary`. Measure the exact projected glyph, whose
ink can differ from its source shape.

All occurrences of one raw group/hue must project to the same corresponding
key/label/mask; mismatch rejects before fonts. Unsupported independent pairs reject
even with one pair or equal RGB/style. No representative-pair fallback or
perceptual-injectivity requirement. Same raw field names collapse only after
aligned-value equality; distinct fields stay distinct despite equal labels.
RowHue is point color, not unsupported pair or group-colored connector.

Combined retains sparse observed associations. Separate shows marginal mappings
and does not assert all combinations occurred: three observed pairs can become
two group plus two hue keys, not necessarily a smaller guide. Neither changes
marks/statistics/domains/topology.

## Titles, Labels And Parent Union

Resolve inferred field/value text through effective Labels separately from raw
identity. Combined ordered pair title joins with ` × `, label with `, `; same-field
collapses. Distinct fields always show both, even equal display values. Separate
field title uses its resolved name. Literal titles are Change for sign and series
for endpoints/Regression/supplemental-only. Signs are Nondecreasing/Decreasing
only when observed; endpoint labels and Regression literals retain their owners.

Within a section, the same entry identity merges only with exact label/full-key
equality. Distinct original identities retain separate entries even if their
display labels match. Distinct section identities likewise retain separate
groups if their displayed titles match. An explicit distinct-ellipsis text
policy still controls rejection or reduction of ambiguous rendered text.
Explicit empty titles and entry labels retain their empty-line metrics and normal spacing, with no painted glyphs; entry key/identity
remain present. All guide display text uses the shared Unicode control and
mandatory-break validator, preserving aliases verbatim. Strict text fit remains.
Labels aliases are global raw-string mappings, not field-scoped entries.

Section titles retain shared Text values, including complete optional style and
layout presence. Color titles cover numeric, categorical and multi-component
point_color, Heatmap and Beeswarm. Authored Text replaces the automatic title for
every consuming color heading; components share that complete request. Resolve
exact appearance over the consuming Plot/Canvas guide-title role before the census
and measurement. Headings default to Center over the section. A wider heading
aligns the narrower entries under it according to the same alignment.

Omitted color titles derive text from the meaningful resolved source name through
Labels, preserving authored spelling unless an alias applies, appending ` (unit)`
when a unit is present; without a meaningful source a unit alone is used.
Adapter-generated defaults such as a Heatmap grid's `Value` are
suppressed unless an authored Labels alias changes their display; authored names,
aliases, component labels and units are retained. An unset color_label remains
automatic. An explicit empty hidden-layout Text suppresses the heading and releases
its row; an explicit empty non-hidden Text retains empty-line metrics. Rust
`color_label("...")` keeps ordinary Text replacement, and explicit omission uses
`Text::new("").layout(TextLayout::default().visibility(TextVisibility::hidden()))`.
A later source replacement on an explicitly omitted title drops only its
hidden visibility instruction. A nonempty hidden title retains its layout on
content replacement. The complete resolved Text participates in Shared
compatibility and overlays, and
recipes retain authored declarations while re-deriving automatic titles from
rebound sources.

Supplemental identity is exact supplied layer label, never append index or hue
value. Source Categorical context resolves its label through Labels; LiteralSeries
context preserves supplied bytes. Determine context before contribution filtering,
independently of final Canvas title/composition/first pair. Equal layer identity
with incompatible complete Text request or point style rejects. The source-only
identity stays separate from exact display appearance and layout presence.
Categorical display resolution changes only Text source, preserving instructions;
LiteralSeries stays verbatim. Combined appends layers after primary
keys under primary title, or Series if no primary exists. Separate appends a
SupplementalSeries section. Layers do not add hues to coordinated color domains;
unlabeled layers have no key. Their exact override still consumes accent position.

Parent color-domain coordination uses actual raw color fields and ordered
original category keys, not explanation presence or hue attachment spelling.
Independent source captures of a portable key share its palette slot. Each
contributor consumes the same ordered domain through its own local renderer
tokens; absent categories retain their positions without becoming local guide
contributions. Interaction without hue can color by group;
positioned series keep their own raw color field. Hidden-entry visible marks
still coordinate palette indices but cannot leak absent keys/font requirements
through another panel's global color list. Filter actual member contributions,
then order by coordinated domain. Facets prepare parent category domains before
slicing and order by parent ordinal; native color guides retain actual scoped
owners/domains for census. Canvas traverses declared row-major grid slots, then
free panels in declaration order, then source order. Literal order is signs
nondecreasing/decreasing, endpoints left/right,
Regression observation/fit, layers append, then first-contribution stable union.

Combined Shared requires one compatible typed primary title+resolved title.
Supplemental-only panels do not choose it: attach their retained typed layers
after all primary contributors are known. A row-partitioned child contributes
at its anchor in original parent order. Its prepend and append groups enter
once per mount. Its occupied members retain separate source addresses;
install the common color domain on each before selecting the final entries
or formatting shared values. Empty intersections contribute nothing.
Separate unions typed sections with
exact title and repeated-entry label/full projected key equality. Cross-family
compatible keys can merge; equal RGB alone is insufficient. Group neutral RGB
still comes from each Plot and must agree, while chrome/text comes from Canvas.

## Continuous Color And Alpha Sections

Continuous contributors retain raw field, scale kind, complete resolved Text
title, full role-resolved semantic gradient, diverging center, missing block,
exact/automatic domain provenance and effective numeric policy. Shared requires
exact compatibility of all except automatic envelopes: union finite automatic
lo/hi; if any exact domain exists, all exact domains agree and contain every
automatic contributor envelope. A common colorbar also requires the same
effective physical representation, even when the title omits units.
Its contributors join the existing Full mapping and numeric domain constraints
before any guide or mark paint is prepared. Domain-only receivers get the
common scientific interval in their own units and keep their own mapping.
Only native scientific colorbar sources form this relationship.

Explicit `scale_group` edges train scalar color ranges before guide edges
combine their envelopes. Pool active finite observations in a common unit
across the connected group, counting each resolved member once and retaining
duplicate observations within each member. An unconfigured member can use
the group's quantile rule. Conflicting probabilities or fixed endpoints on
the same side are errors. A complete exact domain takes precedence over
automatic bounds. A shared guide alone leaves local quantile training intact
and checks exact coverage against those trained domains.
Same-role built-in point or area defaults resolve
identically; mixed built-in point/area contributors resolve both marks and the
shared guide to the point-contrast mapping. Differing explicit mappings remain
incompatible. Generate one final label set and install final-domain mapping
before contrast/fonts. Never merge already formatted child labels or projected
local stops, choose first contributor's gradient/format, or treat this
preparation as feedback.
Title compatibility includes exact appearance and layout request presence; equal
source strings or coincident geometry do not permit merging different requests.
The continuous descriptor and containing section share one retained title value.

A local placement-suppression flag does not mean retained source/presentation is
absent. Heatmap/Beeswarm source descriptors reflect actual retained numeric
presentation, returning optional descriptor when genuinely absent; Shared retains
its prepared source when suppressing local placement. Descriptor transport never
creates a second native track. Missing preparation is an invariant error, not
a body-probe/fallback request.

Alpha sections follow all Symbols, then ContinuousColor, then Point/Line/Fill
classes. Within class use first source contribution. Identity is raw source,
declared semantics, target and actual unit. Title is
`{resolved source} ({unit} {target} alpha)` with unit
observation/series/aggregate/bin/single. Original sample coordinates, category
keys and exact threshold boundaries preserve member identities, including
equal/zero coefficients and signed zero.
Ordinals preserve declaration order. Complete recipes come from the property
contract, not inference from observed alphas.

Retain every active actual role glyph/unit member. Canonical role order is
Primary,Outlier,RawOverlay,MandatoryStrip,LeftEndpoint,RightEndpoint,Line,Summary,
Median,Fill,Highlight. This selects actual geometry for one-key examples, never
a representative row alpha. Complete projected glyph set still controls Shared
compatibility and cache identity. Explained-target RGB uses source legend-label
RGB without its alpha, mapped group shape/pattern becomes Circle/Solid, fixed
geometry/independent outlines remain actual. Existing context keys neutralize
every data-bound target alpha to 1, including Undeclared inputs; role/exact alpha
without data binding, including Fixed coefficients, remains unchanged.

Continuous alpha retains every stored numeric example if an actual component
consumes the mapping, even when output coefficients coincide. Categorical/Threshold
retains only consumed declaration members in declaration order, including0.
Shared requires equal **complete declaration** including unused custom coordinates/
category order/table/threshold bounds, compatible titles and projected glyphs,
and equal complete numeric policies, then unions actual members. Equal
coefficients, examples or extents are insufficient. Each configured numeric
section formats the original representatives or all threshold boundaries after
the union. Any shared unit/factor explanation occupies a measured, frozen text
slot in the same section. Hidden guides do not consume the formatter.
Reject conflicting presentations of the same declared member before fonts.
Undeclared/Hidden skips only explanatory work; complete prepared scientific three-target inputs, role glyphs
and unit membership remain in child/height/feedback identity.

## One Measured Frame And Bounded Flow

Geometry uses exact rational local lengths and canonical i64 quanta. Hard sums
round upward once, positions/preferences nearest-even, ink outward. Each
physical edge has its own exact padding. Vertical edges independently add
glyph_edge_padding; outside placement reserves its own Insets around the frame.
Inside placement resolves the local data rectangle before measurement and uses
the same content rectangle for authored and automatic anchors. Frame
stroke/radius ink remains independent. No per-section comfort duplication.
Frame absence removes chrome, not content/padding/structural key occupancy.
Shared label-relative metrics use the maximum actual selected entry/number size.
Individual text plans use their own complete styles and leading. Inherited labels
and continuous numbers resolve their size from the consuming guide's Theme role.

Assigned inner width W subtracts complete hard horizontal insets; optional inner
height H subtracts one outer vertical reserve. Negative/unusable space misses.
All sections stack vertically in both orientations and get full W. Each
authored section keeps its declared orientation; attached and routed scientific
sections inherit the guide placement's orientation. Finite vertical capacity
partitions height across vertical sections while keeping fixed-height
horizontal sections intact. Exact section gap before section s is the selected
section_gap under legend_label metrics; title_gap remains the title-to-body
relationship under legend_title metrics. A channel column includes section_gap
between adjacent blocks in both its initial column estimate and actual measured
fit, including categorical and multi-component blocks. The first block in each
column starts without this gap. Component axes belonging to a single key stay
together. The default section heading centers over its own measured content;
explicit alignment remains authoritative. Categorical channel headings and
each component name use the consuming guide's Title layout. Align each
component name with its own ramp or the two-dimensional key. Hidden headings
reserve no title row; retain the entry or numeric labels and their font
requirements. An automatic zero-alpha sample
retains its mapped paint and receives an unfilled frame inside its key slot.
The frame carries no data address. Authored symbols keep their original parts.

All continuous along-scale and
explanatory gaps use the row relationship, including horizontal colorbars.
The column relationship only separates discrete columns. Titles measure at W,
retaining empty-line metrics and their gap.
No per-section position/variant/search.

Key measurement visits the same complete frozen-call grammar as drawing. Fill
handle half-height is 0.32 label-em; common handle width is guide-local key_width
and discrete line handles span twice key_width (2em built-in) while points, fills,
swatches and native image/build boxes keep key_width.
Actual stroke caps/outline/point shape/radius add their full ink. Key center aligns
the first text line's visual center using its unified font metrics (common line
ascent/descent, not per-word glyph ink), keeping label baselines consistent across
a row and across horizontal or vertical layouts; multi-line labels anchor the key
to first-line center and keep the full block in ascent/descent occupancy. Label/key
ascent/descent can have different maxima. Empty label keeps key height. P[i] is
complete preferred key+gap+label width, M[i] hard unbroken requirement. The hard
key slot includes actual overhang, not nominal handle alone. Continuous numeric
labels center their first line's visual center on each tick; horizontal colorbar
labels retain a common top-aligned first-line row below the bar.

### Normal And Compact Widths

Horizontal normal entry E[i]=min(P[i],W); compact min(P[i],C2). Vertical section
normal column C=min(max P[i],W); compact min(max P[i],C2), where
`C2=floor((W-column_gap)/2)` in quanta. Nonpositive capacity or width<M misses.
Measure each label at assigned entry/column width minus exact key+gap. Do not
shrink allocated width because measured ink is narrower. Compact is one global
variant; identical allocations reuse the result, changed widths remeasure labels.

Horizontal flow greedily appends entries in order while width+gap fits, then a
new row. Row height is max(ascent)+max(descent), not max(individual height).
Stack actual sections/title bands/gaps and test full H; no arbitrary partition.
Vertical automatic height uses one column per section and derives total height,
without inventing a finite height to force more columns.

### Finite Vertical Capacity

After measuring title and entries at fixed trial widths, form exact requirements:

```text
T[s] = occupied_title_height + selected_exact_title_gap[s]
hard[s] = ceil(T[s]+max(entry_heights))
preferred[s] = ceil(T[s]+sum(entry_heights)+(entry_count-1)*exact_row_gap)
A = H-ceil((section_count-1)*exact_section_gap)
```

Counts subtract only for nonempty sections. Preferred here is hard one-column
occupancy, not a cosmetic estimate. If A<sum(hard), miss. At A>=sum(preferred),
assign preferred and leave slack. Otherwise use the existing one proportional
hard-to-preferred shrink, exact integer remainders/ties by section ordinal.
Subtract each actual title and greedily pack whole entries top-to-bottom into
equal-width columns at its capacity, then check total column widths/gaps<=W.
No split entry/repeated continuation title, redistribution of unused sibling
capacity, allocation retry, permutations or width scan. Stack actual occupied
heights, not assigned capacities. Another theoretical distribution may fit while
this deterministic policy misses.

Each capacity>=ceil(T+max entry height), so one entry always fits below its title;
greedy flow consumes next or fails width/geometry, never loops. Actual heights
plus complete section gaps fit H, with final outward ink checked separately.
For independent integer example hard[2,2,2],preferred[5,5,5],A10 gives[3,3,4].
Baseline entries(18,2),(5,15) need33, not20. These mathematical relationships do
not freeze a scene's automatic dimensions.

### Continuous Bodies Under The Same Envelope

Attached guides run horizontally at Top/Bottom and vertically at Left/Right.
Independent colorbars use their declared direction. The section owns its
optional title; the color body measures gradient, labels and an optional
missing row without another frame.
Prepare final lo/interior-center/hi, one constant or every bin boundary with
their normalized positions. Automatic continuous bars admit decimal-lattice
candidates before font selection; filter by actual length and shaped clearance,
retaining the mandatory anchors. Keep source indices for text and picking.
Explicit numeric formats, control points and custom normalization callbacks
retain a single stable semantic set. Compact channel keys keep the domain
anchors by default. A combined key projects the ticks for each scale separately;
circular lookup tables omit tick marks outside the circle. An explicit count uses the axis exact data-space locator; explicit
positions are ordered, in-domain and follow the scale's physical reference;
binned overrides can select boundaries. Keep the complete domain for formatting.
Freeze the selected positions and labels for replay. Binned labels and blocks use the same finite domain
projection, including subnormal and opposite-extreme spans. For control points
and boundary-centered two-slope scales, crop the gradient to the normalized
interval actually reached by the domain. Project interior ticks and observed
stops relative to that same interval. A guide extending beyond the control
point support or collapsing distinct coordinates must fail rather than invent
a continuous color range. Projected outward label extents and required
adjacent gaps determine hard gradient length, combined with
Theme minimum. Endpoint overhang is included outside gradient span, never clipped.

For finite assignment derive maximum from available width/height after measured
title/gaps/missing row/endpoint overhang. If below hard R, miss; normal length
max(R,min(preferred,maximum)), compact R. Natural unbounded measurement uses
max(R,preferred). For a local heatmap with one vertical colorbar, measure the
non-ramp content separately. Apply the requested fraction to the remaining
matrix height and center the ramp on that matrix, respecting R. Absence of a
fraction retains compact sizing. Use independent gradient thickness. Draw the
optional short strokes at each selected projection; reserve the outward part
before the label gap. Missing row uses exact missing-fill/
outline, measured label and key gap, with one row separation; no fixed family
cap, detached swatch or origin clamp. Freeze fractions/stops/labels/row placements
and recheck actual adjacent ink clearance at final length.

Natural guide width is max(section title and complete entry preferences)+one
chrome reserve. Initial automatic Right contributes one-column preferred height
and width+outside gap once. Subsequent edge/compact choices use the initially
chosen root width. Placement tries and provisional stopping use layout's8/2 owner
budgets per round; sections add none. A successful trial contains complete body/
axes/annotations too. The whole selected guide is one inside collision obstacle.

## Preparation, Dependencies And Frozen Output

Resolve owner/Theme/policies/scientific inputs; coordinate raw color fields even
for Hidden-entry marks; prepare complete producer styles/bindings; project/merge/
order typed sections and validate final labels/titles; census final visible strings
under owning guide typography in section preorder; resolve fonts; derive intrinsics/
assigned measurements and freeze. No inferred raw-group/layer string census runs
beside authoritative descriptor traversal. Exact source styles serve marks/keys;
compatibility preparation requires no panel probe or font measurement.

Stable LegendSection ordinals descend from the original local/facet/CanvasShared/
native Matrix guide slot or independent CanvasCell, with title/entry/key/label
descendants. Flow columns, section capacities and routed references are inline
payload, not new semantic owners/calls/addresses. Native facet color census
visits actual scoped guides.
No edge-dependent reparenting or global entry index replaces source identity.

Scoped inputs distinguish effective composition, Local/Hidden/SharedSuppressed,
authoritatively prepared contribution, actual local slot and explicit ordered
consumed ancestor dependencies. A parent measuring Shared consumes descriptor+
allocation/orientation/compact/relevant feedback; a suppressed child can consume
allocation-only residual geometry without another Plot's neutral key RGB.
Enumerate actual uses at call sites, not by scanning every root sibling.

Complete descriptor equality retains ordered sections/boundaries/raw identities,
titles/labels/full keys/masks/source provenance, continuous recipe/domain/format,
alpha declaration/actual members and source neutral RGB. Child/height keys also
retain full Theme/used fonts, constraints/origin, scope, parent domains/insets/
visibility and relevant feedback. Equal text/extent/palette/hash/pointer is not
sufficient. Immutable pointer sharing is only an equality shortcut. Relevant
ancestor owners outside a subtree must be stable for reuse; unrelated siblings
are not dependencies. Complete alpha scientific identity remains independent of
explanatory descriptor consumption.

Content-height consequences replace previous height including contraction, not
cumulative owned ink or root-width reselection. Feedback observes selected
sections, actual flow/capacities/text/glyph consequences, not outer extent alone;
replay preserves guide-trial events under the same nonresetting owner budget.
Retained records/strings/glyphs/keys use checked lengths/fallible first-party
storage. Guide preparation and trial evaluation observe cancellation within
the same operation as the scientific body. The owner-local guide-trial limit
governs its own finite search.

Freeze all section translations/boxes, text lines/glyphs, key operands, continuous
gradient/missing rows, optional frame, chosen edge/anchor and complete collision
bounds into LegendDrawPlan. Backends and later Output conversions consume it;
they do not consult Plot/Theme/provenance, factor mappings, regenerate labels,
read sources, discover fonts or rebuild layout. Preserve-text uses retained line
structure; outlined SVG/PNG use retained glyph geometry from the same operation.

## Placed Guide Text

For [placed text metrics](05_LAYOUT_SYSTEM.md#placed-text-metrics), use the
consumed `LegendSection` ordinal and its own `LegendEntry` ordinal. For
scientific guides, automatic sections are ordered after composition and shared
union: Combined or GroupStyle, Joint, HueColor, Literal, SupplementalSeries,
ContinuousColor, then Point/Line/Fill alpha, stable within each class, skipping
absent sections. When active `LegendContent` applies, indices follow the final
prepared sequence (Canvas prepend, participating Plot prepend in canonical Canvas
panel order, the merged automatic baseline after Canvas incremental edits,
participating Plot append in canonical Canvas panel order, Canvas append;
edited standalone sequences keep prepend, edited baseline and append; or the
declared `replace` sequence). Authored `Legend::groups` and single
`LegendGroup` panels index sections zero-based in declaration order. Entries
follow the final edited or prepared domain order and stable contribution order
above, including hidden labels and moved/inserted entries.
Whole-series and added-layer keys are actual entries, not layer indices:
a merged key occupies one slot; a suppressed contribution occupies none.

Continuous numbers use final set order, not screen order. Alpha examples
are symbol entries even with numeric labels. Their common explanation and
the continuous color explanation use Number typography but have dedicated
targets. A continuous missing key uses Entry typography and a separate
missing block. An absent guide, section or block has no target. Visibility
suppression of an existing slot returns hidden metrics; explicit empty
prose and fully clipped text retain their selected lines.

## Aesthetic Channel And Multi-Component Guides

Active numeric channel scales (`SizeScale`, `WidthScale`, `ColorChannel::Numeric`)
and multi-component scales (`ColorChannel::Components`) render measured guides
(`crates/lichtung-plot/src/orchestrator/coordinates_extras.rs`) honoring the same
resolved domains, normalizations, and formatters as their marks. Two-component
`table` and `combine` scales render a 2D square or circular key (clipped strictly
to the disk for `TableShape::Circle`) whose horizontal (`component(0)`) and
vertical (`component(1)`) axis labels independently honor
`NumericTarget::color_label_for(scale_ref.component(i))`. Combinations of three
or more scales render per-component ramps plus the explicit combination formula
(`srgb_add` or `srgb_sub`). Each ramp uses the same projected gradient
stops or exact bin widths as its scalar scale. Two-scale combinations sample
the domain's reachable normalized span on each axis.

Panel-side channel blocks have their own actual `ScaleRef` addresses. Use
`LayerSlot::Primary` or the true `Added(i)` slot and concrete `PointSize`,
`LineWidth`, `PointColor` or overlay `FillColor`. An ordinary native color
section remains a legend section. Channel blocks consume no legend ordinals.
For `ScaleShare::Full`, only the first emitting slot owns a deduplicated block;
distinct titles, mappings, domains or formats may retain separate blocks.
Cross-level Canvas `scale_group` declarations resolve through the actual
descendant `ScaleRef` addresses, so final domains, categorical orders and
`Full` guide identities reach each leaf while unrelated sibling Canvas mounts
retain independent identities.

Index categorical entries in resolved raw-key order, numeric labels in the
formatter's representative order and components in original scale order,
all zero-based. Omitted literal labels leave gaps. The two-component key
places the vertical title first but it still belongs to component 1. Keep
common explanations separate per scale or component. Freeze the final
placement after column wrapping and clamping, with the actual panel owner.

### Mapped Point-Size Legend Samples

On `Scatter` and `Strip` plots (core, `ndarray`, `polars`, and Python),
`show_point_size_legend(visible)` toggles visibility of the mapped point-size
guide (with `get_show_point_size_legend()` readback), while
`point_size_legend(values, title)` selects explicit representative values to
display without altering scale training, data-point radii, or other guides.
Rust accepts slices, `&Vec<f64>`, arrays, or any `IntoIterator<Item: Borrow<f64>>`
and an optional title (`&str`, `String`, `Text`, or `None`); Python accepts
`point_size_legend(values=..., title=...)` where `values=None` restores automatic
selection. `clear_point_size_legend_values()` restores automatic selection
while preserving visibility and title, and `get_point_size_legend_values()`
reads back the explicit sample list.

Explicit sample lists require an active mapped `point_size` scale, at least one
value, and all finite values; failures leave the plot unchanged. Omitting the
title (`None`) preserves any existing `point_size_label`. When no explicit
title is configured, the guide resolves a named column through `Labels` and
appends any declared unit; an anonymous unitless column omits the title. Sample
values capture the active physical reference unit at declaration time so
`scale_target_unit` changes or recipe source replacements (for example `cm` to
`m`) convert each sample once rather than reinterpreting it in the new unit.
Samples are evaluated through the same effective `SizeScale` and numeric
formatter: zero-radius samples omit circle ink while keeping their label, and
out-of-domain samples clamp through `SizeScale::map` without expanding the
trained domain. Under `ScaleShare::Full`, distinct explicit sample lists remain
separate guides rather than merging. Full recipes retain the boolean
`point_size_legend` visibility field alongside optional
`point_size_legend_values`, `point_size_legend_unit`, and
`point_size_legend_equivalency` fields; style and layout recipes keep their
existing responsibilities.

Setting a fixed point radius via Rust `Plot::point_radius(radius)` (also on
`ndarray` and `polars` adapters) or Python `point_size(radius=...)` uses the
same `PointSizeDeclaration::Fixed` channel with non-negative finite CSS px
radii (zero hides point ink; read back via `get_point_radius()`). Switching
from a mapped `point_size` channel to a fixed radius retires the mapped data
binding, primary `PointSize` scale target and shared-domain entry, explicit
legend samples, and `point_size_label`, releasing any Python input roots owned
only by the replaced mapping and producing no size legend.
