# Layout System

## Protocol And Guarantees

Parents allocate space and positions. A child receives constraints and returns
**one immutable measured plan or a typed fit miss**. Intrinsic summaries inform
allocation separately from constrained measurement; they are not collections of
plans at all widths. Named bounded local choices and root-coordinated feedback
do not authorize sibling Cartesian products, exhaustive wrap partitions, global
quality ranking or root-width search.

Execution is deterministic, not a guarantee to discover every feasible layout.
Exact roots preserve requested content and typography unless an explicit owned
text policy permits adaptation; otherwise they fail. Automatic roots choose a
natural preferred width once, then measure content height; they do not grow a
hidden fixed canvas until something fits. Public inputs/lifecycle are
defined by [rendering](02_RENDERING_CONTRACT.md), local appearance metrics by
[Theme](03_THEME_SYSTEM.md), numerical sources by
[numbers](06_NUMERIC_PRESENTATION.md) and explanatory flow by
[guides](08_GUIDE_SYSTEM.md).

Private owners are `crates/lichtung-plot/src/layout/kernel.rs`,
`crates/lichtung-plot/src/layout/kernel/tracks.rs`,
`crates/lichtung-plot/src/layout/kernel/cuts.rs`, `crates/lichtung-plot/src/layout/kernel/feedback.rs`,
`crates/lichtung-plot/src/layout/interior.rs`, `crates/lichtung-plot/src/decorations/plan.rs`,
`crates/lichtung-plot/src/canvas.rs` and `crates/lichtung-plot/src/orchestrator/facets.rs`.

### Facet addresses

`layout::FacetCell` stores levels only: `single_level()` borrows one `FacetKey`,
`grid_levels()` an ordered row and column. Each side is a complete `RawKey`,
`FacetMargin::total()`, or `FacetKey::nested(levels)?` with at least two
ordered raw or total dimensions. Nesting cannot recurse. `kind()`, `get_raw()`,
`get_nested()` and `is_total()` expose this distinction. A raw tuple is one
key, even inside a nested side. `.facet(("N", "all"))` addresses a grid;
`FacetCell::single(("N", "all"))` or `FacetKey::raw(("N", "all"))` selects
one tuple. Literal `"all"` is neither a total nor a broadcast.

The receiving declaration supplies fields and must resolve the exact address.
Row-partitioned row, column, wrap and grid declarations accept one raw key per
side. Scientific targets require an observed cell. Prepared string levels serve row extraction
and strips internally. Paths, selectors, overlay dispatch, significance,
legend owners and formatter contexts use the original typed keys.

`FacetSpec::row_order(keys)` and `column_order(keys)` take complete
permutations of the observed raw row and column keys. A wrap accepts only
`column_order` and folds the ordered sequence. `get_row_order()` and
`get_column_order()` return explicit requests or `None` for first occurrence.
Ranks map dictionary codes to physical slots. Neither input order nor original
data, paths, source IDs and occupied membership change. Reapplying a clone
of the current specification with different order, scale or space controls
preserves binding references and panel-local overrides; a newly bound split
retires them even when projected labels coincide.

A Plot with `FacetSpec` occupies one grid or free anchor, including inside a
nested Canvas. The anchor owns the Plot frame, headings, shared axis titles
and parent guide. Its native facet grid allocates space within that frame
using the resolved parent theme chain. Each observed cell owns its plot area,
axes, strip and marks.

`FacetSpec::empty(mode)` sets `layout::FacetEmpty`; `get_empty()` reads it.
`Plot::facet_map` consumes the same policy. For an independent root use
`Faceted::facet_empty(mode)?` and `get_facet_empty()`.
`Drop` (default) leaves holes at unobserved pairs. Rectangles follow compact
producer order and storage scales with occupied cells plus rows and columns.
`Keep` on a grid retains the Cartesian product of observed row and column
levels in display order. Check product and capacity before expansion and
honor cancellation throughout. Neither policy creates wrap padding panels.

A retained empty intersection owns its original typed path, panel rectangle,
surface and measured strips at each mount. It accepts an explicit local
`theme_in` target. Its strip participates in measured track minima. It has
no plot area, scientific projection, borrowed axis, domain, span weight,
sample preparation, statistics or zero-count observation. Changing back to
`Drop` invalidates explicit targets there; report the stale declaration.

To explain a retained cross, target `PlotTextAnnotation::at` explicitly
by original `FacetCell` or local `PanelPath`. `TextPosition::axes(x, y)`
is the pair of finite panel fractions measured from the lower left. Resolve
it against the retained rectangle without consulting an axis. Data or figure
coordinates, corner syntax and data-dependent directions are invalid there.
An explicit list may also name occupied cells; resolve each once. Broadcast
`Each`, `select_panels` and outer-edge discovery still visit only occupied
cells. Use the local panel theme, normal
text fitting and collision policy, declaration ordinal, mounted pick owner
and frozen text metrics for each note. Its text has no source rows or data
position.

Fixed and free axes are trained by this partition on the selected rows of
one source. A directly containing Canvas can combine the occupied panels'
guide contributions with other Plots using `CanvasLegendPolicy::Shared`.
The partition retains its own category axes; `CanvasCategoryLabels::FirstColumnPerRow`
requires single-area children.

`FacetSpec::axes(mode)` and `Faceted::facet_axes(mode)` select the primary
tick display. `FacetAxes::All` is the default. `OuterLabels` draws tick
marks on all panels but labels only the bottommost occupied x axis in each
column and leftmost occupied y axis in each row. `Outer` restricts marks
as well. Apply these masks to major and minor ticks after ordering and
wrapping, intersecting with each panel's existing visibility. Sparse
intersections and trailing gaps never take an outer position from a panel.
Do not suppress frame edges, axis titles, scale breaks or the underlying
tick coordinates for grid lines. Sharing, local windows, and independently
placed axes have their own policies.

`FacetSpec::space(mode)` and `Faceted::facet_space(mode)` select track sizing
independently of order and domain sharing. `get_space()` and `get_facet_space()`
respectively return the current `layout::FacetSpace`.
`Equal` (default) retains the ordinary measured preferences, shrink and
equal surplus rules. `ByXSpan` sizes physical columns by x, `ByYSpan` sizes
rows by y, and `ByBoth` applies both independently. Unselected dimensions
keep the ordinary rules. This applies to row-partitioned Plots and independent
scientific series, including wraps and nested mounts.

For each selected dimension use the **maximum** positive finite visible
primary-axis length among the occupied panels on that track. Count a panel
once; neither holes nor repeated windows add weight. Use each occurrence's
assigned window after domain training, shared or free coordination, consumed
automatic-domain feedback and local overrides. Identical shared windows with
the same mapping give equal weights. Reversal never changes a length.

- Numeric length is the sum of `scale(hi) - scale(lo)` over visible pieces,
  excluding breaks and visual gaps. Forest log x already uses exponents.
  Scale kinds and parameters must match throughout a selected dimension;
  function scales must share transform identity. Nonempty literal `NumericUnit`
  text on the selected axis must agree. Unspecified units do not establish
  equivalence between conflicting declarations. Ignore formatting, separator
  and placement; infer no units or conversions from labels or data names.
- Time length is the exact upper minus lower endpoint in days or nanoseconds,
  converted to a weight only after integer subtraction. Compare like temporal
  kinds regardless of display origin, divisor or time zone.
- A categorical length is the visible width in uniform slot units, independent
  of text and tick count. Temporal and categorical axes must be linear and
  unbroken. Reject mixed or incompatible spaces, nonpositive or nonfinite
  lengths and non-Cartesian coordinates. Never substitute sample counts.

For example, `PanelPath::from((0, 1)).panel(0, 0).facet(("N", "all"))`
selects one observed cross through two physical attachments. Resolve names
against those same attachments. The complete path identifies the occurrence
for layout, scientific results, projection, picks and text. A role still
addresses the original input of the mounted declaration. Use the relative
facet suffix for local axis and element edits; a split layer retains its own
source slots and source facet. Reusing the declaration gives each mount an
independent identity. All cells share the enclosing operation's font census,
feedback and cancellation, and freeze with its winning scene.

`layout::PanelSelection` is an original-key query. `row` and `column` constrain
the two sides by exact `FacetKey` equality. A wrap has a column key only.
Omitted sides are unrestricted; requesting an absent side is an error.
`margins(false)` excludes cells with a total anywhere on either side, including
within a nested key. A raw tuple remains a single level. The default includes
totals. An empty result is an error.

`Plot::select_panels(&query)` (also on ndarray and Polars) and
`Faceted::select_panels(&query)` return fixed `ViewTarget::Members` in current
display order. Resolve the same query again to include different members.
Application checks the whole batch before changing any panel. An old explicit
address that has lost its intersection is invalid even when both side keys
still exist. A local axis override keeps its selected members in Full; a new
split or a rebind must validate the actual intersections before publication.

For a row partition, `Plot::theme_in` accepts a `ViewTarget` or a local
`PanelPath`. `ViewTarget::each()` selects the current occupied cells. A panel
override supplies the surface, scientific marks, local axes, annotations and
strip, from font preparation through measurement and frozen rendering. The
owning plot still supplies the frame, prose, gaps, shared titles and shared
guide. A shared categorical mapping must give each original key the same
color across panels, including when its legend is hidden. An explicit shared
scale can make different theme palettes compatible. Reordering keeps slots
on their original keys; a new split retires the prior panel themes.

`Plot::facet_series(panels, layout)` acquires a nonempty ordered series of
independent scientific declarations, by move or by `layout::FacetPlotSource`
snapshot. `layout::FacetLayout::{row,column,wrap}` take single keys; `grid`
takes crossed cells, with each dimension ordered by first occurrence. Missing
intersections have no scientific owner. Storage and registration use compact
occupied slots in physical row-major order, with separate row and column
tracks. Under `Drop`, facet layout reports list only occupied coordinates.
Under `Keep`, merge the retained panels in physical order with `Empty` grid
state and no anchor. Ordinary Canvas grids still report empty and covered
cells. Duplicate cells and shape errors fail on acquisition,
before scientific preparation, text measurement or numeric callbacks.

`Plot::facet_map(spec, inputs, draw)` groups the original observations of
`data::PanelInputs` by their actual facet columns. A numeric iterator binds
each column by name. `PanelInputs::observations(n)` supplies only the aligned
observation count; the projection still has its real slots and optional IDs
without adding any synthetic data field. A function accepting `&data::PanelData` returns a
native plot; `data::PanelDraw::function` captures the same declaration for
reuse. The projection is restricted to the bound fields and the actual
member slots, in input order. Lengths, field identities and grouping keys
are checked before any panel function runs. A bad returned owner stops
acquisition at that panel. An arbitrary function cannot be recovered from
a rendered example; portable capture diagnoses `faceted.map.draw`.

Every `IntoPanelDraw` site also takes `Plot<K>` or `&Plot<K>` for any
`K: kind::Marker`. This captures an independent scientific
configuration, including its bindings and observation identities. Each
target mounts its own editable occurrence. With an existing plot and no
input columns (`[]`), the dimensions establish the observation count.
The plot consumes no projected
fields or parent IDs; a fitted line supplied this way is never refitted
on the target's rows. `PanelDraw::kind()` distinguishes `Plot`, `Recipe`
and `Function`; `get_plot()` borrows the independent declaration.

A projected constructor may combine panel rows with independent supplied
geometry. A panel or subtotal gathers its Histogram bins or Raincloud
summary on its actual slots. It consumes each auxiliary component in full,
in source order, including after parent ID changes. Equal lengths do not
transfer parent slots or IDs to the component.

`Plot::map_facets(&self, draw)` borrows an existing split and constructs a
new `Faceted` from its original observation roles, row identities, grouping
and layout policies. Its grouping columns select the members; they are not
implicit draw fields. Independent layers stay with the source plot.

One side of the spec can be a single `CategoryValues` or
`layout::FacetVars::nested` containing two or more actual fields, ordered
from outermost to innermost. Only the latter produces a nested key. Fields
are distinct by original identity across both sides. Column, row, wrap and
grid use the same occupied layout and original addressing as `facet_series`.
`FacetSpec::space` feeds the same scientific track solver, including when
additional totals introduce new tracks or the training policy changes.

`Faceted::facet_margins(over)` adds subtotals by original field key.
The default `FacetMarginMode::Nested` folds each named field and all inner
fields of its own side. `facet_margins_with(over, FacetMarginMode::Independent)`
folds only the selected fields. Each nonempty combination of folds groups the
original input again; a slot contributes exactly once to its target, never
through a previously computed statistic. Only a fully folded key denotes
a grand total. Repeating a request does not regenerate existing panels.
`facet_margins_draw(over, mode, draw)` chooses a different drawing for
the newly created subtotals.

`Faceted::map_facets(draw, target, mode)` resolves all addresses first,
then visits each distinct selected panel once in current display order.
`FacetMapMode::Replace` installs a new child and retires its prior layers,
retaining parent controls and notes. `Overlay` appends the returned layers
using the scientific overlay protocol without remounting the primary.
A failed batch never changes the retained configuration. A later parent
row rebind uses the effective primary and active overlay drawings on their
own original slots; a removed overlay does not reappear. An independent
replacement can also receive projected layers while keeping its own rows.

An initial draw runs once per occupied combination. Adding totals appends
new tracks after the current side order and retains existing mounts and
edits. `Keep` includes the new side levels without calling the factory for
absent combinations. When a later joint subtotal fills a retained crossing,
its explicit theme and notes follow the key onto the new plot.
Rebinding parent `source_rows` regenerates derived children from the
new projection. A child replaced by `replace_panel` owns independent rows.
An existing plot used as a primary, overlay or subtotal keeps its slots,
occurrence identity and edits across parent ID changes, even when other
draws on that panel consume the new projection. A changed primary must
remain compatible with retained layers and leave their slots available.
Data facets default to `facet_shrink(true)` for generated plots without a
more specific training request. An explicit `Faceted::facet_shrink` overrides
the generated plots, including future subtotals, and leaves independently
replaced children on their own policies. Independent `facet_series` panels
have no parent observations. See the [training contract](02_RENDERING_CONTRACT.md).
Changing display order, themes, training, scales or size, measuring, rendering,
mounting and replaying frozen output do not call the function again.

`Faceted::row_order(keys)` (Row or Grid) and `column_order(keys)` (Column,
Wrap or Grid) each require a complete permutation of the distinct original
`FacetKey` levels for that side. Wrap orders all keys before folding. Grid
orders are independent and never create scientific owners. Wrong sides,
unknown, duplicate or missing keys and storage failures reject the request
before scientific preparation. The default remains first occurrence.

Changing display order moves occupied footprints and physical traversal
together. It preserves acquisition ordinals, root and placement identities,
typed paths, existing element and data references, and all child and parent
requests. Shared axes still include all occupied members exposing that
direction. Earlier snapshots and frozen outputs retain their order.
Replacement retires only the replaced occurrence.

The resulting `Faceted` is a scientific root and a mountable Canvas subtree.
An independent or mapped facet can own a complete Matrix or Marginal. A
row-partitioned plot cannot be partitioned again this way. Acquisition and
replacement address the whole child; data, elements, picks and results use
its real regions, e.g. `.facet("A").matrix("t", "v")` or
`.facet("B").marginal(MarginalRegion::Joint)`. A child snapshot uses the
same suffix locally. A whole composite is not a single overlay layer.

Fixed and partially shared domains coordinate exposed directions at
preparation, after order and replacements. A shared numeric measurement
requires agreement of the nonempty literal units in its effective major
tick formats, even across intervening members without a unit. A conflict
identifies the two declarations; freeing just that direction allows each
panel to use its own unit. Marginal contributes its joint
x/y pair, including linked strip windows. Matrix contributes neither an
external pair nor an outer tick edge; its axes remain variable-specific.
Within Matrix the outer variable ruler and all its mounted measurement
axes share this check across both directions. The other axis of a
univariate drawing measures its own statistic.
Indicators and waffle plots have no scientific axes. They keep their tracks
in fixed and free facet layouts and contribute neither shared domains nor
outer tick edges. An explicit Canvas range group, facet axis override, guide
or span sizing that requires an axis fails at a child without that axis.
Address a specific Matrix region for edits that need its variable axes.

An explicit `Faceted::axis_in` or `theme_in` path can continue from an
occupied facet to a mounted Matrix drawing or Marginal strip. Use the
drawing's physical axes (Right has statistic x and measurement y).
These controls follow the original region keys through reordering and
rebinding. A replacement must still own the targeted drawing. A retained
empty crossing, a masked cell or a native mark has no such child.
Whole-facet selectors and broadcasts never descend implicitly.

Faceted uses Canvas grid allocation, but the occurrence step is always the original
facet cell, never the physical grid coordinate. Mounts prefix the path and
supply real ancestor identity and theme inheritance. `get_panel` snapshots
the actual family as `Plot<kind::Any>`; `replace_panel` retires only that
occurrence. Neither operation prepares the source or changes frozen output.
Preflight, layout, rendering (including picking and scientific results) and
publication accept the same per-call operation options as Canvas. Cancellation
does not consume or change the configuration; a later call can retry.

The composite's resolved theme supplies the facet gaps and strip typography,
padding and clearance. Each occupied slot measures a strip above the child's
own title block; the strip participates in the text census, grid minima,
content sizing, feedback and frozen paint and layout reports. Its text is
addressed by `TextTarget::facet_strip(0)` at that occurrence. Labels may
coincide and have no role in lookup or grouping.

A retained crossing uses its mounted theme, including an explicit local
override, for its surface, strip and notes. Its strip sets a floor on the
outer track; only occupied plots contribute scientific spans and axis
gutters. Number independent notes in declaration order at each destination,
as for the notes installed on an occupied child. Reject `Drop` while an
explicit theme or note still targets an empty crossing.

For span-sized independent facets, reserve the grid's measured axis gutters
and gaps once. Inside each selected track, reserve the largest measured band
on each edge for strips, local title blocks, rails and outside guides. Align
the scientific frames by leaving the unused part of each band clear. Recompute
these reserves from the actual mounted measurements on feedback. A natural
row's preference contributes to the total height; only its hard minimum
constrains its share. Shared guides consume their own frame outside the grid.

`theme_in` sets or clears the actual panel's explicit theme. Clearing recovers
the live parent chain without changing the captured construction default.
`axis_in` overrides, parent guides and panel annotations are installed on selected occurrences
before training. A targeted guide keeps the exact declared cell when read
back as an element. `Faceted::text_annotation` requires one original cell, a list
of local paths or explicit broadcast. Each selected plot receives one independent
note at its exact original cell. Replacing the underlying plot reattaches these parent
requests, including native edits, to the new occurrence. An independent
`get_panel` snapshot omits parent guides, notes and local axis overrides owned by
the composite. Annotation ownership follows the installed layer slots: removing
one retires it, and replacing a drawing's primary after a guide was mounted
does not transfer the new layer to the composite. An invalid guide address
fails preparation.

`Faceted::legend_policy` and `legend_composition` use the Canvas guide
contract at the grid's own level. `PerPlot` preserves child requests,
`Hidden` suppresses their scientific guides, and `Shared` uses one union
on the composite. Grouping positions does not imply grouping legends.
Each mount prepares its own contributors. A child snapshot retains its
local legend policy, even when the composite is hidden or shared.

`Fixed` requests both primary raw domains, `FreeX` only y, `FreeY` only x
and `Free` neither. The normal Canvas Domain protocol checks participating
axes during preparation, unions automatic bounds and honors a common explicit
window. Conflicting explicit windows identify both owners and the axis.
Local transformations, directions, tick formats and observations stay local.
Failed preparation leaves the declarations available for editing and retry.

Full root recipes retain the original ordered declarations separately from
physical occupied slots. In particular, sparse grid sorting and a wrap width
larger than the occupied count must not change the next acquisition. See
`09_DATA_ADAPTERS.md`, “Faceted Full Recipes”, for binding and ownership rules.

Portable addresses use `facet="B"` for a simple single key,
`facet={level={key=["N","all"]}}` for a single tuple and
`facet={row="N",column="all"}` for a grid. Each side can also carry
`{total=true}` or `{nested=[{key="N"},{total=true}]}`. Tagged single sides
use `level`. Legacy bare raw keys (including arrays) and `level` containing
a raw key still read as one side. Neither host shape nor array length
changes a key into a grid or a nested address.

Python exposes the same levels-only values through `lichtung_plot.layout`:
`FacetKey.raw(key)`, `FacetKey.nested(*levels)`, `FacetMargin.total()`,
`FacetCell.single(level)` and `FacetCell.grid(row, column)`. `kind` is the
string literal `"raw"`, `"total"` or `"nested"`; `get_raw()`, `get_nested()`
and `is_total()` read the actual level. `FacetCell.single_level`,
`.grid_levels` and callback `FacetCellView` return those complete `FacetKey`
values. Equality and hashing follow the native types, preserving `True`, `1`,
`1.0`, `-0.0` and `0.0` separately and never splitting a raw tuple.
`PanelPath.facet` accepts one key, `FacetKey`/`FacetCell`, explicit
`(row, column)` (positional or `row=`/`column=` keywords), or a runtime
one-level/two-level address tuple. Overlay, `source_view`, guide and
significance consumers share this parser; the old `get_single()`/`get_grid()`
accessors are removed. Unknown tuple keys surface as `KeyError` with the
complete tuple as its single argument.

### Constraints And Results

A length constraint has nonnegative minimum and optional maximum>=minimum. None
means no maximum, not infinity. Width/height constraints are independent.
Invalid intervals reject before measurement; returned sizes satisfy them without
clamping. Fill receives an exact assigned dimension; nonfill receives zero through
the assigned extent and is aligned by the parent. An arranged PixelRect is not an
incoming constraint or intrinsic summary.

Summaries retain traced hard requirements, unwrapped natural text width, preferred
lengths and width-dependence. A minimum pair is not a promise of joint sufficiency
for every wrapping/packing outcome. In canonical address order, parents obtain
summaries, allocate columns/widths, measure width-dependent content, allocate rows/
heights and arrange. Assigned-geometry calls include exact containing box,
projection identity and attachment targets. Immutable plans retain selected boxes,
baselines, ink, text/glyphs, ticks, guide flow, projections and geometry. Translation
cannot change decisions; changed inputs require another keyed measurement.

FitReason is `(kind,component_address,local_attempt_ordinal)`. Kind order is
constraint, text, tick, legend_or_guide, track_or_residual, overlay_collision,
specialized_geometry, assigned_child. Ordinals are zero-based local attempt order.
Propagate original child kind/address; assigned_child is only a last-resort reason.
Exhausted reasons sort/deduplicate by that tuple and return the least.

A miss is terminal or provisional with concrete named feedback, a resolvable
predicate and enough geometry to derive the consequence. Only axis gutter,
shared alignment, owned ink, automatic domain and content height can make a miss
provisional. Unbreakable oversized text, insufficient exact hard total or collision
without a named remedy is terminal. Arithmetic, allocation, I/O, font and invariant
failures are fatal, never fit alternatives.

An automatic nonlinear measurement window expands the actual mark extent
in scale coordinates. Include authored baselines and interval endpoints.
Linear padding and an artificial zero anchor do not belong to the data.
The same rule applies to a standalone plot, a shared domain and a facet.
An explicit window takes precedence over automatic margins.

Automatic mark clearance is computed in the scale coordinates used by
the projection, including on reversed axes. Domain feedback carries raw
axis values. A forest axis that already projects exponents converts those
limits back to raw values before submitting feedback.

Where boxes can be constructed, siblings run canonically even after a miss: later
fatal error wins, otherwise least terminal reason, otherwise aggregate provisional
requests. Local alternatives continue only when the next declared choice can
address a terminal miss. The first provisional attempt stops local alternatives
and returns to the root. Stale gutters/domains must not select a less-preferred
tick source or guide edge.

## Canonical Geometry

LayoutScalar is signed i64 in exactly **1/1024 CSS pixel** quanta. Lengths are
0..=i64::MAX; positions/edges use the signed range. Ordered box differences must
be nonnegative representable lengths. Decode floating inputs as exact represented
binary rationals before multiplying by1024. Normalize negative zero.

| Operand | Rounding |
| --- | --- |
| Lower length constraint | Toward positive infinity |
| Upper length constraint | Toward negative infinity |
| Complete hard requirement, reserve, line occupancy | Upward once after exact aggregation |
| Lower/upper ink or collision edge | Outward, down/up respectively |
| Font size, advance, offset, baseline, preference, alignment, spacing, stroke center/width, position | Nearest-even |
| Integral public CSS dimensions | Checked multiplication by1024 |

Stroke edges remain outward even when width/center operands use nearest-even.
Spatial sums/differences use checked i128; counts/products/areas/squared distances/
ratio products use checked u128 and checked conversion. Signed magnitude is taken
after wide subtraction. Failure aborts, not saturates, wraps, skips a candidate or
retries a smaller value. There is no epsilon equality or float geometry fallback.

One em is the resolved role font size. One ch is its shaped U+0030 advance with
actual stack/face/weight/size/profile; missing required0 is a font error. Design
metrics use exact `design_value*represented_font_size*1024/units_per_em`, rounded by spatial
role. Round complete hard run advance upward once, not per glyph.

Nonspatial binary64 identity inputs are finite and normalize zero. For bits b,
total-order key is `!b` for negative, otherwise `b^0x8000000000000000`; equality
is normalized bits. Computation uses nearest-even without FMA substitution.
Strings compare UTF-8 bytes, integers numerically, None before Some, sequences
elementwise then length. Pointers/hash iteration never select layouts.

Renderer log10 in `crates/lichtung-plot/src/numeric.rs` is correctly rounded binary64 nearest-even:
exact-integer outward atanh intervals start at 128 fractional bits and double until
both endpoints round identically. Exact powers10^0..10^22/exceptional inputs are
handled explicitly; rationality proves remaining termination. decimal_power uses
exact integer/rational conversion for exponents-323..308, not platform powf.
Checked precision/storage/refusal remains fatal. Mathematical Forest display
powers have the distinct [certified decimal contract](07_LOG10_DISPLAY.md).

Integer ceil division is `n/d + (n%d != 0)` for positive d; nearest-even compares
twice remainder with denominator and ties to even. Integer floor/ceil square roots
are exact. Numeric projection preserves endpoints0/1 and uses `(v-lo)/(hi-lo)`
when direct subtractions are finite; otherwise scaled opposite-extreme arithmetic
with `scale=max(abs(v),abs(lo),abs(hi))`. In-domain fractions are finite[0,1].
For a reversed continuous axis, use the physical fraction `p = 1 - fraction`
once, before key rounding. Generated ticks and automatic frame-corner clearance
use that same direction; exact ticks already use the mark projection.
Only prepared categorical slots use band centers. For a continuous coordinate
axis the scale locator supplies raw values. Apply the effective scale and
piecewise break map once, then direction and quantum rounding, just as for
marks. Grid lines reuse the measured tick centers. A Forest axis already
prepared in exponents instead uses the linear mapping on those coordinates.
For D=2^64-1, key is exact nearest-even p*D; center is exact nearest-even
`origin+span*key/D`, including origin parity. Marks/ticks/grid share it.
Categorical edges/centers use exact integer ratios i/n and(2i+1)/(2n), including
origin; off-center/jittered observations retain continuous positions.

## Root Sizing And Preferences

| Request | Policy |
| --- | --- |
| Omitted | Choose natural preferred outer width once, measure at it, derive height |
| width(w) | Exact positive integral CSS width, measured automatic height |
| height(h) | Natural preferred outer width, exact positive integral CSS height; fit or fail |
| max_width(m) | Natural preferred outer width capped by positive integral CSS m, measured automatic height |
| size(w,h) | Exact positive integral CSS pair, fit or fail without changing either |
| size_with_unit(w,h,unit) / Python size(w,h,unit=...) | Exact positive physical pair; retain author inputs and mathematical unit ratio |

Plot, Canvas and standalone Faceted share these requests. Each sizing call
replaces the entire request; a single-axis request drops physical provenance.
`clear_size()` restores omitted sizing; `get_size()` reads the authored request. An absolute root resolves once to binary64
CSS dimensions, retaining the represented original unit pair. The inward
1/1024 CSS-pixel layout budget never exceeds the exact mathematical physical
length; the remaining subquantum strip is root space.
Zero rejects at preflight. Canvas ignores embedded standalone requests, including
zero; they are not cell preferences. The owning Plot request also controls its
facets. No public generic bounds, maximum-height or minimum-
dimension mode exists. A width cap alone enables no text shrink, abbreviation,
spacing compression or topology change. Width selection and locking follow
[root coordination](#root-coordination).

Natural preference composes traced summaries, insets, gaps, guide and scientific
requirements bottom-up. Prose prefers
`max(hard_unbroken_width,min(natural_unwrapped_width,66ch))`; 72ch is a readability
diagnostic, not a cap. Automatic outside guides initially contribute their Right
one-column width+gap and cross-axis height. Explicit horizontal guides contribute
a width maximum, vertical guides add width. Multiple guides compose canonically.
This initial preference is not a placement commitment or permission to rechoose
root width during feedback.

When fixed horizontal ticks or occupied categorical slots constrain the body,
reserve the automatic numeric y-axis band before locking the natural width.
Measure at the preferred body span and at the taller initial frame span before
gutters are consumed. The latter can admit a finer step and wider fractional
labels. This extra measurement uses the built-in linear locator only; it
never invokes application callbacks or overrides an explicit width cap.

A standalone Drawing uses the complete theme selected by
[Ownership And Resolution](03_THEME_SYSTEM.md#ownership-and-resolution),
including root padding from either `theme` or `default_theme`. A captured
construction default has the same effect as setting `default_theme` directly.
When both slots are empty and there are no declared axes, root prose,
component rails or local legend, the Drawing omits the fallback theme's root
padding. Its natural outer preference still includes the preferred spacing.
The panel then fills the inward layout budget, subject to the Drawing's
1 CSS px minimum per dimension.

A private training Drawing for an independent declaration is not a theme
owner. It uses the destination's appearance without capturing a construction
default, painting a background or adding a second page inset. A Drawing
always projects into its assigned body, after any root padding, prose, rails
and outside guides. The layout report, clipping and picking use that same
projection.

For a standard panel with m prepared primary marks, including transparent and
coincident marks, use tick-label typography:

```text
mark_pitch = max(1em, maximum outward primary-mark width or height)
density_side = ceil_sqrt(max(1,m))*mark_pitch
preferred_width = max(hard_width,66ch,density_side)
preferred_height = max(hard_height,ceil_div(3*preferred_width,4),density_side)
```

Empty mark maximum is0. Assigned-width automatic height instead uses that assigned
width in the same4:3 preference. Hard body dimensions are maxima of one quantum
and actual representability/mark/interval/cell/annotation/text requirements, not
a universal panel floor. Categorical hard pitch is max(one quantum,occupied slot
span), preferred pitch max(hard,2em); multiply by semantic slots without compaction.
Groups on a native continuous scale also use the continuous 66ch width
preference and the corresponding 4:3 height, retaining the larger family
requirements for the positioned marks. Temporal tick selection uses the whole
instants within the displayed extent. Proportional facet spans and inset
connectors retain fractional mark edges across temporal origins.
Occupancy excludes outside axes/guides. Heatmap/Matrix prefer square cells;
standard/categorical/Beeswarm/Waterfall/Marginal central prefer4:3. These are soft,
not exact-aspect requirements. No hidden640x480/960x640 default exists.

## Primitive Allocation And Arrangement

Closed primitives are Leaf, VerticalSequence, HorizontalSequence, Grid and Overlay.
Coordinates start upper-left, x right/y down. Gaps/insets resolve from owned local
roles, not root scale. Columns precede width-dependent text and rows.

A track is flexible when an occupying child fills its dimension, except declared
Canvas/facet tracks are always noncollapsing flexible. Start hard minima from
topology, then single-track requirements in canonical child order. Process spans
by increasing span length then address, raising covered flexible tracks by equal
capped surplus until their requirement including internal gaps is met. No headroom
misses. Inflexible tracks keep required size. Build preferences using the same
procedure from the hard vector; explicit maxima cap only soft preferences.

Subtract insets/gaps/inflexible extents from available total with checked arithmetic.
If remaining A is below flexible hard sum, miss. For minima m and preferences p,
if A<sum(p), apply one proportional shrink:

```text
C = sum(p[i]-m[i]); deficit = sum(p)-A
shrink[i] = floor(deficit*(p[i]-m[i])/C)
```

Remaining shrink quanta go by descending fractional remainder, ties ascending
track index, skipping exhausted capacity. This exactly uses A without crossing
minima. If A>=sum(p), distribute surplus equally among flexible tracks with
headroom, quotient then index-ordered remainder; cap/remove exhausted tracks and
redistribute only remaining surplus. Each step finishes or removes a capped track.
All-max remainder is trailing parent slack unless full coverage is required, which
misses. Recheck spans after shrink; failure does not invoke another allocator.
Natural dimension uses preferred/content vector, not surplus up to a bound.

For a span-sized facet dimension, reserve measured gutters, frame space
and gaps first. Let `A` be the remaining body quanta, `m[i]` each declared
track's hard minimum raised by its occupied bodies (including the padded
strip's intrinsic minimum width on span-sized columns), and `w[i]` the
scientific lengths above. Below `sum(m)` the assignment misses. Otherwise
replace ordinary shrink and surplus distribution with

```text
size[i] = max(m[i], k * w[i])      sum(size) = A
```

Pin violated floors in descending `m[i]/w[i]` order and recompute the
proportion on the remaining budget. Floor unpinned shares to 1/1024 CSS px,
then give residual quanta by descending fractional remainder, ties by physical
track index. A natural axis uses `sum(preferences)` for its body budget.
Resolve columns before width-dependent height measurements. Reuse the
round's track inputs for probes and assigned guide trials; rebuild them on
new feedback. Replay uses the selected rectangles.

Canvas `row_track` and `column_track` replace an undeclared track's ordinary
content-stretching behavior with one `TrackSize`; constructors are the only way to
form valid declarations. Declarations are sparse per axis and copy-on-write shared
across Canvas clones, so an undeclared axis allocates no track table. `natural` keeps
content hard and preferred sizes without absorbing surplus; `fixed(px)` holds one
exact minimum/preferred/maximum;
`minmax(min,max)` bounds a content-preferred track and caps soft demand;
`weight(w)` is content-sized too—it keeps measured preferences and shrinks toward
its hard minimum when constrained—and shares only surplus with other weighted or
undeclared flexible tracks, proportional to weight and rounded by largest remainder.
Spans, minimum requirements and soft preferences raise eligible tracks by the equal
capped procedure before weighted surplus; weights never affect that raising or
enlarge fixed/minmax bounds. Fixed tracks never grow. Any explicit declaration on an
axis allows trailing slack instead of requiring full coverage. Root requests, gaps,
headers, nested Canvas allocation and responsive reflow use the same allocated
tracks. Track declarations conflicting with fixed `Canvas::split` cut positions
reject with axis and index; complete and style recipe capture reject declarations
they cannot represent. Python exposes the same native `layout.TrackSize` factories,
including `aspect(opposite_index: SupportsIndex, width_per_height: float)`:
`Canvas.row_track/column_track` and `clear_row_track/clear_column_track` return the same
Canvas, while `get_row_track/get_column_track` return an immutable native TrackSize or
None. Python declarations retain native values across snapshots and copies, preserve
native equality and readback, and follow the same numeric, boolean, index and error
contracts, including original conversion-exception identity.

`TrackSize::aspect(opposite_index, width_per_height)` (Python
`layout.TrackSize.aspect`) is an exact layout ratio independent of `Plot.aspect`
and data units. It forms a column
track whose width is the settled actual height of row track `opposite_index`
multiplied by `width_per_height`, or a row track whose height is the settled
actual width of column track `opposite_index` divided by `width_per_height`.
Only that opposite single-track size participates; gaps and gutters are excluded.
The ratio must be finite and positive, and the opposite index must lie in the
opposite axis. Fixed declarations and equal-bounded `minmax(h,h)` declarations determine
columns/rows before the normal columns-first allocation, including chains of
aspect declarations that close on them, so a column aspect can resolve against
a fixed row even for a natural root. Row aspects resolve after columns settle,
using actual natural, weighted, minmax, legacy, aspect, or split-cut column
track sizes. Aspect tracks are exact like fixed tracks: they neither grow with
soft content preferences nor absorb surplus. Content hard minima must fit the
derived track.

For a Grid with row aspects and freely allocated columns, solve the two
**hard track covers together**. Variables are integer column widths and the
independent row heights. Each aspect row contributes the nearest-even height
from the actual binary64 division by its own ratio. Rows sharing a column
therefore all move with that one variable, rounding separately. A horizontal
or vertical span bounds the sum of its tracks from below after crediting its
internal gaps and gutters once. Both totals use the assigned inner extents
after subtracting gaps and external bands, including measured headers and row
titles. If a width-dependent header makes the selected cover too tall, retain
the larger measured reserve and solve with the strictly smaller row budget
before measuring cell content. This is local to the current assignment. A
natural axis has no assigned surplus. A split column axis supplies the actual
cut widths directly; the joint allocator never moves a cut.

Retain ordinary equal capped hard raising whenever feasible after propagation
of necessary bounds. If it misses, use a minimum-width joint hard cover.
Apply ordinary preferences, shrink and weighted surplus to that cover. If
the resulting height would overflow, redistribute to preserve the greatest
feasible occupied width, requiring full width on an undeclared axis. Natural
and minmax tracks stay capped by their content allocation. At that occupancy
prefer retaining the hard vector and the largest common fraction of the
ordinary rounded grants above it, before shared height limits clip individual
shares (componentwise floors, in steps of one quantum of the largest grant).
A hard split can itself move if keeping it prevents coverage.
Each proposal is checked against the actual rounded rows. Ordinary row
allocation uses those exact aspect heights; if equal raising overspends on
overlapping row spans, seed it with the minimum interval cover instead.

For independent tracks, processing intervals by increasing end and granting
rightmost headroom first gives a minimum total: moving a grant right within
the current interval cannot hurt a later interval using that grant. Project
aspect bounds in both directions by monotone evaluation, including grouped
single-provider spans. Additional necessary interval and total bounds use
outward fixed-point envelopes for the reciprocal and rounding error. At
renderable sizes division errs by less than 2^-10 quantum before nearest-even;
where the exact quotient lattice separates non-ties from half steps, use its
tighter error and the parity of attainable ties. These bounds never decide
acceptance. Resolve remaining disagreement by partitioning only provider
intervals with varying heights. Once all heights are fixed the independent
interval covers are exact. The search is finite but can be exponential for
coupled discrete constraints. It uses fallible linear storage for tracks,
spans, links and a stack of individual decisions, with cancellation checks;
there is no dense tableau, depth/iteration budget or root-width search.

Residual hard requirements that cannot fit a fixed or capped aspect column
are fit misses. Cycles, aspect columns whose
opposite row is not determined before columns (including reverse dependencies
through non-fixed or split rows), and out-of-range or invalid declarations are
rejected without guessing. Early dependency resolution uses an explicit
iterative path with per-node state so each sparse aspect declaration is visited
once with logarithmic lookups; no repeated full scans, recursive layout
rounds, or arbitrary nesting depth are introduced. Recipe round trips do not
yet expose aspect tracks.

Grid edges cumulatively add insets/tracks/gaps. Spans include internal gaps.
Declared Canvas/facet tracks have hard 1 quantum and preferred one
owner-local font-size em: Canvas `composition_header`, Plot `facet_header`;
occupied/spanning requirements can raise them. On both Canvas Grid and split
axes, tracks occupied by a sized standalone local `Element` instead use that
element's measured natural requirements without the em preference floor, so
small local geometry sizes exactly; all other owners—including empty tracks,
reservations, images, legends, plots and facets—retain the em floor. Other
unoccupied tracks have no implicit floor; empty-slot children stay zero-size.
No repacking. Natural n-track extent is
`sum(final_preferences)+(n-1)*gap`, with actual bands/gutters added once.

Vertical sequence natural size is `(l+max(w)+r,t+sum(h)+sum(gaps)+b)`.
Horizontal size is `(l+sum(w)+sum(gaps)+r,t+max(N,BA+BD)+b)`, where BA/BD are
maximum exposed baseline/height below, N maximum nonbaseline height. Empty maxima
are0. Absent optional children keep addresses without sequence-gap adjacency;
present empty text stays present. Grid gaps belong to topology even beside holes.

Cross-axis Start/End uses corresponding edge, Center nearest-even half residual,
baseline `top+BA-child_baseline`. Legend key center aligns to the first text
line's unified visual center (common font ascent/descent), keeping row baselines
consistent and independent of per-word ink.
Root title/subtitle/caption use resolved physical alignment across post-inset
content. For an ordinary single Plot root or embedded Canvas child Plot, centered
title/subtitle blocks reference the actual scientific plot area's horizontal
center while clamping to stay complete inside their post-inset span; non-centered
Start/End and explicit anchors/offsets retain content-span placement. Canvas root
prose and captions remain relative to the post-inset content span, as do complex
compositions without one ordinary plot area.
Headers/row titles/strips center in their spanned cells. Other nonfill
children start unless a named role specifies otherwise.

Root prose selects each Text's complete local appearance before census. Natural
66ch preference uses its preferred size, permitted minima inform hard requirements,
and measured height/adjacent spacing/capture use the selected fitted size. Root
padding remains owned by the composition body metric. Admit the actual run
styles and mathematical constructions in the operation's font environment,
before sealing it. The zero for a ch preference uses the block metric;
an overridden run need not use the block font. Intrinsic and constrained
trials consume the tree, never the markup string or an object placeholder.
Root frame and composed child/height keys retain full Text slot identity,
including layout presence; equal strings or dimensions alone do not authorize reuse.

Frames/bodies/panels/interiors/marks/Canvas cells/surfaces fill both axes. Horizontal
axes and top/bottom guide tracks fill width; vertical axes and left/right tracks
fill height. Text/glyphs/entries/individual guides/overlays/empty slots are nonfill.
The root body is the sole flexible main-axis child; root prose stays inflexible.

## Text And Unicode

Text retains original bytes without normalization. Use coherent Unicode 16.0.0:
UAX#29 extended graphemes, default UAX#14 legal breaks without locale tailoring,
UAX#9 paragraph bidi, script/Script_Extensions, mark General_Category and font-name
NFKC-casefold. All-neutral paragraphs default LTR. Mandatory BK/CR/LF/NL breaks
produce b+1 paragraphs including leading/interior/trailing empties, each with at
least one line; CRLF is one break. GL/WJ behavior remains intact.

All free-form display owners enter this engine through the shared source validator
in `crates/lichtung-plot/src/text.rs`, including constructor-validated TextPanel/headers/panel notes and
preflight-validated Plot/Canvas prose. Leading/trailing whitespace, blank lines
and explicitly empty text survive intrinsic analysis, font census, measurement
and frozen capture. Empty axis titles are present text; prepared/layout axes use
`Option<Text>` to distinguish them from absent titles, including suppressed
facet-child titles. Category display aliases retain empty-line metrics too;
internal axis text visibility carries parent/Matrix suppression without rewriting
the prepared labels. Exact tick empty-label suppression remains an intentional
owner rule, separate from content validation.

Authored x/y titles retain complete appearance and layout requests through prepared
axes and shared facet ownership. Intrinsics, natural gutter preferences, constrained
measurement and axis-title spacing use each selected appearance. Line alignment
precedes the axis transform without moving the centered block. Intrinsic, child and
height reuse keys retain the complete request; frozen plans draw without resolving
source or appearance again.

For secondary and floating axes, resolve panel overrides and inherited titles
before admitting visible runs. Measure a rich title along its own spine and
reserve its footprint relative to the adjacent ticks. On a curved spine use
the local normal at the title and the ticks within its tangential span. Numeric
explanations and temporal context are separate blocks, outside the title's
scripts and description. Exact tick coordinates remain owned by the axis.

Guide sections retain shared Text title values. Actual selected source/stack/weight
enter the census; the extra `0` metric is admitted only for owners consuming a ch
width preference, not merely because a value is authored Text. Guide title gaps
are section-local selected metrics. Complete title requests participate in Shared
compatibility, measurement/child/height identity and frozen guide feedback.
Guide entry Text retains selected appearance and physical line alignment through
the same path. The guide's shared label-relative metrics consume the maximum
actual selected entry/number size. Individual line/ink measurements retain their
own styles and leading, with existing left-positioned block ownership.

Resolve raw categorical names through the label policy. Carry explicitly
structured layer labels as trees instead: the source projection is neither
an alias key nor proof that two entries are the same. Shared entries require
compatible identities, displayed declarations and symbol keys. A numeric
channel title is measured separately from the scale's representative values;
only the visible title contributes its own font requirements and spacing.
Before formatting, reserve a 14 CSS px gap plus seven legend-label em
(capped at 98 CSS px of content) per expected channel guide column.
Measure every column from its actual keys, placed titles, labels and
explanations, including single-line literals and unit-derived names.
The initial width does not cap the measured extent. Reserve
the resulting extent in panel feedback before wrapping to another column.
Never slide individual labels back across a key or onto the data to fit the page.
Compute row heights from the larger of the measured label and the mapped
symbol. Reserve space for the labels at both ends of a ramp. Binned color
boundaries keep their mapped fractions; adjacent numbers constrain ramp
length. A multi-component key must accommodate both horizontal endpoints.

Canvas headers and row titles carry complete Text through font preparation,
intrinsics, spanning requirements and frozen placement. Column/row header bands
take the maximum of each owner's measured text plus selected-size padding; row
titles use their own horizontal capacity and vertical reserve. Physical line
alignment precedes centered block placement and does not change the declared span.

Canvas `x_label` and `y_label` belong to that Canvas, independently of
the titles, units and scientific ranges of its children. They use the
axis-title typography and spacing of its effective theme. The grid or
free layout receives the space remaining after the left and bottom bands;
both consume the actual wrapped, transformed text and frame. The horizontal
title follows the width of the child region, the vertical title its height.
The default y orientation is the same as a left axis. Each Canvas has its
own `TextTarget::axis_title` slots and `XLabel`/`YLabel` report decorations,
even when the page has no scientific axes. Full recipes include the authored
labels, Style only their appearance, and Layout drops these content slots.

Unicode tables/algorithms must have reproducible version/hash/provenance and
compatible shaping classification; a dependency version alone is insufficient.
Focused independent defaults/runtime tables remain local. Full conformance is
opt-in against explicitly supplied hash-verified official16 data; missing/mismatch
fails, with no downloads or hidden cache lookup. Development policy defines
regeneration and corpus-history publication boundaries.

Use locked rustybuzz 0.20.1, default variations and compatible Unicode
classification. The default language is `und` with the shaper's required and
default OpenType features. Explicit run languages and ordered four-byte
feature tags with unsigned values apply to the shaped item. A local empty
feature list resets inherited instructions.
Resolve Common/Inherited scripts with Script_Extensions, surrounding strong
script, paired punctuation and inherited base context; prefer compatible preceding
strong script, otherwise following, leaving unresolved neutrals Common. Do not
artificially split punctuation/marks or change font selection for script/fit.
Runs follow resolved script, bidi direction and selected face; shape complete lines
with paragraph context. Retain face/index/glyph IDs/source clusters/offsets/advances/
directions/scripts. Selected-face/shaper/metric failure is fatal.

### Styled Prose And Standalone Measurement

Resolve the owning role, replace it with any complete block `TextTheme`, then
apply sparse `TextRunStyle` overrides from parent to child. Relative sizes use
the immediate parent's current em. A fixed CSS size is independent of block
fit, including when a descendant scales it. Inline horizontal and baseline
offsets accumulate rightwards and upwards without changing advance. Offset ink,
underlines and strike rules participate in measured bounds.

Analyze the paragraph across declaration boundaries. A run edge neither
licenses a break nor splits a CRLF. Shape compatible text together across
paint changes, then partition the resulting glyphs in visual order at actual
cluster boundaries. Reject conflicting styles within an indivisible grapheme
or shaping cluster with the affected display span.

`Text::measure()` uses Publication's TextPanel body role. `measure_with` takes
a base role and optional `TextBounds`; intersect each maximum with the authored
one. `Text::outline()` and `outline_with` use the same roles, constraints,
font admission, line planner and fit program. Uniform group fitting, group
visibility reductions, distinct abbreviation, automatic tick angles and
projected directions require an actual owner context.

`TextMetrics` reports the selected block size and line count, first and last
baselines, logical and optional ink rectangles, and per-line `TextLineMetrics`
including advances. Coordinates are CSS pixels from the aligned block's top
left, right and down, before placement, rotation and clipping. Line advance
includes whitespace; unframed block width is the widest ink span. Empty text
has a line; hidden text has none and neither baseline. Standalone measurements
do not establish the placed geometry of an output.

### Measured Text Frames

`TextLayout::frame(TextFrame)` enables one background on the selected rectangular
block. `get_frame` reads the declaration and `clear_frame` removes it. Square is
the default. `round(radius_px)` accepts a finite nonnegative radius, capped at
half the shorter padded path side; `pill()` uses that limit. Curved path text
has no single rectangular block and rejects a frame.

Resolve missing padding and inherited paint against the actual host's
`AnnotationTheme::get_text_frame()` (Publication for standalone text).
Explicit zero insets and `StyleOverride::Disabled` are structural choices.
For each candidate font size, round each em or CSS pixel edge outward, add
the outward half-width of the visible stroke, and subtract the resulting
horizontal extent from the local wrap capacity. Align lines in the selected
content width. Add the four edges once around the complete measured block,
leaving the pitch and line metrics intact. Anchor, rotate, fit, clip and
test overlap on the resulting block. Baseline anchors use the actual shifted
baselines.

`TextMetrics::width` and `height` include these edges. `frame_bounds` is the
local unstroked path box. The line metrics and `logical_bounds` describe
the text, relative to the outer block. `text_ink_bounds` and
`page_text_ink_bounds` exclude the frame; `ink_bounds`, `page_ink_bounds`
and `visible_bounds` include its paint. Freeze a separate vector path behind
the text in the same clip and group. Picking and publication consume that
path; `Text::outline` and `Output::text_outline` never include it.

Frame tile elements must be callback-free. Full and Style declarations, and
Canvas Layout declarations where layouts are retained, preserve
TextLayout.frame as frame={shape="square"|"round"|"pill", radius_px?,
padding?, fill?, stroke?} and the complete AnnotationTheme.text_frame and
independent AnnotationTheme.label_leader roles. An omitted fill or stroke
inherits the host role, explicit false disables it, and a complete Paint or
Stroke is retained recursively; omitted padding inherits while explicit zero
insets remain distinct. A round frame carries its authored nonnegative
radius_px. Path labels reject frames in declarations and local edits, and
nonportable tile paints or callbacks fail extraction instead of dropping
the paint.

### Observation Label Clearance

`text::LabelRepel` is optional per `elements::PointLabels` binding. Solve in
original member order for each actual panel occurrence, after text selection
and marker projection. Keep the entire rotated logical and ink envelope
(including the measured frame) inside the panel. Reserve `box_padding_px`
(default 3) around each box and `point_padding_px` (default 2) around each
painted marker envelope in the binding, including unlabelled points.
Distances are finite nonnegative CSS pixels. Do not use label displacement
to change the data window, text size or clipping.

`RepelDirection::{Both,X,Y}` restricts translation in display axes, default
Both. Search the nearest admissible panel position, branching at each blocking
edge in order of displacement with seeded tie breaking (default seed 0).
`max_iterations` is a positive limit per label (default 2000). Check the final
measured placement before accepting it. `max_overlaps` is absent by default;
when supplied, suppress a label whose starting box conflicts with more than
this many markers and already accepted labels. Other misses are layout
conflicts (`RepelFailure::Error`) unless `Hide` was requested. A hidden label
does not reserve space. Leaders run from marker ink to the nearest edge of
the final label and are omitted below `min_leader_px` (default 6).

`LayoutReport::label_repels()` reports `LabelRepelReport`
values with the actual member reference, original slot and optional row ID,
anchor, final bounds, displacement, optional leader endpoints, hidden reason
and `LabelConflict` records with the opposing reference, obstacle bounds
and intersection of the clearance envelopes. Coordinates use the report's top-down page
CSS pixels. Missing values have no label occurrence. Full declarations
retain the authored policy and label source, while Style retains only the
visual request; both preserve inherited or explicit leader/disabled state
and never serialize those solved boxes, displacements, conflicts or leader
paths. Rebuilding solves against the new panel, projection, obstacle set and
inherited `AnnotationTheme::label_leader`.

### Fixed Inline Formula Graphics

`FormulaBox::from_asset(asset, baseline)` uses the captured `ImageAsset`'s
reliable intrinsic size, with the baseline in CSS pixels down from its top
and within its height. A `viewBox` alone supplies no length. Use
`from_asset_with_width(asset, baseline, width)` or
`from_asset_with_height(asset, baseline, height)` to infer the missing side
from a reliable ratio. The pen starts at the left and advances by the width.

`FormulaBox::with_metrics(asset, advance, ascent, descent, viewport)` accepts
finite nonnegative logical metrics and an independent positive `Rect` in CSS
pixels from the baseline pen, right and down. The whole asset fills that
viewport. A negative bearing, tail space, empty ink and overhanging ink are
distinct. Apply inherited offsets and line alignment to the actual pen;
advance, nominal metrics and viewport never scale with font fit or script
level. Treat the object as one indivisible neutral unit in paragraph breaking
and bidi. Its actual support and any decorations enter the common line
extents. Neither the analysis placeholder nor the image is a native glyph.

Prepare the image in the reached inline program. Freeze its source viewport,
device representations, position, logical order and clipping with the selected
line. Use image alpha and vector support for ink, including at a clip boundary.
For unsupported effects a conservative viewport may reserve space, but a
metrics query that cannot establish ink must diagnose uncertainty. Preserve,
outline and raster capability failures belong to the requesting device.
Publication and metric readback never reopen the asset or re-enter text layout.

Both standalone and placed outline queries use the selected image viewport
and pen transform, independently of the ink proof. A vector outline can
therefore be available even when the metrics query reports unknown ink.
Apply the asset's own `viewBox` mapping within its frozen source size, then
scale each axis to fill the quantized formula viewport. The viewport clips
the image even for standalone outlines. See `02_RENDERING_CONTRACT.md` for
the supported geometry and fragment diagnostics.

#### Local LaTeX Producer

`lichtung_plot_cli::LocalLatex::default().preamble(preamble).math(source, size_px)`
prepares a `FormulaBox` from trusted author input. The executable names
`tectonic` and `gs` can be replaced with `tectonic(path)` and `ghostscript(path)`.
Use local Tectonic 0.15.0 with `--only-cached --untrusted --reruns 0` and
Ghostscript 10 in safer mode. A private working directory holds the job;
no program, TeX source, path or cache reference is needed by the result.

The preamble follows `\documentclass[10pt]{article}`. Typeset the inline
math body without delimiters once. Read advance, ascent and descent in scaled
points from that exact horizontal box and ship it at a known baseline pen.
`size_px` is the finite positive CSS pixel size of the nominal 10 TeX pt em.
Scale the finished box and drawing together, without optical re-typesetting:
65,536 sp = 1 TeX pt and 72.27 TeX pt = 72 bp = 96 CSS px at physical size.

Bound the same PDF's marks, including white and disconnected overhangs,
across the signed XDV coordinate range, independent of the nominal page
and pen dimensions. Convert the guarded crop to transparent RGBA PNG at
720 dpi in source units. Its top left relative to the pen becomes the
viewport origin with y down. The guard contributes no ink; a phantom can
have logical size without ink. Reject nontransparent edges or inconsistent
dimensions or coverage. Preserve actual colors as graphics; supply semantic
text on the consuming run.

Before `pngalpha` rasterization, limit each guarded crop to 64 MiB of
uncompressed RGBA8 image data. Four bytes per pixel allow 16,777,216
pixels per image, independent of CSS scaling, compressed size and other
formulas. This producer limit bounds one raster, not process peak memory.
Exceeding it returns `LocalLatexError::Core(Error::Render(...))` with
`OperationPhase::Prepare` and `BudgetExceeded` reporting the required
guarded pixel count and limit in `BudgetResource::Pixels`.

Require one page and unambiguous nonnegative metrics. Only color stack
specials are admitted in the body. Diagnose missing tools, packages, fonts,
characters, invalid source, skipped specials and conversion failures at
preparation with the relevant tool and its diagnostics. Multi-pass references
and page-level drawing instructions require an independently prepared asset.

### Placed Text Metrics

`Output::text_metrics` accepts a `TextTarget` or an actual text element
reference. It returns `TextMetrics` for the selected display after wrapping,
fit and elision. Local fields keep their standalone meanings. Page fields
use CSS pixels from the top left of the actual output, x right and y down,
independent of device sizing. Standalone measurement has no page fields.

`Output::text_metrics_in(&panel, target)` restricts resolution to an exact
`PanelPath`; it cannot redirect an occurrence-restricted reference. Layout
slots default to the root. Explicit root selection is equivalent. Resolve a
named path against the frozen grid as for `LayoutReport::rect`; reject a
covered cell with its anchor. Missing roles never fall back to another owner.

- `TextTarget::title()`, `subtitle()` and `caption()` select the owning
  Plot or Canvas. A faceted Plot owns its headings, not the individual
  facet cells. A child Plot owns its own headings at its Canvas anchor.
- `TextTarget::column_header(start_column)`, `row_header(start_row)` and
  `row_title(row)` use the same zero-based anchors as the Canvas getters
  `get_column_header`, `get_row_header` and `get_row_title`. Only the start
  of a span selects its header. Gaps and other tracks in the span are
  missing, regardless of declaration order, visibility or paint order.
- `TextTarget::text_panel_body()` selects the body at a text panel anchor.
  `text_panel_title()` selects a separately authored title, including an
  explicit empty title. It reports an absent role for directly placed `Text`.
  Wrapping or fitting the body never creates additional slots.
- `TextTarget::facet_strip(i)` selects an actual `LayoutRole::FacetStrip`
  block at the original facet cell, using its report ordinal. Single and
  combined grid strips have only block 0. Split grid strips have row 0 and
  column 1; suppressed blocks retain their index. Wrapping adds no blocks.
- `TextTarget::axis_title(axis)` selects the effective title of `AxisRef::X`,
  `Y`, `secondary(side, index)` or `floating(name)`. Secondary indices count
  declarations on that side, including hidden axes. Only a declared floating
  name is addressable. A shared facet title belongs to the root; an explicit
  local title belongs to its facet. Use the Canvas anchor for an embedded Plot
  or independent axis. On an independent axis the title, ticks, numeric
  explanations and time context use X for bottom/top or Y for left/right.
  Matrix variables are these same titles: at `matrix(x, y)` the bottom row
  owns X for column `x` and the left column owns Y for row `y`. Inner edges
  have no variable title. Select by the original variable keys.
- `TextTarget::tick_label(axis, i)` selects a major label. Exact `x_ticks`
  and `y_ticks` use the zero-based original input position, including inherited
  and temporal ticks. An intentionally empty exact label leaves a gap: its
  tick exists but there is no text to query. A nonempty label hidden by a
  visibility program retains a hidden text slot. Neither case shifts later
  indices. Generated labels use the accepted tick set's order, after locator
  and break selection, before label reduction. `minor_tick_label(axis, i)`
  indexes the separate minor set. Screen reversal never reverses either index.
- `TextTarget::axis_explanation(axis)` and `minor_tick_explanation(axis)`
  refer to the major and minor formatted sets' own numeric explanations.
  `time_context(axis)` addresses the generated time context note. None of
  these roles aliases an axis title, another set or an individual tick.
- `TextTarget::guide_title(s)`, `guide_entry(s, i)` and `guide_number(s, i)`
  select `GuideTextRole::Title` (index zero), `Entry` and `Number` in
  [the consuming guide](08_GUIDE_SYSTEM.md#placed-guide-text). Indices are
  zero-based within the final descriptor, before visibility and column flow.
  `guide_explanation(s)` and `guide_missing(s)` identify distinct blocks;
  neither consumes a number or entry index. Each Canvas level owns its local
  Shared legend at that level's `PanelPath` (`PanelPath::root()` for the root,
  otherwise the mounted child Canvas path). Automatic Shared text is recorded
  at that owner; for an explicit `Legend::shared()` destination in the same
  level, `text_metrics_in` at the level path, destination anchor or its name
  selects one frozen occurrence, including hidden labels, without aliasing
  another level. Contributing Plots do not gain local aliases. For a routed
  PerPlot legend the Plot anchor, its actual Marginal regions if present,
  and the destination select one frozen occurrence. Only guide targets
  follow the route. An independent authored legend (`LegendGroup`,
  `Legend::groups` or a standalone `LegendEntry`) uses its own panel, indexing
  sections zero-based in declaration order. A standalone `LegendSymbol` panel
  owns no text target. Plot and Canvas `LegendContent` sections live in the
  same owning track or routed legend slot, never as extra panels or a parallel
  legend.
- Panel channel guides use `TextTarget::scale_title(scale)`,
  `scale_entry(scale, i)`, `scale_number(scale, i)`, `scale_explanation(scale)`
  and `scale_combination(scale)`. Use the `ScaleRef` of the emitting layer
  and concrete channel. Its `PanelPath` selects the owner, including in
  `text_metrics`; any extra panel restriction must resolve to that same
  anchor. A component key's titles, representative numbers and explanations
  use `scale.component(i)`; its formula belongs to the whole scale.
- `TextTarget::panel_annotation(i)` uses the zero-based declaration order
  of `PlotTextAnnotation` in its Plot, including hidden declarations.
  Figure-relative coordinates still belong to that Plot's panel. The mounted
  note is an `ElementRole::Text` declaration under that added layer.
  An explicit `Plot::panel_tag(text)?` is a corner note with distinct role
  `ElementRole::PanelTag` (Python `PANEL_TAG`). Its default corner is top left;
  `panel_tag_with(text, PanelTagOptions::default().corner(...).facet(...))?`
  and Python `panel_tag(text, corner=..., facet=...)` select the same views
  as an ordinary note. Automatic and explicit tags inherit `annotations.panel_tag` independently of
  ordinary `panel_text`. A tag retains its role and corner through edits, readback
  and reattachment. A plain corner note never becomes an identifier. Full
  authored layers use kind `panel_tag` and a corner `text_position`; Style
  projects appearance by ordinal separately for tags and ordinary notes.

  `Canvas::auto_panel_tags` takes a `layout::PanelTagSequence` or `None`.
  The five constructors are `lower_alpha`, `upper_alpha`, `decimal`,
  `lower_roman` and `upper_roman`. The first ordinal defaults to 1; zero
  is invalid. Alphabetic ordinals continue from z to aa. Roman ordinals
  must fit 1 through 3999. Prefix and suffix are literal text.
  At preparation, visit actual plot occurrences in grid row order,
  counting each anchor once. `ReadingDirection::RightToLeft` reverses
  columns within each row. Free panels follow in declaration order.
  Vacancies, reservations, pure prose and empty facet crossings contribute
  no number. Descend into each nested grid and occupied facet partition
  at its anchor. `TagNesting::Flatten` shares the counter by default;
  `Restart` starts each child group at the declared first ordinal.
  A child's own sequence has its own counter. An explicit identifier
  consumes its ordinal and suppresses automatic text on that occurrence.

  Prepare the automatic identifier as top-left panel text with the actual
  panel appearance and collision policy. It has no observation or selectable
  element. Each selected identifier has a `LayoutRole::PanelTag` node with
  the panel owner, `panel_tag()` text and measured ink. Full and Layout
  retain `canvas.auto_panel_tags` with kind, start, prefix, suffix, direction
  and nested policy; Style does not replace the rule. Refill or reorder
  before preparing to recompute labels. Frozen output retains its own text.
  `TextTarget::panel_annotation(i)`, its owned `ElementRef` (or an eligible
  layer ref with one text declaration, counting hidden siblings) and
  `TextTarget::Element(ref)` address the same frozen occurrence and measured
  placement, including hidden notes. `Element::get_at()` reads the stored
  `TextPosition`, not the rendered ink or a placement anchor. This ordinal is
  the original annotation declaration order, not the Added layer slot or current
  paint order after `move_elements`; interleaved guides and sparse slots do not
  shift it. Reading and reattaching to another host creates fresh declaration
  identity and measures anew; older frozen outputs retain their own metrics,
  bounds and extracted ink.
- `TextTarget::value_explanation()` selects the panel's actual common block
  for Heatmap cells, Coefficient estimates or eligible Waterfall totals.
  A shared color guide's explanation is independent of local cell blocks.

For scientific labels, select the real `ElementRef` and its original member
as specified by the [rendering contract](02_RENDERING_CONTRACT.md). A
scientific overlay exposes only the labels actually planned for that layer.
In particular, overlaid Waterfall marks have no total shelves.

A repeated declaration requires a unique occurrence after selection. Template
labels use their original `row_slot` or `row_id`, before masking or visibility
reduction. Positional selection must match the observation revision. Never
pick the first of multiple declarations, rows or panels; report the ambiguous
choices. A missing row has no placement, while a hidden row has zero lines.

- For a line with a single rigid frame, `TextLineMetrics::page_baseline()`
  gives the transformed physical pen origin and end of the advance in that
  order, including whitespace. Bent path labels expose individual pen
  segments instead.
- `page_logical_bounds()` encloses the transformed logical boxes of individual
  lines. `page_ink_bounds()` encloses transformed nontransparent glyph ink
  boxes, inline image support and painted rules, including decorations. Both precede clips.
- `visible_bounds()` applies the actual text clip, enclosing clip and opacity
  scopes and native viewport to individual painted pieces before union,
  without subtracting later objects.
  Retain the outward ink boxes of wholly included glyphs. For partial overlap
  use the clipped frozen glyph fill, image support or rule fill (resolving
  curved geometric masks on glyphs and rules via exact planar region
  intersection under each mask's fill rule, never treating auxiliary bounding
  boxes as hard clips); an intersection with a bounding box alone does not
  prove visible ink. An indeterminate clipped extent or unrepresentable
  rounded boundary topology is a query error.

A missing role is a target error. A hidden role succeeds with `is_hidden()`
true, no lines and no page bounds. Fully clipped text keeps its selected
lines, page baselines and pre-clip bounds but has no visible bounds. Empty
or whitespace-only lines still have logical metrics even without ink.

### Placed Text Outlines

Python `out.text_outline(target, *, panel=None, space="page", cancel=None)`
accepts the same `TextTarget` or `ElementRef` and optional `PanelPath` as
`out.text_metrics`. It returns an independent `elements.Path2D`.
Use `space="page"` for a clip on the original page or
`space="local"` to reuse the placed shape, for example
`PointShape.path(out.text_outline(TextTarget.title(), space="local"))`.

`Output::text_outline(target)` and `Output::text_outline_in(&panel, target)`
extract the clipped, unioned solid vector outline of one resolved native text
target as a reusable `Path2D` (`FillRule::NonZero`). `text_outline_with`,
`text_outline_in_with` and their `*_with_operation` entry points select
`text::OutlineSpace` and supply `OperationOptions` for cooperative
cancellation:

- `OutlineSpace::Page` (default) uses current frozen output CSS pixels from the
  top left, `+x` right and `+y` down, applying any native composition
  translation once.
- `OutlineSpace::Local` places the origin at the first placed baseline's start
  point, `+x` along the captured forward baseline direction and `+y` rotated
  90° clockwise on the page (downward when unrotated), invariant under native
  composition translation and never mirrored for RTL. Ordinary and single rigid
  path lines reuse their placement transform; bent or multi-line path text uses
  the first line's frozen reading-start station and one-sided forward tangent
  (post-`upright` flip, including empty leading lines and corners along the
  selected travel side) without straightening curved glyph placements.
- Hidden, whitespace-only, `\phantom` and clipped-to-empty targets return an
  empty `Path2D`. Transparent text paint and zero-opacity ancestor groups still
  return their repaintable geometry. Missing, ambiguous, stale or flat-output
  targets and unsupported `FormulaBox` fragments return explicit errors while
  leaving the frozen `Output` reusable.

### Standalone Text Outlines

Python `label.outline(*, style=None, bounds=None, cancel=None)` returns an
`elements.Path2D` using the same base role and constraints as `label.measure`.
Both outline methods take a per-call `CancelToken` and can be retried.

`Text::outline()` and `outline_with` prepare and lay out the text once,
seal the selected fonts and extract a unioned `Path2D` (`FillRule::NonZero`)
from those frozen lines. `outline_with_operation` and
`outline_with_options_with_operation` accept cancellation options.

As in `OutlineSpace::Local`, the origin is the first line's pen start, even
for an empty line. Subtract that pen's x and baseline from the aligned
block coordinates of `TextMetrics`; CSS pixels run right and down. Preserve
negative bearings, alignment and line spacing. Rotation, anchors, placement
offsets and paint clips (including `TextOverflow::clip()`) apply only on
placement. Transparent paint retains geometry; hidden, whitespace-only and
`\phantom` text yield an empty path. Errors and cancellation leave the
declaration reusable.

### Native Path Ink

For `Element::path`, native segments, arcs, Data curves and polylines (`Element::line_xy`, `Element::line`),
the source commands and effective transform determine the stroke whether
or not a label references it. On the bounded separable
maps below, use the same source-parameter intersections, one-sided axis
branches and smooth intervals as for path labels. Draw every retained run
as a separate subpath. Include closing edges in the projection and keep
`Close` only for an uninterrupted loop. Intersect pieces with infinite
ends with the finite figure before subdivision; ordinary finite pieces
retain their off-panel travel. This is independent of a label's part,
visibility selection, orientation or tangent requirements.

Keep native affine lines and Béziers, restricting them before mapping
controls on a broken axis. For nonlinear ink bound the deviation of a
page-space curve `P` from linear interpolation on an interval of width
`h` by `h² hypot(sup |P''x|, sup |P''y|) / 8`. Use interval bounds on
both components and reserve rounding room within **0.15 CSS px**.
Failure to certify a piece at parameter resolution is a render error.
The resulting geometry supplies publication, picking and frozen replay.
The existing point-only renderer for arbitrary callbacks, category
remaps and joint coordinates has no such bound. Other mark primitives
and scientific series retain their own connection rules.

For fill membership cast a horizontal ray to the left. Each traversal
owns its smaller y and excludes its larger y. Count decreasing y as +1
and increasing y as −1. Horizontal spans contribute nothing; a touch
without crossing has zero net winding. Use the retained Bézier for both
ray crossings and axial clip intersections. Bracket intersections on
monotone intervals, keeping shared endpoints identical. A small leading
power coefficient does not justify reducing the curve's degree, and
the projection tolerance above is not a fill tolerance.

### Path Labels

Python `plot.pathtext(path, text, *, name=..., ...)` returns the same plot.
Supply an `elements.Path2D` or live `elements.ElementRef` (including a selected
group or record), or use an [independent track](09_DATA_ADAPTERS.md#forwarding-errors-and-verification-ownership).
`Element.pathtext(path, text, ...)` builds the corresponding native element;
the explicit carrier `"layer_xy"` selects the enclosing layer's X and Y.
Supply a string or a complete `Text`, including its `TextLayout` for fitting
and overflow. Use `align="start" | "center" | "end"` and `at` in CSS pixels
or as `text.PathFraction(value)`. Other guide keywords use the native field
names below; `transform` sets the element frame. Both methods accept
`bend=True` for continuous bending on any carrier. The default is `False`
(rigid units). Read the declared value from `get_path_text().bend`.

`name` on the plot method names the added layer. Read its
`ElementRole.PATH_TEXT` child with `read_element`. The returned `Element`
retains the native declaration; `get_path_text()` gives a read-only
`elements.PathText` with the actual carrier, original text, transform and
guide settings, including the station type and optional tuple of line parts.
Other elements return `None`.

Rust `Plot::pathtext(carrier, text)?` adds a native `ElementRole::PathText`
leaf. `Element::pathtext(carrier, text)` builds an `elements::PathText`
accepted by `add` and `add_with`, convertible into `Element`. Both take
`impl Into<elements::PathTextCarrier>`. The `ElementKind::PathText` snapshot
retains the supplied `Text` and `elements::PathTextGuide` with one `carrier`:

- `Path(Path2D)` guides placement only: it neither paints nor trains the
  axes. The default frame is inherited; `transform(Transform2D::figure_px())`
  specifies top-down page pixels.
- `LayerXY` reads the owning native layer's independent coordinates. Attach
  `Layer::new([Element::pathtext(PathTextCarrier::LayerXY, text).into()]).x(x)?.y(y)?`
  with `add` or `add_with`. Require both bindings at installation, including
  after structural replacement. A bare label cannot borrow the primary
  data. Reject group and hue bindings, `repeat_groups(true)` and `gap`.
  Use the label's effective transform, including layer axes, ancestor
  frames and edits, as for an explicit path. Follow the
  [retained source rows](02_RENDERING_CONTRACT.md#paths-layers-and-specialized-inputs)
  as one native polyline. Apply projection cuts, `visible_only`, part
  selection, continuation, `line_parts` and fitting to that geometry.
  Diagnose missing travel, undefined tangents and insufficient capacity
  at projection or layout, not by guessing from the input row count.
- `Element(ElementRef)` accepts an owned or borrowed declaration reference
  on the same Plot. Resolve a native path, segment, arc, curve or polyline leaf, directly or
  through native Group ancestors, or its unambiguous layer. A group reference
  itself is not a leaf. For scientific paths use the `ElementRole::Line`
  of ordinary Line or LinePath on the primary layer or an already
  installed scientific overlay. Query the
  carrier on the host after installation. Bind layer shorthand (including
  `LayerSlot::Primary` or `LayerSlot::Added(slot)`) to the actual leaf at
  attachment.
  `read_element` retains that reference, even when the snapshot is detached;
  `get_path()` returns `None`. A same-named or same-slot replacement cannot
  satisfy the dependency. `with_path` supplies an explicit guide instead.

By default a scientific line requires **one selected route in the actual panel**.
Use `ElementRef::group(key)` on either the carrier layer or the Line leaf.
Validate the complete original key on attachment and retain it on the
leaf reference through readback, replacement and Canvas installation.
Without a key, multiple prepared routes are ambiguous even if only one
is visible. A selected key must have a route with a usable segment in each
panel targeted by the label. Target the label layer to restrict facets;
do not widen a panel-restricted carrier reference to the declaration.
For an installed carrier, apply its actual panel target and intersection
of `source_view` and split rows. A targeted label needs a prepared route:
diagnose the slot and panel if the installation is excluded, filtered
empty or hidden before preparation. Suppressing only the Line's ink does
not remove a prepared route.
Part numbering and stationing are local to the selected route.
Use its [projected connectors](02_RENDERING_CONTRACT.md#paths-layers-and-specialized-inputs)
and effective line edits, excluding markers, ribbons and supplemental layers.
Measure straight CSS segments in connector order, without applying the
native source-curve projection below. Real interruptions start new parts
of source contour zero. Ordinary clipping preserves full travel;
`visible_only(true)` selects panel-clipped runs before measurement.

`PathText::repeat_groups(true)` sets `PathTextGuide.repeat_groups` (default
false). Accept an unselected native polyline or primary or installed Line
or LinePath with an original connection group domain. A point-paint hue
alone on Neutral LinePath is insufficient. Reject explicit paths,
`Element::path`, independent segments, arcs and curves, and single-key selection.
Keep one declaration and one dependency. In each targeted panel, walk
the actual route ranges in paint order, sharing the preferred shaped
paragraph across unchanged members. Apply member edits and pre-hiding
before requesting geometry or extending a `visible_only` panel index.
Measure each eligible member on its own selected baseline.
Never prepare or project the science again. Apply line
edits, part selection, travel and alignment independently within each route.
Absent groups produce no placement. An eligible route without a usable
segment or selected part fails with its panel, original group and part.

For a native polyline use the inline vertices of `Element::line_xy`; for
`Element::line()` require both x and y columns on the owning layer.
Use the [actual retained routes](02_RENDERING_CONTRACT.md#paths-layers-and-specialized-inputs)
in each panel, including split and grid-split layers. Select the original
group key, or hue key only in the absence of a group column. A mixed
layer with a different row domain requires the actual line leaf for
group selection. Without a selection or repetition require exactly one
route, even if another route is hidden or has no usable segment.
A missing key in a bound column never supplies a label. Repetition
visits keyed routes only. An absent selected key is an error.

Within each route a missing pair starts a new source contour at the next
valid vertex. Restart `part` and source contour numbering for each key.
Domain and break cuts can produce several parts of one contour. Measure
on the projected source segments, never on the flattened ink or chords
between projected vertices.

For independent segments, directed arcs and curvature connectors an
unqualified leaf must supply exactly one [source record](02_RENDERING_CONTRACT.md#paths-layers-and-specialized-inputs).
Select a record on the leaf or its unambiguous layer using `row_slot` or
a bound `row_id`. Missing values, visibility and splits never renumber
records or turn a collection into a singleton. Require all coordinates
and parameters on the selected original slot in every targeted panel
after source-view, split and grid-split filtering. Report a missing or
unusable record rather than substituting a neighbour.

Only real cuts of that directed centreline create parts, all in source
contour zero. Measure the unwrapped arc itself under the effective map,
including non-circular affine images and repeated crossings on later
turns. A zero-radius or zero-sweep arc has no usable tangent. Exclude
implicit fill closure, arrowheads and effects from travel.

For `Element::curve`, `Element::curves` and `Element::curve_template`
measure the same open quadratic spans as the stroke. Neither control sites
nor public sample steps introduce parts or corners. A Projected connector
needs two valid projected endpoints, even for callback maps. Its interior
already lies in CSS; do not project it again or apply source-axis cuts to
it. A Data connector uses the native path domain, break and derivative
rules. On a point-only map, ordinary Data ink projects samples of the
spline, even when the primary axes are linear. Only this fallback estimates
tip directions with one-sided probes. It cannot certify a Data label.

For every referenced native carrier use the declaration's source commands,
effective layer and element transforms, axis bindings and local edits in
that panel.
Layer shorthand searches through groups, never into marker prototypes.
Follow each group in order. A complete element transform replaces the
inherited transform. A group's `.at` resolves in the incoming frame and
sets the child local origin, including its CSS offset. Untransformed
children in this local context use local coordinates. Fit a sole root
group's viewport on a local, axisless Drawing as for its actual ink.
Drawing order and carrier ink visibility do not determine the geometry.
The label owns its text, station, normal offset, clip, metrics, pick target
and frozen output. Reject a second placement or axis binding on the label.
Reject other labels, other scientific roles or families, rows on collective
paths, positional path members, marker prototypes, leaf viewports, split `Element::path` layers,
and ambiguous layers. A targeted native path and its dependent layer
must have the same target.

A referenced label can be a leaf inside nested visual Groups. Reject
positioning on its branch, including ancestor transforms, `.at`, offsets,
anchors, rotations, viewports and conflicting edits, and reject layer
axes or splits. Siblings may position themselves independently. Never
stamp a referenced label as a marker symbol. Text edits through a layer
with one text declaration follow that leaf, including in a selected panel.
For `repeat_groups`, layer shorthand also requires no competing row group
or hue domain. Select the leaf directly when shorthand is ambiguous.

Whole Plot placement on a Canvas binds internal references to the
installed leaves. Readback, edits, measurement and picking use the same
panel owner. Rebinding by replacement requires a live carrier in that
placement.

Whole-Plot overlay migrates native path, segment, arc, curve, polyline, primary line and installed line
dependencies, including labels ordered before their carriers. The overlay
assigns axes to the carrier; the label follows it without a second axis
assignment. For a retained carrier's own independent secondary axis, reuse
the host's compatible side and index or inherit the source axis options
at the next free index. Do not substitute a primary or converted axis.
Preserve the original row or group selection or `repeat_groups`.
If source selection removes the label, it creates no dependency. If it
leaves a label without its carrier, or filters away its required rows
in a destination panel, reject the installation. Actual projected segments
and continuous parts are checked at measurement.

[Full recipes](09_DATA_ADAPTERS.md#path-labels) retain explicit
paths, independent layer coordinates and same-Plot dependencies. Resolve
references to the actual leaves of the rebuilt Plot before restoring
member edits. [Style](09_DATA_ADAPTERS.md#native-element-text-and-local-text-edits)
transfers appearance between path labels. The receiving label owns
the entire guide, including the carrier, travel, bending and stroke gap.

Select the zero-based continuous `part` (default 0) in declaration order
before reversing. Without splitting this is the original contour index.
`MoveTo` starts a new contour; a line never bridges parts. Project the
source line, quadratic/cubic Bézier or directed circular arc, including
arc connectors and closing lines. An affine line or Bézier keeps its
native representation. A similarity keeps the exact circle; unequal
scales and shear use the parametrized ellipse. Skip zero-length edges;
an empty part or an undefined middle tangent fails placement.
On affine Béziers a zero-speed station with matching one-sided tangents
keeps that direction. At a true reversal both traversals contribute
length, but the turn itself cannot orient a label.

For continuous projection apply source affines, the selected separable
frame components (including blends), and CSS affines in order. Use the
panel's actual scaled ranges, axis directions and pixel box before point
quantization. On primary and independent secondary data axes support
linear, Log10, general log, asinh, logit and SymLog including changes
of smooth branch. Use the
scale's own forward operation for positions and differentiate the chain
analytically. Projecting control points or connecting projected endpoints
does not define a nonlinear image. A control need not be in the scale
domain if the entire curve is. Measure the whole selected part before
ordinary clipping, including projectable portions outside the window.
Reject a used category remap, custom scale or joint
projection. Reject unresolved domain boundaries and branch changes;
never bridge them. Identify the part and command on failure.

Use the same frame bindings as authored marks. A layer's axis selections
apply to its inherited transform. An explicit element transform replaces
it; in a blend the selected child can override the enclosing axis.
Resolve each used data component by side and zero-based index within that
side, including hidden axes. Diagnose missing and wrong-orientation
bindings on that component. An independent axis uses its own effective
window (including registered temporal extents, shared ranges, configured
limits and existing automatic bounds), scale, direction and breaks.
Only the frame's normal fallback may supply a primary window. Never
train on the guide or substitute primary breaks for independent ones.
Use the same axis for domain cuts, branch mapping and viewport inversion.

For a converted secondary axis with `UnitTransform::Affine`, apply the
inverse `(value - offset) / scale` after source affines and before the
actual primary mapping. Use primary units for the scale domain, breaks,
branch, direction and window. Do not derive a new range from tick labels.
Carry the signed division through derivatives and interval bounds. For
crossing tests clear the denominators exactly, preserving the sign even
for negative scales; rounding the reciprocal into the source matrix can
move a boundary into a gap.

For `UnitTransform::Reciprocal`, let `u` be the selected component
after source affines. Apply `q = c/u` before the actual primary scale.
The primary display window must still pass ordinary converted-axis
validation. It does not restrict the source to just one arm. Intersect
each command with the strict denominator half-spaces `u < 0` and
`u > 0`, jointly for both axes when needed. Exclude even an isolated
zero or a zero at a join or seam. A command on the pole contributes
no travel. Merge the surviving intervals in **source parameter order**,
independent of the signs of `c`, `u` or the page direction.

On each arm compare to a reachable primary level `L` by the exact
sign of `sign(u) * (c - L*u)`, never by a rounded `c/L`. A level on
the opposite arm or at zero has a constant comparison sign. Apply
these tests to primary domain limits, open breaks, SymLog thresholds
and inverted panel edges. For log and logit retain only the arm with
`q > 0`; logit also requires `q < 1`. Bound `q` and `q' = -q u'/u`
through the derivative chain before scaling. For mixed viewport rows
use the proved one-sided infinite limit at a pole. A selected arm
ending there has unbounded length and must identify the original
contour, command, component and parameter. Finite arms, including
ones obtained by explicit viewport clipping, remain selectable.

Reject unbounded `Function` inverses on used path components. Pointwise
validation of callbacks cannot supply continuous bounds.

On a broken data axis, intersect the source in the scale's input units
with every raw open break strip. Use exact binary signs for lines and
Bézier controls, Bernstein root isolation and exact repeated-root tests.
For directed arcs solve the transformed sinusoid at each edge, including
every turn; compare squared amplitude exactly to distinguish contact.
Only odd interior roots toggle membership. Union the removed parameter
intervals across both used axes. Contacts on the retained side do not
split a part; isolated boundary points do not create one. A boundary
segment itself is retained. Apply this also to connectors and `Close`.

On used Log10 and general log inputs retain only `x > 0`; on logit
retain only `0 < x < 1`. Intersect these strict domains in the same
units, together with both axes' open strips. Unlike a break edge, a
pole excludes even a single parameter: remove double roots, arc contacts
on every turn and invalid command endpoints, including the closing seam.
An even contact does not toggle the incident side. Discard wholly invalid
travel and boundary-coincident commands. A positive parameter interval
ending at a pole still counts as a part. Selecting it for full measurement
fails with the original contour, command, parameter and unbounded domain
endpoint. Never truncate it at an epsilon or the ordinary clip. Finite
parts elsewhere (including beyond a break) remain independently usable.

Round line crossing coordinates from the exact barycentric ratio, not
from the rounded ordering parameter. For polynomial crossings use the
same nearest-even binary64 ordering parameter for exact ratios and
Bernstein isolation. Bisect to an exact root or adjacent parameters and
resolve the last half-cell by exact signs. Distinct adjacent parameters
still bound a real run; use incident boundary values to identify its
scale branches even when no interior parameter is representable.

When unioning open strips, equal rounded parameters alone do not prove
contact. Compare line ratios exactly. For Béziers require a common
factor of the two relevant crossing or contact polynomials in this rounding
cell. For overlapping arc enclosures require the same directed solution
on the unit circle. Diagnose distinct crossings that cannot be separated
at this resolution rather than bridging or deleting a short run.

Bound arc phase error using the chord to an interval sine/cosine
enclosure; allow the same 4096-radian argument range as for
parametrically projected arcs. Check
the selected cut's position enclosure through the actual scale branch
against the 1e-7 CSS px target. Fail on unresolved crossings or precision
loss; there is no cumulative crossing or subdivision quota.

Number maximal retained runs by first encounter. For a cut closed contour
join the last and first runs through a retained seam, traversing the tail
then the head as one open run. Only an uncut closed contour can wrap.
`PathTextMetrics::part()` reports the selected run and `source_contour()`
its original contour. Diagnostics use original command indices. Fit,
offsets, frozen stations, decoration and picking use just that run. Map
it with the panel's actual `PiecewiseBreakMap` scaled and output intervals,
including outer extrapolation, axis reversal and subsequent CSS affines.
Neither excluded travel nor the display gap contributes length.

`PathText::visible_only(true)` explicitly changes the measurement domain.
The guide snapshot stores this flag (default `false`). On each continuous
projection branch intersect the **centerline** with the closed CSS panel
rectangle, before collecting maximal runs in original contour and command
order. Keep travel along a panel edge and through interior contacts;
isolated points consume no part. Apply the same retained-seam rule as for
breaks. Only then select `part`, reverse travel and construct and measure
the displaced baseline Q. A finite visible interval may thus be selected
on a guide with an infinite end. This does not trim Q or the text advance
to the panel. Ordinary ink clipping still follows placement. Editing the
source path repeats selection; frozen output reuses the original stations.

Use each branch's actual CSS rows including reversal, output gaps and
post-affines. For a mixed affine row compose the binary coefficients
exactly. For a row with one varying scale input, pull each edge back
through the increasing built-in scale, reversing the half-space for a
negative coefficient. A constant input of a mixed row must be proved
constant over the source. Equal inputs to identical scales with opposite
weights cancel exactly; retain coincident travel along a panel edge.
For two reciprocal inputs `a/u` and `b/v`, prove equality on the
open arms by testing that `b*u - a*v` vanishes on the command.
Do not substitute a scientific data window or a control hull.

Intersect the resulting half-spaces on the original command using the
same crossing proofs as for breaks. Prefer a declared axis limit that
maps exactly to the requested edge. If the inverse does not round-trip,
bracket it with adjacent binary64 inputs using the actual forward map.
Require matching half-space intervals, separable crossings and a bound
on **both** CSS coordinates of each retained cut, including the spread
of the two solutions. Reject an unresolved inverse, ordering or position
at the existing 1e-7 CSS px precision.

For a nonlinear CSS row mixing **two varying inputs**, first intersect
the independently invertible rows. Work on the remaining original
parameter intervals of each break branch, splitting at the same SymLog
events as for integration. Bound the projected position by the monotone
scale images and the CSS affine, intersected with a mean-value enclosure
using the analytic one-sided velocity on that cell. Use infinite scale
limits at open domain ends: a whole tail can be proved outside without
placing a fictitious endpoint.

Discard or accept whole intervals only by enclosure or proved monotonicity.
Subdivide ambiguous intervals until each possible crossing has a single
incident edge and a strict derivative sign. Join contiguous monotonicity
proofs across artificial splits before isolating a root. At an incident
boundary, a rounded CSS coordinate alone cannot certify equality: verify
the source inputs and evaluate the final affine with exact binary products.
For opposite signs contract the root bracket by interval Newton and
directed bisection. Retain the parameter enclosure for the same two-axis
CSS position check as other cuts. Only actual exits separate runs; an
internal subdivision or a change of smooth branch consumes no part.
Report unresolved contacts, inseparable crossings, unbounded pole tails
or position loss with the part, source command and parameter interval.
Use the existing binary64 resolution, cancellation and capacity checks,
without a cumulative panel or crossing quota.

For SymLog, `±linthresh` are **integration boundaries within a run**.
Intersect both scale inputs after source affines and unit inverses
with the thresholds on the original command. Use the same root and
coincidence proofs as for open strips. Restrict to the selected run
before projecting. At a break edge use only the retained side;
simultaneous crossings change both branches at one position. Even
contacts stay on the incident branch and a coordinate identically on
a threshold has zero derivative.
Thresholds do not consume part numbers, break a closed seam or add gaps.

For `h = linthresh`, use derivative `linscale / (1 - 1/base) / h` on
the central branch and `1 / (|x| ln(base))` on the outer branches,
including the respective one-sided endpoint values. Carry the branch
through quadrature, inversion, offset and decoration. Evaluate positions
with the continuous scale itself. Compare **normalized CSS directions
after the final affine**, not speeds. A directional corner has no unique
tangent there, cannot carry a nonzero normal offset and cannot be
straddled by a continuous decoration. Equal limiting directions permit
all three subject to the existing regularity tests. A proven monotone
axis line needs no derivative integration, even across both thresholds.

Before nonlinear projection, test Bézier control-edge collinearity with
exact binary determinants. A collinear quadratic or cubic is a sequence
of monotone **source** lines. Split at simple interior roots of the scalar
velocity, retaining every traversal. Endpoint stops and double roots
change speed only. Project each traversal through the full chain.
Only when one scale input is provably constant along a source line after
the pre-affines, and both scale domains and branches are established,
may that line use its exact straight image. The varying component is
monotone; CSS affines preserve the segment and its endpoint order.

After `reverse`, for unit travel direction `(tx, ty)` in page CSS pixels,
the left offset baseline is `Q = P + normal_offset * (ty, -tx)`. A
nonzero offset requires smooth joins and a regular, orientation-preserving
offset. On a smooth interval its length is the projected curve
length plus the signed offset times the unwrapped change in tangent angle.
Invert this length to place each unit; never interpolate the parameter by
the distance fraction. Numerical length and inversion target 1e-7 CSS px
per regular piece before canonical placement rounding.

For native cubic velocity with Bernstein controls `A,B,C`, bound
`cross(P',P'')` using its quadratic controls `2 A×B, A×C, 2 B×C`.
At a simple endpoint stop factor `P'=h V`, with `h=t` or `1-t`.
Use `V/|V|` for the one-sided tangent and `w=cross(V,V')/|V|²` for
the angular rate. The parallel speed is `h|V|+d*w`: it can be strictly
positive where the source stops. Use the same factorization for interval
derivatives. A reversed or singular parallel is not a regular offset.

For a required midpoint tangent, the inverse-length target is not a
neighbourhood of a vertex. A station resolved strictly inside an edge
uses that edge's direction, however close the join. Account for pen
arithmetic, reflection, lap reduction and the uncertainty of lengths
actually used to locate the station relative to the join. When the
station is at a join or cannot be separated from it, compare the two
limiting unit directions there. Different directions make the tangent
unavailable; a smooth join must not fail because the curve has turned
between an interior sample and the join.

Use the same edge selection for the reading start, midpoint frames and
Clip ports. A centred pixel anchor gives the pen midpoint directly.
Retain the sign of any resolvable displacement from a join through
reflection and lap reduction, even when the rounded distance equals the
join. A whole-turn allowance applies to travel width, not cut position.

An exactly representable native line length incurs no measurement
uncertainty, regardless of direction. At a join of native affine lines,
require collinearity and the same direction before normalization.
Artificial subdivisions of a smooth curve are not new line commands.

For parametrically projected segments, propagate interval Taylor
coefficients through order four. Write page velocity as `P'=f V`, with
`f=1` except at a source cubic with the endpoint factor `t` or `1-t`
above. Apply the projection Jacobian to the reduced direction field
while evaluating scale factors at the true source coordinates. Clipping
and chord error still use the actual position and velocity derivatives.
Require the box of `V` to exclude zero and, for nonzero signed source
offset `d`, require `f |V|³ + d cross(V,V') > 0` throughout a panel.
Use `V` for turning and normals, but `speed=f |V|` for all source
travel and `f V` for the position term of decoration derivatives.
For parameter width `h`, bound the Simpson truncation error
by `h⁵ sup |speed''''| / 2880`. Allocate `2.5e-8 * h` CSS px per panel
on the unit source interval. When SymLog cuts reparameterize a retained
piece, multiply this allowance by the cell's share of the original
parameter span. The same bound covers partial panels during
inverse bisection. Evaluate the original projection and tangent at the
recovered parameter. Accumulate panel lengths with compensation. Domain
and quadrature subdivision have no cumulative panel limit. Check
cancellation and allocation, and reject singular or unresolved mandatory
endpoints before refining towards them. Stop at unit parameter width
`2⁻⁵²`: splitting further would require Simpson quarter points closer
than the binary64 spacing immediately below 1. Apply that resolution
in either direction. Reject accumulated stations whose binary64 spacing
exceeds 1e-7 CSS px. Allow 64 inverse iterations. Parametric arcs
require `|start| + |sweep| <= 4096` radians. Fail with a parameter interval
if a bound cannot be established. These are numerical targets, not a
correct-rounding guarantee for floating-point transforms or transcendental
functions. Reject unresolved station coordinates (1e-7 CSS px) and point
velocity enclosures wider than 1e-10 of the speed.

For part length `L` and selected advance `A`, `text::PathAlign::Start` (default),
`Center` and `End` choose `f = 0, 1/2, 1`. The occupied interval starts
at `s - f*A`, where `s` defaults to `f*L`. `at` accepts CSS pixels or
`text::PathStation::Fraction` of `L`. Require `0 <= s <= L` even on a loop.
To fit an open part require `s - f*A >= 0` and `s + (1-f)*A <= L`. The available
advance is therefore `L-s`, `2*min(s,L-s)` or `s`, respectively. A closed
part allows one seam crossing and at most `L` of travel. Use the actual
selected parallel `Q` after cuts, reversal and offset for both the assignment
and final samples. `upright(true)` turns a leftward
reading direction around the same middle station without changing `Q`.

By default use one naturally laid-out line on the selected part, even
when more parts are available. Never infer a baseline for a mandatory
second line.

`PathText::line_parts(parts)` sets `PathTextGuide.line_parts` (default
`None`). Require exactly one zero-based continuous part number per
mandatory line of the shared unwrapped text plan, in logical line order.
CRLF counts as one break. Preserve leading, interior and trailing empty
lines. A stack of rows inside a formula remains one inline object;
discretionary math breaks and ordinary soft breaks do not create lines.
Keep paragraph direction, styled runs and source spans from that plan.

Use the same explicit or referenced carrier throughout each placement.
Stay within its original connection group or record. Number parts after the usual
domain, axis and optional panel cuts. Indices may skip, revisit or precede
an earlier assignment. Measure each selected part's actual `Q` and apply
station, alignment, reversal, offset and upright independently. An empty
line requires a valid part and station, retains its logical height and
zero-length baseline, and has no units, ink or stroke reservation.

Reject an empty list, a line-count mismatch, a missing or invalid
assigned part, a nonzero `part`, continuation
or a terminal action other than Error, Hide or Clip. Never spill into another part.

Fit all mandatory lines of one member at one block size. Try the preferred
size clamped to the permitted interval first. At each size require **every**
rounded logical advance, including whitespace, to fit its own available
travel rounded down to quanta. Never pool capacities. Intersect exact affine
advance bounds across the lines. Preserve fixed px contributions and
remeasure size-dependent constructions with the original prepared text
and the same metric-cell certificate for the whole trial. Reuse the
ordered assignments across sizes; a cached fit requires the full vector
of capacities, not just the first or tightest part.

Intersect the `TextBounds` and explicit `TextEllipsis` line caps for both
original and shortened text, counting blanks. The ellipsis cap defaults
to one; `max_lines(None)` removes only that extra cap.
Exceeding it is a spatial miss for Error or Hide and an error for Clip.
Never drop a line or combine text across a mandatory break. Even a
zero cap or an overlong first pen requires validation of the entire source
and every mapped part, including the stations and required tangents.
On a spatial Hide, hide all lines of the member and release
all its gaps together, retaining the hidden occurrence at the applicable
floor. Font, shaping, projection and placement errors remain fatal.

Apply the complete and marked size passes below to the whole member.
At every size measure the original block first. With explicit ellipsis,
shorten only overlong mandatory lines, independently on each assigned
`Q`. Use the shared whole-grapheme candidates in the original paragraph's
base direction, including for physical Left and Right. Use that line's
measured endpoint weights for Middle. Preserve retained controls, styles
and inline pieces. Admit the marker only when reached; it cannot introduce
a mandatory break. Require a nonempty display for **each** overlong line,
even with an empty marker.

Keep the original break bytes, blank lines and fitting lines. Select each
replacement without retrying unrelated lines or taking a product of views.
Certify the original and reached view decisions together. A floor proof
for one failed line must exclude both its original and its permitted views.
If any replacement fails, discard all replacements for that trial. After
exhaustion apply the terminal action to the original block.

With `repeat_groups(true)`, apply the same list independently to every
eligible original group of the referenced native polyline, Line or LinePath.
Validate the effective text after group edits, including its mandatory line
count and line cap. Share the unplaced plan for unchanged text. Reuse each
prepared route and measure a selected part only once even if revisited.
Part zero, source contours, travel direction and capacities belong to that
group alone. Report a missing part with the panel, original group, logical
line (one-based) and part number. This applies even to a blank line.
Merge gaps from painted visits on the same group and part only; leave
unvisited parts and blank-only visits intact.
Independent members fit locally. For Uniform use the same role, interval
intersection and common-size program as single pens below. Exclude locally
hidden members. Each joint trial must satisfy all the line assignments of
every participant. Reselect views from each edited original at the joint
size. A locally clipped member constrains the common interval and proves
that no joint fit exists. At the common floor retain other members'
complete or permitted abbreviated displays and apply Error, Hide or Clip
to remaining misses without regrouping.

For terminal Clip use the complete original text at the permitted floor
(common floor for Uniform). Preserve all mandatory breaks and assignments.
Do not compress advances or introduce soft breaks. Compare each final
pen with its own capacity. Apply the travel mask below only to overlong
lines, leaving overhanging ink on fitting lines intact, even on another
visit to the same part. Reserve gaps from the final occupied intervals.

`PathText::continue_parts(true)` sets
`PathTextGuide.continue_parts` (default `false`) for an explicit `Path2D`
or a referenced carrier. Stay within the selected member for the
entire paragraph: a new native contour, missing vertex or axis
break can start a part; another connection group, record, installation
or panel cannot. For scientific lines use the same prepared connector
operands as single-part placement, without invoking projection callbacks.
Start at `part(k)` and consume successive continuous parts in
declaration order, one nonempty shaped line per used part. Retain both
the run ordinal and the original contour index. Stop when the paragraph
ends. Never charge distance across a discontinuity, skip a short part,
or repeat the last part. Reverse changes travel within each part only.
Reapply offset, alignment, station and upright independently to each line.

With `repeat_groups(true)`, start the complete effective paragraph at
`part(k)` independently for each original connection key in this
installation and panel. Share only the unchanged paragraph analysis.
Each member chooses its breaks using its own successive `Q` capacities
and stops when its text ends. Members can have different
sizes, line counts and stroke reservations. Spare travel in another
group cannot complete an exhausted route.

Continuation requires one paragraph with Error, Hide or Clip overflow.
Complete text and explicit ellipsis support Independent and Uniform
fitting, including on repeated labels. Reject mandatory breaks,
other terminal actions and separate block wrapping instructions. Use the
shared paragraph analysis and legal grapheme-aligned break opportunities.
Use the same prefix proposal, contextual trial, retreat and extension
rules as rectangular reflow, but test each trial's **rounded logical
advance** against that part's available travel rounded down to quanta.
Include leading and trailing whitespace and any selected soft hyphen;
ignore ink overhangs. Keep the paragraph bidi levels, line-specific visual
order, original source spans and inline styles.

Try the preferred size clamped to the permitted interval first. Each size
trial starts at the first byte with the original prepared fonts and
chooses every line anew at one size. Reuse measured capacities in order;
request the next part only for a still viable unfinished trial. Do not
resolve or project the route again. A smaller size can admit an extra
word early and strand a longer word on a short later part. Neither
endpoint failure proves exhaustion. Use the certified metric cell search:
for affine pens the exact comparisons of proposal and rounded contextual
advance with their assigned capacity suffice. Track internal metric
roundings for size-dependent constructions.

For continuation, intersect the `TextBounds` and `TextEllipsis` line caps
for **both** complete and abbreviated trials. The ellipsis cap defaults to
one; `max_lines(None)` removes only that cap. Stop before requesting a part
beyond the limit. Zero admits no view and does not require marker admission;
still validate the original paragraph and starting assignment.

With ellipsis, follow the priority order below. At each marked size visit
the same grapheme views as single-part placement, with the original inline
tree, paragraph direction, controls and marker mapping. Reflow each view
from the starting part using its own legal breaks; neither total travel nor
the last complete trial's lines bound the retained text. Certify all reached
views together, including the source weights used for Middle. A view may
need a previously unreached part or finish earlier. Only its selected lines
own placements and gaps. An empty marker may retain a nonempty view, but
empty or bidi-control-only views cannot place a line.

If no permitted size and display can place the first legal span on each
reached part and finish the paragraph, apply the member's terminal action.
This includes running out of parts after a real start. A missing starting
part, an undefined tangent or any other guide error remains fatal.

For each line traverse the selected visual bidi runs
and inline boxes in pen order. Retain glyph clusters (including ligatures
and combining marks), connected shaping groups and indivisible objects
such as a fraction, paired scripts or `FormulaBox`. A paint change need
not start a new unit. Accumulate the selected design advances and exact
box widths, including kerning and whitespace, rounding the cumulative
boundaries to CSS quanta. Ink bearings and local shifts do not advance the
pen.

For single-part placement without `TextFit`, keep the preferred size.
For local `TextFit`, try the preferred size clamped to the permitted
interval first. On a spatial
miss use the common measured size program down to the inclusive floor.
Compare the complete rounded pen, including leading and trailing spaces,
to the available travel without rounding the assignment up. Reshape with
the original prepared fonts and inline tree. Fixed px runs and graphic
advances keep their sizes; never scale a finished line or trim glyphs to fit.
Size trials do not project the guide or solve stations again.

For single-part placement, `TextOverflow::ellipsis` uses the ordinary
grapheme views, including the original paragraph direction, retained
controls, inline pieces and synthetic marker map. Validate the original
single pen first. Admit a
marker only when reached. Reshape each view at the trial size and compare
its entire advance, including spaces and marker, with this same assignment.
An empty marker can leave a nonempty pen; an empty display cannot be placed.
Intersect the ellipsis and text line caps with one: zero permits no line,
and removing the extra cap never permits a second line. A marker that
cannot fit leaves the terminal action in force. Preserve the original
reading and alt text independently of the selected display.

The default `ContentFirst` exhausts complete sizes before marked views.
`PreferredSizeFirst` tries a marked view at the preferred permitted size
after the complete pen there fails, before shrinking. Without a size
program the only trial size is the preferred size.

For `TextFitGrouping::Uniform`, follow the [native row role](02_RENDERING_CONTRACT.md#display-text)
within one label leaf, installation and actual panel. A single occurrence
uses its local result. Exclude absent, pre-hidden, locally fit-hidden and
Independent members. Intersect the original permitted intervals of the
remaining members after edits. An empty intersection fails even with Hide.
Try their smallest local selection clamped to the common interval. Remeasure
changed sizes with each member's own content and available advance on `Q`.
Search for a complete common size first, allowing each `PreferredSizeFirst`
exception at that member's preference clamped to the common interval.
Then allow all requested abbreviations. At each size derive each member's
view from its original paragraph, never another route's abbreviation.
Apply terminal actions at the common floor only after both passes fail.
Do not regroup after a terminal Hide.

For Uniform continuation the same role, eligibility, permitted intersection,
priority passes and terminal rules apply to whole paragraphs. The clamped
local minimum is only a proposal. Keep the original edited paragraph and
layout even when local selection abbreviated it. At each common size start
at byte zero on each member's own assignments under its own line caps.
Try the original before any permitted views. A local abbreviation can
expand to complete text or take different breaks on more parts. Resume
the original route and panel index on demand. Never treat a local line
count as a part limit. Use one joint metric certificate for the reached
decisions, including when opposite endpoints fail on different members.
If no common size succeeds, keep complete or abbreviated fits at the
shared floor and apply Error, Hide or Clip to each remaining miss there.
A local Clip constrains the intersection and proves a joint fit impossible.
Defer its terminal reflow until the common floor is known.

As for native rows, check explicit `distinct(true)` against earlier
surviving displays of the same repeated leaf in actual route order,
including independently sized members. Compare the final display string
without bidi controls, regardless of the selected soft breaks.
For `line_parts` compare the ordered sequence of displayed lines, including
empty entries. CR, LF, CRLF and the other mandatory separators at the same
boundary are equivalent; moving the boundary changes the display.
The later member's failure policy determines error or hiding. Clip retains
the selected display; a duplicate alone is not a spatial miss. Freeze
the final view and size before stationing and reserving its gap.

Omitted overflow and `TextOverflow::complete()` fail on exhaustion.
Only an explicit Hide action, via `TextOverflow::hide()` or the failure
policy of `TextOverflow::ellipsis`, converts that miss to a frozen hidden
occurrence under its original owner and group, with no placement or gap.
Invalid stations, a missing starting part, unbounded parts and errors in
projection, fonts, shaping or placement remain fatal. Reject mandatory
breaks without `line_parts`, negative unit advances, Visible, wrapping
and conflicting block layout.

On a real single-part travel miss, `TextOverflow::clip()` and terminal
`TextFailure::Clip` after explicit ellipsis keep the **complete original
pen** at the permitted floor (the fixed size without fitting). A local
Clip participates in Uniform but does not count as a fitting trial.
Use the common floor for a joint miss. A zero line cap still admits no
placement. A successful complete or marked pen has no overflow clip.

For continuation, only after complete and requested abbreviated trials
fail, restart the original paragraph at byte zero at the applicable floor.
Apply both line caps. Select the usual legal breaks on successive
parts; if even the first legal span fails, keep that span and continue
from its end. The final part (route exhaustion or line limit) takes the
entire remaining suffix as one pen. Request another part only when text
remains and the cap allows it. An invalid next part is not exhaustion.
Clip only lines whose full advance exceeds their own capacity. Fitting
lines retain their overhang. A zero cap still admits no placement.

On an open part terminal Clip uses the travel window `[0,L]`. On a closed
part open exactly one turn at the alignment cut: the **unwrapped** window
is `[s-f*L, s+(1-f)*L]`. Its endpoints are the same occurrence on the
directed offset curve, independent of the original `MoveTo`. Use the
outgoing tangent for the start and the incoming tangent for the end.
At a corner they may differ. Reverse swaps and negates them. Reduce
stations modulo `L` only to look up geometry **inside** this window.
Keep the guide closed in metrics and report the unwrapped window. A
reporting midpoint at a vertex uses the outgoing tangent; a rigid unit
or upright choice requiring an undefined interior tangent still fails.

Keep the original pen interval `[s-f*A, s+(1-f)*A]`. Use the **unclipped**
pen midpoint for the whole-label upright choice. Place each rigid unit
at its own full midpoint. For a midpoint outside the window, extend
only the pen frame by the signed excess along the one-sided endpoint
tangent. Never recenter the visible remainder or extend the guide.
Clamp both endpoints of each occupied station interval to the window for
reporting and gaps. Sample the occupied start, middle and end on the
actual part. Keep full advances, page pen segments, local line metrics
and pre-clip ink. Visual ancestor clips further restrict visible ink.

In rigid mode, at each window end intersect ink with the inward half-plane normal to
travel there. Apply it only to the incident visit: from the port to
the unit's station, projection along the port tangent must remain forward.
Check the intervening primitives, not just the two tangents. A reversal
or transverse branch ends that visit, even if a later lap has exactly
the same position and direction. If a crossing unit itself spans a turn
that prevents assigning a required cut, report the ambiguous interval.
On a straight guide the two cuts apply to the entire line. Test displaced
ink, including overhang, shifts, rules and inline graphics, even for a
unit whose occupied interval has collapsed. Cuts can pass through a
single glyph. Never bridge a break or move overflow to another pass.

Choose the interval `[s0,s1]` and upright direction once. In the default
rigid mode, for pen interval
`[a,b]` use stations `[s0+a,s0+b]`, or `[s1-b,s1-a]` when flipped. Place
the pen midpoint on `Q` at that interval's middle and rotate all associated
glyphs, box rules, shifts and image viewports together by the local reading
direction. Neither reverse nor upright reverses the source or repeats bidi.
A missing unit tangent fails placement. A straight carrier retains the
ordinary unsplit line and its rectangular decorations.

On a curved carrier, prose underlines and strikes are continuous filled
bands, even for one cluster or a span consisting only of spaces. Use the
selected rule's displaced horizontal interval as `[a,b]` above. At each
station, the two sides are `Q + y*N_read` for the selected bottom and top
in the y-up line frame. `N_read` is left of the final reading tangent.
Both sides use the same parameter cuts from arc length on `Q`, regardless
of their own lengths. This applies the local shift, reverse and upright
choice once. Contiguous matching paint and vertical extents coalesce
across shaping boundaries. Preserve changes of color and opacity.

Use normal end caps, with no cap at a smooth closed seam. A full loop has
oppositely wound boundaries. Never span a `MoveTo`. Under terminal Clip,
intersect each displaced band interval with the unwrapped window before
tracing its sides. Continue across the original smooth seam. A full
band rejoins at a smooth cut; otherwise cap it along the selected port
normals. Include tangent extensions only in pre-clip ink.
An empty intersection paints nothing. Otherwise a displaced band outside
an open curved part fails placement. An interior corner or a side whose
local offset would collapse or reverse still fails with its station range.
Check both edges: the offset regularity factor is affine in normal distance.
Retain line segments and cubic curves, targeting 1e-6 CSS px for the
parallel edges after station inversion. On native Béziers, subdivide until the
interpolated normal's unit length and perpendicularity are bounded over
the entire piece. On parametric projections, use cubic Hermite edges of
`E = P + d_edge N` with their actual endpoint derivatives. Bound each
component's error by `h⁴ sup |E''''| / 384`, testing the combined norm.
Fail after 24 subdivision levels if the bound cannot be established.

Rust `PathText::bend(true)` sets `PathTextGuide.bend` (default `false`).
Use the selected line's actual quantized pen, including shifts and bearings.
For top-down pen coordinates `(x,y)`, take `s=s0+x` or, when flipped,
`s=s1-x`. Map every glyph contour, counter and rule once to
`Q(s) + y*(-ty,tx)`, where `(tx,ty)` is the **reading** tangent. Retain
the original shaped units, visual paint order, colors and logical reading.
This applies even to a single cluster. A straight guide keeps its exact
affine placement, including a collinear Bézier which stops without
reversing, or a proven axial line under nonlinear projection. On curved
guides use the signed curvature of the offset guide. Continue across smooth
seams and extend overhanging ink along the tangent at an open end. Split
contours at curvature discontinuities, including the closing edge.
Use cubic Hermite interpolation with actual
endpoint derivatives and a fourth-derivative error bound of 1e-7 CSS px.

For Béziers and parametric projections keep the measured edge lengths.
Invert offset travel inside each edge by bracketed Newton iteration.
For velocity
`v=P'`, angular rate `w=cross(v,v')/|v|²` and signed source offset `d`,
the speed on Q is `u=|v|+d*w`. Enclose `k=w/u` and its first three
mileage derivatives by interval Taylor arithmetic, applying `(1/u)d/dt`
over the inverse of the entire pen x range. Reverse the curvature sign
for backward reading. With `N=(-ty,tx)`, use `T'=kN` and `N'=-kT`
to bound the fourth derivative of `Q(x)+yN(x)` along each contour segment.
This includes true inflections. Require `1-k*y>0` throughout the ink.
Refine uncertain bounds locally while the pen segment can still be
bisected in binary64 in both directions and its controls make progress.
Report any unresolved interval.

For nonlinear projections and arcs that do not preserve circles, use the
selected trace after domain, break, branch and optional `visible_only`
cuts. Contiguous quadrature panels on that trace share one smooth map.
Locate a station by their cumulative Q lengths and invert the partial
Simpson length plus signed turning correction within the incident panel.
Use the trace's final CSS velocity and acceleration for the normal and
curvature. Bound their derivatives through the same projection chain over
the panels covering the pen interval, tightening to the inverse endpoints
when necessary. Quadrature boundaries alone do not split the frozen ink.

For terminal Clip on a curved guide, express each line's unwrapped
window in reading pen x using the full pen origin and upright choice.
Intersect each displaced nonzero fill, including counters and rules,
with that strip in pen space before mapping. Use actual Bézier boundaries.
This selects the incident visit even across the original seam, a return
pass or a whole turn inside one cluster. Do not apply page half-planes.
Extend the complete pen and logical box along the one-sided port tangents;
include the affine extrema of discarded ink only in pre-clip page ink.
Only the surviving fill uses the continuous map. A straight guide retains
its ordinary selectable placement and travel clip.

On a curved guide, walk each selected `FormulaBox`'s prepared vector
image in the same canonical paint slot as ordinary text. Use the frozen
SVG geometry and fragment diagnostics in `02_RENDERING_CONTRACT.md`.
Apply the quantized viewport origin (including the pen and shifts) once.
Keep each solid fill and expanded stroke separate, in SVG paint order,
with its own color and opacity. Composite nested opacity groups as groups,
including where their children overlap. Union clip siblings, intersect
the active clips and viewport per paint, then apply the line's terminal
window. Preserve common boundary vertices of contacting paints in pen
space before bending, including contacts introduced by the window.
Use the same frozen fills for replay and for the final repaintable outline
union, which also includes zero-alpha geometry. If preliminary image
support was unknown, measure the resolved pen before terminal clipping
for local ink. Never use a viewport as measured ink.

Bitmaps, gradients, patterns, non-normal blending, masks, filters and
unavailable vector outlines cannot be bent. Diagnose the selected line,
fragment, asset kind and cause and suggest rigid placement or a solid
vector source. A genuinely straight guide needs no image deformation.
Reject unsupported primitives or projections, interior corners and ink
reaching the center of curvature.
Ordinary visual clips apply to the frozen fills. Rendering, picking, page
ink, collision bounds, outline extraction and replay share those fills.
Selectable SVG rejects continuously bent outlines at publication; the same
output supports outlined SVG and PNG.

`TextLineMetrics::path()` returns `text::PathTextMetrics` for a placed path
line. `TextMetrics::path()` is a shorthand only for exactly one line;
otherwise it returns `None`. Lines follow logical text order regardless
of part numbers or page positions. Each reports part, source contour,
length, closure, unwrapped interval, actual page samples of `Q` (start,
middle, end), middle travel tangent and reading flip. Samples do not
define a polyline. `units()` gives `text::PathTextUnit` values in
visual pen order: advance, increasing travel interval, reading tangent and
`page_baseline()` endpoints. For continuously bent text these endpoints
lie on Q, and page logical bounds enclose the mapped line box. Otherwise
each unit has a rigid baseline segment and a transformed logical box.
`TextLineMetrics::page_baseline()` is absent when the line cannot use a
single rigid frame. Local line metrics stay in the selected line frame.
Pre-clip ink and visible bounds use the actual placed marks.

Python `Output.text_metrics(reference)` exposes the same frozen values as
read-only properties. `TextMetrics.path` and `TextLineMetrics.path` return
`text.PathTextMetrics` or `None` under the same single-line and placement
rules. Its `units` is a tuple of `text.PathTextUnit`; samples, intervals,
tangents and pen endpoints are tuples too.

### Path Label Stroke Gaps

`PathText::gap(padding: f64) -> Result<Self>` sets `PathTextGuide.gap`.
The default `None` preserves the stroke. `Some(0.)` clears the full placed
advance on the carrier, including whitespace. Use the selected size's
occupied station interval `[a,b]` after any terminal travel clipping,
never glyph bounds. Both the advance and the finite nonnegative padding
at each end are CSS distances along the actual label baseline `Q`.
Apply `reverse` before the left normal offset as above. Upright reading
does not change the reservation.

For a continued or explicitly line-mapped reference, reserve each painted
line independently after final size, display and distinctness selection. This includes
terminally clipped lines. Discarded trials and hidden members reserve
nothing, even on parts that accepted a prefix.
Use each line's occupied interval and padding on its actual `Q`, then map
back to the corresponding occurrence on `P` before unioning reservations.
Never use a first-line or block width, carry unused padding across a
break, or cut an unconsumed part. A transparent line consumes its part
without reserving stroke. For `visible_only`, retain the source
partition and its ink occurrences during carrier traversal. Extend the
shared panel index only as required by the mapping, a trial or terminal reflow.
Reuse previously measured parallels without repeating carrier projection.

A terminally clipped loop reserves the complete source turn directly,
including with zero padding. Do not infer this from a floating-point
subtraction of unwrapped endpoints or invert the two endpoints separately.

Apply the label's effective visual clips **after** placement. A partial
or empty intersection changes only visible ink. Keep the complete
reservation and padding, the selected part, stations and pre-clip metrics,
including for each edited group occurrence. A fully clipped placement
is not hidden. Explicit hiding or zero effective opacity releases its
reservation. Only `visible_only(true)` requests the panel-rectangle
selection below; a visual clip never selects a baseline.

Require a live reference to `Element::path`, a native polyline, a scientific
Line or LinePath, or one independent segment, directed arc or curvature
connector. Use ordinary record selection for single declarations,
batches and bound templates.
Layer and leaf references to the same original slot share reservations,
whether selected by ID or slot. Apply the panel mask and effective member
transform before measuring.
For Projected connectors use the spline built from the projected endpoints
directly in CSS, including when the endpoint map uses a callback.

For `Element::line_xy` and bound `Element::line`, apply ordinary native
route selection after panel filtering. An explicit key, single-route
shorthand and `repeat_groups(true)` share reservations on the same
connection in that panel. Repetition visits only retained original keys.
Shape each effective label after its group edits, sharing the unedited
plan. A hidden member or a fully transparent placement removes no stroke;
transparent text still has placement metrics. Missing vertices keep their
ordinary contour breaks and do not reset the connection identity.

For primary and installed scientific Line and LinePath, apply the same
group selection and reservation rules to the real panel routes. Consume
the projected connectors in their selected order, including custom
subdivisions and break fragments. Paint changes do not start a new part.
Keep `source_contour` zero and number full or panel-visible parts as for
ordinary labels. The same measured interval applies to solid and dashed
strokes with any public cap, join and miter limit. Spaces in a dash pattern
count toward label travel. A change of pen starts a new dash phase, never
a new label baseline. Pass edge occurrences and fractions to paint so
each pen can map the cuts onto its own quantized endpoints.

For both native and scientific dashes the effective gap paint occupies
the original spaces. It uses the same merged label reservations as
the main color. Neither the extra paint nor changes in its alpha
introduce another placement or reset label travel. Resolve gradient
frames and pattern phase on the original drawing operation, independently
of the selected part, offset baseline and visible window.

Carrier path effects do not introduce label runs. Measure and position
the label once on its ordinary guide, even when the effect list omits
`Normal`. A pass's CSS translation moves the ink and its cuts together;
it does not move the guide, select another visible window, or change
the station interval. Use the same reservation for every stroke pass.
For each native member or scientific connector with an actual reservation,
require a stroke in at least one effective pass. A fill-only list does
not qualify even if the carrier declares a base pen. A replacement stroke
can occur before or after a fill-only pass. Check the uncut operation:
full coverage is valid. Hidden members and labels that reserve no travel
impose no such requirement.

Require the same certified continuous projection of the centreline as
ordinary placement. This includes logarithmic, Logit, SymLog and Asinh
scales, affine and reciprocal secondary units,
mixed CSS rows and axis breaks. Apply the same domain, one-sided branch,
regularity, inversion and precision checks to the selected baseline.

By default select `part` as for an ordinary full label. With domain or break
selection, combine both axes' exclusions and join retained seams before
numbering maximal runs. Empty or wholly excluded contours contribute no
run. Without domain or break selection, retain original contour ordinals,
including empty contours whose selection fails for lack of a tangent.
`source_contour` identifies the original contour, not the pen-down run.
A real short run keeps its ordinal even if the advance cannot fit.

An infinite arm occupies one part even if figure clipping yields no ink
or several subpaths. Selecting it must report the original unbounded
endpoint. Never promote a clipped fragment to a finite label baseline.
Other finite parts retain their complete off-panel travel.

With `visible_only(true)`, apply the ordinary panel intersection above
to `P` before numbering parts, reversing travel or constructing `Q`.
This can expose a measurable part of an infinite arm. Use the actual
panel rectangle independently of the carrier clip or figure window.
Neither the displaced line nor its padding is clipped a second time.
Clamp padding to this selected traversal even if the same pen leaves
and re-enters the panel, or the selected traversal crosses its old seam.

Select the run before constructing `Q`. Clamp padded intervals on open
parts, including a joined tail and head with open break ends. Padding
cannot continue on another run. On an uninterrupted `Close` loop the lap
includes the line from the last point to the first, if nonzero.
Wrap both the occupied interval and its padding across the seam. If
padding at each end is at least half the remaining lap, reserve the
whole run without adding the padding or iterating over turns.
Otherwise split at the seam into at most two intervals. For reverse
travel reflect each bounded interval `[u,v]` to `[L-v,L-u]` in source
order, where `L` is the length of `Q`. Keep metrics unwrapped.

Invert each boundary on `Q` as for placement. Measure the original
projected stroke `P` at that same parameter on the same occurrence of
the source segment. Regularity subdivision can differ between offsets:
match parameter domains, not internal edge numbers. Neither equal
distances nor a ratio of whole lengths gives this correspondence in
general. Reject unresolved or degenerate offsets as for ordinary labels.

Take the union on `P` per carrier leaf, original record slot or connection
key where applicable, actual panel and native pen-down across all offsets,
selection domains and both travel directions.
Match restricted parameters within the same source occurrence, retaining
the original domains of smooth cells. Multiple visible parts may share
one pen with a full label. No other part needs a valid text tangent.
Open and closed contours may coexist in one path. Hidden placements and
zero-opacity branches contribute nothing. A cut may span a vertex but
must leave other visits to the same point, other contours and other
declarations intact.
It never changes the centreline, scale training, part numbering or text
metrics. See the [rendering contract](02_RENDERING_CONTRACT.md) for stroke
phase, clipping and extraction.

A reservation can cross lines, quadratic and cubic
Béziers, directed arcs and their implicit connectors. For solid strokes
invert both cuts on the measured continuous part, including its internal
subdivisions. Restrict affine polynomials at those parameters. A proven
straight traversal may use its exact monotone lines. Follow an arc's
unwrapped parameter through the effective projection, with the 4096 radian
angle bound above. Never measure the ink approximation or search
for a spatially nearest cut. Coincident endpoints do not imply `Close`.

For native carriers support solid and spatial paints with any cap and join,
subject to the [rendering contract](02_RENDERING_CONTRACT.md) for
degenerate object boxes and compound curved dashes.
For projecting dash caps, require linear paint commands on each
partially reserved contour. For outlined dashes map each reservation
by occurrence and parameter to the owning painted edge, including
the closing edge and the original chords of a nonlinear projection.
Only placement uses continuous label travel; consume dash travel on
the serialized paint vertices.
Identify surviving original ends by occurrence, not by a coordinate
match. Neither end of a cut closed loop is an original cap.
For butt dashes on actual curves, including translucent compound strokes,
use measured CSS stations as off intervals in the original traversal's
dash sequence. The same rule applies to opaque butt dashes on closed
contours and panel selections. Native dash measurement can place a
station differently on the curve; it cannot
change the placement, metrics or reservation. Reject explicit guides,
other carrier kinds, unbounded centreline callbacks, repetition outside
grouped polylines and scientific lines, and unsupported paint combinations.

### Inline Mathematics And Paired Scripts

`Text::math`, explicit math imports and Presentation MathML use the same
parsed expression and box planner. Retain the original leaf syntax, spelling,
macro scope and token map. An atom's shaped clusters address its selected
display string, with a map back to the expression. A literal U+FFFC is not an
authored box. Only a typed inline object selects box layout.

A formula participates in paragraph order as an isolated object. Its
`MathDirection` defaults to `LeftToRight`, independent of the paragraph's
`TextDirection`. An explicit `RightToLeft` request belongs to the formula
leaf. A Presentation MathML root can set the same direction with `dir="rtl"`
or `dir="ltr"`. Preserve logical source order, semantic readings and token
identities in both directions.

In right-to-left math, lay out each selected row from the right. For example,
the visual order of `12<345` from the left is `345>12`. Keep the digits of
a number together in reading order, including the decimal separator. Preserve
function names and use prose shaping and bidi inside `\text`. Select the
actual mirrored operator and delimiter glyphs once, before choosing stretch
variants or parts. Never reflect a finished line or glyph outline.

Attach trailing mathematical scripts on the left in right-to-left math,
using the attachment side's actual metrics. Physical slots on ordinary
`TextRun::scripts` retain their named sides. Lay out matrix columns and
their separators from the starting edge, keeping row order, cell identities
and shared alignment boundaries. Neither the row order of a wrapped formula
nor the vertical roles of numerator and denominator change.

Keep the unbreakable contents of a fraction or paired script together during
wrapping and elision. Add an object's own pen advance to its surrounding line,
not the sum of its visible glyph advances. Its positioned ink and rules enter
the line's ink union. A phantom keeps its dimensions without painting; a
lapping box can have ink with zero advance.

An explicit `math_family` selects the ordered mathematical stack; omission
inherits the surrounding family request. The primary mathematical face supplies
level scales, axis and rule metrics. The selected glyph's own face supplies
italic correction and corner kern tables. An encoded mathematical letter
retains its character; an ordinary variable needs a real mathematical glyph
or native slanted face. A missing double-struck character cannot be replaced
with its plain Latin counterpart. Preserve the distinction between mathematical
minus and text hyphen and between implicit atom spacing and authored space.
There are 18 mu per current em and 72.27 TeX pt or 72 bp per 96 CSS pixels.

Script and script-script percentages both refer to the base size. Without
MATH constants the factors are 0.71 and 0.5041. Each side of paired scripts
reserves the wider corrected attachment, including the applicable side
spacing. Place upper and lower scripts independently and respect their minimum
gap. Large operators distinguish side scripts from limits above and below;
the expression's level and explicit limits instruction determine the choice.

Center a fraction rule on the math axis, with independently measured numerator
and denominator clearance. Without MATH constants use half the available
x-height for the axis and a positive underline thickness for the default rule.
A requested visible rule needs representable positive thickness and width.
An explicitly ruleless stack is a separate layout choice. Missing metrics or
unusable required glyphs are errors, not reasons to hide or abbreviate content.

A stretchable symbol keeps its admitted face. Use the directional MATH
construction for its base glyph: compare the target in that face's design
units with the declared variant lengths, choosing the shortest sufficient
one. If no variant suffices, assemble bottom to top or left to right. Repeat
extenders symmetrically. Each joint must advance and overlap by at least
`MinConnectorOverlap` and at most the available connectors. Keep the base
glyph, variant or part index, offsets, overlaps and actual glyphs. A part
need not have its own character mapping. A missing outline, invalid joint
or insufficient stretch is an error for the required construction.

Center delimiters on the math axis. Size the sides and visible middles from
the same enclosed material; a script on a middle belongs to that delimiter.
An invisible side contributes no ink or advance. A vertical assembly takes
one horizontal advance. Align the radical sign with its rule, allowing
clearance above the radicand and using the degree's own scale, kern and
raise. Account for overhangs in bars and wide decorations. A short accent
uses the actual glyph's attachment where available. These glyphs and rules
participate in measurement and elision with their owner.

A matrix, alignment environment or explicit stack of formula rows occupies
one object on the surrounding line. Preserve authored empty cells and their
source positions. An omitted tail has no extra nodes; a declared `alignedat`
pair count limits input and does not create empty columns. An `array` column
specification, in contrast, establishes physical columns and rule positions.

For each trial, take the maximum advance in each column, align each cell
within that width, and give each row one baseline using its maximum ascent
and descent. An alignment pair meets its neighbor at a common column
boundary. Never pad the data with space glyphs. Center a matrix on the math
axis and size its fences for the whole stack. Compact matrices and
`substack` use script size unless already in a smaller style. Keep the
actual cell origins and advances, and draw each requested separator as a
distinct rule spanning the rows. Only ruled arrays require separator
thickness.

A math run defaults to `MathBreaks::Explicit`. An outer `\allowbreak` makes
a possible line end. `Relations`, `Binary` and `RelationsAndBinary` also
permit cuts after the corresponding outer operators. A unary sign does not
introduce a binary cut. `TextWrapping::NoSoftWrap` disables these opportunities.
Keep grouping, function arguments, paired delimiters, radicals, fractions,
scripts and grids intact.

Check the expanded mathematical content against extended grapheme boundaries
before handing any cuts to line breaking or elision. A discretionary command
has no glyph, spacing or semantic content of its own. An unused cut must
not change the shaping of a ligature, variation sequence or accented base.
A selected line interval inherits the active math level and uses its own
shaped extents. Retain the original formula leaf, AST interval and source
mapping. Consecutive pieces on one line share a single bidi object so the
surrounding paragraph cannot reverse their internal order.

### Controls And Legal Endpoints

Mandatory separators/bidi controls affect algorithms without standalone painted
glyphs. ZWJ/ZWNJ, variation selectors/default-ignorables remain in shaping/source
mapping; absent standalone cmap is not missing visible text. Associate controls
with relevant surrounding run or primary face in an otherwise empty run. The
shaper suppresses nonpainting control glyphs. Selected U+00AD break paints declared
U+002D with original source mapping; otherwise it paints nothing. Tabs and
unsupported C0/C1 other than named mandatory separators reject; no implicit tab
policy. Ordinary visible scalars/marks require coverage and valid shaped glyphs.

Legal endpoints are UAX#14 opportunities between UAX#29 graphemes plus paragraph
end. No proposal crosses mandatory breaks. No emergency identifier/grapheme split,
implicit rotation, font shrink, omission or general ellipsis is allowed. Explicit
TextLayout orientation uses the same legal breaks and measured source plans.

Explicit ellipsis analyzes/admit the original first, then visits a source-bounded
sequence of complete-grapheme displays. Middle chooses retained endpoint lengths
by measured source glyph advances rather than equal byte/character counts.
Paragraph base direction and omitted embedding/isolate controls remain contextual
inputs; requested Auto/LTR/RTL also belongs to the shape-cache profile. Retained
mandatory breaks survive and general/ellipsis line caps intersect. Reached marker
units are admitted before shaping, not through a guessed alphabet. Original and
synthetic display spans are frozen alongside the derived glyph plan. Distinctness
is checked on the actual selected owner group after visibility, never on a changed
scientific domain. Heatmap's omitted dense policy is a default common request;
explicit complete wrapping replaces it with no alternate elision implementation.

Local font fitting uses exact design-space lower bounds and measured proposals,
then a finite traversal of quantized metric cells if the proposals/endpoints fail.
Every affine rounding used by the fit decision contributes its exact downward
stability interval, found by ordered-positive-binary64 bisection with real tie
ownership. When only a comparison with the assigned capacity is consumed
(a prefix proposal or a path pen), certify that comparison directly. The
intersection preserves all reached fit, wrap and view decisions. Exclude only
that certified cell, then visit its represented predecessor; at least one finite
bit pattern is removed per iteration. No global wrapping monotonicity or
sampled-size quota is assumed.
The true floor and permitted upper boundary remain included unless an exact
optimistic metric bound proves them impossible. Accepted plans are fully reshaped,
scaled, wrapped and transformed at the selected size, not scaled SVG groups.

Trials bypass the optional text-query cache and release failed glyph arrays. The
selected plan retains the preferred appearance separately and no trial-analysis
payload. Group fitting intersects actual permitted intervals and freezes complete
membership/assignments. TextPanel sequences allocate real hard metric floors before
remeasuring at assigned row heights; Heatmap cells also reevaluate their declared
font-relative padding at each candidate. Selected text updates its owned clearance,
not root padding, mark metrics or automatic locator preference seeds.

Unbroken words/identifiers remain intact regardless of assigned width; even a
short technical name such as `LightGBM` is not internally split to fit a compact
cell. Callers choose explicit mandatory breaks or prepare display labels before
layout. Label humanization is a content-preparation policy independent of width,
not a response to fit failure. No additional internal-break rule or automatic
rotation-versus-word-splitting policy is provided.

### Intrinsics And Constrained Wrapping

Shape each full paragraph once plus maximal sequences with no legal internal
break for intrinsic analysis. Natural width is maximum full-paragraph outward
ink span; hard unbroken requirement includes ink and advance. Retain paragraph
shaping and one source-ordered cluster advance map, not every suffix/boundary
pair. Reuse requires identical text, font/profile and paragraph context.

For proposals only, accumulate nonnegative magnitudes of exact shaping-cluster
inline advances in logical source order, assigning a cluster at the first legal
endpoint at/after its source end. Equal endpoints use run then glyph order.
An internal legal grapheme endpoint receives no partial cluster estimate and
remains legal for exact reshaping. Prefix monotonicity is bookkeeping, not fit proof.

At finite width, if the already shaped full paragraph's complete upward advance
and outward ink fit, retain it directly with line-specific bidi, no new endpoint
search. Empty paragraphs retain one line with primary metrics. Otherwise, from
each current line start:

1. Scan legal endpoints forward using paragraph prefix differences until first
   proposal exceeding width. Propose previous endpoint, or first if none precedes;
   if none exceeds, propose paragraph end. No scan backward from paragraph end.
2. Shape/check that complete line with paragraph context and selected controls.
   Both upward complete advance and outward ink must fit. On failure retreat one
   legal endpoint at a time, checking each; failure at first returns text miss.
3. From a fit, test only its immediately next legal endpoint and extend while it
   fits. Stop at first exact nonfit or paragraph end, retain last fitting line and
   resume from its source boundary. Never skip a nonfit to seek a distant fit.

Reuse endpoint results only for the same line-start trial. A retreat failure
also stops later extension without reshaping. Release failed glyph payloads and
obsolete start-trial entries as scanning advances; retain selected lines and one
paragraph map. Optional trial storage grows fallibly. Contextual nonadditivity
means this is not a globally longest-line guarantee.

Compute paragraph bidi once, retain across soft wraps, then apply UAX#9
line-specific reset/reorder per selected line. Do not re-resolve each as a new
paragraph. Retain final contextual shaping for publication.

### Glyph Geometry And Text Boxes

Accumulate design advances in exact rational layout units in visual run order.
Each absolute glyph origin rounds the exact accumulated pen+offset once nearest-
even, not individually rounded advance sums. Outward painted bounds use those
same origins/scaled outlines as collisions and outlined/PNG output. Complete-line
hard advance is separate from glyph placement.

Select OS/2 sTypoAscender/sTypoDescender as one pair when its ascender exceeds
its descender; otherwise try the same face's hhea pair. This deterministic
typo-first policy does not mix component-wise zero fallbacks or usWin clipping
fields; USE_TYPO_METRICS does not disable typo selection when clear. A zero
endpoint is meaningful, not a missing field. If neither pair has a positive
interval, retain an InkOnly state with zero nominal extents, not a rejected
face. Retain the selected source with the immutable run.

Scale `max(ascender,0)` upward and `min(descender,0)` downward with checked exact
arithmetic and legal unitsPerEm (16..16384). A/D contain those nonnegative
nominal extents and actual selected ink above/below baseline across fallback
faces. Query primary metrics only for actual empty paragraphs, not every
measurement. A block's common A/D may come entirely from ink, and may also bound
its blank lines. Compute checked total height before rejecting a zero-height
block with logical lines; do not require a positive first-line strut.
With A=D=0, multiple blank lines can still use positive role leading and a
first baseline of zero. A single empty/no-ink line with zero nominal height
still fails. Do not try another font or silently omit the block.
With upward role leading (no extra font-table line gap),
`pitch=max(A+D,line_height)`, `height=A+D+(line_count-1)*pitch`, baseline i=A+i*pitch.
First baseline is sequence baseline; retain last for ink checks.

Nonfill width is maximum selected line ink span. Given line edges left/right,
span=right-left and block W, line origin is -left for Start,
`round_even((W-span)/2)-left` for Center, W-span-left for End. TextPanel and guide
entry labels start; headers, axes, ticks, guide titles and numbers center; annotations follow
their typed edge anchor. Root prose has its resolved independent alignment.

Preserve-text SVG retains selected display content, chosen line boundaries/anchors,
validated stack/weight and paragraph bidi metadata. Viewer shaping/fonts may
differ. Outlined SVG/PNG use frozen generation glyphs/origins without second
wrapping/fallback/shaping. Source accessibility metadata must not paint text twice.

### Explicit Text Adaptation

`crates/lichtung-plot/src/layout/text/request.rs`, `crates/lichtung-plot/src/layout/text/placement.rs`,
`crates/lichtung-plot/src/layout/text/ellipsis.rs`, `crates/lichtung-plot/src/layout/text/visibility.rs` and
`crates/lichtung-plot/src/layout/text/font_fit.rs` consume one TextLayout through the common text engine.
Natural preference uses complete content at preferred appearance size. Hard
requirements relax only through an explicitly admitted fit/overflow/visibility
policy, never because a preferred-size measurement failed.

Ellipsis first tries complete text under the actual bounds and intersected line
caps. Derived views retain complete graphemes and original/synthetic provenance;
middle elision balances measured advances rather than forcing equal character
counts or searching a prefix-by-suffix Cartesian product. Each candidate is
reshaped and checked with the same transformed logical/ink predicate. The local
program is source-bounded and releases failed payloads; it makes no global
longest-view claim. Full consumed source analysis precedes abbreviation, so a
missing source font is fatal. An unused marker contributes no font requirement;
an actually reached marker is admitted before shaping its view.

Font fitting retains exact design/shape inputs and positive finite fractional
size bounds. Metric-derived proposals, the real floor/upper boundary and clamped
preferred size are measured, not accepted from a scale estimate. Optimistic exact
metric bounds may exclude proven nonfits. Further refinement excludes only
certified intervals where every consumed metric or capacity comparison and
resulting wrap/view decision is unchanged; each step removes at least one
represented size. This finite program does not assume globally monotone
wrapping or use an integer grid or arbitrary sampling quota as nonfit
evidence. Uniform fitting consumes the full actual eligible role group
without coupling independent slots or contrast roles.

Every selected size updates origins, outward ink, leading, transformed containment
and its declared font-relative gaps. Explicit pixel gaps, unrelated mark metrics
and root padding retain their owners. Size/view trials do not rerun source,
locator or formatter functions or alter fixed tick positions. Spatial exhaustion
uses TextOverflow's one terminal action; font, projection, arithmetic and allocation
failures remain fatal. Selected views, sizes, visibility, clips and transforms
freeze before capture, with no adaptation during Output replay.

## Installed Fonts And Pre-Font Census

Resolve scientific domains, exact limits, final color maps/contrast roles and
Shared guide compatibility before census. Visit actual source strings in canonical
component preorder, role order and local record order. Empty exact labels retain
identity with zero scalar needs. CSS family names/SVG syntax/suppressed content
are not painted text. Include actual typography probes and discretionary hyphen.
Common numeric factor/unit explanations are ordinary required Text content.
Numeric functions materialize reached semantic owner/purpose/source/domain contexts
once in the root operation, independently of optional layout reuse. Intrinsic
low/mid/high probes are identified preferences, not required unique sources. Exact
ticks suppress these probes and actual numeric functions. Candidate output and
explanation source are admitted before text measurement; the final root seal also
closes semantic materialization, retaining selected plans for callback-free capture
and publication. Complete callback handles, raw identities and context participate
in feedback/child identity even when current strings agree.
Axis plans reserve their outside tick/title block and endpoint ink; continuous
guides reserve one internal block after final-domain merging. Heatmap Values,
Coefficient numeric labels and Waterfall totals reserve independent common-text
blocks outside their marks/shelf labels. These slots contribute natural width,
content-derived height, assigned geometry, feedback and frozen capture. Local Text
instructions override the existing numeric role, without introducing another
typography or output path. Complete-set metadata retains factor/unit/precision
and full explanation source even when current label strings happen to agree.

Register numeric roles without expanding a possible numeric alphabet or affix
boundary grammar. Default automatic corner eligibility defines the generated
position set before formatting, as specified in
[Numeric Presentation](06_NUMERIC_PRESENTATION.md#complete-source-program).
Width/feedback-dependent sources contribute their actual complete strings when
reached, before label measurement or a subsequent fit rejection of that source.

Assign first-use ordinal to each structurally equal `(FontStack,weight)` pair,
preserving stack entries. Visit census pair ordinal, source record/scalars/unit spans
in canonical order. Retain complete base-plus-mark spans
and face selections; shared character sets do not prove equal unit requirements.
Initial preparation and unsealed scalar extension use one retained pair store.
Each pair keeps its original ordinal, canonical candidates and successful scalar/
unit selections; later extension adds coverage without replacing earlier choices.
Pair result copies retain fallible storage for candidate, scalar and unit payloads.

One private operation-bound actual-source admission transaction serves known census
strings and later intrinsic/constrained planning. It admits missing scalars, the
discretionary hyphen and complete combining units, or registers a newly used pair
with a stable new ordinal. Repeating a reached `(pair,source)` does not repeat
selection or source materialization. Initial preparation uses PreparedStage;
measured additions use the retained operation's open admission capability and
fallible local storage, never a stale PreparedStage or second discovery operation.

After the selected root round, dimensions and complete fit are accepted, the root
coordinator seals each retained environment exactly once before final capture.
Sealed environments reject new pair/scalar/unit coverage. Capture checks each
selected text's source coverage and original pair provenance read-only and accepts
only preplanned text/bracket labels; it cannot admit glyphs or shape raw strings.
Null, preserved/outlined SVG, PNG and Output replay consume frozen glyphs and bytes.

### Canonical Candidate Selection

Discover a fixed operation-local family metadata index, not a complete snapshot
of the installed library. A pair consists of a stack and a weight/slant request.
Before publishing each new pair, resolve its fixed family names, find all matching indexed occurrences, and materialize
their complete file union. Hash and retain each such file once; admit its faces
using locked ttf-parser0.25.1 before candidate counting, reservation, tuple sorting
or coverage selection. A TTC matching one face still needs its entire file SHA.
Isolate stable content/parser failures per original face index, retaining
materialized bytes, SHA and typed diagnostics. No published pair ever loses or
reorders candidates. Validate TTC offset-array length before count-derived work;
a bad sibling never renumbers the other faces.
Mirror admitted rows into fontdb0.23.0 without using its PostScript-name gate.
ID6 is optional, not a family/identity requirement. Family occurrences are every ID16 typographic and
ID1 legacy record decoded by ttf-parser 0.25.1. Match named families with Unicode 16
NFKC-casefold. Generics use the resulting database's host family_name without
project global remap. For fontconfig host aliases, retain the complete configured
prefer, accept and default lists in directive order within each precedence
class, and resolve the first discovered name against the operation's index.
These names are fixed before materialization and do not depend on admitted
faces. An unmatched generic contributes none. Source extension
of an existing pair does not materialize files; a later new pair uses the same
index and can append materialized files without changing earlier selections.

Identity is `(SHA256(complete_file_bytes),face_index_u32)`, excluding path, mtime,
database ID and discovery order. A face is eligible at its first matching stack
entry. ID16 and ID1 are equally valid matches for named and resolved generic
entries; neither the record kind nor redundant aliases rank variants. Sort by
`(stack_entry_index,style_distance,stretch_distance,weight_distance,
sha256_bytes,face_index)`. For ordinary requests Normal/Oblique/Italic have
distances 0/1/2. Explicit Italic or Oblique admits only real slanted faces:
the requested slant has distance 0 and the other 1. Never synthesize a slant.
Stretch distance is the absolute deviation from width class 5 (classes 1..9);
weight distance is the absolute deviation from the requested 400/600/700. For duplicate identities retain least complete
tuple then sort. First is primary; fallback scans the same canonical list.

Within one EGC, a narrow selection unit is one visible non-Mark base plus its
General_Category Mn/Mc/Me marks. Prefer first candidate covering the complete unit;
otherwise select first coverage per visible scalar. Leading marks/outside scalars
use scalar fallback. Nonpainting controls are not coverage requirements. No emoji/
ZWJ/whole-word/general whole-grapheme fallback or multiple-base unit is implied.
Empty candidate list/uncovered visible scalar fails. Selected-face metrics/shaping
failure is not permission to try another candidate. Layout cannot change fonts
because another face fits better.
For each actually shaped/outlined glyph, an absent outline plus a positive
locked-parser raster-image (largest strike), SVG-image or COLR definition is an
explicit unsupported-paint error, not an empty glyph or a reason to select another face.
An available outline remains usable despite optional image tables. No Unicode
visibility rule requires ink: a defined empty glyph without an image result is
still allowed. These Option APIs do not prove validity or detect every damaged
paint/outline form; do not scan every glyph or claim complete sanitization.
Retaining or ranking an unselected face does not validate its design metrics.
Font-fit height evidence uses this source's selected units, discretionary
hyphen and possible primary-only lines, not all candidates or another source's
selections. Include zero nominal extents in the minimum; never skip them to
raise a lower bound. Unknown/unreached marker evidence and rotated hard floors
use zero, without early marker admission. Zero is a conservative pruning bound,
not an acceptable zero-height final result; actual trial geometry remains strict.

Retain canonical ordered lists, pair ordinals, unit spans, selected identities and
same immutable font bytes through geometry/path conversion. Matching metadata is
verified against the first complete materialized bytes; hash, admitted metadata,
coverage/shaping/outlining consume those bytes. No reread selected path, next-path
recovery, bundled font, network or project cache is allowed. Fresh operations
discover fresh installed state; Output reuse retains its original environment.

### Discovery And Fontconfig

Project-owned source walking retains platform roots, extension/regular-file rules
and canonical deduplication with lossless native path order, source-location first.
Directory symlinks are not followed. Grow traversal storage fallibly from actual
prefixes. Open one regular file at a time. Index only SFNT/TTC directories, name
headers/records and consumed Unicode ID16/ID1 string ranges, using the locked
parser's table/name interpretation and ordinal decoder. Style/weight/stretch do
not filter membership, so their optional tables are needed only after a matching
file is materialized. Do not read copyright, other name payloads or glyph data
for indexing. Unaddressable index metadata is local and has no invented full-file
SHA; it does not prevent another file's use. Index diagnostics retain path/index
and observed reason, not a claimed face capability result.

Retain consumed range witnesses and handle-derived source observations (length,
available modification/creation times, and native file identity on Unix/Windows).
Before and after complete materialization verify those observations, then compare
all observed ranges against the retained bytes. Any observed change fails the
operation; never replace metadata, rescan or silently discard the changed candidate.
The first full-file snapshot is established only at materialization. Timestamps
and lengths are not cryptographic proof of unobserved past glyph bytes; metadata
witnesses certify only consumed ranges. No atomic whole-library snapshot or
adversarial mutation detection is promised. After materialization path changes
are irrelevant because all later queries use retained immutable bytes.
Close each handle before opening the next. A confirmed local source open/read
failure before selection excludes that source and retains its actual diagnostic.
Other discovery failures, short/changed reads, capacity/length failures and
invalid selected faces remain fatal. No decoded face
means no candidate, not a post-selection silent discard.
Missing/malformed required tables, unaddressable families and explicitly
image-only faces contribute no candidate. A missing head is not evidence of a
bitmap font; record table observations and the original parser rejection.
If the raw directory cannot be inspected, table presence is Uninspectable, not
Absent. A rejected table lookup is OutOfBounds only when checked directory
ranges prove it; an in-bounds record that lookup cannot return is LookupRejected.

### Font Discovery And Support Queries

`text::font_families` lists actual selectable literal families using this same
operation-local index and Unicode folding. Generic keywords are not added to
the inventory; real colliding names are quoted. Discovery failure is an error.
`text::check_fonts` requires an explicit selection or `FontScope::All`; it
uses the renderer's host generic resolver and candidate admission. Support
queries also index the bounded OS/2 and post variant metadata so a failed
source can still contribute a confirmed variant identity. The ordinary
rendering index remains family-only.

Reports retain requested selection, discovered family, discovery and support
states, confirmed variants and actual source problems. A logical variant uses
the renderer's style, numeric weight and width classes. Multiple files providing
one variant do not create additional variants. A variant with at least one
usable admitted source is supported; a different confirmed unsupported variant
is required for partial support. Unknown variant identity is reported only as
a source issue. No missing or unverified family is classified as unsupported.
Queries perform no glyph selection, shaping or layout and neither provision
fonts nor predict the glyphs of a subsequent rendering.
Do not reorder directory entries or repair bytes to improve these observations.
Read name records by ordinal so one bad record cannot hide later family keys.
Decode only consumed ID16/ID1 keys and the optional ID6 mirror, not copyright,
FullName or unrelated encodings. An unreadable record need not be diagnosed
individually; report MissingFamily only if no usable matching key remains.
Absent ID6 and ordinary optional-field defaults are not font scan problems.
Optional metadata uses Normal/400/normal-width defaults, not new rejection
conditions; no outline tables alone can describe legitimate all-empty glyphs.
This admission boundary is not a sanitizer of all tables or glyphs. Diagnostics
and metadata use fallible project storage; I/O, changed bytes, work-resource,
arithmetic and synchronization/invariant errors still fail the operation.

Fontconfig includes use iterative canonical-file deduplication and sorted directory
entries. Verify config length before parsing; reject internal XML entity declarations,
set input-derived node limit `2*count('<')+1`, extract directives then discard bytes.
Relevant dir/include/reset-dirs/generic aliases retain locked fontconfig-parser0.5.8
semantics. Missing optional paths are ignorable; discovered-file failure is not.
Partial relevant-directive parse failure retains earlier directives **and failure
status**, so global/default config fallback still runs. Empty family elements are
skipped; malformed XML contributes no directives. Real storage/I/O failure remains
fatal, not a smaller fallback environment. Do not claim unrestricted upstream parity
outside explicit XML/entity/length restrictions.

## Axes And Required Tick Geometry

### Common Text Placement

Immutable measured text content is shared separately from request/clip metadata.
One reference/anchor transform resolves box or measured-baseline justification,
physical line alignment and one Screen/TextLocal offset. Occupancy intersects the
logical/paint footprint with explicit local clipping; hidden text occupies nothing.
The raw block remains authoritative for anchors. Translated frozen text also
translates its assigned paint clip. Explicit role/default presence participates in
feedback, guide/intrinsic reuse and Canvas child-height dependency equality.

Typed annotation data references consume actual scientific projection, raw domain
identity and native assigned category cells. Figure coordinates consume retained
owning-output dimensions, including an embedded Canvas root. TextPanel/header
anchors use their actual assigned content region, not a stale intrinsic box.

Group visibility retains source occurrence indices. Every filters before metrics;
Greedy/Parity inspect actual transformed footprints, with protected endpoints and
optional physical separation. Boundary filtering precedes reduction. These policies
select only text: categories, marks, tick positions, grids and track topology remain
complete. Required nonoverlap, explicit Allow and terminal spatial-fit actions use
that same footprint rather than independent width/height approximations.

Each axis measures at one assigned panel-parallel span and returns a frozen tick
plan plus complete perpendicular gutter. Initial gutters are intrinsic; changed
actual gutters return to root feedback. Parallel-fitting source with larger gutter
is provisional, not permission to coarsen on stale input. Source/format policies
and exact precedence are owned by numeric presentation.

For generated temporal ticks, the axis owns the context note separately from
its title and `NumericExplanation`. Intrinsic probes do not call a custom time
locator. Admit the actual labels and note for font selection before measuring
them. A visible note uses tick-label typography and reserves its own space
outside the primary axis title and labels. Hiding the axis tick labels also
hides their note. Recompute context with the selected tick set during layout
feedback; retain the final text and placement for capture and export. Replaying
an `Output` neither locates ticks nor formats them again.
Continuous major labels retain the projected tick as their anchor, including
fixed calendar ticks, exact positions and a single tick. Default unrotated
labels center their ink parallel to the spine; default rotated labels center
their complete footprint parallel to the spine. Authored anchors and offsets
remain authoritative. An outer cell can mirror its inner half past the frame;
a singleton receives one centered span. Neighbor clearance remains hard.
Reserve actual endpoint overhang in the parent. Neither fitting nor feedback
may move a label along the spine to avoid the frame.

For automatic tick orientation, compute a lower bound across the requested
angles and use the first preference for the initial gutter. Try each angle on
the visible group in order once cells are assigned. A generated quantity's
default wrapping policy does not override group orientation. An empty angle
list supplies no candidate for a visible group.

Categorical axes retain every semantic tick/label and one independent label-eligibility
policy. At span S/count n, equal band
edges are exact nearest-even S*i/n, centers S*(2i+1)/(2n), including origin. Native
Heatmap axes instead consume actual allocated producer cell edges, never rebuild
equal bands. All (the default) measures every label at its original cell width.
Explicit CategoryLabelSelection selects original indices after final category
order/aliases/full-domain collision validation. Stride/offset plus forced full-domain
endpoints never remove or renumber ticks, marks, grid lines or assigned native cells.
Sparse labels use capacity between neighboring selected centers and the outer panel
boundaries, with the same complete ink/clearance predicate. Retain the selected
indices separately in frozen axes and complete selection in semantics, feedback,
height and child dependencies; empty selections contribute no label gutter.
Only selected labels enter font census, intrinsic widths/heights or text planning;
the same source in an independent annotation/guide still contributes its own needs.
Requirements retain original category indices and facet owners, not compact ordinals
or a global pre-facet selection. Native Heatmap/Beeswarm/Waterfall sizing consumes
that same eligible set while preserving all scientific tracks and mark constraints.
Heatmap automatic column and row preferences separately fit complete visible
selected labels with their authored wrapping and rotation: dense labels use
per-track local preferences rather than the longest label across every track,
sparse selections use their selected-neighbor span, and hidden or reducing
visibility programs add no label preference beyond the existing floor. Hard minima
retain explicit fixed-width ellipsis/omission and distinct-view rejection semantics.
Canvas FirstColumnPerRow compares full category domains/order and equal complete
selection requests before whole-axis suppression, never only equal visible names.
Measure eligible text with correct orientation and complete outward interval/clearance.
Only the actual owner's TextLayout policy or documented omitted Heatmap elision
can transform the displayed text; neither changes category geometry.

Numeric labels use a stable geometric view without changing source order or original
occurrence IDs. Distinct projected centers receive nonoverlapping cells bounded by
neighbor midpoints and panel endpoints minus clearance. Coincident equal labels
share drawable cells and retain all tick geometry; incompatible painted labels
are actual text-layout misses, not source-order/uniqueness errors. Endpoints place inward, interior
center. Exact labels need not be unique. Measure the declared text and its
inline boxes in the actual cell. The label inherits the tick role and can
override its style and layout. Fit the complete content unless the effective
layout explicitly admits adaptation. Empty literal labels retain tick/grid
positions without text baseline/ink/gutter/collision.
On a standard panel with exact horizontal ticks, the natural frame must also
allow for the built-in automatic linear y-axis band at the preferred span.
Combine this with the hard body width before selecting the root width;
do not preview user callbacks or retry the root at a larger width.
Candidate/final placement share canonical anchor and actual-ink predicate.
Vertical numeric labels use the same perpendicular text width in candidate
selection and final measurement, with authored text bounds still in force.
Their actual footprint determines the gutter; categorical row-width
preferences do not reflow a fitted numeric label.

From outside, top/left order is title, labels, ticks, stroke; bottom/right from
panel is stroke, ticks, labels, title. Labels are projected overlays, not a parallel
sequence. Gutter contains full perpendicular ink and owned gaps/stroke/ticks/title.
Omitted horizontal titles use 0 rotation; omitted left/right titles use exact
-90/+90 quarter-turns. TextLayout rotation/orientation replaces this choice with
a normalized finite binary64 angle, never a tenth-degree approximation. Explicit
0 also removes the inherited reversed multiline ordering. RotateAboutAnchor keeps
the measured selected block point fixed; AlignAfterRotation aligns the rotated
bounding box. Screen/TextLocal offsets are consumed once in the declared frame.
Actual projected data directions use the assigned scientific projection and raw
references. Automatic tick orientation tries only the supplied ordered candidates
against complete transformed logical/ink cells. It cannot coarsen a fixed source,
drop labels or invent a word break. Selected angle and original request both enter
the frozen plan; outputs replay that transform without another search.

## Guides, Specialized Geometry And Overlays

One guide owner handles Symbols/ContinuousColor/Alpha under one frame. Auto outside
tries Right,Top,Bottom,Left, each normal then effective compact, at most8 evaluations
per owner/root round; explicit outside at most2 at its fixed edge. Ancestor calls
cannot reset that budget. Identical cached trials do not consume a new evaluation;
changed constraints do. Exhausting evaluated fit choices gives fit failure;
stopping before choices finish due to the shared trial limit is an explicit
planning-limit error. Sections add no budget or independent placements. Each
success includes body/axes/labels/annotations, not guide-only fit.

Explicit inside anchors remain fixed collision overlays. One selected complete
guide is one obstacle. Outside suffix aligns Start/Center/End along the parallel
track; Auto centers. Multiple guide tracks put first canonical nearest panel;
top/left reverse geometric assignment, not semantic order. Auto retains its direct
owner/address with a routed side reference, never reparents or duplicates a child.
Detailed section/gradient allocation belongs to the guide system.

| Interior family | Native geometry policy |
| --- | --- |
| Standard | Scatter, Histogram, Density, Qq, Line, Trajectory, LinePath, Regression; standard axes |
| Categorical height | PointInterval, Coefficient, Forest, Dumbbell, HorizontalBar, StackedHorizontalBar |
| Categorical width | Bar, StackedBar, Boxplot, Violin, Raincloud, Interaction |
| Heatmap | Column-local minima, width-constrained cell/merged-row text then row allocation; retain every cell/missing/highlight/trailing slot and actual unequal axis bands |
| Matrix | Ordered X columns and Y rows, only occupied pairs; preferred side max(hard width,hard height,12em), row/column maxima; reuse retained statistics and span-specific axes |
| Marginal | 2x2 Grid: top(0,0), empty(0,1), central(1,0), right(1,1); exact linked widths/heights |
| Beeswarm | Source-ordered greedy tangent packing at assigned numeric width, then occupied categorical tracks |
| Waterfall | Native category bodies/adjacent connectors and source-anchored greedy base/terminal shelves |

Heatmap/Beeswarm use measured native right guide track; Matrix its trailing track.
Heatmap column/row minima include actual final contrast text/stroke/cross/outline
and label requirements, not global max-label-width times all columns. Inward
highlight rings contribute no outward cell extent; ordinary cell and merged-row
outlines retain their centered half-stroke requirement. Marginal top
height preference is max(hard,ceil(central natural height/4)); right width similarly
central natural width/4. Derive once, no alternating subpanel search. Domain changes
may rebuild render grids from retained samples, not recompute statistics.

Matrix draws at `PanelPath::root().matrix(x, y)` are actual child
occurrences. `get_panel` snapshots a mounted child. Explicit child targets
of `axis_in`, `theme_in` and `overlay_with` edit its axes, theme and
layers. The parent resolves each original variable's increasing unbroken
linear measurement window across both directions, taking the union of
automatic domains unless an explicit window is present. Conflicting windows
fail. The second axis of a univariate child belongs to its statistic alone.
Child decorations contribute measured bands to their column and row; all
data areas in the same track use matching spans. The outer Matrix variable
rulers are distinct from the child's axes even at the same path. Use
`TextTarget::MatrixVariableTitle`, `MatrixVariableTick` and
`MatrixVariableExplanation` for their text.

Rust `Plot::marginal(x, y)` accepts `.joint(draw)?`, `.top(draw)?` and
`.right(draw)?` in any order. Each replaces its region at
`PanelPath::root().marginal(region)`; the defaults are a central scatter
and two KDEs. Only native KDEs train bandwidths and evaluate density grids.
Their denominators and original members come from the paired rows even
when the central scatter is replaced.

| Region | Factory inputs | Physical x | Physical y | Linked plot-area span |
|---|---|---|---|---|
| Joint | X and Y | x | y | Top width and Right height |
| Top | Value = x | value | statistic | Joint width |
| Right | Value = y | statistic | value | Joint height |

The same `IntoPanelDraw` declaration used by `facet_map` receives Joint's
paired slots in input order, the parent's bound IDs, Hue and Group, and
explicitly attached fields. The other coordinate participates in selection
but is not a univariate input. Check full-length fields before invoking the
factory. Acquire and check the child at attachment; `get_panel` snapshots
the actual child. Reusing the same unchanged `PanelDraw` on that side retains
its mount. An existing plot keeps its own observations, edited child and
occurrence identity across parent ID, Hue and Group changes. It participates in
the same measurement axis checks. `panel_draw(region)` returns the effective
declaration for an explicitly mounted region. Adding a field or changing a recipe binding creates a new
declaration. Preflight, display edits, feedback, Canvas placement and
publication never run the factory. [Full recipes](09_DATA_ADAPTERS.md#marginal-full-recipes)
retain independent Plot and projected Recipe declarations. A function
fails at its actual `marginal.joint.draw`, `marginal.top.draw` or `marginal.right.draw` path.

Strip factories normally author logical (value, statistic) coordinates.
Q-Q instead produces (theoretical normal quantile, observed value): keep
that order on Right and transpose it on Top and in univariate Matrix cells.
Joint and bivariate Matrix cells retain the declared order. Compare the
snapshot's current order with the required order before exchanging primary
axis declarations, including titles, windows, directions and tick requests.
Keep producer ordering, statistical inputs, bins and member
identities logical. Map trained extents, range policies and mark coordinates
to physical axes before layout and projection; invert the mapping for
reducers or clipping in logical coordinates. Never transform rendered pages,
glyphs or pick buffers. The same rule applies to scientific overlays in the
factory. A numerical Cartesian pair is required for this exchange. New
producers must map ranges and coordinates together, including any interval
spans and automatic ink expansion. Reject incompatible axes and unsupported
authored geometry at attachment.

Parent `axis_in`, `theme_in` and `overlay_with` edits targeting a mounted
region apply to that physical child. An explicit list of mounted regions
edits each selected child once, including when a path is repeated. Select
native regions separately; a mixed batch fails before any edit is committed.
Rebinding retains those edits and gives
the replacement a fresh occurrence identity; references to the previous
mount become stale. Targeted overlays retain their independent source and
removed layers stay removed. As an overlay source the region supplies its
actual drawing.

A mounted Joint owns the central marks, panel surface, axes and decoration
bands. It inherits the parent measurement direction; a reversal on the
Joint itself also applies to its linked strip. The parent coordinates the
two common windows and retains guides for native densities. Parent samples
only train an axis when a native region still consumes that measurement.
Register each child once and finish its science after both windows resolve,
including when both axes participate in Canvas range groups.

The linked measurement uses Joint's unbroken linear numeric mapping and
direction. Reject conflicting directions, incompatible transforms and unequal
explicit windows. Prefer a common explicit window over the union of automatic
extents. Include the child's effective window and training in Joint's Canvas
range group for that axis. Send automatic clearance through Joint and, for
`RangeShare::Ticks`, contribute tick policy on the common span. The statistic
axis remains independent. Allocate the child's measured title, axes, guides
and decoration bands around its plot area. Match both endpoints of Joint's
measurement span. Scientific results, clipping, layout reports, projection
and picking use the actual occurrence, including Canvas prefixes.

When a scientific overlay trains a nonlinear primary or independent secondary
axis, combine the retained measurements in the destination domain. Exclude
the donor's linear display margins. Validate genuine endpoints and baselines
against the scale, including on a shared axis. An excluded layer contributes
no bounds.

Beeswarm visits categories semantically and points by original source order. Use
radius containing full stroked glyph. Try zero, then same-category prior-point
tangent offsets `yj +/- ceil_sqrt((ri+rj)^2-(xi-xj)^2)` where x distance<radius sum.
Order by absolute displacement, negative before positive, source-row tie; deduplicate
offsets. Take first passing all prior collision tests; strict squared-distance
inequality overlaps, equality is tangent. No backtracking or height-driven repack;
insufficient assigned height misses without hiding observations.

Waterfall visits eligible base then terminal total at exact scientific source
anchors. Shelf, reference lines, bars and ticks use the same effective
horizontal reversal. Automatic limits stay in ascending data order. Both ink
clearance and the exact-root overflow prediction map the low and high ends to
their physical sides (right and left respectively on a reversed x axis). A
pending expansion must account for the overflow; final ink must fit the root.
Choose lowest shelf row whose complete horizontal ink intervals satisfy
gap, otherwise append one. Row0 nearest body, increasing upward, with separate
maximum ascent/descent, common baselines, per-edge padding and row gaps. Store all
rows/connectors/labels/reserves before capture; do not clamp total labels horizontally.

Overlay anchor order is projected, panel_center, panel_top, panel_right,
panel_bottom, panel_left, panel_top_right, panel_bottom_right, panel_bottom_left,
panel_top_left, attached_start, attached_end, bracket_shelf, waterfall_shelf.
Projected labels only use projected; configured panel text/inside guides keep
their anchor; attached uses start then end; significance/Waterfall use their shelf.
Visit records canonically against static parent obstacles and accepted earlier
records. Touching at required clearance is valid. No sibling backtracking or
obstacle feedback loop; exhausted anchors terminally miss.

Significance brackets use anchor order by default. With
`SignificanceOrder::SpanAscending`, the projected separation of the two
actual anchors in layout quanta precedes the ordinary ordering. The local
`step_px` is a minimum, never permission to overlap a previous label.
`tick_height_px` sets the same end tick length for packing and painting.
Both accept finite nonnegative CSS pixels; an omitted value inherits the
panel theme. By default brackets sort `(start,end,lower_target,upper_target,annotation)` and
choose first collision-free level for span union centered complete label/stroke
ink. Step=max(selected step,label height+label gap+tick height), with complete exact
requirements rounded once. Shelf clears target ink/data gap/half-stroke; horizontal
orientation uses exact axis swap/quarter-turn. Required annotations, panel text,
cell text and supplemental labels fit their actual containing boxes, not merely
somewhere inside root, unless their own explicit TextLayout permits clipping or
local overflow. Final physical root containment remains mandatory. Scientific
windows alone grant no layout-overflow permission.

`SignificanceLayout::inside()` uses the existing automatic upper-limit
expansion and reports insufficient room in a fixed window. `outside()`
reserves the measured stack beyond the value axis's increasing end, after
the primary and secondary axis ink. This is the top for vertical bars and
right for horizontal bars, changing to bottom and left respectively for a
reversed value axis. It never expands the scientific window. The band feeds
the panel's actual edge requirement, including label overhang, tick ends,
stroke clearance and padding. If it cannot fit, the fixed-size layout fails.
Reversing an axis changes line and tick direction without mirroring glyphs.

A panel's `LayoutNode::significance()` reports `SignificanceComparison`
entries in original annotation order. `source_index()` includes attached
slots in the numbering but attached marks have no shelf. `level()` starts
at zero nearest the data. `line()` and `tips()` give the two canonical
endpoints and corresponding tick ends in top-down page CSS pixels.
`is_hidden()` entries retain their index and placement with no geometry.

## Topology, Feedback And Reuse

Structural addresses are closed `(role_discriminant,slot_index)` sequences in
`crates/lichtung-plot/src/layout/kernel.rs`. Preserve canonical preorder and stable optional slots.
Inline tick vectors, flow rows/columns, glyph/mark records, packing offsets and
track values do not create anonymous measured calls or duplicate children.

Plot/Canvas roots flow title,subtitle,body,caption. A Plot frame uses outside/axis/
panel/axis/outside rows/columns, visiting panel subtree, axes Top/Right/Bottom/Left,
explicit guide track sets then direct Auto. Data panel owns interior/marks/inside
guides/annotations/overlays once. Facets use Plot frames beneath one owner, not
new roots; fixed dimensions use outer shared axes with corresponding empty cell
axes, free dimensions local axes with empty outer slots.

Canvas placement uses one canonical payload/footprint record per anchor plus a
derived occupancy lookup. Each declared owner has an optional exact name unique
within its grid. Plots, independent axes, prose, independent guides, fixed content, deliberate
empty reservations and vacant template slots share that representation.
Grid-sized prepared arrays contain values only at anchors,
preserving source and CanvasCell identity through preparation, guide contribution,
child measurement and capture.
CanvasGridAssignment separates declared row/column boundaries from optional owner
rectangles. Headers and row titles consume declared boundaries, never an owner's
rectangle as a surrogate row edge. Only configured anchors are child destinations.

`panel` and `panel_span` accept native exact-family Plots, including captures
from the adapters, a text panel, a local image or a frozen Output. In Rust,
`panel(0, 1, Text::new("Calibration"))` and borrowed `&Text` supply just the body.
`TextPanel::new(title, body)` supplies both roles. String paths select images.
Python `canvas.panel(0, 1, lp.Text("Calibration"))` also supplies only the body.
Use `TextPanel(title, body)` or `panel(row, column, title=..., body=...)` for
both roles. Only an actual `Text` selects single-body prose; a bare string
is an image path. A content item excludes `title=` and `body=`. Prose rejects
image options even when the supplied value is an image default. The same
rules apply to spans, named fills and replacements. Validate before mutating
the owner or releasing the previous panel's callbacks.

Rust `canvas.panel(0, 1, group)?` accepts an owned or borrowed
[independent legend group](08_GUIDE_SYSTEM.md#independent-legend-groups),
`canvas.panel(0, 1, legend)?` accepts an owned or borrowed
[`guides::Legend::groups`](08_GUIDE_SYSTEM.md#multi-group-authored-legends),
`canvas.panel(0, 0, entry)?` accepts an owned or borrowed `guides::LegendEntry`,
and `canvas.panel(0, 1, symbol)?` accepts an owned or borrowed
`guides::LegendSymbol` across all native grid, split, span, named and
replacement slots. Placing a single `LegendGroup` is identical to placing a
one-group `Legend`, and placing a single `LegendEntry` reuses the same
one-section, one-entry path with its real rich or math label and
`TextTarget::guide_entry(0, 0)`. A standalone `LegendSymbol` reuses the same
`GuidePanel`, measurement, drawing, picking and report pipeline without a
`LegendFrame`, title, label placeholder, key-label gap, text target or implicit
font census: its hard and preferred dimensions equal the Canvas theme's key box
unioned with all parts' full structural extents (including strokes, line widths,
overhangs and transparent parts), placed from the upper left of the allocation.
An image part's key box is the native box by default or its explicit/intrinsic
`key_size`; larger boxes contribute their actual extent to hard and preferred
key, entry and panel sizes before placement, while `fit` and `position` size and
align the object inside that box and clip it there. Image keys reuse fixed-image
inline publication, outline/preserve-text handling and visible-alpha picking
without enlarging a frozen base canvas or adding label placeholders.
Callback-built symbols share the same native key box, fit/position sizing,
clipping and part counting: their callback runs once per clone-stable declaration
identity in the active operation before measurement, and only its validated
standalone local Element return is cached there; each effective theme prepares
its own DrawOps from that return. Fit/position framing uses one actual affine
through native local-element projection, preserving stroke-space semantics
(explicitly diagnosing unsupported non-uniformly scaled local-space strokes),
clips, caps and vector fidelity; returned responsive Element::layout groups are
rejected explicitly at any depth because callback keys do not yet implement the
component protocol. Larger explicit/intrinsic key boxes participate
in key, entry and panel measurement before placement while remaining clipped to
the key frame and never enlarging a frozen base canvas. Transparent holes or
regions pass through picking.
Python `canvas.panel` accepts the whole `LegendGroup`, a standalone
`LegendEntry` or a bare `LegendSymbol` through the same native `PanelContent`
path. As with prose, image options are invalid. Each anchor has its own grid
allocation, including when named, spanned or replaced. The anchor owns one
`Panel` with one `Legend` child and one `Legend` paint batch, without a
PlotArea. Sections stack top to bottom in declaration order
while each keeps its own declared orientation; finite allocations partition
vertical capacity across vertical sections without rotating horizontal
sections. A symbol group requires at least its tallest key plus
chrome vertically. A colorbar projects measured labels, gaps and end caps along
its declared axis. Include this span in horizontal minimum/preferred widths
or in vertical height, with the label row/column on the perpendicular axis.
A [swatch strip](08_GUIDE_SYSTEM.md#swatch-strips) reserves one contiguous
run with a common cell step and an optional perpendicular label band.
Multi-group panels sum per-section vertical minima and inter-section gaps.
Measure the preferred height at assigned width. Flow the guide from the upper
left of the finite allocation, retaining exterior insets (zero for a bare
`LegendSymbol`) and no gap to a scientific body.
A fit miss cannot discard entries or sections. See
[Guide declarations in recipes](08_GUIDE_SYSTEM.md#guide-declarations-in-recipes)
for grid and composition capture, role matching and fillable layouts.

Python `canvas.panel` accepts `guides.Legend.shared()`,
`guides.Legend.from_panel(path)` and `guides.Legend.groups(groups)` as
native content, including spans, named fills and replacements. Reject
image options even at their defaults. A multi-group panel prepares its
sections in declaration order and keeps each section's callback roots at
its anchor until replacement. Use `out.text_metrics(target, panel=path)`
for a frozen panel query. Editable Canvas placement free items also accept
these routes through `Canvas.panel(Placement(...))` (including `at`, `box` and
reserved `slot`) and the `at=`/`box=` shorthands; `Legend.shared()` and
`Legend.from_panel(path)` move the live whole effective guide by the native
placement rules below rather than copying it, while authored groups retain
their standalone behavior. For PerPlot routes, replacing a still-resolving grid
provider rebinds the route to the replacement; replacing or removing a dependent
Free provider through `replace_free_panel`/`remove_free_panels` rejects
atomically (removing route and provider together is atomic), while a Shared
route belongs to the Canvas-level Shared legend rather than one provider.

Rust also accepts an owned or borrowed
[`guides::Legend::shared()`](08_GUIDE_SYSTEM.md#placing-the-shared-legend)
in a cell, span or named slot. Measure the entire vertical guide in that
allocation by the same grid rules. The destination `Panel` owns the
`SharedLegend` layout child and `SharedLegend` paint batch at its actual
anchor, with no PlotArea. Select the footprint with `RectRef::panel` or
the measured frame with the child's `rect_ref()` for export. There is no
second frame at the root. An inactive route keeps the declared footprint
and name, with no guide child or batch. Full recipes retain the route even
when inactive. Style retains its role and Layout keeps the slot.

An owned or borrowed Rust
[`guides::Legend::from_panel(path)`](08_GUIDE_SYSTEM.md#placing-a-perplot-legend)
uses the same grid placements and recipe restrictions. The destination
owns the `Panel`, its `Legend` child and `Legend` paint batch, including
their ink and export references. No PlotArea moves with the legend.
Only the destination measures the guide against its assigned span, using
the source Plot's appearance and original guide address for feedback.
An explicit top or bottom outside track keeps horizontal flow; other
placements, including native right tracks, use vertical flow. The source
retains its scientific contribution but consumes no local guide for
preferred width, height feedback, inside clearance or final paint. Release
the entire old track and its gap. A single-step path resolves only the
declaring Canvas level. A multi-step path drills downward through nested
Canvas owners to a direct descendant Plot, resolving named, grid-cell and
canonical Free steps in each level's own namespace and isolating repeated
mounts. Descendant Shared content cannot surrender any part, and a route to
a descendant under Shared stays dormant. A source with no effective legend or
a Hidden source stays dormant. Claims for one source across ancestor and
descendant destinations fail atomically before callbacks with both
destination addresses. An empty or dormant route retains the declared panel
without guide demand, text, child or batch.

Rust `Canvas` panels (including spans, splits, named fills, replacements and
free-panel placements) also size unhosted standalone local `Element`
declarations natively—covering
paths, segments, points, groups, geometry with holes, and direct owned or
borrowed `Path2D`, `Polygon`, `MultiPolygon` and `Geometry2D` arguments that
capture their own declaration at placement—without training a
scientific domain or adopting default `Plot::drawing()` figure dimensions.
When an explicit positive logical `.viewport(...)` is declared on the root
element, that viewport sets the panel's hard minimum and preferred size and
clips overhanging ink; otherwise post-census preparation measures the element's
real local ink bounds once through the native vector/text/clip emitter under the
Canvas theme (including strokes, caps, joins, markers, path effects, local
transforms, negative coordinates, group relative positions and clips). The
natural viewport or ink origin translates to the upper-left corner of the
allocated cell, preserving clips, holes, paint order, `PickFrame` hits and
`DrawnElement` extraction without fabricating a `PlotArea`. Each non-empty
local panel registers its captured vector/image/text operations in one closed
`Annotation` paint batch owned by its canonical anchor `PanelPath` (grid cell or
free panel); that batch
and the panel report retain its real clip scopes, fill-rule-aware ink and
frozen fragments through the same native capture and replay pass, without a
second paint pass or synthetic empty/ink batch. Explicit sizing
smaller than the hard requirement fails with a locatable fit miss at that cell.
Direct standalone local `Element::text(Text)` panels use the prepared font
census and native text layout under the Canvas theme: logical advance widths
and block height, never tight ink, determine the panel box, preserving side
bearings, leading, reliable baseline, actual ink, viewport/clip scopes and
frozen text commands. Zero-ink local geometry without an explicit viewport
produces an empty `Panel` with `InkExtent::Empty` and no fabricated `1×1` plot
or pick hits.

Grid anchors (including spans) and free `LayoutRect` panels retain the
declaration type supplied to `Canvas::panel`, `panel_span` or `panel_at`.
A direct `Layer` owns its actual child declarations; a direct `Element`
is itself the root, even when a closed snapshot carries data bindings.
Neither the presence of data nor the number of children determines the
root type. A directly supplied `Plot` or `Drawing` keeps its scientific
layer slots, including a Drawing with just one added layer.

Data-bound and other hosted declarations use the same domain training,
projection and member-edit machinery as scientific layers. The training
host supplies no public declaration, parent, extra path index or layer
slot. A primary layer snapshot contributes only that family's marks and
projection dependencies, not sibling layers, insets or plot decorations.
Data roles refer to the actual mounted root. Original source rows remain
selectable for edits, picking, drawn fragments and text measurements.
Visual groups in a scientific Layer use iterative traversal for installation,
declaration readback and edits, axis training, paint capture and release.
Nesting alone consumes no additional call stack and has no depth limit,
whether the Layer is mounted directly, placed on a Canvas or floated on a
Plot. Group-local visibility, range exclusions and coordinate transforms
apply only to their own branches. Capture shares path prefixes and the
wrapped paint of consecutive single-child groups. Real clip and composite
scopes also remain stack-safe through pick-scene placement, hit testing
and release.
Replacing a direct root requires the same declaration type and preserves
the panel address and existing attachment name. An anonymous root stays
anonymous even when the incoming declaration has a name. The replacement
supplies its own bindings
and receives fresh identities for the root and every descendant.
Full, Style and Layout recipes reject direct declarations without a
portable representation; Full scope can retain an unchanged explicit
`native` content binding.

Python retains callback holders by canonical panel path through copies and
nested mounts. Reading an Element subtree keeps its own producers and the
upstream color mappings needed by its closed bindings. A template returned
by `Layer.get_elements()` keeps only its own subtree. Neither selection
pins sibling builders or the donor Plot's projection. Property readback
owns only the returned channel's callbacks. Successful replacements and
removals retire superseded holders after committing the native edit; row
overrides preserve the underlying mapping. Frozen outputs retain only
callbacks for transforms present in their projections.

Canvas placements (`at`, `boxed` and `in_slot`) retain the supplied scientific
`Layer` or `Element` as the actual panel declaration. The canonical free-panel
path selects it before layout, including its children, input roles and original
source rows. No training layer appears in the tree. All these references have
`ElementAttachment::Panel` and no `LayerSlot`.

Installation preserves the declaration's original domain policy. Independent
layers train under their assigned constraints, or at natural size for explicit
object-fit. A borrowed projection uses the selected provider's original plot
rectangle and axes. A placement does not add a projection supplier to its
enclosing Canvas. Resolution of an implicit provider and checks that need
trained ranges or keys occur during preparation. Once the target
is resolved, the selected plan paints in its reserved position. The same
viewport and inherited clips apply to picking, text metrics and outlines,
and frozen fragments, including layer-level row selections. Live references
use the installed occurrence; a placed reference or frozen fragment creates
no declaration of its own.

Scientific placement edits use the same transaction as direct grid and
`LayoutRect` declarations. A property batch can span several nested mounts,
including local content. Row overrides follow the original input key through
independent training, a fully borrowed projection, or a single borrowed axis
with an independently trained companion. The companion calculation does not
install another copy of the layer. Text measurement, picking and frozen
fragments observe the same edited declarations and member overrides.

Replacing a layer requires a layer; replacing an element requires an element.
Fixed scientific role children cannot be replaced, moved or removed. Replacing
an authored child keeps its sibling position and name (including anonymity)
and renews just that subtree. Only real siblings can move. After an edit the
installed declaration determines whether to train or borrow; reading it back
as a new snapshot must not change that decision. The placement retains its
target, sizing, fit, projection source and axis choices. Incompatible options
and statically invalid axis selections reject the transaction without running
a layout, paint or conversion callback.

Removing a scientific root retires the entire declaration, its inputs, frame
and projection dependencies. The outer panel address and placement settings
remain available for `replace_free_panel`. Remounting creates a new identity.
A surviving live reference to a retired declaration or member, or a surviving
placement targeting a retired frame, rejects the entire edit. Removing a frame
and its dependents together is allowed. Previously frozen outputs continue
to resolve the original occurrences.

Editable Canvas placements of local `Element` content also retain their tree.
`Canvas::elements` and `element_ref` select the root at the canonical panel
anchor or its name; `ElementQuery::children` returns only immediate layer or
group children, including hidden declarations. `ElementInfo` reports
`ElementAttachment::Panel` throughout this tree. The root has no parent and
order zero. A scientific slot filter cannot select these nodes. Reading local
properties or `read_element` does not run intrinsic, layout or paint callbacks.
A local snapshot is an `Element` with its own geometry, styles, viewport and
responsive layout, independent of the containing panel. Mounting it again
gives every node a fresh identity, including repeated copies of one child.
Canvas clones preserve installed identities. Replacement retires the whole
subtree in that branch; existing frozen outputs still resolve its references.

Native `Canvas::edit_elements` uses the same authored field ownership and
clear rules for these declarations as for authored geometry. The fields in
`ElementInfo` describe the actual role or selected inline row. Local panels
accept fixed directives, not mapped channels or host coordinates. A group
edit changes the group itself. Independent subfields and row overrides travel
with a read-back declaration; clearing a subfield reveals the current base
request. Text overrides resolve against the receiving theme during preparation,
not during editing. No layout or paint callback runs to validate an edit.
A single batch can include local and scientific targets. Duplicate targets,
overlapping scopes, an invalid field or a stale reference fail the entire
batch. A successful property edit preserves every birth and sibling position,
including those in an independently mounted copy. Python `Plot` and `Canvas`
`edit_elements`, `move_elements` and `remove_elements` accept a single
`ElementRef` or any `Iterable[ElementRef]`. They capture the receiver before
opening the iterator and consume it once. A reentrant edit invalidates the
outer commit. Exceptions from opening or advancing the iterator propagate
unchanged; a failed batch does not roll back a completed inner edit.

A local root occupies its grid anchor (including its span) or free
`LayoutRect` address. It is not a sibling of the other panels.
`Canvas::move_elements` and `remove_elements` therefore act only on group
children in this domain. Use the grid placement/overwrite or free-panel
move, remove and replacement APIs for the enclosing panels, with their
normal address and dependency checks. A move requires a single actual
parent and a sibling reference for `Before` or `After`; `Above` and `Below`
mean the end and beginning of that group. Selected siblings move in their
existing order. Removal may compact several groups and scientific panels in
one transaction. Member selections are not structural targets.

`Canvas::replace_element` accepts another standalone local `Element` at a
root or child, subject to the full enclosing component's constraints. The
panel address, external placement, sibling position and attachment name stay
with the slot. The replacement supplies its own local geometry, viewport and
layout. Reordering keeps births; removal retires the selected subtrees;
replacement gives every inserted node a fresh birth. Only a structurally
changed installation drops its derived index. Frozen outputs still address
the original declarations.

Before publishing a replacement or removal, check live `Placement` sources
on each affected Canvas ancestor, including the Canvas that owns the panel.
Resolve the original reference relative to the Canvas where the placement
was declared. A valid local or scientific dependency cannot become stale,
including a reference to a descendant of the replaced or removed node.
Grid overwrites also retire a whole mount when the replacement intersects
only a covered cell. A live copy of a member anywhere in that mount blocks
the overwrite, even if the same source configuration would be reinstalled.
Another occurrence, a pre-existing invalid link, and an order change that
preserves the referenced birth do not veto the transaction.

Root queries do not index descendants. The first descendant lookup may build
a shared index linear in the actual declarations. Each edge records the parent
birth and a sibling position, never a full path or a copy of the subtree.
Resolution checks the live mount and ancestor births; positions only locate
candidates. Reading all siblings at fixed depth is linear, including the
initial index build for a flat group. Indexing, enumeration and subtree
readback use cancellable, iterative traversal with fallible buffer growth.
References retain neither the index nor the installed content.

Pick declarations, hits, frozen text metrics and outlines, and drawn fragments
use the same mounted identities as configuration queries. The local transform
and clipping envelope contributes no layer declaration, scientific slot or
extra child index to the captured tree. A hidden text declaration retains
hidden metrics and an empty outline even in an inkless panel; it has no
pick or drawn fragment. Explicit point, segment, curve and arc records can
be restricted by their original `row_slot`. This is a member selection,
not a child or a layer slot. Read the owning snapshot via `declaration()`.

A local `Element::group(children)` may declare a responsive layout through
`Element::layout(BadgeLayout)?`; non-group elements reject. The public
`layout::ComponentLayout: Send + Sync + 'static` protocol provides
`intrinsic(ctx) -> Result<Requirements>` with hard minima, natural preferred
dimensions and width dependence, and
`measure(ctx, constraints) -> Result<ComponentOutcome>` returning an immutable
`ComponentPlan` or a typed fit miss carrying its actual component address.
`ctx.child(i)` exposes the real measured requirements of direct child `i`;
`ctx.measure_child(i, constraints)` selects an immutable child plan under
those constraints, fulfilling both lower and upper bounds (expanding a fixed
local child box without stretching its actual ink, or returning a locatable
miss); `ctx.place(i, position)` records its box placement; and
`ctx.finish(size, placements)` builds the plan preserving size, baseline, real
ink bounds, rectangular clip scopes and original child identities. Host and
measurement-context identities reuse the native declaration `InstanceId`.
Finishing reserves the declared direct-child count, consumes the placement
iterator once without trusting its size hint, rejects extra or duplicate
placements immediately and rejects omissions. Plans and placements are bound to their native host, context
and constraints; foreign plans or misses, unmeasured children, invalid sizes,
cross-context placements and unvalidated child content reject explicitly.
Children are measured in declaration order without scanning all siblings per
child.

For an unhosted standalone local `Element` panel in a Canvas Grid, split cell
or `LayoutRect`, `intrinsic` runs during post-census preparation and `measure`
runs in native layout and height measurement under the actual owner
width/height constraints and canonical owner address. Width-dependent height
participates in track and root sizing; explicit height and width limits produce
real fit misses at the Canvas owner and offending direct child address. The
built-in `BadgeLayout` is a left-to-right flow with a 4 CSS px gap: two
unstroked 12×8 and 28×8 children prefer 44×8, wrap at width 28 to 28×20, and
reject width 27 at child 1's hard requirement. A responsive plan preserves its
logical layout origin and internal whitespace instead of normalizing to tight
ink; root transforms and clips apply to that plan. A direct child with an
explicit positive `.viewport(...)` keeps that logical box and clip as its
requirement, plan size and clip scope, with its clipped ink positioned relative
to the viewport origin; child placement and emission preserve that offset. Only
identical host/constraint/dependency results are reused within one operation;
accepted plans freeze into the native draw, picking, report and
`DrawnElement` operations, so publication and hit queries never re-enter
layout callbacks. Direct `Element::text(Text)` children are measured through
the same prepared text census, shaping, wrapping, constrained width/height and
font-fit rules as other native text owners; their logical advance and line
height, not ink, define child requirements and boxes, while actual ink,
baseline, viewport/clip scopes and the frozen text command follow the measured
plan. Width-dependent text height participates in Canvas sizing, and the
accepted text plan is replayed without re-measuring during capture,
publication or picking. A responsive group keeps its declared transforms,
clips, opacity, child order and child identities; ancestor transforms, clips
and opacity apply once along the group chain. A responsive
`Element::group(...).layout(...)` may appear as a direct child of another
responsive group without an arbitrary nesting-depth cap, recursively reusing
the same `ComponentLayout`, text/local geometry/viewport measurement,
independent per-occurrence host identity and constraint caching, placement,
capture, picking and freeze pipeline; non-callback tree stages run iteratively
and synchronous recursive layout callbacks check actual remaining thread stack
space, failing cleanly on insufficient stack instead of aborting. Cross-level
`ctx.child` exposes the nested group's real `Requirements`, `ctx.measure_child`
forwards actual constraints while preserving logical size, baseline, ink,
clips, origin and full descendant `ComponentChild` miss addresses, and
returning a direct child group plan without `ctx.finish` remains rejected.
An ordinary group used as a child is a single fixed drawing. Its explicit
viewport, or otherwise its clipped ink, determines the space it requests.
Its text leaves retain their own measured lines and relative positions as the
parent moves the group. Layout offsets are expressed in the parent frame;
the child's local transform acts on its contents, not on those offsets.
A direct text child can instead reflow to the width assigned by the parent.
A path label with its own `Path2D` and an explicit local transform is a
fixed drawing, whether placed directly or inside an ordinary group. Reuse
its measured glyphs, curve samples and occupied stations at the selected
offset. Do not retrace the curve or wrap its text at the new width.
Host-dependent carriers, visible-only selection, group repetition and
carrier gaps require a scientific host. Declarations are immutable and
unchanged by measurement.
Plot layers, overlays, markers and other old paths, marginal tracks, portable
recipes and responsive groups inside ordinary non-layout
groups reject this declaration explicitly rather than treating it as an
ordinary group.

Python exposes the same native responsive component protocol through
`Element.group(children).layout(layout)` and `lichtung_plot.layout`: the typing
`Protocol` `ComponentLayout` (`intrinsic(ctx) -> Requirements` and
`measure(ctx, constraints) -> ComponentPlan | ComponentFitMiss`), validated
immutable `Requirements(hard, preferred, width_dependent=False)` and
`Constraints(min_width=0.0, max_width=None, min_height=0.0, max_height=None)`,
opaque native `ComponentPlan` (`size`, `baseline`, `ink`, `clips`),
`ComponentPlacement`, `ComponentFitMiss` (`kind`, `address`, `message`),
scoped `ComponentIntrinsicContext` (`len(ctx)`, `child(i)`) and
`ComponentMeasureContext` (`len(ctx)`, `child(i)`, `measure_child(i, constraints)`,
`place(i, position)`, `miss(kind, message)`, `miss_child(i, kind, message)`,
`check_size(size)` — pre-checking size and constraints to return `None`, a
`ComponentFitMiss`, or a data error without building a plan — and
`finish(size, placements)`), and built-in `BadgeLayout()`. Built-in
`BadgeLayout()` attaches directly without Python callback roots and also
implements `intrinsic`/`measure` natively when composed inside custom layouts.
User-defined `ComponentLayout` objects are held in GC-traversed callback roots
on `Element` and `Canvas` panels (released on `.layout(...)` replacement,
`Canvas.panel(..., overwrite=True)` or branch deletion, and never retained or
re-invoked by frozen `Output` or `PickFrame`). Reading a local Canvas
`Element` (including through a nested mount), selecting children with
`Element.get_elements()` or reading `PlotComponent.get_element()` transfers
only the selected subtree's callback holders to the new snapshot. Reads do
not invoke callbacks. The snapshot can outlive its donor, be copied and
reattached, and replace its own layout without retaining the previous layout
or losing descendant callbacks. Selection retains neither ancestor nor
sibling layouts. For general `Element` groups the same rule applies to
custom builders and callback-backed pixel normalizations. Shared declarations
reuse the original GC-visible holders; native layout adapters retain weak
links only.

Scoped contexts are valid only during their synchronous callback on the
originating thread and interpreter,
reject expired, cross-thread and reentrant borrows, reject foreign or stale
plans, misses and placements natively, preserve original Python exceptions
without side effects, and remain limited to standalone local `Canvas` groups.

A footprint occupies a validated positive rectangle at zero-based row/column
coordinates. Checked exclusive ends must remain within the declared Grid.
Validate the whole footprint before insertion, rejecting overlap with any
other owner in either insertion order, including covered nonanchors.

`Canvas::mosaic(rows)` (Python `Canvas.mosaic(rows, *, empty=".")`; Rust
custom marker `Canvas::mosaic_with_empty(rows, key)`) accepts a non-empty
rectangular two-dimensional grid of opaque whole-cell strings. Every distinct
name other than the explicit empty marker must occupy one completely filled
rectangle: its top-left cell is the slot anchor and that rectangle is its span.
L-shaped, disconnected or ragged grids report the original name and the actual
conflicting cell. Empty-marker cells declare no slot and remain ordinary empty
cells. Multi-character and non-ASCII names are compared whole, never split into
characters or parsed as operators or column expressions. Each named rectangle
is one ordinary named vacant slot with its declared span; mosaic introduces no
second recipe grammar, and `slots()`, `panel_named` / Python
`panel(name, item)`, adapters and Full/Layout recipes all use that same grid
declaration.

`reserve` declares an empty owner with finite, nonnegative minimum width and
height in CSS pixels. Its complete footprint participates in hard and preferred
track requirements, with internal gaps included once. It has no scientific
projection, font requirements or drawing of its own. A vacant template slot
retains its declared footprint without a reservation minimum or the previous
content's measurements. `name_panel` changes only
the name of an existing anchor; naming a covered cell reports its actual
anchor. In Python, numeric grid `panel` and `reserve` accept a keyword-only
`name`. A string applies `name_panel` to the resulting anchor in the same
edit. An invalid or duplicate name leaves all previous content, spans, names
and callbacks intact. Omission or `None` performs no naming operation.
A name or `PanelPath` used as a destination cannot also take `name=`.
`slots()` lists declared anchors in row-major order with name, row,
column, both spans, `is_filled` and optional reservation dimensions. Ordinary
holes and coverage cells are not additional anchors. Strict insertion at the
anchor of a reservation or vacant slot fills that entire declared span; an
explicitly different multi-cell footprint must not overlap it. Filling consumes
the empty payload and retains the slot name. `panel_named` (Python `panel(name, item)`)
uses the complete declared footprint.

`PanelPath::panel_named(name)` and Python `PanelPath.panel(name)` resolve the
name within the addressed Canvas. A numeric anchor and its name select the
same declaration and the same canonical element/source reference. Naming does
not renew content identity or make previously obtained references stale.
Missing names, covered cells and contentless anchors cannot supply scientific
layers.

`set_panel` / `set_panel_span` explicitly replace a region. Validate positive spans,
checked bounds and fallible replacement resources before changing any owner. Remove
every owner whose footprint shares a cell with the incoming rectangle,
including whole footprints whose anchors lie outside it; free their cells outside
the new rectangle too. Edge-touching without shared cells is not overlap. Empty
regions admit insertion. Replacing the same complete footprint retains its
slot name while renewing the content identity; an intersecting replacement
with a different footprint removes that old slot. Named replacement preserves
the selected footprint. Strict and replacement forms use one native placement
path and anchor/occupancy representation; failed validation/resources leave it
unchanged. Grid dimensions, headers and declared range groups do not implicitly
change; their normal preflight checks apply to the new topology. Each new export
prepares the complete composition, not an incremental scene update.

Canvas Clone shares immutable placements and native Plot payloads; editing a
placement separates the owner/occupancy storage, without cloning unchanged Plot
payloads. Borrowed `place_panel(..., overwrite)` preserves the Canvas on failure;
consuming placement builders delegate to that same path.
An unshared Canvas mutates its existing owner set. This is configuration sharing,
not shared prepared operations, live child handles or a promise that all Canvas
fields/copy-on-write separation cost a constant amount.

Grid hard and preferred requirements cover the complete row/column intervals,
using the canonical span allocator rather than dividing minima or charging only
an anchor track. Measure
width-dependent prose, native bodies and guides at the full spanning width; the one
height consequence covers the entire row interval. Leading/trailing gutters and
owned ink attach only to the footprint's outer edges. Intervening gaps and other
owners' reserved bands contribute once to its continuous rectangle, with row-order
bottom/top orientation distinct from column-order left/right. Shared-guide minima
use the same owner minima and canonical spanning requirements. Prepared child and
height identity retains declared shape/footprint, full geometry and consumed insets
alongside existing numeric/text/guide feedback.

FirstColumnPerRow resolves occupancy into distinct row-band owners, visits a band
once, and requires every participating Plot to cover the identical row interval.
Missing/TextPanel peers or unequal vertical footprints refuse before fonts; equal
visible names cannot replace full raw/order/policy identity. Coordinate range
groups address anchors or complete `PanelPath` occurrences.
`range_group(axis, panels)` shares the scientific domain of actual Plot
occurrences on primary X/Y and compatible secondary axes.
Applicable gutter alignment stays local to each set of sibling tracks.
Fully automatic members union their
automatic expansions in a common [physical reference](10_SCIENTIFIC_UNITS.md).
Map the shared extent back into each member’s effective unit before its own
transform. Shared ticks require one effective unit. Nonempty literal numeric
units on the primary axes must agree, as for fixed facets. Separators,
placement and label text do not establish or convert units.
Consistent explicit numeric or
temporal windows take priority over automatic members, while conflicting
explicit windows reject with a clear diagnostic before callbacks. Exact numeric or
temporal ticks are validated against the resolved shared window after window
coordination. `RangeShare::Domain`
combines the shared raw scientific window with each member's own transform,
direction, projection, formatting and ticks; the shared window must be valid
and strictly ascending for every member scale without clamping or
approximation. Automatic `Domain` also unions members' automatic mark-ink
feedback expansions, while an explicit group window suppresses automatic
broadening. `RangeShare::Ticks` additionally requires compatible scales,
breaks, direction, units and temporal display zones; explicitly authored
manual or generated major/minor tick positioning policies and formats take
priority over automatic members, complementary explicit declarations from
different members combine, and conflicting explicit declarations reject before
any locator or formatter callback. One common tick plan is generated per
effective view with a shared NumericOwner at the tightest actual plot-area span
and consumed by each member's own layout. Categorical members share matching
original ordered raw keys and order (and matching categorical ticks for
`Ticks`) rather than display text; temporal members share exact integer windows
and instants rather than display strings. Non-scientific members are
inadmissible. Declared vacant slots are excluded until filled.

A converted secondary group follows the actual numeric primary projection
(X for top/bottom, Y for left/right). Require the same conversion and either
identical explicit primary windows after panel overrides and inheritance, or
membership in one primary range group on this level. Resolve primary groups
first regardless of declaration order. Separate automatic windows can diverge
under mark feedback even when their initial bounds match: reject before any
locator or formatter runs and suggest sharing the primary axis or specifying
equal limits. Never union converted windows or implicitly group the primaries.
Derive converted endpoints again from each layout attempt's primary window.
`Domain` permits different primary mappings; `Ticks` also requires matching
effective primary scales, directions and breaks.

##### Collecting repeated Canvas axes

`Canvas::collect_axes` and `Canvas::collect_axis_titles` take independent
`layout::CollectAxes::{None,X,Y,Both}` policies. `get_collect_axes` and
`get_collect_axis_titles` read back the declarations. Both default to `None`;
setting either back to `None` restores that display on the next preparation.
A policy belongs to the Canvas that declares the primary `range_group`,
including groups of full paths through nested mounts. Equal data limits,
identical pictures, or a shared title alone never establish a group.

Collect only adjacent occupied single-cell Plot anchors in the accepted grid
or split. Matching projected endpoints at the layout kernel's spatial precision
are required down a column for X or across a row for Y; a nested edge must be
exposed through each intervening mount. Gaps, vacant slots, spanning anchors,
independent axes, partitions and free placements cannot bridge a run. The
bottommost X or leftmost Y retains the complete tick display. Titles can also
join consecutive collinear outer edges of equal projected length. Keep one
outer copy of identical effective `Text`, or use the declaring Canvas's visible
explicit title band. A Canvas title on its own does not collect anything.

Use the effective shared or local tick policy, exact temporal bounds and display
zone, projection, direction, breaks, units, formats and actual selected major
and minor positions, text, visibility and explanatory context. Domain sharing
alone leaves incompatible displays separate. Asking for a single explicit
Canvas title over incompatible neighbors or distinct collected runs fails
with the groups, axis, panel paths and reason. The existing `Ticks`
declaration checks precede locator and formatter execution.

Apply omissions once to the winning plan, without calling locators, formatters
or transforms again. Collection does not reflow the page or change child
declarations, scientific windows, grid-line anchors, frames, breaks, secondary
axes or borrowed rulers. Collected text retains its own hidden metrics.
`LayoutReport::axis_collections()` records actual connected groups only, with
`AxisCollectionKind::{Ticks,Title}`, axis, surviving owner and member paths.
The JSON `axis_collections` array is absent when none were collected. Frozen
output retains the accepted display and groups. Full and Layout Canvas recipes
preserve `canvas.collect_axes` and `canvas.collect_axis_titles` using
`"none"`, `"x"`, `"y"` or `"both"`; Style capture, projection and application
omit both fields and preserve the receiver's policies.

##### Canvas align

`Canvas::align(AxisRef, panels)` is the default both-edge plot-area alignment:
for X it aligns the CSS left and right actual scientific plot-area edges, and
for Y it aligns the CSS top and bottom edges, of direct sibling Plots on one
Canvas level. `Canvas::align_with(AxisRef, panels, AlignmentOptions)` accepts
`AlignmentEdges::Both`, `Start`, `End`, `Center` and `Baseline`.
`Start` means the physical CSS left edge for X or CSS top edge
for Y; `End` means the physical CSS right edge for X or the CSS bottom edge
for Y; `Center` aligns the physical midpoint of the selected box. CSS
directions never follow `x_reversed` or `y_reversed` scientific axis direction.
Rust `AlignmentOptions::new/both/start/end/center/edges` select
`AlignmentBox::PlotArea`; `AlignmentOptions::allocated(edges)` selects
`AlignmentBox::Allocated`. Rust `AlignmentOptions::baseline()` is exactly
`AlignmentOptions::allocated(AlignmentEdges::Baseline)`. A baseline declaration
requires primary Y and `Allocated`; X and `PlotArea` reject before mutation.
Options expose `get_box()` and `get_edges()`;
groups expose `get_box()`, `options()` and `edges()`.

Only primary `AxisRef::X` and `AxisRef::Y` are accepted. Both targets require
direct filled grid anchors or free panels on this level. Covered, vacant,
reserved and cross-level selections reject statically. `PlotArea` additionally
requires a Plot exposing one direct scientific area, excluding Matrix and
Marginal. `Allocated` requires a grid anchor or a free `LayoutRect`; floating
`at`, `box` and slot placements do not own a preallocated interval.
It also admits non-Plot content, including text, elements,
axes, images and nested Canvases. `place_alignment` and
`place_alignment_with` append declarations in place with validation and
fallible COW preparation before mutation; consuming `align`/`align_with`
return the updated Canvas. Direct anchors resolve by coordinate, canonical path
or unique name; duplicate addresses or aliases to one panel reject, and at
least two members are required. Members are retained by canonical level-local
direct address (grid cell or stable free-panel identity): reordering free
panels preserves alignment identity and options, while removing or replacing
an aligned free or grid member rejects before commit like `range_group`
dependencies; editing independent non-members remains allowed. `alignments()`
borrows the declared `AlignmentGroup` values (`axis()`,
`options()`/`get_box()`/`edges()`, and canonical direct `panels()`) in declaration
order, retaining repeated declarations and member input order.
`clear_alignments()`/`clear_alignments_in_place()` clear all declarations;
`clear_alignment(axis)`/`clear_alignment_in_place(axis)` return an error for
secondary or floating axes without changing the Canvas and clear the matching
primary axis while preserving other declarations. Alignment changes geometry
only: members retain their complete scientific domains, ticks, directions,
transforms and labels. Grid cells, spanning owners and free panels participate;
each nested Canvas level resolves its own local declarations, and repeated
mounts or equal local names remain isolated.

For `Allocated`, the outer limits are the actual unaligned owner span after
track allocation (including a spanning anchor's interior gaps) or the resolved
free `LayoutRect` inside the current parent content box. Solve X in common
layout coordinates before measuring height at the assigned width. Solve Y
inside the assigned rows and free intervals, including wrapped text's hard
height at the solved width. For a native `BadgeLayout` tree whose child
sizes at that width are independent of the height limit, the measured flow
height is also a floor: the height constraint can reject a row but cannot
rearrange it. This proof does not extend through arbitrary `ComponentLayout`
callbacks or height-fitting text. Their preferred heights are not hard
bounds; allocation alignment must not probe user callbacks for hypothetical
heights. If normal content sizing already measured a direct responsive
owner at the solved width, prefer a center that retains the measured
heights together within each connected center component. If they conflict,
solve that component with its hard bounds. Automatic-height selection can
keep its original cached plan when it fits; otherwise select under the
real height limit. Only identical measurement constraints reuse a plan.

`Baseline` requires a real horizontal text line for each direct member.
Accept `Text`, `TextPanel`, standalone local `Element::text` and responsive
Element groups. Reject other members at declaration, including nested
Canvases even when they contain text. Use the first laid-out line of the
title if present, otherwise the first body line. A responsive group uses
the child supplying its selected `ComponentPlan::baseline()`, following
placement shifts, local origins, transforms and viewport offsets down to the
text. Missing or non-horizontal baselines and baselines outside the selected
box fail layout with the member address. Never infer a baseline from an ink
center, font size or nominal line pitch.

Select each baseline member at its solved X width and actual pre-alignment
height limit, preserving a fitting automatic-height plan under its original
constraints. Retain that occurrence's selected rows or component plan and
their required height. Only placement and unused space may change. In CSS
coordinates, constrain `top + measured first-line offset` to a common value
within one layout quantum. Propagate differences through shared top edges,
then allow linked tops to move together in any coupled center solve. A
conflicting cycle or insufficient room for the selected plans is a layout
error. Do not search alternative height limits, invoke component callbacks
again to align, or reflow the selected text during painting. Use the same
placements for page text metrics, clipping, picking and panel reports.

For a nested Canvas with independently determined columns, project the
assigned horizontal interval through its padding, grid and free placements
and local X alignments. Propagate proven height floors back through the
ordinary track, span and free-rectangle minimum calculation. The inner rows
must accommodate those floors at their actual widths. Do not project through
a pending shared-guide choice or row-aspect coupling that can change the
column assignment. An aligned mount supplies a finite height limit to its
components even if the child Canvas alone would size itself to content.

Each result is a positive subinterval of its original allocation, subject to
that owner's hard minimum. The declaration
and grid cells stay intact. Normal child fit rules still apply; alignment
does not introduce scaling. The resulting box drives child layout, nested origins,
painting, clipping, picking and `RectRef::panel`; grid cell reports retain
the track boxes. Solve afresh for each occurrence and assignment, without
extra feedback rounds or trial renders. `PlotArea` uses the real areas
measured **inside** these boxes, regardless of declaration order.

Overlapping declarations on one axis and target apply simultaneously.
Same physical edge constraints merge transitively into deterministic left/low
and right/high equivalence classes; center constraints form midpoint classes.
Center classes sharing an edge class-pair merge transitively, while distinct
center classes sharing edge classes are grouped into one local solve component
rather than pinning shared edge classes to starting bounds; jointly feasible
non-redundant overlaps solve all center equalities together (isolated center
components retain the closed-form midpoint target; coupled components solve all
equalities simultaneously with a deterministic two-phase feasibility/minimax
solve minimizing the maximum participating panel inset reserve). Mixed
declarations on shared members
compose their physical edge and center constraints together: a single-edge
declaration never silently forces the opposite edge, while a both-edge
declaration plus a center or single-edge overlap enforces every declared
relation. Class ordering follows canonical anchor identity, including stable
free-panel IDs, independently of paint order. Prepared graphs, class bounds
and reserves use fallible exact reservations and cancellation checks. Edge
classes and isolated centers use linear scratch, without scanning all panels
per center class. A local tableau is needed only for coupled centers or
a center coupled to distinct top classes by a baseline.

`PlotArea` uses members' actual scientific intervals adjusted by current-round
pending axis-gutter and owned-ink feedback. Plot members receive only
nonnegative additional alignment reserves through `SharedAlignment` feedback
at their direct plot owner; X and Y declarations compose and existing
`range_group` scientific domain and gutter behavior is unchanged. Center
alignment chooses a deterministic target within its feasible common range and
does not share scientific spans. Aspect-constrained plot areas
retain their exact `Aspect::Equal`/`Aspect::Ratio` scaling; the piecewise
centered/width-limited inset mapping is solved directly so equality is reached
within existing feedback rounds without convergence loops or extra root-width
search. Hard body minima are checked against actual additional insets and are
never compressed. If no feasible common range or hard-minimum width exists,
layout returns a `Render` failure naming the actual participating members of
the conflicting alignment constraint and its physical CSS direction
(left/right/top/bottom/center/both/baseline) plus axis and box. Both targets use
canonical 1/1024 CSS-pixel layout quanta; component rails keep their
hard edge-track allocation outside the aligned plot area within the panel's
real allocated span. Alignment uses the existing eight-round feedback limit
without rerendering trial widths or invoking extra callbacks, and absent alignments
leave default geometry unchanged. `Full` and `Layout` recipes retain ordered
`canvas.alignments` declarations using primary `AxisRef` and direct
`PanelPath` addresses with `box` (`"plot_area"`/`"allocated"`, default
`"plot_area"`) and `edges` (`"both"`/`"start"`/`"end"`/`"center"`/
`"baseline"`, default `"both"`) validated through native
`AlignmentOptions`. Reading resolves canonical panel aliases and rejects
duplicate or aliased members, secondary/floating axes and invalid baseline
options. Full build validates compatible filled members while retaining
explicit vacant slots for later refill; unknown holes remain errors. Layout
retains real declarations on retained vacant slots before refill, validates
any filled members and replacement/removal policy, and applies the constraint
when the members exist. Style capture and projection omit alignments; applying
a style preserves the receiver's alignments.

Python exposes `Canvas.align(axis, panels, *, box="plot_area", edges="both")`,
`alignments()`, `clear_alignments()` and `clear_alignment(axis)`. `axis` accepts
`"x"`/`"y"` or primary `AxisRef`; `panels` accepts an iterable of panel names,
`(row, column)` anchors and canonical `PanelPath` selectors. `box` accepts
`"plot_area"` and `"allocated"`, mapping to `AlignmentBox::PlotArea` and
`AlignmentBox::Allocated` with the same validation rules as Rust above; `edges`
accepts `"both"`, `"start"`, `"end"`, `"center"` and `"baseline"`, mapping to
the same physical CSS directions and first-text-baseline mode as Rust and read
from the native `AlignmentOptions`. A `"baseline"` declaration requires primary
`"y"` and `box="allocated"` with the same member and feasibility validation as
Rust above; X, `"plot_area"`, members without a real horizontal baseline and
infeasible allocations reject natively without changing the Canvas, and
`"baseline"` never implicitly selects the allocated box. Calls return the same
`Canvas` on success and reject invalid options or selections without changing
it. `alignments()` returns one representation: an immutable
`layout.AlignmentGroup` `typing.NamedTuple` tuple in declaration order, with
fields `axis` (`"x"`/`"y"`), `panels` (tuple of canonical `PanelPath`), `box`
(`"plot_area"`/`"allocated"`, native-read through `get_box()`) and native-read
`edges`. Python performs all selector conversion before borrowing the native
owner, preserving re-entrant edits and committing no failed batch; it does not
reserve storage from untrusted length hints.

A row title at r cannot cut an owner with start<r<end, and at
outer boundaries it retains the prohibition on conflicting local Plot headings.

Canvas cells are Plot/axis/prose/guide/fixed content/reserved/vacant/empty,
row-major with all declared holes and trailing slots. Spanning records occur
once at minimum covered coordinate, ordered header, row title, range group,
cell, then declaration. Range groups are nonvisual.
Embedded Plot title/subtitle/caption remain local exactly once; Canvas prose is
independent. A text panel fills its surface and places the authored rows
top-down after inset. With only a body, that row starts at the top inset;
no title font, minimum, track or inter-row gap participates. Each Text's
alignment independently positions its block and lines across the post-inset
span, defaulting to physical Start. Local complete
appearance supplies text metrics and the TextPanel's named inset/gap metrics.
The census admits selected title/body stacks and their actual source plus the
required 66ch zero glyph; replaced unused Theme fonts remain unnecessary.
Extra space expands chrome, not text. No topology repacking.
Specialized records retain semantic category/source/declaration order; guide
sections are stable descendants of their original guide slot.

#### Explicit axis cuts (Canvas::split)

`Canvas::split(x_cuts, y_cuts)?` returns an ordinary zero-based panel grid with
`y_cuts.len() + 1` rows and `x_cuts.len() + 1` columns. An axis with no cuts
retains one track and uses the ordinary grid track allocator. `get_x_cuts()` and
`get_y_cuts()` borrow the declared cuts in declaration order without sorting.
Ordinary spans, covered-cell rejection, `set_panel`/`set_panel_span` overwrite,
reservations, floating slot borrows, headers, row titles, range/scale groups,
and Theme `GridGap` (`CompositionTheme::canvas_grid_gap`) apply unchanged.

Each cut is measured from the parent content box's leading left/top edge using
CSS pixels (`f64` or `PositionComponent::px`), an explicit content-box fraction
(`PositionComponent::fraction(f)?`), or both (`PositionComponent::new(f, px)?`).
`PositionComponent::get_fraction()` and `get_offset()` read the declaration.
`ObjectPosition` keeps its spare-space semantics unchanged.

Python exposes `Canvas.split(*, x_cuts=(), y_cuts=())`, which maps a public
`Sequence` of ordered CSS-pixel numbers (excluding bool) and
`layout.PositionComponent` values to the same native constructor. `get_x_cuts()` and `get_y_cuts()` return
`PositionComponent` tuples in declaration order. `PositionComponent.fraction(f)`
mirrors the fraction constructor, while `get_fraction()` and `get_offset()`
read either component. Python applies the same default-theme, panel, copy,
overwrite and recipe-rejection rules as `Canvas.grid`; no cut input is sorted
or silently ignored.

For content span `S` starting at layout-quantum origin `origin`, each cut
quantizes with origin parity to `round_even(origin + fraction * S + offset)`
and marks the center of the axis `GridGap`. Odd-quantum gaps deduct
`floor(gap / 2)` quanta before the cut and `gap - floor(gap / 2)` after it.
Adjacent tracks deduct the gap once; spanning owners include intervening gaps
continuously. Track gutters (axis bands, owned ink, row titles) are deducted
inside their cut track interval rather than shifting cut centers or crossing
gaps. Out-of-bounds, coincident, inverted, gap-collapsed, and unsatisfied hard
requirements fail with the offending cut, track, or owner position.

Under automatic width or height sizing, cut axes solve closed-form exact linear
bounds on `S` from track minima, gutters, and child hard/preferred requirements,
clamp natural root rounding against any hard upper linear bound, and recheck all
quantized hard constraints at the real origin without root-width search, extra
feedback rounds, or growing fixed cuts. Under exact or capped widths, cut
columns wrap width-dependent prose before row sizing, and existing root feedback
coordinates gutters, alignment, ink, and content height. Fixed-height or
upper-bounded cut rows disable flexible Plot `ContentHeight` expansion so
embedded Plots fit within their declared cut band.

Recipe capture rejects `Full` and `Layout` scopes for a split `Canvas` (and for
`Placement` or `CompositionPlan` carrying one) rather than dropping cuts;
`Style` scope capture and `apply_style` preserve declared cuts.

#### Free panels and gridless canvases (Canvas::free, LayoutRect)

`layout::LayoutRect` declares a panel box relative to the parent content box's
top-left origin: `LayoutRect::fraction(left, top, width, height)?` validates
finite coordinates with `0 <= left`, `0 <= top`, `width > 0`, `height > 0`,
`left + width <= 1`, and `top + height <= 1`; `LayoutRect::pixels(left, top,
width, height)?` validates finite CSS-pixel coordinates with nonnegative
`left`/`top`, positive `width`/`height`, and finite layout-quantum bounds.

`Canvas::free()` constructs an infallible gridless canvas with no grid tracks or
slots (`slots()` is empty, `grid_cells()` is empty, and `LayoutReport` emits no
`LayoutRole::Grid` node). Grid-only operations (`panel`, `panel_span`,
`set_panel`, `set_panel_span`, `reserve`, `name_panel`, `column_header`,
`row_header`, `row_title`, and `CanvasCategoryLabels::FirstColumnPerRow`)
reject explicitly on `Canvas::free()`; reserved-slot placement borrowing also
rejects because there are no grid slots. An explicitly sized free Canvas (or a
nested free Canvas assigned a parent box) may still consist only of actual
`Placement` `at`/`box` content registered through `panel_placement` /
`place_panel_placement`; this creates no fake grid cell, LayoutRect free panel,
reservation, occupancy, or `is_filled` state, while every such declaration is
still a same-level free item with a real canonical `Free(id)` identity. An
empty Canvas without actual content retains the existing requirement for at
least one configured panel or reservation.

`Canvas::free()`, `Canvas::grid(...)`, and `Canvas::split(...)` all accept free
items through `.panel_at(item, target)?` and failure-safe `.place_panel_at(item,
target)?`. A `LayoutRect`, `FreePanelTarget`, or `(name, rect)` target declares a
LayoutRect free item. `PlacePoint` and `BoxTarget` targets on `panel_at` (and
named `(name, target)` targets) register the same `Placement::at` /
`Placement::boxed` free-item declarations as `.panel_placement(...)?` and
failure-safe `.place_panel_placement(...)?`. The latter accept an owned
`Placement` or `(name, Placement)` through `layout::PanelPlacement`
(`From<Placement>` and `From<(name, Placement)>`; the optional name belongs to
that declaration and shares one Canvas-level uniqueness namespace with grid
slots and every other free item). Short and complete forms use the same
validation, capture, canonical `Free(id)` identity, naming, dependency checks,
and free-item registration. Supported native `PanelContent` values (`Plot`
including adapter-forwarded `ndarray`/`polars` plots, `Text`/`TextPanel`,
`ImageAsset`/`PanelImage`/frozen `Output`/drawn elements, standalone and
borrowed `Axis`/`Ticks`, and
`Legend`/`LegendGroup`/`LegendEntry`/`LegendSymbol` routes) participate in the
same preparation, font census, and scientific coordination (`range_group`,
`scale_group`, `Shared` legends and domains, `render_with_results`,
`Axis::from_panel`, `Legend::from_panel`). `panel_named` / `set_panel_named`
address grid slots only. Every free item receives a stable canonical
`PanelPath` (`PanelStep::Free(id)`) independent of grid coordinates; ids are
monotonic and never reused after removal. `free_panels()` reports all
same-level free items in current paint order (initially declaration order) with
their canonical path, optional unique name, and optional declared `LayoutRect`:
`FreePanel::rect()` returns `Some` only for items declared through
`LayoutRect` and `None` for `at`/`box`/reserved-slot placement declarations
without inventing geometry. `get_rect(path)` likewise returns a declared
`LayoutRect` or `None`; `set_rect(path, rect)?` / `set_panel_rect(path, rect)?`
replace a LayoutRect declaration atomically without changing identity or paint
order and reject placement free items.

Rust `Canvas::move_free_panels(paths, PanelOrder) -> Result<Self>` reorders any
current-level free items addressed by canonical path or unique name, with
`PanelOrder::{Above, Below, before(anchor), after(anchor)}` selecting the top,
bottom, or adjacent paint position. Batch targets retain their current relative
order; duplicate targets, self or in-batch anchors, cross-level selectors,
non-free panels, and stale paths reject before commit while leaving the original
configuration reusable. Reordering preserves each item's `Free(id)`, name,
declaration geometry, mount identity and all references; range-group members
remap to the same actual panels, and cross-type painting, `LayoutReport`,
`PickFrame`, element ownership, projection, range groups and scale groups
resolve those same objects. `Canvas::remove_free_panels(paths) -> Result<Self>`
atomically removes direct current-level free items; canonical `Free(id)` values
remain monotonic and are never reused, and old references never redirect to a
neighbor or newly inserted item. `Canvas::replace_free_panel(path, item) ->
Result<Self>` replaces one direct free item in place while preserving its
canonical path, name, current order, untouched siblings, and declared LayoutRect
when the item is a LayoutRect panel; a placement free item accepts a replacement
`Placement` / `PanelPlacement` declaration or replacement content that preserves
its existing target and options. Content replacement resolves the destination
before conversion: a LayoutRect hosts `PanelContent`, while at/box/slot items
take a native `CompositionSource`. In particular, scientific `Element`, `Layer`
and `ElementSnapshot` declarations retain their kind, external projection
supplier and selected axes. The private training host is not a placed Drawing
and cannot change which domain or allocation the source uses.
Incompatible retained options (such as `projection_from` on a fixed image)
reject before commit without executing callbacks. Each replacement assigns a
new mount identity so old content references fail while frozen outputs remain
unchanged. Removing or replacing a free item that still backs an explicit
borrowed axis or `GridLines` source,
routed or shared legend reference, range group, alignment group, scale
group, or another remaining free item's target or content rejects before commit
without redrawing or invoking user callbacks. Target and content dependencies are
validated separately: targets include every explicit `RectRef` (including slot
owners, panel/plot-area paths and names), explicit projected panel paths, and
implicit unique-panel `PlacePoint::project`. An implicit projected target counts
only scientific panels, including insets: a `Drawing` without both primary
domains does not compete with the sole scientific supplier. Content borrowing
counts all captured panels. Placement content includes local
`projection_from` suppliers, live `ElementRef` references, implicit unique-panel
primary/read-element layers without `projection_from`, and source borrowed
axis/GridLines/legend routes. An external `projection_from((&output, path))`
supplier and live references rooted in another declaration do not count as
dependencies on this Canvas panel, even when a local panel has the same name;
validating target and content independently still rejects a local target
reference beside an external supplier. Removing a provider together with all of
its dependent free items in one batch succeeds without running callbacks. Before
editable layout arrangement, target dependencies are resolved sparsely by
canonical `Free(id)`/panel identity with cycle attribution to the actual owners;
layout evaluation order is independent of actual paint order so a reordered
referenced item still resolves when later in paint order, including a parent
Canvas `RectRef` referring to a nested child placement. Local Element/component
panels are not plot projections, and independent local placement content remains
unrelated. Recipes do not expose these free-item edit operations. Python mirrors
them as `Canvas.move_free_panels`, `Canvas.remove_free_panels` and
`Canvas.replace_free_panel` with the same native validation, atomicity and
canonical identity behavior.

Both edges of each free panel quantize with origin parity against the actual
parent content box (after root padding, root prose, and any outside shared
legend) and recheck containment, positive quantized span, and hard component
requirements without shrinking hard minima or searching root widths. Under
automatic sizing, fractional and pixel free boxes solve closed-form exact linear
bounds coupled with any sibling grid/cut tracks; under constrained widths,
width-dependent prose and plots measure height against each free panel's exact
assigned width. Embedded free Plots allocate their axes, ticks, local prose, and
local legends inside their declared box rather than creating external grid
gutters. All same-level free items (LayoutRect panels and `at`/`box`/reserved-slot
placement items) paint in one current paint order (initially declaration order,
changed only by `move_free_panels`) on top of that level's grid content, with
panel surfaces, plot grids, and prepared fixed placement content emitted inline
and every paint batch clipped appropriately so cross-type rendering,
`paint_order`, native `PickFrame` occlusion, and report nodes follow that same
order and report true canonical `Free(id)` owners. Reserved-slot borrow items
still use the actual reserved anchor's full spanning allocation and owning
Grid theme (except for source-themed legend routes) without filling the
slot or changing occupancy, spans, or `is_filled`. Placement free items
report their actual prepared frame under
their canonical `Free(id)` path, so frozen `RectRef::panel`/name lookups
use the measured frame. Images and frozen placements own an `ObjectFrame`;
a routed legend owns a native `Panel` and its `Legend` or `SharedLegend` child.
Free-panel Plots and standalone authored legend panels retain their real
free-panel owner paths and numeric origins for `LegendContent`, text queries
and picking, never synthesizing a grid cell from declaration order; under
Canvas `Shared` they participate after row-major grid slots in current
free-item order. Free-panel Plots and direct `Layer` and `Element` panels retain
canonical free `PanelPath` ownership for GridLines, borrowed axes, ink, paint
batches, picking and fit misses; named GridLines sources, `Axis::from_panel`,
and placement targets resolve free panel names or free paths without
synthesizing grid coordinates.

Full Canvas recipes preserve the current free-item sequence on grid and
gridless owners. Each item declares a native `rect` or one Placement
target (`at`, `box`, `slot`), its actual `free_panel` ID and optional
name. A move changes paint order while references retain their original
IDs. Layout drops free items and groups that depend on them. Style matches
free items in paint order and keeps the receiver's geometry and identities.
See `09_DATA_ADAPTERS.md` for the recipe fields.

Python mirrors free panels through `Canvas.free()`, `layout.LayoutRect.fraction`
and `.pixels`, `Canvas.panel(item, *, rect, name=None)`,
`Canvas.panel(item, *, at=… | box=…, name=None)` and
`Canvas.panel(placement, *, name=None)` (returning the same Canvas),
`Canvas.free_panels()`, `Canvas.get_rect(path)`,
`Canvas.set_rect(path, new_rect)`, `Canvas.move_free_panels(targets, /, *,
before=None, after=None, to=None)`, `Canvas.remove_free_panels(targets, /)` and
`Canvas.replace_free_panel(path, item, /)` (all returning the same Canvas).
`rect`, `at`, `box` and a complete `Placement` declaration are mutually
exclusive targets; `at`/`box` are the short form of `Placement(item, …)` and
reuse the same real placement options, `box` accepts CSS-pixel rectangles,
`RectRef` and `BoxTarget`, and a complete `Placement` with `name=` registers its
own declaration name. Duplicate targets and conflicting options reject even
when explicitly supplied with their default values. Python snapshots the
Canvas version before constructing the shorthand `Placement` or converting
panel target/options, so a reentrant conversion preserves inner edits, rejects
the stale outer attachment, propagates its original exception unchanged, and
releases retired callbacks after the mutable owner borrow ends.
Move/remove targets accept one `str`/`PanelPath` or an ordered iterable; free
edit selectors accept only `str`/`PanelPath`, and `before`/`after` name a free
panel while `to` is `"above"` or `"below"`. Replacement accepts the same content
forms as free placement and complete `Placement` declarations, preserving
canonical path, name and declared rect (or existing placement options for
placement content replacement; a complete placement replacement replaces its
source and projection while preserving canonical identity) while invalidating
old element references. Callback roots synchronize by
canonical owner path, so successful remove/replace retires only affected roots
while untouched siblings, copies and previously frozen outputs keep independent
roots; reentrant iterable or conversion failures preserve their exceptions and
any valid inner edits. Placement content replacement resolves the destination
before converting native `CompositionSource` content, retains only the external
projection supplier roots still required by the replacement (comparing transform
identities as a set), and explicitly rejects a newly required released supplier
transform with guidance to pass a complete `Placement` replacement instead of
silently dropping roots. The same rule applies to declaration edits inside
nested placements: validate the effective transforms of the whole candidate
before committing, using only the supplier retained by that occurrence.
A detached declaration never acquires external supplier callbacks.
Complete placement replacement swaps source,
projection and roots while preserving canonical identity, and LayoutRect content
replacement keeps its original path and rectangle. A bare Python
four-tuple `(left, top, width, height)` is fractional; `LayoutRect` values retain
their explicit fraction or fixed-CSS-pixel kind and expose `left`, `top`,
`width`, `height`, `is_fraction`, `is_pixels` and equality. `free_panels()`
returns `layout.FreePanel` values in current paint order with the canonical
`PanelPath`, optional unique name and optional declared `LayoutRect` (`rect` is
`None` for placement free items); named free paths resolve alongside canonical
free paths in rect and frozen-report selectors. `Canvas.get_rect` reads the
declared `LayoutRect` (or `None` when absent), distinct
from `Output.layout_report().rect(RectRef.panel(path))`, which reads the frozen
measured `Rect`. Existing grid panel forms, named templates and image options
remain unchanged; `Canvas.free()` rejects forged grid placement and mixed or
invalid free declarations explicitly. Python retains plot callback roots by the
real canonical panel identity (never a synthesized cell tuple): active
projection roots remain in frozen outputs, while gridline and legend-content
callbacks remain only with declarations/preparation; copies, failed edits and
previously frozen outputs keep their independent snapshots. Nested facets are
not exposed by this Python free-panel entry point.

#### Nested Canvas and subgrid panels

`Canvas::panel(row, column, child)?`, `Canvas::panel_span(row, column,
row_span, column_span, child)?`, `Canvas::subgrid(row, column, child)?`,
`Canvas::subgrid_span(row, column, row_span, column_span, child)?`, and
`Canvas::panel_at(child, rect)?` accept an owned `Canvas` or a borrowed
`&Canvas`. The child's current declarations are captured at addition, with no
live alias to the source value. A nested Canvas is a native composition owner:
it keeps its own grid/split/free topology, names, reservations, free panels,
theme, padding, grid gaps, local cuts, text, local elements, fixed/frozen
panels (`PanelImage`, local image paths/`ImageAsset`, frozen `Output`,
`Composite`, and placeable `DrawnElement`), plots, and level-local
non-positional `scale_group` / `scale_group_channel_with` /
`scale_group_with(ScaleRef)` declarations, and paints through the same
backend without pre-rendering the nested Canvas into an `Output`,
encoding SVG/PNG, re-entering public render/preflight, or opening a second
engine. A Canvas without nested children retains the existing direct path and
does not allocate nested plans or layers.

Releasing the final snapshot drains nested ownership on an explicit worklist,
including grid and LayoutRect children, Canvas sources of point, box and slot
placements, and nested plot sources. Shared subtrees remain live until their
last owner releases them. Ordinary leaf panels require no worklist entries or
new identities. Release does not depend on operation success or cancellation.

A full Canvas used as a placement source prepares its own native root on the
initiating thread. Preflight, layout readback, rendering and callback reentry
share the same real thread-stack headroom check. Synchronous width-dependent
child measurement and nested painting check headroom before descending too.
Insufficient space returns a render error before publication; there is no
nesting-count limit, thread switch or relocation of callback execution.

All levels register into the same operation, share one font census and real
glyph environment, and prepare once before layout. Parent layout consumes the
child's hard minimum and natural width summary first, then allocates columns
before measuring width-dependent child height; nested bodies participate in the
same finite feedback rounds without a nested convergence loop. A child is laid
out inside the parent-assigned content box in global output coordinates. Its
standalone publication size is not a hard floor for the parent; under natural
or constrained parent sizes the child reflows in the assigned box. Fractional
free-panel children contribute their preferred width through the declared
fraction, while fixed free boxes still enforce the child's hard minimum and do
not demand intrinsic natural dimensions from nested fixed content when the
enclosing width or pixel box already fixes them.
Padding, gaps and cuts apply once per Canvas level in their real parent chain;
root outer padding is never repeated on each leaf. Child paint is clipped by
its assigned box and all ancestor clips, and nested free panels retain their
own current free-panel order, surfaces, clips and true stacking above their level's
grid content. Fixed images and frozen content inside nested Canvases reuse the
native fixed-content sizing, `ObjectFit`/`ObjectPosition`/`ImageRendering`,
frame clipping, report (`ImagePanel`/`FrozenPanel` and `ObjectFrame`), paint
batching, and picking-occlusion pipeline in global output coordinates without
re-rendering or re-shaping sealed assets, impersonating scientific sub-panels
of the new root, or introducing old internal hits.

A `PanelPath` retains the complete ancestor prefix: each Canvas level resolves
`PanelStep::Cell`, `PanelStep::Free` and per-level `Named` steps in its own
namespace (names may repeat in different subgrids), and covered nonanchor cells
are not selectable. Nested Canvas levels support standalone independent axes,
`Ticks::major`/`Ticks::minor` bands, `Axis::from_panel` borrowed axes (primary
and secondary), and Plot-attached `GridLines` across `Canvas::grid`,
`Canvas::split` and free-panel placements in the same single preparation,
census, layout, freeze and picking pipeline, using each level's actual assigned
box and physical span without flattening, pre-rendering, or re-running supplier
callbacks. Single-step borrowed paths resolve strictly within the declaring
level (repeated mounts of the same child Canvas each resolve their own local
sources and distinct numeric-owner scopes, never falling back to an outer
level); multi-step `PanelPath`s drill downward through nested Canvas levels
(such as `PanelPath::from("results").panel_named("source")`), rejecting covered
cells at any step, non-Canvas intermediate steps, non-Plot leaves and subpaths
into non-Canvas panels. Nested slot/report nodes, content panels and `plot_area`
selectors remain distinct in the frozen `LayoutReport`, including reserved or
vacant child slots. `RectRef::slot(row, column)` and
`Placement::in_slot(item, row, column)?` continue to address the root grid by
default; `.slot_owner(grid_path)?` binds a slot target to its owning Grid's
`PanelPath` (canonical grid/free-panel steps or per-level names, including
same-name subtrees and `Canvas::free()` ancestors) and explicitly rejects
non-slot targets. Frozen `ReservedSlot` and `VacantSlot` layout nodes retain
their full canonical `rect_ref` with owner prefix, and `LayoutReport::rect`
resolves owned slots against frozen level declarations without falling back to
the root grid. Owned slot references work across `BoxTarget`, `PlacePoint`,
cross-rectangle axes/corners, `Output::compose` (with closed multi-level paint
boundaries and clipping without re-rendering or flattening the base), and
editable `Canvas::panel_placement` / atomic `place_panel_placement` (laying out
in the reserved anchor's full spanning box under the owning Canvas's effective
theme while leaving slot occupancy, spans, and `is_filled` unchanged, and
atomically rejecting covered cells, ordinary holes, vacant template slots,
invalid owners, and frozen paint boundaries). In `36a` recipes,
`SlotReference` adds an optional `owner` encoded through the `PanelPath` codec
(`slot = [row, column]` stays root; omitting `owner` defaults to root,
`PanelPath` segments decode and validate `{ free_panel = id }` for canonical
`PanelStep::Free` paths alongside grid/named segments, and round-trips preserve
non-root owners). A floating placement in an editable Canvas can borrow
a nested reservation. Admission descends through the corresponding child
declarations. If an owner comes from a native binding, the rebound Canvas
must supply the actual reservation. Missing owners never fall back to the
root grid.

Nested grid and split Canvases (including under free-panel ancestors)
also own local `column_header`, `row_header`, and `row_title` declarations
inside their assigned content box without hoisting them to the root or
occupying outer tracks: they share root registration, font census, intrinsic
sizing, track allocation, feedback, rendering, freezing, and `LayoutReport`,
retaining full prefixed paths, same-name sibling isolation, ancestor
offset/clipping, effective theme inheritance, spanning tracks, math/rich text
`alt_text`, full prefixed fit-failure addresses, declaration-ordinal report
decorations, and zero-based start-track `Output::text_metrics_in` /
`Output::text_outline_in` queries. Reports, text owners, pick records, paint
batches, local transforms, global projections and fit failures use the full
prefixed path or component address; a child's local `(0, 0)` is never treated
as the root. Frozen projection lookup and inverse projection reuse the accepted
global projection without replaying preparation, shared training or source
data; projecting a new requested point evaluates only the necessary frozen
transforms once.

Each Canvas owns its `range_group` and `range_group_with` declarations.
A name or cell is local to that level. Complete `PanelPath` members in Rust and
Python can descend through any number of Grid, Split and Free mounts, including
spanning anchors, to a configured Plot. Resolve the path relative to the
declaring mount, using the same occurrence traversal as `scale_group`. Aliases
identify one member. Reject a path ending on a container, a covered cell, or a
second claim on the same occurrence and axis, including an ancestor claiming a
descendant's grouped axis. An axis clear affects only groups declared by the
receiver. Stable Free identities survive reordering and unrelated removals.
Reject removal or replacement of a mount or Plot required by an explicit tree
group before changing any placement, even when the replacement has identical
names.

For a row-faceted Plot, Rust and Python range groups require one terminal
`.facet(original_key)` after the Plot anchor. Resolve against the occupied
producers of that mount, independent of display order and physical grid slot.
Neither the whole anchor nor an empty cross (`Drop` or `Keep`) is a member.
Different occupied keys and repeated mounts are distinct occurrences. When
multiple occupied panels already share the selected direction under
`FacetScales`, reject an individual claim and identify `FreeX` or `FreeY`
(or `Free`) as the remedy. This also applies to a secondary axis in that
direction. A sole occupied panel needs no scale change. Match `axis_in`
against the Plot-local key before pooling. Keep facet gutters within their
partition; its enclosing cell is not a member plot area.

A Full Canvas grid recipe writes the complete member paths in `range_groups`,
including original facet keys and the requested sharing mode. Validate the
anchors and source kinds on read. Declare the whole mixed group after binding
the children, so a newly empty or missing selected key fails the build and
a reordered key still participates. Layout drops groups that depend on
removed content as a whole; it retains groups addressing only grid slots.

Python exposes `Canvas.range_group(axis, panels, *, mode="domain")` and
`clear_range_group(axis=None)`, returning the same Canvas on success. It accepts
direct names, `(row, column)` anchors and canonical `PanelPath` selectors;
`mode="ticks"` selects `RangeShare::Ticks` and omitting `axis` clears every axis
on that receiver. Python converts the selector batch before borrowing the native
owner, so original exceptions propagate and failed declarations or clears commit
nothing.

Register all participating occurrences before coordinating effective explicit
windows, pooling exact time bounds and preparing scale-aware automatic seeds.
A common domain table reduces feedback once per round across full addresses;
each level applies the usual X gutter constraints only to sibling members.
`Domain` shares the raw scientific window, including each
member's scale-aware automatic expansion and the union of automatic mark-ink
feedback expansions across all mounted members, while preserving each panel's
scale, direction, projection and ticks; consistent explicit windows take
priority and suppress automatic broadening, conflicting explicit windows are
rejected, and shared domains invalid for any member scale are rejected.
`Ticks` additionally requires compatible scales, direction, breaks, units and
temporal display zones and shares merged major and minor positions, strategies
and formats: explicit manual or generated tick policies and formats win over
automatic members, complementary declarations combine across members, and
explicit conflicts reject before callbacks. Each actual mounted group, axis and
assigned view generates one shared automatic tick plan with a shared numeric
owner at the tightest actual plot-area span (including data aspect), and each
panel consumes that plan in its own layout. Categorical groups require identical
original ordered raw keys (and identical category ticks for `Ticks`), and
temporal groups retain exact integer windows. Same local names and indices
across subgrids and repeated mounts remain independent unless explicitly
grouped. For tick groups spanning levels or selecting any row-facet producer
(even on one Canvas level), derive the shared span from the
selected member projections, including aspect, rails, gutters and guides.
A partial tree or discarded guide trial cannot supply a shared tick view.
Publish the tightest span as a replaceable feedback input of every member;
a plan is accepted only when the consumed span matches the selected tree.
Do not invoke shared locators or formatters to discover member geometry.

`scale_group`, `scale_group_channel_with`, `scale_group_with(ScaleRef)` and
`get_scale` resolve `PanelPath`s relative to the declaring Canvas level:
single-step paths address a direct plot at that level, while multi-step paths
drill through nested Canvas owners (normalizing `Cell`/`Named`/`Free` panel
aliases) and pass the remaining plot-local subpath to the actual descendant
Plot. When a declared group crosses Canvas levels, one tree-level
reconciliation combines all ancestor, descendant and Plot-owned groups over
registered plot occurrences (multiple mounts of the same child Canvas remain
distinct occurrences); otherwise the existing per-level fast path remains.
Transitive `Full`/`Domain` sharing preserves each group's identity, numeric
domains, categorical order and mapping, guides, and `Full` deduplication, while
`get_scale`, replace, `clear_scale_groups` and `clear_scale_group` recompute
from the current declaration tree without mutating captured child Canvas
values or unrelated sibling mounts. Wrong-level paths, non-anchor cells,
duplicate resolved aliases, and explicit-domain or mapping conflicts reject
atomically.

On a row-faceted Plot, a Plot-root scale reference trains on the whole
source. A concrete facet reference requires an occupied cell, even with
`FacetEmpty::Keep`. Its primary layer trains on the original input slots
matching all addressed raw levels, in input order. Display ranks and
diagnostic row IDs are not input slots. Added layers use their own source
selection or split. Reconcile the resulting numeric domains and first-seen
category keys only for the declared occurrences. Panel-side marks and scale
blocks use the installed group domain or order, falling back to their own
partition. Sharing a scale does not select contributors to a Canvas `Shared`
legend: each eligible real panel still contributes its own prepared guide.

An embedded child Canvas may carry its own same-level free placement items
(`at`/`box`/reserved-slot). Each declaration receives its own canonical
`Free(id)` identity and name, optional target and content dependencies, and
paint order at that Canvas level. A reserved-slot target addresses its owning
Grid through a complete `PanelPath` relative to that Canvas level, including
multi-step and free-panel owners; embedding prefixes it by the actual mount
path and revalidates reserved anchor occupancy and full spanned allocation at
addition and preparation while keeping same-name mounts independent. Only an
actual reserved Rect target with no inset borrows the owning Grid's theme.
An inset slot box still references the same reserved anchor for validation
and recipe round trips. It uses the declaring level's theme and applies
its insets once to the resolved span. Each item is
independently prepared once in the same render under the declaring level's
effective parent theme chain (explicit theme > parent effective theme including
implicit `Publication` > default theme), without changing scientific domains,
reservations, spans, `is_filled`, or root sizing. Explicit `projection_from`
and implicit unique-panel resolution read only the declaring Canvas mount's
complete subtree of frozen current projections and drawn references, never the
host or siblings. Free items paint in their level's unified current free-item
order above that level's grid content; nested Canvas content remains clipped
inside its mount and below the enclosing level's free items, with occlusion,
picking, and reporting following the same order. Child-only free placements
validate and prepare through `preflight`, `layout_report`,
`render_for_picking`, and `render` without re-rendering the subtree, rerunning
on failure, or bypassing ancestor clipping.

Plot-area `align` declarations remain level-local: each nested Canvas
level resolves and validates its own direct member addresses and merges
overlapping classes during preparation, while sibling levels and repeated
mounts stay isolated.
Authored legend panels (entries, multi-group sections, colorbars, image and
callback-built keys), same-level and downward multi-step
`CanvasLegendPolicy::PerPlot` `Legend::from_panel` routes, and local
`CanvasLegendPolicy::Shared` guides with automatic outside placement or a
same-level `Legend::shared()` route participate in the same native preparation,
materialization, font census, measurement, feedback, freezing, paint batches,
report and text ownership, and picking at every nested Grid, Split and Free
level. Authored guides keep the level's effective theme (including inherited
parent theme); callback-built keys evaluate once per declaration identity per
operation. Per-level Shared contributions, domains, formatters and
`LegendContent` edits/`LegendRef` owners include only that level's direct
participating (non-Hidden) plots; parent/child levels, same-name sibling levels
and repeated mounts of one subtree retain separate contributions, domains,
automatic placement, destinations and text paths. Single-step route names,
cells and canonical Free paths resolve only in their own Canvas level; a
multi-step route drills downward one Canvas level per step to a direct
PerPlot Plot occurrence, using each level's own grid, named and canonical Free
namespace without rescanning unrelated levels. The source level releases its
local guide slot, the destination uses the source Plot's resolved theme and
terminal edits, and full source and destination text and pick paths remain
distinct. Each source guide formats once without domain retraining. Descendant
Shared content cannot be split or routed in part; a descendant under Shared
stays dormant. Absent or Hidden legends/plots remain dormant; Hidden plots
contribute no Shared guide, formatter or font. Invalid sources, incompatible
Shared domains and duplicate claims at any level fail atomically before
callbacks; a source claimed by ancestor and descendant destinations reports
both addresses. Cross-level Shared combination remains unsupported and is
explicitly rejected.

Nested Canvas and `Faceted` placements retain complete Matrix and Marginal
children. A shared measurement span uses the nested Joint plot area, excluding
both the density tracks and the enclosing Canvas decorations.
Grid recipe panels retain nested grid Canvases in `Full`, `Layout` and `Style`
using the ordinary `canvas` source. Each child owns its grid, local names,
reservations and two independent theme slots in Full and Layout. `Style`
matches each level by its own panel roles and retains explicit child themes
and inheritance, without changing local defaults. `Layout` retains the container
and strips its leaves recursively. A member path may end at a vacant slot
but cannot descend through it. Resolve aliases and reject duplicate claims
even before a slot is filled; only actual Plot members participate in
scientific preparation. `Canvas::panel_named(path, item)` and Python
`canvas.panel(path, item)` take a complete grid `PanelPath` to fill such
a slot, using its entire footprint. A path fill never replaces a mount or
occupied leaf. Shared axes use the new content at preparation, including
font-independent `Recipe.check`; no old limits or ticks are supplied by
the template.

Scientific `Plot` element discovery,
readback, atomic editing, replacement, same-panel reordering, removal, and
`data_roles`/`data` access support full prefixed `PanelPath` selectors across
nested grid and free panels (rejecting covered cells, containers addressed as
plots, and invalid paths). For both `elements` and `element_ref`, a parent
reference supplies the path. Otherwise a single Plot, Layer or Element panel
can be inferred, but multiple such panels require a `PanelPath` even when a
filter would leave just one match. An explicit root or nested Canvas path
addresses that layout level itself, never its descendants. A declared empty
panel has no roots. Whole-tree `data_roles` visits plots and directly bound declarations
in grid row-major order followed by free panels recursively. Unqualified
`data` still requires a unique scientific primary layer.
Manual queries, `PickFrame`,
`Output::drawn_element`, text metrics, and scientific results share one nested
declaration identity that retains the root ID, ancestor attachment identities,
leaf placement identity, and canonical `PanelPath`: re-attaching the same
child snapshot to another root, another anchor, or overwriting the same
ancestor anchor invalidates old references, while `clone()` and non-replacing
edits preserve them. Existing root-only paths, plots, picking, fonts and
free-panel behavior are unchanged.

Python mirrors nested Canvases through `Canvas.subgrid(row, column, canvas, *,
row_span=1, column_span=1)` (returning the same Canvas) and `Canvas.panel(...)`
with the same grid, spanning, named/overwrite and free-rect forms as `Plot`.
Insertion snapshots the child Canvas's current native declarations, callback
roots and projection roots with no live alias (rejecting non-`Canvas` in
`subgrid` and image options or mixed keywords in `panel`). Copies keep
independent root references, grid overwrites retire evicted nested anchors
(including covered spans) without affecting free panels, cyclic callbacks stay
GC-collectable, re-entrant parent edits and unsupported native structures fail
atomically, and frozen outputs (including direct publication terminals) retain
only effective custom projection roots. Full prefixed `PanelPath` selectors
distinguish repeated local names across `LayoutReport.rect`,
`Output.text_metrics`, `PickFrame.project`/`unproject`, pick hits, and nested
scientific `Plot` element/data access and edits (binding declaration-scoped
callback roots and binding edit/replacement callback roots to the enclosing
top-level attachment anchor; edits, replacements and removals retire stale
roots while preserving sibling declarations). Nested reserved and vacant slot
anchors bind through `RectRef.slot(row, column, *, owner=None)` (accepting
`PanelPath | tuple[int, int] | str`, defaulting to root, reusing
`panel_selector` and native `RectRef::slot(...).slot_owner(...)` with no
duplicate Python lookup/validation) and retain their owner across
`LayoutReport.rect`, `Placement(..., slot=/box=)`, `Canvas.panel(Placement)`,
`compose`/`Output.compose`, `PlacePoint`/`BoxTarget` and `ExportRegion`.
Native unsupported nested-Canvas boundaries remain unchanged.

#### Context and detail plots

`Canvas::facet_zoom(source, layout::FacetZoom::x(lo, hi)?)` acquires one
`FacetPlotSource` and creates an ordinary grid with named `context` and
`zoom` plots. `y` selects the vertical window; `xy(x0, x1, y0, y1)` selects
both. Windows use typed `AxisWindow` bounds. `ZoomSide` sets the detail
track's position (default `Right`); `zoom_ratio` is its finite positive
weight relative to the context's unit weight (default `1.5`). Both mounts
retain the original data, source identities and theme slots. A detail
window does not filter input observations or request a local fit.

`layout::ZoomRegion::new(context, zoom)` relates two single-area Cartesian
plots by path relative to the declaring Canvas. `set_zoom_region` replaces
an existing pair in place or appends it. `get_zoom_regions` borrows the
ordered declarations. `remove_zoom_region` leaves the plots in place.
`inherit_axes` selects distinct primary axes (initially none; the factory
selects each omitted axis). On each preparation the detail reads the
context's resolved window, including its range group, exact temporal bounds
and consumed automatic feedback. It contributes neither training bounds
nor feedback to that window. Reject cycles, multiple donors and a range
group claiming an inherited axis. A window edit through `Canvas::axis_in`
detaches that axis. Resetting to auto then uses the detail's own data;
reinstall the relationship to follow the context again.

The optional `source_window` fixes only the marked region in context
coordinates. Otherwise infer the bounds from the detail's winning projection
using the inset correspondence rules and check nonempty literal units as
for shared ranges. `show_region` and `connectors` default to true and are
independent. Clip the reference band and boundary to the context plotting
area excluding break gaps. Connect the two facing corners of the visible
region to the detail plot area in the common Canvas frame. These derived
`ReferenceBand` and `Connector` components belong to the declaring Canvas,
have no source rows and freeze with that occurrence. Edit the relationship
as a whole; the links are not additional user connector declarations.

Full Canvas recipes retain ordered `[[canvas.zoom_regions]]` declarations
with `context` and `zoom` panel paths, `inherit_axes`, optional explicit
`source_window`, `show_region` and `connectors`. Linked context and zoom mounts
share bindings for the same captured inputs, including direct vectors.
Unrelated mounts keep independent implicit bindings.
Inferred source windows and derived bands or connectors are never
serialized separately, so rebinding retrains the live relationship. Layout
retains the ordinary fillable panels and track weights without the
relationship; Style omits the relationship and preserves the receiver's
declarations.

#### Scientific plot-area insets
`Plot::inset(child, rect)?` snapshots an owned or borrowed exact-family child into the parent
declaration and returns a new plot with default options; `Plot::inset_with(child, rect,
InsetOptions::default().source_window(AxisWindow2D).connectors(bool))?` supplies non-default
source-frame and connector options. `rect` is a `LayoutRect::fraction` or `LayoutRect::pixels`
measured from the parent final scientific plotting-area top-left (not the parent frame).
`AxisWindow2D` carries one validated typed `AxisWindow` per axis: numeric pairs for continuous
numeric axes, or matching date/instant/duration bounds for the corresponding temporal axis.
Repeated attaches append declaration slots in declaration order; nested insets use further
original slots. The public child `PanelPath` appends `PanelPath::inset(index)` to the parent
panel path. A child can be a single scientific plot, a row-partitioned Plot,
a Matrix, or a Marginal. Matrix and Marginal cannot host insets
on their composite frames. A row-partitioned parent requires an explicit
`InsetOptions::facet(original_key)` or `InsetOptions::target(ViewTarget)`. Each
occupied parent selected by a declaration gets one separate occurrence; duplicate
paths do not repeat it. Empty intersections are excluded from `Each` and rejected
as explicit targets. `panel.facet(key).inset(index)` uses the original declaration
slot, including gaps left by declarations targeting other panels. The child
inherits from that actual parent and uses that parent's projection for source
marks. Edits are isolated by mount and original key; replacing the split retires
the derived occurrences and their local edits, while display reordering keeps them.

A Matrix or Marginal parent requires `InsetOptions::target` with
`ViewTarget::panel` or a nonempty `ViewTarget::members` batch. Each path must
be one local `.matrix(x_key, y_key)` or `.marginal(Joint | Top | Right)` step.
Validate the whole batch, reject masked cells and wrong kinds, and attach
once per distinct occupied region. A root path, facet selector or `Each` does
not select a region; Joint is never implicit.

Both native marks and mounted drawings can host insets. Use the final
`RectRef::plot_area` of the selected region for placement and clipping, and
its actual physical projection for source marks. In particular, Right uses
statistic x and measurement y. A native Matrix diagonal retains its full cell
plot area and projects the density through its own statistical window.
Native regions acquire no separate scientific producer. A mounted drawing's
own frame, axes, theme and identity remain authoritative. All ancestor clips
apply even where a strip lies outside Joint.

Append the original declaration slot to the region path. One batch uses one
slot, after earlier host declarations and any insets already on the selected
drawings. Unselected regions can have gaps. Rebinding a drawing reinstalls
parent declarations at those slots; a conflicting draw-local slot is an
error. The snapshot returned by `get_panel` includes the installed insets.
A retained mount keeps its edits; replacing a drawing retires local edits
and references below it, without affecting siblings or frozen outputs.

A row-partitioned inset owns a single assigned frame, with its native facet
tracks, strips, shared titles and guide. Only occupied cells register producers.
Each consumes its selected original rows and IDs; the partition coordinates
fixed and free axes, local overrides, and measured domain and gutter feedback
within this mount. Retained empty intersections keep their panel rectangles,
themes and decorations without a scientific area, axis, result or data owner.
The inset frame itself has no scientific projection. Append `.facet(original_key)`
to its path to select an occupied producer for projection, borrowing or editing.
A further `.inset(slot)` is relative to that producer's final plot area.
Resolve local selections on the partition before mounting; display order and
empty cells never renumber keys or nested declaration slots. The same root
operation measures and freezes all levels, including repeated mounts.

A composite inset measures one outer frame. Append `.matrix(x_key, y_key)`
or `.marginal(Joint | Top | Right)` to the inset path to address its actual
regions. Matrix keeps its variable tracks; Marginal keeps its Joint measurement
axes linked to the corresponding strips, including retained native densities.
A mounted drawing retains its own occurrence, theme, axes, results and original
row identities. It can itself host further insets. A native region remains a selector on the composite
and can prefix an explicit inset slot. Masked cells, missing slots and wrong region kinds fail.
A linked drawing clips to its own frame and all enclosing inset clips, not to
the central plot area of the composite. A partially visible pixel inset still
measures the full assigned frame.

[Scientific Plot inset recipes](09_DATA_ADAPTERS.md#scientific-plot-insets)
keep original slots and parent targets. Full rebuild installs the declaration
once through the native host; Style matches child appearances at those slots.
Recipe science checks prepare the actual children with their parent themes.

Inset source-window/connector behavior has four states: (1) neither a source window nor
connectors adds no parent frame, connectors or annotation paint batch and requires no
parent/child coordinate correspondence; (2) an explicit `source_window` marks that parent-data
region with an outline in the parent actual projection, without connectors, without changing the
child window and without expanding the parent domain; (3) `connectors(true)` without
`source_window` infers the parent frame from the child same-operation actual final window
(including automatic margins or explicit limits) only when both parent and child axes clearly
correspond and the child has a single scientific area; (4) an explicit `source_window`
with `connectors(true)` marks that parent region and
draws four corner connectors, allowing different parent/child scientific coordinates while
leaving the child window untouched. Row partitions, Matrix and Marginal require
an explicit parent window for connectors; no facet, variable pair or Joint is
selected implicitly. Explicit windows are projected on the winning parent axes
(including reversed, temporal and built-in log/nonlinear scales), remain clipped to the parent
plotting area and ancestor inset clips, and never retrain or expand a domain. Frame and connector
segments are clipped exactly to the visible parent plotting area, so even a source window far
outside the parent domain keeps precisely clipped visible edges. Open-break gaps subtract only
their open strips from those clipped segments, preserving strokes on break-boundary endpoints;
canvas-space gap bounds and projected window endpoints are taken from the same frozen parent
projection so no stroke crosses a gap and boundary edges are not lost. Statically detectable
explicit-window errors (wrong temporal kind or numeric/temporal mismatch, categorical axis,
invalid built-in scale domain, endpoint inside an open break, parent custom function scale or
joint custom 2D transform) fail at attachment and are checked again against the final parent
configuration before preparation; projection-dependent errors such as a non-finite or degenerate
projected frame fail during preparation. Parent custom function scales and joint custom 2D
transforms always fail explicitly because projecting would rerun user callbacks or approximate
them. Automatic inference requires the same continuous axis family and equal built-in
`AxisScale` on each side (equal temporal kind for temporal axes), converting exact child
temporal windows through the parent temporal origin; categorical axes, differing parent/child
scales or axis families, custom function scales and custom 2D transforms report the missing
explicit parent region and direct the caller to provide `source_window` or disable connectors.
For measured numeric axes, convert the child window into the parent’s effective
[scientific units](10_SCIENTIFIC_UNITS.md). Automatic correspondence requires
compatible measurements on both sides. Titles and column names do not establish
compatibility. Source geometry is computed once from the same prepared
parent and child final projections without re-running child preparation or user callbacks and
without substituting sample extrema for actual auto windows.

Each inset child is registered in the same root preparation, font census, feedback, freeze,
replay and picking operation as its parent, with its own registration, axes, guides,
scientific results, prefixed component address and full `PanelPath`. Child effective theme
follows G24d: explicit child theme, otherwise the actual parent effective resolved theme
(including parent default or Publication), then the child text layouts and kind text defaults; a
child local default never overrides a real parent. Child root sizing ignores its standalone size
request and measures the child root frame inside the exact target box derived from the parent
final plot area; the child plot area and independent axes/domain are then measured inside that
frame. Insets never resize or move the parent plotting area or root dimensions.

Insets paint after parent content in declaration order through the same captured backend, with
every child batch clipped to its target/parent plotting area while retaining child-owned paint
batches, report nodes, `RectRef::panel`/`plot_area` rectangles, text metrics/outlines, guides,
annotations and picked elements/projections. A source-window frame and optional connectors are a
parent-owned `PaintRole::Annotation` batch painted after parent content and immediately before
that child inset in declaration order, derived from the parent effective theme reference and
connector strokes and clipped to the visible parent plotting area; nested occurrences use their
own parent plot area and ancestor clips. Nested Canvas panels and recursively nested insets keep
the complete prefixed path and global coordinates; the parent panel does not claim descendant
inset paint ink. Root and nested configuration remains bounded by the existing layout feedback
rounds and failure addresses. Scientific element discovery, readback, metadata, atomic edits,
replacement, same-panel reordering, removal, `data_roles`/`data`, text metrics/outlines,
picking, scientific results and `Output::drawn_element` resolve inset occurrences by their
prefixed `PanelPath` with a real root, ancestor attachment chain, fresh per-mount placement
identity and declaring panel across Plot and multi-level Canvas mounts; repeated mounts of one
child snapshot and native authored path-text declarations remain isolated, while stale,
replaced-ancestor and foreign-root references reject explicitly. Inset structure editing remains future work.

Python and the ndarray and Polars adapters expose the inset declaration and the same source-window/connector options. `Plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)` snapshots a child Plot into the parent and returns the same parent object; a bare four-tuple `(left, top, width, height)` is a fraction of the parent's final plotting area while `LayoutRect.pixels(...)` is explicit CSS pixels. `source_window` is a read-only `coordinates.AxisWindow2D(x=(lo, hi), y=(lo, hi))` value reusing the native typed numeric/date/instant/duration axis-value parsing and preserving nanoseconds, timezone metadata and fold without changing the child window; `connectors` requests connectors (and native automatic parent-frame inference when no explicit window is supplied). Python `facet` and `target` bind the real core `InsetOptions` selection and reuse the shared `ViewTarget` conversion for one raw/crossed original facet key, a `PanelPath`, a `PanelPath` sequence, `"all"` broadcast or a `PanelSelection`; `facet="all"` is the literal original key `"all"`, never broadcast, `facet` and `target` are mutually exclusive, and a faceted parent requires an explicit selection. Explicit selections validate occupied panels (empty intersections are excluded from `"all"` and rejected as explicit targets). Python Matrix and Marginal require a local region path or nonempty sequence of such paths as `target`. Callback roots follow each distinct region and the original declaration slot, including on rebinding and detached `get_panel` snapshots. Both Rust adapters export core `InsetOptions` and forward `.inset_with(child, rect, options)` to the same native snapshot while retaining their exact family, lookup and binding metadata. `PanelPath.inset(index)` accepts `SupportsIndex` under the existing nonnegative logical-index protocol. Selected children live at `PanelPath.root().facet(key).inset(index)` (or `PanelPath.root().inset(index)` on a single-panel parent) with further nested `.inset(...)` steps; broadcasting mounts independent occurrences at each occupied panel path. The actual prefixed `PanelPath` threads child text metrics/outlines, element discovery/readback/edits/replacement/removal, projection (`PickFrame` and frozen `Output` retention), picking, nested insets and repeated Canvas mounts. Attachment snapshots the receiver and child before arbitrary rect/target conversions and `PanelSelection` resolution, which may re-enter and edit either owner without retaining native borrows; stale commits fail atomically while preserving re-entrant edits and original Python exceptions. Child configuration and callback/projection roots are isolated by actual selected panel path and snapshot across copies, GC, and mutable child edits: per-panel broadcast edits retire only that occurrence's callback slot, fresh split replacement retires edited occurrences and recreates roots from the retained base child roots while display reordering keeps them, and nested Canvas mounts and repeated mounts prefix and clone independent roots. The child Plot object is not retained, and GC releases each retired occurrence root without losing sibling or base callbacks.

#### Independent numeric, temporal and categorical axes (Canvas)

`coordinates::Axis::{bottom,top,left,right}(input)?` takes one of:

- Explicit limits: an `AxisWindow` or a strictly ascending pair of like
  endpoints (finite numbers, Gregorian `Date`, `Timestamp` or signed `Duration`).
- Automatic limits: `NumericValues`, `DateValues`, `TimeValues`, `DurationValues`
  or the corresponding `data::AxisValues`. Skip null slots for training.
  Reject any present nonfinite number and sources with no present values.
  Even a two-value vector uses the native automatic margin and scale rules.
  Constant sources use the native singleton expansion, including the source
  unit for elapsed time. Breaks and reversal do not change training.
- Ordered categories: `CategoryValues`, `RawKeyValues`, or the corresponding
  `AxisValues::Category` / `AxisValues::Keys`. Skip nulls. Reject empty or
  all-null sources, unavailable keys and nonfinite floats, including inside
  tuple or interval keys. Each distinct original `RawKey` owns one band, in
  first-observed order. `category_order(keys)?` instead requires a permutation
  of the whole key domain, with no repetitions, omissions or extra keys.

`get_values()` borrows the original vector with its name, order, validity
and source metadata; window-only axes return `None`. Automatic bounds are
never written into `AxisOptions`. A matching explicit limit override retains
the vector; `window_auto()` resumes training from it. Without a vector,
clearing the only window is invalid.

For categories, distinguish source slots from tick indices. `get_values()`
retains repeated observations, nulls and any original keys behind a projected
string column. `get_category_keys()` borrows the final key sequence; index
`i` identifies both the original key for the supplied tick and its
`TextTarget::tick_label` slot. Band `i` spans edges `i` and `i+1` in
`[0,n]`, with center `i+1/2`. Apply the categorical rounding rules above
after orienting the bands. The first band starts at the left or bottom by
default. Reversal changes physical positions only. Neither category bands
nor labels create continuous `AxisValue` endpoints or exact `get_major()` ticks.

Resolve displays with the ordinary `Labels` policy (humanized by default).
`Axis::labels(policy)?` sets the local policy; a Canvas policy supersedes it.
`category_label(key, text)?` assigns a verbatim rich label to an existing
original key, taking precedence over both policies. `get_category_label(&key)`
borrows that authored override, not an automatic display. Validate distinct
keys for colliding label content across the full domain before placement or
replacement, and again with the current Canvas policy at preparation. A style
or alternative description alone cannot distinguish identical text.
`category_labels(selection)?` limits label eligibility for font admission,
measurement and painting without changing tick membership or indices.
The selected labels use their actual category cells and complete text requests.

An axis is a complete native panel, even as the only content. Pass it by
value or reference to the ordinary panel, span, name and replacement
operations. Admission
precedes replacement, including rejecting breaks that remove the whole
window or contain an explicit tick. It has no observation rows or hidden paired axis and
does not supply Plot range groups or guides.

`axis.options(AxisOptions::new().label(title).reversed(true))` replaces
presentation options, retaining the window and any exact ticks unless
explicitly changed. On `get_options()`, `get_axis_limits()` reads the pair
of original `AxisValue` endpoints and `get_tick_generation()` reads the
authored `AxisTickPolicy` as on Plot. `.major(MajorTicks::exact(ticks))`
takes `AxisTick<P>` or `(P, Text)` items. `get_major()` retains the typed
positions and rich labels. Exact ticks take precedence, keeping input
order on a reversed scale. Use the native locator for the window kind.
Use the actual scale, breaks and assigned span for projection and generation.
Locators receive the actual Canvas anchor, resolved domain and allocated
span, without a Plot identity.

Prepare temporal windows in integer days or nanoseconds. Subtract the
exact origin before projection. Use `AxisOptions::time_generation` and
the [time presentation rules](06_NUMERIC_PRESENTATION.md): an instant
axis inherits a common explicit zone across all valid source instants
(the endpoints alone for a window-only axis), otherwise UTC, subject
to the locator's zone override. Numeric scales, breaks and numeric major
policies do not apply to time. Admission rejects numeric minor ticks, minor
labels, a retained minor formatter and conversion metadata (`result_unit`)
even on hidden independent time axes. `MinorTicks::none()` disables ticks;
clear a retained formatter separately with `minor_format(None)`. A generated
context note is measured and frozen outside the title, including on top and right.

##### Independent parts and tick bands (Rust)

`Axis::show_labels(bool)`, `show_ticks(bool)`, `show_spine(bool)` and
`show_title(bool)` independently request the tick text, tick strokes,
spine (including break marks) and title. All default to true. Read the requests with
`labels_visible()`, `ticks_visible()`, `spine_visible()` and `title_visible()`.
These local choices survive `options(...)`. They neither alter the original
title or tick declarations nor turn on unrequested minor labels.
`AxisOptions::visible(false)` hides the entire panel contents, including
any band derived from that axis. The theme still controls which strokes
exist and the text visibility rules still apply.

`coordinates::Ticks::major(&axis)` and `Ticks::minor(&axis)` capture the
source declaration for a standalone Canvas panel. Pass the band by value
or reference wherever a native axis is accepted. A band has its own
presentation: marks of one level, no spine, break marks or title. Major
labels are on by default and minor labels are off, independently of the
source's part switches and minor label setting. Override either with
`show_labels(bool)`; inspect `labels_visible()`, `is_minor()` and
`get_axis()`. The latter borrows the original declaration.

Major bands accept all independent axis kinds. At placement a minor band
requires a numeric axis with enabled `MinorTicks`. Absent or disabled
minors and temporal or categorical sources are errors, even if hidden.
A configured minor policy producing no positions after projection-domain,
break and major-coincidence filtering yields an empty band.
Validate scientific declarations before applying display choices.

Use the same projection, measured cells and frozen paint batch as the
independent axis. A minor band retains the minor stroke length, label size,
indices and `minor_tick_label` / `minor_tick_explanation` addresses.
An omitted part reserves no stroke, gap, font or text extent. Omitting
labels omits their numeric explanations and temporal context too.
For a marks-only natural span with no selected text face, use the half-em
estimate in place of a measured zero. For vertical minor labels, estimate
the deferred gutter and allow a rotated explanation line when a formatter
is configured. Measure the actual minor text before placing its explanation.

##### Ruler declarations in recipes

A grid panel, composition base or ordinary placement can declare `axis` or
`ticks`. For example, `axis={side="top",options={window=[0,10]}}` declares a
window. `axis={side="left",values={binding="groups"},values_type="keys"}`
trains from the replacement vector. A configured window on a data-backed
axis retains that binding. `categories.order` is present only for an
authored permutation; automatic order follows the current observations.
Category overrides use raw keys and original `Text`, as do exact tick labels
at their typed positions. `axis={source={panel="survey",axis="x"}}` borrows
the named supplier, which determines the side and scientific options.

`ticks={band="minor",show_labels=true,axis={source={panel="survey",axis="x"}}}`
keeps the entire axis declaration, including settings suppressed by the band.
Grid references resolve in their own Canvas. Placement references resolve
against the actual base; a placement list alone has no supplier until mounted.
A borrowed ruler cannot be its own base. Canvas Layout removes the content.
Canvas Style matches axis and major/minor band roles, transferring visibility
and compatible text and format requests while preserving the receiving
side, supplier, data, window, units, positions and text content.

##### Borrowed panel axes (Rust)

`Axis::from_panel(path, axis)` creates a Canvas axis panel that borrows one
placed Plot's effective axis without binding independent values or removing the
supplier's own axis. Pass an anchor name, a zero-based `(row, column)`, or a
`PanelPath`, together with an `AxisRef`. `get_source()` borrows the declared
`(&PanelPath, &AxisRef)` (returning `None` for standalone axes). `AxisRef::X`
uses the bottom orientation and `AxisRef::Y` uses the left orientation.

The source path is resolved at Canvas preparation on each layout, supporting
forward placement before the supplier Plot is inserted, panel names, spanning
anchors, nested Canvas levels (single-step paths resolve strictly within the
declaring level's namespace with no outer fallback; multi-step paths drill
downward through nested Canvases, such as
`PanelPath::from("results").panel_named("source")`), and re-resolution after
panel replacement without affecting previously frozen `Output`s. After a
placed Plot, the path may continue through one or more
`PanelStep::Inset(slot)` steps, resolving each actual prepared inset level by
its original declaration slot through arbitrary inset chains on root or nested
Canvas mounts (for an inset child itself or any descendant inset). At a
composite, name the actual region before its inset slot, for example
`PanelPath::from("study").marginal(Right).inset(2)`. At a partition,
name the occupied facet before continuing to its inset. Reject root, bare
regional selectors, missing slots, dangling anchors, covered cells, non-Plot
parents, invalid suffixes and unsupported sources with prefixed errors.

A row-faceted supplier requires one original `FacetCell`, e.g.
`PanelPath::from((0, 0)).facet("B")` or
`PanelPath::from("study").panel_named("results").facet(("S", 2))`.
Resolve the anchor in the declaring Canvas and match the typed key among
that mount's occupied producers. A bare partition, a display label in place
of a different raw key, an unobserved cross or a second facet step is an error.
A shared domain does not make the partition itself an axis supplier.

Canvas rulers, tick bands, ordinary Plot grids and borrowed rails consume
the selected cell's effective primary or supported secondary axis, including
local edits. Use the same occurrence for text requirements, sizing and
the accepted measurement. Even a sibling waits for the selected facet
plan, never a preliminary probe. Repeated mounts keep separate assignments;
failed trials roll back their suppliers. Frozen replay and live copies use
the same selected ticks without rerunning supplier callbacks.

Borrowed panel axes support primary continuous numeric, temporal and
categorical axes (`AxisRef::X` or `AxisRef::Y`) plus ordinary numeric and
temporal secondary axes (`AxisRef::secondary(side, index)`) on eligible
Cartesian panels inside root or nested `Canvas::grid`,
`Canvas::split`, or free-panel placements, including categorical `Bar`
suppliers without a direct numeric X column and placed Plot suppliers reached
through an inset path chain. Inset suppliers are measured from their parent
Plot's settled plotting area and reused by every borrowed axis, tick band and
GridLines declaration from the same layout attempt without independent
rendering, extra feedback rounds or duplicate supplier callbacks; failed Shared
layout trials roll back their inset measurements with the rest of the trial
so retries never reuse stale geometry.
Numeric axes retain automatic ticks, explicit/rich `exact` ticks, function and
multiplicative locators, major and minor tick bands, logarithmic and custom
scales, reversed direction, axis breaks, numeric units and explanations, and
Canvas `range_group` domains. Temporal axes retain the supplier's Date,
Timestamp, or Duration kind, exact origin-relative projection before any
floating-point conversion, timezone/DST and nanosecond metadata, reversed
direction, exact or generated ticks, frozen labels, title, and temporal context
note, without re-running time locators or formatting. Categorical axes retain
the supplier's complete ordered original `RawKey` identities (including
boolean, integer, string and tuple keys), final category order, aliases,
category label selection eligibility, every tick mark, native ordered band
centers and directed page-origin projection without treating categories as
numeric values. A single-panel Heatmap also supplies both primary axes.
Its producer assigns the columns from left to right and the rows from top
to bottom, after fitting category labels and cell annotations. Live Canvas
axes, tick bands, Plot rails and borrowed grids share the selected tracks
from that layout attempt. Frozen Axis and tick-band placements retain those
same tracks. Each consumer maps both edges of every track proportionally
onto its own span, keeping the source order, labels and midpoint ticks even
when the cells have unequal widths or heights.

Beeswarm and Waterfall share the native numeric X and measured category Y
axis planner. Beeswarm groups observations into category bands; sorting for
packing preserves each point's original input slot and source row. Waterfall
assigns a separate band to each contribution, in input order, even when
several contributions have the same key. The key comes from that input row,
never from a displayed label. The base and terminal totals are annotations
with reference lines, not additional stages or category ticks. Their shelf
is outside the axis and grid span. Row zero starts at the bottom by default;
reversal changes physical direction without renumbering slots. Copies use the
selected band edges, and grids use their centers. Both plots also supply
declared secondary axes under the rules below.

Drawing supplies the primary axes named by `.axes(...)`, each with its
own explicit or trained domain. A declared axis hidden by an effective
visibility override validates normally but supplies no ink. An omitted
primary axis is unavailable for borrowing even when layers use that
coordinate. A numeric, temporal or categorical axis does not need a second
declared axis on the perpendicular side. Secondary declarations keep their
own same-side indices; an independent secondary with its own domain can be
the only ruler. A fallback CSS pixel span cannot supply a scientific domain.

Secondary axes support `Converted` unit transforms (including decreasing
affine mappings, reciprocal mappings when the primary domain admits them, and
application transform functions, on either numeric or temporal continuous
primaries), `Independent` numeric axes (with reversed direction, nonlinear
scales, open breaks, and inherited rich `Text` exact ticks), and `Independent`
temporal axes (`Date`, `Timestamp` with exact nanoseconds, timezone, offset and
DST fold, and `Duration`, with reversed direction, generated or exact rich
ticks, and temporal context notes as supported by the supplier). Side-relative
zero-based indices preserve multiple declarations on one side, including hidden
declarations, and reject missing indices. Borrowing reuses the supplier's
effective same-round title, major/minor labels (retaining rich `Text` trees and
empty-label gaps), explanations, units, temporal context note, original
operands/temporal values and source slots, visibility and part rules, source
tick kind, and frozen mapping (scaled range, direction and break map), then
re-projects and re-measures on the destination panel span without re-running
transform, scale, locator or formatter callbacks or deriving positions from
supplier pixels. Converted secondary labels and picked values remain in the
secondary axis's own quantity rather than the transformed primary quantity.
The destination axis and `Ticks::major`/`Ticks::minor` bands retain the original
`AxisRef::secondary(side, index)` for text targets, tick-band faces, temporal
context ownership and `GuideHit::AxisTick` hits; title-override and independent
part switches follow the ordinary borrowed-axis rules. Temporal options on
non-temporal secondary axes, numeric exact ticks or nonlinear numeric scales on
temporal secondary axes, minor bands on temporal secondary axes, converted
secondary axes on categorical primaries, floating axes, whole facet groups,
non-Cartesian coordinate systems, and the other specialized grid families
(`Matrix`, `Marginal`)
are rejected with explicit errors.

Admission rejects conflicting declarations on a borrowed axis: `major(...)`,
category mutators, and any `AxisOptions` setting or reset other than
presentation-only `visible(...)` and title `label(...)`. The four independent
part switches (`show_labels`, `show_ticks`, `show_spine`, `show_title`) and
standalone `Ticks::major(&axis)` / `Ticks::minor(&axis)` bands work on borrowed
axes; `Ticks::minor` requires enabled `MinorTicks` on the resolved numeric source
axis, even when hidden. Omitting labels omits borrowed major/minor explanations
and temporal context too.

Borrowing consumes the supplier Plot's already-measured domain, scale
evaluations, direction, breaks, title, units, major/minor ticks, frozen
`FormattedSet`s, and original pre-filter slots from the same layout round,
re-projecting and re-measuring on the destination panel's own physical span
(including unequal widths or heights). Neither the first nor any subsequent
borrowed axis re-runs supplier locators, formatters, or `AxisScale::function`
callbacks or adds extra layout feedback rounds. Ordinary `render()` builds
no pick index. Only `render_for_picking()` creates pick owners and emits
`GuideHit::AxisTick(AxisTickHit)`
at the destination panel's canonical anchor with the borrowed axis's scientific
tick identity, lossless mathematical operands, exact temporal `AxisValue`s
(including original nanoseconds and timezone metadata), or original category
`RawKey`s, and original pre-filter major/minor source slots. Independently of
pick indexing, every eligible captured Cartesian panel producer
retains compact frozen primary-axis state for later composition (title, selected
major/minor ticks and rich labels, source kind, explanation and temporal
context text, category count and label eligibility, frozen mapping and
pre-evaluated scaled tick coordinates for nonlinear scales). The existing
secondary-axis capture also retains one compact frozen secondary-axis snapshot
per declared secondary axis at render time (same-side declaration index,
visibility, title, measured major/minor ticks with rich labels, numeric
explanations, mapping and pre-evaluated scaled coordinates, and temporal
context). Panels without secondary declarations add no secondary copy, and
repeated borrowed copies reuse that snapshot instead of recapturing or
re-running supplier transform, formatter or locator callbacks. These frozen
snapshots retain the selected scientific tick operands and original slots
where filtering or reordering makes the drawing ordinal insufficient. They
retain no supplier `AxisScale`, formatter, locator or other callbacks or
source tables. Capturing them adds no supplier callback execution; alongside
them the projection metadata retains only the compact
prepared temporal bounds and ordered category/series metadata needed by typed
`PlacePoint::project` resolution.

##### Plot gridlines (Rust)

`coordinates::GridLines::major(&axis)` and `coordinates::GridLines::minor(&axis)`
capture an independent or panel-borrowed `Axis` (inspected via `get_axis()` and
`is_minor()`). Attach them to an eligible Cartesian
`Plot` via `Plot::component(item)?` (accepting `GridLines` or `&GridLines`
through `layout::PlotComponent`, inspected in declaration order via
`Plot::get_grid_lines()` and forwarded in place by the ndarray and Polars
adapters).

On a row-faceted Plot, `component(grid)?` selects every occupied panel.
`component_with(grid, target)?` accepts a Plot-local `PanelPath` or
`ViewTarget` (`facet`, `each`, `members`), without side or gap. Selection
uses the same original keys, occupied-panel validation and mounted paths as
component rails. A kept empty cell cannot receive or supply a grid.
`get_grid_lines()` retains the original grid declarations. The corresponding
`get_components()` entry exposes `get_target()` and carries that target on
reattachment unless explicitly retargeted.

Full Plot recipes retain each grid's axis declaration, band and original
target in component order. Rebuilding installs the grid on the rebound
Plot. Checking a Canvas resolves borrowed panels within that Canvas;
checking a standalone Plot requires its suppliers to be local. See
`09_DATA_ADAPTERS.md` for the component and Style fields.

Only selected declarations replace default grids, validate borrowed axes
(including hidden grids) or request tick positions in a panel. A skipped
declaration cannot shift another grid's breaks or non-numeric input.
Independent axes use the receiving panel's own span and numeric context.
`Axis::from_panel(PanelPath::root(), axis)` uses that panel's effective
primary or secondary axis. A single facet step selects the named occupied
sibling within the same mount. A Canvas source path starts at the enclosing
Canvas. When a selected grid needs a different supplier, its whole ordered
grid list uses the same trial's measured suppliers and is frozen with the
receiving panel, including on nested and repeated mounts.

Gridlines default to the target Plot's data area (`plot_area`), drawing above
the panel surface and below data marks inside standard `PaintRole::Grid` /
`LayerRole::Grid`, clipped to the target's real `plot_area` while preserving the
panel anchor and ancestor clip scopes. They consume no outside axis slot, add no
layout pre-pass or feedback rounds, and create no data pick hits. Strokes come
from the target Plot's resolved `AxisTheme.grid`; `None` draws nothing without
fabricating a stroke. When no `GridLines` are attached, built-in axes, grid,
default appearance, and overhead remain unchanged.

An explicit `GridLines::major` replaces the built-in default major gridlines in
its matching direction (`Bottom`, `Top`, or `AxisRef::X` for vertical X
gridlines; `Left`, `Right`, or `AxisRef::Y` for horizontal Y gridlines) without
affecting the perpendicular axis. Attaching only `GridLines::minor` preserves
built-in default major gridlines. Distinct explicit `GridLines` declarations are
retained and emitted in declaration order without merging.

Major gridlines accept standalone numeric, temporal and categorical `Axis`
declarations. Temporal positions use the exact origin-relative window and
the target's parallel span; a locator sees that target's owner. Categorical
positions cover every distinct key's band center in the declared direction,
independently of label selection and aliases. Neither path lays out labels.
Minor gridlines require a numeric axis with enabled minor ticks.

Beeswarm, Waterfall, Drawing and Heatmap accept the same grid sources and
replacement rules. Even a blank Drawing can receive independent or borrowed
grids without acquiring a frame, primary axes or gutters. Heatmap's built-in
grid follows the native major ticks, so a self-borrowed major grid passes
through the midpoints of the actual columns or rows, not the cell borders.
Cell outlines remain part of the marks. Independent and cross-panel grids
keep their own source positions on the Heatmap's final plot area, without
snapping to the target cells or changing their allocation. The usual
pre-mark paint order means opaque fills can cover the grid.

Borrowed sources include primary numeric, temporal or categorical panel axes
(`Axis::from_panel(path, AxisRef::X | AxisRef::Y)`) plus ordinary numeric and
temporal secondary panel axes (`AxisRef::secondary(side, index)`, converted or
independent, including inherited rich exact ticks), on standalone `Plot`s and
`Plot`s inside root or nested `Canvas::grid`, `Canvas::split`, or free-panel
placements. Secondary gridlines reuse the supplier's frozen scaled range,
direction, breaks and original major/minor or temporal tick coordinates with no
transform, scale, locator or formatter re-execution.
Categorical gridlines reuse the supplier's complete ordered native band centers
and projected directed page-origin positions, including ticks whose labels are
omitted by category label selection. Same-panel self-reference accepts
`PanelPath::root()` (standalone or inside any `Canvas` level) as well as the
panel's own `(row, col)`, panel name, or free-panel path within its declaring
`Canvas`, reusing that panel's accepted major or minor ticks directly.
Cross-panel references inside `Canvas` support named grid and free panels,
`(row, col)`, free-panel paths, spanning anchors, forward placement order,
same-level shorthand within nested Canvases (never falling back to an outer
level), downward multi-step drill-down into nested Canvases, terminal
original keys on mounted row partitions, and inset path chains after
a placed Plot (resolving original inset declaration slots on root
or nested Canvas mounts). A Matrix cell or Marginal region can precede an
inset slot, including through a nested composite inset. Resolve the actual child
supplier and consume its already-measured domain,
scale evaluations, direction, breaks, and major/minor, temporal or categorical
ticks from the same layout round (including the shared inset supplier cache)
and re-project them onto the target `plot_area`'s physical span (coinciding with
source tick marks under matching span, direction, and transform, and
re-projecting proportionally under different spans rather than copying pixels).
Nested and free-panel targets and sources retain full canonical prefixed owners
and fit-miss addresses rather than synthetic grid cells.

Gridline resolution never invokes major or minor tick formatters and never
re-runs transform, scale or locator callbacks for the same source axis in the
same context (including combining `GridLines::major(&axis)` and
`GridLines::minor(&axis)` from one standalone axis, self-reference, or borrowed
panel axes). Hidden source axes (`AxisOptions::visible(false)`) still validate
scientific and path contracts and suppress default major gridlines when
declared as major, while drawing nothing and invoking no callbacks. Explicit
prefixed diagnostics reject temporal or categorical `GridLines::minor` (primary
or secondary), `GridLines::minor` without enabled numeric `MinorTicks` (even
when hidden), temporal options on non-temporal secondary axes, numeric exact
ticks or nonlinear numeric scales on temporal secondary axes, floating axes,
non-Cartesian target Plots, unsupported specialized grid families
(`Matrix`, `Marginal`), Canvas-only paths on a standalone `Plot`, unsupported
subpaths (including unoccupied facet
keys and bare Matrix cells or Marginal regions), inset steps without a
preceding placed Plot, missing inset declaration slots, non-Plot inset parents,
missing occupied keys on row-partitioned insets, covered cells at any level, dangling anchors, and
non-Plot targets.

##### Plot component rails (Rust)

Attach a supported local `Element` outside the plot body through
`Plot::component_with(item, layout::ComponentOptions::side(AxisSide))?`, with
optional `.gap(css_pixels)?` specifying an exact finite nonnegative CSS-pixel
clearance. All four physical `coordinates::AxisSide` edges are supported.
`layout::ComponentOptions::get_side()` and `get_gap()` read back the options.

On a row-faceted Plot, every outside rail requires an explicit destination.
Pass `ComponentOptions::side(side).gap(px)?.target(target)` to `component_with`;
an axis or tick band retaining its own side also accepts `target` directly.
`layout::ComponentSelection` is the conversion type for these options.
A `ViewTarget::facet(key)` or Plot-local `PanelPath::root().facet(key)`
selects an occupied original level or pair. `ViewTarget::each()` and
`ViewTarget::members(paths)?` select sets of occupied panels. Validate all
members before attachment and recheck against the current partition before
preparing the Plot. Kept empty intersections have no rail or supplier identity.
`PlotComponentRef::get_target()` returns the declared target, if any;
reattaching a view preserves its target unless explicitly replaced.

Each selected occurrence measures and paints its rails under its resolved
theme. The facet grid includes the rails' hard and preferred sizes, measures
wrapping at the assigned width, and leaves the host axis gutters inside
the rails. `ComponentRail(index)` follows the complete mounted panel path;
the index counts outside rails in declaration order **before** selection.
Layout reports, text metrics and picks refer to that occurrence. A panel
`ElementQuery` selects only matching Element rail occurrences; an unscoped
Plot query still lists each declaration once. Local tree mutations require
the declaration rather than an individual facet occurrence.

`Plot::get_components()` returns a genuinely O(1) borrowed ordered
`layout::PlotComponents<'_>` view over the unique stored declarations and
compact declaration-order indices: `len()`, `is_empty()`, `get(i)`,
`iter()` and `IntoIterator` allocate no table and copy no element or gridline
payload. It exposes no indexing operator; callers use `get(i)`, then
`PlotComponentRef<'_>` methods `get_side()`, `get_gap()`,
`get_element()` and `get_grid_lines()`. Copying a view entry is lightweight
and accepted by `component` or `component_with`, revalidating the original
declaration and preserving GridLines breaks as well as a rail view's side and
gap. A bare live
`Element` still requires an explicit side through `component_with`; explicit
options in `component_with` override options carried by a view. Rail
declaration identities are generated and stored once at attachment, so
repeated renders of the same owner preserve references, attaching the same
element on two sides gives distinct identities, and installed references
combine the actual Canvas root ID, placement, ancestor chain and that original
rail declaration identity. Replacing an ancestor retires old references in its
subtree while sibling references remain valid, and unchanged Canvas clones
retain installed declaration identities. Owned and borrowed elements are
accepted, and the ndarray and Polars adapters forward `component_with` and
`get_components`.

For a Plot, including one mounted in a Canvas or inset, `ElementQuery::root()`
lists the Plot's scientific layers in draw order, followed by `Element` rails
and floating `Layer` and `Element` roots interleaved in attachment order.
This grouping implies no cross-domain paint order. Authored guide layers are
ordinary scientific roots: default paint order puts bands before lines after
primary marks, ordinary added content follows and panel notes paint last.
`move_elements` changes this actual paint and picking order while retaining slot
addresses, births and the declaration ordinal used by
`TextTarget::panel_annotation(i)`. Bare `Text`, legends,
grid lines and other components without a declaration tree contribute no
roots. A scientific slot filter never selects a component. Each component
root has no Element parent; its
`ElementInfo::order()` is its zero-based position in `get_components()`,
including intervening non-Element entries. Children use their own sibling
order. Roots, children and member selections have `ElementAttachment::Component`,
no layer slot and the actual declaring Plot path.

Configuration queries, properties and declaration snapshots use the installed
tree without layout or callbacks. The Plot indexes component roots by birth as
components are appended, with amortized constant index growth per attachment.
Descendant references carry that root birth and use the same lazy child
index as local Canvas panels. Positions are checked against live births,
never used as identities. Picking, text metrics and frozen extraction use
the same references, including repeated mounts and original row slots.

Native `Plot` and `Canvas` edits resolve the actual Plot occurrence, including
insets, before resolving a Component root and its descendant path. Local
property and row edits follow the same field, clear and overlap rules as
standalone Element panels. A property or removal batch may also include
scientific declarations and other installations; publish all changes together
only after validating the complete batch. Editing one mounting does not
modify another mounting of the same Plot.

Within a group, only direct sibling declarations can move together. Each
Plot occurrence has two distinct root sibling lists:

- Element rails move with their side and gap among Element rail positions
  across sides of the Plot.
- Local Elements, scientific Layers and closed Elements share one floating
  order. Their entire `Placement` moves, including target, anchor, fit and
  projection choices. Bare text, legends and other placements without a
  declaration root keep their slots. Picking follows the resulting paint order.

`Before` and `After` require a live sibling in the same list; `Below` and
`Above` refer to its beginning and end. Selected roots retain their relative
order and identity. Cross-list moves and anchors, scientific slots and roots
on another Plot occurrence reject even if their numeric positions coincide.

Removing a component root removes its attachment. Compact the mixed view
and update the positions of surviving roots in **both** lists. Only removal
of a placement changes subsequent floating ordinals. Replacement keeps the
attachment name, position and options, renews the inserted subtree and
preserves all other births. Validate the resulting local tree, including
responsive layout constraints. The additional rail kind restrictions apply
only inside a rail. Frozen captures retain their original identities.

A live placement in any enclosing Canvas prevents retirement of its valid
source, including a component root, descendant or member. Moving or editing
the source in place remains valid, as does editing an independent mounting.
Deleting a float releases its own target dependencies.

`Plot::component(item)` keeps its existing data-area behavior for
`GridLines`; passing `ComponentOptions` with `GridLines` explicitly rejects
the side option, while passing an `Element` without an explicit side rejects
with a diagnostic directing the caller to `component_with`. Supported rail
elements are local static geometry, real `Element::text` declarations
(including top-level text, distinct from the bare `Text` type), standalone
local path labels, `Element::image_asset`, `Element::frozen`, groups, and
recursive `Element::group.layout` responsive groups at any nesting depth;
validation is iterative rather than call-stack recursive. `Plot::component_with`
also accepts owned or borrowed `Path2D`, `Polygon`, `MultiPolygon` and
`Geometry2D` arguments, converting them through the same Canvas/CompositionSource
geometry-to-Element conversion into one real local `Element` declaration before
rail validation and attachment. Readback exposes that `Element` (never a
separate geometry component type) and preserves negative coordinates, holes,
fill rules and styles, actual measured size, picking, generated rail identity
and view reattachment. Geometry has no inherent side, so `Plot::component`
rejects a bare geometry argument with the same missing-side diagnostic; the
ndarray and Polars adapters accept owned or borrowed geometries through their
existing forwarding. An image or frozen fragment wrapped as an Element
keeps its editable local attachment, viewport, offset and group membership.
Its source stays immutable. Scientific pixel grids, markers, host-dependent
path labels and custom scientific callbacks are rejected explicitly.
Nested scientific Canvas boards are supported without an added rail
depth limit. Portable recipe capture (Full, Style, and Canvas Layout scopes)
rejects Plot elements as unsupported.

A Plot parent allocates one track per declared rail from its complete body
cell in declaration order, outside axes, titles, captions and guides. The
single quantized allocator uses checked finite CSS-quanta arithmetic, cancels
with the operation, makes left/right width allocation yield the horizontal
hard minima of top/bottom rails and makes top/bottom height allocation yield
the vertical hard minima of left/right rails; it never scales hard minima
below their constraints and returns a typed miss at the specific rail address
when capacity is insufficient. Side tracks consume element hard/preferred
sizes plus declared gap; cross dimensions and
natural/width/max_width/exact-size selection include rail requirements, and
a rail that cannot fit its track or parent fails rather than overlapping plot
content. Scientific domains are unaffected. Without rails, layout is
unchanged. Rails reuse the native `canvas::element_panel` source, intrinsic,
measurement and frozen plan for negative origins, responsive wrapping,
text/ink clipping, host theme, distinct rail element/text identity and
picking attribution that neither overrides nor aliases same-board original
element hits/text, text targets, report allocation and operation cancellation;
the selected plan is measured once in the existing feedback lifecycle and
replayed without callbacks during freeze or publication.

##### Plot floating placement components (Rust)

A complete `Placement` with an `at` or `boxed` target attaches through
`Plot::component(placement)?` or a readback `PlotComponentRef` and floats over
the actual plot area without adding a rail or changing scientific domains.
On a row-faceted Plot use `component_with(placement, target)?` with the same
explicit occupied-panel targets as outside rails, without side or gap.
The original floating ordinal counts all placements before selection.
A targeted component view retains that selection on reattachment.
Moving a declaration moves its selection with it. `ElementQuery` with
an occupied panel returns only the matching occurrences; unscoped queries
list each declaration once. Use `.declaration()` before modifying one
or selecting a member to edit across its occurrences.

Floating components do not reserve layout space. Moving an effective
legend releases its previous automatic space before the plot area is solved.
Local elements (including responsive groups),
`Text`/`TextPanel`, fixed assets and other natively placeable sources reuse
ordinary `Placement` preparation inside the same operation and captured plot
layout. Bare CSS coordinates are relative to that plot area's top-left; a box
or point may mix actual rectangle/axis components, projected data positions on
the plot's real reversed/log/temporal axes, corner targets and source-local
anchors. Every mounted Plot occurrence resolves its own plot area and relative
panel paths independently, including nested equal names, repeated mounts of
one cloned Plot and inset children. Implicit projection requests and
`PanelPath::root()` select the host itself. A self-contained bound layer makes
no implicit projection request. Explicit local targets and `projection_from` suppliers
resolve relative to its containing occurrence. In a row partition, a path
starting with a facet selects that sibling under the same Plot, including
any further inset steps. Names and grid addresses start at the containing
Canvas. A supplier does not change the host clip or train its axes.
A `RectRef::panel` may refer to an editable
placement whose final frame becomes known later. Its frame is resolved before
the floating content is prepared, without changing either item's paint order.
Removing or replacing a free panel still referenced by a surviving Plot's
floating target or source rejects before committing the edit.

A standalone local `Element` in an `at` or `boxed` placement owns one
component tree, including when only the target uses data projection.
Reattaching the placement installs fresh births throughout. The root and
its descendants use the host Plot's actual `PanelPath` and ancestor chain.
The same native viewport rules as editable Canvas placements apply: a
responsive group selects one plan per mount, reflowing for the target or
fitting its natural plan for explicit object fit. The reserved `Annotation`
batch, hit references, text metrics, outlines and frozen fragments all use
that plan and its effective clip. An opaque patch hides scientific marks
underneath and reports its own component reference without a layer slot.

A scientific `Layer` or closed `Element` in an `at` or `boxed` placement
exposes the supplied declaration as its `Component` root. A `Layer` read
from a Plot's primary slot exposes that family's children. An `Element`
read from a bound layer retains its inputs but has no public wrapper layer.
A role query for `Layer` includes floating layers; a `LayerSlot` query
selects only the Plot's own layers. `data_roles_at` and `read_element`
address the installed inputs, including their original row identities.
The Plot's `data_roles` and `data_roles_in` exclude component inputs.
Reattaching an installed placement renews the entire tree's identities,
remaps member overrides to those identities and preserves the edited
declaration, original rows and projection policy. Mounting it as Canvas
panel content instead gives it a `Panel` attachment.
Passing the complete placement to a finalized composition also preserves
its member edits. Preparation uses the installed declaration and its row
records, without adding a live component or pick target to the frozen base.

The component root birth and Plot occurrence locate the installation.
References to a different mount cannot select a namesake, even with
identical input rows. `ElementInfo` exposes the same editable fields as
the corresponding scientific placement. Native edits, including original
row overrides and authored child changes, use the same atomic transaction
as other components. Fixed family children retain their structural roles.
Replace like roots only, retaining the installed name (including anonymity)
and placement options. Removing a root deletes the entire placement from
the mixed component list, leaving no empty panel or layer slot.

Recompute the training policy from the edited declaration and validate
its axes against the actual supplier for that occurrence. Refresh parent
indices, bindings and row delegates without changing surviving identities.
A surviving floating target protects its referenced frame, including a
frame inside a nested Canvas. Removing both in one transaction is valid.

Scientific floats use the same provider, single-axis and independent
training rules as Canvas placements. The same render operation captures
the placed marks in their reserved `Annotation` batch. The private training
projection neither replaces the host projection nor becomes a supplier.
Layer-member fragments, text metrics and outlines use only that installation's
winning marks and effective clip. A live Canvas copy may depend on a
floating member without changing paint order. Freezing or reusing the
fragment runs no mark callbacks.

Floating components inside an inset use
that child's host PanelPath, sub-frame, inset clip and pick order; a parent's
floating components paint before its child insets, which remain after parent
content in declaration order. Floating components coexist with Element, Text,
TextPanel and authored guide rails.

A floating `Legend::from_panel(PanelPath::root())` moves the host Plot's
effective PerPlot guide. For a direct Canvas child, other source paths start
at its own Canvas level; for an inset, explicit inset slots start at its
immediate parent Plot. A standalone host can name its actual insets.
`Legend::shared()` requires the directly containing Shared Canvas. Missing
or hidden sources, invalid descendants and attempts to subdivide a Shared
guide reject. A Plot pin competes with all editable Canvas destinations and
other Plot pins for the same occurrence, before scientific callbacks.
Only frozen `Output::compose` copies the accepted guide.

A floating legend destination has a distinct `FloatingComponent` child path
indexed by placement ordinal, available from the legend paint batch, hit
and layout node. Its `RectRef::panel` gives the
assigned frame; the `Legend` or `SharedLegend` child gives the measured
guide geometry. Source and destination text queries select the same placed
glyphs, clips and page outlines even when the host has another guide.
The host path also selects the moved guide if it has one such placement and
no guide of its own.

Floating components paint over plot content in declaration
order with the host panel clip and pick occlusion, without callbacks on freeze
or publication. A non-empty paint boundary, any
reserved-slot reference in an `at` or `boxed` target, explicit component side
option, unsupported `ElementRef` shorthand, missing facet selection or
multi-panel Matrix/Marginal target rejects before mutating the Plot. Portable recipe
capture rejects floating components explicitly. Nested Plot/Canvas/inset and
added-layer ownership releases through one explicit stack without per-panel
entries or fresh identities for ordinary non-nested drops, and recursive
native render entry returns a stack error when real thread stack headroom is
insufficient rather than overflowing or imposing a depth cap.
`Plot::component` without a `Placement` preserves existing GridLines and
Element rail behavior; readback `get_placement()` returns the floating
declaration for exact reattachment.

##### Plot fixed-content component rails (Rust)

`Plot::component_with(item, layout::ComponentOptions::side(AxisSide))` also
accepts owned or borrowed `composition::ImageAsset`, `Output`,
`composition::Composite` and `elements::DrawnElement` declarations as fixed
rails, as well as local image paths (`&str`, `String`, `&Path`, `PathBuf`
and `&PathBuf`) through the same `PlotComponent` `TryFrom` file arguments as
`Placement`, reading each path once through the existing `ImageAsset` reader
and sealing the resulting image asset in the fixed rail. The rails use the same
four physical sides, exact CSS-pixel gap, quantized track
allocation, hard limits, nested Canvas sizing and typed `ComponentRail` miss
addresses as Element rails. `Plot::component` rejects a bare fixed declaration
without an explicit side; existing ndarray and Polars adapters inherit direct
owned, borrowed and path support through their generic `component_with`
forwarding.
Fixed declarations participate in the same declaration-order `component_order`
and O(1) borrowed `PlotComponents<'_>` view without cloning payloads. A
borrowed `PlotComponentRef` exposes the exact stored source through
`get_image_asset()`, `get_output()`, `get_composite()` or
`get_drawn_element()` (only the matching getter is `Some`) plus `get_side()`
and `get_gap()`; passing the view to `component` or `component_with`
reattaches that exact source type, preserving carried side and gap while
explicit options override both.

Preparation reuses the existing `PanelImage` / `FixedPanel` / `PlacedContent`
fixed-source admission and placement path. ImageAsset rails use the asset's
intrinsic viewport; Output and Composite rails use the complete final viewport
**including canvas expansion**, never tight ink bounds; DrawnElement rails use
the clipped fragment's own original origin and clip scopes through the existing
fragment materialization (transparent viewport translated from its clipped
source origin), so visible content, clipping and placement are preserved.
Fixed preparation never retrains domains, re-shapes or re-lays-out native
content, replays user callbacks, or inserts supplier panels, element
registries, hits or internal projections into the host; its content remains an
opaque fixed source. Each fixed rail owns its exact `ComponentRail(index)`
`PanelPath` for the `ComponentRail` report node and `ImagePanel` /
`FrozenPanel` paint batch, with report ink and clips derived from that batch.
Rails paint in declaration order after the plot body and
legend with native clips/occlusion, never adopting the host plot theme. Fixed rails contribute
their natural viewport through the shared rail envelope (preferred sizes grow
the plot geometry and nested allocation; the fixed hard minimum and all track
failure paths match existing fixed panels), while storage growth is fallible.
Portable recipe capture explicitly rejects Plot fixed rails in Full, Style and
Canvas Layout scopes rather than dropping them.

Bare `Text` and two-row `TextPanel` declarations also attach through the same
side/gap options and borrowed `PlotComponents` view (`get_text()` and
`get_text_panel()`). Bare `Text` keeps TextPanel body-only padding without an
empty title row, while `TextPanel` retains both rows. Both reuse native
TextPanel intrinsics, census, rich/math shaping, quantized allocation,
width-dependent wrapping and relayout, feedback, report nodes, text targets and
failure addresses; each rail owns a distinct rail `PanelPath`, so repeated
attachments do not alias layout text or paint batches. Layout-text queries resolve
only the exact owner path rather than scanning for descendant rail owners. Full and
Style recipes retain the authored title and body roles as specified in
`09_DATA_ADAPTERS.md` under Measured Plot components.

Independent authored `Legend::groups` (including colorbar groups),
`LegendGroup`, `LegendEntry` and `LegendSymbol` declarations also attach
through the same side/gap options and borrowed component view
(`get_legend()`, `get_legend_group()`, `get_legend_entry()` and
`get_legend_symbol()`). They reuse native authored guide preparation,
`GuidePanel` intrinsics, measurement, census, paint and report under the
actual host Plot theme, labels and owner; clone-stable
`LegendSymbol::build` callbacks evaluate once per declaration per operation
through the shared legend build cache. Numeric guide owners retain the actual
rail index and owning Plot occurrence in addition to mounted Canvas occurrence,
so different rails and repeated mounts format their own labels independently.
`Legend::shared()`, `Legend::from_panel(...)` and native `LegendRef`
declarations are rejected as rail components rather than routed. Each guide rail
retains its own rail owner path, report allocation and guide hit ownership;
only floating placement components can move an effective legend on a Plot.

Full Plot recipes distinguish an authored Legend, a group, an entry and a
standalone symbol even when they produce identical keys. Both Style capture
and projection require the same attachment role. They preserve the receiving
labels and image sources. See `09_DATA_ADAPTERS.md` under Measured Plot
components for the wire format.

Independent `coordinates::Axis`, `Ticks::major(&axis)` and
`Ticks::minor(&axis)` accept owned and borrowed declarations. Bare
`Plot::component(item)?` uses the axis's declared physical side with zero gap.
`component_with(item, ComponentOptions::side(side).gap(pixels)?)?` can set
the clearance on that same side; a conflicting side is an error, including
when reattaching a view. `PlotComponentRef::get_axis()` and `get_ticks()`
return the original declaration only for the matching kind. Reattaching the
view through `component` preserves its side and gap. Both Rust data adapters
and Python forward these operations, including the borrowed rail contract
below. Python attaches independent and borrowed `Axis` and `Ticks`
declarations through `plot.component(item, *, side=None, gap=None, facet=None,
target=None)` and `PlotComponent.get_axis()`/`get_ticks()` without a separate
borrowed path; on a faceted host a borrowed axis may provide only
`facet=`/`target=` and keep its declared side.

The rail uses the native independent axis planner and its own declared
domain, transformations, direction, units, raw category keys, time values,
tick levels, labels and part visibility. It neither replaces host axes nor
changes gridline selection. The spine spans the final host `plot_area` in
the parallel direction. Natural sizing accounts for ruler preferences and
fixed tick spacing; assigned tracks charge the measured normal bands and
the declared gap. Endpoint ink uses existing margins before requesting
more room. A Plot mounted in a Canvas grid keeps host axis gutters inside
its remaining body so its rails cannot occupy those gutters. Rails share
declaration order with other component kinds.

Each occurrence has a distinct `ComponentRail(index)` owner for native
axis text targets, `Axes` paint and guide hits. Its report contains an
`AxisPanel` with the selected `AxisSpine` geometry, including for tick bands
whose spine ink is hidden. Encoding replays the selected plan. A rail
requires a single host plot area: Matrix and Marginal have multiple regions.
The targeting rules above apply to each row-facet panel.

`Plot::component(Axis::from_panel(path, reference))?` and the corresponding
`Ticks::major` and `Ticks::minor` bands borrow the effective axis using the
Canvas borrowed-axis rules above. The empty path selects the host itself,
including on a standalone Plot. On a row-faceted Plot it selects the receiving
cell's own axis. A path consisting of one facet step selects that occupied
sibling within the same mount. Other paths require a Canvas and start at
the host's containing Canvas level, also for hosts inside insets. Each
mount resolves independently. Missing or ineligible suppliers fail during
preparation. A surviving rail reference protects its free-panel target
against removal or replacement, including paths through that panel.

Bare borrowed rails use zero gap and the source orientation (bottom for X,
left for Y, declared side for a secondary). Explicit placement may choose
either parallel edge and a gap; perpendicular edges are errors. Readback
keeps the original declaration and selected placement. The receiving edge
does not change the source `AxisRef`, tick slots, text targets or hit values.

Full recipes preserve the selected rail side separately from the axis
declaration and its source. A rebuild can precede mounting in a Canvas.
Recipe checks resolve selected rulers in the same host as preparation,
including sibling facets and borrowed minor ticks. Style retains the
receiver's mounting geometry, original target and axis source.

A borrowed rail reprojects the supplier's same-attempt mapping and selected
ticks onto the final host `plot_area`, using the supplier's text roles.
It does not select ticks at the host span or invoke supplier callbacks.
Sibling order is immaterial. Cross-level, facet and inset references use
the same trial and rollback boundary as Canvas axes and GridLines. The host
retains its own track, gutter and endpoint feedback; a reused host plan cannot
freeze a sibling's selection across attempts.

##### Python axis windows

Python exposes `Axis` and the read-only `AxisOptions` view in
`lichtung_plot.coordinates`. Use `Axis.bottom(window=(0, 10), major=...)`
or `top`, `left`, `right`. Each factory requires `values=`, `window=`
or both. `values` takes one direct coordinate column as on Plot. For
category bands, pass a nullable string column, `CategoryValues` or
`RawKeyValues` (including `RawKeyValues(name, values)` to explicitly
request bands for numeric keys). A captured `AxisValues` keeps its
native kind. Read original observations from `get_values()` and the
ordered tick identities from `get_category_keys()` (`None` on continuous
axes). `category_order` takes keys, `category_label` takes ordered
`(key, str | Text)` pairs, and `get_category_label(key)` reads the
override. Use `category_labels=CategoryLabelSelection(every=..., offset=...,
endpoints=...)` for sparse labels and `labels=Labels(...)` for display policy.

For quantitative columns, `window` overrides the automatic limits.
`get_values()` returns the captured `NumericValues`, `DateValues`, `TimeValues` or `DurationValues`,
or `None` for a window alone. `get_options().window` is `None` for
automatic limits. Window endpoints and exact positions use the same
coordinate inputs as Plot: numbers, `datetime.date`, aware `datetime`
or `Timestamp`, and `timedelta` or `Duration`. Exact major inputs are lists
or tuples of `(position, str | Text)` pairs. `axis.get_options().window`
and `.exact_ticks` return coordinates as `float`, `date`, `Timestamp`
or `Duration`, with native `Text` labels for ticks. `major=TimeTicks(...)`
sets time generation and formatting. As on Plot, `.generation` reads the
declared `TimeTicks` or otherwise `TickGeneration` (automatic by default).
A returned policy retains its own Python callbacks.
`Canvas.panel` captures the declaration and roots at the actual anchor;
an adjacent placement cannot retire them. The Python layout roles are
`LayoutRole.AXIS_PANEL` and `LayoutRole.AXIS_SPINE`.

Python mirrors the independent part switches and tick bands. `show_labels(bool)`,
`show_ticks(bool)`, `show_spine(bool)` and `show_title(bool)` on `Axis` return
a new immutable declaration and preserve the original; `labels_visible`,
`ticks_visible`, `spine_visible` and `title_visible` read the requests.
`Ticks.major(axis)` and `Ticks.minor(axis)` capture the original axis and its
callbacks; `show_labels(bool)` returns a new band, `labels_visible` and
`is_minor` read its presentation, and `get_axis()` returns the original axis
declaration with the same generic type. Both axis panels and tick bands use
the ordinary panel and named replacement operations, keeping bound callbacks
pinned at the actual anchor and retiring them with replacement.

Python mirrors Plot gridlines through `coordinates.GridLines.major(axis)` and
`GridLines.minor(axis)`, capturing the original independent or borrowed axis and
its callbacks; `get_axis()` returns that declaration with the same generic type,
and `is_minor` is read-only. Gridlines expose no label or part controls and are
not Canvas panel content. Attach one with `plot.component(item, *, facet=None,
target=None)` (returning the same plot receiver) on supported coordinate
families and read the attached declarations in native declaration order as a
tuple from `plot.get_grid_lines()`. On a faceted Plot an untargeted declaration
covers every occupied panel while `facet=`/`target=` restricts it to chosen
occupied panels using the shared address conversion; `get_components()` views
expose `get_target()` and preserve it on reattachment unless explicitly
replaced. Attachment and rendering use the native `Plot::component` /
`component_with` gridline path without a Python layout implementation:
unsupported types, sources, positions, families, coordinate systems or minor
ticks report the shared explicit errors, and a failed attachment leaves
existing declarations and callbacks unchanged. Gridlines never invoke tick
formatters, and major/minor gridlines from one axis retain its native identity
so the shared standalone projection cache is reused. Callback roots are owned
by the real Plot and Canvas owners, plot/canvas copies and readback wrappers
(including `get_axis()`), and retire with replacement or GC.

##### Python Plot component rails

Python attaches a supported local `Element` rail through
`plot.component(item, *, side=None, gap=None, facet=None, target=None)`,
returning the same plot receiver. `facet=` keeps one literal original key or
typed crossed address (including literal `"all"` and tuple keys), while
`target=` accepts `"all"`, a `PanelPath`, a path sequence or a reusable
`PanelSelection` resolved against the receiver snapshot. On a faceted Plot
every rail other than an untargeted GridLines requires an explicit occupied
panel target; empty and invalid targets reject atomically before mutating.
A bare `Element`, `Text` or `TextPanel` requires an explicit `side`
among the four physical `"bottom"`, `"left"`, `"top"` and `"right"` edges;
direct `elements.Path2D`, `Polygon`, `MultiPolygon` and `Geometry2D`
arguments also attach through the Python geometry snapshot conversion to a real
local `Element` declaration with no callback roots, preserving conversion
errors unchanged and reading back as `Element`. Independent authored
`guides.Legend` (`Legend::groups`), `LegendGroup`, `LegendEntry` and
`LegendSymbol` declarations, including colorbar, alpha and `LegendSymbol.build`
callback roots, follow the same side/gap options and native rail validation;
`Legend::shared()`, `Legend::from_panel(...)` and native `LegendRef`
declarations report their native rejection rather than routing. Fixed
`composition.ImageAsset`, frozen `Output`, `composition.Composite` and
`elements.DrawnElement` declarations attach through the same side/gap options
and native fixed rail path; they preserve the exact fixed source and its report
and paint behavior without a Python fixed-source implementation, and local image
paths (`str` or `PathLike[str]`; bare strings are always file paths) load
once through the existing `ImageAsset` binding path reader under the operation
scope and read back as `ImageAsset` without rereading on render, readback or
reattachment. Path conversion happens after the receiver snapshot, so one
`__fspath__` conversion preserves original exceptions and inner reentrant
edits while rejecting a stale outer attachment. Output/Composite readback
retains only selected declaration projection roots so the returned native source
remains reusable (including its actual projection callbacks) after the source is
released while host-rendered frozen outputs keep
only their own effective projection roots. `gap` is an
exact finite nonnegative CSS-pixel clearance defaulting to zero, and invalid
sides or gaps report the shared native diagnostics. Explicit rail options
follow native `ComponentOptions` semantics: overriding one field on a readback
rail view retains the other carried field (a side-only override keeps its
stored gap, and a gap-only override keeps its stored side), while a bare rail
starts from zero gap once given a side. Independent `coordinates.Axis` and
`Ticks.major`/`Ticks.minor` rails use the axis's declared physical side with
zero gap by default; `gap` alone keeps that declared side, same-side rails
coexist, and a conflicting explicit `side` rejects including when reattaching
a view. Borrowed `Axis.from_panel` axes and their tick bands forward the
native borrowed rail contract above: root self-borrow, same-level, nested/inset
and repeated Canvas mounts resolve during preparation, missing or ineligible
suppliers fail then rather than at attachment, either parallel explicit edge
is accepted and perpendicular edges reject. Readback keeps `get_axis()` as the
original declaration (including `get_source()` and declared `side`) separate
from the effective attached `view.side`/`view.gap`. Reattached axis/tick views
preserve their selected declaration, type, side and gap; `get_axis()` and
`get_ticks()` return only the matching snapshot. The existing `GridLines`
and gridline readback path stays the data-area component entry, and explicit
`side` or `gap` on either rejects with the native GridLines diagnostic. A
bare component without a side rejects with the native message directing callers
to explicit placement. The binding uses native `Plot::component` / `component_with`
validation, measurement, layout, freeze, picking, report and error paths
without a Python layout implementation or shadow declaration; supported local
elements, including root responsive `Element.group(...).layout(...)` groups
with real Python `ComponentLayout` callbacks, follow the Rust rail contract
above and unsupported element kinds, targets and options report native errors.
Attachment snapshots declarations and clones callback roots before committing;
supported options and callback roots are validated together, and a failed or
stale attachment leaves the existing declarations and roots unchanged.
Callbacks that edit the Plot during an active operation observe native snapshot
isolation.

`plot.get_components()` returns an ordered tuple of `layout.PlotComponent`
readback views in native declaration order. Each view owns an isolated native
snapshot and its cloned callback roots, exposes read-only `side` (`AxisSide`
or `None` for GridLines or a floating placement), `gap` (zero for GridLines or
a floating placement) and `get_target()` (`None`, `"all"`, a `FacetCell` or a
tuple of `PanelPath` values), and the matching `get_axis()`, `get_ticks()`,
`get_element()`, `get_placement()`, `get_image_asset()`, `get_output()`,
`get_composite()`, `get_drawn_element()`, `get_text()`, `get_text_panel()`,
`get_legend()`, `get_legend_group()`, `get_legend_entry()`,
`get_legend_symbol()` and `get_grid_lines()` accessors return only their
selected declaration snapshot or `None`; title/body text targets render and
resolve under the rail's own read-back `PanelPath` from the same operation,
whose report role is `LayoutRole.COMPONENT_RAIL`. Passing a view back to
`plot.component(view)` reattaches its declaration without options, preserving
rail side and gap, target, GridLines breaks and floating placement declarations;
a single explicit `side` or `gap` combines with the other carried rail option,
and explicit `facet=`/`target=` replaces the carried target.
`plot.get_grid_lines()` keeps returning only gridline snapshots in declaration
order, including when other rails are interleaved. Callback roots are managed
by original attachment identity and strongly owned by the real Plot and Canvas
owners, copies, readback views and snapshot accessors (including `get_axis()`,
`get_element()`, `get_placement()` and the text/guide getters), selected views
retain only their own roots, and they traverse and clear for GC cycles and
retire when those owners are replaced or collected. Native callback execution
keeps the existing synchronous context expiry, re-entrancy snapshot isolation
and original Python exception identity;
Plot rail Python bindings mirror the independent and borrowed axis rails above
and use the same Plot recipes.

For Python structural edits, retain Element callbacks by actual Plot
occurrence and mixed `get_components()` position, including insets and
repeated Canvas mounts. Rails and local floating Elements move in their
own sibling lists. Move all callback groups with the attachment; keep
the placement's content and projection lifetimes distinct. Removing
either kind compacts both kinds' positions. A subtree edit retains
exactly the surviving and inserted layouts, including repeated uses of
one holder. A selected view, `get_placement()` or detached Element keeps
its own callbacks through readback and reattachment. Lookup uses the
owning component's position, never a child ordinal or a direct Canvas
panel. Edits do not retire another component's callbacks, primary marks,
added layers or projection suppliers.

`move_elements` and `remove_elements` snapshot the Plot or Canvas version
before iterating Python targets or converting the order. A reentrant edit
wins over the stale outer request. Propagate conversion and iteration
exceptions unchanged. Commit native declarations and callback groups
together, then release retired holders outside the mutable owner borrow so
finalizers can read or edit the committed configuration.

Python also floats placement components through
`plot.component(item, *, at=... | box=..., anchor=..., width=..., height=...,
fit=..., position=..., projection_from=..., x_axis=..., y_axis=...,
image_rendering=..., facet=None, target=None)` or
`plot.component(Placement(...), facet=None, target=None)`.
The `at`/`box` form constructs one real `composition.Placement` and calls
the native `Plot::component(Placement(...))`/`component_with` path; `at` and
`box` are mutually exclusive with each other and with `side`/`gap`, while a
complete `Placement` accepts no extra placement options besides
`facet=`/`target=`. Python snapshots the Plot version before target iteration,
constructing the shorthand `Placement`, or converting rail gap, numeric and
path inputs, so a reentrant conversion preserves inner edits, rejects the stale
outer attachment, propagates its original exception unchanged, and releases
retired callbacks after the mutable owner borrow ends. Native placement validation
rejects reserved-slot targets, non-empty boundaries, `ElementRef` shorthand,
faceted hosts without explicit occupied-panel targets, Matrix or Marginal hosts
and unsupported declarations with its existing errors; the binding performs
no Python projection, measurement or callback execution. Placement callback
roots are captured through the existing
`composition.Placement` snapshot and stored separately for the declaration,
content projection and effective external projection supplier, so copies,
readback views, `get_placement()` snapshots and reattachment keep exactly
those roots alive while GC traverses and clears them without pinning unrelated
host callbacks. Failed placement attachment is atomic and leaves existing
declarations and roots unchanged; `get_placement()` returns an isolated
`Placement` snapshot or `None` for non-placement component kinds.

A floating scientific declaration has no scientific layer slot in the
host. Python resolves its callbacks from the actual Plot occurrence and
the root's position in the mixed component list. A detached primary
`Layer` retains its own transforms and mark formatters. A closed
`Element` retains its bound color producers and the builders in the
selected subtree only. Neither borrows the placement's external projection
supplier. The complete placement retains its effective supplier separately
through views, copies, insets, nested mounts and changes to sibling order.

For edits accepted by the native owner, reconcile each affected floating
declaration once before publishing the candidate. A new root supplies its
own content callbacks. After a child replacement, deletion or point-color
edit, retain only producers required by the surviving root, including its
primary transforms and mark formatters. For changes to content, transform,
clip or visibility, resolve the candidate placement at its resulting mixed
order. Required external transform identities must be a subset of the
supplier callbacks previously retained by that same installation. Reject
the whole edit if any are missing, even if a sibling or the content keeps
an identical transform alive. Release unused supplier callbacks on commit.

Python exposes borrowed panel axes through `Axis.from_panel(path, axis)`. `path`
is an anchor name, zero-based `(row, column)` or `PanelPath` using the same
selector as `Legend.from_panel`; `axis` is `"x"`, `"y"` or an `AxisRef`
(covering primary numeric, categorical and temporal axes plus numeric and
temporal secondary axes through `AxisRef.secondary(side, index)`), and the
returned declaration is typed `Axis[None, float, TickGeneration]`.
`get_source()` returns the exact `(PanelPath, AxisRef)` pair, or `None` for a
standalone axis. The declaration binds no supplier arrays or callbacks and does
not guess a Plot type; `get_values()` remains `None`, while `get_options()`,
the part switches, `Ticks.major` / `Ticks.minor`, `GridLines.major` /
`GridLines.minor` and `get_axis()` preserve the source declaration and generic
type (temporal primary or secondary sources reject minor bands and minor
gridlines). Canvas preparation and failure follow the
shared borrowed-panel contract above with no separate Python path: supplier
callbacks are kept alive only by the original Plot anchor, rejected panel
placement leaves the previous owner and its callbacks intact, replacing the
supplier panel re-resolves the borrowed axis on the next render, and previously
frozen `Output` values remain unchanged. The same borrowed declarations and
their tick bands attach as Plot component rails through the generic
`plot.component` path and the borrowed rail contract above. Python finalized
`compose` forwards these `Axis.from_panel` primary and secondary declarations
and their `Ticks.major`/`Ticks.minor` copies through the same native
composition snapshot and frozen panel metadata, reusing the existing frozen
axis capture without re-running or retaining supplier callbacks.

Python `SecondaryAxis.independent(side, *, limits=...)` accepts matching
`datetime.date`, `Timestamp`/timezone-aware `datetime` (preserving exact
nanoseconds, timezone, offset and `fold`), or `Duration`/`datetime.timedelta`
limits in addition to finite numeric pairs (honoring Python's numeric protocol
while rejecting bare Booleans, `numpy.timedelta64`, naive `datetime`/
`LocalTimestamp` and `datetime`/`timedelta` subclasses); `SecondaryAxis.window`
reads back `(float, float)`, `(date, date)`, `(Timestamp, Timestamp)`,
`(Duration, Duration)` or `None`. `SecondaryAxis.ticks(...)` accepts ordered
`(position, str | Text)` pairs (including math, `alt`, empty gaps and local
style/layout) with numeric or exact temporal positions through shared
`AxisOptions::major(MajorTicks)`, retaining non-empty and homogeneous-kind
declaration validation and keeping plain literal numeric ticks on the literal
path. Floating axes remain unchanged; Full recipe capture continues to
explicitly reject non-literal rich secondary ticks rather than degrading them
to literal strings.

##### Axis panel layout

Admit visible title and label sources to the root font census. Use the primary
axis cell, fit, title and minor-tick plans and Canvas theme. A present
frame supplies a single spine stroke on the declared side. For top/right,
reverse the outward direction of tick geometry (applying horizontal X tick
directions to bottom/top and vertical Y tick directions to left/right while
preserving `Outward`, `Inward`, and `Both` relative to the panel) and move the
fitted text footprints with their clips, keeping labels outside and glyphs
upright.
A hidden axis
keeps its slot without drawing. Independent panels prefer a 66ch spine
subject to measured title, exact-label and category-band minima. Measure the zero in the
visible labels' selected typography, using the title when only it supplies
text. Hidden and empty sources do not require a default tick face.

Before width selection a vertical axis contributes its perpendicular
preference from exact or selected category text, window-fixed calendar or elapsed sets, or the
shared low/mid/high probes, plus title, note and stroke geometry (including
inward tick protrusion when configured). A position
function has no intrinsic span. Without a formatter or authored text its
preference is geometric. For view-dependent temporal sets, estimate unresolved
labels and any context band geometrically; only the selected set supplies
concise slots and their glyphs. At the assigned span, reserve measured end
overhangs, strokes (both outward and inward) and the outward
text band **inside** the spanning slot through ordinary root feedback.
An inadequate fixed allocation is a fit miss.

The report contains an `AxisPanel` at `RectRef::panel(anchor)` and, for a
visible axis or band, its `AxisSpine` centerline with zero perpendicular
extent. A suppressed spine retains this projection reference with empty ink.
This slot has no Plot area. A single `Axes` paint batch at the actual anchor
captures native lines and addressed text. Frozen metrics, outlines and
publication use this selection without another locator or formatter call.
In a Rust `PickFrame`, visible drawn major and minor numeric tick marks and
labels, temporal major tick marks and labels, and categorical tick marks and
labels on independent `Axis` panels and standalone `Ticks::major` /
`Ticks::minor` bands—including visible tick marks when labels are hidden and
visible labels when tick strokes are hidden—return the canonical Canvas
anchor from `Hit::panel()` and `guides::GuideHit::AxisTick(AxisTickHit)` from
`Hit::guide()` through that same frozen paint batch, without indexing during
ordinary publication or width/height sizing, without calling formatters for
hidden labels, and without re-running locators.
For an axis or tick band mounted by a Canvas placement, the anchor is
the occurrence's free panel path, including any enclosing panels. Apply the
final fit, clip and paint order to its hits. Only an enclosing composition
placement supplies a `placement_index`; a Canvas placement alone leaves it
unset.
`AxisTickHit` exposes `axis()`, `is_minor()`, `source_index()` (preserving
source order across reversal, original callback indices for
`TickGeneration::function`, original declared slots for
`MinorTicks::positions` across window, open-break, major-tick, sort and
deduplication filtering matching `NumericIdentity::Tick` while generated
subdivisions keep `0..n`, and final explicit-order band indices `0..n` for
categorical ticks including sparse unlabeled tick marks), `value()` for finite
numeric and exact temporal (`Date`, `Timestamp` with original nanoseconds and
timezone metadata, `Duration`) ticks, `numeric_operand()` for lossless
`Binary64`, `PowerOfTen` and `Multiplicative` exposure (returning `None` from
`value()` for mathematical operands rather than rounding via `powf`), and
`category_key()` -> `Option<&RawKey>` for categorical ticks (returning the final
explicit-order original `RawKey` before display aliasing, mutually exclusive
with `value()` and `numeric_operand()` which are both `None`). A tick's mark
and label share one
pick owner and obey ordinary clipping, hit radius and occlusion; tick hits keep
element, layer slot, source rows and data position `None` and do not enter
`PickFrame::elements()`. Spines, break marks, titles and numeric explanations
remain non-pickable chrome, while any temporal context note retains its text
element hit. Plot's ordinary axes are unaffected.
In Python, `Canvas.render_for_picking()` exposes visible ticks on independent
`Axis` panels and standalone `Ticks.major` / `Ticks.minor` bands through the
same read-only `hit.guide` (`lichtung_plot.guides.GuideHit`):
`kind == "axis_tick"`, `section is None`, `index` equals `source_index()`,
`axis` is the existing `AxisRef`, `is_minor` is `bool`, `value` uses the
existing `AxisValue` conversion (`float`, `datetime.date`, `Timestamp` or
`Duration`, or `None` for mathematical operands and categories),
`numeric_operand` is an owned `NumericOperand` readable outside callbacks and
frames (or `None` for temporal/categorical ticks), `category_key` is the
original Python `RawKey` (or `None`), and inapplicable legend fields (`part`,
`outline`, `lower`, `upper`, `closed`, `color`) are `None`. Legend hits retain
their existing fields with `axis`, `is_minor`, `numeric_operand` and
`category_key` set to `None`.
The [ruler recipe rules](#ruler-declarations-in-recipes) also apply to
axis and tick-band panels inside a Canvas. Full recipes retain
Plot-attached `GridLines` in component order. A grid bound to another
panel resolves its supplier when the enclosing Canvas is checked. Style
matches the major or minor grid role and preserves the receiver’s source.

### Native table grids

Rust `Plot::table(rows)?` takes rectangular rows of scalars or `plots::Cell`.
`Plot::table_empty(rows, columns)?` declares a positive sparse shape. `cell`
reads a body anchor. `set_cell` can insert into a hole, and `set_cell_value`
requires an existing anchor. Row and column headers occupy distinct bands;
a spanning header changes neither the body shape nor its addresses.

Standalone and Canvas tables use the same font census and two Grid passes.
Headers use `composition_header`, body cells use `body`. Text starts at the
physical start edge and numeric body values at the end edge unless explicitly
aligned. The default padding is the Theme's cell value padding in the local
font metric; `Cell::padding` supplies four independent em or px lengths.
An explicit display overrides presentation only; `Cell::clear_display`
removes that override while retaining the value, value source, span, style
and edit identity, and Python `Cell.copy_with(display=None)` uses it.
Missing cells are blank by default, NaN remains visible, and integer text
retains all digits.

`plots::CellStyle` is the partial declaration at each scope. `Cell::style`,
`row_style`, `column_style` and `table_style` replace the corresponding
declaration; an explicit empty `CellStyle()` remains an explicit declaration,
while `Cell::clear_style` removes the local declaration and Python
`Cell.copy_with(style=None)` uses it. Resolve each property independently in
that order before font discovery; unset typography and padding use the theme
roles above. Explicit typography and alignment in the displayed `Text` take
precedence. An em is
relative to the selected text size. A spanning cell uses its anchor. Row
styles include the row header, column styles include the column header and
any numeric explanation. These rules never populate holes. `apply_cell_edits`
also transfers styles by the row and column selectors captured at declaration.

Fill and each `CellSide` use the native `StyleOverride<Paint>` and
`StyleOverride<Stroke>` contracts. `border` sets all four edges and `edge`
sets one. Default cells are transparent and unruled. A missing observation
can paint a cell; a hole cannot. Object gradients are relative to the owning
cell, including its split edges. Coordinate paints must be local and tile
sources callback-free.

Split boundaries at actual adjacent anchor endpoints. For each interval,
resolve each incident side independently, then select one declaration:
more specific scope, greater CSS width, then later declaration. `Disabled`
claims zero width at its scope. A remaining tie within one declaration uses
the later row-major anchor. A value-only edit does not reorder pens.
The winning visible pen occupies half its width in each neighbor, or its
full width inward on an exposed edge. Reserve the maximum inward extent
on each side of a span in addition to padding before Grid measurement.
A fixed track cannot silently crop required text or border clearance.

The measured plan retains fills, edge intervals and selected labels with
their body, row-header, column-header or numeric-explanation addresses.
Replay fills, then clipped edge segments, then labels. Geometry and feedback
use the same local boxes and placements. No cell paint is a scientific mark.

Column requirements include the actual hard and preferred text widths and
padding across each anchor's span. Wrap at the allocated inner width, then
allocate rows from the occupied heights and vertical padding. There are no
inter-track gaps. Natural, fixed, bounded and weighted tracks use the shared
Grid allocator. Insufficient space produces a fit failure. The table panel
owns its body paint and prose; the report includes no synthetic plot area
or per-cell data dump. Canvas supplies the outer allocation and inherited
theme; an explicit table theme still owns its text.

Rust accepts owned and borrowed `plots::Cell` directly in a Canvas panel
and as a composition source. Python takes `Cell` at the same boundaries.
Mount one body anchor using the existing table grid and give it the entire
assigned rectangle. Preserve the scalar, validity, source, explicit display,
padding and cell style. Its former span, neighboring cells, table-level
styles and column formatter do not travel with it. The source Cell is
unchanged. An independent cell adds neither outer paper nor root padding;
only its own paint can cover underlying content.

Rust `render_for_picking()` registers one layout owner per actual anchor.
`Hit::cell()` returns an `elements::CellHit`. `Hit::panel()` and
`Hit::placement_index()` identify the mounted table, including nested and
repeated placements. `CellHit::role()` distinguishes `CellRole::Body`,
`RowHeader` and `ColumnHeader`. `row_slot()` and `column_slot()` are zero-based
body slots of the anchor. `row_id()` is present only for a bound row and
`column_key()` uses the original key (the positional key for hand-authored
rows). Headers report only their own dimension. `cell()` retains the actual
`plots::Cell` snapshot, including span, exact value and value source, which
can differ from the destination after an edit. Cells supply no element or
guide, layer slot, scientific source rows, data position or projection.

Only the winning plan's visible fill, surviving edge intervals and glyphs
participate. They share the anchor's owner, including across a span and on
both halves of a shared stroke. Use the same clips, alpha, paint order and
composition transforms as publication. Holes and unpainted regions leave
lower ink reachable. Numeric explanations and panel prose have no cell.
Ordinary `render()` builds no pick index. Reusing a sealed `Output` paints
its frozen content without restoring cell owners.

A Table mounted as a Canvas panel is an axisless Plot. `Canvas.get_panel`
returns an independent Table snapshot by its actual panel path. Each local
name resolves at its own level, including when a child reuses its parent's
name. Detaching preserves both theme slots, cell sources and callbacks. It
does not copy the Canvas theme into the Table. A Table cannot act as a
scientific axis owner or a zoom endpoint.

#### Native Table and Cell rails

`plot.component_with(&table, ComponentOptions::side(AxisSide::Bottom).gap(6.)?)?`
mounts a native Table in a Plot rail. Owned and borrowed Tables and Cells
accept all four sides. A Cell uses the independent one-anchor table above.
`PlotComponentRef::get_table()` borrows the mounted table declaration.
Reattaching the view preserves the side, gap and facet target. On a faceted
Plot select occupied cells by their original keys with `options.target(...)`.

The table inherits the actual host panel theme unless it has an explicit
theme. Prepare its values and text census once per rail occurrence, using
the mounting Plot, facet and rail identity, and the table's own row and
column identities. Its requirements participate in the host rail allocation.
The selected table plan owns body and prose paint under the rail path.
`RectRef::panel` on that path addresses the rail allocation. Cell hits
carry the same path and original cell source. Publication reuses the frozen
plan, including when the same declaration was mounted more than once.

For a top or bottom rail, `table.align_columns(PanelPath::root(), AxisRef::X,
positions)?` uses that occurrence's actual host X projection. Other paths
and perpendicular sides are errors. Share endpoint clearance with host
gutters and other scientific rails, including space for row headings.
Supply the wrapped height from the projected partition back to the parent
before accepting the rail. The table does not train the host domain.

#### Columns at scientific positions

`table.align_columns(path, AxisRef::X, [0., 2., 10.])?` addresses a direct
scientific Plot by cell or name in the enclosing Canvas Grid. The supplier
and table occupy the same column span in different rows. Resolve this
declaration independently at each mount. A standalone table cannot borrow
an axis. The supplier must have a separable, continuous or temporal primary
x projection. Column tracks and scientific alignment are mutually exclusive;
row tracks and cell spans still apply.

Supply one strictly increasing finite `AxisValue` per body column. Exact
`Date`, `Timestamp` and `Duration` inputs must match the actual temporal
kind. Never interpret a number as a temporal display offset.
`column_position_unit("s")?` declares the literal unit of numeric positions;
reject conflicts with the supplier's effective nonempty major tick unit.
Cell values, formats and header text do not declare position units.
`get_column_alignment()` and `get_column_position_unit()` return the authored
inputs. Positions in open breaks or outside the visible window are errors.

Prepare the scale operands once per operation. Include measured row headings
and outward-facing endpoint clearance in the Grid's shared column gutters.
Use the actual supplier projection of each candidate, including its window,
reversal and breaks. Partition cells at adjacent projected midpoints. Center
the default text on the data anchor, or on the midpoint of a span's two end
anchors. After padding and border clearance the nearer boundary limits the
centered text width. Return the resulting wrapped row heights to the Grid.
For a linear `[0, 10]` axis spanning `[40, 240]` CSS px, the three anchors
are `40, 80, 240` and the two internal boundaries are `60, 160`.

### Fixed grid content

`ImageAsset` owns one local PNG or SVG and its sealed drawing resources.
Rust accepts a local path, ImageAsset, Output or Composite directly, with `PanelImage`
for placement-specific options. Python passes the same sources to `panel`
and supplies the optional fixed-image keywords there, and also attaches
`ImageAsset`, local image paths (`str` or `PathLike[str]`), `Output`,
`Composite` and `DrawnElement` through
`plot.component(item, side=..., gap=...)` as fixed Plot component rails with
matching readback getters and source-release-safe projection roots. Strings and
PathLike values are paths; encoded memory inputs use the explicit PNG/SVG byte
factories. Local I/O failures retain the original OS error and actual absolute
input path, including parent SVG/CSS context for nested resources.

A supplied pair of positive finite CSS-pixel dimensions is a hard frame
requirement. One supplied dimension uses the intrinsic aspect ratio to
complete the frame. A definite frame is centered in its assigned allocation
and does not grow to match another owner's track preferences. With neither
dimension specified, the actual allocation is the frame. Intrinsic dimensions
are natural preferences only; a viewBox alone supplies a ratio, not a CSS size.
If a natural width or content height cannot be determined, supply a real
dimension constraint. PNG pixels are intrinsic CSS pixels regardless of
encoded density metadata. The source viewport of a frozen Output is its complete
exact viewport, including any physical-size residual.

ObjectFit supports contain (default), cover, fill, none and scale-down.
ObjectPosition independently resolves each axis from the difference between
frame and drawn object size, plus its CSS-pixel offset. The object is clipped
at the frame. ImageRendering selects auto or crisp-edges sampling independently
of the fit, dimensions and output DPI. Fixed content contributes no scientific
range, legend or layout alias into its original source. The actual image or
frozen panel and its ObjectFrame have allocated rectangles in the report.
They own independent closed paint scopes. Image ink bounds are enclosing
geometry; known transparent PNGs have empty ink but keep their frame needs.

### Accepted Layout and Paint References

`Plot`, `Canvas` and their captured adapter configurations expose
`layout_report()` through the same preparation and accepted-layout lifecycle.
`Output.layout_report()` reads the retained report of that exact frozen scene;
it does not execute another formatter, scientific operation or layout round.
The viewport uses the exact CSS dimensions, including the original physical
root residual. Allocated content rectangles use the actual inward layout
coordinates transformed to a top-left origin and downward y.

The layout tree retains actual owner paths, roles, available measured size
requirements, allocated geometry, painted extents and actual clip scopes.
Unknown requirements stay absent. `grid_cells` retains every declared Canvas
track cell, its own rectangle and occupancy (`Empty`, `Filled`, `Reserved`,
`Vacant`, or `Covered` with its actual anchor); it is empty for standalone Plots
and gridless `Canvas::free()` roots, which emit no `LayoutRole::Grid` node.
Free panels appear as `Viewport` children in current paint order with canonical
`PanelPath` owners and frozen name bindings, and `RectRef::panel`/`plot_area`
resolve both grid and free panels by canonical path or unique name. A spanning owner has a single complete
allocation. `RectRef::viewport`, `slot`, `panel` and `plot_area` resolve
respectively the root viewport, the complete reserved or vacant footprint, actual content
allocation and actual scientific projection. Ordinary holes and covered cells
are not reservations. Named paths resolve against the retained declarations;
later edits cannot change an existing report. Facet and Matrix/Marginal region
references use actual original keys and region roles.

`paint_order` retains the native serializer's physical order of closed
semantic drawing batches, including separate root/panel paper, grid, body,
independently closed overlays, axes, annotations, legends and prose that
actually draw. Their identities are assigned while capturing native producers.
Clip rectangles describe the real scopes of a batch; equal rectangles do not
identify equal layers. The four native emission buffers retain their actual
paper/grid/body order. `boundaries` contains adjacent unique semantic references
only at closed scopes. The owner of an interior gap is the longest common
canonical path of the two batches, including the panel itself when both
belong to it. The first and last gaps belong to the root. Combined drawing
groups remain closed. Empty batches and repeated ambiguous batch identities
do not create imaginary stable gaps. No public selector addresses the byte
offsets, backend commands or SVG identifiers.

Painted bounds are reliable enclosing rectangles derived from the accepted
primitive and glyph geometry, with the actual rectangular clipping. They are
distinct from the allocation and from an exact tight export region. An enclosing
rectangle may include space without ink; a conservative bound intersecting a clip
does not establish a nonempty painted intersection. An empty
reservation or vacant slot has known empty ink and no paint batch or clip. Unknown painted
extent is represented separately from known empty.

### Placement and final composition

`Placement::connector(Element::connector(start, end)?)?` is a dual-target
placement. Both original `PlacePoint` values resolve independently in the
first base's frame, using exactly the same projection and rectangle rules
as an ordinary point placement. No source projection, object-fit, size,
anchor or transform participates. A real paint boundary can still be selected.
Read the declaration via `Placement::get_connector` and the targets, lengths
and optional projected `CurveShape` via `Element::get_connector`; arrows and
stroke use the ordinary Element directives. `with_endpoints` preserves paint.

In a portable `[[placements]]` item, `connector` replaces both the ordinary
content source and the single target. Its only optional sibling is the usual
`boundary`. The same rule applies inside composition steps and source nodes.
For example:

```toml
[[placements]]
connector = { name = "peak", start = { project = [10, 5], panel = "A" }, end = { project = [10, 2], panel = "B", offset = [0, 3] }, shrink_end_px = 4, stroke = { paint = "#C83344", width = 1.2 } }
```

`start` and `end` are required, independent `PlacePoint` declarations.
Keep their typed panel paths, original keys, coordinates, axis choices and
offsets. Resolve them on the receiving base; reading the placement alone
requires neither a base nor a bound native Element. Optional `name`,
`shrink_start_px` and `shrink_end_px` (default lengths zero), `curve`
(the projected curve fields `curvature`, `angle`, `control_points`, `square`,
`inflect`), `arrow`, `stroke` and sparse local line, clip and compositing
directives use the native Element rules. Never capture the resulting path.

The default is a straight line. `with_curve` builds the projected quadratic
spline before `shrink_px` removes finite nonnegative CSS arc lengths from
both ends. Retained spans stay quadratic and arrow directions use the new
endpoint tangents. A coincident or exhausted pair fails with both targets;
a projection failure identifies its endpoint. A frozen placement keeps
the accepted ink, clips and insertion order, with no synthetic source rows.

`Canvas::add_connector` installs the same declaration as an ordered Component
of the declaring layout. Query that layout's path (`PanelPath::root()` for
the outer Canvas) and `ElementRole::Connector`. The declaration owns no
scientific slot or free-panel frame. A repeated mount prefixes both targets
and receives its own reference identity. Resolve after layout, respecting
frame dependencies and the declaring content clip rather than either data
clip. Read, edit, reorder, replace or remove through ordinary element access.
An extracted `DrawnElement` reuses the accepted ink independently of both
scientific projections. A connector cannot be installed as a free panel.

`Plot::add_connector` attaches a `Placement::connector` component to the
declaring Plot, also accessible through `get_components()`. The endpoint
paths start at that Plot. A facet or inset step therefore selects its actual
child even inside a repeated mount. A connector has no per-facet component
target. Query its declaring path, not a facet path. Ordinary floating
placements paint before insets; layout connectors paint once, in their own
sibling order, after the owner's descendants and within its inherited clip.

`Placement` accepts a native Plot (including the two adapter captures), a
Canvas, native text-panel content, a sealed image, or an existing frozen
output. Choose one target: a CSS point (`at`), a box, or the complete
allocation of an unfilled reserved or vacant slot in a frozen report. `PlacePoint` can use a rectangle anchor, offsets, independent x and y
references, or a frozen scientific data projection (`PlacePoint::project`). Each
`RectAxisPosition` component is either a fractional coordinate of an actual
layout rectangle (`RectRef::x/y`: 0 and 1 select the left/right or top/bottom
edge, with intermediate values selecting that share of the rectangle's span) or
a finite fixed CSS-pixel coordinate in the same base frame. The two axes may mix
rectangles and fixed coordinates independently; every rectangular reference
must resolve against the same frozen base report, after which one signed
CSS-pixel offset is applied to the combined point. Two fixed axes normalize to
`xy`.

`CompositionSource`, `Placement`, `compose` and receiver compose also accept
`Text`/`&Text` as body-only prose and `TextPanel`/`&TextPanel` with both
authored rows; `Text` never creates an empty title, and strings and paths
remain images. Standalone prose reuses PanelProse body/text-panel roles,
measurement, font shaping and formula resources. A directly placed single
`Text` keeps the TextPanel body's own padding, but does not borrow Canvas outer
`root_padding`; standalone prose has no wrapper Canvas paper or
construction-context theme. Standalone sources use Publication, a borrowed
editable Canvas reservation uses its actual parent theme, and frozen composition
never supplies the base's theme. Its natural
viewport is the logical prose layout box while exact ink remains actual
glyph/formula ink. At placement measures naturally or under explicit
dimensions; box or slot placement without explicit `fit` relayouts under target
constraints and fails on hard requirements, while explicit `fit` lays out the
natural viewport first and then object-fit scales it. `projection_from` rejects
text sources.

`CompositionSource`, `Placement::at/boxed/in_slot` and `compose` also accept
owned or borrowed independent authored `Legend::groups`, `LegendGroup` (including
colorbar groups), `LegendEntry` and `LegendSymbol` values without a wrapper
Canvas. They reuse native guide preparation, `GuidePanel` measurement, the guide
font census, real key boxes, paint batch and text ownership, freezing, and
transparent standalone paper with no Canvas outer padding or fabricated title.
Natural placement uses Publication or the actual parent theme of an editable
Canvas reservation; frozen composition never supplies the base's theme. Box or
slot placement without explicit `fit` relayouts the guide under target
constraints and fails on hard fit misses, while explicit `fit` lays out the
natural guide viewport first and then applies object-fit scaling.
`projection_from` rejects guide sources. On a frozen native `Output` base,
Rust final composition also copies accepted owner-dependent effective legends
without retaining or rerunning formatter, edit or build callbacks.
`Legend::shared()` copies only the root Canvas effective Shared legend;
nested-Canvas Shared legends stay local and are not exposed.
`Legend::from_panel(path)` resolves the canonical owner path across nested
Canvas grids and free or named panels, including downward cross-level PerPlot
route sources and repeated mounts, a standalone single-Plot root, actual inset
child paths, and actual Marginal Joint, Top or Right subregions; non-Plot
owners, forged or missing subregions, hidden or absent PerPlot legends, and
bases without an effective root Shared legend fail explicitly. The copied
legend uses native `GuidePanel` measurement, text census, box/fit reflow and
frozen drawing without changing the base output. Editable Rust `Canvas::panel_at`,
`Canvas::panel_placement` and floating `Plot::component` placements instead
[move the live guide](08_GUIDE_SYSTEM.md#placing-a-perplot-legend). Python
`Canvas.panel(Placement(...))` (`at`, `box`, reserved `slot`) and `at=`/`box=`
on `Canvas.panel` and `Plot.component` follow the same rule.
Portable recipes retain authored guides and the original route request for
routed guide placements. Python final
composition mirrors this frozen-Output copy through `Placement`, `compose`,
`Output.compose` and `Composite.compose`, including chained copies that
accumulate effective occurrences without rerunning callbacks; flat image bases
still reject automatic routes.

`CompositionSource`, `Placement`, `compose` and receiver compose also accept
owned or borrowed `Path2D`, `Polygon`, `MultiPolygon` and `Geometry2D`,
capturing a fresh declaration at placement without retaining the reference.

An independently authored `Layer` with complete trainable coordinate roles
prepares in its own borderless drawing. This includes typed x/y observations,
endpoint pairs and ribbon limits. Marker positions and scientific pixel
extents also supply coordinates, directly as an `Element` or inside a
`Layer`. A scalar, component or RGBA field trains on its declared extent
(or the default half-pixel edges), preserving row origin, sampling, missing
values and alpha. It uses the same `Drawing` domain in a grid or free panel,
a floating placement and final composition. Only visible, range-included
data components of the inherited or explicit transform train these axes.
An explicit local transform keeps local units; an `ImageAsset` keeps its
own viewport. When placing an `Element` or `Layer`, the private training
Drawing contributes no root or panel paper. Gaps between marks and transparent
pixels reveal the underlying paint. Placing a complete `Drawing` instead
retains its own configured surfaces.

Row and group custom builders use the same declared training coordinates as
other marks. Selecting a domain never invokes the builder or inspects its output.
Nested custom builds and marker stamps check actual thread stack headroom
before synchronous descent during text preparation and paint. Insufficient
space yields a render error on the calling thread. Ordinary visual groups,
including those in vector tiles, do not consume that recursion budget.
Only the data sides of effective transforms require domains. Style columns,
row identities and grouping alone do not provide them. Neither the number of
nearby panels nor the target point, box or slot chooses a content projection.
A box or slot without `fit` supplies the actual width and height to layout;
dimensions on `at` constrain the new layout. Explicit `fit` instead freezes
the natural viewport and scales the whole result, including marks and strokes.
An authored local viewport retains its own origin and dimensions.

Determine this from the source declaration before converting a bare `Element`
to a layer for rendering. Scientific `read_element` snapshots, data-space
primitives without their own trainable inputs and declarations needing a
source axis retain unique-panel resolution. This includes bare custom
elements and custom layers with only grouping keys. A reference line
excluded from domain training cannot supply its own missing window.
Ambiguous native suppliers require
`projection_from`; on a flat base only self-contained data or local content
can prepare without a supplier. Explicit `projection_from` or placement
`x_axis`/`y_axis` selection always requests native provider axes, including
for otherwise independent layers. A missing or incompatible selection fails
without retrying on a locally trained domain.

With no placement-level provider selection, a new bound `Layer` can
explicitly borrow one data axis through `Layer::x_axis` or `Layer::y_axis`.
The opposite data axis, when independently trainable, uses that layer's own
Drawing domain in the frozen plot-area viewport. Numeric extents, exact
temporal origins and divisors, and original categorical key centers come
from the declared observations. The borrowed axis keeps its actual direction,
scale, breaks and secondary conversion. This requires a unique native
supplier and a separable projection. Domain preparation does not draw the
layer or invoke mark builders, and the unused supplier axis is not evaluated.
An independent secondary scale reuses its frozen endpoint evaluations.

This rule applies to the new Layer declaration only. A panel fraction stays a
fraction, and selecting both Layer axes, reusing a scientific `read_element`
snapshot, or explicitly specifying `Placement::x_axis`, `Placement::y_axis`
or `projection_from` retains full provider resolution for data coordinates.

Final composition, editable Canvas placements and Plot floating components
use this same choice. An independent layer neither trains the host nor keeps
an unrelated free panel alive. Target dependencies remain separate: moving
the item to a panel-relative anchor can still protect that panel. An external
projection retains only its required supplier transforms.

`Placement::projection_from(path)` resolves the named frozen panel against the
composition's first base. Passing an explicit `(output, PanelPath)` — Python
`projection_from=(output, path)`, Rust `.projection_from((&output, path))` —
uses one shared native projection declaration to read that frozen `Output`'s
captured panel independently: its actual plot area, directions, units, scales,
breaks, category positions, temporal mapping and projection, without copying
old tables, retraining or re-rendering the supplier. External explicit
suppliers apply to authored `Element`/`Layer` declarations and `read_element`
`Primary` layers through the same active placement-base path; base-only path
behavior remains unchanged. Authored data-axis bindings are checked before preparation against
the frozen supplier panel's axis kinds and captured original category keys:
incompatible numeric/temporal/categorical domains and unknown present keys are
rejected, while already-missing observations are skipped and roles/transforms
using only one data axis validate only that axis. A flat image base may receive
such a new declaration with an explicit box or point, while target
`PlacePoint::project` and target rectangle/box references still resolve only
against the first base. Python frozen `Output` values lazily build a sparse
index from each retained root's actual `ProjectionTransformId` on the first
external selection; the index holds only identity keys and root positions (no
additional Python ownership), hits clone only the roots selected for that
supplier panel, and GC clearing or copying discards the index with the roots.
Only callbacks needed by
the selected supplier panel stay pinned by the placement or its holder; frozen
outputs and composites release unused external roots. Fixed image/output, text,
plot, canvas, frozen `DrawnElement` and `ElementRef` shorthand sources reject
`projection_from`, and missing or non-native supplier panels report an error.
A placement recipe uses `projection_from = { panel = "survey" }` for the
first base, or `projection_from = { frozen = { binding = "calibration" },
panel = "reference" }` for an independent frozen supplier. The panel is a
typed PanelPath, including `[]` for the root. The external requirement takes
an in-memory native Output with that panel's actual projection. An image or
an extracted fragment cannot provide it. Rebinding preserves the supplier's
original binding and selector on subsequent capture. The target still resolves
only against the first base.

A frozen physical axis stores its effective unit and any explicit source
default. A new primary layer from `read_element` or a bound `Layer` converts
its own scientific coordinates to that effective unit before projection.
Only a declared source default on the supplier can type bare measurements;
the unit on a supplier's input column describes that column alone. Reject
unknown or incompatible sources. Physical layers and projected quantities can
use an equivalency only when the selected frozen axis explicitly retains it.
Coordinates already compatible with its target use ordinary unit conversion.
Moving a frozen piece leaves its projected ink unchanged.

Either component of a Rust `PlacePoint::project` tuple can be a `Quantity`.
Resolve it against the selected destination axis's effective unit before
applying the frozen projection. Bare numeric positions stay in the selected
axis's own coordinates. `projected_units()` exposes the declarations beside
the raw values in `projected_target()`. A placement recipe preserves each
qualified coordinate as `{ value = 10.0, unit = "mm" }` or with a complete
scientific unit declaration, including referenced custom definitions.

`PlacePoint::project(point)` accepts sealed `IntoProjectedPosition` — complete
scientific `DataPosition` values (owned, borrowed, or typed `(X, Y)` tuples,
leaving the original numeric `(f64, f64)` call unchanged), independently
qualified 04 `TextPosition::new(x, y)` mixed positions, or inspectable
`ProjectedPosition::{Data(DataPosition), Text(TextPosition)}` directly — and
exposes exact readback through `PlacePoint::projected_target() ->
Option<(&ProjectedPosition, Option<&PanelPath>)>`. Scientific coordinates
resolve through the same frozen native base's captured winning scientific panel
projection — honoring its actual panel, directions, scales (including
nonlinear and custom transforms), breaks, and joint 2D coordinates without
retraining, linear plot-area inversion, or secondary rendering — and then
apply one signed CSS-pixel `offset` last. `x_axis` and `y_axis` optionally select
a non-default scientific component for `project`: `x_axis` accepts the primary
`x` axis or a horizontal secondary axis (`bottom`/`top`), and `y_axis` accepts
the primary `y` axis or a vertical secondary axis (`left`/`right`). Floating
axes, wrong-orientation axes and non-project points are rejected statically;
`get_x_axis`/`get_y_axis` expose the explicit selections without changing the
default primary path. The selected panel's captured secondary mappings come
from its own winning native declarations (including multiple same-side indices
and hidden declarations), independent of `Axis::from_panel` or picking: numeric
independent axes use their frozen range, nonlinear scale, reversal and open
breaks; temporal independent axes use exact prepared origin-relative time
(including overlay-extended domains and preserved timezone/fold metadata); and
converted axes apply the captured transform's inverse to the primary coordinate
before the same primary scale, direction, window and break mapping. Joint
non-separable coordinates reject secondary selections; both dimensions are
prevalidated before any transform callback runs, and projecting a new point
invokes only the necessary transforms once. Numeric axes use their actual scale
and break projection; temporal axes accept exact `Date`, `Timestamp` (retaining
nanoseconds and original timezone/fold metadata) and `Duration` values relative
to the captured exact integer origin; categorical axes resolve exact original
`RawKey` identities (including boolean, integer, string and tuple keys and the
`category_series`/`key_series` paired identities) in original order through
captured category centers and positioned-series geometry, never by reconstructing
keys from display labels. For grouped categorical bars a vacant slot preserved
by dodge projects to its reserved center. Compact dodge removes that slot.
Projection creates no bar, pick target, attached observation or significance
anchor; an occupied slot uses its measured body center, including width edits.
For `TextPosition::new(x, y)`, `TextCoordinate::data`
uses that same winning panel projection, `TextCoordinate::data_area_fraction`
uses the target panel's actual `plot_area` rectangle with positive y upward,
and `TextCoordinate::figure_fraction` uses the first frozen base's original
viewport rectangle with positive y upward (never an expanded composition
viewport across `expand_canvas` or chained `compose`). Joint non-separable 2D
coordinate projections accept complete `(data, data)` points and pure
panel/figure fractions, rejecting a single scientific component mixed with
fractions without fabricating the missing scientific coordinate; projecting one
scientific axis on a separable Cartesian panel never invokes the perpendicular
axis's scale callback. `TextPosition::corner` is a text-annotation inset
shorthand and is rejected explicitly by `PlacePoint::project`. The same
captured panel metadata serves `PickFrame::project`/`project_in`, which still
accept only complete scientific `IntoDataPosition` points; projection never
builds a pick index, replays preparation/training or retains source tables, and
evaluates only the necessary forward or inverse transforms for the newly
requested point.
Omitting `panel` succeeds only when the base contains a unique real scientific
panel — except pure `(figure_fraction, figure_fraction)` on a native base,
which needs no panel selection when `panel` is omitted; an explicit `PanelPath`
always resolves canonically through the base layout report and validates as a
real scientific panel, including Canvas panel names, nested Canvas paths,
spanning anchors, and supported real scientific subregions (facets, `Marginal`,
and `Matrix` cells). Unknown paths, covered non-anchor cells, non-scientific
slots (text, image, frozen, axis, ticks, legend, reserved, vacant, empty, or
blank unprojected drawings), multi-panel ambiguity, mismatched coordinate kinds,
absent keys or series, invalid domains or callback errors, open axis-break
interiors, `TextPosition::corner`, and flat PNG/SVG bases are rejected
explicitly. Legally off-window coordinates and fractions (including temporal and
positioned categorical values) project without clamping and follow normal
composition clipping. `PlacePoint::project`'s target
panel is separate from `Placement::projection_from`, which selects the source
projection for `DrawnRef`/`Element` placements. `BoxTarget` can resolve two such
corners (including mixed projected and layout/fixed corners) and absolute
CSS-pixel insets; invalid inner boxes are rejected through the same resolution
path.

Python `PlacePoint.project(point, *, panel=None, x_axis=None, y_axis=None)`
accepts a `DataPosition`, a
2-tuple `(x, y)` of typed coordinates on both dimensions (`DataCoordinate`,
finite numeric scalar preserving the legacy numeric pair form, `str` category,
`datetime.date`, `Timestamp`/timezone-aware `datetime`, or
`Duration`/`datetime.timedelta`), or a `TextPosition` mixing
`TextCoordinate.data`, `data_area_fraction`, and `figure_fraction` (forwarded
to the native mixed projection; `TextPosition.corner` is rejected), and routes
directly through native typed resolution, `BoxTarget.corners`, `.offset(dx, dy)`,
and recipe round-trips. Optional `x_axis`/`y_axis` use the shared `AxisRef`
input convention (`"x"`/`"y"` or an `AxisRef` such as
`AxisRef.secondary("top", 0)`), reject wrong orientations, floating axes and
fraction components, and are read back explicitly through read-only
`.x_axis`/`.y_axis` (`AxisRef | None`). Ambiguous bare values are never guessed:
bare Booleans (`bool`/`numpy.bool_`), bare tuples, naive
`datetime`/`LocalTimestamp`, `numpy.timedelta64`, and other
unrecognized objects raise `TypeError`; callers wrap non-string raw keys
(Boolean, integer, float, tuple, or other `RawKey` values) in
`DataCoordinate.key(...)` and positioned series in
`DataCoordinate.key_series(...)` or `DataCoordinate.category_series(...)`.
Read-only `PlacePoint.projected_target` returns `(TextPosition | DataPosition,
PanelPath | None)` for projected targets (`None` otherwise), preserving the
declared kind and raw coordinate values, and `PlacePoint.get_offset()` returns
the accumulated `(dx, dy)` CSS-pixel offset.

Recipe capture preserves the existing rectangle-component field table, encodes a
fixed component as a finite CSS-pixel scalar, and stores `PlacePoint::project`
in the `{ project = ..., panel = ..., x_axis = ..., y_axis = ..., offset = ... }`
form without pre-evaluating to a computed coordinate: `ProjectedPosition::Data`
keeps the existing `project = [x, y]` array through the shared `DataCoordinate`
codec, while `ProjectedPosition::Text` encodes `project = { x = ..., y = ... }`
directly through the `TextPosition` coordinate codec (preserving exact raw
types and rejecting `DataAreaCorner` strings). Like `panel`, `x_axis`/`y_axis`
are written only for non-default scientific axes and use the shared `AxisRef`
codec; rebuilding or running the recipe re-resolves it against the bound base's
frozen projection. Pure fixed axis
points use the canonical `xy` representation, while layout codec and schema
remain projected from one native declaration source and round-trip with the same
placement geometry.

At-placement dimensions constrain newly prepared native content; fixed
content uses its intrinsic ratio to infer an omitted dimension. The anchor
belongs to the item's source viewport. `Anchor::local(x, y)` is a point in the
content's original local CSS coordinates: tight-ink and explicit-viewport
frozen `Element`, `Path2D` and authored `Layer` outputs retain that true local
origin, responsive groups use their logical or explicit viewport origin, and
scaling subtracts the origin before applying the target/source viewport ratio.
Borrowed projection panels use the plot area's own local coordinates; whole
images, outputs and composites and captured `DrawnElement` fragments keep
their own viewport origin. Box placement gives newly prepared native content
the actual assigned width and height unless the author explicitly selects
fixed-source fitting. Existing frozen outputs and images use object-fit and
object-position. Exact fractional assignments retain their CSS dimensions
while inward layout allowances use the ordinary quantum.

Reading a primary layer closes over its native inputs, statistics, mark
declarations, original row identities and edits, explicit styling and required
coordinate transforms. The snapshot does not own the source Plot's size,
titles, axes for display, legends, components, insets or sibling layers.
Reading, mounting and preparing it neither retains nor runs callbacks belonging
only to those other owners. Reattaching it installs one declaration with fresh
identities. An unresolved dependency (for example an external path carrier)
is still an error; selection never expands to include other declarations.

As a `Composite` base, or on a flat image without a projection request, the
primary trains in the same single-declaration host as a direct Canvas panel.
Its own windows, scales, direction, breaks and coordinate system apply to
the assigned viewport. Natural layout and explicit object-fit follow the
same rules as other fresh bound layers.

A frozen native scientific primary layer placed through `projection_from` or
implicit unique-panel borrowing reuses its donor panel's captured winning
projection and original plot-area logical viewport, re-origined to that panel
box without retraining the base, re-running source-declaration axis callbacks,
or rebuilding a second scientific plot; the layer registers and measures once.
Numeric axes take the frozen display window; temporal axes reuse the donor's
prepared kind, exact integer origin and divisor; categorical axes map exact
original `RawKey` identities to captured donor slot centers and explicitly
reject absent keys rather than aligning display text. Domain, temporal-kind
and category-kind mismatches on either selected axis reject before callbacks.
Native family measurement reuses the attached-overlay preparation and
category/time mapping paths; source-declaration axis titles, ticks, locators,
formatters and private callbacks are not imported, and the frozen projection
evaluates only the new points' necessary transforms. Explicit and implicit
provider resolution runs through the active placement base's current mounted
subtree: nested Canvas child slot placements resolve relative to their own
mount, multi-panel ambiguity rejects, and shared authored guide builds are
preserved. The same contract applies when `projection_from` selects an
external `Output` supplier through the active placement base: supplier and
target panel paths resolve independently, including root and child panels with
the same name.

`Placement::x_axis(AxisRef)?` and `Placement::y_axis(AxisRef)?` select the
content provider's actual horizontal and vertical scientific axes,
independently of target `PlacePoint::project` axis selection. Floating axes,
wrong orientation, responsive groups and non-scientific content reject
statically. After provider resolution, the same selection call point serves
`read_element` primary layers and authored `Layer`/`Element` content for both
local and external frozen `Output` providers: primary axes, independent numeric
and temporal secondary axes, and converted secondary axes retain the provider's
frozen range, scale, direction, breaks, exact temporal kind/origin/divisor,
category centers and positioned-series geometry; joint non-separable coordinate
projections reject secondary selection. Static errors reject before custom
callbacks, absent secondary indices and domain kind mismatches report
explicitly, unselected axes still validate against their default primary
selection, and content depending on only one data axis validates only that axis
without running unused transforms. Conversion, scale, category, live transform
and other required callbacks remain intact; content is never retrained, switched
per point, given a fabricated scientific axis, or fitted to tight ink instead
of the borrowed plot-area viewport. Placement recipes save both explicit
primary and secondary selections as `x_axis` and `y_axis` on the placement.
An explicit primary axis still requests a provider. The target's own axis
selection belongs to its PlacePoint. Neither content option applies to a
two-endpoint connector.

Python `Placement(..., x_axis=None, y_axis=None)` accepts `"x"`/`"y"` or the
shared `AxisRef` input convention (including secondary axes) and routes through
the same native validation and selection, independent of target
`PlacePoint.project` axes. The same options are accepted by module `compose`,
receiver `compose` on `Output`, `Composite`, `Plot`, `Canvas` and `ImageAsset`,
direct `Canvas.panel(Placement)`, and placements passed to
`CompositionPlan.then`. External `projection_from=(output, path)` validates
the selected supplier panel and axes while the placement is constructed, then
resolves content components by effective transform priority (including nested
blends, ancestor or element overrides, and only data-bearing sides and rows)
and filters callback roots to transforms required by those effective axes and
bindings; overridden default axes, hidden or empty elements and unselected
supplier secondary branches stay released. Local path providers validate during
composition, matching Rust.
Selected primary, independent and converted axes preserve frozen projection,
callbacks, exception identity across retries, reentrancy and GC clearing on the
same ownership paths as other placements; frozen outputs and composites retain
no unused external roots and encode without replaying callbacks. Portable
Python recipe capture surfaces the native explicit rejection of selected content
provider axes.

A standalone local responsive `Element` group placed by `Placement::at`,
`boxed` or `in_slot` reuses the Canvas local component intrinsic,
measurement, capture, font and frozen-output lifecycle. Natural `at` uses its
logical plan viewport; explicit width or height constrains reflow. A box
without `fit` measures under the box maxima, positions the natural plan by
`position` (center by default) without scaling glyphs or strokes, and returns
the real component-child fit miss when hard requirements exceed the box. An
explicit `fit` first freezes the natural or explicit-viewport plan and then
frames it as fixed content, so `contain` scales the whole viewport once.
Explicit local viewports keep negative origins, transforms, clips and actual
ink; frozen placement consumes that output without re-measuring, re-drawing
or re-entering layout. Editing a reserved-slot placement inherits the actual
parent Canvas theme. Responsive group placement never trains or projects a
host, rejects `projection_from`, and portable recipes explicitly reject
`Element::layout`; existing Plot, Layer and local geometry placement paths are
unchanged.

Standalone independent `Axis` and `Ticks` declarations accepted by
`Placement::at`, `boxed`, `in_slot` and independent composition sources reuse
the native axis admission, shared numeric/categorical/temporal tick and text
planning, intrinsic census and panel paint plan through the root kernel
feedback, capture and unified font-sealing lifecycle. A transparent frozen
viewport retains its `LayoutReport`, `Axes` paint batch, addressed text
metrics, outlines, explanations and accessible descriptions without a wrapping
Canvas page, paper background, root padding or extra supplier. Natural span
accounts for the actual fixed-label overhangs and internal label spacing;
explicit constraints use the real target span and return the axis `Tick` fit
miss when hard requirements cannot fit, while explicit `fit` freezes the
natural plan and scales it once as fixed content. Placements inherit the actual
parent Canvas theme or Publication. Python `coordinates.Axis` and `Ticks`
bindings supply the same standalone declarations to `compose(base, ...)`,
receiver compose, `Placement` and editable Canvas reserved-slot placements.
Capture snapshots authored structured exact labels and callback roots; working
operations pin that snapshot, original exceptions propagate unchanged, and
frozen outputs release locator/formatter roots and replay readback and exports
without re-running callbacks.

Finalized `compose` / `Placement` accepts borrowed
`Axis::from_panel(path, AxisRef::X | AxisRef::Y | AxisRef::secondary(side,
index))` and `Ticks::major`/`Ticks::minor` copies resolved against the first
frozen base Output's canonical `LayoutReport` and captured winning panel; the
original supplier output and its own axis remain unchanged. An occupied
row-facet cell is a supplier at its complete original-key path, including
any Canvas prefix. A group anchor alone has no single axis. Copies re-project
and re-measure on the destination span from the captured frozen ticks, rich
labels, title, category/temporal identity, direction, breaks, pre-evaluated
scaled coordinates, explanations and temporal context without re-running
supplier callbacks, and preserve the title override, independent part switches
and band presentation rules (including hidden minor validation and omitted
label/explanation/context semantics) on finalized outputs and repeated
compositions. Borrowed secondary copies preserve side-relative multi-axis slots
(including hidden declarations and source visibility), converted and
independent direction, exact temporal nanosecond identity, open breaks,
specified/fit reflow, natural and minimum label widths including frozen minor
scaled coordinates, and major/minor label-overlap rejection without retaining
supplier callbacks. Missing and non-projectable primary or secondary sources
report addressed diagnostics naming the `Axis::from_panel` path and reference.
Heatmap, Beeswarm and Waterfall copies use their winning track edges under the
same borrowed-axis contract as live panels. A Drawing copy resolves the
requested axis alone; two-dimensional point projection still requires both
scientific coordinates. Floating and
`projection_from`-qualified standalone axis placements, flat image bases,
unknown or covered paths, non-Plot, whole facet groups or non-Cartesian sources and
other specialized grids are rejected with explicit errors.
Portable placements use the [axis and tick-band declarations](#ruler-declarations-in-recipes).
`GridLines` remains a Plot component.

`compose(base, items)` and the receiver's `compose(items)` use the same
operation. They freeze any editable base once, resolve targets against its
actual report, and prepare only new independent items. A closed native
boundary selects a real adjacent pair and its common owner in the original
emission program. Revalidate the complete reference against the receiving
base. Placements at the same boundary retain declaration order across calls.
In first-base coordinates, intersect each item's own clips with the enclosing
mount clips on the common owner path, including that owner. Capture these
clips where nested Canvases, free panels and insets are mounted, even when
the serializer reopens them separately for each batch. An allocation alone
does not impose a clip. Neither a neighboring batch's local clip nor a
scientific data clip shared by both batches is an enclosing mount. The same
effective clip governs replay, visible ink and expansion. A flat PNG or SVG
base has only its viewport and top-level stacking.

Every chain retains the first base's top-left CSS origin. Expanding a
viewport translates it in the result, and `base_origin_in_output` records
that translation. Subsequent placements still use the first origin. Each
addition retains the outer viewport accepted when it was composed, so
later expansion cannot uncover previously clipped material. Expansion
uses proven visible support of the added items after their own clipping.
A frozen fragment or standalone layer need not own a layout report to
establish support. Reuse proven extrema for an uncropped fragment; a
new crop must intersect the actual frozen paint in its source coordinates,
not just its enclosing rectangle. Transparent paint, gaps and holes add
no ink. Neither a layout allocation nor a sampled output proves continuous
support. Unknown support requires a proof only if it could change the resulting
extent. The original native layout report and frozen scientific panel projections remain
in that first base coordinate frame across frozen outputs, `PickFrame` outputs,
and native-base `Composite` chains; Python bindings retain only callback roots
referenced by the base's captured winning frozen panel projections—including
selected primary, coordinate and projected secondary transform identities,
including hidden but projectable secondary axes—while unselected formatter,
locator, old-table and superseded axis-override roots are released, and they
propagate original callback exceptions without swallowing or cross-frame
overwriting. A Composite used as content elsewhere has its complete final
viewport.

Rust `CompositionPlan::render_for_picking` (or
`render_for_picking_with_operation`) returns a `PickFrame` whose `output()`
is the complete composition from that preparation. Python exposes
`CompositionPlan.render_for_picking(*, cancel=None)` and `frame.output`.
Normal `compose` does not build a pick index. Native sources contribute owners from their accepted
drawing calls, with no second layout, scientific callback or font selection.
`PickedElement::placement_index()` and `Hit::placement_index()` are `None`
for the base and `Some(i)` for the zero-based placement in declaration order
across steps, counting even empty and non-pickable sources. In Python both
expose a read-only `placement_index: int | None` property. An existing
Composite supplied as the base consumes no new indices. Panel paths remain
local to the actual source. Hit order follows the closed paint cuts and
stable insertion order used by publication, not the declaration indices.

The frame maps ink and clips through each fitted object and frame, its
boundary scope and its own accepted viewport. Expansion moves hits and bounds
into final output coordinates. For example, a 20 px horizontal segment with
a 2 px butt stroke has 20 × 2 px of ink before fitting. A miter search pad
does not extend its endpoints. A rectangular viewport cutting a diagonal
stroke can change both dimensions of its visible bounds. Bounds enclose
the ink; hit tests still check the actual paint, clips and occlusion.
Hit radii are distances in final CSS pixels, including when the two viewport
scales differ. `PickFrame::project` and `unproject` (including
their panel-specific forms) use only the original base projections with that
same output translation. Previously sealed images, whole Outputs and
Composites can occlude by their actual alpha but do not recover observation
owners. Explicit `DrawnElement` fragments and base `ElementRef` shorthand
retain the selected declaration and any member ranges recorded for it;
a capture with only whole-object identity contributes only that identity.
No neighbouring declaration, matching coordinate, pixel or SVG identifier
supplies missing scientific metadata. Standalone guides and axes use their
existing guide-hit contracts. Borrowing a frozen primary or eligible secondary
axis preserves its `AxisRef`, original tick slots, exact temporal values
(including nanoseconds, timezone and fold), numeric operands and ordered
category keys, even for visible ticks with suppressed labels. These identities
come from the winning supplier selection, never from formatted text or
floating-point display coordinates.

An editable Canvas registers a complete `Placement` through `panel_placement`
(`impl Into<PanelPlacement>`) or failure-safe `place_panel_placement`, and the
named double-argument `panel_at(item, (name, PlacePoint|BoxTarget))` short
forms register the same placement free-item model. A reserved-slot target
borrows an actual reserved anchor in its owning Grid, retaining the full
spanning allocation while leaving reservations, grid occupancy, spans,
`is_filled`, and scientific identities unchanged; covered cells, ordinary
holes, vacant template slots, invalid owners, and non-slot owners on slot
references reject. `PlacePoint` and `BoxTarget` targets resolve against the
declaring Canvas level's actual report and content box: bare CSS fixed
coordinates are relative to that level's real content box (after root padding,
prose, and outside shared legend), layout references resolve within the
declaring level and its mounted subtree, cross-rectangle axes/corners and
scientific projections use the same frozen base, and bound element references
retain the mounted declaration identity. Root and nested levels each use their
own content box, free-item namespace, and paint order, including repeated
mounts of the same child. A non-empty `boundary` is rejected before
registration because boundaries require a frozen composed scene. Each item is
prepared once under the declaring level's effective parent theme (the owning
Grid's theme for a reserved slot) unless the item has an explicit theme.
Routed legends always use the resolved theme and text roles of the original
Plot or Shared Canvas, including when the destination borrows another level's
slot. An inactive route keeps the box or explicitly assigned point dimensions
(zero for each absent dimension), without inventing a guide size.
Preflight, layout readback and rendering resolve live references from the
winning capture of that operation. A placement may paint before its supplier:
its paint position is reserved while drawing, and its content and report frame
are finalized after the mounted suppliers have drawn, before replay. Removing or replacing a provider together with
all dependent free items may succeed atomically without running callbacks;
otherwise dangling target or content dependencies reject before commit.
Filling or removing a reserved target requires the author to resolve the
remaining placement's target at the next preflight. A final composition never
supplies the base's theme as an independent item's parent.

For `Placement::at`, `boxed` and `in_slot` on an editable Canvas, a standalone
local `Element` installs the same declaration tree as a direct panel. The
declaring free item owns the tree, even when another grid supplies the slot.
The free item contributes no track requirement. A responsive group without
a root viewport measures once per mount against the requested point
dimensions or assigned box. Explicit object fit uses its natural plan
instead. Static geometry retains its local ink origin, and a root viewport
retains its declared origin and clip.

The accepted plan paints at the reserved position as a native `Annotation`.
Picking, text metrics and outlines, and drawn fragments use its actual
page transform and enclosing clips, including non-uniform scaling. A live
`ElementRef` supplier must finish capture before its consumer, independently
of paint order. This includes a mounted Plot float whose target depends on
another editable frame. Resolve both kinds of dependency together and reject
cycles before measuring the dependent placements. The consumer replays the
fragment without installing a second tree. Placing an `Output`, `Composite`
or `DrawnElement` likewise exposes no declarations from the frozen source.

A visible local shape or group with known empty ink yields a zero-size
fragment and no pick hit. An assigned box still supplies its frame. Hidden
declarations remain queryable; hidden text retains suppression metadata
without an extractable fragment.

### Root Coordination

One closed RootRequest represents Natural, ExactWidth, MaxWidth and ExactSize. RootSize
contains concrete measured dimensions only. plan_root accepts the whole request;
there is no optional-pair decoder or second coordinator. Exact assigned-box
helpers refuse unresolved requests, and parent assignment replaces an embedded
Plot's standalone request. The coordinator validates zeros before preparation,
locks the first selected width and retains exact-height enforcement independently
of automatic-height feedback.

Natural and MaxWidth compose the same complete outer preference. MaxWidth applies
its integral cap before outward public-dimension conversion; a finite checked soft
preference above u32 can therefore select a representable result. The cap is not
an exact fill width. All three owners (standalone Plot, owning facets and Canvas)
use RootRequest::select_width, then measure height at that width. Every returned
round must satisfy the original cap and the selected exact width before feedback
can be accepted. Original request identity remains in feedback and the frozen
allocation even when later rounds consume ExactWidth. No height cache or child
standalone request restarts selection or changes the parent assignment.

Natural width composition stops after the shared canonical column allocation,
before measuring prose, guide or Plot heights or assigning rows. Canvas column
requirements include spanning owners, local prose/PerPlot guides, headers, row
headers and shared gutters; assigned layout consumes the same summaries and
allocator. Facets likewise have a column-only pass. A vertical shared facet title
still consumes scoped natural Grid height for its perpendicular width, so that
necessary local dependency remains measured and fallible. After width selection,
content/strip/prose heights are measured at that width under existing feedback.
All routes share the checked outward public-dimension conversion.

At most **eight rounds cover the entire root**, with no nested convergence loop.
Round1 uses prepared base domains, intrinsic gutters and empty reserve/alignment.
Only these named consequences transfer:

| Consequence | Update |
| --- | --- |
| Axis gutter | Actual complete thickness replaces estimate |
| Axis envelope | Retain measured bands on sides controlled by exposed endpoint ink, left/right bands on automatic-height panels/tracks, and all four bands once a previously guttered owner's measured axis gutter changes again. |
| Shared alignment | Coordinatewise maxima of nonnegative member leading/trailing panel-to-cell extents raise corresponding tracks |
| Owned ink | Nearest containing sequence/Grid gains outward reserves by coordinatewise max with already consumed cumulative reserves, applied once |
| Automatic domain | Union prepared base, prior cumulative envelope and new source-backed request; exact-domain changes are terminal |
| ContentHeight | Replace the scoped guided-cell measured height, including contraction; never cumulative ink or width reselection |

For automatic-height single plots, Canvas tracks and facet grids, the horizontal
decoration bands retain the cumulative actual measured left/right extents at
their corresponding owner. The selected axis gutter continues to record its
actual thickness. Allocation takes the componentwise maximum of the two; the
band is reserved only once. Independent Owned ink reserves are additional.
Otherwise a wider vertical tick set selected at a taller height could narrow
the remaining body, reduce the preferred row height, and then alternate with a
narrower tick set. The larger already measured band is legitimate space even
when the final axis ink is narrower. This policy does not lock a tick set,
borrow a failed plan, or reselect the root width. With either fixed or automatic
height, a coarser lattice can move a label inside the frame and remove an
endpoint reserve that forced that lattice. Retain the measured reserve on
each exposed side to prevent this cycle, independently of the active gutter.
Similarly, after an owner has consumed its initial measured axis gutter, a
subsequent gutter change (for example, orthogonal title/tick wrapping narrowing
the opposite span and selecting a narrower tick lattice, or an automatic outside
guide switching edges) retains all four measured bands in `AxisEnvelope` so
allocated gutters advance monotonically without oscillating.

Requests name source,target,kind and resolvable predicate; conflicting nonaggregating
identities are internal errors. Shared guide merging is preparation, not feedback.
Breaks/tick sources/edges/packing/track choices are payload, not new consequence
kinds. Later domains retain the same canonical candidate lists and earlier choices;
actual newly reached text is admitted before measurement, until the accepted root's
final font seal.

Converge when effective outgoing feedback equals consumed feedback, no miss remains
and complete immutable plan passes semantic/geometry/containment/root-ink validation.
Empty request list alone is insufficient. Unchanged provisional miss becomes its
terminal fit error. A nonadjacent repeated complete normalized state immediately
fails; changed/nonconverged eighth round fails exhaustion. One through eight rounds
may succeed without mandatory duplicate measurement. Never publish previous best.

Exact state includes consumed/next feedback, root request/dimensions, constraints,
assigned obstacles, topology/domains/preferences, full used role/font provenance,
plans/misses, local decisions, boxes/ink/baselines/text/glyphs/ticks/guides/tracks.
It excludes diagnostic counters/cache-hit statistics. No epsilon/hash-only equality.

### Scoped Caches And Height Consequences

Root-local reuse keys complete prepared immutable inputs, owner/scope, normalized
constraints, actual assigned geometry/obstacles and relevant consumed feedback
subtree/explicit ancestor dependencies. Propagate dirty inputs and reuse unchanged
outcomes; unchanged request list alone is not purity proof. No cache survives an
operation or failure. Optional exact text memo stops insertion at 256, continues
rendering and retained hits; it is not a rendering quota.

Content-height dependencies include prepared scientific sources, Labels, raw/color
domains/provenance, source-row identities, complete Theme/used fonts, both complete
TickGeneration choices, numeric policies/value sets, three alpha inputs/actual
members, guide semantics/visibility/composition, current width/capacity, local/
parent insets/gutters, scope and label visibility. Measurement/reuse/replacement
requests use the same identity. Equal width/height/output bytes do not authorize
reuse. Provisional height resolves only its named row/residual predicate under
the existing root driver; unchanged height cannot authorize overflow outside row.

Guide dependencies distinguish actual descriptor+allocation consumption from
allocation-only residual consumption by a Shared-suppressed child. Enumerate
dependencies at the actual call, not by scanning unrelated siblings. Owners
outside a child subtree still must be stable when their descriptor/allocation/
feedback is consumed. Complete scientific alpha identity persists even Hidden
or Undeclared. Detailed guide masks/dependencies belong to the guide specification.

## Storage, Freeze And Publication

The cancellation and local resource boundaries in
[Rendering Contract](02_RENDERING_CONTRACT.md#per-operation-cancellation-and-resource-boundaries)
apply throughout layout. Storage uses the actual requirements of the selected
candidate; failures do not substitute a different scientific or visual
algorithm. Retain independent operation/source identity, cache synchronization, full
equality, accepted-root font sealing, real length/capacity checks and fallible
first-party allocation. External allocator OOM is not promised recoverable.

Lifecycle order is semantic/option validation, scientific/domain/guide preparation,
known text census and initial fonts, intrinsics, one width choice, bounded constrained
rounds with actual-source admission, complete fit validation, final font sealing,
immutable capture/count/reservation, one final
Null lifecycle, concrete same-plan replay and format-local publication. Capture
each selected producer once; never rerun it to determine size. Count serialization
from immutable commands, reserve canonical output and scratch before Null.
Count-only work opens no backend and publishes nothing. Final draw does not
measure/shape/format/read sources/choose policy or allocate new planning work.

Natural and integer CSS requests keep positive integral dimensions
`ceil_div(logical_quanta,1024)`. Exact pairs and exact widths reproduce their
requested dimensions; no clamping/retry. The frozen viewport and Output queries
are binary64 CSS dimensions. SVG physical roots keep their original unit lengths
and nonintegral CSS viewBox; all internal layout and drawing use an inward
quantum-aligned budget. The full root surface covers the true viewport.
For signed quantum q,
serialize magnitude whole `/1024` and remainder `%1024`; nonzero remainder times
9765625 gives ten zero-padded fractional digits, trim trailing zeros. Minus only
for nonzero, no exponent/locale. Bottom-up adapters transform checked allocated_height-y
exactly once. Null/concrete share coordinates. Counter and serializer share exact
token/escaping rules; emitted canonical bytes equal actual count.

Later outlined/PNG conversion may extract paths deterministically from frozen glyph
IDs/positions/transforms and immutable retained face bytes, with checked fallible
format buffers. It may not rediscover fonts, reshape, wrap, change bounds or
relayout. SVG has no PNG-derived dimension/pixel/parser-byte gate; PNG checks actual
outlined payload and its own target as specified in rendering. At 300 DPI, an
integer CSS dimension d becomes checked `((25*d)+4)/8`; physical pages use
the exact authored mathematical ratio before rounding. A format failure does not mutate the scene or
choose another representation/layout. Output dimensions stay canonical CSS pixels.

## Bar Entity Labels

`BarLabels` attaches real `ElementRole::DataLabel` text primitives to prepared
entities of `Bar`, `HorizontalBar`, `StackedBar`, and `StackedHorizontalBar`.
Omitting `bar_labels` performs no label preparation, text measurement, or
domain expansion, leaving unlabeled bar output unchanged.

Each label separates its displayed content (`endpoint`, `segment`, or authored
`text`) from its geometric reference anchor (`center`, `edge`, or `error_end`):
`center` anchors at the segment midpoint using overflow-safe `f64::midpoint`
(or the scale-space midpoint via `AxisScale::forward`/`inverse` on nonlinear
axes, propagating scale errors rather than falling back to linear), `edge`
anchors at the resolved endpoint, and `error_end` anchors at the directed outer
end of the entity's drawn error bar, falling back to `edge` when no error bar
is drawn. Outward screen direction follows the product of the bar's scientific
direction and the projected axis orientation so negative bars and reversed axes
place outside labels beyond the bar or error tip. Default padding is `0` CSS px
for `center` and `4` CSS px outward for `edge`/`error_end`; explicit scalar or
per-entity CSS px padding shifts along that outward direction.

Each picked `ElementRole::DataLabel` reports its anchored scientific
`DataPosition` without fabricating local slot ordinals or display offsets:
categorical axes retain the exact original `RawKey` (including large integers,
booleans, and tuples) or `(category, series)` key pair via
`DataCoordinate::key_series` for grouped/dodged bars (invariant under category
reordering, aggregation, and faceting); native-scale axes retain their original
numeric or temporal coordinates and units; temporal value axes (`Date`,
`Instant` with exact nanoseconds and timezone, `Duration`) report the exact
temporal endpoint for `edge`/`error_end` and the exact temporal midpoint for
`center` when representable in that temporal type, omitting `data_position`
(`None`) when a fractional half-day or sub-nanosecond center cannot be
represented exactly.

On automatic value axes, measured bar-label ink expands the value-axis domain
to protect default panel margins. On explicit value windows, labels whose
anchors fall outside the window are clipped without changing the displayed
scientific value, unless overridden with `DataClip::Visible`. Anchors inside an
open axis break are suppressed cleanly while genuine projection errors propagate.
