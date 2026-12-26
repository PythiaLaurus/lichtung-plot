# Architecture

## Purpose And Boundary

`lichtung-plot` is a standalone, strongly typed scientific renderer for owned
immutable display values. It owns construction, validation, display statistics,
visual annotations, layout, fonts, errors, scene creation and artifact publication.
It must not depend on, import or dispatch into another `lichtung-*` crate.

Callers convert their containers and analysis results into native values. They own
inferential decisions and supply explicit display annotations. The renderer must
not select hypothesis tests, invoke application analysis or provision assets. It
has no network access, font downloads, application runtime, report registration,
Python/R integration, dynamic plugins, browser automation or PDF conversion.

```text
caller data / analysis results
          |
          v
owned semantic values -> Plot / Canvas
          |
          v
validation -> scientific preparation -> initial fonts -> layout / text admission
          |
          v
accepted plan -> final font seal -> capture -> Null validation -> canonical scene
          |
          +-> outlined SVG
          +-> preserve-text SVG
          +-> PNG
          |
          v
        Output -> further publications of the same scene
```

## Specification Structure

These specifications define one current system. Each concern has one owner;
cross-references connect requirements rather than creating competing contracts.
They live at the workspace root, not in separate member-local specification trees.

| Specification | Responsibility |
| --- | --- |
| [Rendering contract](02_RENDERING_CONTRACT.md) | Scientific inputs, validation, lifecycle, errors and publication |
| [Theme system](03_THEME_SYSTEM.md) | Complete appearance values, construction, scales and local metric references |
| [Visual property ownership](04_VISUAL_PROPERTY_OWNERSHIP.md) | Policy/style boundaries, precedence, actual paint consumers and data-alpha units |
| [Layout system](05_LAYOUT_SYSTEM.md) | Constraints, canonical geometry, text/fonts, allocation, feedback and frozen plans |
| [Scientific measurements](10_SCIENTIFIC_UNITS.md) | Physical units, conversion, measurement references and target selection |
| [Numeric presentation](06_NUMERIC_PRESENTATION.md) | Formats, tick generation, complete semantic sets and dependencies |
| [Certified power conversion](07_LOG10_DISPLAY.md) | Mathematical Forest operand, interval proof, representability and independent oracle |
| [Guide system](08_GUIDE_SYSTEM.md) | Typed explanations, composition, compatibility, measurement and parent ownership |
| [Data adapters and recipes](09_DATA_ADAPTERS.md) | Foreign input conversion, original selections, local readers, portable declarations and shared commands |

Formal requirements refer to source owners by stable file/module names, not line
numbers, implementation-stage identifiers, execution logs or historical counts.

## Workspace Boundary

The root Cargo.toml is a virtual workspace with an explicit resolver and one shared
lockfile. The renderer is the crates/lichtung-plot member and the default member;
its source, tests, fixtures, examples and package documentation remain together.
Root recipes explicitly validate the workspace. Dependency versions, appropriate
package metadata and lints are inherited from the root manifest without changing
the renderer's public API or private implementation boundaries.

Adapters and bindings consume the core's deliberate public API; the core never
depends on them or another lichtung-* crate. A core-only consumer must not compile
adapter, binding or CLI dependencies. The four distributable Rust members are the
core, ndarray adapter, Polars adapter and `lichtung-plot-cli`. The CLI library uses
the core's public Recipe, font, composition and publication entry points; its
binary and the ordinary Python console entry point call the same library.
The library also owns the explicitly invoked
[`LocalLatex` formula producer](05_LAYOUT_SYSTEM.md#local-latex-producer).
Only its `math` call runs the author's local tools. The core, adapters,
recipe loading and execution, and frozen replay consume static graphics;
they never invoke this producer. No tool, font or package provisioning
belongs to the integration.
The six local data readers belong to the core's private Recipe evaluator.
No separate reader package or runtime provider is required for local files.
The nonpublished docs/book-helper member assembles user guides
and gallery artifacts by executing public examples; it is not a renderer
dependency or another rendering implementation.

## Public And Private Boundaries

`crates/lichtung-plot/src/lib.rs` defines the common root values: Plot,
Canvas, Theme, Text, Color, NumericFormat, Output, the native numeric/category/
boolean inputs and Error/Result. Domain-specific values have one canonical
public path in `plots`, `composition`, `coordinates`, `data`, `elements`, `formatting`,
`guides`, `kind`, `layout`, `output`, `recipe`, `scales`, `stats`, `style`,
`text` or `theme`. Python exposes its exact owner classes in `plots`, keeps
their construction functions at the package root, and publishes the actual
configuration and callback view types in their corresponding functional modules.
Native family, role, operand, axis-scale and color-scale identities admit future
variants; external Rust matches handle unrecognized cases.
Backend, scene, layout implementation, resolved-theme, prepared-source and font
operation types stay private. Implementation modules use `foo.rs` with `foo/`
siblings. There is one API and representation for each project-owned concern;
replacement migrates callers and removes the old implementation without aliases,
version selectors, fallback chains or deprecations.

Public configuration edits use `property(value)`. A reader paired with an edit on
the same type uses `get_property()`; read-only or write-only properties retain
their bare names. Theme's read-only components and Output's published dimensions
therefore retain their names. This convention preserves consuming ownership,
borrowed/copy results, const capability, fallibility and validation timing.

Semantic constructors return `Plot<K>` with an exact zero-sized family marker.
Sealed capabilities expose only supported configuration. There is no unselected
plot state. `Plot::erase` is the public transition to `Plot<kind::Any>`; erasure
retains common configuration, `kind()`, `preflight()` and output, but provides no
family-specific setters. `Canvas::panel` accepts an exact Plot and erases it at
its heterogeneous storage boundary. Canvas Clone shares immutable placements;
edits separate them without live external child aliases. Plot Clone shares native
values/Theme but may copy text, ticks and layer vectors; no general constant-cost
configuration-copy claim is made.

There are 43 scientific families, the general 2D `Drawing` family, and
the layout-only `Table` family. Matrix owns a native variable grid. Table,
Matrix and Marginal are Canvas-admissible but not generic-facetable. The other families
retain their sealed capabilities and data-dependent restrictions. A Canvas
anchor can own a Plot's native row partition. Its observed producers join
the enclosing operation's registry and retain the same declaration and
source rows (see `05_LAYOUT_SYSTEM`).
`crates/lichtung-plot/src/kind.rs` owns the closed capability sets; no erased
fallback expands them. `Plot::into_drawing` (Python `as_drawing()`) retains the
primary scientific layer while enabling direct authored layers and editing.
An erased Rust plot can recover an exact marker with
`try_into_family::<K>()` only when both its actual `PlotKind` and its member
editing contract match the requested `kind::ExactFamily`. This moves
the same description, including bindings and element identities, without
preparing the plot or running callbacks. Enabling Drawing edits on a scientific
plot does not change that check.

`Plot::geometry(Geometry2D)` returns `Result<Plot<kind::Drawing>>`.
Python `geometry(shapes)` returns `Drawing`. Both declare X and Y and
install one `Layer::geometry` at `LayerSlot::Added(0)` with no primary.
The same input can be attached to an existing plot. The declaration,
member overrides, panel filtering, picking and frozen ink use the authored
layer lifecycle. A geometry declaration produces no statistical result.

`points(x,y)`, `segments(x0,y0,x1,y1)` and `rects(x0,x1,y0,y1)` own
equal-length axis columns in that order. Rectangle edges are positions,
distinct from the displacements of `Element::rect`. Components keep their
field identities, original slots, missingness and units. Each coordinate
uses its declared data axis or local frame. The layer binds the columns
once; readback exposes one `Geometry` role with a `Geometry2D` payload.
The original domain has one entry per row, path or face, including hidden
records. Explicit row IDs are independent of slot order. Template and
recipe rebinding use the same axis and alignment validation as construction.

`paths` preserves ordered command streams, including moves, directed arcs,
close commands and individual fill rules. Each stream starts a new traversal.
`polygons` preserves face order, exterior rings, holes and per-face metadata.
Each face uses the collection fill rule separately. A single `MultiPolygon`
declaration remains one compound region. A direct path or compound polygon
retains its `Path2D` or `MultiPolygon` payload. No tessellation, ring repair
or connection across records changes the supplied data. `Geometry2D::to_path2d`
is fallible: column geometry and a batch without exactly one path cannot
supply a single path. Clips store the validated path with its fill rule.

A supplied layer admits at most 1,000,000 records. Independent paths or
faces admit 8,000,000 commands or vertices in total, counting holes.
Preparation checks cancellation during traversal. Full recipes store
column bindings or inline commands and rings, preserve the authored slot
and reject a replacement that fails the same contract. The `geometry`
template task emits an ordinary `drawing` recipe.

A `Plot<kind::Table>` owns its cells independently of scientific layers.
It has no primary layer, axis pair or `IntoDrawing` capability. Hand-authored
body addresses are zero-based positions; row and column headers have separate
addresses. Each snapshot keeps a typed scalar and its source apart from
display text, padding and span. Value replacement captures a new source.
Holes and covered positions cannot be edited as existing cells; inserting a
span cannot displace another anchor, including a missing or empty-string cell.

Column input keeps ordered, independently shared columns and their original
field captures (see `09_DATA_ADAPTERS.md`). Each explicit body edit stores
its destination selectors on the edited cell itself. At edit time, prefer
an actual `SourceRows` ID and the original bound column key independently;
otherwise keep the slot on that axis. A header is never a key. Read these
selectors via `Cell::edit()`. `apply_cell_edits` resolves the selectors on a
new table, requiring distinct, existing anchors. It retains the new table's
observation under a presentation-only edit. An explicit replacement, even
one equal in value to the previous observation, brings its own captured
source. A failed reattachment publishes no partially edited table.

A Matrix with regional rules has marker `kind::MappedMatrix` and keeps
`PlotKind::Matrix`. Its fallible member-edit contract also covers `corner`:
restoring occupied cells may generate children. Only the native `kind::Matrix`
has infallible member edits and implements `kind::IntoDrawing`.

A Marginal with a mounted drawing has marker `kind::MappedMarginal` and
keeps `PlotKind::Marginal`. It supports erasure and Canvas placement but
cannot become a native-only `kind::Marginal` or an infallibly editable
`Drawing`. Only `kind::IntoDrawing` families admit that conversion.
Its `source_rows`, `group` and `hue` return `Result<Self>`: a new
binding synchronously regenerates every mounted strip and propagates a
factory error at that edit. Top and Right may be mounted in either order.
Replacing one drawing retains the other drawing and its occurrence identity.
A clone retains its own declarations and child snapshots.

## Ownership And Preparation

- Native numeric/category/boolean values own immutable semantic input.
  `data::PanelInputs` binds declared columns for immutable `PanelData`
  projections. Plot construction and role edits resolve one aligned diagnostic
  provenance map, with explicit `Plot::source_rows` taking precedence. Original
  column slots, observation slots, diagnostic IDs and raw semantic identities
  remain distinct (see `02_RENDERING_CONTRACT.md`).
- Closed inputs own required channels and sample-versus-supplied-geometry choices.
  A later setter cannot replace a constructor-required group or color source.
- A Plot owns its complete scientific configuration, labels, annotations and
  independent optional explicit and construction-default Themes. An explicit
  local theme wins over the parent's effective theme; without a parent, the
  local default wins over Publication. A derived row facet can override its
  parent's theme. It has no construction default of its own. An independent
  Plot mounted inside a Faceted root retains both authored slots.
- Construction defaults are captured in the new native owner from a synchronous
  Rust scope or Python ContextVar. Existing owner copies and source restoration
  preserve the slots; operation preparation never selects appearance from TLS
  or Python context.
- Canvas owns declared row-major topology, Plot/Axis/TextPanel/fixed-content owners,
  named vacant and reserved slots, root appearance,
  root prose, headers, shared ranges and Shared-guide policy/chrome. Embedded Plot
  standalone sizing does not control cell allocation.
  crates/lichtung-plot/src/canvas/placement.rs stores one payload/validated-footprint
  record per anchor and derives slot occupancy without copying payloads. Prepared theme/domain/text
  arrays retain anchor slot identities. Declared track edges are independent of
  assigned owner rectangles and supply header/row-title geometry.
  panel_span places one rectangular content owner across rows/columns and internal
  gaps. All panel sources use the same full-footprint occupancy path.
  Covered nonanchors are occupied but never become independent producers or range
  group aliases; all inventories/capture visit each anchor once.
- Plot/Canvas prose, x/y titles and TextPanel title/body use the common owned `Text`
  declaration. `text` exposes its run tree, typography requests and local metrics.
  A source string alone does not identify the declaration. A local TextTheme and
  TextLayout resolve over the owning roles before font preparation. Optional prose
  slots retain alignment instructions before content exists; plain replacement
  retains instructions and a present layout replaces the whole request. Complete
  content/instruction equality participates in root-frame, child and height reuse.
  Prepared axes retain Text, including for shared facet titles; each title's selected
  appearance owns its intrinsic measurement and font-relative axis clearances.
- PlotTextAnnotation retains the same Text value over the owning Plot's complete
  panel-text role. Its corner places the block independently of line alignment;
  selected local size also owns its annotation padding metric. Mounted notes are
  reusable authored text declarations with stored typed positions
  (`Element::get_at()`), no observation rows, and one frozen measurement shared
  by panel-annotation/element targets and extracted ink. Annotation ordinals
  follow declaration order, independent of added slots or moved paint order.
- Scientific reference lines and bands are authored guide declarations in
  Added single-element layers retaining their original `GuideSpec` geometry,
  optional paints, range policy and `FacetCell` address. Readback and re-adding keep
  that declaration; the receiver's axes and theme supply projection and omitted
  paint without creating observations or source rows. Bands paint before lines
  after primary marks; `move_elements` changes actual layer paint order while
  preserving slots, identities and annotation ordinals.
- Each operation owns prepared sources, immutable font bytes, exact dependencies,
  caches and bounded root coordination. Clones of operation context share identity;
  a new operation has a new identity and fresh installed-font discovery.
- One resolved complete appearance, final scales and semantic domains feed text
  census, intrinsics, constrained measurement, collision planning and capture.
  Backends receive concrete frozen operands, not public configuration to resolve.
- `Drawing`, `Layer`, `Element`, `Path2D`, `Polygon`, `MultiPolygon`,
  `Geometry2D`, and `PixelData` provide one unified 2D declaration model shared
  by standalone drawings, overlays (`Plot::overlay`, `add_with`), `Canvas::panel`,
  and `Output::compose`. Authored elements support mixed `Transform2D` frames,
  directed multi-turn arcs, curved connections, compound `Paint` fills, W3C
  blend modes, isolated group compositing opacity, pass-major `PathEffect`
  stacks, and operation-memoized `Element::custom` callbacks.
- The scientific object model exposes declared `ElementRole` structures via
  birth-identified `ElementRef` handles, member selections (`ElementSelection`),
  closed-environment `read_element` snapshots, 53-field `ElementProperties`,
  atomic batch edits (`edit_elements`, `replace_element`, `move_elements`,
  `remove_elements`), and same-frame hit testing (`render_for_picking` /
  `PickFrame`). Querying or reading declarations never triggers layout or
  user callbacks. Declaration identity includes the attachment domain.
  Only a scientific attachment carries a `LayerSlot`. `ElementRef` and
  `DrawnElement` expose `Option<LayerSlot>` just like `ElementInfo`, picks and
  hits. A layout declaration and its descendants have no slot. Scientific
  result and numeric-format owners still identify a concrete scientific slot.
- A [referenced path label](05_LAYOUT_SYSTEM.md#path-labels) depends on
  the carrier leaf's birth identity. Validate attachment and replacement
  before commit. Check the surviving declarations against all identities
  retired by a structural edit, including descendants. Removing the label
  and carrier together is legal; replacing the carrier with identical
  content while the dependency survives is not. Reordering siblings and
  editing properties preserve identity. Walk real Group children for both
  endpoints, including in detached subtree snapshots, Canvas installations,
  whole-Plot transfers and early scientific preparation. A marker prototype
  is not a declaration with one placement. Each nested label, native path,
  segment, arc, curve or polyline keeps its immediate parent and owning layer.
  Resolve the ancestor chain anew from the live declaration, never from
  a saved child index.
  On whole-Plot overlay remap the group and leaf births but obtain the
  installation slot from the owning layer. For an installed scientific line,
  resolve the host placement, added slot, installation identity and Line
  child together. Installing the same source twice gives distinct carriers.
  Native polylines and scientific lines both have role `Line`; the owning
  declaration determines which geometry to use. Register each referenced
  native polyline's ordered groups of retained slots once per panel and
  leaf birth. Font admission and hidden text use those original keys.
  Within a measurement, resolve the vertices once in the effective frame
  and share the source commands across ink and all labels, whichever
  comes first. Index keyed routes without scanning the rows per label.
- For [stroke gaps](05_LAYOUT_SYSTEM.md#path-label-stroke-gaps), collect
  reservations within one actual panel measurement before executing paint
  order. Resolve a live carrier once, index its runs in traversal order,
  and retain each selected text plan and placement for its ordinary label
  command. Keep visual clip resolution out of reservation collection.
  Capture the ordinary enclosing scopes with that command. Determine
  clipped path text ink for extraction and metrics from the same final
  command and frozen faces, including when extracting a containing Group.
  For nonlinear, broken or panel-selected routes build the run
  index during native ink projection. Use one ordered source partition
  for full label runs, panel-selected runs and figure-windowed ink.
  Assemble seams separately. Link a panel interval to its containing
  pen-down by source occurrence and parameter span, including when one
  infinite arm yields several ink fragments. Keep full-run ordinals
  independently of how many fragments survive. Each pen-down links
  restricted traces to paint ranges and subdivision parameters. Record
  affine command expansion in the original mapping pass.
  Do not repartition per label or infer parts from painted subpaths. Build
  stations lazily for selected runs only: an unselected run need not have
  a regular tangent. Keep the directed arc source even when a single arc
  expands to many cubics or chords.
  Share station inversion with placement and decoration tracing. Each
  part owns its `Close` topology, including any nonzero closing edge.
  Within the measurement, reuse each parallel by leaf, original record
  slot or connection key where applicable, selection domain (full or panel),
  part and signed source-direction offset. Refine the projected source
  edges, retaining each child's parent occurrence and parameter range.
  Only original stroke positions enter the union across different
  parallels. Freeze dash reservations for curves, closed parts
  and panel selections on the carrier's original paint contour.
  Do not re-run projection callbacks, shaping or placement for capture
  or replay.
  Keep each native carrier's original path and stroke reservations
  together until pass-major emission. Native shapes and scientific
  vector connectors share the effect-pass resolver, binding materials
  in their own frames. Within each pass, keep the original shifted
  fill and apply the reservations only to the resolved stroke, before
  expanding any outlines. Capture the entire member pass, including
  shadow isolation and any inner stroke opacity scopes. Arrowheads
  remain independent shapes in the original pass order.
  Record effective stroke presence during pen preparation for each
  reserved operand. Validate after its last pass without rebinding
  paints or inspecting output fragments.
  For native polylines use the registered panel partition both to collect
  requested visible windows and to enumerate repeated labels. Resolve a
  sole keyed route to the same key as an explicit selection. Index the
  prepared source commands once per requested route and reuse that
  projection at paint time, even if all its placements are transparent.
  Cache the label's ordered occurrences separately from the carrier,
  including the original keys, effective sizes and hidden members.
  For primary and installed scientific lines use the selected `LinePayload`
  in that panel. If a reservation needs an installation early, populate
  the ordinary installation cache. Walk `LineRoute` once to index both
  the continuous CSS path and each connector operation's vertex range.
  Key reservations by installation, leaf and original connection group.
  Pass the resulting per-operation cuts with the selected panel to
  primary emission; never mutate a shared scientific plan. Resolve dash
  travel there, on the same effective stroke and painted vertices as
  the uncut operation. Resolve the effective pattern's gap paint in the
  selected panel for both theme and edited connectors. A second paint
  requires vector emission but does not change simple-line quantization.
  Projecting ends require per-span caps;
  the native butt-dash masking sequence cannot represent them.
  Share the polyline dash walk and outline builder with native polylines
  that need projecting caps, two colors or translucent paint. Pass cuts as
  occurrences and fractions on the original paint commands. Restart the
  clock at each move, but account for capacity and composite at the operation level.
  Split a resolved two-color stroke into the original complementary
  butt pass and the main pass before applying reservations. Share the
  device's dash rotation with SVG and picking. Reuse the same recorded
  occurrences for both paints, under one owner and outer scope.
  At this boundary, anchor resolved object gradients to the same
  tight box of the uncut device path. Keep the resulting user-space
  matrices and already prepared coordinate paints and pattern contents
  on the retained operands, including strokes expanded into fills.
  Native curved butt dashes keep the original device operand even for
  translucent paint. When one stroke requires several operands, capture
  the isolated stroke group as a single member span, inside the existing
  clip and compositing scopes and separate from fill and arrowheads.
  This isolation requires uniform material alpha across the operands.
  For solid native strokes track original ends by traversal, including
  contours with no label ordinal. Use the shared stroke outline geometry
  when the retained operation needs different caps.
- Independent segments, directed arcs and curves keep the original row selector
  on the live leaf. Use its actual kind and birth, never just the public
  role: arcs, curves and explicit paths all have role `Path`. Resolve IDs with
  the immutable `SourceRows` uniqueness index and read only that slot's
  source geometry per label. Share the carrier layer's effective
  edits and panel mask across ink and references during measurement.
  Lazily build referenced commands once per panel measurement, leaf birth
  and original slot. ID and slot aliases share that entry, including the
  projected endpoints of a screen-space curve. Use that same slot mapping
  to collect panel windows and gap reservations. Paint a reserved record
  from its indexed traversal in the ordinary row loop. Share projected ancestor
  anchors by group birth within that measurement. Do not retain unrelated
  rows or reuse projected results across frames or marker occurrences.
  A whole-Plot installation first checks the old address, then reissues it
  in the new owner with its original ID or slot, never a filtered ordinal.
- A group selection on a primary or installed line addresses the complete
  original key in its connection fields. Recheck membership on the current binding.
  Changing row IDs preserves a stable key. Changing a connection field or
  its role cannot transfer that selection or its edits to a different
  domain with coincident values. A repeated path label follows the current
  unselected line. An installed line has its own binding; changing the
  host's connection fields cannot prune its label edits. The label's own
  group references and local edits depend on the carrier's fields and the
  label leaf's birth, even through shorthand on a surviving layer.
  Replacing the leaf retires those selections. Adding a second text leaf
  invalidates layer shorthand and clears delegated group edits without
  retiring the original leaf's own selections or edits.
- Each whole Plot installed on a Canvas has a fresh placement identity.
  Resolve internal path references in the original tree, then bind the
  same leaves under the Canvas root, placement and canonical anchor before
  committing occupancy. Named and spanning slots use that same anchor.
  Canvas clones retain installed identities; overwriting an anchor retires
  its entire subtree. A detached label or layer cannot import a dependency
  from the source plot, another placement or a retired subtree.
- Whole-Plot `overlay` and `overlay_with` validate surviving path labels
  against their source owner. Record the new births as each retained
  declaration is copied, and record the actual destination slot at insertion.
  Bind dependencies only within that installation, even on a host cloned
  from the same source. Names, storage positions and paint order are not
  identity. Validate the complete batch before publishing it. Ordinary
  layer and element snapshots cannot import siblings.
- `Output::drawn_element` extracts frozen vector/image/text fragments as
  `DrawnElement` without re-running callbacks or retaining source declarations,
  preserving exact clipped ink bounds, zero-size known-empty fragments (which
  never enlarge `expand_canvas`), and rejecting single-child extraction when
  an overlapping sibling blends inside an isolated ancestor group.
  Layer-member shorthand may aggregate only children of that layer's birth
  identity. A replacement in the same slot cannot satisfy an old selection.
- Recipes use one acyclic scene graph for `drawn = { source, selector }` and
  `path = { text_outline = { source, target, panel, space } }`. The optional
  panel and portable layout or element target select the same frozen
  command as `Output::text_metrics`. Resolve element selectors against
  the native base's declarations, independently of fragment extraction.
  Native roots, named
  `[sources.<name>]`, the composition base and placement steps share the same
  frozen predecessor outputs within an operation. Reject cycles before
  evaluating inputs. Fixed path and `frozen = { binding }` fragment inputs
  need no source scene. Reject non-portable callbacks on export.
- `Output` owns an opaque immutable scene. Its dimensions are canonical CSS pixels
  in binary64, with the original absolute size request retained when present;
  SVG form and PNG options belong only to each publication call. Reuse does not
  perform scientific preparation, font discovery, formatting or layout again.
- A LayoutReport reads the accepted allocations and actual closed paint order.
  ImageAsset seals local SVG/PNG resources. Composite adds immutable content at
  actual rectangles or closed boundaries, retaining the chain's initial
  origin and existing clips. All native and fixed sources use the same output
  Format, region and destination operations.
- Recipe owns a portable declaration, original input selections and logical
  bindings. Full, style and layout scopes own distinct reconstruction behavior.
  The native evaluator adopts only actual dependencies; memory replacements omit
  their entire default file source. Its field and mode grammar also generates the
  versioned JSON Schema and commented task templates. A CompositionPlan retains
  independently ordered placement steps while its editable native base remains
  an ordinary figure.
- Univariate function lines (`Plot::line_function`) and 2D parametric curves
  (`Plot::line_path_function`) extend `PlotKind::Line` and `PlotKind::LinePath`
  without introducing a new `PlotKind`. Construction never evaluates callbacks;
  each scientific preparation evaluates once under the active operation and
  shares its `SampleResult` across `render_with_results()`, while frozen `Output`
  replay performs zero evaluations. Sampled vertices are not observation records
  and never fabricate `SourceRows`. Portable recipes serialize native
  mathematical `Function` declarations and composed parametric curves with zero
  data bindings (or rebind explicit `nodes`), and explicitly reject arbitrary
  closures naming the offending `function` field.

## Validation And Failure

Standalone and composed Plots pass through the same canonical plot validator.
Canvas adds composition rules after those checks and cannot weaken them.
Construction validates data-independent value invariants; preparation validates
alignment, scientific applicability, domains, exact mappings and parent guide
compatibility before fonts. Geometry-dependent checks use the actual selected
styles, fonts, constraints and containing boxes.

A measurement returns one immutable local plan or a typed fit miss. Parents
allocate and position children. Named bounded local choices and at most eight
root rounds coordinate fit; there is no exhaustive sibling product or global
quality objective. Deterministic policy execution does not promise every feasible
arrangement. Required content must fit or fail, except where an explicit owned
policy permits scientific data-window clipping or a specific label transformation.

Arithmetic, real allocation, I/O, font and lifecycle errors propagate. They must
not trigger another renderer, reduced content, substituted typography or a
previous-best scene. Operation scopes carry cancellation and lifecycle checks.
Resource admission uses the actual producer and device requirements: real
representability, fallible first-party storage, algorithmic termination and
format-local limits.
